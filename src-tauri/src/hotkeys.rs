//! Global keys through a CoreGraphics event tap: push-to-talk, hands-free
//! lock (Space), cancel (Esc), paste last (Cmd+Ctrl+V), copy last (Cmd+Ctrl+C).

use flowlocal_core::settings::PttKey;
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::macos::{FIELD_USER_DATA, SYNTHETIC_MARK};

type EventRef = *mut c_void;
type TapCallback = extern "C" fn(proxy: *mut c_void, kind: u32, event: EventRef, user: *mut c_void) -> EventRef;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: TapCallback, user: *mut c_void) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventGetIntegerValueField(event: EventRef, field: u32) -> i64;
    fn CGEventGetFlags(event: EventRef) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFMachPortCreateRunLoopSource(allocator: *const c_void, port: *mut c_void, order: isize) -> *mut c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(run_loop: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRun();
}

const KEY_DOWN: u32 = 10;
const KEY_UP: u32 = 11;
const FLAGS_CHANGED: u32 = 12;
const TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const TAP_DISABLED_BY_USER: u32 = 0xFFFF_FFFF;
const FIELD_KEYCODE: u32 = 9;

const KEY_C: i64 = 8;
const KEY_V: i64 = 9;
const KEY_SPACE: i64 = 49;
const KEY_ESC: i64 = 53;

const FLAG_SHIFT: u64 = 0x0002_0000;
const FLAG_CONTROL: u64 = 0x0004_0000;
const FLAG_OPTION: u64 = 0x0008_0000;
const FLAG_COMMAND: u64 = 0x0010_0000;
const FLAG_FN: u64 = 0x0080_0000;
// Device-dependent bits: they tell the right key from the left one. Keyboards
// set them; events posted by other programs may carry only the generic flag.
const FLAG_LEFT_COMMAND: u64 = 0x08;
const FLAG_RIGHT_COMMAND: u64 = 0x10;
const FLAG_LEFT_OPTION: u64 = 0x20;
const FLAG_RIGHT_OPTION: u64 = 0x40;

/// `(virtual keycode, generic modifier flag, this side's bit, the other side's bit)`.
fn ptt_code(key: PttKey) -> (i64, u64, u64, u64) {
    match key {
        PttKey::Fn => (63, FLAG_FN, 0, 0),
        PttKey::RightOption => (61, FLAG_OPTION, FLAG_RIGHT_OPTION, FLAG_LEFT_OPTION),
        PttKey::RightCommand => (54, FLAG_COMMAND, FLAG_RIGHT_COMMAND, FLAG_LEFT_COMMAND),
    }
}

/// Whether the push-to-talk key is down after a modifier change on its keycode.
/// The side bits decide when the event has them, so releasing the right key
/// with the left one still held reads as up; without them the generic flag decides.
fn ptt_is_down(flags: u64, (_, generic, side, other): (i64, u64, u64, u64)) -> bool {
    if flags & (side | other) != 0 {
        flags & side != 0
    } else {
        flags & generic != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    PttDown,
    PttUp,
    Space,
    SpaceUp,
    Esc,
    PasteLast,
    CopyLast,
    /// Key-up of a shortcut whose key-down was taken: taken too.
    ShortcutUp,
}

/// What one raw keyboard event means to the app, if anything.
pub fn classify(kind: u32, keycode: i64, flags: u64, ptt: PttKey) -> Option<Key> {
    let chord = flags & (FLAG_COMMAND | FLAG_CONTROL | FLAG_OPTION | FLAG_SHIFT) == FLAG_COMMAND | FLAG_CONTROL;
    match kind {
        FLAGS_CHANGED => {
            let code = ptt_code(ptt);
            (keycode == code.0).then_some(if ptt_is_down(flags, code) { Key::PttDown } else { Key::PttUp })
        }
        KEY_DOWN => match keycode {
            KEY_SPACE => Some(Key::Space),
            KEY_ESC => Some(Key::Esc),
            KEY_V if chord => Some(Key::PasteLast),
            KEY_C if chord => Some(Key::CopyLast),
            _ => None,
        },
        KEY_UP => match keycode {
            KEY_SPACE => Some(Key::SpaceUp),
            KEY_V | KEY_C if chord => Some(Key::ShortcutUp),
            _ => None,
        },
        _ => None,
    }
}

struct Context {
    /// Returns true when the event must not reach the focused app.
    handler: Box<dyn Fn(u32, i64, u64) -> bool + Send + Sync>,
    port: AtomicPtr<c_void>,
}

extern "C" fn on_event(_proxy: *mut c_void, kind: u32, event: EventRef, user: *mut c_void) -> EventRef {
    let ctx = unsafe { &*(user as *const Context) };
    if kind == TAP_DISABLED_BY_TIMEOUT || kind == TAP_DISABLED_BY_USER {
        let port = ctx.port.load(Ordering::Relaxed);
        if !port.is_null() {
            unsafe { CGEventTapEnable(port, true) };
        }
        return event;
    }
    let (keycode, flags, mark) = unsafe {
        (
            CGEventGetIntegerValueField(event, FIELD_KEYCODE),
            CGEventGetFlags(event),
            CGEventGetIntegerValueField(event, FIELD_USER_DATA),
        )
    };
    if mark == SYNTHETIC_MARK {
        return event;
    }
    if (ctx.handler)(kind, keycode, flags) {
        std::ptr::null_mut()
    } else {
        event
    }
}

/// Installs the tap and runs its loop; returns `false` right away when the
/// system refuses it (no Accessibility permission yet). On success it never
/// returns, so call it on its own thread.
pub fn run_tap(handler: impl Fn(u32, i64, u64) -> bool + Send + Sync + 'static) -> bool {
    let ctx: &'static Context =
        Box::leak(Box::new(Context { handler: Box::new(handler), port: AtomicPtr::new(std::ptr::null_mut()) }));
    let mask = (1u64 << KEY_DOWN) | (1u64 << KEY_UP) | (1u64 << FLAGS_CHANGED);
    unsafe {
        // session tap, head insert, active (can drop events)
        let port = CGEventTapCreate(1, 0, 0, mask, on_event, ctx as *const Context as *mut c_void);
        if port.is_null() {
            return false;
        }
        ctx.port.store(port, Ordering::Relaxed);
        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
        CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopCommonModes);
        CGEventTapEnable(port, true);
        CFRunLoopRun();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_keys() {
        let fn_key = PttKey::Fn;
        assert_eq!(classify(FLAGS_CHANGED, 63, FLAG_FN, fn_key), Some(Key::PttDown));
        assert_eq!(classify(FLAGS_CHANGED, 63, 0, fn_key), Some(Key::PttUp));
        assert_eq!(classify(FLAGS_CHANGED, 61, FLAG_OPTION | FLAG_RIGHT_OPTION, fn_key), None, "another modifier is not push-to-talk");
        assert_eq!(classify(FLAGS_CHANGED, 61, FLAG_OPTION | FLAG_RIGHT_OPTION, PttKey::RightOption), Some(Key::PttDown));
        assert_eq!(classify(FLAGS_CHANGED, 61, FLAG_OPTION | 0x20, PttKey::RightOption), Some(Key::PttUp), "left Option still down");
        assert_eq!(classify(FLAGS_CHANGED, 61, FLAG_OPTION, PttKey::RightOption), Some(Key::PttDown), "posted without side bits");
        assert_eq!(classify(FLAGS_CHANGED, 61, 0, PttKey::RightOption), Some(Key::PttUp));
        assert_eq!(classify(FLAGS_CHANGED, 54, FLAG_COMMAND | FLAG_RIGHT_COMMAND, PttKey::RightCommand), Some(Key::PttDown));
        assert_eq!(classify(FLAGS_CHANGED, 54, FLAG_COMMAND | FLAG_LEFT_COMMAND, PttKey::RightCommand), Some(Key::PttUp));
        assert_eq!(classify(FLAGS_CHANGED, 63, FLAG_FN, PttKey::RightCommand), None);

        assert_eq!(classify(KEY_DOWN, KEY_SPACE, FLAG_FN, fn_key), Some(Key::Space));
        assert_eq!(classify(KEY_DOWN, KEY_ESC, 0, fn_key), Some(Key::Esc));
        let chord = FLAG_COMMAND | FLAG_CONTROL;
        assert_eq!(classify(KEY_DOWN, KEY_V, chord, fn_key), Some(Key::PasteLast));
        assert_eq!(classify(KEY_DOWN, KEY_C, chord, fn_key), Some(Key::CopyLast));
        assert_eq!(classify(KEY_UP, KEY_V, chord, fn_key), Some(Key::ShortcutUp));
        assert_eq!(classify(KEY_DOWN, KEY_V, FLAG_COMMAND, fn_key), None, "plain Cmd+V belongs to the app");
        assert_eq!(classify(KEY_DOWN, KEY_V, chord | FLAG_SHIFT, fn_key), None);
        assert_eq!(classify(KEY_DOWN, 0, 0, fn_key), None);
    }
}
