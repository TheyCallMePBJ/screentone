//! Database schema, versioned with `PRAGMA user_version`.

use rusqlite::Connection;

/// Each entry upgrades the schema by one version.
pub(super) const MIGRATIONS: &[&str] = &[
    // 1: library, chapters, progress, app settings, extension state.
    "
    CREATE TABLE manga (
        source_id        TEXT NOT NULL,
        manga_id         TEXT NOT NULL,
        title            TEXT NOT NULL,
        cover            TEXT NOT NULL DEFAULT '',
        in_library       INTEGER NOT NULL DEFAULT 0,
        added_at         INTEGER,
        last_read_at     INTEGER,
        last_checked_at  INTEGER,
        last_check_error TEXT,
        PRIMARY KEY (source_id, manga_id)
    );
    CREATE TABLE chapters (
        source_id  TEXT NOT NULL,
        manga_id   TEXT NOT NULL,
        chapter_id TEXT NOT NULL,
        position   INTEGER NOT NULL,   -- reading order, 0 = first
        data       TEXT NOT NULL,      -- the Chapter as JSON
        first_seen INTEGER NOT NULL,
        is_new     INTEGER NOT NULL DEFAULT 0,  -- found by an update check
        PRIMARY KEY (source_id, manga_id, chapter_id)
    );
    CREATE INDEX chapters_new ON chapters (is_new, first_seen);
    CREATE TABLE progress (
        source_id  TEXT NOT NULL,
        manga_id   TEXT NOT NULL,
        chapter_id TEXT NOT NULL,
        page       INTEGER NOT NULL DEFAULT 0,
        pages      INTEGER NOT NULL DEFAULT 0,
        read       INTEGER NOT NULL DEFAULT 0,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (source_id, manga_id, chapter_id)
    );
    CREATE TABLE app_meta (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE extension_state (
        source_id TEXT NOT NULL,
        scope     TEXT NOT NULL,   -- 'state' or 'keychain' (encrypted)
        key       TEXT NOT NULL,
        value     TEXT NOT NULL,
        PRIMARY KEY (source_id, scope, key)
    );
    ",
    // 2: tracker links and the queue of read chapters to sync to trackers.
    "
    CREATE TABLE tracker_links (
        source_id        TEXT NOT NULL,
        manga_id         TEXT NOT NULL,
        tracker_id       TEXT NOT NULL,
        tracker_manga_id TEXT NOT NULL,
        title            TEXT NOT NULL DEFAULT '',  -- the tracker's title
        linked_at        INTEGER NOT NULL,
        PRIMARY KEY (source_id, manga_id, tracker_id)
    );
    CREATE TABLE tracker_queue (
        id               INTEGER PRIMARY KEY AUTOINCREMENT,
        tracker_id       TEXT NOT NULL,
        tracker_manga_id TEXT NOT NULL,
        source_id        TEXT NOT NULL,
        manga_id         TEXT NOT NULL,
        chapter_id       TEXT NOT NULL,
        chapter_number   REAL NOT NULL,
        volume_number    REAL,
        read_at          INTEGER NOT NULL,
        attempts         INTEGER NOT NULL DEFAULT 0,
        next_attempt     INTEGER NOT NULL DEFAULT 0,
        last_error       TEXT,
        UNIQUE (tracker_id, tracker_manga_id, source_id, manga_id, chapter_id)
    );
    CREATE INDEX tracker_queue_due ON tracker_queue (next_attempt);
    ",
    // 3: per-title settings (chapter order, reader mode, …), as the app's
    // JSON object of the settings changed for that title.
    "
    CREATE TABLE manga_settings (
        source_id TEXT NOT NULL,
        manga_id  TEXT NOT NULL,
        data      TEXT NOT NULL,
        PRIMARY KEY (source_id, manga_id)
    );
    ",
    // 4: one series from several sources: titles attached to a main title.
    "
    CREATE TABLE manga_groups (
        source_id   TEXT NOT NULL,   -- an attached title
        manga_id    TEXT NOT NULL,
        main_source TEXT NOT NULL,   -- the library entry it belongs to
        main_manga  TEXT NOT NULL,
        added_at    INTEGER NOT NULL,
        PRIMARY KEY (source_id, manga_id)
    );
    CREATE INDEX manga_groups_main ON manga_groups (main_source, main_manga);
    ",
    // 5: categories (sections of the library the user makes).
    "
    CREATE TABLE categories (
        id       INTEGER PRIMARY KEY,
        name     TEXT NOT NULL,
        position INTEGER NOT NULL
    );
    CREATE TABLE manga_categories (
        source_id   TEXT NOT NULL,   -- a series' main title
        manga_id    TEXT NOT NULL,
        category_id INTEGER NOT NULL,
        PRIMARY KEY (source_id, manga_id, category_id)
    );
    CREATE INDEX manga_categories_category ON manga_categories (category_id);
    ",
    // 6: re-reading a chapter that's already read (resume it there until
    // it's finished again).
    "
    ALTER TABLE progress ADD COLUMN rereading INTEGER NOT NULL DEFAULT 0;
    ",
    // 7: when each chapter came out (ms; the source's date, if it gave one),
    // for sorting the library by latest chapter.
    "
    ALTER TABLE chapters ADD COLUMN published INTEGER;
    UPDATE chapters
       SET published = CAST(strftime('%s', json_extract(data, '$.published')) AS INTEGER) * 1000;
    ",
    // 8: downloaded chapters, and the ones waiting to be.
    "
    CREATE TABLE downloads (
        source_id  TEXT NOT NULL,
        manga_id   TEXT NOT NULL,
        chapter_id TEXT NOT NULL,
        dir        TEXT NOT NULL,              -- relative to the downloads folder
        state      TEXT NOT NULL,              -- queued, failed or done
        pages      INTEGER NOT NULL DEFAULT 0, -- once known
        saved      INTEGER NOT NULL DEFAULT 0, -- pages on disk
        bytes      INTEGER NOT NULL DEFAULT 0, -- once done
        error      TEXT,
        cloudflare INTEGER NOT NULL DEFAULT 0, -- failed on a Cloudflare check
        queued_at  INTEGER NOT NULL,
        done_at    INTEGER,
        PRIMARY KEY (source_id, manga_id, chapter_id)
    );
    CREATE UNIQUE INDEX downloads_dir ON downloads (dir COLLATE NOCASE); -- Windows ignores case
    CREATE INDEX downloads_queue ON downloads (state, queued_at);
    ",
    // 9: a title's details as the source last gave them (JSON), so its page
    // shows without a connection.
    "
    ALTER TABLE manga ADD COLUMN details TEXT;
    ",
];

pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let version = usize::try_from(version).unwrap_or(usize::MAX);
    if version > MIGRATIONS.len() {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "the library database is from a newer screentone (schema {version}, this build knows {})",
            MIGRATIONS.len()
        )));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}
