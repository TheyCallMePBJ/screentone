//! The local library: saved titles, their chapter lists, read progress, new
//! chapters found by update checks, and extension state (Paperback's state
//! manager, with keychain values encrypted).
//!
//! One SQLite database. Every method is a few quick queries, so callers on
//! async tasks call them directly.

mod categories;
mod downloads;
mod groups;
mod schema;
mod secret;
mod tracking;

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

pub use categories::Category;
pub use downloads::{Download, DownloadState, QueuedDownload};
pub use groups::SourceRef;
pub use secret::{KeyLocation, KeySource};
pub use tracking::TrackerLink;

use crate::{
    Result,
    source::{Chapter, Manga},
    state::{Scope, StateStore},
};

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChapterProgress {
    pub chapter_id: String,
    /// Last page shown (0-based).
    pub page: u32,
    /// Page count when last read (0 if unknown).
    pub pages: u32,
    pub read: bool,
    /// An already-read chapter that's being read again and isn't finished
    /// yet; it opens where it was left, and the title continues from it.
    pub rereading: bool,
    pub updated_at: i64,
}

/// Where to pick up a title.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Resume {
    pub chapter: Chapter,
    pub page: u32,
    pub pages: u32,
    /// False when nothing of the title has been read yet.
    pub started: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibraryEntry {
    pub source_id: String,
    pub manga_id: String,
    pub title: String,
    pub cover: String,
    pub in_library: bool,
    pub added_at: Option<i64>,
    pub last_read_at: Option<i64>,
    pub last_checked_at: Option<i64>,
    /// Why the last update check of this title failed.
    pub check_error: Option<String>,
    /// When the newest chapter came out (ms), for sorting: the source's date,
    /// or when screentone first saw the chapter if that's earlier or missing.
    pub last_update_at: Option<i64>,
    /// `last_update_at` of the series' main title alone (the same as
    /// `last_update_at` for a title read from one source), for sorting by
    /// the main source only.
    pub main_update_at: Option<i64>,
    pub chapters: u32,
    pub unread: u32,
    /// Unread chapters found by update checks.
    pub new: u32,
    /// `None` when every chapter is read (or none are known).
    pub resume: Option<Resume>,
    /// The sources this title is read from (see [`Library::add_source`]),
    /// the main title first; just this title when there's one.
    pub sources: Vec<SourceRef>,
    /// Which of `sources` the counts and `resume` are for: the one read
    /// from last.
    pub reading: SourceRef,
    /// The categories the series is in (ids, in category order).
    pub categories: Vec<i64>,
}

/// A chapter an update check found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UpdateEntry {
    pub source_id: String,
    pub manga_id: String,
    pub title: String,
    pub cover: String,
    pub chapter: Chapter,
    pub found_at: i64,
    pub read: bool,
}

pub struct Library {
    conn: Mutex<Connection>,
    cipher: secret::Cipher,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library")
            .field("cipher", &self.cipher)
            .finish_non_exhaustive()
    }
}

impl Library {
    /// Opens (creating or migrating) the database at `path`.
    pub fn open(path: &Path, key: &KeySource) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        // WAL lets the CLI read while the app writes.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Self::with_connection(conn, key)
    }

    /// A throwaway in-memory library (tests, replayed CLI sessions).
    pub fn in_memory() -> Result<Self> {
        Self::with_connection(Connection::open_in_memory()?, &KeySource::Ephemeral)
    }

    fn with_connection(mut conn: Connection, key: &KeySource) -> Result<Self> {
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        schema::migrate(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            cipher: secret::Cipher::open(key)?,
        })
    }

    /// Where the keychain encryption key is kept.
    pub fn key_location(&self) -> KeyLocation {
        self.cipher.location()
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A small app setting (JSON text), e.g. when updates were last checked.
    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row("SELECT value FROM app_meta WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    // ---- per-title settings ---------------------------------------------------

    /// The settings changed for a title (a JSON object the app defines), if any.
    pub fn manga_settings(&self, source: &str, manga: &str) -> Result<Option<serde_json::Value>> {
        let db = self.db();
        let main = groups::main_of(&db, source, manga)?;
        let data: Option<String> = db
            .query_row(
                "SELECT data FROM manga_settings WHERE source_id = ?1 AND manga_id = ?2",
                params![main.source_id, main.manga_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data.map(|d| serde_json::from_str(&d)).transpose()?)
    }

    /// Stores a title's settings; `None` or an empty object forgets them
    /// (the title follows the defaults again).
    pub fn set_manga_settings(
        &self,
        source: &str,
        manga: &str,
        settings: Option<&serde_json::Value>,
    ) -> Result<()> {
        let db = self.db();
        let main = groups::main_of(&db, source, manga)?;
        let (source, manga) = (main.source_id.as_str(), main.manga_id.as_str());
        match settings.filter(|v| v.as_object().is_none_or(|o| !o.is_empty())) {
            Some(v) => db.execute(
                "INSERT INTO manga_settings (source_id, manga_id, data) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET data = excluded.data",
                params![source, manga, v.to_string()],
            )?,
            None => db.execute(
                "DELETE FROM manga_settings WHERE source_id = ?1 AND manga_id = ?2",
                params![source, manga],
            )?,
        };
        Ok(())
    }

    // ---- titles ----------------------------------------------------------------

    /// Records a title (or refreshes its title and cover). Returns true if it
    /// wasn't known before.
    pub fn remember(&self, source: &str, manga: &str, title: &str, cover: &str) -> Result<bool> {
        let db = self.db();
        let inserted = db.execute(
            "INSERT INTO manga (source_id, manga_id, title, cover) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO NOTHING",
            params![source, manga, title, cover],
        )?;
        if inserted == 0 {
            db.execute(
                "UPDATE manga SET
                   title = CASE WHEN ?3 <> '' THEN ?3 ELSE title END,
                   cover = CASE WHEN ?4 <> '' THEN ?4 ELSE cover END
                 WHERE source_id = ?1 AND manga_id = ?2",
                params![source, manga, title, cover],
            )?;
        }
        Ok(inserted > 0)
    }

    /// Keeps a known title's details (from the source), for showing them
    /// when the source can't be reached. Its title and cover follow them, so
    /// a cover the site moved (or a title it renamed) is put right. Titles
    /// the library doesn't know aren't stored.
    pub fn save_details(&self, source: &str, manga: &str, details: &Manga) -> Result<()> {
        let title = details.titles.first().map(|t| t.trim()).unwrap_or("");
        self.db().execute(
            "UPDATE manga SET details = ?3,
               title = CASE WHEN ?4 <> '' THEN ?4 ELSE title END,
               cover = CASE WHEN ?5 <> '' THEN ?5 ELSE cover END
             WHERE source_id = ?1 AND manga_id = ?2",
            params![
                source,
                manga,
                serde_json::to_string(details)?,
                title,
                details.image.trim()
            ],
        )?;
        Ok(())
    }

    /// The details [`save_details`](Self::save_details) kept.
    pub fn saved_details(&self, source: &str, manga: &str) -> Result<Option<Manga>> {
        let json: Option<String> = self
            .db()
            .query_row(
                "SELECT details FROM manga WHERE source_id = ?1 AND manga_id = ?2",
                params![source, manga],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    pub fn knows(&self, source: &str, manga: &str) -> Result<bool> {
        Ok(self
            .db()
            .query_row(
                "SELECT 1 FROM manga WHERE source_id = ?1 AND manga_id = ?2",
                params![source, manga],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Adds a known title to the library or takes it out. Its chapters and
    /// progress are kept either way.
    /// (For a title read from several sources, this is about its main title.)
    pub fn set_in_library(&self, source: &str, manga: &str, in_library: bool) -> Result<()> {
        let db = self.db();
        let main = groups::main_of(&db, source, manga)?;
        db.execute(
            "UPDATE manga SET in_library = ?3,
               added_at = CASE WHEN ?3 THEN coalesce(added_at, ?4) ELSE NULL END
             WHERE source_id = ?1 AND manga_id = ?2",
            params![main.source_id, main.manga_id, in_library, now_ms()],
        )?;
        Ok(())
    }

    /// One title as stored: its own chapters and progress, with the library
    /// state and sources of its group.
    pub fn entry(&self, source: &str, manga: &str) -> Result<Option<LibraryEntry>> {
        let db = self.db();
        let Some(mut e) = one_entry(&db, source, manga)? else {
            return Ok(None);
        };
        let main = groups::main_of(&db, source, manga)?;
        if !main.is_title(source, manga)
            && let Some(m) = one_entry(&db, &main.source_id, &main.manga_id)?
        {
            e.in_library = m.in_library;
            e.added_at = m.added_at;
            e.main_update_at = m.last_update_at;
        }
        e.sources = groups::members(&db, source, manga)?;
        e.reading = groups::reading_member(&db, &e.sources)?;
        e.categories = categories::of(&db, source, manga)?;
        Ok(Some(e))
    }

    /// Titles in the library (one entry per series, however many sources).
    pub fn library(&self) -> Result<Vec<LibraryEntry>> {
        let db = self.db();
        let mut entries = query_entries(&db, "m.in_library = 1", [])?;
        for e in &mut entries {
            group_up(&db, e)?;
            e.categories = categories::of(&db, &e.source_id, &e.manga_id)?;
        }
        Ok(entries)
    }

    /// Recently read titles, library or not, newest first, leaving out the
    /// ones that are caught up (a new chapter or a re-read brings them back).
    pub fn history(&self, limit: u32) -> Result<Vec<LibraryEntry>> {
        let db = self.db();
        // Titles read from several sources show once, as their main title.
        let mut seen = std::collections::HashSet::new();
        let mut entries = Vec::new();
        let mut offset = 0;
        while entries.len() < limit as usize {
            let read = query_entries(
                &db,
                "m.last_read_at IS NOT NULL ORDER BY m.last_read_at DESC LIMIT ?1 OFFSET ?2",
                params![limit, offset],
            )?;
            let done = read.len() < limit as usize;
            offset += limit;
            for e in read {
                let main = groups::main_of(&db, &e.source_id, &e.manga_id)?;
                if !seen.insert(main.clone()) {
                    continue;
                }
                let mut m = if main.is_title(&e.source_id, &e.manga_id) {
                    e
                } else {
                    match one_entry(&db, &main.source_id, &main.manga_id)? {
                        Some(m) => m,
                        None => continue,
                    }
                };
                group_up(&db, &mut m)?;
                let caught_up = m.chapters > 0 && m.resume.is_none();
                if !caught_up && entries.len() < limit as usize {
                    entries.push(m);
                }
            }
            if done {
                break;
            }
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.last_read_at));
        Ok(entries)
    }

    /// Titles an update check looks at: the library, and the other sources
    /// of titles read from several.
    pub fn check_targets(&self) -> Result<Vec<LibraryEntry>> {
        query_entries(
            &self.db(),
            "m.in_library = 1 OR EXISTS (SELECT 1 FROM manga_groups g
               JOIN manga mm ON mm.source_id = g.main_source AND mm.manga_id = g.main_manga
               WHERE g.source_id = m.source_id AND g.manga_id = m.manga_id AND mm.in_library = 1)",
            [],
        )
    }

    /// Notes the result of an update check of a title.
    pub fn record_check(&self, source: &str, manga: &str, error: Option<&str>) -> Result<()> {
        self.db().execute(
            "UPDATE manga SET last_checked_at = ?3, last_check_error = ?4
             WHERE source_id = ?1 AND manga_id = ?2",
            params![source, manga, now_ms(), error],
        )?;
        Ok(())
    }

    // ---- chapters --------------------------------------------------------------

    /// The stored chapter list, in reading order.
    pub fn chapters(&self, source: &str, manga: &str) -> Result<Vec<Chapter>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(
            "SELECT data FROM chapters WHERE source_id = ?1 AND manga_id = ?2 ORDER BY position",
        )?;
        let rows = stmt.query_map(params![source, manga], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for json in rows {
            out.push(serde_json::from_str(&json?)?);
        }
        Ok(out)
    }

    /// Replaces a known title's chapter list with `chapters` (reading order).
    /// Returns the chapters that weren't there before. The first list stored
    /// for a title counts as known, not new.
    pub fn sync_chapters(
        &self,
        source: &str,
        manga: &str,
        chapters: &[Chapter],
    ) -> Result<Vec<Chapter>> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let known: std::collections::HashSet<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT chapter_id FROM chapters WHERE source_id = ?1 AND manga_id = ?2",
            )?;
            stmt.query_map(params![source, manga], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let first_sync = known.is_empty();
        // A chapter another source of the series already had isn't new.
        let elsewhere = groups::numbers_elsewhere(&tx, source, manga)?;
        let now = now_ms();
        let mut added = Vec::new();
        let mut seen = std::collections::HashSet::new();
        {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO chapters (source_id, manga_id, chapter_id, position, data, first_seen, is_new, published)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, CAST(strftime('%s', ?8) AS INTEGER) * 1000)
                 ON CONFLICT DO UPDATE SET position = excluded.position, data = excluded.data,
                   published = excluded.published",
            )?;
            for (position, c) in chapters.iter().enumerate() {
                // Some sources list a chapter twice; keep the first.
                if !seen.insert(c.id.as_str()) {
                    continue;
                }
                let is_new =
                    !first_sync && !known.contains(&c.id) && !elsewhere.contains(&c.number);
                if is_new {
                    added.push(c.clone());
                }
                upsert.execute(params![
                    source,
                    manga,
                    c.id,
                    position as i64,
                    serde_json::to_string(c)?,
                    now,
                    is_new,
                    c.published
                ])?;
            }
        }
        // Chapters the source no longer lists. Their progress stays, in case
        // they come back.
        if !chapters.is_empty() {
            let mut remove = tx.prepare_cached(
                "DELETE FROM chapters WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3",
            )?;
            for id in known.iter().filter(|id| !seen.contains(id.as_str())) {
                remove.execute(params![source, manga, id])?;
            }
        }
        // Chapters read on another source count as read here too.
        groups::share_all_read(&tx, source, manga)?;
        tx.commit()?;
        Ok(added)
    }

    // ---- progress --------------------------------------------------------------

    pub fn progress(&self, source: &str, manga: &str) -> Result<Vec<ChapterProgress>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(
            "SELECT chapter_id, page, pages, read, updated_at, rereading FROM progress
             WHERE source_id = ?1 AND manga_id = ?2",
        )?;
        let rows = stmt.query_map(params![source, manga], progress_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves the reading position in a chapter. Reaching the last page marks
    /// it read; going back to an earlier page doesn't unmark it. Returns true
    /// if this call marked the chapter read.
    ///
    /// `rereading` says the chapter was already read when the reader opened
    /// it. Until it's finished again, it's where the title continues from.
    pub fn save_progress(
        &self,
        source: &str,
        manga: &str,
        chapter: &str,
        page: u32,
        pages: u32,
        rereading: bool,
    ) -> Result<bool> {
        let finished = pages > 0 && page + 1 >= pages;
        let now = now_ms();
        let mut db = self.db();
        let tx = db.transaction()?;
        let was_read: bool = tx
            .query_row(
                "SELECT read FROM progress WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3",
                params![source, manga, chapter],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        tx.execute(
            "INSERT INTO progress (source_id, manga_id, chapter_id, page, pages, read, updated_at, rereading)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
             ON CONFLICT DO UPDATE SET page = excluded.page, pages = excluded.pages,
               read = read OR excluded.read, updated_at = excluded.updated_at,
               rereading = ?8 AND read",
            params![source, manga, chapter, page, pages, finished, now, rereading && !finished],
        )?;
        tx.execute(
            "UPDATE manga SET last_read_at = ?3 WHERE source_id = ?1 AND manga_id = ?2",
            params![source, manga, now],
        )?;
        if finished && !was_read {
            groups::share_read(&tx, source, manga, &[chapter.to_owned()], true)?;
        }
        tx.commit()?;
        Ok(finished && !was_read)
    }

    /// Marks chapters read or unread. Unread chapters start over at the
    /// first page. Marking isn't reading: it doesn't change which chapter
    /// was read last (new rows get time 0), so "continue" still follows
    /// actual reading.
    pub fn set_read(
        &self,
        source: &str,
        manga: &str,
        chapters: &[String],
        read: bool,
    ) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO progress (source_id, manga_id, chapter_id, page, pages, read, updated_at)
                 VALUES (?1, ?2, ?3, 0, 0, ?4, 0)
                 ON CONFLICT DO UPDATE SET read = excluded.read, rereading = 0,
                   page = CASE WHEN excluded.read THEN page ELSE 0 END",
            )?;
            for id in chapters {
                stmt.execute(params![source, manga, id, read])?;
            }
        }
        groups::share_read(&tx, source, manga, chapters, read)?;
        tx.commit()?;
        Ok(())
    }

    /// Chapters found by update checks for titles in the library, newest
    /// first.
    pub fn updates(&self, limit: u32) -> Result<Vec<UpdateEntry>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(
            "SELECT c.source_id, c.manga_id, m.title, m.cover, c.data, c.first_seen, coalesce(p.read, 0)
             FROM chapters c
             LEFT JOIN manga_groups g ON g.source_id = c.source_id AND g.manga_id = c.manga_id
             JOIN manga m ON m.source_id = coalesce(g.main_source, c.source_id)
               AND m.manga_id = coalesce(g.main_manga, c.manga_id)
             LEFT JOIN progress p ON p.source_id = c.source_id AND p.manga_id = c.manga_id
               AND p.chapter_id = c.chapter_id
             WHERE c.is_new = 1 AND m.in_library = 1
             ORDER BY c.first_seen DESC, c.position DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, bool>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (source_id, manga_id, title, cover, data, found_at, read) = row?;
            out.push(UpdateEntry {
                source_id,
                manga_id,
                title,
                cover,
                chapter: serde_json::from_str(&data)?,
                found_at,
                read,
            });
        }
        Ok(out)
    }
}

fn progress_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ChapterProgress> {
    Ok(ChapterProgress {
        chapter_id: r.get(0)?,
        page: r.get(1)?,
        pages: r.get(2)?,
        read: r.get(3)?,
        updated_at: r.get(4)?,
        rereading: r.get(5)?,
    })
}

fn query_entries(
    db: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<LibraryEntry>> {
    let sql = format!(
        "SELECT m.source_id, m.manga_id, m.title, m.cover, m.in_library, m.added_at, m.last_read_at,
           m.last_checked_at, m.last_check_error,
           (SELECT count(*) FROM chapters c WHERE c.source_id = m.source_id AND c.manga_id = m.manga_id),
           (SELECT count(*) FROM chapters c LEFT JOIN progress p
              ON p.source_id = c.source_id AND p.manga_id = c.manga_id AND p.chapter_id = c.chapter_id
            WHERE c.source_id = m.source_id AND c.manga_id = m.manga_id AND coalesce(p.read, 0) = 0),
           (SELECT count(*) FROM chapters c LEFT JOIN progress p
              ON p.source_id = c.source_id AND p.manga_id = c.manga_id AND p.chapter_id = c.chapter_id
            WHERE c.source_id = m.source_id AND c.manga_id = m.manga_id AND c.is_new = 1
              AND coalesce(p.read, 0) = 0),
           (SELECT max(min(coalesce(c.published, c.first_seen), c.first_seen)) FROM chapters c
            WHERE c.source_id = m.source_id AND c.manga_id = m.manga_id)
         FROM manga m WHERE {filter}"
    );
    let mut stmt = db.prepare_cached(&sql)?;
    let rows = stmt.query_map(args, |r| {
        Ok(LibraryEntry {
            source_id: r.get(0)?,
            manga_id: r.get(1)?,
            title: r.get(2)?,
            cover: r.get(3)?,
            in_library: r.get(4)?,
            added_at: r.get(5)?,
            last_read_at: r.get(6)?,
            last_checked_at: r.get(7)?,
            check_error: r.get(8)?,
            chapters: r.get(9)?,
            unread: r.get(10)?,
            new: r.get(11)?,
            last_update_at: r.get(12)?,
            main_update_at: r.get(12)?,
            resume: None,
            sources: Vec::new(),
            reading: SourceRef::new("", ""),
            categories: Vec::new(),
        })
    })?;
    let mut entries: Vec<LibraryEntry> = rows.collect::<rusqlite::Result<_>>()?;
    for e in &mut entries {
        e.resume = resume(db, &e.source_id, &e.manga_id)?;
        e.reading = SourceRef::new(&e.source_id, &e.manga_id);
        e.sources = vec![e.reading.clone()];
    }
    Ok(entries)
}

fn one_entry(db: &Connection, source: &str, manga: &str) -> Result<Option<LibraryEntry>> {
    Ok(query_entries(
        db,
        "m.source_id = ?1 AND m.manga_id = ?2",
        params![source, manga],
    )?
    .pop())
}

/// Turns a main title's entry into its series' entry: counts and "continue"
/// from the source read last, newest dates and update news from any.
fn group_up(db: &Connection, e: &mut LibraryEntry) -> Result<()> {
    let sources = groups::members(db, &e.source_id, &e.manga_id)?;
    if sources.len() < 2 {
        return Ok(());
    }
    let reading = groups::reading_member(db, &sources)?;
    let mut new = 0;
    for s in &sources {
        let Some(m) = one_entry(db, &s.source_id, &s.manga_id)? else {
            continue;
        };
        new += m.new;
        e.last_read_at = e.last_read_at.max(m.last_read_at);
        e.last_update_at = e.last_update_at.max(m.last_update_at);
        e.last_checked_at = e.last_checked_at.max(m.last_checked_at);
        if e.check_error.is_none() {
            e.check_error = m.check_error.clone();
        }
        if *s == reading {
            e.chapters = m.chapters;
            e.unread = m.unread;
            e.resume = m.resume;
        }
    }
    e.new = new;
    e.sources = sources;
    e.reading = reading;
    Ok(())
}

/// The chapter to continue with: the one read last if it's unfinished (or
/// being read again, partway through), else the first unread chapter after
/// it; the first chapter if nothing was read.
fn resume(db: &Connection, source: &str, manga: &str) -> Result<Option<Resume>> {
    let chapter_at = |sql: &str, position: i64| -> Result<Option<Chapter>> {
        let json: Option<String> = db
            .prepare_cached(sql)?
            .query_row(params![source, manga, position], |r| r.get(0))
            .optional()?;
        Ok(match json {
            Some(j) => Some(serde_json::from_str(&j)?),
            None => None,
        })
    };
    let last = db
        .prepare_cached(
            "SELECT p.page, p.pages, p.read AND NOT (p.rereading AND p.page > 0), c.position, c.data
             FROM progress p
             LEFT JOIN chapters c ON c.source_id = p.source_id AND c.manga_id = p.manga_id
               AND c.chapter_id = p.chapter_id
             WHERE p.source_id = ?1 AND p.manga_id = ?2
             ORDER BY p.updated_at DESC, c.position DESC LIMIT 1",
        )?
        .query_row(params![source, manga], |r| {
            Ok((
                r.get::<_, u32>(0)?,
                r.get::<_, u32>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .optional()?;
    let next_sql = "SELECT c.data FROM chapters c
                    LEFT JOIN progress p ON p.source_id = c.source_id AND p.manga_id = c.manga_id
                      AND p.chapter_id = c.chapter_id
                    WHERE c.source_id = ?1 AND c.manga_id = ?2 AND c.position > ?3
                      AND coalesce(p.read, 0) = 0
                    ORDER BY c.position LIMIT 1";
    Ok(match last {
        None => chapter_at(next_sql, -1)?.map(|chapter| Resume {
            chapter,
            page: 0,
            pages: 0,
            started: false,
        }),
        // The chapter isn't in the stored list (not fetched yet, or gone).
        Some((_, _, _, None, _)) | Some((_, _, _, _, None)) => None,
        Some((page, pages, read, Some(position), Some(data))) => {
            if read {
                chapter_at(next_sql, position)?.map(|chapter| Resume {
                    chapter,
                    page: 0,
                    pages: 0,
                    started: true,
                })
            } else {
                Some(Resume {
                    chapter: serde_json::from_str(&data)?,
                    page,
                    pages,
                    started: true,
                })
            }
        }
    })
}

// ---- extension state -----------------------------------------------------------------

impl Library {
    fn state_context(source: &str, key: &str) -> String {
        format!("{source}\u{0}{key}")
    }
}

impl StateStore for Library {
    fn get(&self, source_id: &str, scope: Scope, key: &str) -> Option<String> {
        let value: String = self
            .db()
            .query_row(
                "SELECT value FROM extension_state WHERE source_id = ?1 AND scope = ?2 AND key = ?3",
                params![source_id, scope_name(scope), key],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or_else(|e| {
                tracing::warn!(source = source_id, "failed to read extension state: {e}");
                None
            })?;
        match scope {
            Scope::State => Some(value),
            Scope::Keychain => {
                let plain = self
                    .cipher
                    .open_value(&Self::state_context(source_id, key), &value);
                if plain.is_none() {
                    tracing::warn!(
                        source = source_id,
                        key,
                        "can't decrypt a keychain value (was the keyring entry replaced?)"
                    );
                }
                plain
            }
        }
    }

    fn set(&self, source_id: &str, scope: Scope, key: &str, value_json: String) {
        let value = match scope {
            Scope::State => value_json,
            Scope::Keychain => self
                .cipher
                .seal(&Self::state_context(source_id, key), &value_json),
        };
        if let Err(e) = self.db().execute(
            "INSERT INTO extension_state (source_id, scope, key, value) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET value = excluded.value",
            params![source_id, scope_name(scope), key, value],
        ) {
            tracing::warn!(source = source_id, "failed to save extension state: {e}");
        }
    }

    fn delete(&self, source_id: &str, scope: Scope, key: &str) {
        if let Err(e) = self.db().execute(
            "DELETE FROM extension_state WHERE source_id = ?1 AND scope = ?2 AND key = ?3",
            params![source_id, scope_name(scope), key],
        ) {
            tracing::warn!(source = source_id, "failed to delete extension state: {e}");
        }
    }

    fn clear(&self, source_id: &str, scope: Scope) {
        if let Err(e) = self.db().execute(
            "DELETE FROM extension_state WHERE source_id = ?1 AND scope = ?2",
            params![source_id, scope_name(scope)],
        ) {
            tracing::warn!(source = source_id, "failed to clear extension state: {e}");
        }
    }
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::State => "state",
        Scope::Keychain => "keychain",
    }
}

impl Library {
    /// Copies state from an older JSON state file (see
    /// [`crate::state::MemoryStore`]) into the database, then renames the
    /// file so it's only imported once.
    pub fn import_state_file(&self, path: &Path) -> Result<usize> {
        if !path.exists() {
            return Ok(0);
        }
        let old = crate::state::MemoryStore::with_file(path)?;
        let mut count = 0;
        for (source, scope, key, value) in old.entries() {
            self.set(&source, scope, &key, value);
            count += 1;
        }
        std::fs::rename(path, path.with_extension("json.imported"))?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests;
