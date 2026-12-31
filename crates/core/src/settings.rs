//! User settings: typed, validated, stored one key per row.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::store::{Result, Store, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PttKey {
    Fn,
    RightOption,
    RightCommand,
}

impl PttKey {
    pub fn label(self) -> &'static str {
        match self {
            PttKey::Fn => "fn",
            PttKey::RightOption => "Right Option",
            PttKey::RightCommand => "Right Command",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutActivation {
    #[default]
    PushToTalk,
    HoldOrToggle,
    Toggle,
}

/// Languages the user speaks, as whisper codes. The order is the user's own.
pub const SUPPORTED_LANGUAGES: &[&str] = &[
    "pt", "en", "es", "fr", "de", "it", "nl", "pl", "ru", "uk", "tr", "ar", "hi", "zh", "ja", "ko",
];

/// Allowed idle timeouts before unloading the model (`0` = never unload).
pub const ALLOWED_UNLOAD_SECS: &[u64] = &[0, 120, 300, 900, 1800, 3600];

/// The languages a dictation may be in: one is used as is, several are
/// detected among, none means any language whisper knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct Languages(Vec<String>);

impl Languages {
    pub fn codes(&self) -> Vec<&str> {
        self.0.iter().map(String::as_str).collect()
    }

    /// The single-choice values stored before languages became a list.
    fn from_legacy(value: &str) -> Option<Languages> {
        let codes: &[&str] = match value {
            "pt" => &["pt"],
            "en" => &["en"],
            "pt_en" => &["pt", "en"],
            "auto" => &[],
            _ => return None,
        };
        Some(Languages(codes.iter().map(|c| c.to_string()).collect()))
    }
}

impl TryFrom<Vec<String>> for Languages {
    type Error = &'static str;

    fn try_from(codes: Vec<String>) -> std::result::Result<Self, Self::Error> {
        for (i, code) in codes.iter().enumerate() {
            if !SUPPORTED_LANGUAGES.contains(&code.as_str()) {
                return Err("unsupported language");
            }
            if codes[..i].contains(code) {
                return Err("repeated language");
            }
        }
        Ok(Languages(codes))
    }
}

impl From<Languages> for Vec<String> {
    fn from(languages: Languages) -> Self {
        languages.0
    }
}

impl Default for Languages {
    fn default() -> Self {
        Languages(vec!["pt".into(), "en".into()])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    System,
}

/// Name stored when the user picks no specific microphone.
pub const AUTO_DEVICE: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub ptt_key: PttKey,
    pub shortcut_activation: ShortcutActivation,
    pub microphone: String,
    pub languages: Languages,
    pub theme: Theme,
    pub launch_at_login: bool,
    pub show_flow_bar: bool,
    pub show_in_dock: bool,
    pub sounds: bool,
    pub mute_while_dictating: bool,
    pub always_on_microphone: bool,
    pub fuzzy_dictionary: bool,
    pub model_unload_secs: u64,
    pub sidebar_open: bool,
    pub onboarding_completed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ptt_key: PttKey::Fn,
            shortcut_activation: ShortcutActivation::PushToTalk,
            microphone: AUTO_DEVICE.to_string(),
            languages: Languages::default(),
            theme: Theme::Light,
            launch_at_login: false,
            show_flow_bar: true,
            show_in_dock: true,
            sounds: true,
            mute_while_dictating: false,
            always_on_microphone: false,
            fuzzy_dictionary: true,
            model_unload_secs: 300,
            sidebar_open: true,
            onboarding_completed: false,
        }
    }
}

impl Settings {
    /// Stored values over the defaults; a row that no longer parses is ignored.
    pub fn load(store: &Store) -> Result<Settings> {
        let mut json = serde_json::to_value(Settings::default()).expect("settings serialize");
        let map = json.as_object_mut().expect("settings are an object");
        for key in map.keys().cloned().collect::<Vec<_>>() {
            if let Some(raw) = store.setting_raw(&key)? {
                if let Ok(value) = serde_json::from_str::<Value>(&raw) {
                    let mut candidate = map.clone();
                    candidate.insert(key.clone(), value);
                    if let Ok(parsed) = serde_json::from_value::<Settings>(Value::Object(candidate.clone())) {
                        if ALLOWED_UNLOAD_SECS.contains(&parsed.model_unload_secs) {
                            *map = candidate;
                        }
                    }
                }
            }
        }
        let mut settings: Settings = serde_json::from_value(json).expect("validated above");
        if store.setting_raw("languages")?.is_none() {
            let legacy = store.setting_raw("language")?;
            let legacy = legacy.and_then(|raw| serde_json::from_str::<String>(&raw).ok());
            if let Some(languages) = legacy.as_deref().and_then(Languages::from_legacy) {
                settings.languages = languages;
            }
        }
        Ok(settings)
    }

    /// Validates and stores one key; on `invalid_value` nothing changes.
    pub fn set(store: &Store, key: &str, value: &Value) -> Result<Settings> {
        let current = Settings::load(store)?;
        let mut json = serde_json::to_value(&current).expect("settings serialize");
        let map = json.as_object_mut().expect("settings are an object");
        if !map.contains_key(key) {
            return Err(StoreError::InvalidValue);
        }
        map.insert(key.to_string(), value.clone());
        let next: Settings = serde_json::from_value(json).map_err(|_| StoreError::InvalidValue)?;
        if next.microphone.trim().is_empty() || !ALLOWED_UNLOAD_SECS.contains(&next.model_unload_secs) {
            return Err(StoreError::InvalidValue);
        }
        store.set_setting_raw(key, &value.to_string())?;
        Ok(next)
    }
}

/// Device to record from: the saved one when it is plugged in, otherwise
/// `None`, meaning the system default input.
pub fn resolve_device(saved: &str, available: &[String]) -> Option<String> {
    if saved == AUTO_DEVICE {
        return None;
    }
    available.iter().find(|name| name.as_str() == saved).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn persist_validate_resolve() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("flowlocal.sqlite");
        let audio = dir.path().join("audio");
        {
            let store = Store::open(&db, &audio).unwrap();
            assert_eq!(Settings::load(&store).unwrap(), Settings::default());

            for (key, value) in [
                ("ptt_key", json!("right_option")),
                ("shortcut_activation", json!("hold_or_toggle")),
                ("microphone", json!("MacBook Pro Microphone")),
                ("languages", json!(["en", "es"])),
                ("theme", json!("dark")),
                ("launch_at_login", json!(true)),
                ("show_flow_bar", json!(false)),
                ("show_in_dock", json!(false)),
                ("sounds", json!(false)),
                ("mute_while_dictating", json!(true)),
                ("always_on_microphone", json!(true)),
                ("fuzzy_dictionary", json!(false)),
                ("model_unload_secs", json!(0)),
                ("sidebar_open", json!(false)),
                ("onboarding_completed", json!(true)),
            ] {
                Settings::set(&store, key, &value).unwrap();
            }
        }

        // a new connection to the same file: this is what a restart reads
        let store = Store::open(&db, &audio).unwrap();
        let s = Settings::load(&store).unwrap();
        assert_eq!(
            s,
            Settings {
                ptt_key: PttKey::RightOption,
                shortcut_activation: ShortcutActivation::HoldOrToggle,
                microphone: "MacBook Pro Microphone".into(),
                languages: Languages(vec!["en".into(), "es".into()]),
                theme: Theme::Dark,
                launch_at_login: true,
                show_flow_bar: false,
                show_in_dock: false,
                sounds: false,
                mute_while_dictating: true,
                always_on_microphone: true,
                fuzzy_dictionary: false,
                model_unload_secs: 0,
                sidebar_open: false,
                onboarding_completed: true,
            }
        );

        for (key, bad) in [
            ("ptt_key", json!("caps_lock")),
            ("ptt_key", json!(63)),
            ("shortcut_activation", json!("double_tap")),
            ("languages", json!(["klingon"])),
            ("languages", json!(["pt", "pt"])),
            ("languages", json!("pt")),
            ("theme", json!("sepia")),
            ("sounds", json!("yes")),
            ("model_unload_secs", json!(42)),
            ("microphone", json!("")),
            ("microphone", json!(null)),
            ("unknown_key", json!(true)),
        ] {
            assert_eq!(Settings::set(&store, key, &bad), Err(StoreError::InvalidValue), "{key}={bad}");
        }
        assert_eq!(Settings::load(&store).unwrap(), s, "a rejected value changes nothing");

        for (value, key) in [("fn", PttKey::Fn), ("right_option", PttKey::RightOption), ("right_command", PttKey::RightCommand)] {
            assert_eq!(Settings::set(&store, "ptt_key", &json!(value)).unwrap().ptt_key, key);
        }
        assert_eq!(PttKey::Fn.label(), "fn");
        assert_eq!(PttKey::RightOption.label(), "Right Option");
        assert_eq!(PttKey::RightCommand.label(), "Right Command");

        let any = Settings::set(&store, "languages", &json!([])).unwrap();
        assert!(any.languages.codes().is_empty(), "no language picked means any language");

        let available = vec!["MacBook Pro Microphone".to_string(), "AirPods".to_string()];
        assert_eq!(resolve_device("AirPods", &available), Some("AirPods".to_string()));
        assert_eq!(resolve_device("Unplugged USB Mic", &available), None, "falls back to the system default");
        assert_eq!(resolve_device(AUTO_DEVICE, &available), None);
    }

    #[test]
    fn unreadable_stored_value_falls_back_to_default() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("db.sqlite"), &dir.path().join("audio")).unwrap();
        store.set_setting_raw("theme", "\"sepia\"").unwrap();
        store.set_setting_raw("sounds", "not json").unwrap();
        store.set_setting_raw("languages", "[\"klingon\"]").unwrap();
        store.set_setting_raw("model_unload_secs", "99").unwrap();
        let s = Settings::load(&store).unwrap();
        assert_eq!(s.theme, Theme::Light);
        assert!(s.sounds);
        assert_eq!(s.languages.codes(), ["pt", "en"]);
        assert_eq!(s.model_unload_secs, 300);
    }

    #[test]
    fn the_single_language_saved_before_carries_over() {
        for (old, codes) in [("pt", vec!["pt"]), ("en", vec!["en"]), ("pt_en", vec!["pt", "en"]), ("auto", vec![])] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open(&dir.path().join("db.sqlite"), &dir.path().join("audio")).unwrap();
            store.set_setting_raw("language", &format!("\"{old}\"")).unwrap();
            assert_eq!(Settings::load(&store).unwrap().languages.codes(), codes, "{old}");
            // once the list is saved, the old row no longer decides
            Settings::set(&store, "languages", &json!(["es"])).unwrap();
            assert_eq!(Settings::load(&store).unwrap().languages.codes(), ["es"]);
        }
    }
}
