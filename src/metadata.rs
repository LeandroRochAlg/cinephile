use crate::{
  catalog::Library,
  library::{self, Kind},
};
use anyhow::{Context, ensure};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
  Tmdb,
  Wikidata,
}

#[derive(Clone, Copy)]
pub enum Lookup {
  Interactive,
  Batch,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Reference {
  pub provider: Provider,
  pub id: String,
  pub series: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Details {
  pub title: String,
  pub year: Option<u16>,
  pub kind: Kind,
  #[serde(default)]
  pub directors: Vec<String>,
  pub original_language: Option<String>,
  pub poster_url: Option<String>,
  pub letterboxd_url: Option<String>,
  pub reference: Option<Reference>,
  #[serde(default)]
  pub tmdb_id: Option<u64>,
}

impl Details {
  pub fn tmdb_reference(&self) -> Option<Reference> {
    if let Some(reference) = self
      .reference
      .as_ref()
      .filter(|source| source.provider == Provider::Tmdb)
    {
      return Some(reference.clone());
    }
    Some(Reference {
      provider: Provider::Tmdb,
      id: self.tmdb_id?.to_string(),
      series: self.kind.is_series(),
    })
  }

  pub fn validate(&mut self) -> anyhow::Result<()> {
    self.title = self.title.trim().to_owned();
    ensure!(
      !self.title.is_empty() && self.title.len() <= 500,
      "Enter a title up to 500 bytes"
    );
    if let Some(url) = &self.poster_url {
      https_url(url)?;
    }
    if let Some(url) = &self.letterboxd_url {
      let url = https_url(url)?;
      ensure!(
        matches!(
          url.host_str(),
          Some("letterboxd.com" | "www.letterboxd.com" | "boxd.it")
        ),
        "Enter a Letterboxd link"
      );
    }
    Ok(())
  }
}

pub fn https_url(value: &str) -> anyhow::Result<Url> {
  let url = Url::parse(value)?;
  ensure!(
    url.scheme() == "https"
      && url.host_str().is_some()
      && url.username().is_empty()
      && url.password().is_none(),
    "Enter a valid HTTPS URL"
  );
  Ok(url)
}

#[derive(Clone, Serialize)]
pub struct Candidate {
  pub details: Details,
  pub description: Option<String>,
  #[serde(skip)]
  names: Vec<String>,
}

pub fn visible_details<'a>(
  library: &'a Library,
  records: &'a BTreeMap<String, Details>,
) -> BTreeMap<&'a str, &'a Details> {
  let mut years_by_base = BTreeMap::<&str, usize>::new();
  let base = |id: &'a str| {
    id.rsplit_once('-')
      .and_then(|(base, suffix)| (suffix.len() == 4 && year(suffix).is_some()).then_some(base))
  };
  for work in &library.works {
    if let Some(base) = base(&work.id) {
      *years_by_base.entry(base).or_default() += 1;
    }
  }
  library
    .works
    .iter()
    .filter_map(|work| {
      let id = work.id.as_str();
      let record = records.get(id).or_else(|| {
        let base = base(id)?;
        (years_by_base.get(base) == Some(&1))
          .then(|| records.get(base))
          .flatten()
      })?;
      Some((id, record))
    })
    .collect()
}

pub fn confident(candidates: &[Candidate], title: &str, year: Option<u16>) -> Option<Reference> {
  let key = library::key(title);
  let named = candidates
    .iter()
    .filter(|candidate| candidate.names.iter().any(|name| library::key(name) == key));
  let mut ranked = named
    .filter_map(|candidate| {
      let distance = match year {
        Some(year) => year.abs_diff(candidate.details.year?),
        None => 0,
      };
      let reference = candidate.details.reference.as_ref()?;
      let tolerance = u16::from(reference.provider == Provider::Tmdb);
      (distance <= tolerance).then_some((distance, reference))
    })
    .collect::<Vec<_>>();
  ranked.sort_by_key(|(distance, _)| *distance);
  let (closest, best) = *ranked.first()?;
  ranked
    .iter()
    .skip(1)
    .all(|(distance, _)| *distance > closest)
    .then(|| best.clone())
}

#[derive(Clone, Deserialize, Serialize)]
pub struct EpisodeDetails {
  pub number: u16,
  pub title: String,
  pub overview: Option<String>,
  pub air_date: Option<String>,
}

pub async fn season(
  client: &Client,
  token: &str,
  id: u64,
  season: u16,
  locale: &str,
) -> anyhow::Result<Vec<EpisodeDetails>> {
  let data = json(
    client
      .get(format!(
        "https://api.themoviedb.org/3/tv/{id}/season/{season}"
      ))
      .bearer_auth(token)
      .query(&[("language", locale)]),
  )
  .await?;
  Ok(
    values(&data["episodes"])
      .filter_map(|item| {
        Some(EpisodeDetails {
          number: u16::try_from(item["episode_number"].as_u64()?).ok()?,
          title: string(&item["name"])?,
          overview: string(&item["overview"]),
          air_date: string(&item["air_date"]),
        })
      })
      .collect(),
  )
}

pub async fn search(
  client: &Client,
  provider: Provider,
  token: Option<&str>,
  title: &str,
  series: bool,
  lookup: Lookup,
) -> anyhow::Result<Vec<Candidate>> {
  let title = title.trim();
  ensure!(
    !title.is_empty() && title.len() <= 500,
    "Enter a title up to 500 bytes"
  );
  match provider {
    Provider::Tmdb => {
      let token = token.context("Configure a TMDB Read Access Token in Settings")?;
      let resource = if series { "tv" } else { "movie" };
      let url = format!("https://api.themoviedb.org/3/search/{resource}");
      let data = json(
        client
          .get(url)
          .bearer_auth(token)
          .query(&[("query", title), ("include_adult", "false")]),
      )
      .await?;
      Ok(
        values(&data["results"])
          .take(12)
          .filter_map(|value| tmdb(value, series))
          .collect(),
      )
    }
    Provider::Wikidata => {
      let property = if series { "P4983" } else { "P4947" };
      let title = title.replace(['"', '\\'], " ");
      let query = format!("\"{title}\" haswbstatement:{property}");
      let hits = wikidata(
        client,
        lookup,
        &[
          ("action", "query"),
          ("list", "search"),
          ("srsearch", &query),
          ("srlimit", "10"),
          ("srnamespace", "0"),
        ],
      )
      .await?;
      let ids = values(&hits["query"]["search"])
        .filter_map(|item| item["title"].as_str())
        .filter(|id| valid_qid(id))
        .collect::<Vec<_>>();
      if ids.is_empty() {
        return Ok(Vec::new());
      }
      let records = entities(
        client,
        lookup,
        &ids.join("|"),
        "labels|descriptions|aliases|claims",
      )
      .await?;
      Ok(
        ids
          .iter()
          .filter_map(|id| wikidata_candidate(&records["entities"][id], series))
          .collect(),
      )
    }
  }
}

pub async fn details(
  client: &Client,
  token: Option<&str>,
  reference: &Reference,
  lookup: Lookup,
) -> anyhow::Result<Details> {
  let mut details = match reference.provider {
    Provider::Tmdb => {
      let id: u64 = reference.id.parse().context("Invalid TMDB ID")?;
      let token = token.context("Configure a TMDB Read Access Token in Settings")?;
      let resource = if reference.series { "tv" } else { "movie" };
      let url = format!("https://api.themoviedb.org/3/{resource}/{id}");
      let data = json(
        client
          .get(url)
          .bearer_auth(token)
          .query(&[("append_to_response", "credits")]),
      )
      .await?;
      tmdb(&data, reference.series)
        .context("TMDB returned an incomplete title")?
        .details
    }
    Provider::Wikidata => {
      ensure!(valid_qid(&reference.id), "Invalid Wikidata ID");
      let data = entities(
        client,
        lookup,
        &reference.id,
        "labels|descriptions|aliases|claims",
      )
      .await?;
      let entity = &data["entities"][&reference.id];
      let mut record = wikidata_candidate(entity, reference.series)
        .context("Wikidata returned an incomplete title")?
        .details;
      let director_ids = claims(entity, "P57")
        .filter_map(|claim| claim["id"].as_str())
        .filter(|id| valid_qid(id))
        .take(20)
        .collect::<Vec<_>>();
      if !director_ids.is_empty() {
        let people = entities(client, lookup, &director_ids.join("|"), "labels").await?;
        record.directors = director_ids
          .iter()
          .filter_map(|id| label(&people["entities"][id], "labels"))
          .map(str::to_owned)
          .collect();
      }
      record
    }
  };
  details.validate()?;
  Ok(details)
}

fn tmdb(value: &Value, series: bool) -> Option<Candidate> {
  let tmdb_id = value["id"].as_u64()?;
  let id = tmdb_id.to_string();
  let title = value[if series { "name" } else { "title" }]
    .as_str()?
    .to_owned();
  let original = value[if series {
    "original_name"
  } else {
    "original_title"
  }]
  .as_str();
  let names = std::iter::once(title.clone())
    .chain(original.map(str::to_owned))
    .collect();
  let year = value[if series {
    "first_air_date"
  } else {
    "release_date"
  }]
  .as_str()
  .and_then(year);
  let documentary = values(&value["genre_ids"]).any(|value| value.as_u64() == Some(99))
    || values(&value["genres"]).any(|value| value["id"].as_u64() == Some(99));
  let directors = values(&value["credits"]["crew"])
    .filter(|person| person["job"] == "Director")
    .filter_map(|person| person["name"].as_str())
    .map(str::to_owned)
    .collect();
  let poster_url = value["poster_path"]
    .as_str()
    .filter(|path| path.starts_with('/') && !path[1..].contains('/'))
    .map(|path| format!("https://image.tmdb.org/t/p/w500{path}"));
  let letterboxd_url = (!series).then(|| format!("https://letterboxd.com/tmdb/{id}/"));
  Some(Candidate {
    details: Details {
      title,
      year,
      kind: kind(series, documentary),
      directors,
      original_language: string(&value["original_language"]),
      poster_url,
      letterboxd_url,
      tmdb_id: Some(tmdb_id),
      reference: Some(Reference {
        provider: Provider::Tmdb,
        id,
        series,
      }),
    },
    description: string(&value["overview"]),
    names,
  })
}

fn wikidata_candidate(value: &Value, series: bool) -> Option<Candidate> {
  let id = value["id"].as_str()?.to_owned();
  let tmdb_property = if series { "P4983" } else { "P4947" };
  let tmdb = claims(value, tmdb_property)
    .find_map(Value::as_str)
    .and_then(|id| id.parse::<u64>().ok())?;
  let title = label(value, "labels")?.to_owned();
  let description = label(value, "descriptions").map(str::to_owned);
  let names = ["en", "pt", "mul"]
    .into_iter()
    .flat_map(|lang| {
      value["labels"][lang]["value"]
        .as_str()
        .into_iter()
        .chain(values(&value["aliases"][lang]).filter_map(|alias| alias["value"].as_str()))
    })
    .chain(claims(value, "P1476").filter_map(|claim| claim["text"].as_str()))
    .map(str::to_owned)
    .collect();
  let year = [if series { "P580" } else { "P577" }, "P571", "P577"]
    .into_iter()
    .find_map(|property| {
      claims(value, property)
        .filter_map(|claim| claim["time"].as_str())
        .filter_map(|date| year(date.trim_start_matches('+')))
        .min()
    })
    .or_else(|| {
      description
        .as_deref()
        .and_then(|text| text.split_whitespace().find_map(year))
    });
  let doc = ["P31", "P136"]
    .into_iter()
    .flat_map(|property| claims(value, property))
    .any(|claim| {
      matches!(
        claim["id"].as_str(),
        Some("Q93204" | "Q15303305" | "Q21191270")
      )
    })
    || description
      .as_ref()
      .is_some_and(|value| value.to_ascii_lowercase().contains("documentary"));
  let letterboxd_url = claims(value, "P6127")
    .find_map(Value::as_str)
    .filter(|slug| !slug.is_empty() && slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
    .map(|slug| format!("https://letterboxd.com/film/{slug}/"))
    .or_else(|| (!series).then(|| format!("https://letterboxd.com/tmdb/{tmdb}/")));
  let poster_url = claims(value, "P3383")
    .find_map(Value::as_str)
    .and_then(|filename| {
      let mut url = Url::parse("https://commons.wikimedia.org/wiki/Special:FilePath/").ok()?;
      url.path_segments_mut().ok()?.pop_if_empty().push(filename);
      url.query_pairs_mut().append_pair("width", "330");
      Some(url.to_string())
    });
  Some(Candidate {
    details: Details {
      title,
      year,
      kind: kind(series, doc),
      directors: Vec::new(),
      original_language: None,
      poster_url,
      letterboxd_url,
      tmdb_id: Some(tmdb),
      reference: Some(Reference {
        provider: Provider::Wikidata,
        id,
        series,
      }),
    },
    description,
    names,
  })
}

fn year(date: &str) -> Option<u16> {
  date
    .get(..4)?
    .parse::<u16>()
    .ok()
    .filter(|year| (1880..=2099).contains(year))
}
fn kind(series: bool, documentary: bool) -> Kind {
  match (series, documentary) {
    (true, true) => Kind::DocumentarySeries,
    (true, false) => Kind::Series,
    (false, true) => Kind::Documentary,
    (false, false) => Kind::Movie,
  }
}

fn values(value: &Value) -> impl Iterator<Item = &Value> {
  value.as_array().into_iter().flatten()
}
fn string(value: &Value) -> Option<String> {
  value
    .as_str()
    .filter(|value| !value.is_empty())
    .map(str::to_owned)
}
fn label<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
  ["en", "mul", "pt"]
    .into_iter()
    .find_map(|lang| value[key][lang]["value"].as_str())
}
fn claims<'a>(value: &'a Value, property: &str) -> impl Iterator<Item = &'a Value> {
  values(&value["claims"][property])
    .filter(|claim| claim["rank"] != "deprecated")
    .map(|claim| &claim["mainsnak"]["datavalue"]["value"])
}
fn valid_qid(id: &str) -> bool {
  id.strip_prefix('Q').is_some_and(|rest| {
    !rest.is_empty() && rest.len() < 20 && rest.bytes().all(|c| c.is_ascii_digit())
  })
}

async fn json(request: reqwest::RequestBuilder) -> anyhow::Result<Value> {
  Ok(request.send().await?.error_for_status()?.json().await?)
}

async fn wikidata(
  client: &Client,
  lookup: Lookup,
  query: &[(&str, &str)],
) -> anyhow::Result<Value> {
  for attempt in 0..3 {
    let request = client
      .get("https://www.wikidata.org/w/api.php")
      .query(&[("format", "json")])
      .query(query);
    let request = match lookup {
      Lookup::Interactive => request,
      Lookup::Batch => request.query(&[("maxlag", "5")]),
    };
    let data = json(request).await?;
    match data["error"]["code"].as_str() {
      None => return Ok(data),
      Some("maxlag") if attempt < 2 => {
        tokio::time::sleep(Duration::from_secs(5 * (attempt + 1))).await
      }
      Some(code) => anyhow::bail!("Wikidata API error ({code})"),
    }
  }
  unreachable!("The final attempt returns the response or an error")
}

async fn entities(
  client: &Client,
  lookup: Lookup,
  ids: &str,
  props: &str,
) -> anyhow::Result<Value> {
  wikidata(
    client,
    lookup,
    &[
      ("action", "wbgetentities"),
      ("ids", ids),
      ("props", props),
      ("languages", "en|pt|mul"),
    ],
  )
  .await
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn accepts_a_unique_nearby_tmdb_year_and_rejects_tied_remakes() {
    let result = |id, year| {
      tmdb(
        &json!({"id": id, "title": "Example Title", "release_date": format!("{year}-10-01")}),
        false,
      )
      .unwrap()
    };
    let earlier = result(1, 2020);
    assert_eq!(
      confident(std::slice::from_ref(&earlier), "Example Title", Some(2021))
        .unwrap()
        .id,
      "1"
    );
    assert!(
      confident(
        &[earlier.clone(), result(2, 2022)],
        "Example Title",
        Some(2021)
      )
      .is_none()
    );
    assert!(confident(&[earlier.clone(), result(2, 2022)], "Example Title", None).is_none());
    assert_eq!(
      confident(&[earlier], "Example Title", None).unwrap().id,
      "1"
    );
  }
}
