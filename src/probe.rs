use crate::language::{self, TrackLanguage};
use anyhow::{Context, bail};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ffi::OsStr, path::Path, sync::LazyLock, time::Duration};
use tokio::{process::Command, time::timeout};

static DEPTH: LazyLock<Regex> = LazyLock::new(|| {
  Regex::new(r"(?:p0?([19][0246]|9)(?:le|be)?$)|(?:^p0?([19][0246])(?:le|be)$)").unwrap()
});
const FORMATS: &str = "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,avi,asf,mpegts,mpeg,mpegvideo,flv,ogg,rm,ac3,eac3,dts,truehd,aac,flac,wav,mp3,mlp,loas,opus,vob";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Media {
  pub container: Option<String>,
  pub duration: Option<f64>,
  pub bitrate: Option<u64>,
  pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
  Video,
  Audio,
  Subtitle,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Track {
  pub index: u32,
  pub kind: TrackKind,
  pub codec: Option<String>,
  pub profile: Option<String>,
  pub title: Option<String>,
  pub language: Option<TrackLanguage>,
  pub language_tag: Option<String>,
  pub bitrate: Option<u64>,
  pub width: Option<u32>,
  pub height: Option<u32>,
  pub resolution: Option<String>,
  pub frame_rate: Option<f64>,
  pub pixel_format: Option<String>,
  pub color_transfer: Option<String>,
  pub color_primaries: Option<String>,
  pub bit_depth: Option<u32>,
  pub hdr: Vec<String>,
  pub channels: Option<u32>,
  pub channel_layout: Option<String>,
  pub sample_rate: Option<u32>,
  pub default: bool,
  pub forced: bool,
  pub hearing_impaired: bool,
  pub dub: bool,
  pub original: bool,
  pub commentary: bool,
  pub visual_impaired: bool,
}

#[derive(Deserialize)]
struct Output {
  #[serde(default)]
  streams: Vec<Stream>,
  format: Option<Format>,
}

#[derive(Deserialize)]
struct Format {
  format_name: Option<String>,
  duration: Option<String>,
  bit_rate: Option<String>,
}

#[derive(Deserialize)]
struct Stream {
  index: u32,
  codec_name: Option<String>,
  codec_type: Option<String>,
  profile: Option<String>,
  width: Option<u32>,
  height: Option<u32>,
  pix_fmt: Option<String>,
  color_transfer: Option<String>,
  color_primaries: Option<String>,
  bits_per_raw_sample: Option<String>,
  bits_per_sample: Option<u32>,
  avg_frame_rate: Option<String>,
  channels: Option<u32>,
  channel_layout: Option<String>,
  sample_rate: Option<String>,
  bit_rate: Option<String>,
  #[serde(default)]
  tags: BTreeMap<String, String>,
  #[serde(default)]
  disposition: BTreeMap<String, u8>,
  #[serde(default)]
  side_data_list: Vec<SideData>,
}

#[derive(Deserialize)]
struct SideData {
  side_data_type: String,
  dv_profile: Option<u32>,
}

#[derive(Deserialize)]
struct Frames {
  #[serde(default)]
  frames: Vec<Frame>,
}

#[derive(Deserialize)]
struct Frame {
  #[serde(default)]
  side_data_list: Vec<SideData>,
}

fn resolution(width: u32, height: u32) -> &'static str {
  match (width, height) {
    (7000.., _) | (_, 4000..) => "8K",
    (3700.., _) | (_, 2000..) => "4K",
    (2500.., _) | (_, 1400..) => "1440p",
    (1800.., _) | (_, 1000..) => "1080p",
    (1200.., _) | (_, 700..) => "720p",
    (_, 540..) => "576p",
    (_, 450..) => "480p",
    _ => "SD",
  }
}

fn frame_rate(value: &str) -> Option<f64> {
  let (n, d) = value.split_once('/')?;
  let rate = n.parse::<f64>().ok()? / d.parse::<f64>().ok()?;
  (rate.is_finite() && rate > 0.0).then_some(rate)
}

fn hdr_modes(stream: &Stream) -> Vec<String> {
  let mut result = Vec::new();
  if let Some(dovi) = stream
    .side_data_list
    .iter()
    .find(|entry| entry.side_data_type.contains("DOVI"))
  {
    result.push(dovi.dv_profile.map_or_else(
      || "Dolby Vision".to_owned(),
      |profile| format!("Dolby Vision P{profile}"),
    ));
  }
  if stream.side_data_list.iter().any(is_hdr10_plus) {
    result.push("HDR10+".into());
  }
  match stream.color_transfer.as_deref() {
    Some("smpte2084") if !result.iter().any(|mode| mode == "HDR10+") => result.push("PQ".into()),
    Some("arib-std-b67") => result.push("HLG".into()),
    _ => (),
  }
  result
}

fn is_hdr10_plus(entry: &SideData) -> bool {
  entry.side_data_type.contains("2094-40") || entry.side_data_type.contains("HDR10+")
}

impl Stream {
  fn tag(&self, key: &str) -> Option<&str> {
    self
      .tags
      .iter()
      .find(|(name, _)| name.eq_ignore_ascii_case(key))
      .map(|(_, value)| value.as_str())
      .filter(|value| !value.trim().is_empty())
  }

  fn flag(&self, key: &str) -> bool {
    self.disposition.get(key) == Some(&1)
  }

  fn into_track(self) -> Option<Track> {
    let kind = match self.codec_type.as_deref()? {
      "video" if !self.flag("attached_pic") && !self.flag("still_image") => TrackKind::Video,
      "audio" => TrackKind::Audio,
      "subtitle" => TrackKind::Subtitle,
      _ => return None,
    };
    let title = self.tag("title").map(str::to_owned);
    let label = crate::library::key(title.as_deref().unwrap_or_default());
    let words = label.split_whitespace().collect::<Vec<_>>();
    let language_tag = self.tag("language").map(str::to_owned);
    let language = language::embedded(language_tag.as_deref(), title.as_deref());
    let bit_depth = self
      .bits_per_raw_sample
      .as_deref()
      .and_then(number)
      .or(self.bits_per_sample.filter(|depth| *depth > 0))
      .or_else(|| {
        self.pix_fmt.as_ref().and_then(|pix| {
          if matches!(
            pix.as_str(),
            "yuv420p"
              | "yuv422p"
              | "yuv444p"
              | "yuvj420p"
              | "yuvj422p"
              | "yuvj444p"
              | "nv12"
              | "rgb24"
              | "bgr24"
              | "gray"
          ) {
            return Some(8);
          }
          DEPTH
            .captures(pix)
            .and_then(|value| value.get(1).or_else(|| value.get(2)))
            .and_then(|part| part.as_str().parse().ok())
        })
      });
    let hdr = hdr_modes(&self);
    let bitrate = self
      .bit_rate
      .as_deref()
      .and_then(number)
      .or_else(|| self.tag("BPS").and_then(number))
      .or_else(|| self.tag("BPS-eng").and_then(number));
    Some(Track {
      index: self.index,
      kind,
      language,
      language_tag,
      title,
      bitrate,
      hdr,
      bit_depth,
      width: self.width,
      height: self.height,
      resolution: self
        .width
        .zip(self.height)
        .map(|(w, h)| resolution(w, h).to_owned()),
      frame_rate: self.avg_frame_rate.as_deref().and_then(frame_rate),
      sample_rate: self.sample_rate.as_deref().and_then(number),
      default: self.flag("default"),
      forced: self.flag("forced")
        || words
          .iter()
          .any(|word| matches!(*word, "forced" | "forzados" | "forcada")),
      hearing_impaired: self.flag("hearing_impaired") || words.contains(&"sdh"),
      dub: self.flag("dub")
        || words
          .iter()
          .any(|word| matches!(*word, "dub" | "dubbed" | "dublado" | "dublagem" | "doblaje")),
      original: self.flag("original"),
      commentary: self.flag("comment") || words.contains(&"commentary"),
      visual_impaired: self.flag("visual_impaired") || label.contains("audio description"),
      codec: self.codec_name,
      profile: self.profile,
      pixel_format: self.pix_fmt,
      channels: self.channels,
      channel_layout: self.channel_layout,
      color_transfer: self.color_transfer,
      color_primaries: self.color_primaries,
    })
  }
}

fn number<T: std::str::FromStr + PartialOrd + Default>(value: &str) -> Option<T> {
  value
    .parse::<T>()
    .ok()
    .filter(|value| *value > T::default())
}

async fn ffprobe<T: serde::de::DeserializeOwned>(
  exe: &OsStr,
  path: &Path,
  arguments: &[&str],
) -> anyhow::Result<T> {
  let mut command = Command::new(exe);
  #[cfg(windows)]
  command.creation_flags(0x08000000);
  command.kill_on_drop(true).args([
    "-v",
    "error",
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    FORMATS,
  ]);
  command
    .args(arguments)
    .args(["-of", "json", "-i"])
    .arg(path);
  let data = timeout(Duration::from_secs(25), command.output())
    .await
    .context("ffprobe timed out")?
    .context("Could not start ffprobe. Install FFmpeg or set CINEPHILE_FFPROBE.")?;
  if !data.status.success() {
    let message = String::from_utf8_lossy(&data.stderr);
    bail!(
      "{}",
      message
        .lines()
        .next()
        .unwrap_or("ffprobe could not read this file")
    );
  }
  serde_json::from_slice(&data.stdout).context("Invalid JSON from ffprobe")
}

pub async fn inspect(exe: &OsStr, path: &Path) -> anyhow::Result<Media> {
  let output: Output = ffprobe(exe, path, &["-show_streams", "-show_format"]).await?;
  let mut tracks = output
    .streams
    .into_iter()
    .filter_map(Stream::into_track)
    .collect::<Vec<_>>();
  let filename = crate::library::stem(path).to_ascii_lowercase();
  let hdr10_plus_hint = filename.contains("hdr10+") || filename.contains("hdr10plus");
  if hdr10_plus_hint
    && let Some(track) = tracks
      .iter_mut()
      .find(|track| track.kind == TrackKind::Video && track.hdr.iter().any(|mode| mode == "PQ"))
  {
    let selector = track.index.to_string();
    let frames: anyhow::Result<Frames> = ffprobe(
      exe,
      path,
      &[
        "-select_streams",
        &selector,
        "-read_intervals",
        "%+#32",
        "-show_frames",
        "-show_entries",
        "frame_side_data=side_data_type",
      ],
    )
    .await;
    if frames.is_ok_and(|data| {
      data
        .frames
        .iter()
        .any(|frame| frame.side_data_list.iter().any(is_hdr10_plus))
    }) {
      track.hdr.retain(|mode| mode != "PQ");
      track.hdr.push("HDR10+".into());
    }
  }
  for track in &mut tracks {
    if track.hdr.as_slice() == ["PQ"]
      && track.color_primaries.as_deref() == Some("bt2020")
      && track.bit_depth == Some(10)
    {
      track.hdr[0] = "HDR10".into();
    }
  }
  let (container, duration, bitrate) = output.format.map_or((None, None, None), |format| {
    (
      format.format_name,
      format
        .duration
        .as_deref()
        .and_then(number::<f64>)
        .filter(|value| value.is_finite()),
      format.bit_rate.as_deref().and_then(number),
    )
  });
  Ok(Media {
    container,
    duration,
    bitrate,
    tracks,
  })
}
