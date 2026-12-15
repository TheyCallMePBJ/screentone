//! Downloaded chapters and the queue of ones waiting to be downloaded.
//!
//! A chapter's pages go in a folder of their own, `<source>/<title>/<chapter>`
//! under the downloads folder, named so people can find them (and made safe
//! for Windows). The folder is picked when the chapter is queued and stored
//! relative to the downloads folder, so moving that folder moves everything.
//! The files themselves are handled by [`crate::downloads`].

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{Library, now_ms};
use crate::{Result, downloads::safe_name, source::Chapter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadState {
    /// Waiting (or being downloaded right now).
    Queued,
    /// Stopped on an error; retrying queues it again.
    Failed,
    Done,
}

impl DownloadState {
    fn parse(s: &str) -> Self {
        match s {
            "done" => Self::Done,
            "failed" => Self::Failed,
            _ => Self::Queued,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Download {
    pub source_id: String,
    pub manga_id: String,
    pub chapter_id: String,
    /// The chapter's folder, relative to the downloads folder (`/`-separated).
    pub dir: String,
    pub state: DownloadState,
    /// The chapter's page count, once known.
    pub pages: u32,
    /// Pages on disk so far.
    pub saved: u32,
    /// Size on disk, once done.
    pub bytes: u64,
    pub error: Option<String>,
    /// It failed on a Cloudflare check (passing it and retrying may help).
    pub cloudflare: bool,
    pub queued_at: i64,
    pub done_at: Option<i64>,
}

/// A queued or failed download, with what a list of them shows.
#[derive(Debug, Clone, Serialize)]
pub struct QueuedDownload {
    #[serde(flatten)]
    pub download: Download,
    pub title: String,
    pub chapter: Chapter,
}

const COLUMNS: &str = "source_id, manga_id, chapter_id, dir, state, pages, saved, bytes, error,
    cloudflare, queued_at, done_at";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Download> {
    Ok(Download {
        source_id: r.get(0)?,
        manga_id: r.get(1)?,
        chapter_id: r.get(2)?,
        dir: r.get(3)?,
        state: DownloadState::parse(&r.get::<_, String>(4)?),
        pages: r.get(5)?,
        saved: r.get(6)?,
        bytes: r.get::<_, i64>(7)?.max(0) as u64,
        error: r.get(8)?,
        cloudflare: r.get(9)?,
        queued_at: r.get(10)?,
        done_at: r.get(11)?,
    })
}

/// How a chapter's folder is named: like the chapter list shows it, without
/// the characters file names can't have.
fn chapter_folder(c: &Chapter) -> String {
    let name = c.name.trim();
    let num = (c.number.is_finite() && c.number >= 0.0).then(|| format!("Chapter {}", c.number));
    let vol = c.volume.map(|v| format!("Vol. {v} ")).unwrap_or_default();
    let label = match (name, num) {
        ("", Some(num)) => format!("{vol}{num}"),
        ("", None) => format!("{vol}Chapter"),
        (name, Some(num)) if !name.to_lowercase().contains(&c.number.to_string()) => {
            format!("{vol}{num} - {name}")
        }
        (name, _) => format!("{vol}{name}"),
    };
    safe_name(&label)
}

/// A folder no other download uses (case aside, as on Windows): `base`, or
/// `base (2)`, `base (3)`, ….
fn free_dir(db: &Connection, base: &str) -> Result<String> {
    let mut stmt = db.prepare_cached("SELECT 1 FROM downloads WHERE dir = ?1 COLLATE NOCASE")?;
    let mut dir = base.to_owned();
    let mut n = 1;
    while stmt.exists([&dir])? {
        n += 1;
        dir = format!("{base} ({n})");
    }
    Ok(dir)
}

impl Library {
    /// Queues chapters of a title for download, in reading order. Chapters
    /// already downloaded or queued are left alone; failed ones are queued
    /// again. Only chapters in the stored chapter list can be queued.
    /// Returns how many were queued.
    pub fn queue_downloads(&self, source: &str, manga: &str, chapters: &[String]) -> Result<usize> {
        let wanted: std::collections::HashSet<&str> = chapters.iter().map(String::as_str).collect();
        let mut db = self.db();
        let tx = db.transaction()?;
        let title: String = tx
            .query_row(
                "SELECT title FROM manga WHERE source_id = ?1 AND manga_id = ?2",
                params![source, manga],
                |r| r.get(0),
            )
            .optional()?
            .filter(|t: &String| !t.trim().is_empty())
            .unwrap_or_else(|| manga.to_owned());
        let list: Vec<Chapter> = {
            let mut stmt = tx.prepare_cached(
                "SELECT data FROM chapters WHERE source_id = ?1 AND manga_id = ?2 ORDER BY position",
            )?;
            let rows = stmt.query_map(params![source, manga], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for json in rows {
                let c: Chapter = serde_json::from_str(&json?)?;
                if wanted.contains(c.id.as_str()) {
                    out.push(c);
                }
            }
            out
        };
        let now = now_ms();
        let mut queued = 0;
        for c in &list {
            let state: Option<String> = tx
                .query_row(
                    "SELECT state FROM downloads
                     WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3",
                    params![source, manga, c.id],
                    |r| r.get(0),
                )
                .optional()?;
            match state.as_deref().map(DownloadState::parse) {
                Some(DownloadState::Queued | DownloadState::Done) => continue,
                Some(DownloadState::Failed) => {
                    tx.execute(
                        "UPDATE downloads SET state = 'queued', error = NULL, cloudflare = 0,
                           queued_at = ?4
                         WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3",
                        params![source, manga, c.id, now],
                    )?;
                }
                None => {
                    let base = format!(
                        "{}/{}/{}",
                        safe_name(source),
                        safe_name(&title),
                        chapter_folder(c)
                    );
                    let dir = free_dir(&tx, &base)?;
                    tx.execute(
                        "INSERT INTO downloads (source_id, manga_id, chapter_id, dir, state, queued_at)
                         VALUES (?1, ?2, ?3, ?4, 'queued', ?5)",
                        params![source, manga, c.id, dir, now],
                    )?;
                }
            }
            queued += 1;
        }
        tx.commit()?;
        Ok(queued)
    }

    /// Queues every failed download again. Returns how many.
    pub fn retry_failed_downloads(&self) -> Result<usize> {
        Ok(self.db().execute(
            "UPDATE downloads SET state = 'queued', error = NULL, cloudflare = 0 WHERE state = 'failed'",
            [],
        )?)
    }

    /// The sources with chapters waiting.
    pub fn download_sources(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(
            "SELECT DISTINCT source_id FROM downloads WHERE state = 'queued' ORDER BY source_id",
        )?;
        let ids = stmt.query_map([], |r| r.get(0))?;
        Ok(ids.collect::<rusqlite::Result<_>>()?)
    }

    /// The next chapter to download from `source` (first queued, first).
    pub fn next_download(&self, source: &str) -> Result<Option<Download>> {
        let db = self.db();
        let sql = format!(
            "SELECT {COLUMNS} FROM downloads WHERE state = 'queued' AND source_id = ?1
             ORDER BY queued_at, rowid LIMIT 1"
        );
        Ok(db.query_row(&sql, [source], row).optional()?)
    }

    pub fn download(&self, source: &str, manga: &str, chapter: &str) -> Result<Option<Download>> {
        let db = self.db();
        let sql = format!(
            "SELECT {COLUMNS} FROM downloads
             WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3"
        );
        Ok(db
            .query_row(&sql, params![source, manga, chapter], row)
            .optional()?)
    }

    /// A title's downloads, in any state.
    pub fn downloads_of(&self, source: &str, manga: &str) -> Result<Vec<Download>> {
        let db = self.db();
        let sql = format!(
            "SELECT {COLUMNS} FROM downloads WHERE source_id = ?1 AND manga_id = ?2
             ORDER BY queued_at, rowid"
        );
        let mut stmt = db.prepare_cached(&sql)?;
        let rows = stmt.query_map(params![source, manga], row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Every download's folder (for moving them all, or measuring them).
    pub fn download_dirs(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut stmt = db.prepare_cached("SELECT dir FROM downloads")?;
        let dirs = stmt.query_map([], |r| r.get(0))?;
        Ok(dirs.collect::<rusqlite::Result<_>>()?)
    }

    /// Queued and failed downloads, in queue order.
    pub fn download_queue(&self) -> Result<Vec<QueuedDownload>> {
        let db = self.db();
        let sql = format!(
            "SELECT {}, coalesce(nullif(m.title, ''), d.manga_id), c.data
             FROM downloads d
             LEFT JOIN manga m ON m.source_id = d.source_id AND m.manga_id = d.manga_id
             LEFT JOIN chapters c ON c.source_id = d.source_id AND c.manga_id = d.manga_id
               AND c.chapter_id = d.chapter_id
             WHERE d.state <> 'done'
             ORDER BY d.queued_at, d.rowid",
            COLUMNS
                .split(',')
                .map(|c| format!("d.{}", c.trim()))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let mut stmt = db.prepare_cached(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((
                row(r)?,
                r.get::<_, String>(12)?,
                r.get::<_, Option<String>>(13)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (download, title, data) = r?;
            let chapter = match data {
                Some(json) => serde_json::from_str(&json)?,
                // The source stopped listing it.
                None => Chapter {
                    id: download.chapter_id.clone(),
                    name: String::new(),
                    number: -1.0,
                    volume: None,
                    group: None,
                    language: None,
                    published: None,
                    sorting_index: None,
                },
            };
            out.push(QueuedDownload {
                download,
                title,
                chapter,
            });
        }
        Ok(out)
    }

    /// Notes a queued download's page count and how many pages are saved.
    /// Returns false if it's no longer queued (cancelled meanwhile).
    pub fn download_progress(
        &self,
        source: &str,
        manga: &str,
        chapter: &str,
        saved: u32,
        pages: u32,
    ) -> Result<bool> {
        Ok(self.db().execute(
            "UPDATE downloads SET saved = ?4, pages = ?5
             WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3 AND state = 'queued'",
            params![source, manga, chapter, saved, pages],
        )? > 0)
    }

    /// Marks a queued download done. Returns false if it was cancelled
    /// meanwhile (its files are then the caller's to remove).
    pub fn finish_download(
        &self,
        source: &str,
        manga: &str,
        chapter: &str,
        pages: u32,
        bytes: u64,
    ) -> Result<bool> {
        Ok(self.db().execute(
            "UPDATE downloads SET state = 'done', pages = ?4, saved = ?4, bytes = ?5,
               error = NULL, cloudflare = 0, done_at = ?6
             WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3 AND state = 'queued'",
            params![source, manga, chapter, pages, bytes as i64, now_ms()],
        )? > 0)
    }

    /// Marks a queued download failed (it stays in the queue until retried or
    /// removed).
    pub fn fail_download(
        &self,
        source: &str,
        manga: &str,
        chapter: &str,
        error: &str,
        cloudflare: bool,
    ) -> Result<()> {
        self.db().execute(
            "UPDATE downloads SET state = 'failed', error = ?4, cloudflare = ?5
             WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3 AND state = 'queued'",
            params![source, manga, chapter, error, cloudflare],
        )?;
        Ok(())
    }

    /// Forgets downloads of a title (`chapters`, or all of them), in any
    /// state. Returns their folders, for the caller to delete.
    pub fn remove_downloads(
        &self,
        source: &str,
        manga: &str,
        chapters: Option<&[String]>,
    ) -> Result<Vec<String>> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let mut dirs = Vec::new();
        {
            let mut select = tx.prepare_cached(
                "SELECT chapter_id, dir FROM downloads WHERE source_id = ?1 AND manga_id = ?2",
            )?;
            let mut delete = tx.prepare_cached(
                "DELETE FROM downloads WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3",
            )?;
            let rows: Vec<(String, String)> = select
                .query_map(params![source, manga], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (id, dir) in rows {
                if chapters.is_none_or(|c| c.contains(&id)) {
                    delete.execute(params![source, manga, id])?;
                    dirs.push(dir);
                }
            }
        }
        tx.commit()?;
        Ok(dirs)
    }
}
