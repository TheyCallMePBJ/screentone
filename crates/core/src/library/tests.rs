use super::*;

fn ch(id: &str, number: f64) -> Chapter {
    Chapter {
        id: id.into(),
        name: String::new(),
        number,
        volume: None,
        group: None,
        language: None,
        published: None,
        sorting_index: None,
    }
}

fn ids(chapters: &[Chapter]) -> Vec<&str> {
    chapters.iter().map(|c| c.id.as_str()).collect()
}

fn lib() -> Library {
    Library::in_memory().unwrap()
}

#[test]
fn first_sync_is_known_later_ones_are_new() {
    let l = lib();
    l.remember("S", "m", "Title", "cover").unwrap();
    let first = l
        .sync_chapters("S", "m", &[ch("1", 1.0), ch("2", 2.0)])
        .unwrap();
    assert!(first.is_empty());
    let added = l
        .sync_chapters("S", "m", &[ch("1", 1.0), ch("2", 2.0), ch("3", 3.0)])
        .unwrap();
    assert_eq!(ids(&added), ["3"]);
    assert_eq!(ids(&l.chapters("S", "m").unwrap()), ["1", "2", "3"]);

    // Updates only list library titles.
    assert!(l.updates(10).unwrap().is_empty());
    l.set_in_library("S", "m", true).unwrap();
    let updates = l.updates(10).unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].chapter.id, "3");
    assert_eq!(updates[0].title, "Title");
    assert!(!updates[0].read);

    let e = l.entry("S", "m").unwrap().unwrap();
    assert_eq!((e.chapters, e.unread, e.new), (3, 3, 1));
    assert!(e.in_library && e.added_at.is_some());
}

#[test]
fn removed_chapters_go_and_duplicates_collapse() {
    let l = lib();
    l.remember("S", "m", "T", "").unwrap();
    l.sync_chapters("S", "m", &[ch("1", 1.0), ch("2", 2.0)])
        .unwrap();
    let added = l
        .sync_chapters("S", "m", &[ch("2", 2.0), ch("3", 3.0), ch("3", 3.0)])
        .unwrap();
    assert_eq!(ids(&added), ["3"]);
    assert_eq!(ids(&l.chapters("S", "m").unwrap()), ["2", "3"]);
    // An empty list (a broken page, usually) doesn't wipe the chapters.
    l.sync_chapters("S", "m", &[]).unwrap();
    assert_eq!(l.chapters("S", "m").unwrap().len(), 2);
}

#[test]
fn progress_marks_read_and_resumes() {
    let l = lib();
    l.remember("S", "m", "T", "").unwrap();
    l.sync_chapters("S", "m", &[ch("1", 1.0), ch("2", 2.0), ch("3", 3.0)])
        .unwrap();

    // Nothing read: start at the first chapter.
    let r = l.entry("S", "m").unwrap().unwrap().resume.unwrap();
    assert_eq!((r.chapter.id.as_str(), r.page, r.started), ("1", 0, false));

    assert!(!l.save_progress("S", "m", "1", 4, 20, false).unwrap());
    let r = l.entry("S", "m").unwrap().unwrap().resume.unwrap();
    assert_eq!(
        (r.chapter.id.as_str(), r.page, r.pages, r.started),
        ("1", 4, 20, true)
    );

    // The last page marks it read (once), and resume moves on.
    assert!(l.save_progress("S", "m", "1", 19, 20, false).unwrap());
    assert!(!l.save_progress("S", "m", "1", 19, 20, false).unwrap());
    let e = l.entry("S", "m").unwrap().unwrap();
    assert_eq!(e.unread, 2);
    assert!(e.last_read_at.is_some());
    assert_eq!(e.resume.unwrap().chapter.id, "2");

    // Paging back doesn't unmark it.
    l.save_progress("S", "m", "1", 3, 20, false).unwrap();
    let p = l.progress("S", "m").unwrap();
    assert!(
        p.iter()
            .any(|p| p.chapter_id == "1" && p.read && p.page == 3)
    );

    // Everything read: nothing to resume.
    l.set_read("S", "m", &["2".into(), "3".into()], true)
        .unwrap();
    l.save_progress("S", "m", "3", 9, 10, false).unwrap();
    let e = l.entry("S", "m").unwrap().unwrap();
    assert_eq!(e.unread, 0);
    assert!(e.resume.is_none());

    l.set_read("S", "m", &["3".into()], false).unwrap();
    let e = l.entry("S", "m").unwrap().unwrap();
    assert_eq!(e.unread, 1);
    // Unread starts over, and "continue" follows the last chapter read.
    let r = e.resume.unwrap();
    assert_eq!((r.chapter.id.as_str(), r.page), ("3", 0));
}

#[test]
fn marking_read_moves_continue_past_marked_chapters() {
    let l = lib();
    l.remember("S", "m", "T", "").unwrap();
    let list: Vec<_> = (1..=6).map(|n| ch(&n.to_string(), n as f64)).collect();
    l.sync_chapters("S", "m", &list).unwrap();
    // Read chapter 2, then mark everything up to 4 read without reading it.
    l.save_progress("S", "m", "2", 9, 10, false).unwrap();
    l.set_read(
        "S",
        "m",
        &["1".into(), "2".into(), "3".into(), "4".into()],
        true,
    )
    .unwrap();
    let r = l.entry("S", "m").unwrap().unwrap().resume.unwrap();
    assert_eq!(r.chapter.id, "5");
    // Marking alone (nothing read) also continues after the marked ones.
    l.remember("S", "n", "T", "").unwrap();
    l.sync_chapters("S", "n", &list).unwrap();
    l.set_read("S", "n", &["1".into(), "2".into()], true)
        .unwrap();
    assert_eq!(
        l.entry("S", "n")
            .unwrap()
            .unwrap()
            .resume
            .unwrap()
            .chapter
            .id,
        "3"
    );
    assert!(l.entry("S", "n").unwrap().unwrap().last_read_at.is_none());
}

#[test]
fn history_is_newest_first_and_library_is_filtered() {
    let l = lib();
    for m in ["a", "b", "c"] {
        l.remember("S", m, m, "").unwrap();
    }
    l.set_in_library("S", "b", true).unwrap();
    l.save_progress("S", "a", "x", 0, 5, false).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    l.save_progress("S", "c", "x", 0, 5, false).unwrap();
    let h: Vec<_> = l
        .history(10)
        .unwrap()
        .into_iter()
        .map(|e| e.manga_id)
        .collect();
    assert_eq!(h, ["c", "a"]);
    let lib: Vec<_> = l
        .library()
        .unwrap()
        .into_iter()
        .map(|e| e.manga_id)
        .collect();
    assert_eq!(lib, ["b"]);
    l.set_in_library("S", "b", false).unwrap();
    assert!(l.library().unwrap().is_empty());
}

#[test]
fn remember_keeps_existing_fields() {
    let l = lib();
    assert!(l.remember("S", "m", "Title", "c.jpg").unwrap());
    assert!(!l.remember("S", "m", "", "").unwrap());
    let e = l.entry("S", "m").unwrap().unwrap();
    assert_eq!((e.title.as_str(), e.cover.as_str()), ("Title", "c.jpg"));
    assert!(l.knows("S", "m").unwrap());
    assert!(!l.knows("S", "other").unwrap());
}

#[test]
fn extension_state_and_encrypted_keychain() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("library.db");
    let key = KeySource::File(dir.path().join("key"));
    {
        let l = Library::open(&db, &key).unwrap();
        l.set("Src", Scope::State, "prefs", "{\"a\":1}".into());
        l.set("Src", Scope::Keychain, "token", "\"secret-token\"".into());
        assert_eq!(
            l.get("Src", Scope::Keychain, "token").as_deref(),
            Some("\"secret-token\"")
        );
        assert_eq!(l.get("Src", Scope::State, "token"), None);
        assert_eq!(l.get("Other", Scope::Keychain, "token"), None);
    }
    // Stored encrypted.
    let raw: String = Connection::open(&db)
        .unwrap()
        .query_row(
            "SELECT value FROM extension_state WHERE scope = 'keychain'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!raw.contains("secret-token"));
    // Survives reopening with the same key.
    let l = Library::open(&db, &key).unwrap();
    assert_eq!(
        l.get("Src", Scope::State, "prefs").as_deref(),
        Some("{\"a\":1}")
    );
    assert_eq!(
        l.get("Src", Scope::Keychain, "token").as_deref(),
        Some("\"secret-token\"")
    );
    l.delete("Src", Scope::Keychain, "token");
    assert_eq!(l.get("Src", Scope::Keychain, "token"), None);
    // A different key can't read the old values.
    l.set("Src", Scope::Keychain, "token", "\"x\"".into());
    drop(l);
    let other = Library::open(&db, &KeySource::File(dir.path().join("other-key"))).unwrap();
    assert_eq!(other.get("Src", Scope::Keychain, "token"), None);
}

#[test]
fn imports_the_old_state_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("state.json");
    {
        let old = crate::state::MemoryStore::with_file(&file).unwrap();
        old.set("Src", Scope::State, "k", "1".into());
        old.set("Src", Scope::Keychain, "t", "\"tok\"".into());
    }
    let l = lib();
    assert_eq!(l.import_state_file(&file).unwrap(), 2);
    assert_eq!(l.get("Src", Scope::State, "k").as_deref(), Some("1"));
    assert_eq!(
        l.get("Src", Scope::Keychain, "t").as_deref(),
        Some("\"tok\"")
    );
    assert!(!file.exists());
    assert_eq!(l.import_state_file(&file).unwrap(), 0);
}

#[test]
fn reopening_keeps_the_schema() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("library.db");
    let key = KeySource::File(dir.path().join("key"));
    Library::open(&db, &key)
        .unwrap()
        .remember("S", "m", "T", "")
        .unwrap();
    let l = Library::open(&db, &key).unwrap();
    assert!(l.knows("S", "m").unwrap());
}

#[test]
fn app_meta_round_trips() {
    let l = lib();
    assert_eq!(l.meta("k").unwrap(), None);
    l.set_meta("k", "1").unwrap();
    l.set_meta("k", "2").unwrap();
    assert_eq!(l.meta("k").unwrap().as_deref(), Some("2"));
}

#[test]
fn read_chapters_queue_for_linked_trackers() {
    use crate::source::ReadActionOutcome;
    let l = lib();
    l.remember("S", "m", "T", "").unwrap();
    let mut list: Vec<_> = (1..=5).map(|n| ch(&n.to_string(), n as f64)).collect();
    list[4].volume = Some(2.0);
    l.sync_chapters("S", "m", &list).unwrap();

    // Not linked: nothing queued.
    assert_eq!(l.queue_read("S", "m", &["1".into()]).unwrap(), 0);
    l.link_tracker("S", "m", "MAL", "42", "Title on MAL")
        .unwrap();
    l.link_tracker("S", "m", "AL", "7", "").unwrap();
    // Marking several read queues only the furthest.
    let marked: Vec<String> = ["1", "2", "3"].map(String::from).into();
    assert_eq!(l.queue_read("S", "m", &marked).unwrap(), 2);
    let due = l.due_read_actions(now_ms()).unwrap();
    assert_eq!(due.len(), 2);
    assert_eq!(due[0].0, "AL");
    let mal = &due[1].1;
    assert_eq!(mal.len(), 1);
    assert_eq!(
        (
            mal[0].tracker_manga_id.as_str(),
            mal[0].source_chapter_id.as_str(),
            mal[0].chapter_number
        ),
        ("42", "3", 3.0)
    );
    l.queue_read("S", "m", &["5".into()]).unwrap();
    let links = l.tracker_links("S", "m").unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!((links[1].tracker_id.as_str(), links[1].pending), ("MAL", 2));
    assert_eq!(links[1].title, "Title on MAL");

    // MAL syncs chapter 3 and asks to retry 5; AL fails outright.
    let due = l.due_read_actions(now_ms()).unwrap();
    let mal: Vec<_> = due[1].1.clone();
    assert_eq!(mal[1].volume_number, Some(2.0));
    let ids: Vec<i64> = mal.iter().map(|a| a.id).collect();
    l.finish_read_actions(
        &ids,
        &ReadActionOutcome {
            discarded: vec![ids[0]],
            retried: vec![ids[1]],
        },
        None,
    )
    .unwrap();
    let al: Vec<i64> = due[0].1.iter().map(|a| a.id).collect();
    l.finish_read_actions(&al, &ReadActionOutcome::default(), Some("offline"))
        .unwrap();
    // Nothing is due right away; retries wait.
    assert!(l.due_read_actions(now_ms()).unwrap().is_empty());
    assert!(l.next_read_action_at().unwrap().unwrap() > now_ms());
    let later = l.due_read_actions(now_ms() + 10 * 60_000).unwrap();
    assert_eq!(later.iter().map(|(_, a)| a.len()).sum::<usize>(), 3);
    let links = l.tracker_links("S", "m").unwrap();
    assert_eq!(links[0].last_error.as_deref(), Some("offline"));
    assert_eq!(links[1].pending, 1);

    // Reading again resets the backoff; unlinking drops the queue.
    l.queue_read("S", "m", &["5".into()]).unwrap();
    assert_eq!(l.due_read_actions(now_ms()).unwrap().len(), 2);
    l.unlink_tracker("S", "m", "AL").unwrap();
    let due = l.due_read_actions(now_ms()).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].0, "MAL");
    // Relinking MAL to another title drops the old title's actions.
    l.link_tracker("S", "m", "MAL", "43", "").unwrap();
    assert!(l.due_read_actions(now_ms() + MAX_WAIT).unwrap().is_empty());
}

const MAX_WAIT: i64 = 7 * 24 * 60 * 60 * 1000;

#[test]
fn tracker_actions_give_up_eventually() {
    use crate::source::ReadActionOutcome;
    let l = lib();
    l.remember("S", "m", "T", "").unwrap();
    l.sync_chapters("S", "m", &[ch("1", 1.0)]).unwrap();
    l.link_tracker("S", "m", "MAL", "42", "").unwrap();
    l.queue_read("S", "m", &["1".into()]).unwrap();
    for _ in 0..16 {
        let due = l.due_read_actions(now_ms() + MAX_WAIT).unwrap();
        assert_eq!(due.len(), 1);
        let ids: Vec<i64> = due[0].1.iter().map(|a| a.id).collect();
        l.finish_read_actions(&ids, &ReadActionOutcome::default(), Some("500"))
            .unwrap();
    }
    assert!(l.due_read_actions(now_ms() + MAX_WAIT).unwrap().is_empty());
    assert_eq!(l.tracker_links("S", "m").unwrap()[0].pending, 0);
}

#[test]
fn manga_settings_are_per_title() {
    let l = lib();
    assert_eq!(l.manga_settings("S", "a").unwrap(), None);
    let v = serde_json::json!({ "mode": "paged", "chapterOrder": "oldest" });
    l.set_manga_settings("S", "a", Some(&v)).unwrap();
    assert_eq!(l.manga_settings("S", "a").unwrap(), Some(v));
    assert_eq!(l.manga_settings("S", "b").unwrap(), None);
    // An empty object forgets them.
    l.set_manga_settings("S", "a", Some(&serde_json::json!({})))
        .unwrap();
    assert_eq!(l.manga_settings("S", "a").unwrap(), None);
}

/// "A"/"a" (in the library) and "B"/"b": the same series on two sources,
/// chapters 1..=n with ids prefixed by the source.
fn two_sources(n: u32) -> Library {
    let l = lib();
    for (s, m, title) in [("A", "a", "On A"), ("B", "b", "On B")] {
        l.remember(s, m, title, "").unwrap();
        let list: Vec<_> = (1..=n).map(|i| ch(&format!("{s}{i}"), i as f64)).collect();
        l.sync_chapters(s, m, &list).unwrap();
    }
    l.set_in_library("A", "a", true).unwrap();
    l
}

fn read_ids(l: &Library, source: &str, manga: &str) -> Vec<String> {
    let mut ids: Vec<_> = l
        .progress(source, manga)
        .unwrap()
        .into_iter()
        .filter(|p| p.read)
        .map(|p| p.chapter_id)
        .collect();
    ids.sort();
    ids
}

#[test]
fn several_sources_make_one_entry_with_shared_progress() {
    let l = two_sources(5);
    l.set_read("A", "a", &["A1".into()], true).unwrap();
    l.add_source("A", "a", "B", "b").unwrap();
    // What was read on A counts on B.
    assert_eq!(read_ids(&l, "B", "b"), ["B1"]);

    let entries = l.library().unwrap();
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!((e.title.as_str(), e.manga_id.as_str()), ("On A", "a"));
    assert_eq!(
        e.sources,
        [SourceRef::new("A", "a"), SourceRef::new("B", "b")]
    );

    // Reading on B: shared with A, and the entry continues on B.
    l.save_progress("B", "b", "B2", 9, 10, false).unwrap();
    assert_eq!(read_ids(&l, "A", "a"), ["A1", "A2"]);
    let e = &l.library().unwrap()[0];
    assert_eq!(e.reading, SourceRef::new("B", "b"));
    assert_eq!(e.resume.as_ref().unwrap().chapter.id, "B3");
    assert_eq!(e.unread, 3);
    // Unmarking is shared too.
    l.set_read("A", "a", &["A2".into()], false).unwrap();
    assert_eq!(read_ids(&l, "B", "b"), ["B1"]);

    // A source's page knows its group and library state.
    let b = l.entry("B", "b").unwrap().unwrap();
    assert!(b.in_library);
    assert_eq!(b.sources.len(), 2);
    // History shows the series once.
    let h = l.history(10).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].manga_id, "a");
}

#[test]
fn a_chapter_is_new_once_across_sources() {
    let l = two_sources(3);
    l.add_source("A", "a", "B", "b").unwrap();
    let four = |s: &str| {
        (1..=4)
            .map(|i| ch(&format!("{s}{i}"), i as f64))
            .collect::<Vec<_>>()
    };
    assert_eq!(l.sync_chapters("B", "b", &four("B")).unwrap().len(), 1);
    assert_eq!(l.sync_chapters("A", "a", &four("A")).unwrap().len(), 0);
    let updates = l.updates(10).unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].title, "On A");
    assert_eq!(updates[0].source_id, "B");
    // Both sources are checked for updates.
    let mut targets: Vec<_> = l
        .check_targets()
        .unwrap()
        .into_iter()
        .map(|e| e.source_id)
        .collect();
    targets.sort();
    assert_eq!(targets, ["A", "B"]);
    assert_eq!(l.library().unwrap()[0].new, 1);
}

#[test]
fn trackers_and_settings_belong_to_the_series() {
    let l = two_sources(3);
    l.add_source("A", "a", "B", "b").unwrap();
    l.link_tracker("B", "b", "MAL", "42", "T").unwrap();
    assert_eq!(l.tracker_links("A", "a").unwrap().len(), 1);
    // Read on B: queued for the series' link.
    assert_eq!(l.queue_read("B", "b", &["B2".into()]).unwrap(), 1);
    assert_eq!(l.tracker_links("A", "a").unwrap()[0].pending, 1);
    l.set_manga_settings("B", "b", Some(&serde_json::json!({ "mode": "paged" })))
        .unwrap();
    assert!(l.manga_settings("A", "a").unwrap().is_some());

    // Making B main moves the entry, links and settings over.
    l.set_main_source("B", "b").unwrap();
    let e = &l.library().unwrap()[0];
    assert_eq!((e.source_id.as_str(), e.title.as_str()), ("B", "On B"));
    assert_eq!(e.sources[1], SourceRef::new("A", "a"));
    assert_eq!(l.tracker_links("B", "b").unwrap().len(), 1);
    assert!(l.manga_settings("B", "b").unwrap().is_some());

    // Removing the main source: the other one carries on alone.
    l.remove_source("B", "b").unwrap();
    let e = &l.library().unwrap()[0];
    assert_eq!(e.source_id, "A");
    assert_eq!(e.sources.len(), 1);
    assert_eq!(l.tracker_links("A", "a").unwrap().len(), 1);
    assert_eq!(l.tracker_links("B", "b").unwrap().len(), 0);
}

#[test]
fn adding_a_saved_title_merges_the_entries() {
    let l = two_sources(2);
    l.set_in_library("B", "b", true).unwrap();
    assert_eq!(l.library().unwrap().len(), 2);
    l.add_source("A", "a", "B", "b").unwrap();
    assert_eq!(l.library().unwrap().len(), 1);
}

#[test]
fn unnumbered_chapters_are_not_shared() {
    let l = lib();
    for (s, m) in [("A", "a"), ("B", "b")] {
        l.remember(s, m, "", "").unwrap();
        let list: Vec<_> = (1..=3).map(|i| ch(&format!("{s}{i}"), 0.0)).collect();
        l.sync_chapters(s, m, &list).unwrap();
    }
    l.add_source("A", "a", "B", "b").unwrap();
    l.set_read("A", "a", &["A1".into()], true).unwrap();
    assert!(read_ids(&l, "B", "b").is_empty());
}

#[test]
fn categories_are_named_ordered_and_removable() {
    let l = lib();
    let reading = l.add_category(" Reading ").unwrap();
    let later = l.add_category("Plan to read").unwrap();
    assert_eq!(reading.name, "Reading");
    // Names are unique ignoring case, and can't be blank.
    assert!(l.add_category("reading").is_err());
    assert!(l.add_category("  ").is_err());
    assert!(l.rename_category(later.id, "READING").is_err());
    l.rename_category(later.id, "Later").unwrap();

    l.order_categories(&[later.id]).unwrap();
    let names: Vec<_> = l
        .categories()
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(names, ["Later", "Reading"]);

    l.remember("A", "a", "T", "").unwrap();
    l.set_in_library("A", "a", true).unwrap();
    // Unknown ids are ignored; ids come back in category order.
    let set = l
        .set_manga_categories("A", "a", &[reading.id, 999, later.id])
        .unwrap();
    assert_eq!(set, [later.id, reading.id]);
    assert_eq!(l.library().unwrap()[0].categories, [later.id, reading.id]);
    assert_eq!(
        l.entry("A", "a").unwrap().unwrap().categories,
        [later.id, reading.id]
    );

    // Deleting a category leaves its titles in the library.
    l.remove_category(later.id).unwrap();
    assert_eq!(l.library().unwrap()[0].categories, [reading.id]);
    assert_eq!(l.categories().unwrap().len(), 1);
}

#[test]
fn categories_belong_to_the_series() {
    let l = two_sources(2);
    let c = l.add_category("Favourites").unwrap();
    l.add_source("A", "a", "B", "b").unwrap();
    // Set from the attached source: the series is in it.
    l.set_manga_categories("B", "b", &[c.id]).unwrap();
    assert_eq!(l.library().unwrap()[0].categories, [c.id]);
    assert_eq!(l.manga_categories("A", "a").unwrap(), [c.id]);
    // A new main source takes them over.
    l.set_main_source("B", "b").unwrap();
    let e = &l.library().unwrap()[0];
    assert_eq!(
        (e.source_id.as_str(), e.categories.as_slice()),
        ("B", [c.id].as_slice())
    );
}

#[test]
fn merging_entries_merges_their_categories() {
    let l = two_sources(2);
    let x = l.add_category("X").unwrap();
    let y = l.add_category("Y").unwrap();
    l.set_in_library("B", "b", true).unwrap();
    l.set_manga_categories("A", "a", &[x.id]).unwrap();
    l.set_manga_categories("B", "b", &[x.id, y.id]).unwrap();
    l.add_source("A", "a", "B", "b").unwrap();
    let all = l.library().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].categories, [x.id, y.id]);
}

#[test]
fn history_leaves_out_caught_up_titles() {
    let tick = || std::thread::sleep(std::time::Duration::from_millis(3));
    let l = lib();
    let list: Vec<_> = (1..=2).map(|n| ch(&n.to_string(), n as f64)).collect();
    // Five titles read, newest last: the odd ones finished.
    for m in ["a", "b", "c", "d", "e"] {
        l.remember("S", m, m, "").unwrap();
        l.sync_chapters("S", m, &list).unwrap();
        l.save_progress("S", m, "1", 9, 10, false).unwrap();
        if matches!(m, "a" | "c" | "e") {
            l.save_progress("S", m, "2", 9, 10, false).unwrap();
        }
        tick();
    }
    let history = |limit| -> Vec<String> {
        l.history(limit)
            .unwrap()
            .into_iter()
            .map(|e| e.manga_id)
            .collect()
    };
    assert_eq!(history(10), ["d", "b"]);
    // The limit counts the titles shown, not the ones skipped.
    assert_eq!(history(1), ["d"]);
    assert_eq!(history(2), ["d", "b"]);
    assert!(history(0).is_empty());

    // A new chapter brings a caught-up title back.
    let three: Vec<_> = (1..=3).map(|n| ch(&n.to_string(), n as f64)).collect();
    l.sync_chapters("S", "c", &three).unwrap();
    assert_eq!(history(10), ["d", "c", "b"]);
    // So does re-reading one partway.
    tick();
    l.save_progress("S", "a", "1", 4, 10, true).unwrap();
    assert_eq!(history(10), ["a", "d", "c", "b"]);
}

#[test]
fn rereading_a_chapter_continues_from_it() {
    // Progress is ordered by save time (ms); keep the saves apart.
    let tick = || std::thread::sleep(std::time::Duration::from_millis(3));
    let resume = |l: &Library| {
        l.entry("S", "m")
            .unwrap()
            .unwrap()
            .resume
            .map(|r| (r.chapter.id, r.page))
    };
    let l = lib();
    l.remember("S", "m", "T", "").unwrap();
    let list: Vec<_> = (1..=3).map(|n| ch(&n.to_string(), n as f64)).collect();
    l.sync_chapters("S", "m", &list).unwrap();
    for c in ["1", "2", "3"] {
        l.save_progress("S", "m", c, 9, 10, false).unwrap();
        tick();
    }
    // Finishing a chapter and scrolling back a little isn't a re-read.
    l.save_progress("S", "m", "3", 6, 10, false).unwrap();
    assert_eq!(resume(&l), None);
    tick();

    // Opening a read chapter again doesn't count until it's read partway.
    l.save_progress("S", "m", "1", 0, 10, true).unwrap();
    assert_eq!(resume(&l), None);
    tick();
    l.save_progress("S", "m", "1", 4, 10, true).unwrap();
    assert_eq!(resume(&l), Some(("1".into(), 4)));
    let p = l.progress("S", "m").unwrap();
    assert!(
        p.iter()
            .any(|p| p.chapter_id == "1" && p.read && p.rereading)
    );
    assert_eq!(l.entry("S", "m").unwrap().unwrap().unread, 0);

    // Finishing it again ends the re-read.
    tick();
    l.save_progress("S", "m", "1", 9, 10, true).unwrap();
    assert_eq!(resume(&l), None);

    // So does marking it read.
    tick();
    l.save_progress("S", "m", "1", 4, 10, true).unwrap();
    assert_eq!(resume(&l), Some(("1".into(), 4)));
    l.set_read("S", "m", &["1".into()], true).unwrap();
    assert_eq!(resume(&l), None);

    // A chapter that was never read can't be "re-read".
    l.set_read("S", "m", &["2".into()], false).unwrap();
    tick();
    l.save_progress("S", "m", "2", 3, 10, true).unwrap();
    assert!(!l.progress("S", "m").unwrap().iter().any(|p| p.rereading));
}

#[test]
fn latest_update_is_the_newest_chapter() {
    let dated = |id: &str, n: f64, date: Option<&str>| Chapter {
        published: date.map(Into::into),
        ..ch(id, n)
    };
    let latest = |l: &Library, m: &str| l.entry("S", m).unwrap().unwrap().last_update_at;
    let jan = 1_767_225_600_000; // 2026-01-01T00:00:00Z
    let l = lib();
    for m in ["a", "b", "c", "d"] {
        l.remember("S", m, m, "").unwrap();
    }
    // The source's date of the newest chapter, whatever order they're in.
    l.sync_chapters(
        "S",
        "a",
        &[
            dated("2", 2.0, Some("2026-01-01T00:00:00.000Z")),
            dated("1", 1.0, Some("2025-06-01T00:00:00.000Z")),
        ],
    )
    .unwrap();
    assert_eq!(latest(&l, "a"), Some(jan));

    // Without a date (or with one it can't read, or one in the future):
    // when the chapter was first seen.
    let before = now_ms();
    l.sync_chapters("S", "b", &[dated("1", 1.0, None)]).unwrap();
    l.sync_chapters("S", "c", &[dated("1", 1.0, Some("soon"))])
        .unwrap();
    l.sync_chapters("S", "d", &[dated("1", 1.0, Some("2999-01-01T00:00:00Z"))])
        .unwrap();
    let after = now_ms();
    for m in ["b", "c", "d"] {
        let t = latest(&l, m).unwrap();
        assert!((before..=after).contains(&t), "{m}: {t}");
    }

    // A source that fixes a date later is followed.
    l.sync_chapters(
        "S",
        "d",
        &[dated("1", 1.0, Some("2026-01-01T00:00:00+00:00"))],
    )
    .unwrap();
    assert_eq!(latest(&l, "d"), Some(jan));
}

#[test]
fn upgrading_fills_in_chapter_dates() {
    let mut conn = rusqlite::Connection::open_in_memory().unwrap();
    for (i, sql) in schema::MIGRATIONS[..6].iter().enumerate() {
        conn.execute_batch(sql).unwrap();
        conn.pragma_update(None, "user_version", (i + 1) as i64)
            .unwrap();
    }
    let data = |date: &str| {
        serde_json::to_string(&Chapter {
            published: Some(date.into()),
            ..ch("1", 1.0)
        })
        .unwrap()
    };
    conn.execute(
        "INSERT INTO chapters (source_id, manga_id, chapter_id, position, data, first_seen)
         VALUES ('S', 'm', '1', 0, ?1, 5), ('S', 'm', '2', 1, ?2, 5)",
        rusqlite::params![data("2026-01-01T00:00:00.000Z"), data("soon")],
    )
    .unwrap();
    schema::migrate(&mut conn).unwrap();
    let dates: Vec<Option<i64>> = conn
        .prepare("SELECT published FROM chapters ORDER BY position")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(dates, [Some(1_767_225_600_000), None]);
}
