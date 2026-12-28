use crate::library::{key, stem};
use isolang::Language;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::Path, sync::LazyLock};

static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>|\{[^}]*\}|\\[Nn]").unwrap());
static FILENAME_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
  Regex::new(r"(?i)(?:[ ._-]+(?:forced|sdh|cc|hi|dub|dubbed|dublado|dual|song[ ._-]+ver))+$")
    .unwrap()
});
static REGION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]{2}$|^\d{3}$").unwrap());
const NAMES: &[(&str, &[&str])] = &[
  (
    "pt-BR",
    &[
      "brazilian portuguese",
      "portuguese brazil",
      "portugues brasil",
      "portugues brasileiro",
      "brazilian",
    ],
  ),
  (
    "es-419",
    &[
      "latin american spanish",
      "spanish latin america",
      "espanol latino",
      "latino",
    ],
  ),
  ("pt", &["portugues", "portuguese"]),
  ("en", &["english", "ingles"]),
  ("es", &["spanish", "espanol", "castellano"]),
  ("fr", &["french", "francais", "frances"]),
  ("ja", &["japanese", "japones", "日本語"]),
  ("it", &["italian", "italiano"]),
  ("de", &["german", "deutsch", "alemao"]),
  ("zh", &["chinese", "mandarin", "中文"]),
  ("yue", &["cantonese", "cantones", "廣東話"]),
  ("ko", &["korean", "coreano", "한국어"]),
  ("ru", &["russian", "russo", "русский"]),
  ("ar", &["arabic", "arabe", "العربية"]),
  ("nl", &["dutch", "nederlands"]),
  ("sv", &["swedish", "svenska"]),
  ("pl", &["polish", "polski"]),
  ("tr", &["turkish", "turkce"]),
];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TrackLanguage {
  pub code: String,
  pub source: LanguageSource,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LanguageSource {
  Tag,
  TrackTitle,
  Filename,
  SubtitleText,
}

fn code(input: &str) -> Option<String> {
  let cleaned = input.trim().to_ascii_lowercase().replace('_', "-");
  let (base, subtags) = cleaned.split_once('-').unwrap_or((&cleaned, ""));
  if matches!(base, "und" | "mul" | "zxx" | "mis") {
    return None;
  }
  let base = match base {
    "pob" | "pb" | "ptbr" | "porbr" => return Some("pt-BR".into()),
    "ptpt" => return Some("pt-PT".into()),
    "fre" => "fra",
    "ger" => "deu",
    "chi" => "zho",
    "cze" => "ces",
    "dut" => "nld",
    "rum" => "ron",
    "gre" => "ell",
    "per" => "fas",
    "alb" => "sqi",
    "arm" => "hye",
    "baq" => "eus",
    "bur" => "mya",
    "geo" => "kat",
    "ice" => "isl",
    "mac" => "mkd",
    "may" => "msa",
    "mao" => "mri",
    "slo" => "slk",
    "tib" => "bod",
    "wel" => "cym",
    "jp" => "ja",
    base => base,
  };
  let lang = Language::from_639_1(base).or_else(|| Language::from_639_3(base))?;
  let mut result = lang
    .to_639_1()
    .unwrap_or_else(|| lang.to_639_3())
    .to_owned();
  for part in subtags.split('-').filter(|part| !part.is_empty()) {
    if REGION.is_match(part) {
      result += &format!("-{}", part.to_ascii_uppercase());
    } else if part.len() == 4 && part.bytes().all(|byte| byte.is_ascii_lowercase()) {
      result += &format!("-{}{}", part[..1].to_ascii_uppercase(), &part[1..]);
    } else {
      return None;
    }
  }
  Some(result)
}

fn name(value: &str, suffix_only: bool) -> Option<String> {
  let normalized = key(value);
  let framed = format!(" {normalized} ");
  NAMES.iter().find_map(|(code, aliases)| {
    aliases
      .iter()
      .any(|alias| {
        normalized == *alias
          || normalized.ends_with(&format!(" {alias}"))
          || (!suffix_only && framed.contains(&format!(" {alias} ")))
      })
      .then(|| (*code).to_owned())
  })
}

pub fn embedded(tag: Option<&str>, title: Option<&str>) -> Option<TrackLanguage> {
  let declared = tag.and_then(|tag| code(tag).or_else(|| name(tag, true)));
  let titled = title.and_then(|title| name(title, false).or_else(|| code(title)));
  if let Some(declared) = declared {
    if let Some(titled) = titled.filter(|title| title.starts_with(&format!("{declared}-"))) {
      return Some(TrackLanguage {
        code: titled,
        source: LanguageSource::TrackTitle,
      });
    }
    return Some(TrackLanguage {
      code: declared,
      source: LanguageSource::Tag,
    });
  }
  titled.map(|code| TrackLanguage {
    code,
    source: LanguageSource::TrackTitle,
  })
}

fn filename(path: &Path) -> Option<String> {
  let name_segment = stem(path).trim_end_matches([')', ']', '}']);
  let name_segment = FILENAME_SUFFIX.replace(name_segment, "");
  let value = name_segment.trim_end_matches([')', ']', '}']);
  let parts = value
    .rsplit(['.', ' ', '_', '-', '[', '(', '{'])
    .filter(|part| !part.is_empty())
    .take(2)
    .collect::<Vec<_>>();
  if let [region, base] = parts.as_slice() {
    let plausible_region = matches!(
      region.to_ascii_lowercase().as_str(),
      "br" | "pt" | "us" | "gb" | "mx" | "es" | "ca" | "cn" | "tw" | "419"
    );
    if plausible_region && let Some(locale) = code(&format!("{base}-{region}")) {
      return Some(locale);
    }
  }
  if let Some(value) = name(value, true) {
    return Some(value);
  }
  if let Some(suffix) = parts.first() {
    // Release groups and ordinary title words can look like ISO 639-3 codes.
    let uncommon = [
      "eng", "por", "spa", "jpn", "fre", "fra", "ger", "deu", "ita", "rus", "kor", "chi", "zho",
      "yue", "cmn", "ara", "pol", "dut", "nld", "swe", "dan", "nor", "fin", "cze", "ces", "tur",
      "gre", "ell", "heb", "ukr", "hin", "tha", "vie", "ind", "pob",
    ];
    if uncommon.contains(&suffix.to_ascii_lowercase().as_str())
      || (suffix.len() == 2
        && !matches!(
          suffix.to_ascii_lowercase().as_str(),
          "hi" | "cc" | "dv" | "hd" | "ma" | "la" | "it" | "in" | "of" | "to" | "br"
        ))
    {
      return code(suffix);
    }
    if suffix.eq_ignore_ascii_case("it") && value.ends_with(".it") {
      return Some("it".into());
    }
  }
  // External audio releases also put the language in the immediate directory name.
  let folder = path.parent()?.file_name()?.to_str()?;
  let folder = key(folder);
  let base = folder
    .strip_suffix(" sound")
    .or_else(|| folder.strip_suffix(" audio"))?;
  code(base).or_else(|| name(base, true))
}

fn read_text(path: &Path) -> Option<String> {
  let mut bytes = Vec::new();
  File::open(path)
    .ok()?
    .take(96 * 1024)
    .read_to_end(&mut bytes)
    .ok()?;
  let decoded = if let Some((encoding, length)) = encoding_rs::Encoding::for_bom(&bytes) {
    encoding.decode_without_bom_handling(&bytes[length..]).0
  } else if let Ok(text) = std::str::from_utf8(&bytes) {
    text.into()
  } else {
    encoding_rs::WINDOWS_1252.decode(&bytes).0
  };
  let is_ass = matches!(crate::library::extension(path).as_str(), "ass" | "ssa");
  let sample = decoded
    .lines()
    .filter_map(|line| {
      let line = line.trim();
      if is_ass {
        return line.strip_prefix("Dialogue:")?.splitn(10, ',').nth(9);
      }
      if line.contains("-->") || line == "WEBVTT" || !line.chars().any(char::is_alphabetic) {
        return None;
      }
      Some(line)
    })
    .take(300)
    .collect::<Vec<_>>()
    .join(" ");
  Some(MARKUP.replace_all(&sample, " ").into_owned())
}

pub fn external(path: &Path, subtitle: bool) -> Option<TrackLanguage> {
  let named = filename(path);
  let ext = crate::library::extension(path);
  let detected = (subtitle && matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt"))
    .then(|| read_text(path))
    .flatten()
    .filter(|text| text.chars().filter(|c| c.is_alphabetic()).take(180).count() >= 180)
    .and_then(|text| whatlang::detect(&text))
    .filter(|info| info.confidence() >= 0.88)
    .and_then(|info| code(info.lang().code()));
  match (named, detected) {
    (Some(named), Some(detected)) if named.split('-').next() != Some(&detected) => {
      Some(TrackLanguage {
        code: detected,
        source: LanguageSource::SubtitleText,
      })
    }
    (Some(code), _) => Some(TrackLanguage {
      code,
      source: LanguageSource::Filename,
    }),
    (None, Some(code)) => Some(TrackLanguage {
      code,
      source: LanguageSource::SubtitleText,
    }),
    _ => None,
  }
}
