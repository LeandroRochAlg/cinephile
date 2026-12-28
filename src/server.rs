use crate::{
  catalog::{self, Index, Library},
  library,
  metadata::{self, Candidate, Details, Provider, Reference},
  player::{self, Player},
  settings::{self, Settings, Source},
  updater,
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
  path::PathBuf,
  sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
  },
  time::Duration,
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
    let settings: Settings = settings::load(&path.join("settings.json"))?;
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
        "/preferences.js",
        get(|| async {
          asset(
            "text/javascript; charset=utf-8",
            include_str!("../web/preferences.js"),
          )
        }),
      )
      .route("/api/library", get(library_data))
      .route("/api/status", get(status))
      .route("/api/scan", post(rescan))
      .route("/api/settings", get(settings_view).post(change_settings))
      .route("/api/cover/{id}", get(cover))
      .route("/api/play", post(play))
      .route("/api/metadata/search", post(search))
      .route("/api/metadata/choose", post(choose))
      .route("/api/metadata/edit", post(edit))
      .route("/api/metadata/fill", post(fill))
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
    details: Details,
    overwrite: bool,
  ) -> anyhow::Result<()> {
    let mut data = self.0.details.write().await;
    if !overwrite && data.contains_key(&id) {
      return Ok(());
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
  if headers
    .get(header::HOST)
    .and_then(|value| value.to_str().ok())
    != Some(&app.0.host)
    || headers
      .get(header::ORIGIN)
      .is_some_and(|value| value.as_bytes() != app.0.origin.as_bytes())
    || headers
      .get("sec-fetch-site")
      .is_some_and(|value| value == "cross-site")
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
        "tmdb_configured": settings.tmdb_token().is_some(), "players": player::availability(&settings), "updates": settings.updates}),
  )
}

#[derive(Deserialize)]
struct SettingsRequest {
  sources: Vec<Source>,
  ffprobe: Option<PathBuf>,
  vlc: Option<PathBuf>,
  mpc: Option<PathBuf>,
  tmdb_token: Option<String>,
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
  let tmdb_token = req.tmdb_token.map_or_else(
    || current.tmdb_token.clone(),
    |token| (!token.trim().is_empty()).then(|| token.trim().to_string()),
  );
  let mut next = Settings {
    sources: req.sources,
    ffprobe: req.ffprobe,
    vlc: req.vlc,
    mpc: req.mpc,
    tmdb_token,
    updates: req.updates,
  };
  next
    .validate()
    .map_err(|error| ApiError::bad(error.to_string()))?;
  let needs_scan = next.sources != current.sources || next.ffprobe != current.ffprobe;
  let changed_updates = next.updates != current.updates && next.updates != updater::Policy::Off;
  settings::save(&app.0.path.join("settings.json"), &next)?;
  *current = next.clone();
  drop(current);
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
}

async fn play(State(app): State<App>, Json(req): Json<PlayRequest>) -> Result<StatusCode> {
  let snapshot = app.0.snapshot.read().await;
  let file = snapshot
    .1
    .works
    .iter()
    .find(|work| work.id == req.id)
    .and_then(|work| work.files.iter().find(|file| file.file.path == req.path))
    .ok_or_else(|| ApiError::missing("Video file is not indexed"))?;
  let root = snapshot.1.sources[file.source].source.path.clone();
  drop(snapshot);
  let settings = app.0.settings.read().await.clone();
  let path = catalog::contained_file(&root, &req.path)
    .map_err(|_| ApiError::missing("Video file is unavailable"))?;
  player::launch(req.player, &settings, &path)?;
  Ok(StatusCode::NO_CONTENT)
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
  app.store_details(req.id, details, true).await?;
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
  req.details.reference = {
    let snapshot = app.0.snapshot.read().await;
    let saved = app.0.details.read().await;
    metadata::visible_details(&snapshot.1, &saved)
      .get(req.id.as_str())
      .and_then(|details| details.reference.clone())
  };
  app.store_details(req.id, req.details, true).await?;
  Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct FillRequest {
  provider: Provider,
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
  tokio::spawn(async move {
    let queue = {
      let snapshot = app.0.snapshot.read().await;
      let details = app.0.details.read().await;
      let visible = metadata::visible_details(&snapshot.1, &details);
      snapshot
        .1
        .works
        .iter()
        .filter(|work| work.year.is_some() && !visible.contains_key(work.id.as_str()))
        .map(|work| {
          (
            work.id.clone(),
            work.title.clone(),
            work.year,
            work.kind.is_series(),
          )
        })
        .collect::<Vec<_>>()
    };
    for (id, title, year, series) in queue {
      let result = async {
        let found = metadata::search(
          &app.0.client,
          req.provider,
          token.as_deref(),
          &title,
          series,
          metadata::Lookup::Batch,
        )
        .await?;
        if let Some(reference) = metadata::confident(&found, &title, year) {
          let details = metadata::details(
            &app.0.client,
            token.as_deref(),
            &reference,
            metadata::Lookup::Batch,
          )
          .await?;
          app.store_details(id, details, false).await?;
        }
        Ok::<_, anyhow::Error>(())
      }
      .await;
      if let Err(error) = result {
        *app.0.lookup_error.write().await = Some(format!("{error:#}"));
        break;
      }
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
