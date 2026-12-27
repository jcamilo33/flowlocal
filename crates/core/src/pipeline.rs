//! What happens after the engine returns text: format, save, paste.

use crate::clipboard::{paste_with_restore, Clipboard, PasteKeys};
use crate::format::{count_words, format_with_options, is_tap_hallucination, Lang};
use crate::store::{Dictation, Result, Store};

/// Raw engine output plus what the shell knows about the recording.
#[derive(Debug, Clone, Default)]
pub struct Transcript {
    /// Set when the shell already named the audio file after the dictation;
    /// otherwise a new id is generated.
    pub id: Option<String>,
    pub raw_text: String,
    /// Language the engine used or detected.
    pub language: Option<String>,
    pub duration_ms: i64,
    /// Bundle id of the app that had focus.
    pub app: Option<String>,
    pub audio_path: Option<String>,
    /// From releasing the key to the engine's text.
    pub latency_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completed {
    Pasted(Dictation),
    /// No speech: nothing pasted, nothing saved.
    Empty,
}

pub fn complete<C: Clipboard, K: PasteKeys>(
    store: &Store,
    clipboard: &mut C,
    keys: &mut K,
    transcript: Transcript,
    now_ms: i64,
) -> Result<Completed> {
    complete_with_options(store, clipboard, keys, transcript, now_ms, true)
}

pub fn complete_with_options<C: Clipboard, K: PasteKeys>(
    store: &Store,
    clipboard: &mut C,
    keys: &mut K,
    transcript: Transcript,
    now_ms: i64,
    fuzzy_dictionary: bool,
) -> Result<Completed> {
    let lang = transcript.language.as_deref().map_or(Lang::Other, Lang::from_code);
    let formatted = format_with_options(&transcript.raw_text, lang, &store.entries()?, fuzzy_dictionary);
    if formatted.text.is_empty() || is_tap_hallucination(&formatted.text, transcript.duration_ms) {
        if let Some(path) = &transcript.audio_path {
            let _ = std::fs::remove_file(path);
        }
        return Ok(Completed::Empty);
    }
    let dictation = Dictation {
        id: transcript.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        num_words: count_words(&formatted.text) as i64,
        text: formatted.text,
        raw_text: Some(transcript.raw_text),
        created_at: now_ms,
        duration_ms: Some(transcript.duration_ms),
        app: transcript.app,
        language: transcript.language,
        source: "local".into(),
        audio_path: transcript.audio_path,
        latency_ms: transcript.latency_ms,
    };
    store.insert_dictation(&dictation)?;
    store.bump_uses(&formatted.applied)?;
    paste_with_restore(clipboard, keys, &dictation.text);
    Ok(Completed::Pasted(dictation))
}

/// Pastes the most recent dictation again; false when there is none.
pub fn paste_last<C: Clipboard, K: PasteKeys>(store: &Store, clipboard: &mut C, keys: &mut K) -> Result<bool> {
    match store.latest_dictation()? {
        Some(d) => {
            paste_with_restore(clipboard, keys, &d.text);
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Leaves the most recent dictation on the clipboard; false when there is none.
pub fn copy_last<C: Clipboard>(store: &Store, clipboard: &mut C) -> Result<bool> {
    match store.latest_dictation()? {
        Some(d) => {
            clipboard.set_text(&d.text);
            Ok(true)
        }
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::testutil::{FakeClipboard, FakeKeys};
    use crate::store::testutil::{dictation, temp_store};
    use crate::store::{Kind, Sort};

    fn said(raw: &str) -> Transcript {
        Transcript { raw_text: raw.into(), language: Some("pt".into()), duration_ms: 2_000, ..Transcript::default() }
    }

    #[test]
    fn no_weekly_limit() {
        let (_dir, store) = temp_store();
        let mut clip = FakeClipboard::default();
        let mut keys = FakeKeys::new(&clip);

        let first = complete(&store, &mut clip, &mut keys, said("primeiro ditado"), 1_000).unwrap();
        assert!(matches!(first, Completed::Pasted(_)));

        // a million words dictated in the same week
        let mut heavy = dictation("heavy", "muitas palavras", 2_000);
        heavy.num_words = 1_000_000;
        store.insert_dictation(&heavy).unwrap();
        assert_eq!(store.totals().unwrap().total_words, 1_000_002);

        let next = complete(&store, &mut clip, &mut keys, said("mais um ditado"), 3_000).unwrap();
        let Completed::Pasted(d) = next else { panic!("the dictation after a million words was refused") };
        assert_eq!(d.text, "Mais um ditado");
        assert_eq!(keys.pasted, ["Primeiro ditado", "Mais um ditado"]);
        assert_eq!(store.latest_dictation().unwrap().unwrap().id, d.id);
    }

    #[test]
    fn non_speech_not_saved() {
        let (dir, store) = temp_store();
        let mut clip = FakeClipboard::default();
        clip.set_text("mantido");
        let mut keys = FakeKeys::new(&clip);

        for raw in ["[BLANK_AUDIO]", "(música)", "", "   ", "(risadas)", "♪♪", "...", "*suspira*", "♪ (Música) ♪"] {
            let audio = dir.path().join("vazio.wav");
            std::fs::write(&audio, b"RIFF").unwrap();
            let mut t = said(raw);
            t.audio_path = Some(audio.to_string_lossy().into_owned());
            let out = complete(&store, &mut clip, &mut keys, t, 1_000).unwrap();
            assert_eq!(out, Completed::Empty, "{raw:?}");
            assert!(!audio.exists(), "a recording with no speech is not kept");
        }
        assert!(keys.pasted.is_empty());
        assert_eq!(store.dictation_count().unwrap(), 0);
        assert_eq!(clip.snapshot().as_deref(), Some("mantido"));

        // a tap the model filled with a stock phrase
        let audio = dir.path().join("toque.wav");
        std::fs::write(&audio, b"RIFF").unwrap();
        let tap = Transcript { duration_ms: 586, audio_path: Some(audio.to_string_lossy().into_owned()), ..said("Obrigado.") };
        assert_eq!(complete(&store, &mut clip, &mut keys, tap, 1_000).unwrap(), Completed::Empty);
        assert!(!audio.exists() && keys.pasted.is_empty());
        assert_eq!(store.dictation_count().unwrap(), 0);

        let out = complete(&store, &mut clip, &mut keys, said("Obrigado."), 2_000).unwrap();
        let Completed::Pasted(d) = out else { panic!("real speech was dropped") };
        assert_eq!(d.text, "Obrigado.");
        assert_eq!(d.raw_text.as_deref(), Some("Obrigado."));
        assert_eq!((d.num_words, d.duration_ms, d.source.as_str()), (1, Some(2_000), "local"));
        assert_eq!(keys.pasted, ["Obrigado."]);
        assert_eq!(store.dictation_count().unwrap(), 1);
    }

    #[test]
    fn paste_and_copy_last() {
        let (_dir, store) = temp_store();
        let mut clip = FakeClipboard::default();
        clip.set_text("antes");
        let mut keys = FakeKeys::new(&clip);

        assert!(!paste_last(&store, &mut clip, &mut keys).unwrap());
        assert!(!copy_last(&store, &mut clip).unwrap());
        assert!(keys.pasted.is_empty());
        assert_eq!(clip.snapshot().as_deref(), Some("antes"));

        store.insert_dictation(&dictation("a", "ditado antigo", 1_000)).unwrap();
        store.insert_dictation(&dictation("b", "ditado mais recente", 2_000)).unwrap();

        assert!(paste_last(&store, &mut clip, &mut keys).unwrap());
        assert_eq!(keys.pasted, ["ditado mais recente"]);
        assert_eq!(clip.snapshot().as_deref(), Some("antes"), "pasting again keeps the clipboard");

        assert!(copy_last(&store, &mut clip).unwrap());
        assert_eq!(clip.snapshot().as_deref(), Some("ditado mais recente"));
    }

    #[test]
    fn uses_incremented_once() {
        let (_dir, store) = temp_store();
        let btw = store.dictionary_save(None, "btw", Some("by the way"), Kind::Word, 1).unwrap();
        let name = store.dictionary_save(None, "Marina", None, Kind::Word, 2).unwrap();
        let sig = store.dictionary_save(None, "my email address", Some("a@b.com"), Kind::Snippet, 3).unwrap();
        let mut clip = FakeClipboard::default();
        let mut keys = FakeKeys::new(&clip);

        let out = complete(&store, &mut clip, &mut keys, said("btw a marina disse btw de novo"), 1_000).unwrap();
        let Completed::Pasted(d) = out else { panic!() };
        assert_eq!(d.text, "By the way a Marina disse by the way de novo");

        let uses = |id: &str| store.dictionary_get(id).unwrap().uses;
        assert_eq!(uses(&btw.id), 1, "twice in one dictation counts once");
        assert_eq!(uses(&name.id), 1);
        assert_eq!(uses(&sig.id), 0, "an entry that did not apply is untouched");

        complete(&store, &mut clip, &mut keys, said("fala com a marina"), 2_000).unwrap();
        assert_eq!(uses(&name.id), 2);
        assert_eq!(uses(&btw.id), 1);
        assert_eq!(store.dictionary_list(Kind::Word, None, Sort::Recent).unwrap().len(), 2);
    }
}
