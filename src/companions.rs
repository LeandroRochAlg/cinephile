use crate::{
  language::{self, TrackLanguage},
  library::{self, LocalFile, Video},
};
use serde::{Deserialize, Serialize};
use std::{
  collections::{BTreeMap, HashSet},
  path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Association {
  Filename,
  Episode,
  Directory,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Companion {
  pub file: LocalFile,
  pub subtitle: bool,
  pub language: Option<TrackLanguage>,
  pub association: Option<Association>,
  pub forced: bool,
  pub hearing_impaired: bool,
}

pub fn associate(
  root: &Path,
  videos: &[Video],
  files: &[LocalFile],
) -> (BTreeMap<PathBuf, Vec<Companion>>, Vec<Companion>) {
  let names = videos
    .iter()
    .map(|video| library::key(library::stem(&video.file.path)))
    .collect::<Vec<_>>();
  let paths = files
    .iter()
    .map(|file| file.path.with_extension(library::extension(&file.path)))
    .collect::<HashSet<_>>();
  let mut linked = BTreeMap::<PathBuf, Vec<Companion>>::new();
  let mut unmatched = Vec::new();
  for file in files {
    let ext = library::extension(&file.path);
    if ext == "sub" && paths.contains(&file.path.with_extension("idx")) {
      continue;
    }
    let name = library::key(library::stem(&file.path));
    let episode = library::episode(library::stem(&file.path));
    let Some(dir) = file.path.parent() else {
      continue;
    };
    let candidates = videos.iter().enumerate().filter_map(|(index, video)| {
      let base = video.file.path.parent()?;
      let direct = dir.strip_prefix(base).ok();
      let shared = direct.map(|_| base).or_else(|| {
        let title = library::key(&video.title);
        base
          .ancestors()
          .take_while(|ancestor| *ancestor != root)
          .find(|ancestor| {
            dir.starts_with(ancestor)
              && ancestor
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                  let name = library::key(name);
                  name == title || name.starts_with(&format!("{title} "))
                })
          })
      })?;
      let distance = dir.strip_prefix(shared).ok()?.components().count();
      let equal_name = name == names[index];
      let has_prefix = name
        .strip_prefix(&names[index])
        .is_some_and(|rest| rest.starts_with(' '));
      let same_episode = episode
        .as_ref()
        .is_some_and(|episode| video.episode.as_ref() == Some(episode));
      let matches_title = name.starts_with(&format!("{} ", library::key(&video.title)));
      // Files for series must identify the episode, unless their filename matches the release.
      let (priority, association) = if equal_name {
        (0, Association::Filename)
      } else if has_prefix {
        (1, Association::Filename)
      } else if same_episode && (shared != root || matches_title) {
        (2, Association::Episode)
      } else if !video.series
        && !video.extra
        && episode.is_none()
        && direct.is_some()
        && distance <= 2
        && (base != root || dir == root && matches_title)
        && (!camera_release(&name) || camera_release(&names[index]))
      {
        (3, Association::Directory)
      } else {
        return None;
      };
      Some(((priority, distance), &video.file.path, association))
    });
    let mut ordered = candidates.collect::<Vec<_>>();
    ordered.sort_unstable_by_key(|(rank, _, _)| *rank);
    let target = match ordered.as_slice() {
      [(best, path, how), rest @ ..] if rest.first().is_none_or(|(other, _, _)| other != best) => {
        Some((*path, *how))
      }
      _ => None,
    };
    let subtitle = library::is_subtitle(&ext);
    let tokens = name.split_whitespace().collect::<Vec<_>>();
    let entry = Companion {
      file: file.clone(),
      subtitle,
      language: language::external(&file.path, subtitle),
      association: target.map(|(_, how)| how),
      forced: tokens
        .iter()
        .any(|word| matches!(*word, "forced" | "forzada" | "forcada")),
      hearing_impaired: tokens.contains(&"sdh") || tokens.contains(&"cc"),
    };
    if let Some((path, _)) = target {
      linked.entry(path.clone()).or_default().push(entry);
    } else {
      unmatched.push(entry);
    }
  }
  (linked, unmatched)
}

fn camera_release(name: &str) -> bool {
  name
    .split_whitespace()
    .any(|part| matches!(part, "cam" | "camrip" | "hdcam" | "telesync" | "telecine"))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn associates_sibling_episode_subtitles_and_leaves_other_releases_unmatched() -> anyhow::Result<()>
  {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let video = root.join("Example Show/Season 01/Example.Show.S01E02.1080p.mkv");
    let linked = root.join("Example Show/Subtitles/Example.Show.S01E02.720p.pt-BR.srt");
    let unrelated = root.join("Other/Subtitles/Other.S01E02.srt");
    let movie = root.join("Example Movie/Example.Movie.2024.2160p.WEB.mkv");
    let camera = root.join("Example Movie/Example.Movie.2024.CAMRip.srt");
    for path in [&video, &linked, &unrelated, &movie, &camera] {
      std::fs::create_dir_all(path.parent().unwrap())?;
      std::fs::File::create(path)?;
    }
    let inventory = library::discover(root);
    let (matches, unmatched) = associate(root, &inventory.videos, &inventory.companions);
    let subtitle = &matches[&video][0];
    assert_eq!(subtitle.file.path, linked);
    assert_eq!(
      subtitle
        .language
        .as_ref()
        .map(|language| language.code.as_str()),
      Some("pt-BR")
    );
    assert!(matches!(subtitle.association, Some(Association::Episode)));
    assert_eq!(unmatched.len(), 2);
    Ok(())
  }
}
