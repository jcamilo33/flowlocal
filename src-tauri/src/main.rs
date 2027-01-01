//! FlowLocal: local voice dictation. This crate is the shell - windows, keys,
//! microphone, paste - around the rules in `flowlocal-core`.

mod audio;
mod commands;
mod controller;
mod hotkeys;
mod macos;
mod update;
mod windows;

use flowlocal_core::import::import_wispr;
use flowlocal_core::store::Store;
use std::io::Write;
use std::path::PathBuf;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

use controller::Controller;

/// Passed by the login item: start in the background, hub closed.
const HIDDEN_FLAG: &str = "--hidden";
const IMPORTED_KEY: &str = "wispr_imported";

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn data_dir() -> PathBuf {
    std::env::var_os("FLOWLOCAL_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("Library/Application Support/FlowLocal"))
}

fn wispr_database() -> PathBuf {
    home().join("Library/Application Support/Wispr Flow/flow.sqlite")
}


fn build_tray_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let open = MenuItemBuilder::with_id("open", "Open FlowLocal").build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit FlowLocal").build(app)?;
    if let Some(status) = update::cached_status().filter(|s| s.available) {
        let label = format!("Update available: v{}…", status.latest);
        let update_item = MenuItemBuilder::with_id("update", label).build(app)?;
        return MenuBuilder::new(app)
            .item(&update_item)
            .separator()
            .items(&[&open, &quit])
            .build();
    }
    MenuBuilder::new(app).items(&[&open, &quit]).build()
}

pub fn refresh_tray_menu(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(tray) = handle.tray_by_id("flowlocal") else { return };
        if let Ok(menu) = build_tray_menu(&handle) {
            let _ = tray.set_menu(Some(menu));
        }
        let tip = match update::cached_status().filter(|s| s.available) {
            Some(status) => format!("FlowLocal — Update v{} available", status.latest),
            None => "FlowLocal".to_string(),
        };
        let _ = tray.set_tooltip(Some(tip));
    });
}

fn main() {
    let data_dir = data_dir();
    std::fs::create_dir_all(&data_dir).expect("create the data folder");

    // One instance per data folder: two would both paste every dictation.
    let lock_path = data_dir.join("flowlocal.lock");
    let mut lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(&lock_path)
        .expect("open the lock file");
    let start_hidden = std::env::args().any(|a| a == HIDDEN_FLAG);
    if lock.try_lock().is_err() {
        eprintln!("flowlocal: already running");
        if !start_hidden {
            macos::notify_existing_instance_to_show_hub();
        }
        return;
    }
    let _ = lock.set_len(0);
    let _ = writeln!(lock, "{}", std::process::id());

    tauri::Builder::default()
        .plugin(tauri_nspanel::init())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![HIDDEN_FLAG])))
        .invoke_handler(tauri::generate_handler![
            commands::history_list,
            commands::stats_get,
            commands::history_copy,
            commands::history_play,
            commands::history_delete,
            commands::dictionary_list,
            commands::dictionary_save,
            commands::dictionary_delete,
            commands::settings_get,
            commands::settings_set,
            commands::devices_list,
            commands::open_permissions,
            commands::permissions_status,
            commands::request_microphone_permission,
            commands::request_accessibility_permission,
            commands::open_onboarding,
            commands::complete_onboarding,
            commands::open_audio_folder,
            commands::session_action,
            commands::update_cached,
            commands::update_check,
            commands::update_install,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let store = Store::open(&data_dir.join("flowlocal.sqlite"), &data_dir.join("audio"))
                .map_err(|e| format!("could not open the database: {}", e.code()))?;
            if store.setting_raw(IMPORTED_KEY).ok().flatten().is_none() {
                match import_wispr(&wispr_database(), &store) {
                    Ok(report) => {
                        eprintln!("flowlocal: imported {} dictations and {} entries from Wispr Flow", report.dictations, report.entries);
                        let _ = store.set_setting_raw(IMPORTED_KEY, "true");
                    }
                    Err(e) => eprintln!("flowlocal: Wispr Flow import failed: {}", e.code()),
                }
            }
            if let Err(e) = audio::ensure_sounds(&data_dir.join("sounds")) {
                eprintln!("flowlocal: could not write the sounds: {e}");
            }

            let controller = Controller::start(handle.clone(), store, data_dir.clone());
            let settings = controller.settings.read().unwrap_or_else(|e| e.into_inner()).clone();
            app.manage(controller);

            windows::setup_flowbar(&handle)?;
            windows::apply_dock(&handle, settings.show_in_dock);

            // The login item follows the setting, also after the app moved.
            let launcher = handle.autolaunch();
            if settings.launch_at_login {
                let _ = launcher.enable();
            }

            let menu = build_tray_menu(&handle)?;
            TrayIconBuilder::with_id("flowlocal")
                .icon(tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?)
                .icon_as_template(true)
                .tooltip("FlowLocal")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "update" => {
                        windows::show_hub(app);
                        let _ = app.emit("open:updates", ());
                    }
                    "open" => windows::show_hub(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            update::start_periodic_checks(handle.clone());

            // Closing the hub leaves the app dictating from the menu bar.
            if let Some(hub) = app.get_webview_window(windows::HUB) {
                let window = hub.clone();
                hub.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                });
            }
            if let Some(onboarding) = app.get_webview_window(windows::ONBOARDING) {
                let window = onboarding.clone();
                onboarding.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                });
            }
            let show_handle = handle.clone();
            macos::register_show_hub_observer(move || {
                let h = show_handle.clone();
                let _ = show_handle.run_on_main_thread(move || windows::show_hub(&h));
            });

            if !start_hidden {
                if !settings.onboarding_completed {
                    windows::show_onboarding(&handle);
                } else {
                    windows::show_hub(&handle);
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building FlowLocal")
        .run(move |app, event| {
            let _keep = &lock;
            match event {
                RunEvent::Reopen { .. } => windows::show_hub(app),
                RunEvent::ExitRequested { api, code, .. } if code.is_none() => api.prevent_exit(),
                RunEvent::Exit => {
                    let _ = app.remove_tray_by_id("flowlocal");
                    if let Some(controller) = app.try_state::<std::sync::Arc<controller::Controller>>() {
                        controller.shutdown();
                    }
                    // Leave without the C++ static destructors of the speech
                    // library: they abort while its worker threads still
                    // exist, and macOS reports that as a crash on every quit.
                    extern "C" {
                        fn _exit(code: i32) -> !;
                    }
                    eprintln!("flowlocal: leaving");
                    unsafe { _exit(0) }
                }
                _ => {}
            }
        });
}
