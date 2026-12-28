//! Whether there is a newer Trunk. The question goes to a public file and says nothing about who asks.
use crate::{
    api,
    engine::cache_folder,
    error::{Error, Kind, Result},
    task::Task,
};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    path::PathBuf,
    time::{Duration, SystemTime},
};
use url::Url;

/// Written by every release. `docs/RELEASING.md` has the format.
const ANNOUNCED: &str = "https://www.engacademi.org/trunk/latest.json";
const DAY: Duration = Duration::from_secs(24 * 3600);

/// What the newest release says of itself. It has more, which the installers read.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub date: Option<String>,
    /// A page that says what is new.
    #[serde(default)]
    pub notes: Option<String>,
}

fn numbers(version: &str) -> Vec<u64> {
    let version = version.split(['-', '+']).next().unwrap_or_default();
    let parts = version.trim_start_matches('v').split('.');
    parts.map(|part| part.parse().unwrap_or(0)).collect()
}

impl Release {
    pub fn is_newer(&self) -> bool {
        numbers(&self.version) > numbers(env!("CARGO_PKG_VERSION"))
    }
}

/// Ask for the newest release, whatever it is.
pub fn newest(limit: Duration) -> Result<Release> {
    let other = env::var("TRUNK_LATEST_URL").ok();
    let other = other.filter(|_| cfg!(feature = "development-api"));
    let address = Url::parse(other.as_deref().unwrap_or(ANNOUNCED));
    let address = address.map_err(|e| Error::from(e.to_string()))?;
    let answer = api::ask_quietly(&address, limit)?;
    if answer.status != 200 {
        return Err(Error::new(
            Kind::NotFound,
            "The website does not say which Trunk is the newest. Try again later.",
        ));
    }
    answer.json()
}

fn mark() -> PathBuf {
    cache_folder().join("update-asked")
}

/// The release to tell somebody about who did not ask: once a day, and only a newer one. Whatever goes wrong here is
/// nobody's problem.
pub fn news(task: &Task) -> Option<Release> {
    let asked = mark().metadata().and_then(|meta| meta.modified()).ok();
    let since = |time: SystemTime| time.elapsed().unwrap_or_default();
    if task.is_cancelled() || asked.is_some_and(|time| since(time) < DAY) {
        return None;
    }
    fs::create_dir_all(cache_folder()).ok()?;
    File::create(mark()).ok()?;
    newest(Duration::from_secs(2))
        .ok()
        .filter(Release::is_newer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        let newer = |version: &str| {
            let release = Release {
                version: version.into(),
                date: None,
                notes: None,
            };
            release.is_newer()
        };
        assert!(newer("99.0.0") && newer("v99.1") && newer("1.500.0"));
        assert!(!newer(env!("CARGO_PKG_VERSION")) && !newer("0.0.9") && !newer("nonsense"));
    }
}
