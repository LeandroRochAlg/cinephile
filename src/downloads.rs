use crate::{
  library,
  settings::{DownloadSettings, Source},
};
use anyhow::{Context, ensure};
use reqwest::{Client, Url, header};
use serde::{Deserialize, Serialize};
use std::{
  collections::BTreeMap,
  path::{Component, Path},
  time::Duration,
};

#[derive(Clone, Serialize)]
pub struct FileProgress {
  pub percent: f64,
  pub total: u64,
}

#[derive(Default, Clone, Serialize)]
pub struct Snapshot {
  pub files: BTreeMap<String, FileProgress>,
  pub unavailable: bool,
}

#[derive(Deserialize)]
struct Torrent {
  hash: String,
  save_path: String,
  #[serde(default)]
  download_path: String,
  progress: f64,
}

#[derive(Deserialize)]
struct Item {
  name: String,
  progress: f64,
  size: u64,
  priority: u8,
}

pub fn address(raw: &str) -> anyhow::Result<Url> {
  let url = Url::parse(raw.trim())?;
  ensure!(
    matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
      && matches!(url.scheme(), "http" | "https")
      && url.path() == "/"
      && url.username().is_empty()
      && url.password().is_none()
      && url.query().is_none()
      && url.fragment().is_none(),
    "Use the loopback Web UI address, such as http://127.0.0.1:8080"
  );
  Ok(url)
}

pub fn path_key(path: &Path) -> String {
  let name = path.to_string_lossy().replace('\\', "/");
  let name = if cfg!(windows) {
    name.to_lowercase()
  } else {
    name
  };
  name.trim_end_matches('/').to_owned()
}

pub async fn snapshot(settings: &DownloadSettings, sources: &[Source]) -> anyhow::Result<Snapshot> {
  let url = address(&settings.url)?;
  let origin = url.origin().ascii_serialization();
  let client = Client::builder()
    .no_proxy()
    .redirect(reqwest::redirect::Policy::none())
    .timeout(Duration::from_secs(5))
    .build()?;
  let mut headers = header::HeaderMap::new();
  headers.insert(header::REFERER, header::HeaderValue::from_str(&origin)?);
  if let Some(username) = &settings.username {
    let password = settings
      .password
      .as_ref()
      .context("qBittorrent credentials are missing")?
      .read()?;
    let login = client
      .post(url.join("api/v2/auth/login")?)
      .headers(headers.clone())
      .form(&[
        ("username", username.as_str()),
        ("password", password.as_str()),
      ])
      .send()
      .await?
      .error_for_status()?;
    let cookie = login
      .headers()
      .get(header::SET_COOKIE)
      .and_then(|value| value.to_str().ok())
      .and_then(|value| value.split(';').next());
    headers.insert(
      header::COOKIE,
      header::HeaderValue::from_str(
        cookie.context("qBittorrent rejected the Web UI credentials")?,
      )?,
    );
  }
  let transfers = client
    .get(url.join("api/v2/torrents/info")?)
    .headers(headers.clone())
    .send()
    .await?
    .error_for_status()?
    .json::<Vec<Torrent>>()
    .await?;
  let roots = sources
    .iter()
    .map(|source| path_key(&source.path))
    .collect::<Vec<_>>();
  let contains = |root: &str, path: &str| {
    path == root
      || path
        .strip_prefix(root)
        .is_some_and(|tail| tail.starts_with('/'))
  };
  let mut files = BTreeMap::new();
  for transfer in transfers.into_iter().filter(|file| file.progress < 1.0) {
    let dirs = [transfer.save_path, transfer.download_path];
    let dirs = dirs
      .iter()
      .filter(|dir| Path::new(dir.as_str()).is_absolute())
      .collect::<Vec<_>>();
    if !dirs.iter().any(|dir| {
      let folder = path_key(Path::new(dir));
      roots
        .iter()
        .any(|root| contains(root, &folder) || contains(&folder, root))
    }) {
      continue;
    }
    let entries = client
      .get(url.join("api/v2/torrents/files")?)
      .headers(headers.clone())
      .query(&[("hash", transfer.hash)])
      .send()
      .await?
      .error_for_status()?
      .json::<Vec<Item>>()
      .await?;
    for entry in entries.into_iter().filter(|entry| {
      entry.priority > 0 && entry.progress.is_finite() && (0.0..1.0).contains(&entry.progress)
    }) {
      let relative = Path::new(&entry.name);
      if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
        || !library::is_video(&library::extension(relative))
      {
        continue;
      }
      for dir in &dirs {
        let path = path_key(&Path::new(dir).join(relative));
        if roots.iter().any(|root| contains(root, &path)) {
          files.insert(
            path,
            FileProgress {
              percent: entry.progress * 100.0,
              total: entry.size,
            },
          );
        }
      }
    }
  }
  Ok(Snapshot {
    files,
    unavailable: false,
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn accepts_only_a_loopback_web_ui_origin() {
    assert!(address("http://127.0.0.1:8080").is_ok());
    assert!(address("http://[::1]:8080/").is_ok());
    assert!(address("http://127.0.0.1:8080/other").is_err());
    assert!(address("http://user:password@127.0.0.1:8080/").is_err());
    assert!(address("https://example.test/").is_err());
  }
}
