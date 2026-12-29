use serde::Serialize;

#[derive(Serialize)]
pub struct Volume {
  pub label: String,
  pub total: u64,
  pub used: u64,
}

pub fn volumes(sources: &[crate::settings::Source]) -> Vec<Volume> {
  #[cfg(windows)]
  {
    crate::windows_tools::volumes(sources)
  }
  #[cfg(not(windows))]
  {
    let _ = sources;
    Vec::new()
  }
}
