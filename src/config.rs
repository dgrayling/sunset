//! Loading and validating `config.toml`.

use crate::color::{MAX_TEMP, MIN_TEMP, NEUTRAL_TEMP};
use crate::schedule::{Point, Schedule};
use anyhow::{Context, Result, bail};
use chrono::NaiveTime;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

macro_rules! header {
    () => {
        r#"# Sunset schedule.
#
# Each [[point]] sets the colour temperature (Kelvin) from a time of day.
# The change fades in starting at `time` and lasting `fade`
# ("0", "45s", "30m", "1h30m"). A fade must end before the next point.
# 6500 is a normal screen; lower is warmer (1000-10000 allowed).
#
# Changes to this file are picked up automatically.
"#
    };
}

pub const DEFAULT_CONFIG: &str = concat!(
    header!(),
    r#"
# How often to re-check the schedule and re-apply the colours.
update_interval_secs = 5

# Used only when there are no points.
day_temp = 6500

[[point]]
time = "07:00"
temp = 6500
fade = "30m"

[[point]]
time = "19:00"
temp = 4500
fade = "1h"

[[point]]
time = "22:00"
temp = 3400
fade = "45m"
"#
);

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub schedule: Schedule,
    pub update_interval: Duration,
}

/// The config as written in the file, before validation. The schedule editor edits this.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(default = "default_interval")]
    pub update_interval_secs: u64,
    #[serde(default = "default_temp")]
    pub day_temp: u32,
    #[serde(default)]
    pub point: Vec<DraftPoint>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DraftPoint {
    pub time: String,
    pub temp: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<String>,
}

fn default_interval() -> u64 {
    5
}

fn default_temp() -> u32 {
    NEUTRAL_TEMP
}

/// `<config dir>/sunset/config.toml`, e.g. `~/Library/Application Support/sunset/config.toml`.
pub fn default_path() -> Result<PathBuf> {
    let base = directories::BaseDirs::new().context("could not find home directory")?;
    Ok(base.config_dir().join("sunset").join("config.toml"))
}

/// Writes `DEFAULT_CONFIG` to `path` if nothing is there yet.
pub fn ensure_exists(path: &Path) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    std::fs::write(path, DEFAULT_CONFIG).with_context(|| format!("writing {}", path.display()))
}

pub fn load(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&text)
}

pub fn parse(text: &str) -> Result<Config> {
    validate(toml::from_str(text)?)
}

pub fn load_draft(path: &Path) -> Result<Draft> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(toml::from_str(&text)?)
}

/// Validates `draft` and writes it to `path`, replacing the file in one step.
pub fn save_draft(path: &Path, draft: Draft) -> Result<()> {
    let mut draft = draft;
    draft.point.sort_by(|a, b| a.time.cmp(&b.time));
    let text = format!("{}\n{}", header!(), toml::to_string(&draft)?);
    validate(draft)?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
}

pub fn validate(raw: Draft) -> Result<Config> {
    if raw.update_interval_secs == 0 {
        bail!("update_interval_secs must be at least 1");
    }
    check_temp(raw.day_temp)?;

    let points = raw
        .point
        .into_iter()
        .map(|p| {
            let time = NaiveTime::parse_from_str(&p.time, "%H:%M")
                .or_else(|_| NaiveTime::parse_from_str(&p.time, "%H:%M:%S"))
                .with_context(|| format!("invalid time {:?}, expected HH:MM", p.time))?;
            check_temp(p.temp)?;
            let fade = match p.fade {
                Some(f) => humantime::parse_duration(&f)
                    .with_context(|| format!("invalid fade {f:?} at {}", p.time))?,
                None => Duration::ZERO,
            };
            Ok(Point { time, temp: p.temp, fade })
        })
        .collect::<Result<Vec<_>>>()?;

    Ok(Config {
        schedule: Schedule::new(points, raw.day_temp)?,
        update_interval: Duration::from_secs(raw.update_interval_secs),
    })
}

fn check_temp(temp: u32) -> Result<()> {
    if !(MIN_TEMP..=MAX_TEMP).contains(&temp) {
        bail!("temperature {temp}K is outside {MIN_TEMP}-{MAX_TEMP}K");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_parses() {
        let c = parse(DEFAULT_CONFIG).unwrap();
        assert_eq!(c.schedule.points().len(), 3);
        assert_eq!(c.update_interval, Duration::from_secs(5));
        assert_eq!(c.schedule.points()[1].fade, Duration::from_secs(3600));
    }

    #[test]
    fn minimal_config() {
        let c = parse("[[point]]\ntime = \"08:30:15\"\ntemp = 5000\n").unwrap();
        assert_eq!(c.schedule.points()[0].fade, Duration::ZERO);
    }

    #[test]
    fn rejects_bad_values() {
        assert!(parse("[[point]]\ntime = \"25:00\"\ntemp = 5000\n").is_err());
        assert!(parse("[[point]]\ntime = \"08:00\"\ntemp = 200\n").is_err());
        assert!(parse("[[point]]\ntime = \"08:00\"\ntemp = 5000\nfade = \"soon\"\n").is_err());
        assert!(parse("typo = 1\n").is_err());
    }

    #[test]
    fn saved_draft_round_trips() {
        let path = std::env::temp_dir().join(format!("sunset-test-{}.toml", std::process::id()));
        let mut draft: Draft = toml::from_str(DEFAULT_CONFIG).unwrap();
        draft.point.reverse();
        save_draft(&path, draft).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(text.starts_with("# Sunset schedule."));
        assert_eq!(parse(&text).unwrap(), parse(DEFAULT_CONFIG).unwrap());
        // Points are written in time order.
        assert!(text.find("07:00").unwrap() < text.find("22:00").unwrap());
    }

    #[test]
    fn invalid_draft_is_not_saved() {
        let path = std::env::temp_dir().join(format!("sunset-test-bad-{}.toml", std::process::id()));
        let mut draft: Draft = toml::from_str(DEFAULT_CONFIG).unwrap();
        draft.point[0].temp = 50;
        assert!(save_draft(&path, draft).is_err());
        assert!(!path.exists());
    }
}
