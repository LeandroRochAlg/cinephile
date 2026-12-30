use crate::settings::{Settings, find_executable};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::{
  path::{Path, PathBuf},
  process::Command,
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Player {
  Vlc,
  Mpc,
  Default,
}

#[derive(Serialize)]
pub struct Availability {
  pub vlc: bool,
  pub mpc: bool,
  pub mpc_name: Option<&'static str>,
}

fn executable(player: Player, settings: &Settings) -> Option<PathBuf> {
  match player {
    Player::Vlc => settings.vlc.clone().or_else(|| {
      find_executable(
        &["vlc"],
        &["VideoLAN/VLC/vlc.exe", "Programs/VideoLAN/VLC/vlc.exe"],
      )
    }),
    Player::Mpc => settings.mpc.clone().or_else(|| {
      find_executable(
        &["mpc-hc64", "mpc-hc", "mpc-be64", "mpc-be"],
        &[
          "MPC-HC/mpc-hc64.exe",
          "MPC-HC/mpc-hc.exe",
          "K-Lite Codec Pack/MPC-HC64/mpc-hc64.exe",
          "K-Lite Codec Pack/MPC-HC/mpc-hc.exe",
          "MPC-BE x64/mpc-be64.exe",
          "MPC-BE/mpc-be.exe",
          "Programs/MPC-HC/mpc-hc64.exe",
          "Programs/MPC-BE x64/mpc-be64.exe",
        ],
      )
    }),
    Player::Default => None,
  }
}

pub fn availability(settings: &Settings) -> Availability {
  let mpc = executable(Player::Mpc, settings).filter(|path| path.is_file());
  Availability {
    vlc: executable(Player::Vlc, settings).is_some_and(|path| path.is_file()),
    mpc: mpc.is_some(),
    mpc_name: mpc.map(|path| {
      if path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("mpc-be")
      {
        "MPC-BE"
      } else {
        "MPC-HC"
      }
    }),
  }
}

pub fn icon(player: Player, settings: &Settings) -> Option<Vec<u8>> {
  #[cfg(windows)]
  return crate::windows_tools::application_icon(&executable(player, settings)?).ok();
  #[cfg(not(windows))]
  {
    let _ = (player, settings);
    None
  }
}

pub fn launch(
  player: Player,
  settings: &Settings,
  path: &Path,
  subtitle: Option<&Path>,
) -> anyhow::Result<()> {
  if matches!(player, Player::Default) {
    anyhow::ensure!(subtitle.is_none(), "Choose VLC or MPC to open a subtitle");
    return open::that_detached(path).context("Could not open the default player");
  }
  let executable = executable(player, settings)
    .context("Player unavailable. Install it or select its executable in Settings.")?;
  let mut command = Command::new(executable);
  if matches!(player, Player::Vlc) {
    command.arg("--");
  }
  command.arg(path);
  if let Some(subtitle) = subtitle {
    match player {
      Player::Vlc => {
        let mut option = std::ffi::OsString::from(":sub-file=");
        option.push(subtitle);
        command.arg(option);
      }
      Player::Mpc => {
        command.arg("/sub").arg(subtitle);
      }
      Player::Default => unreachable!(),
    }
  }
  command
    .spawn()
    .context("Could not launch the selected player")?;
  Ok(())
}
