use std::path::PathBuf;

use anyhow::{Context as _, Result};
use crabshot_ui::Config;

pub fn path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("crabshot")
        .join("config.toml")
}

/// A missing file means defaults. An unreadable one is reported and also means defaults,
/// so a typo can't stop the app from starting.
pub fn load() -> Config {
    let path = path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Config::default(),
        Err(err) => {
            log::warn!("could not read {}: {err}", path.display());
            return Config::default();
        }
    };
    toml::from_str(&text).unwrap_or_else(|err| {
        log::warn!("ignoring invalid {}: {err}", path.display());
        Config::default()
    })
}

pub fn save(config: &Config) -> Result<()> {
    let path = path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = toml::to_string_pretty(config)?;
    std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
}
