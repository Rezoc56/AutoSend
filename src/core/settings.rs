//! Settings persistence.
//!
//! * Same location as the Python version: `%APPDATA%\Rezoc Studio\AutoSend\settings.json`.
//! * Same JSON keys (`key`, `text`, `delay`, `mode`, `sequential`, `humanize`, `topmost`)
//!   plus `input` and `hold_interval`, so users of the Python build keep their saved text
//!   and options, and older Rust settings files load with sensible defaults.
//! * Loading is lenient: broken JSON, wrong types or out-of-range values never crash
//!   the app — every field falls back to its default and the delay is clamped.
//! * Saving is atomic (write to a temp file + rename) so a crash mid-write cannot
//!   corrupt the settings file.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::core::engine::{InputMethod, MAX_DELAY_SECS, SendMode};

pub const APP_ORG_DIR: &str = "Rezoc Studio";
pub const APP_DIR: &str = "AutoSend";
pub const SETTINGS_FILE: &str = "settings.json";
pub const LEGACY_FILE: &str = "settings.txt";

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Hotkey in canonical setting form (`"f8"`, `"ctrl+shift+a"`, `"enter"`, ...).
    /// Empty string means "no key selected".
    pub key: String,
    pub text: String,
    pub delay: f32,
    /// Pause between repeated sends while the activation key is held, seconds.
    pub hold_interval: f32,
    pub mode: SendMode,
    /// How the text is delivered: one instant batch or per-character typing.
    pub input: InputMethod,
    pub sequential: bool,
    pub humanize: bool,
    pub topmost: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            key: String::new(),
            text: String::new(),
            delay: 0.0,
            hold_interval: 0.0,
            mode: SendMode::Enter,
            input: InputMethod::Paste,
            sequential: false,
            humanize: false,
            topmost: false,
        }
    }
}

impl Settings {
    /// Lenient parser: accepts any JSON, keeps whatever is valid.
    pub fn from_json_str(raw: &str) -> Self {
        // Notepad and PowerShell may save UTF-8 with a BOM; serde_json rejects it.
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            return Self::default();
        };
        let Some(obj) = value.as_object() else {
            return Self::default();
        };
        Self::from_object(obj)
    }

    fn from_object(obj: &Map<String, Value>) -> Self {
        let mut s = Self::default();
        if let Some(key) = obj.get("key").and_then(Value::as_str) {
            s.key = key.trim().to_owned();
        }
        if let Some(text) = obj.get("text").and_then(Value::as_str) {
            s.text = text.to_owned();
        }
        s.delay = parse_delay(obj.get("delay"));
        s.hold_interval = parse_delay(obj.get("hold_interval"));
        if let Some(mode) = obj.get("mode").and_then(Value::as_str)
            && let Some(mode) = SendMode::from_setting(mode.trim())
        {
            s.mode = mode;
        }
        if let Some(input) = obj.get("input").and_then(Value::as_str)
            && let Some(input) = InputMethod::from_setting(input.trim())
        {
            s.input = input;
        }
        s.sequential = obj
            .get("sequential")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        s.humanize = obj
            .get("humanize")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        s.topmost = obj.get("topmost").and_then(Value::as_bool).unwrap_or(false);
        s
    }

    /// Same JSON shape as the Python version (`json.dump(..., ensure_ascii=False, indent=2)`).
    pub fn to_json_string(&self) -> String {
        let value = json!({
            "key": self.key,
            "text": self.text,
            "delay": (self.delay * 10.0).round() / 10.0,
            "hold_interval": (self.hold_interval * 10.0).round() / 10.0,
            "mode": self.mode.as_setting(),
            "input": self.input.as_setting(),
            "sequential": self.sequential,
            "humanize": self.humanize,
            "topmost": self.topmost,
        });
        serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned())
    }
}

fn parse_delay(value: Option<&Value>) -> f32 {
    let raw = match value {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    match raw {
        Some(v) if v.is_finite() => clamp_delay(v as f32),
        _ => 0.0,
    }
}

pub fn clamp_delay(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    let clamped = value.clamp(0.0, MAX_DELAY_SECS);
    (clamped * 10.0).round() / 10.0
}

/// `%APPDATA%\Rezoc Studio\AutoSend`; falls back to the exe folder if APPDATA is missing.
pub fn settings_dir() -> PathBuf {
    match std::env::var_os("APPDATA") {
        Some(base) if !base.is_empty() => PathBuf::from(base).join(APP_ORG_DIR).join(APP_DIR),
        _ => std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from(".")),
    }
}

#[derive(Debug, Clone)]
pub struct LoadedSettings {
    pub settings: Settings,
    pub dir: PathBuf,
    /// True when the settings were migrated from the Python version's `settings.txt`;
    /// the caller should save them as JSON right away.
    pub migrated_from_legacy: bool,
    /// Human-readable problem to show in the UI (corrupt file, unreadable file, ...).
    pub warning: Option<String>,
}

/// Loads settings from the default directory. Never fails.
pub fn load() -> LoadedSettings {
    load_from_dir(settings_dir())
}

pub fn load_from_dir(dir: PathBuf) -> LoadedSettings {
    let json_path = dir.join(SETTINGS_FILE);
    let legacy_path = dir.join(LEGACY_FILE);

    if json_path.exists() {
        return match std::fs::read_to_string(&json_path) {
            Ok(raw) => {
                let no_bom = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
                let looks_like_object = serde_json::from_str::<Value>(no_bom)
                    .map(|v| v.is_object())
                    .unwrap_or(false);
                LoadedSettings {
                    settings: Settings::from_json_str(&raw),
                    dir,
                    migrated_from_legacy: false,
                    warning: (!looks_like_object).then(|| {
                        "Файл настроек повреждён — загружены значения по умолчанию".to_owned()
                    }),
                }
            }
            Err(e) => LoadedSettings {
                settings: Settings::default(),
                dir,
                migrated_from_legacy: false,
                warning: Some(format!("Не удалось прочитать настройки: {e}")),
            },
        };
    }

    if legacy_path.exists()
        && let Ok(raw) = std::fs::read_to_string(&legacy_path)
    {
        return LoadedSettings {
            settings: parse_legacy(&raw),
            dir,
            migrated_from_legacy: true,
            warning: None,
        };
    }

    LoadedSettings {
        settings: Settings::default(),
        dir,
        migrated_from_legacy: false,
        warning: None,
    }
}

/// Old format from AutoSend 1.0–1.4: four lines — key, text, delay, mode.
pub fn parse_legacy(raw: &str) -> Settings {
    let lines: Vec<&str> = raw.lines().collect();
    Settings {
        key: lines
            .first()
            .map(|l| l.trim().to_owned())
            .unwrap_or_default(),
        text: lines.get(1).map(|l| (*l).to_owned()).unwrap_or_default(),
        delay: lines
            .get(2)
            .and_then(|l| l.trim().parse::<f32>().ok())
            .map(clamp_delay)
            .unwrap_or(0.0),
        mode: lines
            .get(3)
            .and_then(|l| SendMode::from_setting(l.trim()))
            .unwrap_or(SendMode::Enter),
        ..Settings::default()
    }
}

/// Atomic save: write the whole file to a temp path and rename it over the target.
pub fn save_to_dir(dir: &Path, settings: &Settings) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let final_path = dir.join(SETTINGS_FILE);
    let tmp_path = dir.join(format!("{SETTINGS_FILE}.tmp"));
    std::fs::write(&tmp_path, settings.to_json_string().as_bytes()).map_err(|e| e.to_string())?;
    // On Windows std::fs::rename replaces the destination (MoveFileExW + REPLACE_EXISTING).
    std::fs::rename(&tmp_path, &final_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_json_gives_defaults() {
        assert_eq!(
            Settings::from_json_str("not json at all"),
            Settings::default()
        );
        assert_eq!(Settings::from_json_str(""), Settings::default());
        assert_eq!(Settings::from_json_str("[1,2,3]"), Settings::default());
        assert_eq!(Settings::from_json_str("null"), Settings::default());
        // UTF-8 BOM (Notepad / PowerShell) must not make the file look corrupt.
        let s = Settings::from_json_str("\u{feff}{\"key\": \"f9\", \"text\": \"ok\"}");
        assert_eq!(s.key, "f9");
        assert_eq!(s.text, "ok");
    }

    #[test]
    fn wrong_types_are_ignored_field_by_field() {
        let s = Settings::from_json_str(
            r#"{"key": 123, "text": "привет", "delay": "1.7", "mode": "weird", "input": 5, "sequential": "yes", "humanize": true, "topmost": 1}"#,
        );
        assert_eq!(s.key, "");
        assert_eq!(s.text, "привет");
        assert_eq!(s.delay, 1.7);
        assert_eq!(s.mode, SendMode::Enter);
        assert_eq!(s.input, InputMethod::Paste);
        assert!(!s.sequential);
        assert!(s.humanize);
        assert!(!s.topmost);
    }

    #[test]
    fn input_method_defaults_to_instant_paste_and_parses_settings() {
        // Settings written before v2.0 have no "input" key -> instant paste.
        let s = Settings::from_json_str(r#"{"mode": "paste", "delay": 1.0}"#);
        assert_eq!(s.mode, SendMode::Paste);
        assert_eq!(s.input, InputMethod::Paste);
        let s = Settings::from_json_str(r#"{"input": "type"}"#);
        assert_eq!(s.input, InputMethod::Type);
        let s = Settings::from_json_str(r#"{"input": "bogus"}"#);
        assert_eq!(s.input, InputMethod::Paste);
        // Legacy settings.txt never had an input method.
        assert_eq!(parse_legacy("f9\ntext\n0\nenter").input, InputMethod::Paste);
    }

    #[test]
    fn delay_is_clamped_and_rounded() {
        let s = Settings::from_json_str(r#"{"delay": 999}"#);
        assert_eq!(s.delay, 5.0);
        let s = Settings::from_json_str(r#"{"delay": -3}"#);
        assert_eq!(s.delay, 0.0);
        let s = Settings::from_json_str(r#"{"delay": 1.26}"#);
        assert_eq!(s.delay, 1.3);
        let s = Settings::from_json_str(r#"{"delay": "oops"}"#);
        assert_eq!(s.delay, 0.0);
        assert_eq!(clamp_delay(f32::NAN), 0.0);
        assert_eq!(clamp_delay(f32::INFINITY), 0.0);
    }

    #[test]
    fn hold_interval_defaults_to_zero_and_is_clamped() {
        // Settings written before the hold-interval slider have no such key.
        assert_eq!(
            Settings::from_json_str(r#"{"delay": 1.0}"#).hold_interval,
            0.0
        );
        assert_eq!(parse_legacy("f9\ntext\n0\nenter").hold_interval, 0.0);
        assert_eq!(
            Settings::from_json_str(r#"{"hold_interval": 0.26}"#).hold_interval,
            0.3
        );
        assert_eq!(
            Settings::from_json_str(r#"{"hold_interval": 99}"#).hold_interval,
            5.0
        );
        assert_eq!(
            Settings::from_json_str(r#"{"hold_interval": -1}"#).hold_interval,
            0.0
        );
    }

    #[test]
    fn roundtrip_keeps_all_fields() {
        let original = Settings {
            key: "ctrl+shift+a".into(),
            text: "Первая строка\nвторая — с тире и эмодзи 🙂".into(),
            delay: 2.3,
            hold_interval: 0.4,
            mode: SendMode::Paste,
            input: InputMethod::Type,
            sequential: true,
            humanize: true,
            topmost: true,
        };
        let json = original.to_json_string();
        assert_eq!(Settings::from_json_str(&json), original);
        // Keys must match the Python version's format.
        let v: Value = serde_json::from_str(&json).unwrap();
        for key in [
            "key",
            "text",
            "delay",
            "hold_interval",
            "mode",
            "input",
            "sequential",
            "humanize",
            "topmost",
        ] {
            assert!(v.get(key).is_some(), "missing key {key}");
        }
        // Non-ASCII text is written as UTF-8, not \uXXXX escapes (same as ensure_ascii=False).
        assert!(json.contains("эмодзи"));
    }

    #[test]
    fn legacy_file_is_migrated() {
        let s = parse_legacy("f9\nПривет мир\n1.5\npaste\n");
        assert_eq!(s.key, "f9");
        assert_eq!(s.text, "Привет мир");
        assert_eq!(s.delay, 1.5);
        assert_eq!(s.mode, SendMode::Paste);
        // Broken legacy values fall back to defaults.
        let s = parse_legacy("f9");
        assert_eq!(s.text, "");
        assert_eq!(s.delay, 0.0);
        assert_eq!(s.mode, SendMode::Enter);
        let s = parse_legacy("f9\ntext\nnot-a-number\nenter");
        assert_eq!(s.delay, 0.0);
    }

    #[test]
    fn load_and_save_roundtrip_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("autosend_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        // No files -> defaults, no warning.
        let loaded = load_from_dir(dir.clone());
        assert_eq!(loaded.settings, Settings::default());
        assert!(!loaded.migrated_from_legacy);
        assert!(loaded.warning.is_none());

        // Legacy migration.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(LEGACY_FILE), "f10\nстарый текст\n0.5\nenter").unwrap();
        let loaded = load_from_dir(dir.clone());
        assert!(loaded.migrated_from_legacy);
        assert_eq!(loaded.settings.key, "f10");
        assert_eq!(loaded.settings.text, "старый текст");
        assert_eq!(loaded.settings.delay, 0.5);

        // Save & reload JSON.
        let mut s = loaded.settings.clone();
        s.sequential = true;
        save_to_dir(&dir, &s).unwrap();
        let loaded = load_from_dir(dir.clone());
        assert!(!loaded.migrated_from_legacy);
        assert_eq!(loaded.settings, s);
        assert!(loaded.warning.is_none());

        // Corrupt JSON -> defaults + warning, no crash.
        std::fs::write(dir.join(SETTINGS_FILE), "{ broken").unwrap();
        let loaded = load_from_dir(dir.clone());
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.warning.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
