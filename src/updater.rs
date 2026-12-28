use anyhow::{Context, ensure};
use reqwest::{Client, StatusCode};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
  env,
  ffi::OsString,
  fs,
  io::Write,
  path::{Path, PathBuf},
  process::Command,
  time::{Duration, Instant},
};

const REPOSITORY: Option<&str> = option_env!("CINEPHILE_RELEASE_REPOSITORY");
const ASSET: &str = "cinephile-windows-x86_64.exe";
const STAGE_PREFIX: &str = ".cinephile-update-";
const MAX_BYTES: u64 = 100 * 1024 * 1024;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
  Off,
  #[default]
  Notify,
  Automatic,
}

#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Status {
  Disabled,
  Idle,
  Checking,
  UpToDate,
  Unavailable,
  RateLimited,
  Available { version: String },
  Installing,
  Restarting,
  Failed { message: String },
}

#[derive(Clone)]
pub struct Update {
  pub version: Version,
  asset: Asset,
  digest: String,
}

#[derive(Clone, Deserialize)]
struct Asset {
  name: String,
  id: u64,
  size: u64,
  digest: Option<String>,
  state: String,
}

#[derive(Deserialize)]
struct Release {
  tag_name: String,
  prerelease: bool,
  draft: bool,
  assets: Vec<Asset>,
}

pub fn supported() -> bool {
  cfg!(all(windows, target_arch = "x86_64")) && REPOSITORY.is_some()
}

pub async fn check(client: &Client) -> anyhow::Result<(Status, Option<Update>)> {
  if !supported() {
    return Ok((Status::Disabled, None));
  }
  let repository = REPOSITORY.context("This build has no release channel")?;
  let url = format!("https://api.github.com/repos/{repository}/releases/latest");
  let response = github(client, &url, "application/vnd.github+json")
    .send()
    .await?;
  if response.status() == StatusCode::NOT_FOUND {
    return Ok((Status::Unavailable, None));
  }
  if response.status() == StatusCode::TOO_MANY_REQUESTS
    || (response.status() == StatusCode::FORBIDDEN
      && (response
        .headers()
        .get("x-ratelimit-remaining")
        .is_some_and(|value| value == "0")
        || response.headers().contains_key("retry-after")))
  {
    return Ok((Status::RateLimited, None));
  }
  let release: Release = response.error_for_status()?.json().await?;
  let version = Version::parse(
    release
      .tag_name
      .strip_prefix('v')
      .unwrap_or(&release.tag_name),
  )?;
  if release.draft
    || release.prerelease
    || !version.pre.is_empty()
    || version <= Version::parse(VERSION)?
  {
    return Ok((Status::UpToDate, None));
  }
  let asset = release
    .assets
    .into_iter()
    .find(|asset| asset.name == ASSET && asset.state == "uploaded")
    .context("The latest release has no Windows executable")?;
  let digest = asset
    .digest
    .as_deref()
    .and_then(|digest| digest.strip_prefix("sha256:"))
    .filter(|digest| digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
    .context("GitHub did not provide a SHA-256 digest")?
    .to_ascii_lowercase();
  ensure!(
    asset.size > 0 && asset.size <= MAX_BYTES,
    "The release executable has an unexpected size"
  );
  Ok((
    Status::Available {
      version: version.to_string(),
    },
    Some(Update {
      version,
      asset,
      digest,
    }),
  ))
}

fn github(client: &Client, url: &str, accept: &str) -> reqwest::RequestBuilder {
  let request = client
    .get(url)
    .header("Accept", accept)
    .header("X-GitHub-Api-Version", "2022-11-28");
  match env::var("CINEPHILE_GITHUB_TOKEN")
    .ok()
    .filter(|token| !token.is_empty())
  {
    Some(token) => request.bearer_auth(token),
    None => request,
  }
}

pub async fn stage(client: &Client, update: &Update) -> anyhow::Result<()> {
  let repository = REPOSITORY.context("This build has no release channel")?;
  let target = env::current_exe()?;
  let directory = target
    .parent()
    .context("Executable path has no directory")?;
  let stage = tempfile::Builder::new()
    .prefix(STAGE_PREFIX)
    .tempdir_in(directory)
    .context("Cinephile needs write access to install an update in its current folder")?;
  let next = stage.path().join("next.exe");
  let mut file = fs::File::create_new(&next)?;
  let url = format!(
    "https://api.github.com/repos/{repository}/releases/assets/{}",
    update.asset.id
  );
  let mut response = github(client, &url, "application/octet-stream")
    .timeout(Duration::from_secs(180))
    .send()
    .await?
    .error_for_status()?;
  ensure!(
    matches!(
      response.url().host_str(),
      Some(
        "api.github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
      )
    ),
    "Unexpected release download host"
  );
  let mut hash = Sha256::new();
  let mut received = 0u64;
  while let Some(chunk) = response.chunk().await? {
    received += chunk.len() as u64;
    ensure!(
      received <= update.asset.size,
      "The update was larger than expected"
    );
    hash.update(&chunk);
    file.write_all(&chunk)?;
  }
  ensure!(
    received == update.asset.size
      && hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
        == update.digest,
    "The update failed its integrity check"
  );
  file.sync_all()?;
  drop(file);
  let helper = stage.path().join("helper.exe");
  let mut launch = tokio::process::Command::new(&next);
  launch.arg("--version").kill_on_drop(true);
  let verified = tokio::time::timeout(Duration::from_secs(8), launch.output()).await??;
  ensure!(
    verified.status.success()
      && String::from_utf8_lossy(&verified.stdout).trim() == update.version.to_string(),
    "The downloaded executable has an unexpected version"
  );
  fs::copy(&target, stage.path().join("previous.exe"))?;
  fs::copy(&target, &helper)?;
  let mut command = Command::new(helper);
  command
    .arg("--apply-update")
    .arg(&target)
    .arg(std::process::id().to_string());
  command.args(
    env::args_os()
      .skip(1)
      .take_while(|arg| arg != "--cleanup-update"),
  );
  command
    .spawn()
    .context("Could not start the update helper")?;
  let _retained_stage = stage.keep();
  Ok(())
}

pub fn apply(target: PathBuf, parent: u32, args: Vec<OsString>) -> anyhow::Result<()> {
  let helper = env::current_exe()?;
  let dir = helper
    .parent()
    .context("Missing update staging directory")?;
  ensure!(
    valid_stage(&target, dir),
    "Invalid update staging directory"
  );
  let next = dir.join("next.exe");
  let backup = dir.join("previous.exe");
  wait_for_parent(parent)?;
  let wait = Instant::now();
  loop {
    match fs::rename(&next, &target) {
      Ok(()) => break,
      Err(_) if wait.elapsed() < Duration::from_secs(8) => {
        std::thread::sleep(Duration::from_millis(200))
      }
      Err(error) => {
        restart(&target, &args, dir, true)?;
        return Err(error)
          .context("Could not replace the executable. Restarted the previous version.");
      }
    }
  }
  let mut child = match restart(&target, &args, dir, false) {
    Ok(child) => child,
    Err(error) => {
      restore(&backup, &target, &args, dir)?;
      return Err(error)
        .context("The previous version was restored after the update failed to start");
    }
  };
  std::thread::sleep(Duration::from_secs(2));
  if child.try_wait()?.is_some() {
    restore(&backup, &target, &args, dir)?;
    anyhow::bail!("The previous version was restored after the update stopped during startup");
  }
  Ok(())
}

fn restore(backup: &Path, target: &Path, args: &[OsString], dir: &Path) -> anyhow::Result<()> {
  fs::rename(backup, target).context("Could not restore the previous executable")?;
  restart(target, args, dir, true)?;
  Ok(())
}

fn restart(
  target: &Path,
  args: &[OsString],
  dir: &Path,
  rollback: bool,
) -> std::io::Result<std::process::Child> {
  let mut command = Command::new(target);
  command.args(args);
  if rollback {
    command.arg("--skip-update-check");
  }
  command.arg("--cleanup-update").arg(dir).spawn()
}

#[cfg(windows)]
fn wait_for_parent(parent: u32) -> anyhow::Result<()> {
  use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
  };
  // The helper waits for the process that started it before replacing its executable.
  let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent) };
  if handle.is_null() {
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
      return Ok(());
    }
    return Err(error).context("Could not open the Cinephile process");
  }
  let result = unsafe { WaitForSingleObject(handle, 30_000) };
  let error = std::io::Error::last_os_error();
  unsafe { CloseHandle(handle) };
  match result {
    WAIT_OBJECT_0 => Ok(()),
    WAIT_TIMEOUT => anyhow::bail!("Cinephile did not close in time to update"),
    _ => Err(error).context("Could not wait for Cinephile to close"),
  }
}

#[cfg(not(windows))]
fn wait_for_parent(_: u32) -> anyhow::Result<()> {
  anyhow::bail!("Executable replacement is available on Windows")
}

fn valid_stage(target: &Path, dir: &Path) -> bool {
  target.is_absolute()
    && dir.is_absolute()
    && dir.parent() == target.parent()
    && dir
      .file_name()
      .and_then(|name| name.to_str())
      .is_some_and(|name| name.starts_with(STAGE_PREFIX))
    && fs::symlink_metadata(dir).is_ok_and(|meta| meta.file_type().is_dir())
}

pub async fn clean_stage(dir: PathBuf) {
  let Ok(target) = env::current_exe() else {
    return;
  };
  if !valid_stage(&target, &dir) {
    return;
  }
  // Give the helper time to observe a successful restart before removing its rollback copy.
  tokio::time::sleep(Duration::from_secs(4)).await;
  for _ in 0..20 {
    if fs::remove_file(dir.join("helper.exe")).is_ok() {
      let _ = fs::remove_file(dir.join("previous.exe"));
      let _ = fs::remove_file(dir.join("next.exe"));
      let _ = fs::remove_dir(&dir);
      return;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
  }
}
