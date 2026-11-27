use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    /// Follow the desktop's light/dark preference.
    System,
}

/// An in-overlay shortcut the user can rebind.
pub struct Shortcut {
    pub id: &'static str,
    pub label: &'static str,
    pub default: &'static str,
}

const fn shortcut(id: &'static str, label: &'static str, default: &'static str) -> Shortcut {
    Shortcut { id, label, default }
}

pub const SHORTCUTS: &[Shortcut] = &[
    shortcut("copy", "Copy", "ctrl-c"),
    shortcut("save", "Save", "ctrl-s"),
    shortcut("undo", "Undo", "ctrl-z"),
    shortcut("redo", "Redo", "ctrl-shift-z"),
    shortcut("delete", "Delete", "delete"),
    shortcut("tool-rect", "Rectangle", "r"),
    shortcut("tool-ellipse", "Ellipse", "e"),
    shortcut("tool-line", "Line / arrow", "l"),
    shortcut("tool-pen", "Pen", "p"),
    shortcut("tool-highlighter", "Highlighter", "h"),
    shortcut("tool-text", "Text", "t"),
    shortcut("tool-blur", "Blur", "b"),
    shortcut("tool-obfuscate", "Obfuscate", "o"),
    shortcut("tool-step", "Step", "n"),
];

/// Everything the settings page edits; stored as `config.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeChoice,
    /// Where Save starts; `None` means the Pictures/Screenshots default.
    pub save_dir: Option<PathBuf>,
    /// Shortcuts that differ from their default, by id. An empty string means unbound.
    pub keys: BTreeMap<String, String>,
    /// The global capture shortcut where the app registers it itself (Windows); `None` is
    /// the default. On Linux the desktop owns the shortcut and this is unused.
    pub capture_key: Option<String>,
}

pub const DEFAULT_CAPTURE_KEY: &str = "ctrl-shift-printscreen";

impl Config {
    pub fn capture_key(&self) -> &str {
        self.capture_key.as_deref().unwrap_or(DEFAULT_CAPTURE_KEY)
    }

    pub fn set_capture_key(&mut self, key: &str) {
        self.capture_key = (key != DEFAULT_CAPTURE_KEY).then(|| key.to_owned());
    }

    pub fn key(&self, id: &str) -> &str {
        match self.keys.get(id) {
            Some(key) => key,
            None => SHORTCUTS
                .iter()
                .find(|s| s.id == id)
                .map_or("", |s| s.default),
        }
    }

    /// Binds `key` to `id`. A key can only do one thing, so any other shortcut using it
    /// becomes unbound.
    pub fn set_key(&mut self, id: &str, key: &str) {
        for other in SHORTCUTS.iter().filter(|s| s.id != id) {
            if !key.is_empty() && self.key(other.id) == key {
                self.store(other.id, "");
            }
        }
        self.store(id, key);
    }

    fn store(&mut self, id: &str, key: &str) {
        let is_default = SHORTCUTS.iter().any(|s| s.id == id && s.default == key);
        if is_default {
            self.keys.remove(id);
        } else {
            self.keys.insert(id.to_owned(), key.to_owned());
        }
    }

    pub fn reset_keys(&mut self) {
        self.keys.clear();
    }
}

/// `ctrl-shift-z` → `Ctrl+Shift+Z`.
pub fn display_key(key: &str) -> String {
    if key.is_empty() {
        return "—".into();
    }
    // The key itself may be "-", as in "ctrl--".
    let (modifiers, name) = match key.strip_suffix('-') {
        Some(rest) => (rest.trim_end_matches('-'), "-"),
        None => key.rsplit_once('-').unwrap_or(("", key)),
    };
    modifiers
        .split('-')
        .filter(|part| !part.is_empty())
        .chain([name])
        .map(|part| {
            if part == "printscreen" {
                return "PrtSc".to_owned();
            }
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_fall_back_to_defaults_and_only_overrides_are_stored() {
        let mut config = Config::default();
        assert_eq!(config.key("copy"), "ctrl-c");
        config.set_key("copy", "ctrl-shift-c");
        assert_eq!(config.key("copy"), "ctrl-shift-c");
        assert_eq!(config.keys.len(), 1);
        config.set_key("copy", "ctrl-c");
        assert!(config.keys.is_empty());
    }

    #[test]
    fn taking_a_key_unbinds_whatever_had_it() {
        let mut config = Config::default();
        config.set_key("tool-text", "r");
        assert_eq!(config.key("tool-text"), "r");
        assert_eq!(config.key("tool-rect"), "");
        config.reset_keys();
        assert_eq!(config.key("tool-rect"), "r");
        assert_eq!(config.key("tool-text"), "t");
    }

    #[test]
    fn config_round_trips_through_toml_and_tolerates_missing_fields() {
        let mut config = Config {
            theme: ThemeChoice::Light,
            save_dir: Some("/tmp/shots".into()),
            ..Default::default()
        };
        config.set_key("undo", "alt-z");
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
        assert_eq!(toml::from_str::<Config>("").unwrap(), Config::default());
        assert_eq!(
            toml::from_str::<Config>("theme = \"system\"")
                .unwrap()
                .theme,
            ThemeChoice::System
        );
    }

    #[test]
    fn keys_are_displayed_readably() {
        assert_eq!(display_key("ctrl-shift-z"), "Ctrl+Shift+Z");
        assert_eq!(display_key("delete"), "Delete");
        assert_eq!(display_key("r"), "R");
        assert_eq!(display_key("ctrl--"), "Ctrl+-");
        assert_eq!(display_key(""), "—");
        assert_eq!(display_key("ctrl-shift-printscreen"), "Ctrl+Shift+PrtSc");
    }

    #[test]
    fn only_a_changed_capture_key_is_stored() {
        let mut config = Config::default();
        assert_eq!(config.capture_key(), DEFAULT_CAPTURE_KEY);
        config.set_capture_key("alt-s");
        assert_eq!(config.capture_key(), "alt-s");
        config.set_capture_key(DEFAULT_CAPTURE_KEY);
        assert_eq!(config.capture_key, None);
    }
}
