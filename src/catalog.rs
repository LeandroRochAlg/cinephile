use crate::{
  companions::{self, Companion},
  library::{self, Episode, Inventory, Kind, LocalFile},
  probe::{self, Media, TrackKind},
  settings::{Role, Settings, Source},
};
use serde::{Deserialize, Serialize};
use std::{
  collections::{BTreeMap, HashSet},
  path::{Path, PathBuf},
};
use tokio::task::JoinSet;

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Index {
  sources: BTreeMap<PathBuf, SourceIndex>,
  probes: BTreeMap<PathBuf, CachedProbe>,
  #[serde(default)]
  downloaded_subtitles: BTreeMap<PathBuf, Vec<DownloadedSubtitle>>,
}

#[derive(Clone, Deserialize, Serialize)]
struct DownloadedSubtitle {
  video: LocalFile,
  file_id: u64,
  companion: Companion,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct SourceIndex {
  inventory: Inventory,
  available: bool,
  errors: Vec<String>,
  linked: BTreeMap<PathBuf, Vec<Companion>>,
  unmatched: Vec<Companion>,
}

#[derive(Clone, Deserialize, Serialize)]
struct CachedProbe {
  file: LocalFile,
  media: Option<Media>,
  error: Option<String>,
}

#[derive(Default, Serialize)]
pub struct Library {
  pub works: Vec<Work>,
  pub sources: Vec<SourceStatus>,
  pub unmatched: Vec<Sidecar>,
}

#[derive(Serialize)]
pub struct SourceStatus {
  #[serde(flatten)]
  pub source: Source,
  pub available: Option<bool>,
  pub videos: usize,
  pub errors: Vec<String>,
}

#[derive(Serialize)]
pub struct Work {
  pub id: String,
  pub title: String,
  pub year: Option<u16>,
  pub kind: Kind,
  pub files: Vec<FileEntry>,
  #[serde(skip)]
  pub cover: Option<PathBuf>,
  pub local_cover: bool,
}

#[derive(Serialize)]
pub struct FileEntry {
  pub file: LocalFile,
  pub episode: Option<Episode>,
  pub episode_title: Option<String>,
  pub partial: bool,
  pub extra: bool,
  pub source: usize,
  pub media: Option<Media>,
  pub error: Option<String>,
  pub companions: Vec<Sidecar>,
}

#[derive(Serialize)]
pub struct Sidecar {
  #[serde(flatten)]
  companion: Companion,
  source: usize,
  media: Option<Media>,
  error: Option<String>,
}

impl FileEntry {
  pub fn subtitle(&self, path: &Path) -> Option<&Path> {
    self
      .companions
      .iter()
      .find(|sidecar| sidecar.companion.subtitle && sidecar.companion.file.path == path)
      .map(|sidecar| sidecar.companion.file.path.as_path())
  }
}

impl Index {
  pub fn downloaded_subtitle(&self, video: &LocalFile, file_id: u64) -> Option<&LocalFile> {
    self
      .downloaded_subtitles
      .get(&video.path)?
      .iter()
      .find(|subtitle| subtitle.video == *video && subtitle.file_id == file_id)
      .map(|subtitle| &subtitle.companion.file)
  }

  pub fn record_subtitle(&mut self, video: LocalFile, file_id: u64, companion: Companion) {
    let entries = self
      .downloaded_subtitles
      .entry(video.path.clone())
      .or_default();
    entries.retain(|entry| entry.video == video && entry.file_id != file_id);
    entries.push(DownloadedSubtitle {
      video,
      file_id,
      companion,
    });
  }

  pub async fn scan(self, settings: Settings) -> anyhow::Result<Self> {
    let source_list = settings.sources.clone();
    let mut index = tokio::task::spawn_blocking(move || self.discover(&source_list)).await?;
    let exe = settings.ffprobe_command();
    let mut jobs = BTreeMap::new();
    let mut retained = HashSet::new();
    for source in index.sources.values() {
      let videos = source
        .inventory
        .videos
        .iter()
        .map(|video| (&video.file, true));
      let audio = source
        .inventory
        .companions
        .iter()
        .filter(|file| !library::is_subtitle(&library::extension(&file.path)))
        .map(|file| (file, false));
      for (file, video) in videos.chain(audio) {
        if video && library::partial_path(&file.path).is_some() {
          continue;
        }
        retained.insert(file.path.clone());
        if source.available
          && !index.probes.get(&file.path).is_some_and(|probe| {
            probe.media.is_some() && probe.file == *file && file.modified_ns.is_some()
          })
        {
          jobs.insert(file.path.clone(), (file.clone(), video));
        }
      }
    }
    index.probes.retain(|path, _| retained.contains(path));
    let mut pending = jobs.into_values();
    let mut workers = JoinSet::new();
    loop {
      while workers.len() < 4 {
        let Some((file, video)) = pending.next() else {
          break;
        };
        let exe = exe.clone();
        workers.spawn(async move {
          let result = probe::inspect(&exe, &file.path).await.and_then(|media| {
            let needed = if video {
              TrackKind::Video
            } else {
              TrackKind::Audio
            };
            anyhow::ensure!(
              media.tracks.iter().any(|track| track.kind == needed),
              "No usable {} track",
              if video { "video" } else { "audio" }
            );
            Ok(media)
          });
          let (media, error) = match result {
            Ok(media) => (Some(media), None),
            Err(error) => (None, Some(format!("{error:#}"))),
          };
          CachedProbe { file, media, error }
        });
      }
      let Some(completed) = workers.join_next().await else {
        break;
      };
      let probe = completed?;
      index.probes.insert(probe.file.path.clone(), probe);
    }
    Ok(index)
  }

  fn discover(mut self, sources: &[Source]) -> Self {
    self
      .sources
      .retain(|path, _| sources.iter().any(|source| source.path == *path));
    for source in sources {
      let path = &source.path;
      if !path.is_dir() {
        let entry = self.sources.entry(path.clone()).or_default();
        entry.available = false;
        continue;
      }
      let inventory = library::discover(path);
      let available = !inventory.videos.is_empty() || inventory.errors.is_empty();
      if !available {
        let entry = self.sources.entry(path.clone()).or_default();
        entry.available = false;
        entry.errors = inventory.errors;
        continue;
      }
      let (linked, unmatched) =
        companions::associate(path, &inventory.videos, &inventory.companions);
      let errors = inventory.errors.clone();
      self.sources.insert(
        path.clone(),
        SourceIndex {
          inventory,
          available,
          errors,
          linked,
          unmatched,
        },
      );
    }
    self.downloaded_subtitles.retain(|video, subtitles| {
      if self
        .sources
        .iter()
        .any(|(root, source)| source.available && video.starts_with(root))
      {
        subtitles.retain(|subtitle| subtitle.companion.file.path.is_file());
      }
      !subtitles.is_empty()
    });
    self
  }

  fn sidecar(&self, companion: &Companion, source: usize) -> Sidecar {
    let probe = self.probes.get(&companion.file.path);
    Sidecar {
      companion: companion.clone(),
      source,
      media: probe.and_then(|probe| probe.media.clone()),
      error: probe.and_then(|probe| probe.error.clone()),
    }
  }

  pub fn library(&self, sources: &[Source]) -> Library {
    let mut all_videos = BTreeMap::new();
    let mut file_sources = BTreeMap::new();
    let mut unmatched = Vec::new();
    let mut unmatched_paths = HashSet::new();
    let statuses = sources
      .iter()
      .enumerate()
      .map(|(source_id, source)| {
        let found = self.sources.get(&source.path);
        if let Some(found) = found {
          for video in &found.inventory.videos {
            let path = video.file.path.clone();
            if source.role == Role::Active || !all_videos.contains_key(&path) {
              all_videos.insert(path.clone(), video.clone());
              file_sources.insert(path, (source_id, found));
            }
          }
          unmatched.extend(
            found
              .unmatched
              .iter()
              .filter(|sidecar| unmatched_paths.insert(sidecar.file.path.clone()))
              .map(|sidecar| self.sidecar(sidecar, source_id)),
          );
        }
        SourceStatus {
          source: source.clone(),
          available: found.map(|value| value.available),
          videos: found.map_or(0, |value| value.inventory.videos.len()),
          errors: found.map_or_else(Vec::new, |value| value.errors.clone()),
        }
      })
      .collect::<Vec<_>>();
    let mut works = library::group(all_videos.into_values().collect())
      .into_iter()
      .map(|(id, mut videos)| {
        videos.sort_by_key(|video| {
          let (source, _) = file_sources[&video.file.path];
          (
            video.extra,
            video.episode.clone(),
            !statuses[source].available.unwrap_or(false),
            statuses[source].source.role == Role::Backup,
          )
        });
        let title = videos[0].title.clone();
        let year = videos.iter().find_map(|video| video.year);
        let kind = if videos[0].series {
          Kind::Series
        } else {
          Kind::Movie
        };
        let cover = videos.iter().find_map(|video| {
          let (source, index) = file_sources[&video.file.path];
          if !index.available {
            return None;
          }
          let base = &statuses[source].source.path;
          let parent = video.file.path.parent()?;
          index
            .inventory
            .covers
            .iter()
            .filter_map(|cover| {
              let parent_of_cover = cover.parent()?;
              if parent_of_cover == base && index.inventory.videos.len() != 1 {
                return None;
              }
              parent
                .strip_prefix(parent_of_cover)
                .ok()
                .map(|distance| (distance.components().count(), cover))
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, cover)| cover.clone())
        });
        let files = videos
          .into_iter()
          .map(|video| {
            let (source, index) = file_sources[&video.file.path];
            let probe = self.probes.get(&video.file.path);
            let mut companions: Vec<_> = index
              .linked
              .get(&video.file.path)
              .into_iter()
              .flatten()
              .map(|companion| self.sidecar(companion, source))
              .collect();
            if let Some(saved) = self.downloaded_subtitles.get(&video.file.path) {
              for subtitle in saved.iter().filter(|subtitle| subtitle.video == video.file) {
                let companion = &subtitle.companion;
                if !companions
                  .iter()
                  .any(|entry| entry.companion.file.path == companion.file.path)
                {
                  companions.push(self.sidecar(companion, source));
                }
              }
            }
            FileEntry {
              partial: library::partial_path(&video.file.path).is_some(),
              episode_title: library::episode_title(&video.file.path),
              file: video.file,
              episode: video.episode,
              extra: video.extra,
              source,
              media: probe.and_then(|probe| probe.media.clone()),
              error: probe.and_then(|probe| probe.error.clone()),
              companions,
            }
          })
          .collect();
        Work {
          id,
          title,
          year,
          kind,
          files,
          local_cover: cover.is_some(),
          cover,
        }
      })
      .collect::<Vec<_>>();
    works.sort_by_cached_key(|work| library::key(&work.title));
    Library {
      works,
      sources: statuses,
      unmatched,
    }
  }
}

pub fn contained_file(root: &Path, path: &Path) -> anyhow::Result<PathBuf> {
  let canonical_root = root.canonicalize()?;
  let canonical_path = path.canonicalize()?;
  anyhow::ensure!(
    canonical_path.starts_with(&canonical_root) && canonical_path.is_file(),
    "The file is outside its source or no longer available"
  );
  // Windows players usually expect the original drive-letter path instead of a verbatim path.
  Ok(path.to_owned())
}
