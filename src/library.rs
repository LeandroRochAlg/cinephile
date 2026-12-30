use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
  collections::BTreeMap,
  path::{Path, PathBuf},
  sync::LazyLock,
  time::UNIX_EPOCH,
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use walkdir::WalkDir;

static EPISODE: LazyLock<Regex> = LazyLock::new(|| {
  Regex::new(r"(?i)\bs(\d{1,2})[ ._-]*e(\d{1,3})((?:[ ._-]*e\d{1,3})*)\b|\b(\d{1,2})x(\d{1,3})\b")
    .unwrap()
});
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
static YEAR: LazyLock<Regex> =
  LazyLock::new(|| Regex::new(r"\b(?:18[89]\d|19\d{2}|20[0-3]\d)\b").unwrap());
static RELEASE: LazyLock<Regex> = LazyLock::new(|| {
  Regex::new(r"(?i)\b(?:\d{3,4}p|[48]k|bluray|web[ ._-]?(?:dl|rip)|remux|h[ ._-]?26[45]|x26[45]|hevc|hdr10(?:plus)?|hdr|dv|brrip|dvdrip)\b").unwrap()
});
static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\[[^\]]+\]\s*)+").unwrap());
static SEASON: LazyLock<Regex> = LazyLock::new(|| {
  Regex::new(r"(?i)(?:^|[ ._-])(?:season[ ._-]*|temporada[ ._-]*|s)\d{1,2}$").unwrap()
});

fn extras_dir(name: &str) -> bool {
  matches!(
    key(name).as_str(),
    "extras" | "bonus" | "featurettes" | "sample" | "samples"
  )
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
  Movie,
  Series,
  Documentary,
  DocumentarySeries,
}

impl Kind {
  pub fn is_series(self) -> bool {
    matches!(self, Self::Series | Self::DocumentarySeries)
  }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Episode {
  pub season: u16,
  pub numbers: Vec<u16>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LocalFile {
  pub path: PathBuf,
  pub bytes: u64,
  pub modified_ns: Option<u64>,
}

impl LocalFile {
  pub fn new(path: PathBuf, bytes: u64, modified: Option<std::time::SystemTime>) -> Self {
    Self {
      path,
      bytes,
      modified_ns: modified
        .and_then(|value| value.duration_since(UNIX_EPOCH).ok())
        .and_then(|value| u64::try_from(value.as_nanos()).ok()),
    }
  }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Video {
  pub file: LocalFile,
  pub title: String,
  pub year: Option<u16>,
  pub episode: Option<Episode>,
  pub series: bool,
  pub extra: bool,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Inventory {
  pub videos: Vec<Video>,
  pub companions: Vec<LocalFile>,
  pub covers: Vec<PathBuf>,
  pub errors: Vec<String>,
}

pub fn key(value: &str) -> String {
  value
    .nfkd()
    .filter(|c| !is_combining_mark(*c))
    .flat_map(char::to_lowercase)
    .map(|c| if c.is_alphanumeric() { c } else { ' ' })
    .collect::<String>()
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
}

pub fn stem(path: &Path) -> &str {
  path
    .file_stem()
    .and_then(|name| name.to_str())
    .unwrap_or_default()
}

pub fn extension(path: &Path) -> String {
  path
    .extension()
    .and_then(|ext| ext.to_str())
    .unwrap_or_default()
    .to_ascii_lowercase()
}

pub fn is_subtitle(ext: &str) -> bool {
  matches!(
    ext,
    "srt" | "ass" | "ssa" | "vtt" | "sup" | "sub" | "idx" | "smi" | "ttml" | "scc"
  )
}

fn is_audio(ext: &str) -> bool {
  matches!(
    ext,
    "mka"
      | "aac"
      | "ac3"
      | "eac3"
      | "dts"
      | "dtshd"
      | "thd"
      | "flac"
      | "wav"
      | "m4a"
      | "mp3"
      | "opus"
      | "ogg"
  )
}

pub fn is_video(ext: &str) -> bool {
  matches!(
    ext,
    "mkv"
      | "mp4"
      | "m4v"
      | "avi"
      | "mov"
      | "webm"
      | "ts"
      | "m2ts"
      | "mpg"
      | "mpeg"
      | "wmv"
      | "flv"
      | "vob"
      | "ogv"
      | "3gp"
      | "rmvb"
  )
}

pub fn partial_path(path: &Path) -> Option<PathBuf> {
  if !matches!(extension(path).as_str(), "!qb" | "part" | "crdownload") {
    return None;
  }
  let target = path.with_extension("");
  is_video(&extension(&target)).then_some(target)
}

pub fn episode(value: &str) -> Option<Episode> {
  let value = value.replace('_', " ");
  let groups = EPISODE.captures(&value)?;
  if let Some(season) = groups.get(1) {
    let numbers = std::iter::once(groups[2].parse().ok()?)
      .chain(
        NUMBER
          .find_iter(&groups[3])
          .filter_map(|number| number.as_str().parse().ok()),
      )
      .collect();
    return Some(Episode {
      season: season.as_str().parse().ok()?,
      numbers,
    });
  }
  Some(Episode {
    season: groups[4].parse().ok()?,
    numbers: vec![groups[5].parse().ok()?],
  })
}

pub fn episode_title(path: &Path) -> Option<String> {
  let plain = partial_path(path);
  let name = stem(plain.as_deref().unwrap_or(path)).replace('_', " ");
  let episode = EPISODE.find(&name)?;
  let tail = name[episode.end()..].trim_start_matches([' ', '.', '-', '_']);
  let cut = RELEASE
    .find(tail)
    .map_or(tail.len(), |release| release.start());
  let title = tail[..cut]
    .split('[')
    .next()?
    .trim_matches([' ', '.', '-', '(', ')']);
  let title = if title.contains(' ') {
    title.to_owned()
  } else {
    title.replace('.', " ")
  };
  title.chars().any(char::is_alphabetic).then_some(title)
}

fn release_name(name: &str) -> (String, Option<u16>) {
  let without_group = PREFIX.replace(name, "");
  let release = RELEASE
    .find(&without_group)
    .map_or(without_group.len(), |part| part.start());
  let content = &without_group[..release];
  let year = YEAR
    .find_iter(content)
    .filter(|part| !key(&content[..part.start()]).is_empty())
    .last();
  let end = &content[..year.map_or(content.len(), |part| part.start())];
  let title = end.replace(['.', '_'], " ");
  let title = title.trim_matches(|c: char| c.is_whitespace() || "-([{,".contains(c));
  let title = if let Some((name, _)) = title.split_once(" (") {
    name
  } else {
    title
  };
  (
    title.split_whitespace().collect::<Vec<_>>().join(" "),
    year.and_then(|part| part.as_str().parse().ok()),
  )
}

fn identify(root: &Path, file: LocalFile) -> Video {
  let plain = partial_path(&file.path);
  let name = stem(plain.as_deref().unwrap_or(&file.path));
  let normalized_name = name.replace('_', " ");
  let folders = file
    .path
    .strip_prefix(root)
    .unwrap_or(&file.path)
    .parent()
    .into_iter()
    .flat_map(Path::iter)
    .filter_map(|folder| folder.to_str())
    .collect::<Vec<_>>();
  let extras_folder = folders.iter().position(|folder| extras_dir(folder));
  let extra = extras_folder.is_some() || key(name) == "sample" || key(name).starts_with("sample ");
  let title_folders = &folders[..extras_folder.unwrap_or(folders.len())];
  let episode_number = (!extra)
    .then(|| {
      episode(name).or_else(|| {
        title_folders
          .iter()
          .rev()
          .find_map(|folder| episode(folder))
      })
    })
    .flatten();
  let series =
    episode_number.is_some() || title_folders.iter().any(|folder| SEASON.is_match(folder));
  let (file_title, file_year) = release_name(
    &name[..EPISODE
      .find(&normalized_name)
      .map_or(name.len(), |part| part.start())],
  );
  let folder = title_folders.iter().rev().find_map(|folder| {
    let folder = &folder[..SEASON
      .find(folder)
      .map_or(folder.len(), |part| part.start())];
    (!folder.is_empty()
      && episode(folder).is_none()
      && !matches!(key(folder).as_str(), "extras" | "bonus" | "featurettes"))
    .then_some(folder)
  });
  let (folder_title, folder_year) = folder.map_or_else(|| (String::new(), None), release_name);
  let file_identifies_movie = !series && !extra && file_year.is_some() && !file_title.is_empty();
  let title = if file_identifies_movie && key(&file_title) != key(&folder_title) {
    file_title
  } else if !folder_title.is_empty() {
    folder_title
  } else if !file_title.is_empty() {
    file_title
  } else {
    name.to_owned()
  };
  let year = folder_year.or(file_year.filter(|_| !extra));
  Video {
    file,
    title,
    year,
    episode: episode_number,
    series,
    extra,
  }
}

pub fn discover(root: &Path) -> Inventory {
  let mut inventory = Inventory::default();
  for entry in WalkDir::new(root)
    .follow_root_links(false)
    .sort_by_file_name()
  {
    let entry = match entry {
      Ok(entry) if entry.file_type().is_file() => entry,
      Ok(_) => continue,
      Err(error) => {
        inventory.errors.push(error.to_string());
        continue;
      }
    };
    let ext = extension(entry.path());
    if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "avif")
      && matches!(
        key(stem(entry.path())).as_str(),
        "poster" | "cover" | "folder"
      )
    {
      inventory.covers.push(entry.into_path());
      continue;
    }
    let video = is_video(&ext) || partial_path(entry.path()).is_some();
    if !video && !is_subtitle(&ext) && !is_audio(&ext) {
      continue;
    }
    let metadata = match entry.metadata() {
      Ok(metadata) => metadata,
      Err(error) => {
        inventory.errors.push(error.to_string());
        continue;
      }
    };
    let file = LocalFile::new(entry.into_path(), metadata.len(), metadata.modified().ok());
    if video {
      inventory.videos.push(identify(root, file));
    } else {
      inventory.companions.push(file);
    }
  }
  attach_extras(&mut inventory.videos);
  inventory
}

fn attach_extras(videos: &mut [Video]) {
  let mut titles = BTreeMap::<_, Vec<_>>::new();
  for video in videos.iter().filter(|video| !video.extra) {
    if let Some(parent) = video.file.path.parent() {
      titles.entry(parent.to_owned()).or_default().push((
        video.title.clone(),
        video.year,
        video.series,
      ));
    }
  }
  for video in videos.iter_mut().filter(|video| video.extra) {
    let folder = video
      .file
      .path
      .ancestors()
      .skip(1)
      .find(|path| {
        path
          .file_name()
          .and_then(|name| name.to_str())
          .is_some_and(extras_dir)
      })
      .and_then(Path::parent)
      .or_else(|| video.file.path.parent());
    let Some(candidates) = folder.and_then(|path| titles.get(path)) else {
      continue;
    };
    if let [first, rest @ ..] = candidates.as_slice()
      && rest.iter().all(|other| other == first)
    {
      (video.title, video.year, video.series) = first.clone();
    }
  }
}

pub fn group(videos: Vec<Video>) -> BTreeMap<String, Vec<Video>> {
  let mut groups = BTreeMap::<_, Vec<Video>>::new();
  let series_titles = videos
    .iter()
    .filter(|video| video.series)
    .map(|video| key(&video.title))
    .collect::<std::collections::HashSet<_>>();
  for video in videos {
    let title = key(&video.title);
    let series = video.series || (video.extra && series_titles.contains(&title));
    groups.entry((title, series)).or_default().push(video);
  }
  let mut works = BTreeMap::<String, Vec<Video>>::new();
  for ((title, series), videos) in groups {
    let mut years = videos
      .iter()
      .filter_map(|video| video.year)
      .collect::<Vec<_>>();
    years.sort_unstable();
    years.dedup();
    for video in videos {
      let year = video.year.or_else(|| (years.len() == 1).then(|| years[0]));
      let category = if series { "series" } else { "movie" };
      let suffix = year.map_or_else(String::new, |year| format!("-{year}"));
      works
        .entry(format!("{category}-{title}{suffix}"))
        .or_default()
        .push(video);
    }
  }
  works
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn episode_labels_drop_release_tags_and_keep_the_title() {
    assert_eq!(
      episode_title(Path::new(
        "Example.Show.S09E02.The.Long.Road.1080p.BluRay.mkv"
      ))
      .as_deref(),
      Some("The Long Road")
    );
    assert_eq!(
      episode_title(Path::new("Example.Show.S09E02.1080p.mkv.!qB")),
      None
    );
    assert!(partial_path(Path::new("Example.Show.S09E02.1080p.mkv.!qB")).is_some());
    assert!(partial_path(Path::new("Example.Show.parts")).is_none());
  }

  #[test]
  fn collection_folders_do_not_merge_separate_films() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let category = root.path().join("Action");
    let movie = root.path().join("Example Movie");
    std::fs::create_dir_all(movie.join("Featurettes"))?;
    std::fs::create_dir_all(&category)?;
    for path in [
      category.join("First.Film.2024.mkv"),
      category.join("Second.Film.2024.mkv"),
      movie.join("Example.Movie.2015.mkv"),
      movie.join("Featurettes/Interview.1995.mkv"),
    ] {
      std::fs::File::create(path)?;
    }
    let works = group(discover(root.path()).videos);
    assert!(works.contains_key("movie-first film-2024"));
    assert!(works.contains_key("movie-second film-2024"));
    let files = &works["movie-example movie-2015"];
    assert_eq!(files.len(), 2);
    assert_eq!(files.iter().filter(|video| video.extra).count(), 1);
    Ok(())
  }
}
