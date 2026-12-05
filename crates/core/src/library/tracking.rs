//! Tracker links (a library title ↔ a tracker's title) and the queue of read
//! chapters waiting to be synced to trackers.

use rusqlite::params;
use serde::Serialize;

use super::{Library, groups::main_of, now_ms};
use crate::{
    Result,
    source::{Chapter, ReadAction, ReadActionOutcome},
};

/// Give up on an action after this many failed syncs (several days, with
/// the backoff below).
const MAX_ATTEMPTS: i64 = 16;
/// Retry delays double from this, up to [`MAX_BACKOFF_MS`].
const FIRST_BACKOFF_MS: i64 = 60_000;
const MAX_BACKOFF_MS: i64 = 6 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackerLink {
    pub tracker_id: String,
    pub tracker_manga_id: String,
    /// The title on the tracker, when linked.
    pub title: String,
    pub linked_at: i64,
    /// Read chapters not synced yet.
    pub pending: u32,
    /// Why the last sync of this link failed, while it's still pending.
    pub last_error: Option<String>,
}

/// Drops queued actions for `tracker` titles no longer linked to anything.
fn drop_unlinked(db: &rusqlite::Connection, tracker: &str) -> Result<()> {
    db.execute(
        "DELETE FROM tracker_queue WHERE tracker_id = ?1 AND tracker_manga_id NOT IN
           (SELECT tracker_manga_id FROM tracker_links WHERE tracker_id = ?1)",
        params![tracker],
    )?;
    Ok(())
}

fn backoff(attempts: i64) -> i64 {
    let shift = attempts.clamp(0, 20) as u32;
    FIRST_BACKOFF_MS
        .saturating_mul(1 << shift)
        .min(MAX_BACKOFF_MS)
}

impl Library {
    pub fn link_tracker(
        &self,
        source: &str,
        manga: &str,
        tracker: &str,
        tracker_manga: &str,
        title: &str,
    ) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        // Links belong to the series (its main title), whichever source.
        let main = main_of(&tx, source, manga)?;
        let (source, manga) = (main.source_id.as_str(), main.manga_id.as_str());
        tx.execute(
            "INSERT INTO tracker_links (source_id, manga_id, tracker_id, tracker_manga_id, title, linked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT DO UPDATE SET tracker_manga_id = excluded.tracker_manga_id,
               title = excluded.title, linked_at = excluded.linked_at",
            params![source, manga, tracker, tracker_manga, title, now_ms()],
        )?;
        // Relinking to another title drops what was queued for the old one.
        drop_unlinked(&tx, tracker)?;
        tx.commit()?;
        Ok(())
    }

    pub fn unlink_tracker(&self, source: &str, manga: &str, tracker: &str) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let main = main_of(&tx, source, manga)?;
        tx.execute(
            "DELETE FROM tracker_links WHERE source_id = ?1 AND manga_id = ?2 AND tracker_id = ?3",
            params![main.source_id, main.manga_id, tracker],
        )?;
        drop_unlinked(&tx, tracker)?;
        tx.commit()?;
        Ok(())
    }

    pub fn tracker_links(&self, source: &str, manga: &str) -> Result<Vec<TrackerLink>> {
        let db = self.db();
        let main = main_of(&db, source, manga)?;
        let (source, manga) = (main.source_id.as_str(), main.manga_id.as_str());
        let mut stmt = db.prepare_cached(
            "SELECT l.tracker_id, l.tracker_manga_id, l.title, l.linked_at,
               (SELECT count(*) FROM tracker_queue q WHERE q.tracker_id = l.tracker_id
                  AND q.tracker_manga_id = l.tracker_manga_id),
               (SELECT q.last_error FROM tracker_queue q WHERE q.tracker_id = l.tracker_id
                  AND q.tracker_manga_id = l.tracker_manga_id
                  AND q.last_error IS NOT NULL ORDER BY q.attempts DESC LIMIT 1)
             FROM tracker_links l WHERE l.source_id = ?1 AND l.manga_id = ?2
             ORDER BY l.tracker_id",
        )?;
        let rows = stmt.query_map(params![source, manga], |r| {
            Ok(TrackerLink {
                tracker_id: r.get(0)?,
                tracker_manga_id: r.get(1)?,
                title: r.get(2)?,
                linked_at: r.get(3)?,
                pending: r.get(4)?,
                last_error: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Queues "read" for every tracker the title is linked to. Of `chapters`,
    /// only the furthest in reading order is queued: trackers keep one
    /// "chapters read" count, so marking 50 chapters read is one update.
    /// Chapters must be in the stored list (for their numbers). Returns how
    /// many actions were queued.
    pub fn queue_read(&self, source: &str, manga: &str, chapters: &[String]) -> Result<usize> {
        if chapters.is_empty() {
            return Ok(0);
        }
        let mut db = self.db();
        let tx = db.transaction()?;
        // The series' links; the chapter is from the source read.
        let main = main_of(&tx, source, manga)?;
        let links: Vec<(String, String)> = {
            let mut stmt = tx.prepare_cached(
                "SELECT tracker_id, tracker_manga_id FROM tracker_links
                 WHERE source_id = ?1 AND manga_id = ?2",
            )?;
            stmt.query_map(params![main.source_id, main.manga_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        if links.is_empty() {
            return Ok(0);
        }
        let mut furthest: Option<(i64, String)> = None;
        {
            let mut stmt = tx.prepare_cached(
                "SELECT position, data FROM chapters
                 WHERE source_id = ?1 AND manga_id = ?2 AND chapter_id = ?3",
            )?;
            for id in chapters {
                let mut rows = stmt.query(params![source, manga, id])?;
                if let Some(row) = rows.next()? {
                    let position: i64 = row.get(0)?;
                    if furthest.as_ref().is_none_or(|(p, _)| position > *p) {
                        furthest = Some((position, row.get(1)?));
                    }
                }
            }
        }
        let Some((_, data)) = furthest else {
            tracing::warn!(
                source,
                manga,
                "not queueing for trackers: chapters aren't stored"
            );
            return Ok(0);
        };
        let chapter: Chapter = serde_json::from_str(&data)?;
        let now = now_ms();
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO tracker_queue (tracker_id, tracker_manga_id, source_id, manga_id, chapter_id,
                   chapter_number, volume_number, read_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT DO UPDATE SET read_at = excluded.read_at, attempts = 0,
                   next_attempt = 0, last_error = NULL",
            )?;
            for (tracker, tracker_manga) in &links {
                insert.execute(params![
                    tracker,
                    tracker_manga,
                    source,
                    manga,
                    chapter.id,
                    chapter.number,
                    chapter.volume,
                    now
                ])?;
            }
        }
        tx.commit()?;
        Ok(links.len())
    }

    /// Queued actions that are due, grouped by tracker.
    pub fn due_read_actions(&self, now: i64) -> Result<Vec<(String, Vec<ReadAction>)>> {
        let db = self.db();
        let mut stmt = db.prepare_cached(
            "SELECT tracker_id, id, tracker_manga_id, source_id, manga_id, chapter_id,
               chapter_number, volume_number, read_at
             FROM tracker_queue WHERE next_attempt <= ?1
             ORDER BY tracker_id, read_at, id",
        )?;
        let rows = stmt.query_map(params![now], |r| {
            Ok((
                r.get::<_, String>(0)?,
                ReadAction {
                    id: r.get(1)?,
                    tracker_manga_id: r.get(2)?,
                    source_id: r.get(3)?,
                    source_manga_id: r.get(4)?,
                    source_chapter_id: r.get(5)?,
                    chapter_number: r.get(6)?,
                    volume_number: r.get(7)?,
                    read_at: r.get(8)?,
                },
            ))
        })?;
        let mut out: Vec<(String, Vec<ReadAction>)> = Vec::new();
        for row in rows {
            let (tracker, action) = row?;
            match out.last_mut() {
                Some((t, list)) if *t == tracker => list.push(action),
                _ => out.push((tracker, vec![action])),
            }
        }
        Ok(out)
    }

    /// When the next queued action is due, if any.
    pub fn next_read_action_at(&self) -> Result<Option<i64>> {
        Ok(self
            .db()
            .query_row("SELECT min(next_attempt) FROM tracker_queue", [], |r| {
                r.get(0)
            })?)
    }

    /// Records a sync of `attempted`. Discarded actions are done; the rest
    /// (retried, or left alone by the tracker) wait and try again, until
    /// they've failed [`MAX_ATTEMPTS`] times. `error` is why the whole sync
    /// failed, if it did.
    pub fn finish_read_actions(
        &self,
        attempted: &[i64],
        outcome: &ReadActionOutcome,
        error: Option<&str>,
    ) -> Result<()> {
        let now = now_ms();
        let mut db = self.db();
        let tx = db.transaction()?;
        {
            let mut delete = tx.prepare_cached("DELETE FROM tracker_queue WHERE id = ?1")?;
            let mut retry = tx.prepare_cached(
                "UPDATE tracker_queue SET attempts = attempts + 1, next_attempt = ?2 + ?3,
                   last_error = coalesce(?4, last_error)
                 WHERE id = ?1 RETURNING attempts",
            )?;
            for id in attempted {
                if outcome.discarded.contains(id) {
                    delete.execute(params![id])?;
                    continue;
                }
                let attempts_before: i64 = tx
                    .query_row(
                        "SELECT attempts FROM tracker_queue WHERE id = ?1",
                        params![id],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                let message = error.map(str::to_owned).or_else(|| {
                    (!outcome.retried.contains(id))
                        .then(|| "the tracker didn't sync this chapter".to_owned())
                });
                let attempts: Option<i64> = retry
                    .query_row(params![id, now, backoff(attempts_before), message], |r| {
                        r.get(0)
                    })
                    .ok();
                if attempts.is_some_and(|a| a >= MAX_ATTEMPTS) {
                    tracing::warn!(
                        id,
                        "giving up on a tracker sync after {MAX_ATTEMPTS} attempts"
                    );
                    delete.execute(params![id])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
}
