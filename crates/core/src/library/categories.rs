//! Categories: sections of the library the user makes ("Reading", "Plan to
//! read", …). A title can be in any number of them. Like tracker links and
//! title settings, they belong to a series' main title (see `groups`).

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{Library, groups};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
}

/// The categories a series is in (by its main title), in category order.
pub(super) fn of(db: &Connection, source: &str, manga: &str) -> Result<Vec<i64>> {
    let main = groups::main_of(db, source, manga)?;
    let mut stmt = db.prepare_cached(
        "SELECT c.id FROM manga_categories mc JOIN categories c ON c.id = mc.category_id
         WHERE mc.source_id = ?1 AND mc.manga_id = ?2 ORDER BY c.position",
    )?;
    let ids = stmt.query_map(params![main.source_id, main.manga_id], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

fn clean(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("a category needs a name".into()));
    }
    Ok(name)
}

fn name_taken(db: &Connection, name: &str, except: Option<i64>) -> Result<()> {
    let taken: Option<i64> = db
        .query_row(
            "SELECT id FROM categories WHERE name = ?1 COLLATE NOCASE AND id IS NOT ?2",
            params![name, except],
            |r| r.get(0),
        )
        .optional()?;
    match taken {
        Some(_) => Err(Error::Invalid(format!(
            "there's already a category called \"{name}\""
        ))),
        None => Ok(()),
    }
}

impl Library {
    /// All categories, in the order the user put them.
    pub fn categories(&self) -> Result<Vec<Category>> {
        let db = self.db();
        let mut stmt =
            db.prepare_cached("SELECT id, name FROM categories ORDER BY position, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Makes a category (last in order). Names are unique, ignoring case.
    pub fn add_category(&self, name: &str) -> Result<Category> {
        let name = clean(name)?;
        let db = self.db();
        name_taken(&db, name, None)?;
        db.execute(
            "INSERT INTO categories (name, position)
             VALUES (?1, coalesce((SELECT max(position) + 1 FROM categories), 0))",
            params![name],
        )?;
        Ok(Category {
            id: db.last_insert_rowid(),
            name: name.to_owned(),
        })
    }

    pub fn rename_category(&self, id: i64, name: &str) -> Result<()> {
        let name = clean(name)?;
        let db = self.db();
        name_taken(&db, name, Some(id))?;
        db.execute(
            "UPDATE categories SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    /// Deletes a category; its titles stay in the library.
    pub fn remove_category(&self, id: i64) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        tx.execute(
            "DELETE FROM manga_categories WHERE category_id = ?1",
            params![id],
        )?;
        tx.execute("DELETE FROM categories WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// Puts the categories in this order (ids not listed keep their place after them).
    pub fn order_categories(&self, ids: &[i64]) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let rest: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id FROM categories ORDER BY position, id")?;
            let all = stmt.query_map([], |r| r.get::<_, i64>(0))?;
            all.collect::<rusqlite::Result<Vec<_>>>()?
                .into_iter()
                .filter(|id| !ids.contains(id))
                .collect()
        };
        for (position, id) in ids.iter().chain(&rest).enumerate() {
            tx.execute(
                "UPDATE categories SET position = ?2 WHERE id = ?1",
                params![id, position as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The categories a series is in.
    pub fn manga_categories(&self, source: &str, manga: &str) -> Result<Vec<i64>> {
        of(&self.db(), source, manga)
    }

    /// Puts a series in exactly these categories (unknown ids are ignored).
    pub fn set_manga_categories(&self, source: &str, manga: &str, ids: &[i64]) -> Result<Vec<i64>> {
        let mut db = self.db();
        let main = groups::main_of(&db, source, manga)?;
        let tx = db.transaction()?;
        tx.execute(
            "DELETE FROM manga_categories WHERE source_id = ?1 AND manga_id = ?2",
            params![main.source_id, main.manga_id],
        )?;
        for id in ids {
            tx.execute(
                "INSERT OR IGNORE INTO manga_categories (source_id, manga_id, category_id)
                 SELECT ?1, ?2, id FROM categories WHERE id = ?3",
                params![main.source_id, main.manga_id, id],
            )?;
        }
        tx.commit()?;
        of(&db, source, manga)
    }
}
