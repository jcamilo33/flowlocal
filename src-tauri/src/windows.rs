//! The two windows: the hub, and the Flow Bar as a floating panel that never
//! takes focus from the app being dictated into.

use flowlocal_core::session::State;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{ActivationPolicy, AppHandle, Emitter, LogicalPosition, Manager};
use tauri_nspanel::{tauri_panel, CollectionBehavior, PanelLevel, StyleMask, WebviewWindowExt};

use crate::macos;

tauri_panel! {
    panel!(FlowBarPanel {
        config: {
            can_become_key_window: false,
            can_become_main_window: false,
            is_floating_panel: true
        }
    })
}

pub const HUB: &str = "main";
pub const FLOWBAR: &str = "flowbar";
pub const ONBOARDING: &str = "onboarding";

/// Clickable area in each state, in points: `(width, height)` centred on the
/// bottom edge of the Flow Bar window. Everything else lets clicks through.
fn hit_area(state: State) -> Option<(f64, f64)> {
    match state {
        State::Locked => Some((116.0, 50.0)),
        State::Cancelled => Some((250.0, 70.0)),
        _ => None,
    }
}

pub fn setup_flowbar(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let window = app.get_webview_window(FLOWBAR).ok_or("flow bar window missing")?;
    let panel = window.to_panel::<FlowBarPanel>()?;
    panel.set_level(PanelLevel::Status.value());
    panel.add_style_mask(StyleMask::empty().nonactivating_panel().into())?;
    panel.set_collection_behavior(
        CollectionBehavior::new().full_screen_auxiliary().can_join_all_spaces().stationary().into(),
    );
    panel.set_hides_on_deactivate(false);
    window.set_ignore_cursor_events(true)?;
    place_flowbar(app);
    panel.order_front_regardless();
    Ok(())
}

/// Flow Bar window size in points, as declared in `tauri.conf.json`.
const FLOWBAR_SIZE: (f64, f64) = (512.0, 614.0);
/// Top-left corner of the Flow Bar in points, as last placed.
static FLOWBAR_ORIGIN: Mutex<(f64, f64)> = Mutex::new((0.0, 0.0));
static IGNORING_CURSOR: AtomicBool = AtomicBool::new(true);

/// Centres the Flow Bar on the bottom of the screen the pointer is on.
/// Works in points: with monitors of different scale, pixel positions of one
/// monitor mean nothing on another.
pub fn place_flowbar(app: &AppHandle) {
    let Some(window) = app.get_webview_window(FLOWBAR) else { return };
    let monitors = window.available_monitors().unwrap_or_default();
    let frame = |m: &tauri::Monitor| {
        let scale = m.scale_factor();
        (m.position().x as f64 / scale, m.position().y as f64 / scale, m.size().width as f64 / scale, m.size().height as f64 / scale)
    };
    let under_pointer = macos::pointer_location().and_then(|(px, py)| {
        monitors.iter().find(|m| {
            let (x, y, w, h) = frame(m);
            px >= x && px < x + w && py >= y && py < y + h
        })
    });
    let primary = window.primary_monitor().ok().flatten();
    let Some(monitor) = under_pointer.or(primary.as_ref()) else { return };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let (ax, ay) = (area.position.x as f64 / scale, area.position.y as f64 / scale);
    let (aw, ah) = (area.size.width as f64 / scale, area.size.height as f64 / scale);
    let origin = (ax + (aw - FLOWBAR_SIZE.0) / 2.0, ay + ah - FLOWBAR_SIZE.1);
    *FLOWBAR_ORIGIN.lock().unwrap_or_else(|e| e.into_inner()) = origin;
    let _ = window.set_position(LogicalPosition::new(origin.0, origin.1));
}

/// The Flow Bar window is far larger than the pill, so it only takes mouse
/// events while the pointer is over a button.
pub fn update_flowbar_hit_area(app: &AppHandle, state: State) {
    let ignore = match hit_area(state) {
        None => true,
        Some(area) => !pointer_inside(area),
    };
    if IGNORING_CURSOR.swap(ignore, Ordering::Relaxed) != ignore {
        if let Some(window) = app.get_webview_window(FLOWBAR) {
            let _ = window.set_ignore_cursor_events(ignore);
        }
    }
}

fn pointer_inside((width, height): (f64, f64)) -> bool {
    let Some((px, py)) = macos::pointer_location() else { return false };
    let (x, y) = *FLOWBAR_ORIGIN.lock().unwrap_or_else(|e| e.into_inner());
    let centre = x + FLOWBAR_SIZE.0 / 2.0;
    let bottom = y + FLOWBAR_SIZE.1;
    (px - centre).abs() <= width / 2.0 && py <= bottom && py >= bottom - height
}

pub fn show_hub(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(HUB) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn show_onboarding(app: &AppHandle) {
    let _ = app.emit("onboarding:reset", ());
    if let Some(window) = app.get_webview_window(ONBOARDING) {
        let _ = window.unminimize();
        let _ = window.center();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn hide_onboarding(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(ONBOARDING) {
        let _ = window.hide();
    }
}

pub fn apply_dock(app: &AppHandle, show: bool) {
    let policy = if show { ActivationPolicy::Regular } else { ActivationPolicy::Accessory };
    let _ = app.set_activation_policy(policy);
}
