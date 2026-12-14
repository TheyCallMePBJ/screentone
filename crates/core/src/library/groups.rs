//! One series from several sources. A library entry is a "main" title; other
//! sources' copies of the same series can be attached to it. Read progress
//! is shared between them by chapter number, and tracker links and title
//! settings belong to the main title.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{Library, now_ms};
use crate::Result;

/// A title on one source.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct SourceRef {
    pub source_id: String,
    pub manga_id: String,
}

impl SourceRef {
    pub fn new(source: &str, manga: &str) -> Self {
        Self {
            source_id: source.to_owned(),
            manga_id: manga.to_owned(),
        }
    }

    /// Whether this is `source`/`manga`.
    pub fn is_title(&self, source: &str, manga: &str) -> bool {
        self.source_id == source && self.manga_id == manga
    }
}

/// The main title of the group `source`/`manga` is in (itself if none).
pub(super) fn main_of(db: &Connection, source: &str, manga: &str) -> Result<SourceRef> {
    Ok(db
        .prepare_cached(
            "SELECT main_source, main_manga FROM manga_groups WHERE source_id = ?1 AND manga_id = ?2",
        )?
        .query_row(params![source, manga], |r| {
            Ok(SourceRef {
                source_id: r.get(0)?,
                manga_id: r.get(1)?,
            })
        })
        .optional()?
        .unwrap_or_else(|| SourceRef::new(source, manga)))
}

/// Every title of the group, the main one first.
pub(super) fn members(db: &Connection, source: &str, manga: &str) -> Result<Vec<SourceRef>> {
    let main = main_of(db, source, manga)?;
    let mut stmt = db.prepare_cached(
        "SELECT source_id, manga_id FROM manga_groups WHERE main_source = ?1 AND main_manga = ?2
         ORDER BY added_at, source_id, manga_id",
    )?;
    let others = stmt
        .query_map(params![main.source_id, main.manga_id], |r| {
            Ok(SourceRef {
                source_id: r.get(0)?,
                manga_id: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = vec![main];
    out.extend(others);
    Ok(out)
}

/// The member read from most recently (reading, not marking read), or the
/// main title if none was.
pub(super) fn reading_member(db: &Connection, members: &[SourceRef]) -> Result<SourceRef> {
    let mut best = (0_i64, members[0].clone());
    if members.len() > 1 {
        let mut stmt = db.prepare_cached(
            "SELECT max(updated_at) FROM progress WHERE source_id = ?1 AND manga_id = ?2",
        )?;
        for m in members {
            let at: Option<i64> = stmt.query_row(params![m.source_id, m.manga_id], |r| r.get(0))?;
            if at.unwrap_or(0) > best.0 {
                best = (at.unwrap_or(0), m.clone());
            }
        }
    }
    Ok(best.1)
}

/// Only chapters whose number is unique in their title's list are matched
/// across sources: some sources number every chapter 0.
const UNIQUE_NUMBER: &str = "(SELECT count(*) FROM chapters d
     WHERE d.source_id = c.source_id AND d.manga_id = c.manga_id
       AND json_extract(d.data, '$.number') = json_extract(c.data, '$.number')) = 1";

/// Marks the chapters with the same numbers as `chapters` (ids in
/// `source`/`manga`) read or unread in the group's other titles.
pub(super) fn share_read(
    db: &Connection,
    source: &str,
    manga: &str,
    chapters: &[String],
    read: bool,
) -> Result<()> {
    let group = members(db, source, manga)?;
    if group.len() < 2 || chapters.is_empty() {
        return Ok(());
    }
    let mut numbers = Vec::new();
    {
        let mut stmt = db.prepare_cached(&format!(
            "SELECT json_extract(c.data, '$.number') FROM chapters c
             WHERE c.source_id = ?1 AND c.manga_id = ?2 AND c.chapter_id = ?3 AND {UNIQUE_NUMBER}"
        ))?;
        for id in chapters {
            if let Some(n) = stmt
                .query_row(params![source, manga, id], |r| r.get::<_, Option<f64>>(0))
                .optional()?
                .flatten()
            {
                numbers.push(n);
            }
        }
    }
    let mut mark = db.prepare_cached(&format!(
        "INSERT INTO progress (source_id, manga_id, chapter_id, page, pages, read, updated_at)
         SELECT c.source_id, c.manga_id, c.chapter_id, 0, 0, ?4, 0 FROM chapters c
         WHERE c.source_id = ?1 AND c.manga_id = ?2 AND json_extract(c.data, '$.number') = ?3
           AND {UNIQUE_NUMBER}
         ON CONFLICT DO UPDATE SET read = excluded.read,
           page = CASE WHEN excluded.read THEN page ELSE 0 END"
    ))?;
    for m in group.iter().filter(|m| !m.is_title(source, manga)) {
        for n in &numbers {
            mark.execute(params![m.source_id, m.manga_id, n, read])?;
        }
    }
    Ok(())
}

/// Brings every title of a group up to the chapters read in any of them.
pub(super) fn share_all_read(db: &Connection, source: &str, manga: &str) -> Result<()> {
    let group = members(db, source, manga)?;
    if group.len() < 2 {
        return Ok(());
    }
    for m in &group {
        let read: Vec<String> = db
            .prepare_cached(
                "SELECT chapter_id FROM progress WHERE source_id = ?1 AND manga_id = ?2 AND read = 1",
            )?
            .query_map(params![m.source_id, m.manga_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        share_read(db, &m.source_id, &m.manga_id, &read, true)?;
    }
    Ok(())
}

/// Chapter numbers the group's other titles already have (so a chapter one
/// source adds late isn't "new" again).
pub(super) fn numbers_elsewhere(db: &Connection, source: &str, manga: &str) -> Result<Vec<f64>> {
    let mut out = Vec::new();
    let mut stmt = db.prepare_cached(
        "SELECT json_extract(data, '$.number') FROM chapters WHERE source_id = ?1 AND manga_id = ?2",
    )?;
    for m in members(db, source, manga)?
        .iter()
        .filter(|m| !m.is_title(source, manga))
    {
        for n in stmt.query_map(params![m.source_id, m.manga_id], |r| {
            r.get::<_, Option<f64>>(0)
        })? {
            out.extend(n?);
        }
    }
    Ok(out)
}

/// Makes `new` the main title in place of `old` (the group's current main):
/// it takes over the library entry, tracker links and title settings.
fn move_main(db: &Connection, old: &SourceRef, new: &SourceRef) -> Result<()> {
    db.execute(
        "UPDATE manga_groups SET main_source = ?3, main_manga = ?4
         WHERE main_source = ?1 AND main_manga = ?2",
        params![old.source_id, old.manga_id, new.source_id, new.manga_id],
    )?;
    db.execute(
        "DELETE FROM manga_groups WHERE source_id = ?1 AND manga_id = ?2",
        params![new.source_id, new.manga_id],
    )?;
    db.execute(
        "INSERT INTO manga_groups (source_id, manga_id, main_source, main_manga, added_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            old.source_id,
            old.manga_id,
            new.source_id,
            new.manga_id,
            now_ms()
        ],
    )?;
    take_over(db, old, new)
}

/// Moves what belongs to a library entry from `from` to `to`, keeping what
/// `to` already has.
fn take_over(db: &Connection, from: &SourceRef, to: &SourceRef) -> Result<()> {
    let p = params![from.source_id, from.manga_id, to.source_id, to.manga_id];
    db.execute(
        "UPDATE manga SET
           in_library = max(in_library, (SELECT in_library FROM manga WHERE source_id = ?1 AND manga_id = ?2)),
           added_at = coalesce(added_at, (SELECT added_at FROM manga WHERE source_id = ?1 AND manga_id = ?2))
         WHERE source_id = ?3 AND manga_id = ?4",
        p,
    )?;
    db.execute(
        "UPDATE manga SET in_library = 0, added_at = NULL WHERE source_id = ?1 AND manga_id = ?2",
        params![from.source_id, from.manga_id],
    )?;
    for table in ["tracker_links", "manga_settings", "manga_categories"] {
        db.execute(
            &format!(
                "UPDATE OR IGNORE {table} SET source_id = ?3, manga_id = ?4
                 WHERE source_id = ?1 AND manga_id = ?2"
            ),
            p,
        )?;
        db.execute(
            &format!("DELETE FROM {table} WHERE source_id = ?1 AND manga_id = ?2"),
            params![from.source_id, from.manga_id],
        )?;
    }
    Ok(())
}

impl Library {
    /// The titles of the group `source`/`manga` is in, the main one first.
    pub fn sources(&self, source: &str, manga: &str) -> Result<Vec<SourceRef>> {
        members(&self.db(), source, manga)
    }

    /// The main title of the group `source`/`manga` is in.
    pub fn main_title(&self, source: &str, manga: &str) -> Result<SourceRef> {
        main_of(&self.db(), source, manga)
    }

    /// Attaches `other` (a known title) to the group of `source`/`manga`. If
    /// `other` had its own library entry or group, they join this one.
    pub fn add_source(
        &self,
        source: &str,
        manga: &str,
        other_source: &str,
        other_manga: &str,
    ) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let main = main_of(&tx, source, manga)?;
        let other_main = main_of(&tx, other_source, other_manga)?;
        if other_main == main {
            return Ok(());
        }
        let other = SourceRef::new(other_source, other_manga);
        if other_main == other {
            // Its own group (if any) joins this one.
            tx.execute(
                "UPDATE manga_groups SET main_source = ?3, main_manga = ?4
                 WHERE main_source = ?1 AND main_manga = ?2",
                params![
                    other.source_id,
                    other.manga_id,
                    main.source_id,
                    main.manga_id
                ],
            )?;
            take_over(&tx, &other, &main)?;
        }
        tx.execute(
            "INSERT INTO manga_groups (source_id, manga_id, main_source, main_manga, added_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT DO UPDATE SET main_source = excluded.main_source,
               main_manga = excluded.main_manga, added_at = excluded.added_at",
            params![
                other.source_id,
                other.manga_id,
                main.source_id,
                main.manga_id,
                now_ms()
            ],
        )?;
        share_all_read(&tx, &main.source_id, &main.manga_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Detaches a title from its group. Removing the main title makes the
    /// next one main. The title itself (and its progress) is kept.
    pub fn remove_source(&self, source: &str, manga: &str) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let group = members(&tx, source, manga)?;
        if group.len() < 2 {
            return Ok(());
        }
        if group[0].is_title(source, manga) {
            move_main(&tx, &group[0], &group[1])?;
        }
        tx.execute(
            "DELETE FROM manga_groups WHERE source_id = ?1 AND manga_id = ?2",
            params![source, manga],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Makes `source`/`manga` the main title of its group.
    pub fn set_main_source(&self, source: &str, manga: &str) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let main = main_of(&tx, source, manga)?;
        let new = SourceRef::new(source, manga);
        if main != new {
            move_main(&tx, &main, &new)?;
        }
        tx.commit()?;
        Ok(())
    }
}
