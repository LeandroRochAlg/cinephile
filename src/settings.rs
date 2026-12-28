use anyhow::{Context, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
  collections::HashSet,
  env,
  ffi::OsString,
  fs,
  io::{ErrorKind, Write},
  path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
  Active,
  Backup,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Source {
  pub label: String,
  pub path: PathBuf,
  pub role: Role,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
  pub sources: Vec<Source>,
  pub ffprobe: Option<PathBuf>,
  pub vlc: Option<PathBuf>,
  pub mpc: Option<PathBuf>,
  pub tmdb_token: Option<String>,
  pub updates: crate::updater::Policy,
}

impl Settings {
  pub fn validate(&mut self) -> anyhow::Result<()> {
    let mut roots = HashSet::new();
    if self.sources.len() > 64 {
      bail!("A library supports up to 64 folders");
    }
    for source in &mut self.sources {
      source.label = source.label.trim().to_owned();
      if source.label.is_empty() {
        bail!("Every folder needs a label");
      }
      if !source.path.is_absolute() {
        bail!("Use an absolute folder path");
      }
      let normalized = std::path::absolute(&source.path)?;
      let normalized = normalized.to_string_lossy().into_owned();
      let normalized = normalized.trim_end_matches(['/', '\\']);
      let normalized = if cfg!(windows) {
        normalized.to_lowercase().replace('/', "\\")
      } else {
        normalized.to_owned()
      };
      if !roots.insert(normalized) {
        bail!("A folder can be added only once");
      }
    }
    for executable in [&self.ffprobe, &self.vlc, &self.mpc].into_iter().flatten() {
      if !executable.is_absolute() || !executable.is_file() {
        bail!("Executable paths must point to existing files");
      }
      if cfg!(windows) && !crate::library::extension(executable).eq_ignore_ascii_case("exe") {
        bail!("Choose an .exe file for the local tool");
      }
    }
    Ok(())
  }

  pub fn ffprobe_command(&self) -> OsString {
    self
      .ffprobe
      .as_ref()
      .map(|path| path.as_os_str().to_owned())
      .or_else(|| env::var_os("CINEPHILE_FFPROBE"))
      .or_else(|| find_executable(&["ffprobe"], &[]).map(PathBuf::into_os_string))
      .unwrap_or_else(|| OsString::from("ffprobe"))
  }

  pub fn tmdb_token(&self) -> Option<String> {
    self
      .tmdb_token
      .clone()
      .or_else(|| env::var("CINEPHILE_TMDB_TOKEN").ok())
      .map(|token| token.trim().to_owned())
      .filter(|token| !token.is_empty())
  }
}

pub fn find_executable(names: &[&str], installed: &[&str]) -> Option<PathBuf> {
  let beside_app = env::current_exe()
    .ok()
    .and_then(|path| path.parent().map(Path::to_path_buf));
  let from_path = env::var_os("PATH");
  let dirs = beside_app
    .into_iter()
    .chain(from_path.as_ref().into_iter().flat_map(env::split_paths));
  for dir in dirs.filter(|dir| dir.is_absolute()) {
    for name in names {
      let name = format!("{name}{}", env::consts::EXE_SUFFIX);
      let path = dir.join(name);
      if path.is_file() {
        return Some(path);
      }
    }
  }
  ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
    .into_iter()
    .filter_map(env::var_os)
    .flat_map(|root| {
      installed
        .iter()
        .map(move |item| Path::new(&root).join(item))
    })
    .find(|path| path.is_file())
}

pub fn load<T: Default + DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
  match fs::File::open(path) {
    Ok(file) => serde_json::from_reader(std::io::BufReader::new(file))
      .with_context(|| format!("Could not read {}", path.display())),
    Err(error) if error.kind() == ErrorKind::NotFound => Ok(T::default()),
    Err(error) => Err(error.into()),
  }
}

pub fn save(path: &Path, data: &impl Serialize) -> anyhow::Result<()> {
  let parent = path.parent().context("Data file has no directory")?;
  fs::create_dir_all(parent)?;
  let mut file = tempfile::NamedTempFile::new_in(parent)?;
  let mut writer = std::io::BufWriter::new(file.as_file_mut());
  serde_json::to_writer(&mut writer, data)?;
  writer.flush()?;
  drop(writer);
  file.as_file().sync_all()?;
  file
    .persist(path)
    .with_context(|| format!("Could not save {}", path.display()))?;
  Ok(())
}
