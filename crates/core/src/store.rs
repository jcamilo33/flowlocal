//! SQLite persistence: dictations, dictionary (words, replacements, snippets)
//! and settings. The schema is the plan's Landing door 2.

use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::format::Entry;

pub const PAGE_SIZE: usize = 50;
/// Dictations that keep their recording; older ones lose only the audio.
pub const AUDIO_KEPT: usize = 100;

const SCHEMA_VERSION: i64 = 2;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS dictations(
  id TEXT PRIMARY KEY,
  text TEXT NOT NULL,
  raw_text TEXT,
  created_at INTEGER NOT NULL,
  duration_ms INTEGER,
  num_words INTEGER NOT NULL,
  app TEXT,
  language TEXT,
  source TEXT NOT NULL,
  audio_path TEXT,
  latency_ms INTEGER
);
CREATE INDEX IF NOT EXISTS idx_dictations_created ON dictations(created_at DESC, id DESC);
CREATE TABLE IF NOT EXISTS dictionary(
  id TEXT PRIMARY KEY,
  phrase TEXT NOT NULL UNIQUE COLLATE NOCASE,
  replacement TEXT,
  is_snippet INTEGER NOT NULL DEFAULT 0,
  uses INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  learned INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS settings(
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    NotFound,
    EmptyPhrase,
    DuplicatePhrase,
    EmptyReplacement,
    InvalidValue,
    NoAudio,
    Db(String),
}

impl StoreError {
    /// Stable code the UI maps to a message.
    pub fn code(&self) -> &'static str {
        match self {
            StoreError::NotFound => "not_found",
            StoreError::EmptyPhrase => "empty_phrase",
            StoreError::DuplicatePhrase => "duplicate_phrase",
            StoreError::EmptyReplacement => "empty_replacement",
            StoreError::InvalidValue => "invalid_value",
            StoreError::NoAudio => "no_audio",
            StoreError::Db(_) => "storage_error",
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Db(msg) => write!(f, "storage_error: {msg}"),
            other => f.write_str(other.code()),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dictation {
    pub id: String,
    pub text: String,
    pub raw_text: Option<String>,
    /// Milliseconds since the Unix epoch, UTC.
    pub created_at: i64,
    pub duration_ms: Option<i64>,
    pub num_words: i64,
    pub app: Option<String>,
    pub language: Option<String>,
    /// `local` or `wispr`.
    pub source: String,
    pub audio_path: Option<String>,
    /// From releasing the key to the text being ready; `None` before it was measured.
    #[serde(default)]
    pub latency_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictEntry {
    pub id: String,
    pub phrase: String,
    pub replacement: Option<String>,
    pub is_snippet: bool,
    pub uses: i64,
    /// When the entry was created or, for an imported one, last changed.
    pub created_at: i64,
    /// Picked up from the user's corrections by the app it was imported from.
    pub learned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Dictionary words and replacements.
    Word,
    Snippet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    Recent,
    Alpha,
}

/// Position after which the next history page starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub created_at: i64,
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    pub total_words: u64,
    /// Words and time of the dictations that have a duration: the wpm base.
    pub timed_words: u64,
    pub timed_duration_ms: u64,
}

pub struct Store {
    conn: Connection,
    audio_dir: PathBuf,
}

impl Store {
    pub fn open(db_path: &Path, audio_dir: &Path) -> Result<Store> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| StoreError::Db(e.to_string()))?;
        }
        std::fs::create_dir_all(audio_dir).map_err(|e| StoreError::Db(e.to_string()))?;
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        // A database created before `learned` existed gains the column.
        let has_learned: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('dictionary') WHERE name = 'learned'")?
            .exists([])?;
        if !has_learned {
            conn.execute_batch("ALTER TABLE dictionary ADD COLUMN learned INTEGER NOT NULL DEFAULT 0")?;
        }
        // Version 2: how long each dictation took to come back after the key was released.
        let has_latency: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('dictations') WHERE name = 'latency_ms'")?
            .exists([])?;
        if !has_latency {
            conn.execute_batch("ALTER TABLE dictations ADD COLUMN latency_ms INTEGER")?;
        }
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        conn.create_scalar_function(
            "lower_u",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(ctx.get::<Option<String>>(0)?.map(|s| s.to_lowercase())),
        )?;
        Ok(Store { conn, audio_dir: audio_dir.to_path_buf() })
    }

    pub fn audio_dir(&self) -> &Path {
        &self.audio_dir
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    // ---- dictations ----

    /// Inserts a dictation; returns false when the id already exists.
    pub fn insert_dictation(&self, d: &Dictation) -> Result<bool> {
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO dictations
             (id, text, raw_text, created_at, duration_ms, num_words, app, language, source, audio_path, latency_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                d.id, d.text, d.raw_text, d.created_at, d.duration_ms, d.num_words, d.app,
                d.language, d.source, d.audio_path, d.latency_ms
            ],
        )?;
        if n == 1 && d.audio_path.is_some() {
            self.trim_audio()?;
        }
        Ok(n == 1)
    }

    fn trim_audio(&self) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT id, audio_path FROM dictations WHERE audio_path IS NOT NULL
             ORDER BY created_at DESC, id DESC LIMIT -1 OFFSET ?1",
        )?;
        let stale: Vec<(String, String)> = stmt
            .query_map([AUDIO_KEPT as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, path) in stale {
            let _ = std::fs::remove_file(&path);
            self.conn.execute("UPDATE dictations SET audio_path = NULL WHERE id = ?1", [id])?;
        }
        Ok(())
    }

    /// One page, newest first. `query` matches the text ignoring case.
    pub fn history_page(
        &self,
        query: Option<&str>,
        before: Option<&Cursor>,
        limit: usize,
    ) -> Result<Vec<Dictation>> {
        let needle = query.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty());
        let (at, id) = match before {
            Some(c) => (c.created_at, c.id.clone()),
            None => (i64::MAX, String::new()),
        };
        let mut stmt = self.conn.prepare(
            "SELECT id, text, raw_text, created_at, duration_ms, num_words, app, language, source, audio_path, latency_ms
             FROM dictations
             WHERE (?1 IS NULL OR instr(lower_u(text), ?1) > 0)
               AND (?4 = 0 OR created_at < ?2 OR (created_at = ?2 AND id < ?3))
             ORDER BY created_at DESC, id DESC
             LIMIT ?5",
        )?;
        let rows = stmt
            .query_map(
                params![needle, at, id, before.is_some() as i64, limit as i64],
                dictation_from_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_dictation(&self, id: &str) -> Result<Dictation> {
        self.conn
            .query_row(
                "SELECT id, text, raw_text, created_at, duration_ms, num_words, app, language, source, audio_path, latency_ms
                 FROM dictations WHERE id = ?1",
                [id],
                dictation_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound)
    }

    pub fn latest_dictation(&self) -> Result<Option<Dictation>> {
        Ok(self.history_page(None, None, 1)?.into_iter().next())
    }

    /// Removes the row and its recording.
    pub fn delete_dictation(&self, id: &str) -> Result<()> {
        let d = self.get_dictation(id)?;
        self.conn.execute("DELETE FROM dictations WHERE id = ?1", [id])?;
        if let Some(path) = d.audio_path {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }

    pub fn totals(&self) -> Result<Totals> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(num_words), 0),
                    COALESCE(SUM(CASE WHEN duration_ms > 0 THEN num_words END), 0),
                    COALESCE(SUM(CASE WHEN duration_ms > 0 THEN duration_ms END), 0)
             FROM dictations",
            [],
            |r| {
                Ok(Totals {
                    total_words: r.get::<_, i64>(0)? as u64,
                    timed_words: r.get::<_, i64>(1)? as u64,
                    timed_duration_ms: r.get::<_, i64>(2)? as u64,
                })
            },
        )?)
    }

    /// The middle of the last `last` measured waits, in milliseconds.
    pub fn median_latency_ms(&self, last: usize) -> Result<Option<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT latency_ms FROM dictations WHERE latency_ms IS NOT NULL ORDER BY created_at DESC LIMIT ?1",
        )?;
        let mut waits = stmt.query_map([last as i64], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        waits.sort_unstable();
        Ok(waits.get(waits.len() / 2).copied())
    }

    /// Creation time of every dictation, for the day streak.
    pub fn created_ats(&self) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare("SELECT created_at FROM dictations")?;
        let rows = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        Ok(rows)
    }

    pub fn dictation_count(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM dictations", [], |r| r.get(0))?)
    }

    // ---- dictionary ----

    pub fn dictionary_list(&self, kind: Kind, query: Option<&str>, sort: Sort) -> Result<Vec<DictEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, phrase, replacement, is_snippet, uses, created_at, learned FROM dictionary
             WHERE is_snippet = ?1 ORDER BY created_at DESC, rowid",
        )?;
        let mut rows = stmt
            .query_map([(kind == Kind::Snippet) as i64], entry_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some(q) = query.map(|q| q.trim().to_lowercase()).filter(|q| !q.is_empty()) {
            rows.retain(|e| {
                e.phrase.to_lowercase().contains(&q)
                    || e.replacement.as_deref().is_some_and(|r| r.to_lowercase().contains(&q))
            });
        }
        if sort == Sort::Alpha {
            rows.sort_by_key(|e| e.phrase.to_lowercase());
        }
        Ok(rows)
    }

    /// Every entry, in the shape the formatter applies.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, phrase, replacement, is_snippet FROM dictionary ORDER BY uses DESC, phrase")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Entry {
                    id: r.get(0)?,
                    phrase: r.get(1)?,
                    replacement: r.get(2)?,
                    is_snippet: r.get::<_, i64>(3)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Creates (`id` None) or updates an entry. `uses` survives an update.
    pub fn dictionary_save(
        &self,
        id: Option<&str>,
        phrase: &str,
        replacement: Option<&str>,
        kind: Kind,
        now_ms: i64,
    ) -> Result<DictEntry> {
        let phrase = phrase.trim();
        let replacement = replacement.map(str::trim).filter(|r| !r.is_empty());
        if phrase.is_empty() {
            return Err(StoreError::EmptyPhrase);
        }
        if kind == Kind::Snippet && replacement.is_none() {
            return Err(StoreError::EmptyReplacement);
        }
        let clash: Option<String> = self
            .conn
            .query_row("SELECT id FROM dictionary WHERE lower_u(phrase) = ?1", [phrase.to_lowercase()], |r| {
                r.get(0)
            })
            .optional()?;
        if clash.as_deref().is_some_and(|other| Some(other) != id) {
            return Err(StoreError::DuplicatePhrase);
        }
        let is_snippet = (kind == Kind::Snippet) as i64;
        let id = match id {
            Some(id) => {
                let n = self.conn.execute(
                    "UPDATE dictionary SET phrase = ?2, replacement = ?3, is_snippet = ?4 WHERE id = ?1",
                    params![id, phrase, replacement, is_snippet],
                )?;
                if n == 0 {
                    return Err(StoreError::NotFound);
                }
                id.to_string()
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                self.conn.execute(
                    "INSERT INTO dictionary (id, phrase, replacement, is_snippet, uses, created_at)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                    params![id, phrase, replacement, is_snippet, now_ms],
                )?;
                id
            }
        };
        self.dictionary_get(&id)
    }

    pub fn dictionary_get(&self, id: &str) -> Result<DictEntry> {
        self.conn
            .query_row(
                "SELECT id, phrase, replacement, is_snippet, uses, created_at, learned FROM dictionary WHERE id = ?1",
                [id],
                entry_from_row,
            )
            .optional()?
            .ok_or(StoreError::NotFound)
    }

    /// Inserts an imported entry as is; false when the id or phrase exists.
    pub fn dictionary_import(&self, e: &DictEntry) -> Result<bool> {
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO dictionary (id, phrase, replacement, is_snippet, uses, created_at, learned)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![e.id, e.phrase, e.replacement, e.is_snippet as i64, e.uses, e.created_at, e.learned as i64],
        )?;
        Ok(n == 1)
    }

    pub fn dictionary_delete(&self, id: &str) -> Result<()> {
        match self.conn.execute("DELETE FROM dictionary WHERE id = ?1", [id])? {
            0 => Err(StoreError::NotFound),
            _ => Ok(()),
        }
    }

    pub fn bump_uses(&self, ids: &[String]) -> Result<()> {
        for id in ids {
            self.conn.execute("UPDATE dictionary SET uses = uses + 1 WHERE id = ?1", [id])?;
        }
        Ok(())
    }

    // ---- settings ----

    pub fn setting_raw(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting_raw(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

fn dictation_from_row(r: &Row<'_>) -> rusqlite::Result<Dictation> {
    Ok(Dictation {
        id: r.get(0)?,
        text: r.get(1)?,
        raw_text: r.get(2)?,
        created_at: r.get(3)?,
        duration_ms: r.get(4)?,
        num_words: r.get(5)?,
        app: r.get(6)?,
        language: r.get(7)?,
        source: r.get(8)?,
        audio_path: r.get(9)?,
        latency_ms: r.get(10)?,
    })
}

fn entry_from_row(r: &Row<'_>) -> rusqlite::Result<DictEntry> {
    Ok(DictEntry {
        id: r.get(0)?,
        phrase: r.get(1)?,
        replacement: r.get(2)?,
        is_snippet: r.get::<_, i64>(3)? != 0,
        uses: r.get(4)?,
        created_at: r.get(5)?,
        learned: r.get::<_, i64>(6)? != 0,
    })
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    pub fn temp_store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("flowlocal.sqlite"), &dir.path().join("audio")).unwrap();
        (dir, store)
    }

    pub fn dictation(id: &str, text: &str, created_at: i64) -> Dictation {
        Dictation {
            id: id.into(),
            text: text.into(),
            raw_text: None,
            created_at,
            duration_ms: Some(1_000),
            num_words: crate::format::count_words(text) as i64,
            app: None,
            language: Some("pt".into()),
            source: "local".into(),
            audio_path: None,
            latency_ms: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;

    #[test]
    fn schema_v2() {
        let (_dir, store) = temp_store();
        assert_eq!(store.schema_version().unwrap(), 2);
        let cols = |table: &str| -> Vec<String> {
            let mut stmt = store.conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')")).unwrap();
            let v = stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<Vec<String>>>().unwrap();
            v
        };
        assert_eq!(
            cols("dictations"),
            ["id", "text", "raw_text", "created_at", "duration_ms", "num_words", "app", "language", "source", "audio_path", "latency_ms"]
        );
        assert_eq!(cols("dictionary"), ["id", "phrase", "replacement", "is_snippet", "uses", "created_at", "learned"]);
        assert_eq!(cols("settings"), ["key", "value"]);
    }

    #[test]
    fn median_wait_over_the_latest_measured() {
        let (_dir, store) = temp_store();
        assert_eq!(store.median_latency_ms(50).unwrap(), None);
        for (i, wait) in [Some(900), None, Some(4_800), Some(1_100), Some(700)].into_iter().enumerate() {
            let mut d = dictation(&i.to_string(), "texto", 1_000 + i as i64);
            d.latency_ms = wait;
            store.insert_dictation(&d).unwrap();
        }
        assert_eq!(store.get_dictation("2").unwrap().latency_ms, Some(4_800));
        // 700, 900, 1100, 4800: the unmeasured row is left out
        assert_eq!(store.median_latency_ms(50).unwrap(), Some(1_100));
        // only the latest two: 700 and 1100
        assert_eq!(store.median_latency_ms(2).unwrap(), Some(1_100));
    }

    #[test]
    fn a_version_1_database_gains_the_wait_column() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("old.sqlite");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE dictations(id TEXT PRIMARY KEY, text TEXT NOT NULL, raw_text TEXT,
                   created_at INTEGER NOT NULL, duration_ms INTEGER, num_words INTEGER NOT NULL,
                   app TEXT, language TEXT, source TEXT NOT NULL, audio_path TEXT);
                 INSERT INTO dictations VALUES ('old', 'ditado antigo', NULL, 5, 1000, 2, NULL, 'pt', 'local', NULL);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let store = Store::open(&db, &dir.path().join("audio")).unwrap();
        assert_eq!(store.schema_version().unwrap(), 2);
        let old = store.get_dictation("old").unwrap();
        assert_eq!((old.text.as_str(), old.latency_ms), ("ditado antigo", None));
    }

    #[test]
    fn history_search() {
        let (_dir, store) = temp_store();
        store.insert_dictation(&dictation("1", "Preciso de ÁGUA gelada", 1_000)).unwrap();
        store.insert_dictation(&dictation("2", "Paper Design está rodando", 2_000)).unwrap();
        store.insert_dictation(&dictation("3", "a água acabou", 3_000)).unwrap();

        let ids = |q: &str| -> Vec<String> {
            store.history_page(Some(q), None, 50).unwrap().into_iter().map(|d| d.id).collect()
        };
        assert_eq!(ids("água"), ["3", "1"]);
        assert_eq!(ids("PAPER design"), ["2"]);
        assert_eq!(ids("inexistente"), Vec::<String>::new());
        assert_eq!(ids("  "), ["3", "2", "1"], "a blank search lists everything");
        // the term is literal text, not a pattern
        assert_eq!(ids("%"), Vec::<String>::new());
    }

    #[test]
    fn history_pages_of_50() {
        let (_dir, store) = temp_store();
        for i in 0..120 {
            // pairs share a timestamp, so paging must not skip or repeat on ties
            store.insert_dictation(&dictation(&format!("{i:03}"), "texto", 1_000 + (i / 2) as i64)).unwrap();
        }
        let mut seen = Vec::new();
        let mut cursor: Option<Cursor> = None;
        let mut sizes = Vec::new();
        loop {
            let page = store.history_page(None, cursor.as_ref(), PAGE_SIZE).unwrap();
            if page.is_empty() {
                break;
            }
            sizes.push(page.len());
            let last = page.last().unwrap();
            cursor = Some(Cursor { created_at: last.created_at, id: last.id.clone() });
            seen.extend(page.into_iter().map(|d| d.id));
        }
        assert_eq!(sizes, [50, 50, 20]);
        let expected: Vec<String> = (0..120).rev().map(|i| format!("{i:03}")).collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn delete_dictation() {
        let (dir, store) = temp_store();
        std::fs::create_dir_all(store.audio_dir()).unwrap();
        let audio = dir.path().join("audio").join("a.wav");
        std::fs::write(&audio, b"RIFF").unwrap();
        let mut d = dictation("a", "três palavras aqui", 1_000);
        d.audio_path = Some(audio.to_string_lossy().into_owned());
        store.insert_dictation(&d).unwrap();
        store.insert_dictation(&dictation("b", "duas palavras", 2_000)).unwrap();
        assert_eq!(store.totals().unwrap().total_words, 5);

        store.delete_dictation("a").unwrap();
        assert!(!audio.exists(), "the recording goes with the row");
        assert_eq!(store.totals().unwrap().total_words, 2);
        assert_eq!(store.history_page(None, None, 50).unwrap().len(), 1);
        assert_eq!(store.get_dictation("a"), Err(StoreError::NotFound));
        assert_eq!(store.delete_dictation("a"), Err(StoreError::NotFound));
        assert_eq!(store.delete_dictation("nunca-existiu"), Err(StoreError::NotFound));
    }

    #[test]
    fn audio_retention_100() {
        let (dir, store) = temp_store();
        let audio_dir = dir.path().join("audio");
        std::fs::create_dir_all(&audio_dir).unwrap();
        for i in 0..101 {
            let path = audio_dir.join(format!("{i}.wav"));
            std::fs::write(&path, b"RIFF").unwrap();
            let mut d = dictation(&format!("{i:03}"), "texto", i as i64);
            d.audio_path = Some(path.to_string_lossy().into_owned());
            store.insert_dictation(&d).unwrap();
        }
        assert!(!audio_dir.join("0.wav").exists(), "the oldest recording is dropped");
        assert!(audio_dir.join("1.wav").exists());
        assert!(audio_dir.join("100.wav").exists());
        let oldest = store.get_dictation("000").unwrap();
        assert_eq!(oldest.audio_path, None);
        assert_eq!(oldest.text, "texto", "only the audio is dropped, never the text");
        assert_eq!(store.dictation_count().unwrap(), 101);
    }

    #[test]
    fn totals_use_only_timed_rows_for_wpm() {
        let (_dir, store) = temp_store();
        let mut imported = dictation("i", "uma duas três quatro", 1_000);
        imported.duration_ms = None;
        store.insert_dictation(&imported).unwrap();
        let mut timed = dictation("t", "uma duas", 2_000);
        timed.duration_ms = Some(60_000);
        store.insert_dictation(&timed).unwrap();
        let t = store.totals().unwrap();
        assert_eq!((t.total_words, t.timed_words, t.timed_duration_ms), (6, 2, 60_000));
    }

    #[test]
    fn dictionary_rules() {
        let (_dir, store) = temp_store();
        let e = |r: Result<DictEntry>| r.unwrap_err();

        assert_eq!(e(store.dictionary_save(None, "   ", None, Kind::Word, 1)), StoreError::EmptyPhrase);
        assert_eq!(e(store.dictionary_save(None, "sig", None, Kind::Snippet, 1)), StoreError::EmptyReplacement);
        assert_eq!(e(store.dictionary_save(None, "sig", Some("  "), Kind::Snippet, 1)), StoreError::EmptyReplacement);

        let word = store.dictionary_save(None, " Wispr Flow ", None, Kind::Word, 10).unwrap();
        assert_eq!(word.phrase, "Wispr Flow");
        assert_eq!((word.replacement.clone(), word.is_snippet, word.uses), (None, false, 0));
        assert_eq!(e(store.dictionary_save(None, "wispr flow", None, Kind::Word, 11)), StoreError::DuplicatePhrase);
        // a snippet may not reuse a dictionary phrase either: the formatter matches one phrase
        assert_eq!(
            e(store.dictionary_save(None, "WISPR FLOW", Some("x"), Kind::Snippet, 11)),
            StoreError::DuplicatePhrase
        );
        let accent = store.dictionary_save(None, "São Paulo", None, Kind::Word, 12).unwrap();
        assert_eq!(e(store.dictionary_save(None, "SÃO PAULO", None, Kind::Word, 13)), StoreError::DuplicatePhrase);

        // editing keeps uses and may change only the casing of its own phrase
        store.bump_uses(&[word.id.clone(), word.id.clone()]).unwrap();
        let edited = store.dictionary_save(Some(&word.id), "wispr flow", Some("Wispr Flow!"), Kind::Word, 99).unwrap();
        assert_eq!(edited.uses, 2);
        assert_eq!(edited.phrase, "wispr flow");
        assert_eq!(edited.replacement.as_deref(), Some("Wispr Flow!"));
        assert_eq!(edited.created_at, 10);
        assert_eq!(
            e(store.dictionary_save(Some(&word.id), "são paulo", None, Kind::Word, 99)),
            StoreError::DuplicatePhrase
        );
        assert_eq!(e(store.dictionary_save(Some("nope"), "novo", None, Kind::Word, 99)), StoreError::NotFound);

        store.dictionary_delete(&accent.id).unwrap();
        assert_eq!(store.dictionary_delete(&accent.id), Err(StoreError::NotFound));
        assert_eq!(store.dictionary_list(Kind::Word, None, Sort::Recent).unwrap().len(), 1);
    }

    #[test]
    fn dictionary_filter_sort() {
        let (_dir, store) = temp_store();
        store.dictionary_save(None, "btw", Some("by the way"), Kind::Word, 1).unwrap();
        store.dictionary_save(None, "Marina", None, Kind::Word, 2).unwrap();
        store.dictionary_save(None, "água", None, Kind::Word, 3).unwrap();
        store.dictionary_save(None, "my email address", Some("a@b.com"), Kind::Snippet, 4).unwrap();

        let phrases = |kind, q: Option<&str>, sort| -> Vec<String> {
            store.dictionary_list(kind, q, sort).unwrap().into_iter().map(|e| e.phrase).collect()
        };
        assert_eq!(phrases(Kind::Word, None, Sort::Recent), ["água", "Marina", "btw"]);
        assert_eq!(phrases(Kind::Word, None, Sort::Alpha), ["btw", "Marina", "água"]);
        assert_eq!(phrases(Kind::Snippet, None, Sort::Recent), ["my email address"]);
        assert_eq!(phrases(Kind::Word, Some("MARI"), Sort::Recent), ["Marina"]);
        assert_eq!(phrases(Kind::Word, Some("the WAY"), Sort::Recent), ["btw"], "matches the replacement too");
        assert_eq!(phrases(Kind::Word, Some("ÁGUA"), Sort::Recent), ["água"]);
        assert_eq!(phrases(Kind::Snippet, Some("b.com"), Sort::Alpha), ["my email address"]);
        assert_eq!(phrases(Kind::Word, Some("zzz"), Sort::Recent), Vec::<String>::new());
    }
}
