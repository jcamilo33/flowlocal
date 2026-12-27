//! One-time import of the user's local Wispr Flow data. The source database is
//! opened read-only and never written.

use chrono::{DateTime, NaiveDateTime};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;

use crate::format::count_words;
use crate::store::{DictEntry, Dictation, Result, Store};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    pub dictations: usize,
    pub entries: usize,
    /// The source file does not exist: nothing to import, not an error.
    pub source_missing: bool,
}

pub fn import_wispr(source: &Path, store: &Store) -> Result<Report> {
    if !source.exists() {
        return Ok(Report { source_missing: true, ..Report::default() });
    }
    let src = Connection::open_with_flags(
        source,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut report = Report::default();

    let mut stmt = src.prepare(
        "SELECT transcriptEntityId, formattedText, asrText, timestamp, duration, numWords, app,
                COALESCE(detectedLanguage, language)
         FROM History",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<f64>>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
        ))
    })?;
    for row in rows {
        let (id, formatted, asr, timestamp, duration, num_words, app, language) = row?;
        let text = [formatted, asr]
            .into_iter()
            .flatten()
            .map(|t| t.trim().to_string())
            .find(|t| !t.is_empty());
        let (Some(text), Some(created_at)) = (text, timestamp.as_deref().and_then(parse_timestamp)) else {
            continue;
        };
        let words = num_words.filter(|n| *n > 0).unwrap_or_else(|| count_words(&text) as i64);
        let dictation = Dictation {
            id,
            raw_text: None,
            created_at,
            duration_ms: duration.filter(|d| *d > 0.0).map(|d| (d * 1000.0).round() as i64),
            num_words: words,
            app: app.filter(|a| !a.is_empty()),
            language: language.filter(|l| !l.is_empty()),
            source: "wispr".into(),
            audio_path: None,
            latency_ms: None,
            text,
        };
        if store.insert_dictation(&dictation)? {
            report.dictations += 1;
        }
    }

    let mut stmt = src.prepare(
        "SELECT id, phrase, replacement, isSnippet, frequencyUsed, COALESCE(modifiedAt, createdAt), source
         FROM Dictionary WHERE isDeleted = 0 ORDER BY createdAt, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
        ))
    })?;
    for row in rows {
        let (id, phrase, replacement, is_snippet, uses, created, source) = row?;
        let phrase = phrase.trim().to_string();
        if phrase.is_empty() {
            continue;
        }
        let replacement = replacement.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
        let is_snippet = is_snippet.unwrap_or(0) != 0;
        if is_snippet && replacement.is_none() {
            continue;
        }
        let entry = DictEntry {
            id,
            phrase,
            replacement,
            is_snippet,
            uses: uses.unwrap_or(0),
            // Wispr lists entries by their last change, so that is the date kept.
            created_at: created.as_deref().and_then(parse_timestamp).unwrap_or(0),
            learned: source.as_deref() == Some("user_edits"),
        };
        if store.dictionary_import(&entry)? {
            report.entries += 1;
        }
    }
    Ok(report)
}

/// Sequelize writes `2026-06-19 14:55:48.980 +00:00`.
fn parse_timestamp(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    DateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f %:z")
        .map(|d| d.timestamp_millis())
        .or_else(|_| DateTime::parse_from_rfc3339(raw).map(|d| d.timestamp_millis()))
        .or_else(|_| {
            NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f").map(|d| d.and_utc().timestamp_millis())
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::testutil::temp_store;
    use crate::store::{Kind, Sort};

    /// The columns the import reads, declared as Wispr Flow 1.6.1400 has them.
    fn wispr_fixture(path: &Path) {
        let c = Connection::open(path).unwrap();
        c.execute_batch(
            "CREATE TABLE History (transcriptEntityId VARCHAR(36) PRIMARY KEY, asrText TEXT,
               formattedText TEXT, timestamp DATETIME, status VARCHAR(255), app VARCHAR(255),
               duration FLOAT, numWords INTEGER, language TEXT, detectedLanguage TEXT);
             CREATE TABLE Dictionary (id VARCHAR(36) PRIMARY KEY, phrase VARCHAR(255) NOT NULL,
               replacement VARCHAR(255), frequencyUsed INTEGER NOT NULL DEFAULT 0,
               createdAt DATETIME NOT NULL, isDeleted TINYINT(1) NOT NULL DEFAULT 0,
               isSnippet TINYINT(1) NOT NULL DEFAULT 0, modifiedAt DATETIME, source VARCHAR(255));
             INSERT INTO History VALUES
               ('h1', 'paper design esta rodando', 'Paper Design está rodando.', '2026-11-11 08:45:10.120 +00:00', 'formatted', 'com.mitchellh.ghostty', 4.5, 4, NULL, 'pt'),
               ('h2', 'só o texto bruto', '', '2026-11-10 12:00:00.000 +00:00', 'raw_transcript', NULL, 2.0, NULL, NULL, 'pt'),
               ('h3', '', '', '2026-11-10 12:01:00.000 +00:00', 'empty', NULL, 0, 0, NULL, NULL),
               ('h4', NULL, NULL, '2026-11-10 12:02:00.000 +00:00', 'no_audio', NULL, NULL, NULL, NULL, NULL),
               ('h5', NULL, '  ', '2026-11-10 12:03:00.000 +00:00', 'dismissed', NULL, NULL, NULL, NULL, NULL);
             INSERT INTO Dictionary VALUES
               ('d1', 'Wispr Flow', NULL, 1, '2026-06-19 14:55:48.980 +00:00', 0, 0, '2026-08-19 13:11:29.641 +00:00', 'default'),
               ('d2', 'btw', 'by the way', 0, '2026-06-19 14:55:49.000 +00:00', 0, 0, '2026-06-19 14:55:49.000 +00:00', 'default'),
               ('d3', 'my email address', 'a@b.com', 3, '2026-06-19 14:55:50.000 +00:00', 0, 1, '2026-06-19 14:55:50.000 +00:00', 'default'),
               ('d4', 'apagada', NULL, 0, '2026-06-19 14:55:51.000 +00:00', 1, 0, '2026-06-19 14:55:51.000 +00:00', 'manual'),
               ('d5', 'snippet vazio', '', 0, '2026-06-19 14:55:52.000 +00:00', 0, 1, '2026-06-19 14:55:52.000 +00:00', 'manual'),
               ('d6', 'coder-notes', NULL, 1, '2026-06-27 10:53:38.166 +00:00', 0, 0, '2026-06-27 10:53:38.165 +00:00', 'user_edits'),
               ('d7', 'Marina', NULL, 2, '2026-06-19 14:55:49.500 +00:00', 0, 0, '2026-08-19 13:11:29.641 +00:00', 'default');",
        )
        .unwrap();
    }

    #[test]
    fn wispr_import() {
        let (dir, store) = temp_store();
        let source = dir.path().join("flow.sqlite");
        wispr_fixture(&source);
        let before = std::fs::read(&source).unwrap();

        let report = import_wispr(&source, &store).unwrap();
        assert_eq!(report, Report { dictations: 2, entries: 5, source_missing: false });

        let history = store.history_page(None, None, 50).unwrap();
        assert_eq!(history.len(), 2, "rows with no text are ignored");
        let h1 = &history[0];
        assert_eq!(h1.id, "h1");
        assert_eq!(h1.text, "Paper Design está rodando.");
        assert_eq!(h1.created_at, 1_794_386_710_120);
        assert_eq!(h1.duration_ms, Some(4_500));
        assert_eq!(h1.num_words, 4);
        assert_eq!(h1.app.as_deref(), Some("com.mitchellh.ghostty"));
        assert_eq!(h1.language.as_deref(), Some("pt"));
        assert_eq!(h1.source, "wispr");
        let h2 = &history[1];
        assert_eq!(h2.text, "só o texto bruto", "asrText stands in for an empty formattedText");
        assert_eq!(h2.num_words, 4, "a missing word count is counted from the text");

        let words = store.dictionary_list(Kind::Word, None, Sort::Alpha).unwrap();
        let phrases: Vec<_> = words.iter().map(|e| (e.phrase.as_str(), e.replacement.as_deref())).collect();
        assert_eq!(phrases, [("btw", Some("by the way")), ("coder-notes", None), ("Marina", None), ("Wispr Flow", None)]);
        let recent: Vec<_> = store
            .dictionary_list(Kind::Word, None, Sort::Recent)
            .unwrap()
            .into_iter()
            .map(|e| (e.phrase, e.learned))
            .collect();
        assert_eq!(
            recent,
            [
                ("Wispr Flow".to_string(), false),
                ("Marina".to_string(), false),
                ("coder-notes".to_string(), true),
                ("btw".to_string(), false)
            ],
            "most recently changed first, the older entry first among those changed together; only the entry Wispr learned by itself is marked"
        );
        let snippets = store.dictionary_list(Kind::Snippet, None, Sort::Alpha).unwrap();
        assert_eq!(snippets.len(), 1);
        assert_eq!((snippets[0].phrase.as_str(), snippets[0].uses), ("my email address", 3));

        // importing again adds nothing
        let again = import_wispr(&source, &store).unwrap();
        assert_eq!(again, Report { dictations: 0, entries: 0, source_missing: false });
        assert_eq!(store.dictation_count().unwrap(), 2);
        assert_eq!(store.dictionary_list(Kind::Word, None, Sort::Alpha).unwrap().len(), 4);

        assert_eq!(std::fs::read(&source).unwrap(), before, "the Wispr file is never written");

        // the source connection cannot write even if asked to
        let ro = Connection::open_with_flags(&source, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert!(ro.execute("DELETE FROM History", []).is_err());

        let missing = import_wispr(&dir.path().join("nope.sqlite"), &store).unwrap();
        assert_eq!(missing, Report { dictations: 0, entries: 0, source_missing: true });
    }

    #[test]
    fn parses_sequelize_timestamps() {
        assert_eq!(parse_timestamp("2026-06-19 14:55:48.980 +00:00"), Some(1_781_880_948_980));
        assert_eq!(parse_timestamp("2026-06-19T14:55:48.980Z"), Some(1_781_880_948_980));
        assert_eq!(parse_timestamp("2026-06-19 11:55:48.980 -03:00"), Some(1_781_880_948_980));
        assert_eq!(parse_timestamp("ontem"), None);
    }
}
