//! Pasting through the clipboard without losing what the user had copied.

/// The system pasteboard, as far as pasting needs it.
pub trait Clipboard {
    /// Everything on the clipboard, in whatever form the platform keeps it.
    type Snapshot;
    fn snapshot(&mut self) -> Self::Snapshot;
    fn set_text(&mut self, text: &str);
    fn restore(&mut self, snapshot: Self::Snapshot);
}

/// Sends the paste shortcut to the focused app and waits until it has read
/// the clipboard.
pub trait PasteKeys {
    fn paste(&mut self);
}

/// Puts `text` on the clipboard, pastes it, and puts back what was there.
pub fn paste_with_restore<C: Clipboard, K: PasteKeys>(clipboard: &mut C, keys: &mut K, text: &str) {
    let previous = clipboard.snapshot();
    clipboard.set_text(text);
    keys.paste();
    clipboard.restore(previous);
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A clipboard holding at most one text, shared with the fake keys so a
    /// paste records what was on it at that moment.
    #[derive(Default, Clone)]
    pub struct FakeClipboard(pub Rc<RefCell<Option<String>>>);

    impl Clipboard for FakeClipboard {
        type Snapshot = Option<String>;
        fn snapshot(&mut self) -> Option<String> {
            self.0.borrow().clone()
        }
        fn set_text(&mut self, text: &str) {
            *self.0.borrow_mut() = Some(text.to_string());
        }
        fn restore(&mut self, snapshot: Option<String>) {
            *self.0.borrow_mut() = snapshot;
        }
    }

    pub struct FakeKeys {
        pub clipboard: FakeClipboard,
        pub pasted: Vec<String>,
    }

    impl FakeKeys {
        pub fn new(clipboard: &FakeClipboard) -> Self {
            FakeKeys { clipboard: clipboard.clone(), pasted: Vec::new() }
        }
    }

    impl PasteKeys for FakeKeys {
        fn paste(&mut self) {
            let now = self.clipboard.0.borrow().clone().unwrap_or_default();
            self.pasted.push(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    #[test]
    fn restores_previous() {
        let mut clip = FakeClipboard::default();
        clip.set_text("o que o usuário tinha copiado");
        let mut keys = FakeKeys::new(&clip);
        paste_with_restore(&mut clip, &mut keys, "texto ditado");
        assert_eq!(keys.pasted, ["texto ditado"], "the focused app receives the dictation");
        assert_eq!(clip.snapshot().as_deref(), Some("o que o usuário tinha copiado"));

        // an empty clipboard goes back to empty, not to the dictated text
        let mut clip = FakeClipboard::default();
        let mut keys = FakeKeys::new(&clip);
        paste_with_restore(&mut clip, &mut keys, "texto ditado");
        assert_eq!(keys.pasted, ["texto ditado"]);
        assert_eq!(clip.snapshot(), None);
    }
}
