use crate::{
  catalog::{self, Index, Library},
  companions::{Association, Companion},
  downloads, language, library,
  metadata::{self, Candidate, Details, Provider, Reference},
  player::{self, Player},
  settings::{self, DownloadSettings, SavedSecret, Settings, Source},
  subtitles, updater,
};
use axum::{
  Json, Router,
  extract::{Path, Request, State},
  http::{HeaderValue, StatusCode, header},
  middleware::{self, Next},
  response::{Html, IntoResponse, Response},
  routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::{
  collections::BTreeMap,
  path::{Path as FilePath, PathBuf},
  sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
  },
  time::{Duration, Instant},
};
use tokio::sync::{Mutex, Notify, RwLock};

#[derive(Clone)]
pub struct App(Arc<StateData>);

struct StateData {
  path: PathBuf,
  host: String,
  origin: String,
  settings: RwLock<Settings>,
  snapshot: RwLock<(Index, Library)>,
  details: RwLock<BTreeMap<String, Details>>,
  scan_gate: Arc<Mutex<()>>,
  scan_error: RwLock<Option<String>>,
  filling: AtomicBool,
  lookup_error: RwLock<Option<String>>,
  lookup_report: RwLock<LookupReport>,
  seasons: RwLock<BTreeMap<(u64, u16, String), Vec<metadata::EpisodeDetails>>>,
  downloads: Mutex<Option<(Instant, downloads::Snapshot)>>,
  subtitles: Mutex<subtitles::Service>,
  subtitles_configured: bool,
  client: reqwest::Client,
  updates: Mutex<(updater::Status, Option<updater::Update>)>,
  shutdown: Arc<Notify>,
}

type Result<T> = std::result::Result<T, ApiError>;
struct ApiError(StatusCode, String);

impl ApiError {
  fn bad(message: impl Into<String>) -> Self {
    Self(StatusCode::BAD_REQUEST, message.into())
  }
  fn missing(message: impl Into<String>) -> Self {
    Self(StatusCode::NOT_FOUND, message.into())
  }
  fn conflict(message: impl Into<String>) -> Self {
    Self(StatusCode::CONFLICT, message.into())
  }
  fn external(error: anyhow::Error) -> Self {
    Self(StatusCode::BAD_GATEWAY, format!("{error:#}"))
  }
}

impl From<anyhow::Error> for ApiError {
  fn from(error: anyhow::Error) -> Self {
    Self(StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}"))
  }
}

impl IntoResponse for ApiError {
  fn into_response(self) -> Response {
    (self.0, Json(serde_json::json!({"error": self.1}))).into_response()
  }
}

impl App {
  pub fn load(path: PathBuf, host: &str) -> anyhow::Result<Self> {
    let mut settings: Settings = settings::load(&path.join("settings.json"))?;
    if cfg!(windows)
      && let Some(legacy) = settings.tmdb_token.clone()
    {
      settings.set_tmdb_token(legacy)?;
      settings::save(&path.join("settings.json"), &settings)?;
    }
    let index: Index = match settings::load(&path.join("index.json")) {
      Ok(index) => index,
      Err(error) => {
        eprintln!("Rebuilding the media index ({error:#})");
        Index::default()
      }
    };
    let library = index.library(&settings.sources);
    let details = settings::load(&path.join("metadata.json"))?;
    let client = reqwest::Client::builder()
      .https_only(true)
      .timeout(Duration::from_secs(15))
      .user_agent(concat!(
        "Cinephile/",
        env!("CARGO_PKG_VERSION"),
        " (+",
        env!("CARGO_PKG_REPOSITORY"),
        ")"
      ))
      .build()?;
    let status = if updater::supported() {
      updater::Status::Idle
    } else {
      updater::Status::Disabled
    };
    let subtitles = subtitles::Service::new()?;
    let subtitles_configured = subtitles.available();
    Ok(Self(Arc::new(StateData {
      path,
      host: host.into(),
      origin: format!("http://{host}"),
      settings: RwLock::new(settings),
      snapshot: RwLock::new((index, library)),
      details: RwLock::new(details),
      scan_gate: Arc::new(Mutex::new(())),
      scan_error: RwLock::new(None),
      filling: AtomicBool::new(false),
      lookup_error: RwLock::new(None),
      lookup_report: RwLock::new(LookupReport::default()),
      seasons: RwLock::new(BTreeMap::new()),
      downloads: Mutex::new(None),
      subtitles: Mutex::new(subtitles),
      subtitles_configured,
      client,
      updates: Mutex::new((status, None)),
      shutdown: Arc::new(Notify::new()),
    })))
  }

  pub async fn startup(&self, skip_update_check: bool) {
    let settings = self.0.settings.read().await;
    if !settings.sources.is_empty()
      && let Ok(gate) = self.0.scan_gate.clone().try_lock_owned()
    {
      self.spawn_scan(settings.clone(), gate);
    }
    if !skip_update_check && settings.updates != updater::Policy::Off && updater::supported() {
      self.start_update_check();
    }
  }

  pub fn shutdown_signal(&self) -> impl Future<Output = ()> + use<> {
    let shutdown = self.0.shutdown.clone();
    async move {
      tokio::select! { _ = tokio::signal::ctrl_c() => (), _ = shutdown.notified() => () }
    }
  }

  pub fn request_shutdown(&self) {
    self.0.shutdown.notify_one();
  }

  #[cfg(windows)]
  pub async fn saved_tmdb_token(&self) -> Option<String> {
    self
      .0
      .settings
      .read()
      .await
      .saved_tmdb_token()
      .ok()
      .flatten()
  }

  pub fn router(self) -> Router {
    Router::new()
      .route(
        "/",
        get(|| async { Html(include_str!("../web/index.html")) }),
      )
      .route(
        "/app.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/app.js"),
          )
        }),
      )
      .route(
        "/i18n.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/i18n.js"),
          )
        }),
      )
      .route(
        "/app.css",
        get(|| async { asset("text/css; charset=utf-8", include_str!("../web/app.css")) }),
      )
      .route(
        "/icons.svg",
        get(|| async { asset("image/svg+xml", include_str!("../web/icons.svg")) }),
      )
      .route(
        "/icons-LICENSE.txt",
        get(|| async {
          asset(
            "text/plain; charset=utf-8",
            include_str!("../web/icons-LICENSE.txt"),
          )
        }),
      )
      .route("/flags/{name}", get(flag))
      .route(
        "/ui.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/ui.js"),
          )
        }),
      )
      .route(
        "/work.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/work.js"),
          )
        }),
      )
      .route(
        "/tracks.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/tracks.js"),
          )
        }),
      )
      .route(
        "/preferences.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/preferences.js"),
          )
        }),
      )
      .route(
        "/subtitles.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/subtitles.js"),
          )
        }),
      )
      .route("/api/library", get(library_data))
      .route("/api/status", get(status))
      .route("/api/scan", post(rescan))
      .route("/api/settings", get(settings_view).post(change_settings))
      .route("/api/settings/tmdb/remove", post(remove_tmdb))
      .route("/api/storage", get(storage_view))
      .route("/api/downloads", get(download_view))
      .route("/api/player-icon/{player}", get(player_icon))
      .route("/api/quit", post(quit))
      .route("/api/cover/{id}", get(cover))
      .route("/api/play", post(play))
      .route("/api/subtitles/connect", post(connect_subtitles))
      .route("/api/subtitles/disconnect", post(disconnect_subtitles))
      .route("/api/subtitles/preferences", post(subtitle_preferences))
      .route("/api/subtitles/search", post(search_subtitles))
      .route("/api/subtitles/download", post(download_subtitle))
      .route("/api/metadata/search", post(search))
      .route("/api/metadata/choose", post(choose))
      .route("/api/metadata/edit", post(edit))
      .route("/api/metadata/fill", post(fill))
      .route("/api/metadata/season", post(season))
      .route("/api/updates/check", post(check_update))
      .route("/api/updates/install", post(install_update))
      .layer(middleware::from_fn_with_state(self.clone(), guard))
      .with_state(self)
  }

  fn spawn_scan(&self, settings: Settings, gate: tokio::sync::OwnedMutexGuard<()>) {
    let app = self.clone();
    tokio::spawn(async move {
      *app.0.scan_error.write().await = None;
      let index = app.0.snapshot.read().await.0.clone();
      let result = async {
        let index = index.scan(settings.clone()).await?;
        settings::save(&app.0.path.join("index.json"), &index)?;
        let library = index.library(&settings.sources);
        *app.0.snapshot.write().await = (index, library);
        Ok::<_, anyhow::Error>(())
      }
      .await;
      if let Err(error) = result {
        *app.0.scan_error.write().await = Some(format!("{error:#}"));
      }
      drop(gate);
    });
  }

  async fn store_details(
    &self,
    id: String,
    mut details: Details,
    overwrite: bool,
  ) -> anyhow::Result<()> {
    let snapshot = self.0.snapshot.read().await;
    let mut data = self.0.details.write().await;
    if !overwrite
      && let Some(existing) = data.get(&id).or_else(|| {
        metadata::visible_details(&snapshot.1, &data)
          .get(id.as_str())
          .copied()
      })
    {
      if !details
        .reference
        .as_ref()
        .is_some_and(|source| source.provider == Provider::Tmdb)
      {
        return Ok(());
      }
      let mut enriched = existing.clone();
      enriched.tmdb_id = details.tmdb_id.or(enriched.tmdb_id);
      enriched.poster_url = enriched.poster_url.or(details.poster_url);
      enriched.original_language = enriched.original_language.or(details.original_language);
      enriched.letterboxd_url = enriched.letterboxd_url.or(details.letterboxd_url);
      if enriched.directors.is_empty() {
        enriched.directors = details.directors;
      }
      details = enriched;
    }
    let mut next = data.clone();
    next.insert(id, details);
    settings::save(&self.0.path.join("metadata.json"), &next)?;
    *data = next;
    Ok(())
  }

  async fn require_work(&self, id: &str) -> Result<()> {
    if self
      .0
      .snapshot
      .read()
      .await
      .1
      .works
      .iter()
      .any(|work| work.id == id)
    {
      Ok(())
    } else {
      Err(ApiError::missing("Title is no longer in the library"))
    }
  }

  fn start_update_check(&self) {
    let app = self.clone();
    tokio::spawn(async move {
      {
        let mut update = app.0.updates.lock().await;
        if matches!(
          update.0,
          updater::Status::Checking | updater::Status::Installing | updater::Status::Restarting
        ) {
          return;
        }
        *update = (updater::Status::Checking, None);
      }
      let result = updater::check(&app.0.client).await.unwrap_or_else(|error| {
        (
          updater::Status::Failed {
            message: format!("{error:#}"),
          },
          None,
        )
      });
      let available = result.1.is_some();
      *app.0.updates.lock().await = result;
      if available && app.0.settings.read().await.updates == updater::Policy::Automatic {
        let _ = app.start_install().await;
      }
    });
  }

  async fn start_install(&self) -> Result<()> {
    let mut state = self.0.updates.lock().await;
    if !matches!(
      state.0,
      updater::Status::Available { .. } | updater::Status::Failed { .. }
    ) {
      return Err(ApiError::conflict("No update is ready to install"));
    }
    let update = state
      .1
      .clone()
      .ok_or_else(|| ApiError::conflict("Check for updates first"))?;
    state.0 = updater::Status::Installing;
    let app = self.clone();
    tokio::spawn(async move {
      match updater::stage(&app.0.client, &update).await {
        Ok(()) => {
          app.0.updates.lock().await.0 = updater::Status::Restarting;
          tokio::time::sleep(Duration::from_millis(1400)).await;
          app.0.shutdown.notify_one();
        }
        Err(error) => {
          app.0.updates.lock().await.0 = updater::Status::Failed {
            message: format!("{error:#}"),
          }
        }
      }
    });
    Ok(())
  }
}

async fn guard(State(app): State<App>, request: Request, next: Next) -> Response {
  let headers = request.headers();
  let library_navigation = request.method() == axum::http::Method::GET
    && request.uri().path() == "/"
    && headers
      .get("sec-fetch-mode")
      .is_some_and(|value| value == "navigate")
    && headers
      .get("sec-fetch-dest")
      .is_some_and(|value| value == "document");
  if headers
    .get(header::HOST)
    .and_then(|value| value.to_str().ok())
    != Some(&app.0.host)
    || headers
      .get(header::ORIGIN)
      .is_some_and(|value| value.as_bytes() != app.0.origin.as_bytes())
    || (!library_navigation
      && headers
        .get("sec-fetch-site")
        .is_some_and(|value| value == "cross-site"))
  {
    return StatusCode::FORBIDDEN.into_response();
  }
  let mut response = next.run(request).await;
  response
    .headers_mut()
    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
  response.headers_mut().insert(
    header::X_CONTENT_TYPE_OPTIONS,
    HeaderValue::from_static("nosniff"),
  );
  response.headers_mut().insert(
    header::REFERRER_POLICY,
    HeaderValue::from_static("no-referrer"),
  );
  response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'self'; img-src 'self' https:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"));
  response
}

fn asset(content_type: &'static str, content: &'static str) -> impl IntoResponse {
  ([(header::CONTENT_TYPE, content_type)], content)
}

async fn flag(Path(name): Path<String>) -> Result<Response> {
  let content: &'static [u8] = match name.as_str() {
    "br.png" => include_bytes!("../web/flags/br.png"),
    "us.png" => include_bytes!("../web/flags/us.png"),
    "pt.png" => include_bytes!("../web/flags/pt.png"),
    "gb.png" => include_bytes!("../web/flags/gb.png"),
    "es.png" => include_bytes!("../web/flags/es.png"),
    "fr.png" => include_bytes!("../web/flags/fr.png"),
    _ => return Err(ApiError::missing("Flag unavailable")),
  };
  Ok(([(header::CONTENT_TYPE, "image/png")], content).into_response())
}

async fn library_data(State(app): State<App>) -> Result<Response> {
  #[derive(Serialize)]
  struct View<'a> {
    #[serde(flatten)]
    library: &'a Library,
    metadata: BTreeMap<&'a str, &'a Details>,
  }
  let snapshot = app.0.snapshot.read().await;
  let details = app.0.details.read().await;
  let view = View {
    library: &snapshot.1,
    metadata: metadata::visible_details(&snapshot.1, &details),
  };
  Ok(
    (
      [(header::CONTENT_TYPE, "application/json")],
      serde_json::to_vec(&view).map_err(anyhow::Error::from)?,
    )
      .into_response(),
  )
}

async fn status(State(app): State<App>) -> Json<serde_json::Value> {
  Json(
    serde_json::json!({"scanning": app.0.scan_gate.try_lock().is_err(), "scan_error": *app.0.scan_error.read().await,
        "filling": app.0.filling.load(Ordering::Relaxed), "lookup_error": *app.0.lookup_error.read().await,
        "lookup_report": *app.0.lookup_report.read().await,
        "version": updater::VERSION, "update": app.0.updates.lock().await.0}),
  )
}

async fn rescan(State(app): State<App>, Json(_): Json<serde_json::Value>) -> Result<StatusCode> {
  let gate = app
    .0
    .scan_gate
    .clone()
    .try_lock_owned()
    .map_err(|_| ApiError::conflict("A scan is already running"))?;
  let settings = app.0.settings.read().await.clone();
  app.spawn_scan(settings, gate);
  Ok(StatusCode::ACCEPTED)
}

async fn settings_view(State(app): State<App>) -> Json<serde_json::Value> {
  let settings = app.0.settings.read().await;
  Json(
    serde_json::json!({"sources": settings.sources, "ffprobe": settings.ffprobe, "vlc": settings.vlc, "mpc": settings.mpc,
        "tmdb_configured": settings.tmdb_token().is_some(), "tmdb_saved": settings.has_saved_tmdb_token(),
        "download_url": settings.downloads.as_ref().map(|value| &value.url),
        "download_username": settings.downloads.as_ref().and_then(|value| value.username.as_deref()),
        "download_password_saved": settings.downloads.as_ref().is_some_and(|value| value.password.is_some()),
        "subtitles": SubtitleSettingsView::new(app.0.subtitles_configured, &settings.subtitles),
        "players": player::availability(&settings), "updates": settings.updates}),
  )
}

async fn player_icon(State(app): State<App>, Path(player): Path<Player>) -> Result<Response> {
  let settings = app.0.settings.read().await.clone();
  let image = tokio::task::spawn_blocking(move || player::icon(player, &settings))
    .await
    .map_err(anyhow::Error::from)?
    .ok_or_else(|| ApiError::missing("Application icon unavailable"))?;
  Ok(([(header::CONTENT_TYPE, "image/png")], image).into_response())
}

async fn storage_view(State(app): State<App>) -> Result<Json<Vec<crate::storage::Volume>>> {
  let sources = app.0.settings.read().await.sources.clone();
  let volumes = tokio::task::spawn_blocking(move || crate::storage::volumes(&sources))
    .await
    .map_err(anyhow::Error::from)?;
  Ok(Json(volumes))
}

async fn download_view(State(app): State<App>) -> Json<downloads::Snapshot> {
  let settings = app.0.settings.read().await.clone();
  let Some(client) = settings.downloads else {
    return Json(downloads::Snapshot::default());
  };
  let mut cache = app.0.downloads.lock().await;
  if let Some((time, value)) = &*cache
    && time.elapsed() < Duration::from_secs(if value.unavailable { 60 } else { 15 })
  {
    return Json(value.clone());
  }
  let snapshot = downloads::snapshot(&client, &settings.sources)
    .await
    .unwrap_or_else(|_| downloads::Snapshot {
      unavailable: true,
      ..Default::default()
    });
  *cache = Some((Instant::now(), snapshot.clone()));
  Json(snapshot)
}

async fn remove_tmdb(
  State(app): State<App>,
  Json(_): Json<serde_json::Value>,
) -> Result<StatusCode> {
  let mut settings = app.0.settings.write().await;
  let mut next = settings.clone();
  next.set_tmdb_token(String::new())?;
  settings::save(&app.0.path.join("settings.json"), &next)?;
  *settings = next;
  Ok(StatusCode::NO_CONTENT)
}

async fn quit(State(app): State<App>, Json(_): Json<serde_json::Value>) -> StatusCode {
  app.request_shutdown();
  StatusCode::NO_CONTENT
}

#[derive(Deserialize)]
struct SettingsRequest {
  sources: Vec<Source>,
  ffprobe: Option<PathBuf>,
  vlc: Option<PathBuf>,
  mpc: Option<PathBuf>,
  tmdb_token: Option<String>,
  download_url: Option<String>,
  download_username: Option<String>,
  download_password: Option<String>,
  updates: updater::Policy,
}

async fn change_settings(
  State(app): State<App>,
  Json(req): Json<SettingsRequest>,
) -> Result<StatusCode> {
  let gate =
    app.0.scan_gate.clone().try_lock_owned().map_err(|_| {
      ApiError::conflict("Wait for the current scan before saving library settings")
    })?;
  let mut current = app.0.settings.write().await;
  let mut next = Settings {
    sources: req.sources,
    ffprobe: req.ffprobe,
    vlc: req.vlc,
    mpc: req.mpc,
    updates: req.updates,
    ..current.clone()
  };
  if let Some(token) = req.tmdb_token {
    next.set_tmdb_token(token)?;
  }
  if let Some(url) = req.download_url {
    next.downloads = if url.trim().is_empty() {
      None
    } else {
      let url = downloads::address(&url)
        .map_err(|error| ApiError::bad(error.to_string()))?
        .to_string();
      let username = req
        .download_username
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
      let password = match req.download_password.filter(|value| !value.is_empty()) {
        Some(password) => Some(SavedSecret::new(password)?),
        None => current
          .downloads
          .as_ref()
          .filter(|saved| saved.url == url && saved.username == username)
          .and_then(|saved| saved.password.clone()),
      };
      Some(DownloadSettings {
        url,
        password: username.as_ref().and(password),
        username,
      })
    };
  }
  next
    .validate()
    .map_err(|error| ApiError::bad(error.to_string()))?;
  let needs_scan = next.sources != current.sources || next.ffprobe != current.ffprobe;
  let changed_updates = next.updates != current.updates && next.updates != updater::Policy::Off;
  settings::save(&app.0.path.join("settings.json"), &next)?;
  *current = next.clone();
  drop(current);
  *app.0.downloads.lock().await = None;
  if needs_scan {
    let mut snapshot = app.0.snapshot.write().await;
    snapshot.1 = snapshot.0.library(&next.sources);
    app.spawn_scan(next, gate);
  }
  if changed_updates && updater::supported() {
    app.start_update_check();
  }
  Ok(StatusCode::NO_CONTENT)
}

async fn cover(State(app): State<App>, Path(id): Path<String>) -> Result<Response> {
  let files = app.0.snapshot.read().await;
  let work = files
    .1
    .works
    .iter()
    .find(|work| work.id == id)
    .ok_or_else(|| ApiError::missing("Title not found"))?;
  let path = work
    .cover
    .clone()
    .ok_or_else(|| ApiError::missing("No local cover"))?;
  let root = files
    .1
    .sources
    .iter()
    .filter(|source| path.starts_with(&source.source.path))
    .max_by_key(|source| source.source.path.components().count())
    .map(|source| source.source.path.clone())
    .ok_or_else(|| ApiError::missing("Cover source not found"))?;
  drop(files);
  let path =
    catalog::contained_file(&root, &path).map_err(|_| ApiError::missing("Cover unavailable"))?;
  let limit = 16 * 1024 * 1024;
  if std::fs::metadata(&path).map_or(true, |meta| meta.len() > limit) {
    return Err(ApiError::bad("Cover is too large"));
  }
  let content_type = match library::extension(&path).as_str() {
    "png" => "image/png",
    "webp" => "image/webp",
    "avif" => "image/avif",
    _ => "image/jpeg",
  };
  let data = std::fs::read(path).map_err(anyhow::Error::from)?;
  Ok(([(header::CONTENT_TYPE, content_type)], data).into_response())
}

#[derive(Deserialize)]
struct PlayRequest {
  id: String,
  path: PathBuf,
  player: Player,
  subtitle: Option<PathBuf>,
}

fn indexed_file<'a>(
  library: &'a Library,
  id: &str,
  path: &FilePath,
) -> Result<(&'a catalog::Work, &'a catalog::FileEntry)> {
  library
    .works
    .iter()
    .find(|work| work.id == id)
    .and_then(|work| {
      work
        .files
        .iter()
        .find(|file| file.file.path == path)
        .map(|file| (work, file))
    })
    .ok_or_else(|| ApiError::missing("Video file is not indexed"))
}

async fn play(State(app): State<App>, Json(req): Json<PlayRequest>) -> Result<StatusCode> {
  let snapshot = app.0.snapshot.read().await;
  let (_, file) = indexed_file(&snapshot.1, &req.id, &req.path)?;
  if file.partial {
    return Err(ApiError::conflict("Wait for the download to finish"));
  }
  let root = snapshot.1.sources[file.source].source.path.clone();
  let subtitle = req
    .subtitle
    .as_ref()
    .map(|path| {
      let path = file
        .subtitle(path)
        .ok_or_else(|| ApiError::missing("Subtitle is not indexed for this file"))?;
      catalog::contained_file(&root, path)
        .or_else(|_| catalog::contained_file(&app.0.path.join("subtitles"), path))
        .map_err(|_| ApiError::missing("Subtitle file is unavailable"))
    })
    .transpose()?;
  drop(snapshot);
  let settings = app.0.settings.read().await.clone();
  let path = catalog::contained_file(&root, &req.path)
    .map_err(|_| ApiError::missing("Video file is unavailable"))?;
  player::launch(req.player, &settings, &path, subtitle.as_deref())?;
  Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
struct SubtitleSettingsView {
  available: bool,
  username: Option<String>,
  languages: Vec<String>,
  prefer_sdh: bool,
}

impl SubtitleSettingsView {
  fn new(available: bool, settings: &subtitles::Preferences) -> Self {
    Self {
      available,
      username: settings
        .account
        .as_ref()
        .map(|account| account.username.clone()),
      languages: settings.languages.clone(),
      prefer_sdh: settings.prefer_sdh,
    }
  }
}

fn subtitle_error(error: subtitles::Error) -> ApiError {
  let status = match error {
    subtitles::Error::Connect | subtitles::Error::Credentials => StatusCode::UNAUTHORIZED,
    subtitles::Error::Limit => StatusCode::TOO_MANY_REQUESTS,
    subtitles::Error::Quota => StatusCode::PAYMENT_REQUIRED,
    subtitles::Error::Removed => StatusCode::NOT_FOUND,
    _ => StatusCode::BAD_GATEWAY,
  };
  ApiError(status, error.code().into())
}

#[derive(Deserialize)]
struct SubtitleCredentials {
  username: String,
  password: String,
}

async fn connect_subtitles(
  State(app): State<App>,
  Json(req): Json<SubtitleCredentials>,
) -> Result<Json<SubtitleSettingsView>> {
  let username = req.username.trim();
  if username.is_empty()
    || username.len() > 256
    || req.password.is_empty()
    || req.password.len() > 1024
  {
    return Err(ApiError::bad("subtitleCredentials"));
  }
  let mut service = app.0.subtitles.lock().await;
  let session = service
    .login(username, &req.password)
    .await
    .map_err(subtitle_error)?;
  let mut current = app.0.settings.write().await;
  let mut next = current.clone();
  next.subtitles.account = Some(subtitles::Account {
    username: username.into(),
    password: SavedSecret::new(req.password)?,
  });
  settings::save(&app.0.path.join("settings.json"), &next)?;
  *current = next;
  service.set_session(Some(session));
  Ok(Json(SubtitleSettingsView::new(
    service.available(),
    &current.subtitles,
  )))
}

async fn disconnect_subtitles(
  State(app): State<App>,
  Json(_): Json<serde_json::Value>,
) -> Result<Json<SubtitleSettingsView>> {
  let mut service = app.0.subtitles.lock().await;
  let mut current = app.0.settings.write().await;
  let mut next = current.clone();
  next.subtitles.account = None;
  settings::save(&app.0.path.join("settings.json"), &next)?;
  *current = next;
  service.set_session(None);
  Ok(Json(SubtitleSettingsView::new(
    service.available(),
    &current.subtitles,
  )))
}

#[derive(Deserialize)]
struct SubtitlePreferenceRequest {
  languages: Vec<String>,
  prefer_sdh: bool,
}

async fn subtitle_preferences(
  State(app): State<App>,
  Json(req): Json<SubtitlePreferenceRequest>,
) -> Result<Json<SubtitleSettingsView>> {
  if !subtitles::valid_languages(&req.languages) {
    return Err(ApiError::bad("subtitleLanguageRequired"));
  }
  let mut current = app.0.settings.write().await;
  let mut next = current.clone();
  next.subtitles.languages = req.languages;
  next.subtitles.prefer_sdh = req.prefer_sdh;
  settings::save(&app.0.path.join("settings.json"), &next)?;
  *current = next;
  Ok(Json(SubtitleSettingsView::new(
    app.0.subtitles_configured,
    &current.subtitles,
  )))
}

#[derive(Deserialize)]
struct SubtitleSearch {
  id: String,
  path: PathBuf,
  locale: String,
  query: Option<String>,
  page: Option<u16>,
}

async fn search_subtitles(
  State(app): State<App>,
  Json(req): Json<SubtitleSearch>,
) -> Result<Json<subtitles::SearchResults>> {
  let query = req
    .query
    .as_deref()
    .map(str::trim)
    .filter(|query| !query.is_empty());
  if query.is_some_and(|query| query.chars().count() < 3 || query.len() > 500) {
    return Err(ApiError::bad("subtitleQueryLength"));
  }
  let details = app.0.details.read().await.get(&req.id).cloned();
  let (context, root) = {
    let snapshot = app.0.snapshot.read().await;
    let (work, file) = indexed_file(&snapshot.1, &req.id, &req.path)?;
    if file.partial {
      return Err(ApiError::conflict("downloadIncomplete"));
    }
    let kind = details.as_ref().map_or(work.kind, |details| details.kind);
    let tmdb_id = details
      .as_ref()
      .and_then(Details::tmdb_reference)
      .filter(|reference| reference.series == kind.is_series())
      .and_then(|reference| reference.id.parse().ok());
    let context = subtitles::SearchContext {
      video: file.file.clone(),
      title: details
        .as_ref()
        .map_or_else(|| work.title.clone(), |details| details.title.clone()),
      filename_title: work.title.clone(),
      year: details
        .as_ref()
        .and_then(|details| details.year)
        .or(work.year),
      tmdb_id,
      episode: file.episode.clone(),
      series: kind.is_series(),
      extra: file.extra,
      fps: file
        .media
        .as_ref()
        .and_then(|media| {
          media
            .tracks
            .iter()
            .find(|track| track.kind == crate::probe::TrackKind::Video)
        })
        .and_then(|track| track.frame_rate),
    };
    (context, snapshot.1.sources[file.source].source.path.clone())
  };
  verify_subtitle_video(&root, &context.video)?;
  let mut service = app.0.subtitles.lock().await;
  let preferences = app.0.settings.read().await.subtitles.clone();
  let languages = preferences.languages(&req.locale);
  let results = service
    .search(
      &preferences,
      &context,
      &languages,
      query,
      req.page.unwrap_or(1).clamp(1, 5),
    )
    .await
    .map_err(subtitle_error)?;
  Ok(Json(results))
}

fn verify_subtitle_video(root: &FilePath, file: &library::LocalFile) -> Result<()> {
  catalog::contained_file(root, &file.path)
    .map_err(|_| ApiError::missing("subtitleVideoUnavailable"))?;
  if !subtitles::current_file(file) {
    return Err(ApiError::conflict("subtitleVideoChanged"));
  }
  Ok(())
}

#[derive(Deserialize)]
struct SubtitleDownload {
  id: String,
  path: PathBuf,
  file_id: u64,
}

#[derive(Serialize)]
struct SavedSubtitle {
  path: PathBuf,
  managed: bool,
  quota: Option<subtitles::Quota>,
}

async fn download_subtitle(
  State(app): State<App>,
  Json(req): Json<SubtitleDownload>,
) -> Result<Json<SavedSubtitle>> {
  let mut service = app.0.subtitles.lock().await;
  let account = app
    .0
    .settings
    .read()
    .await
    .subtitles
    .account
    .clone()
    .ok_or_else(|| subtitle_error(subtitles::Error::Connect))?;
  let (video, root) = {
    let snapshot = app.0.snapshot.read().await;
    let (_, file) = indexed_file(&snapshot.1, &req.id, &req.path)?;
    if file.partial {
      return Err(ApiError::conflict("downloadIncomplete"));
    }
    (
      file.file.clone(),
      snapshot.1.sources[file.source].source.path.clone(),
    )
  };
  verify_subtitle_video(&root, &video)?;
  let cache = app.0.path.join("subtitles");
  {
    let snapshot = app.0.snapshot.read().await;
    if let Some(saved) = snapshot.0.downloaded_subtitle(&video, req.file_id)
      && subtitles::current_file(saved)
      && (catalog::contained_file(&root, &saved.path).is_ok()
        || catalog::contained_file(&cache, &saved.path).is_ok())
    {
      return Ok(Json(SavedSubtitle {
        path: saved.path.clone(),
        managed: saved.path.starts_with(&cache),
        quota: None,
      }));
    }
  }
  let candidate = service
    .candidate(&video, req.file_id)
    .ok_or_else(|| ApiError::conflict("subtitleSearchAgain"))?;
  let payload = service
    .download(&account, &candidate)
    .await
    .map_err(subtitle_error)?;
  let _scan_gate = app.0.scan_gate.lock().await;
  let sources = app.0.settings.read().await.sources.clone();
  let mut snapshot = app.0.snapshot.write().await;
  let (_, latest) = indexed_file(&snapshot.1, &req.id, &req.path)?;
  if latest.file != video || snapshot.1.sources[latest.source].source.path != root {
    return Err(ApiError::conflict("subtitleVideoChanged"));
  }
  verify_subtitle_video(&root, &video)?;
  let directory = subtitles::subtitle_directory(&video.path, &root)
    .map_err(|_| ApiError::conflict("subtitleVideoChanged"))?;
  let saved = match subtitles::store(&video.path, &directory, &candidate, &payload) {
    Ok(file) => file,
    Err(_) => {
      std::fs::create_dir_all(&cache).map_err(|_| ApiError::conflict("subtitleSaveError"))?;
      subtitles::store(&video.path, &cache, &candidate, &payload)
        .map_err(|_| ApiError::conflict("subtitleSaveError"))?
    }
  };
  let mut index = snapshot.0.clone();
  let path = saved.path.clone();
  index.record_subtitle(
    video,
    req.file_id,
    Companion {
      language: language::embedded(Some(&candidate.language), None),
      file: saved,
      subtitle: true,
      association: Some(Association::Filename),
      forced: candidate.forced,
      hearing_impaired: candidate.hearing_impaired,
    },
  );
  if settings::save(&app.0.path.join("index.json"), &index).is_err() {
    if let Some(saved) = index.downloaded_subtitle(&latest.file, req.file_id)
      && subtitles::current_file(saved)
    {
      let _ = std::fs::remove_file(&saved.path);
    }
    return Err(ApiError::conflict("subtitleSaveError"));
  }
  *snapshot = (index.clone(), index.library(&sources));
  Ok(Json(SavedSubtitle {
    managed: path.starts_with(&cache),
    path,
    quota: Some(payload.quota),
  }))
}

#[derive(Deserialize)]
struct SearchRequest {
  title: String,
  series: bool,
  provider: Provider,
}

async fn search(
  State(app): State<App>,
  Json(req): Json<SearchRequest>,
) -> Result<Json<Vec<Candidate>>> {
  let token = app.0.settings.read().await.tmdb_token();
  let found = metadata::search(
    &app.0.client,
    req.provider,
    token.as_deref(),
    &req.title,
    req.series,
    metadata::Lookup::Interactive,
  )
  .await
  .map_err(ApiError::external)?;
  Ok(Json(found))
}

#[derive(Deserialize)]
struct Choice {
  id: String,
  reference: Reference,
}
async fn choose(State(app): State<App>, Json(req): Json<Choice>) -> Result<StatusCode> {
  app.require_work(&req.id).await?;
  let token = app.0.settings.read().await.tmdb_token();
  let details = metadata::details(
    &app.0.client,
    token.as_deref(),
    &req.reference,
    metadata::Lookup::Interactive,
  )
  .await
  .map_err(ApiError::external)?;
  app.store_details(req.id.clone(), details, true).await?;
  app
    .0
    .lookup_report
    .write()
    .await
    .review
    .retain(|id| id != &req.id);
  Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Edit {
  id: String,
  details: Details,
}
async fn edit(State(app): State<App>, Json(mut req): Json<Edit>) -> Result<StatusCode> {
  app.require_work(&req.id).await?;
  req
    .details
    .validate()
    .map_err(|error| ApiError::bad(error.to_string()))?;
  (req.details.reference, req.details.tmdb_id) = {
    let snapshot = app.0.snapshot.read().await;
    let saved = app.0.details.read().await;
    metadata::visible_details(&snapshot.1, &saved)
      .get(req.id.as_str())
      .map_or((None, None), |details| {
        (details.reference.clone(), details.tmdb_id)
      })
  };
  app.store_details(req.id, req.details, true).await?;
  Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct FillRequest {
  provider: Provider,
}

#[derive(Default, Serialize)]
struct LookupReport {
  total: usize,
  done: usize,
  matched: usize,
  review: Vec<String>,
}

#[derive(Deserialize)]
struct SeasonRequest {
  id: String,
  season: u16,
  locale: String,
}

async fn season(
  State(app): State<App>,
  Json(req): Json<SeasonRequest>,
) -> Result<Json<Vec<metadata::EpisodeDetails>>> {
  let token = app.0.settings.read().await.tmdb_token();
  let Some(token) = token else {
    return Ok(Json(Vec::new()));
  };
  let id = {
    let snapshot = app.0.snapshot.read().await;
    let data = app.0.details.read().await;
    let valid_season = snapshot
      .1
      .works
      .iter()
      .find(|work| work.id == req.id)
      .is_some_and(|work| {
        work.files.iter().any(|file| {
          file
            .episode
            .as_ref()
            .is_some_and(|episode| episode.season == req.season)
        })
      });
    if !valid_season {
      return Err(ApiError::missing("Season not found"));
    }
    metadata::visible_details(&snapshot.1, &data)
      .get(req.id.as_str())
      .and_then(|details| details.tmdb_reference())
      .filter(|reference| reference.series)
      .and_then(|reference| reference.id.parse::<u64>().ok())
  };
  let Some(id) = id else {
    return Ok(Json(Vec::new()));
  };
  let locale = if req.locale == "pt" { "pt-BR" } else { "en-US" };
  let key = (id, req.season, locale.to_owned());
  if let Some(episodes) = app.0.seasons.read().await.get(&key).cloned() {
    return Ok(Json(episodes));
  }
  let episodes = metadata::season(&app.0.client, &token, id, req.season, locale)
    .await
    .map_err(ApiError::external)?;
  app.0.seasons.write().await.insert(key, episodes.clone());
  Ok(Json(episodes))
}
async fn fill(State(app): State<App>, Json(req): Json<FillRequest>) -> Result<StatusCode> {
  let token = app.0.settings.read().await.tmdb_token();
  if req.provider == Provider::Tmdb && token.is_none() {
    return Err(ApiError::bad("Configure TMDB in Settings"));
  }
  if app.0.filling.swap(true, Ordering::Relaxed) {
    return Err(ApiError::conflict("A metadata lookup is running"));
  }
  let mut previous = app.0.lookup_error.write().await;
  *previous = None;
  drop(previous);
  *app.0.lookup_report.write().await = LookupReport::default();
  tokio::spawn(async move {
    let queue = {
      let snapshot = app.0.snapshot.read().await;
      let details = app.0.details.read().await;
      let visible = metadata::visible_details(&snapshot.1, &details);
      snapshot
        .1
        .works
        .iter()
        .filter_map(|work| {
          let existing = visible.get(work.id.as_str());
          if existing.is_some_and(|details| {
            req.provider != Provider::Tmdb
              || (details.tmdb_reference().is_some()
                && (work.local_cover || details.poster_url.is_some()))
          }) {
            return None;
          }
          let title = existing.map_or(&work.title, |details| &details.title);
          let year = existing.and_then(|details| details.year).or(work.year);
          let kind = existing.map_or(work.kind, |details| details.kind);
          let reference = existing
            .filter(|_| req.provider == Provider::Tmdb)
            .and_then(|details| details.tmdb_reference());
          Some((
            work.id.clone(),
            title.clone(),
            work.title.clone(),
            year,
            kind.is_series(),
            reference,
          ))
        })
        .collect::<Vec<_>>()
    };
    app.0.lookup_report.write().await.total = queue.len();
    for (id, title, local_title, year, series, reference) in queue {
      let result = async {
        let mut reference = reference;
        if reference.is_none() {
          let found = metadata::search(
            &app.0.client,
            req.provider,
            token.as_deref(),
            &title,
            series,
            metadata::Lookup::Batch,
          )
          .await?;
          reference = metadata::confident(&found, &title, year)
            .or_else(|| metadata::confident(&found, &local_title, year));
          if reference.is_none() && library::key(&title) != library::key(&local_title) {
            let found = metadata::search(
              &app.0.client,
              req.provider,
              token.as_deref(),
              &local_title,
              series,
              metadata::Lookup::Batch,
            )
            .await?;
            reference = metadata::confident(&found, &local_title, year);
          }
        }
        if let Some(reference) = reference {
          let details = metadata::details(
            &app.0.client,
            token.as_deref(),
            &reference,
            metadata::Lookup::Batch,
          )
          .await?;
          app.store_details(id.clone(), details, false).await?;
          return Ok::<_, anyhow::Error>(true);
        }
        Ok(false)
      }
      .await;
      let mut report = app.0.lookup_report.write().await;
      report.done += 1;
      match result {
        Ok(true) => report.matched += 1,
        Ok(false) => report.review.push(id),
        Err(error) => {
          report.review.push(id);
          drop(report);
          *app.0.lookup_error.write().await = Some(format!("{error:#}"));
          let limited = error.downcast_ref::<reqwest::Error>().is_some_and(|error| {
            error
              .status()
              .is_none_or(|code| matches!(code.as_u16(), 401 | 403 | 429))
          }) || error.to_string().contains("maxlag");
          if limited {
            break;
          }
          tokio::time::sleep(Duration::from_millis(850)).await;
          continue;
        }
      }
      drop(report);
      tokio::time::sleep(Duration::from_millis(850)).await;
    }
    app.0.filling.store(false, Ordering::Relaxed);
  });
  Ok(StatusCode::ACCEPTED)
}

async fn check_update(State(app): State<App>, Json(_): Json<serde_json::Value>) -> StatusCode {
  app.start_update_check();
  StatusCode::ACCEPTED
}

async fn install_update(
  State(app): State<App>,
  Json(_): Json<serde_json::Value>,
) -> Result<StatusCode> {
  app.start_install().await?;
  Ok(StatusCode::ACCEPTED)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn filling_a_missing_poster_preserves_the_existing_title_record() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let app = App::load(data.path().to_path_buf(), "127.0.0.1:8725")?;
    let id = "movie-local-2004";
    let current = Details {
      title: "My edited title".into(),
      year: Some(2004),
      kind: library::Kind::Movie,
      directors: vec!["My research".into()],
      original_language: None,
      poster_url: None,
      letterboxd_url: Some("https://letterboxd.com/film/local/".into()),
      reference: None,
      tmdb_id: None,
    };
    app.store_details(id.into(), current.clone(), true).await?;
    let match_from_tmdb = Details {
      title: "Provider title".into(),
      poster_url: Some("https://image.tmdb.org/t/p/w500/example.jpg".into()),
      reference: Some(Reference {
        provider: Provider::Tmdb,
        id: "123".into(),
        series: false,
      }),
      ..current.clone()
    };
    app.store_details(id.into(), match_from_tmdb, false).await?;

    let stored = app.0.details.read().await;
    let record = &stored[id];
    assert_eq!(record.title, current.title);
    assert_eq!(record.directors, current.directors);
    assert_eq!(record.letterboxd_url, current.letterboxd_url);
    assert!(record.poster_url.is_some());
    Ok(())
  }

  #[tokio::test]
  async fn external_links_open_the_home_page_without_exposing_the_catalog() -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let host = listener.local_addr()?.to_string();
    let app = App::load(data.path().to_path_buf(), &host)?;
    let server = tokio::spawn(async move { axum::serve(listener, app.router()).await });
    let client = reqwest::Client::builder().no_proxy().build()?;
    let navigate = |path: &str, destination: &str| {
      client
        .get(format!("http://{host}{path}"))
        .header("sec-fetch-site", "cross-site")
        .header("sec-fetch-mode", "navigate")
        .header("sec-fetch-dest", destination)
    };
    assert_eq!(
      navigate("/", "document").send().await?.status(),
      StatusCode::OK
    );
    assert_eq!(
      navigate("/api/library", "document").send().await?.status(),
      StatusCode::FORBIDDEN
    );
    assert_eq!(
      navigate("/", "iframe").send().await?.status(),
      StatusCode::FORBIDDEN
    );
    server.abort();
    Ok(())
  }
}
