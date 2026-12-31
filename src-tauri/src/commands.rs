//! What the two windows can ask for. Rules live in `flowlocal-core`; these
//! only lock the store, call them and name errors by their code.

use chrono::{Local, NaiveDate, TimeZone};
use flowlocal_core::clipboard::Clipboard;
use flowlocal_core::session::Input;
use flowlocal_core::settings::Settings;
use flowlocal_core::store::{Cursor, DictEntry, Kind, Sort, StoreError, PAGE_SIZE};
use flowlocal_core::{history, stats};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_autostart::ManagerExt;

use crate::controller::{epoch_ms, Controller};
use crate::macos::{self, MicAccess, Pasteboard};
use crate::{audio, windows};

type Ctl<'a> = State<'a, Arc<Controller>>;

fn code(error: StoreError) -> String {
    error.code().to_string()
}

#[tauri::command]
pub fn history_list(ctl: Ctl, query: Option<String>, before: Option<Cursor>, limit: Option<usize>) -> Result<Value, String> {
    let limit = limit.unwrap_or(PAGE_SIZE).clamp(1, PAGE_SIZE);
    let store = ctl.store.lock().unwrap_or_else(|e| e.into_inner());
    // one extra row tells whether another page exists
    let mut page = store.history_page(query.as_deref(), before.as_ref(), limit + 1).map_err(code)?;
    let more = page.len() > limit;
    page.truncate(limit);
    let next = more.then(|| page.last().map(|d| Cursor { created_at: d.created_at, id: d.id.clone() })).flatten();
    Ok(json!({ "groups": history::group(&page, &Local::now()), "next": next }))
}

#[tauri::command]
pub fn stats_get(ctl: Ctl) -> Result<stats::Stats, String> {
    let store = ctl.store.lock().unwrap_or_else(|e| e.into_inner());
    let totals = store.totals().map_err(code)?;
    let days: BTreeSet<NaiveDate> = store
        .created_ats()
        .map_err(code)?
        .into_iter()
        .filter_map(|ms| Local.timestamp_millis_opt(ms).single().map(|t| t.date_naive()))
        .collect();
    let wait = store.median_latency_ms(50).map_err(code)?;
    Ok(stats::compute(totals.total_words, totals.timed_words, totals.timed_duration_ms, &days, Local::now().date_naive(), wait))
}

#[tauri::command]
pub fn history_copy(ctl: Ctl, id: String) -> Result<(), String> {
    let text = ctl.store.lock().unwrap_or_else(|e| e.into_inner()).get_dictation(&id).map_err(code)?.text;
    Pasteboard.set_text(&text);
    Ok(())
}

#[tauri::command]
pub fn history_play(app: AppHandle, ctl: Ctl, id: String) -> Result<(), String> {
    let dictation = ctl.store.lock().unwrap_or_else(|e| e.into_inner()).get_dictation(&id).map_err(code)?;
    let path = dictation.audio_path.filter(|p| std::path::Path::new(p).exists()).ok_or_else(|| code(StoreError::NoAudio))?;
    app.run_on_main_thread(move || {
        macos::play_file(&path);
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn history_delete(ctl: Ctl, id: String) -> Result<(), String> {
    ctl.store.lock().unwrap_or_else(|e| e.into_inner()).delete_dictation(&id).map_err(code)
}

#[tauri::command]
pub fn dictionary_list(ctl: Ctl, kind: Kind, query: Option<String>, sort: Sort) -> Result<Vec<DictEntry>, String> {
    ctl.store.lock().unwrap_or_else(|e| e.into_inner()).dictionary_list(kind, query.as_deref(), sort).map_err(code)
}

#[tauri::command]
pub fn dictionary_save(ctl: Ctl, id: Option<String>, phrase: String, replacement: Option<String>, kind: Kind) -> Result<DictEntry, String> {
    ctl.store
        .lock()
        .unwrap()
        .dictionary_save(id.as_deref(), &phrase, replacement.as_deref(), kind, epoch_ms())
        .map_err(code)
}

#[tauri::command]
pub fn dictionary_delete(ctl: Ctl, id: String) -> Result<(), String> {
    ctl.store.lock().unwrap_or_else(|e| e.into_inner()).dictionary_delete(&id).map_err(code)
}

#[tauri::command]
pub fn settings_get(ctl: Ctl) -> Value {
    json!({
        "settings": *ctl.settings.read().unwrap_or_else(|e| e.into_inner()),
        "version": env!("CARGO_PKG_VERSION"),
        "permissions_ok": ctl.permissions_ok(),
        "missing_permissions": ctl.missing_permissions(),
        "secure_input": ctl.secure_input(),
        "default_microphone": audio::default_device_name(),
        "model_loaded": ctl.model_loaded(),
        "model_present": flowlocal_engine::default_model_path().is_file(),
    })
}

#[tauri::command]
pub fn settings_set(app: AppHandle, ctl: Ctl, key: String, value: Value) -> Result<Settings, String> {
    let next = {
        let store = ctl.store.lock().unwrap_or_else(|e| e.into_inner());
        Settings::set(&store, &key, &value).map_err(code)?
    };
    *ctl.settings.write().unwrap_or_else(|e| e.into_inner()) = next.clone();
    match key.as_str() {
        "launch_at_login" => {
            let launcher = app.autolaunch();
            let result = if next.launch_at_login { launcher.enable() } else { launcher.disable() };
            if let Err(e) = result {
                eprintln!("flowlocal: launch at login: {e}");
            }
        }
        "show_in_dock" => {
            windows::apply_dock(&app, next.show_in_dock);
            // Leaving the dock deactivates the app; the hub in use stays in front.
            windows::show_hub(&app);
        }
        "always_on_microphone" | "microphone" => {
            ctl.sync_recorder();
        }
        "model_unload_secs" if next.model_unload_secs == 0 => {
            ctl.inner().clone().ensure_engine();
        }
        _ => {}
    }
    let _ = app.emit("settings:changed", ());
    Ok(next)
}

#[tauri::command]
pub fn devices_list() -> Value {
    let devices = audio::devices();
    json!({ "devices": devices.names, "default": devices.default })
}

/// Sends the user to whichever grant is still missing.
#[tauri::command]
pub fn open_permissions() {
    if !macos::request_accessibility() {
        macos::open_privacy_settings("Privacy_Accessibility");
        return;
    }
    match macos::microphone_access() {
        MicAccess::NotAsked => crate::controller::ask_microphone(),
        MicAccess::Denied => macos::open_privacy_settings("Privacy_Microphone"),
        MicAccess::Granted => {}
    }
}

pub(crate) fn build_permissions_status(accessibility: bool, mic: MicAccess, quarantined: bool) -> Value {
    let microphone = match mic {
        MicAccess::NotAsked => "not_asked",
        MicAccess::Denied => "denied",
        MicAccess::Granted => "granted",
    };
    json!({
        "accessibility": accessibility,
        "microphone": microphone,
        "permissions_ok": accessibility && mic == MicAccess::Granted,
        "quarantined": quarantined,
    })
}

#[tauri::command]
pub fn permissions_status(ctl: Ctl) -> Value {
    ctl.refresh_permissions();
    build_permissions_status(
        macos::accessibility_granted(),
        macos::microphone_access(),
        macos::is_quarantined(),
    )
}

#[tauri::command]
pub fn request_microphone_permission(ctl: Ctl) -> Value {
    match macos::microphone_access() {
        MicAccess::NotAsked => crate::controller::ask_microphone(),
        MicAccess::Denied => macos::open_privacy_settings("Privacy_Microphone"),
        MicAccess::Granted => {}
    }
    permissions_status(ctl)
}

#[tauri::command]
pub fn request_accessibility_permission(ctl: Ctl) -> Value {
    if !macos::request_accessibility() {
        macos::open_privacy_settings("Privacy_Accessibility");
    }
    permissions_status(ctl)
}

#[tauri::command]
pub fn open_onboarding(app: AppHandle) {
    windows::show_onboarding(&app);
}

#[tauri::command]
pub fn complete_onboarding(app: AppHandle, ctl: Ctl, open_hub: Option<bool>) -> Result<(), String> {
    let next = {
        let store = ctl.store.lock().unwrap_or_else(|e| e.into_inner());
        Settings::set(&store, "onboarding_completed", &json!(true)).map_err(code)?
    };
    *ctl.settings.write().unwrap_or_else(|e| e.into_inner()) = next;
    ctl.refresh_permissions();
    windows::hide_onboarding(&app);
    if open_hub.unwrap_or(false) {
        windows::show_hub(&app);
    }
    let _ = app.emit("settings:changed", ());
    Ok(())
}

#[tauri::command]
pub fn session_action(ctl: Ctl, action: String) -> Result<(), String> {
    let input = match action.as_str() {
        "confirm" => Input::Confirm,
        "cancel" => Input::Cancel,
        "undo" => Input::Undo,
        _ => return Err("invalid_value".into()),
    };
    ctl.input(input);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AudioTarget {
    OpenFolder(std::path::PathBuf),
    RevealFile(std::path::PathBuf),
}

pub(crate) fn resolve_audio_target(store: &flowlocal_core::store::Store, id: Option<&str>) -> Result<AudioTarget, String> {
    if let Some(id) = id {
        let dictation = store.get_dictation(id).map_err(code)?;
        let path = dictation
            .audio_path
            .map(std::path::PathBuf::from)
            .filter(|p| p.exists())
            .ok_or_else(|| code(StoreError::NoAudio))?;
        return Ok(AudioTarget::RevealFile(path));
    }
    let dir = store.audio_dir().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(AudioTarget::OpenFolder(dir))
}

#[tauri::command]
pub fn open_audio_folder(ctl: Ctl, id: Option<String>) -> Result<(), String> {
    let target = {
        let store = ctl.store.lock().unwrap_or_else(|e| e.into_inner());
        resolve_audio_target(&store, id.as_deref())?
    };
    match target {
        AudioTarget::OpenFolder(dir) => macos::open_folder(&dir),
        AudioTarget::RevealFile(path) => macos::reveal_in_finder(&path),
    }
}

#[tauri::command]
pub fn update_cached() -> Option<crate::update::UpdateStatus> {
    crate::update::cached_status()
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<crate::update::UpdateStatus, String> {
    tauri::async_runtime::spawn_blocking(move || crate::update::check_and_notify(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || crate::update::install(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowlocal_core::store::{Dictation, Store};

    #[test]
    fn resolves_audio_folder_and_recording_targets() {
        let root = std::env::temp_dir().join(format!("flowlocal-cmd-test-{}", uuid::Uuid::new_v4()));
        let audio_dir = root.join("audio");
        let store = Store::open(&root.join("db.sqlite"), &audio_dir).unwrap();

        std::fs::remove_dir_all(&audio_dir).unwrap();
        assert_eq!(resolve_audio_target(&store, None).unwrap(), AudioTarget::OpenFolder(audio_dir.clone()));
        assert!(audio_dir.is_dir());

        let wav = audio_dir.join("d1.wav");
        std::fs::write(&wav, b"RIFF").unwrap();
        store
            .insert_dictation(&Dictation {
                id: "d1".into(),
                text: "olá".into(),
                raw_text: None,
                created_at: 1000,
                duration_ms: Some(500),
                num_words: 1,
                app: None,
                language: Some("pt".into()),
                source: "local".into(),
                audio_path: Some(wav.to_string_lossy().into_owned()),
                latency_ms: Some(120),
            })
            .unwrap();
        store
            .insert_dictation(&Dictation {
                id: "d2".into(),
                text: "sem áudio".into(),
                raw_text: None,
                created_at: 2000,
                duration_ms: None,
                num_words: 2,
                app: None,
                language: Some("pt".into()),
                source: "local".into(),
                audio_path: None,
                latency_ms: None,
            })
            .unwrap();

        assert_eq!(resolve_audio_target(&store, Some("d1")).unwrap(), AudioTarget::RevealFile(wav));
        assert_eq!(resolve_audio_target(&store, Some("d2")).unwrap_err(), "no_audio");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn builds_permissions_status_payload() {
        assert_eq!(
            build_permissions_status(false, MicAccess::NotAsked, false),
            json!({
                "accessibility": false,
                "microphone": "not_asked",
                "permissions_ok": false,
                "quarantined": false,
            })
        );
        assert_eq!(
            build_permissions_status(true, MicAccess::Denied, true),
            json!({
                "accessibility": true,
                "microphone": "denied",
                "permissions_ok": false,
                "quarantined": true,
            })
        );
        assert_eq!(
            build_permissions_status(true, MicAccess::Granted, false),
            json!({
                "accessibility": true,
                "microphone": "granted",
                "permissions_ok": true,
                "quarantined": false,
            })
        );
    }
}
