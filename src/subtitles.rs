use crate::{
  library::{self, Episode, LocalFile},
  settings::SavedSecret,
};
use anyhow::Context;
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
  collections::{BTreeMap, HashSet, VecDeque},
  fs::{self, File},
  io::{ErrorKind, Read, Seek, SeekFrom, Write},
  path::{Path, PathBuf},
  time::Duration,
};

const API_HOST: &str = "api.opensubtitles.com";
const VIP_HOST: &str = "vip-api.opensubtitles.com";
const HASH_BLOCK: usize = 64 * 1024;
const MAX_SUBTITLE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
  pub languages: Vec<String>,
  pub prefer_sdh: bool,
  pub account: Option<Account>,
}

impl Preferences {
  pub fn languages(&self, locale: &str) -> Vec<String> {
    if !self.languages.is_empty() {
      self.languages.clone()
    } else if locale.eq_ignore_ascii_case("pt") || locale.eq_ignore_ascii_case("pt-BR") {
      vec!["pt-br".into(), "en".into()]
    } else {
      vec!["en".into()]
    }
  }
}

pub fn valid_languages(languages: &[String]) -> bool {
  !languages.is_empty()
    && languages.len() <= 10
    && languages.iter().all(|language| {
      let parts = language.split('-').collect::<Vec<_>>();
      matches!(parts.as_slice(), [first] if (2..=3).contains(&first.len()))
        || matches!(parts.as_slice(), [first, second] if first.len() == 2 && second.len() == 2)
    })
    && languages.iter().all(|code| {
      code
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
    })
    && languages.iter().collect::<HashSet<_>>().len() == languages.len()
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Account {
  pub username: String,
  pub password: SavedSecret,
}

#[derive(Debug)]
pub enum Error {
  Unavailable,
  Connect,
  Credentials,
  Key,
  Limit,
  Quota,
  Removed,
  Provider,
  Format,
}

impl Error {
  pub fn code(&self) -> &'static str {
    match self {
      Self::Unavailable => "subtitleUnavailable",
      Self::Connect => "subtitleConnectRequired",
      Self::Credentials => "subtitleCredentials",
      Self::Key => "subtitleKeyRejected",
      Self::Limit => "subtitleRateLimit",
      Self::Quota => "subtitleQuotaExceeded",
      Self::Removed => "subtitleRemoved",
      Self::Provider => "subtitleProviderError",
      Self::Format => "subtitleFormat",
    }
  }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Deserialize)]
pub struct Session {
  token: String,
  base_url: String,
}

pub struct Service {
  client: Client,
  key: Option<String>,
  session: Option<Session>,
  searches: VecDeque<SearchHistory>,
}

struct SearchHistory {
  video: LocalFile,
  query: Option<String>,
  parameters: BTreeMap<&'static str, String>,
  candidates: Vec<Candidate>,
}

#[derive(Clone)]
pub struct SearchContext {
  pub video: LocalFile,
  pub title: String,
  pub filename_title: String,
  pub year: Option<u16>,
  pub tmdb_id: Option<u64>,
  pub episode: Option<Episode>,
  pub series: bool,
  pub extra: bool,
  pub fps: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
  Unverified,
  Release,
  File,
}

#[derive(Clone, Serialize)]
pub struct Candidate {
  pub file_id: u64,
  pub name: String,
  pub release: String,
  pub language: String,
  pub fps: Option<f64>,
  pub downloads: u64,
  pub hearing_impaired: bool,
  pub forced: bool,
  pub translated: bool,
  pub evidence: Match,
}

#[derive(Serialize)]
pub struct SearchResults {
  pub candidates: Vec<Candidate>,
  pub next_page: Option<u16>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SearchReply {
  total_pages: u16,
  data: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
  attributes: Option<Attributes>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Attributes {
  language: Option<String>,
  release: Option<String>,
  download_count: Option<u64>,
  hearing_impaired: Option<bool>,
  foreign_parts_only: Option<bool>,
  ai_translated: Option<bool>,
  machine_translated: Option<bool>,
  moviehash_match: Option<bool>,
  fps: Option<f64>,
  feature_details: Option<Feature>,
  files: Option<Vec<SubtitleFile>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Feature {
  feature_type: Option<String>,
  title: Option<String>,
  year: Option<u16>,
  tmdb_id: Option<u64>,
  parent_title: Option<String>,
  parent_tmdb_id: Option<u64>,
  season_number: Option<u16>,
  episode_number: Option<u16>,
}

#[derive(Deserialize)]
struct SubtitleFile {
  file_id: Option<u64>,
  file_name: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Quota {
  remaining: Option<u32>,
  reset_time_utc: Option<String>,
}

#[derive(Deserialize)]
struct Download {
  link: String,
  file_name: Option<String>,
  #[serde(flatten)]
  quota: Quota,
}

pub struct Payload {
  bytes: Vec<u8>,
  extension: String,
  pub quota: Quota,
}

impl Service {
  pub fn new() -> anyhow::Result<Self> {
    let key = std::env::var("CINEPHILE_OPENSUBTITLES_API_KEY")
      .ok()
      .filter(|key| !key.trim().is_empty())
      .or_else(|| option_env!("CINEPHILE_OPENSUBTITLES_API_KEY").map(str::to_owned))
      .filter(|key| !key.trim().is_empty());
    Ok(Self {
      client: Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("Cinephile v", env!("CARGO_PKG_VERSION")))
        .build()?,
      key,
      session: None,
      searches: VecDeque::new(),
    })
  }

  pub fn available(&self) -> bool {
    self.key.is_some()
  }

  fn request(&self, method: reqwest::Method, host: &str, path: &str) -> Result<RequestBuilder> {
    let key = self.key.as_deref().ok_or(Error::Unavailable)?;
    Ok(
      self
        .client
        .request(method, format!("https://{host}/api/v1/{path}"))
        .header("Api-Key", key.trim())
        .header("Accept", "application/json"),
    )
  }

  pub async fn login(&self, username: &str, password: &str) -> Result<Session> {
    let request = self
      .request(reqwest::Method::POST, API_HOST, "login")?
      .json(&serde_json::json!({ "username": username, "password": password }));
    let response = request.send().await.map_err(|_| Error::Provider)?;
    let session: Session = match response.status() {
      StatusCode::UNAUTHORIZED | StatusCode::BAD_REQUEST => return Err(Error::Credentials),
      status => response_json(response, status).await?,
    };
    if !matches!(session.base_url.as_str(), API_HOST | VIP_HOST) || session.token.is_empty() {
      return Err(Error::Provider);
    }
    Ok(session)
  }

  pub fn set_session(&mut self, session: Option<Session>) {
    self.session = session;
    self.searches.clear();
  }

  async fn authenticate(&mut self, account: &Account) -> Result<Session> {
    if let Some(session) = &self.session {
      return Ok(session.clone());
    }
    let password = account.password.read().map_err(|_| Error::Credentials)?;
    let session = self.login(&account.username, &password).await?;
    self.session = Some(session.clone());
    Ok(session)
  }

  async fn authenticated<T: DeserializeOwned>(
    &mut self,
    account: &Account,
    method: reqwest::Method,
    path: &str,
    build: impl Fn(RequestBuilder) -> RequestBuilder,
  ) -> Result<T> {
    for attempt in 0..2 {
      let session = self.authenticate(account).await?;
      let request = self
        .request(method.clone(), &session.base_url, path)?
        .bearer_auth(session.token);
      let response = build(request).send().await.map_err(|_| Error::Provider)?;
      let status = response.status();
      if status != StatusCode::UNAUTHORIZED {
        return response_json(response, status).await;
      }
      self.session = None;
      if attempt == 1 {
        return Err(Error::Credentials);
      }
    }
    unreachable!()
  }

  pub async fn search(
    &mut self,
    preferences: &Preferences,
    context: &SearchContext,
    languages: &[String],
    query: Option<&str>,
    page: u16,
  ) -> Result<SearchResults> {
    let account = preferences.account.as_ref().ok_or(Error::Connect)?;
    if !self.available() {
      return Err(Error::Unavailable);
    }
    let path = context.video.path.clone();
    let hash = tokio::task::spawn_blocking(move || moviehash(&path).ok().flatten())
      .await
      .ok()
      .flatten();
    let mut params = search_parameters(context, languages, query, page, hash.as_deref());
    let existing = self
      .searches
      .iter()
      .position(|search| search.video == context.video);
    if page > 1
      && let Some(search) = existing.and_then(|index| self.searches.get(index))
      && search.query.as_deref() == query
      && search.parameters.get("languages") == params.get("languages")
    {
      params = search.parameters.clone();
      params.insert("page", page.to_string());
    }
    let mut searches = vec![params.clone()];
    if page == 1 && !params.contains_key("moviehash_match") {
      if params.remove("moviehash").is_some() {
        searches.push(params.clone());
      }
      if params.remove("tmdb_id").is_some() || params.remove("parent_tmdb_id").is_some() {
        params.insert("query", context.title.to_lowercase());
        if context.episode.is_none()
          && let Some(year) = context.year
        {
          params.insert("year", year.to_string());
        }
        searches.push(params.clone());
      }
    }
    let mut candidates = Vec::new();
    let mut total_pages = 0;
    for search in searches {
      params = search;
      let reply: SearchReply = self
        .authenticated(account, reqwest::Method::GET, "subtitles", |request| {
          request.query(&params)
        })
        .await?;
      total_pages = reply.total_pages;
      candidates = rank(
        reply.data,
        context,
        languages,
        query,
        preferences.prefer_sdh,
      );
      if !candidates.is_empty() {
        break;
      }
    }
    let mut remembered = existing
      .and_then(|index| self.searches.remove(index))
      .map_or_else(Vec::new, |search| search.candidates);
    if page == 1 {
      remembered.clear();
    }
    remembered.extend(candidates.iter().cloned());
    remembered.truncate(500);
    self.searches.push_front(SearchHistory {
      video: context.video.clone(),
      query: query.map(str::to_owned),
      parameters: params,
      candidates: remembered,
    });
    self.searches.truncate(16);
    Ok(SearchResults {
      candidates,
      next_page: (page < total_pages && page < 5).then_some(page + 1),
    })
  }

  pub fn candidate(&self, video: &LocalFile, file_id: u64) -> Option<Candidate> {
    self
      .searches
      .iter()
      .find(|search| &search.video == video)?
      .candidates
      .iter()
      .find(|candidate| candidate.file_id == file_id)
      .cloned()
  }

  pub async fn download(&mut self, account: &Account, candidate: &Candidate) -> Result<Payload> {
    let download: Download = self
      .authenticated(account, reqwest::Method::POST, "download", |request| {
        request.json(&serde_json::json!({ "file_id": candidate.file_id }))
      })
      .await?;
    let url = Url::parse(&download.link).map_err(|_| Error::Provider)?;
    let extension = download
      .file_name
      .as_deref()
      .and_then(subtitle_extension)
      .or_else(|| {
        url
          .path_segments()?
          .next_back()
          .and_then(subtitle_extension)
      })
      .or_else(|| subtitle_extension(&candidate.name))
      .ok_or(Error::Format)?;
    let bytes = match self.fetch_file(url.clone()).await {
      Err(Error::Provider) => self.fetch_file(url).await?,
      result => result?,
    };
    if !looks_like_subtitle(&bytes, &extension) {
      return Err(Error::Format);
    }
    Ok(Payload {
      bytes,
      extension,
      quota: download.quota,
    })
  }

  async fn fetch_file(&self, mut url: Url) -> Result<Vec<u8>> {
    for _ in 0..4 {
      if !valid_download_url(&url) {
        return Err(Error::Provider);
      }
      let mut response = self
        .client
        .get(url.clone())
        .send()
        .await
        .map_err(|_| Error::Provider)?;
      if response.status().is_redirection() {
        let location = response
          .headers()
          .get(reqwest::header::LOCATION)
          .and_then(|value| value.to_str().ok())
          .ok_or(Error::Provider)?;
        url = url.join(location).map_err(|_| Error::Provider)?;
        continue;
      }
      status_result(response.status())?;
      let mut bytes = Vec::new();
      while let Some(chunk) = response.chunk().await.map_err(|_| Error::Provider)? {
        if bytes.len() + chunk.len() > MAX_SUBTITLE_BYTES {
          return Err(Error::Format);
        }
        bytes.extend_from_slice(&chunk);
      }
      return Ok(bytes);
    }
    Err(Error::Provider)
  }
}

fn valid_download_url(url: &Url) -> bool {
  url.scheme() == "https"
    && url.port().is_none()
    && url.username().is_empty()
    && url.password().is_none()
    && url
      .host_str()
      .is_some_and(|host| host == "opensubtitles.com" || host.ends_with(".opensubtitles.com"))
}

fn status_result(status: StatusCode) -> Result<()> {
  match status {
    status if status.is_success() => Ok(()),
    StatusCode::UNAUTHORIZED => Err(Error::Credentials),
    StatusCode::FORBIDDEN => Err(Error::Key),
    StatusCode::TOO_MANY_REQUESTS => Err(Error::Limit),
    StatusCode::NOT_ACCEPTABLE | StatusCode::PAYMENT_REQUIRED => Err(Error::Quota),
    StatusCode::NOT_FOUND | StatusCode::GONE => Err(Error::Removed),
    _ => Err(Error::Provider),
  }
}

async fn response_json<T: DeserializeOwned>(response: Response, status: StatusCode) -> Result<T> {
  status_result(status)?;
  response.json().await.map_err(|_| Error::Provider)
}

fn search_parameters(
  context: &SearchContext,
  languages: &[String],
  query: Option<&str>,
  page: u16,
  hash: Option<&str>,
) -> BTreeMap<&'static str, String> {
  let mut sorted = languages.to_vec();
  sorted.sort_unstable();
  let mut params = BTreeMap::from([("languages", sorted.join(","))]);
  if page > 1 {
    params.insert("page", page.to_string());
  }
  if let Some(hash) = hash {
    params.insert("moviehash", hash.into());
  }
  if let Some(query) = query {
    params.insert("query", query.to_lowercase());
  }
  if context.extra
    || context
      .episode
      .as_ref()
      .is_some_and(|episode| episode.numbers.len() != 1)
  {
    if query.is_none() && hash.is_some() {
      params.insert("moviehash_match", "only".into());
    } else if query.is_none() {
      params.insert("query", library::stem(&context.video.path).to_lowercase());
    }
    return params;
  }
  if let Some(episode) = &context.episode {
    params.insert("type", "episode".into());
    params.insert("season_number", episode.season.to_string());
    params.insert("episode_number", episode.numbers[0].to_string());
  } else if !context.series {
    params.insert("type", "movie".into());
    if query.is_none()
      && context.tmdb_id.is_none()
      && let Some(year) = context.year
    {
      params.insert("year", year.to_string());
    }
  }
  if query.is_none() {
    if let Some(id) = context
      .tmdb_id
      .filter(|_| !context.series || context.episode.is_some())
    {
      let parameter = if context.episode.is_some() {
        "parent_tmdb_id"
      } else {
        "tmdb_id"
      };
      params.insert(parameter, id.to_string());
    } else {
      let title = if context.title.chars().count() >= 3 {
        &context.title
      } else {
        &context.filename_title
      };
      if title.chars().count() >= 3 || hash.is_none() {
        params.insert("query", title.to_lowercase());
      }
    }
  }
  params
}

fn rank(
  results: Vec<SearchItem>,
  context: &SearchContext,
  languages: &[String],
  query: Option<&str>,
  prefer_sdh: bool,
) -> Vec<Candidate> {
  let mut candidates = Vec::new();
  let local_release = library::key(library::stem(&context.video.path));
  for attributes in results.into_iter().filter_map(|result| result.attributes) {
    let Some(language) = attributes.language.map(|code| code.to_ascii_lowercase()) else {
      continue;
    };
    if !languages.contains(&language) {
      continue;
    }
    let release = attributes.release.unwrap_or_default();
    let provider_match = attributes.moviehash_match == Some(true);
    let feature = attributes.feature_details.unwrap_or_default();
    let fps = attributes.fps.filter(|fps| fps.is_finite() && *fps > 0.0);
    for file in attributes.files.unwrap_or_default() {
      let Some(file_id) = file.file_id.filter(|id| *id > 0) else {
        continue;
      };
      // Search results can contain release labels without a downloadable filename or format.
      let name = file
        .file_name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
          if release.is_empty() {
            feature.title.clone().unwrap_or_else(|| file_id.to_string())
          } else {
            release.clone()
          }
        });
      let release_matches = !local_release.is_empty()
        && (release_key(&name) == local_release || release_key(&release) == local_release);
      if !matches_context(context, &feature, provider_match, release_matches, query) {
        continue;
      }
      let fps_matches = context
        .fps
        .zip(fps)
        .is_none_or(|(local, remote)| (local - remote).abs() < 0.05);
      let evidence = if provider_match {
        Match::File
      } else if release_matches && fps_matches {
        Match::Release
      } else {
        Match::Unverified
      };
      candidates.push(Candidate {
        file_id,
        name,
        release: release.clone(),
        language: language.clone(),
        fps,
        downloads: attributes.download_count.unwrap_or_default(),
        hearing_impaired: attributes.hearing_impaired.unwrap_or_default(),
        forced: attributes.foreign_parts_only.unwrap_or_default(),
        translated: attributes.ai_translated == Some(true)
          || attributes.machine_translated == Some(true),
        evidence,
      });
    }
  }
  candidates.sort_by_cached_key(|candidate| {
    let priority = languages
      .iter()
      .position(|lang| lang == &candidate.language)
      .unwrap_or(languages.len());
    (
      candidate.evidence != Match::File,
      priority,
      candidate.forced,
      candidate.translated,
      std::cmp::Reverse(candidate.evidence),
      candidate.hearing_impaired != prefer_sdh,
      std::cmp::Reverse(candidate.downloads),
      candidate.file_id,
    )
  });
  let mut seen = HashSet::new();
  candidates.retain(|candidate| seen.insert(candidate.file_id));
  candidates
}

fn release_key(name: &str) -> String {
  let path = Path::new(name);
  if library::is_video(&library::extension(path)) || subtitle_extension(name).is_some() {
    library::key(library::stem(path))
  } else {
    library::key(name)
  }
}

fn matches_context(
  context: &SearchContext,
  feature: &Feature,
  provider_match: bool,
  release_matches: bool,
  query: Option<&str>,
) -> bool {
  if context.extra {
    return provider_match || release_matches;
  }
  let (name, tmdb, expected_type) = if let Some(episode) = &context.episode {
    if feature
      .season_number
      .is_some_and(|number| number != episode.season)
      || feature
        .episode_number
        .is_some_and(|number| !episode.numbers.contains(&number))
      || (episode.numbers.len() != 1 && !provider_match && !release_matches)
      || (!provider_match
        && !release_matches
        && (feature.episode_number.is_none() || feature.season_number.is_none()))
    {
      return false;
    }
    (
      feature.parent_title.as_deref(),
      feature.parent_tmdb_id,
      "episode",
    )
  } else {
    if query.is_none()
      && context
        .year
        .zip(feature.year)
        .is_some_and(|(local, remote)| local != remote)
      && !provider_match
      && !context
        .tmdb_id
        .zip(feature.tmdb_id)
        .is_some_and(|(local, remote)| local == remote)
    {
      return false;
    }
    (feature.title.as_deref(), feature.tmdb_id, "movie")
  };
  if feature
    .feature_type
    .as_deref()
    .is_some_and(|kind| !kind.eq_ignore_ascii_case(expected_type))
  {
    return false;
  }
  if let Some((expected, actual)) = context.tmdb_id.zip(tmdb)
    && (expected == actual || query.is_none())
  {
    return expected == actual;
  }
  if provider_match || release_matches {
    return true;
  }
  name.is_some_and(|name| {
    let key = library::key(name);
    [
      Some(context.title.as_str()),
      Some(context.filename_title.as_str()),
      query,
    ]
    .into_iter()
    .flatten()
    .any(|title| !key.is_empty() && key == library::key(title))
  })
}

fn moviehash(path: &Path) -> std::io::Result<Option<String>> {
  let mut file = File::open(path)?;
  let size = file.metadata()?.len();
  if size < (2 * HASH_BLOCK) as u64 {
    return Ok(None);
  }
  let mut chunk = vec![0; HASH_BLOCK];
  let mut hash = size;
  for offset in [0, size - HASH_BLOCK as u64] {
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut chunk)?;
    for &word in chunk.as_chunks::<8>().0 {
      hash = hash.wrapping_add(u64::from_le_bytes(word));
    }
  }
  Ok(Some(format!("{hash:016x}")))
}

fn subtitle_extension(name: &str) -> Option<String> {
  let extension = library::extension(Path::new(name));
  matches!(extension.as_str(), "srt" | "ass" | "ssa" | "vtt").then_some(extension)
}

fn looks_like_subtitle(bytes: &[u8], extension: &str) -> bool {
  let encoding = encoding_rs::Encoding::for_bom(bytes)
    .map_or(encoding_rs::WINDOWS_1252, |(encoding, _)| encoding);
  let (text, _, _) = encoding.decode(bytes);
  if text.trim_start().starts_with('<') || text.contains('\0') {
    return false;
  }
  match extension {
    "srt" => text.lines().any(|line| {
      line.split_once(" --> ").is_some_and(|(start, end)| {
        start.contains(':')
          && end.contains(':')
          && start
            .trim_start()
            .starts_with(|char: char| char.is_ascii_digit())
      })
    }),
    "ass" | "ssa" => text
      .lines()
      .any(|line| line.trim().eq_ignore_ascii_case("[Events]")),
    "vtt" => text.trim_start().starts_with("WEBVTT"),
    _ => false,
  }
}

pub fn store(
  video: &Path,
  destination: &Path,
  candidate: &Candidate,
  payload: &Payload,
) -> anyhow::Result<LocalFile> {
  let stem = video.file_stem().context("The video has no file name")?;
  let language = match candidate.language.as_str() {
    "pt-br" => "pt-BR",
    "pt-pt" => "pt-PT",
    code => code,
  };
  let mut temporary = tempfile::NamedTempFile::new_in(destination)?;
  temporary.write_all(&payload.bytes)?;
  let metadata = temporary.as_file().metadata()?;
  for copy in 1..=99 {
    let mut name = stem.to_owned();
    name.push(format!(".{language}"));
    if candidate.forced {
      name.push(".forced");
    }
    if candidate.hearing_impaired {
      name.push(".sdh");
    }
    if copy > 1 {
      name.push(format!(".{copy}"));
    }
    name.push(format!(".{}", payload.extension));
    let path = destination.join(name);
    match temporary.persist_noclobber(&path) {
      Ok(_) => {
        return Ok(LocalFile::new(
          path,
          metadata.len(),
          metadata.modified().ok(),
        ));
      }
      Err(error) if error.error.kind() == ErrorKind::AlreadyExists => temporary = error.file,
      Err(error) => return Err(error.error.into()),
    }
  }
  anyhow::bail!("No available name for the subtitle")
}

pub fn current_file(file: &LocalFile) -> bool {
  fs::metadata(&file.path).is_ok_and(|metadata| {
    metadata.is_file()
      && LocalFile::new(file.path.clone(), metadata.len(), metadata.modified().ok()) == *file
  })
}

pub fn subtitle_directory(video: &Path, root: &Path) -> anyhow::Result<PathBuf> {
  let parent = video.parent().context("The video has no folder")?;
  anyhow::ensure!(
    parent.canonicalize()?.starts_with(root.canonicalize()?),
    "Subtitle folder outside the library"
  );
  Ok(parent.to_owned())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn moviehash_uses_file_size_and_both_blocks() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("sample.mkv");
    let mut data = vec![0; HASH_BLOCK * 3];
    data[0] = 1;
    data[HASH_BLOCK] = 255;
    data[HASH_BLOCK * 2] = 3;
    fs::write(&path, data)?;
    assert_eq!(moviehash(&path)?.as_deref(), Some("0000000000030004"));
    fs::write(&path, b"short")?;
    assert_eq!(moviehash(&path)?, None);
    Ok(())
  }

  #[test]
  fn recommends_file_matches_without_showing_other_films() -> anyhow::Result<()> {
    let context = SearchContext {
      video: LocalFile::new("Example.Film.2004.BluRay.mkv".into(), 0, None),
      title: "Example Film".into(),
      filename_title: "Example Film".into(),
      year: Some(2004),
      tmdb_id: Some(10),
      episode: None,
      series: false,
      extra: false,
      fps: Some(23.976),
    };
    let reply: SearchReply = serde_json::from_value(serde_json::json!({
      "data": [
        { "attributes": {
          "language": "pt-br", "release": "Unrelated", "moviehash_match": true,
          "feature_details": { "title": "Unrelated", "tmdb_id": 20 },
          "files": [{ "file_name": "Unrelated.srt", "file_id": 20 }]
        } },
        { "attributes": {
          "language": "pt-BR", "fps": 23.976,
          "feature_details": { "title": "Example Film", "tmdb_id": 10 },
          "files": [{ "file_name": "Example.Film.2004.BluRay", "file_id": 31 }]
        } },
        { "attributes": {
          "language": "en", "moviehash_match": true,
          "files": [{ "file_id": 40 }]
        } }
      ]
    }))?;
    let found = rank(
      reply.data,
      &context,
      &["pt-br".into(), "en".into()],
      None,
      false,
    );
    assert_eq!(
      found.iter().map(|item| item.file_id).collect::<Vec<_>>(),
      [40, 31]
    );
    assert!(found[0].evidence == Match::File && found[1].evidence == Match::Release);
    assert_eq!(found[1].language, "pt-br");
    Ok(())
  }

  #[test]
  fn saving_a_subtitle_preserves_an_existing_sidecar() -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    let original = directory.path().join("Sample.pt-BR.srt");
    fs::write(&original, b"existing subtitle")?;
    let candidate = Candidate {
      file_id: 1,
      name: "new.srt".into(),
      release: String::new(),
      language: "pt-br".into(),
      fps: None,
      downloads: 0,
      hearing_impaired: false,
      forced: false,
      translated: false,
      evidence: Match::File,
    };
    let payload = Payload {
      bytes: b"1\n00:00:01,000 --> 00:00:02,000\nSample subtitle\n".to_vec(),
      extension: "srt".into(),
      quota: Quota {
        remaining: None,
        reset_time_utc: None,
      },
    };
    assert!(looks_like_subtitle(&payload.bytes, &payload.extension));
    let saved = store(
      Path::new("Sample.mkv"),
      directory.path(),
      &candidate,
      &payload,
    )?;
    assert_eq!(saved.path, directory.path().join("Sample.pt-BR.2.srt"));
    assert_eq!(fs::read(&original)?, b"existing subtitle");
    assert_eq!(fs::read(saved.path)?, payload.bytes);
    Ok(())
  }
}
