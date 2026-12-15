//! Files of downloaded chapters: a folder per chapter holding its pages as
//! `001.jpg`, `002.png`, … (`library::downloads` keeps track of which
//! folder is which chapter's).

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// Longest file or folder name made from a title (in characters). A page's
/// path is the downloads folder, then source, title and chapter folders:
/// this keeps it under Windows' 260 characters.
const MAX_NAME: usize = 60;

/// `name` as a file or folder name that works on Windows, macOS and Linux:
/// no `\ / : * ? " < > |` or control characters, no trailing dots or spaces,
/// none of Windows' reserved names, not empty and not too long.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut out = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.chars().count() > MAX_NAME {
        out = out.chars().take(MAX_NAME).collect();
    }
    let out = out.trim_end_matches(['.', ' ']).trim_start();
    if out.is_empty() {
        return "_".into();
    }
    let stem = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        format!("_{out}")
    } else {
        out.to_owned()
    }
}

/// The file extension for an image type (from `images::sniff`).
pub fn extension(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/jxl" => "jxl",
        "image/bmp" => "bmp",
        _ => "img",
    }
}

/// `root` joined with a download's `/`-separated folder.
pub fn chapter_dir(root: &Path, dir: &str) -> PathBuf {
    let mut path = root.to_owned();
    for part in dir
        .split('/')
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
    {
        path.push(part);
    }
    path
}

/// The pages saved in a chapter's folder, by index (0-based). Unfinished
/// files (`.part`) and anything not named like a page are left out.
pub fn saved_pages(dir: &Path) -> io::Result<BTreeMap<u32, PathBuf>> {
    let mut pages = BTreeMap::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(pages),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "part") || !path.is_file() {
            continue;
        }
        let number = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse::<u32>().ok());
        if let Some(n) = number.filter(|n| *n > 0) {
            pages.insert(n - 1, path);
        }
    }
    Ok(pages)
}

/// Saves page `index` of a chapter of `total` pages. It's written under
/// another name first, so a page that's there is whole. Returns its path.
pub fn save_page(
    dir: &Path,
    index: u32,
    total: u32,
    bytes: &[u8],
    mime: &str,
) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let width = total.to_string().len().max(3);
    let name = format!("{:0width$}.{}", index + 1, extension(mime));
    let path = dir.join(&name);
    let part = dir.join(format!("{name}.part"));
    fs::write(&part, bytes)?;
    fs::rename(&part, &path)?;
    Ok(path)
}

/// Deletes a chapter's folder, then its title's and source's folders if
/// that left them empty (never `root` itself).
pub fn remove_chapter(root: &Path, dir: &str) -> io::Result<()> {
    let path = chapter_dir(root, dir);
    match fs::remove_dir_all(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut parent = path.parent();
    while let Some(p) = parent {
        if p == root || !p.starts_with(root) || fs::remove_dir(p).is_err() {
            break;
        }
        parent = p.parent();
    }
    Ok(())
}

/// Bytes in a folder and everything in it (0 if it isn't there).
pub fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    fs::read_dir(path)
        .map(|entries| entries.flatten().map(|e| size(&e.path())).sum())
        .unwrap_or(0)
}

/// Moves the top-level folders `names` (the downloads' source folders) from
/// `from` to `to`. Nothing is moved if `to` already has one of them, or if
/// `to` is inside `from`. If moving fails part way, what was moved is put
/// back.
pub fn move_folders(from: &Path, to: &Path, names: &[String]) -> io::Result<()> {
    if from == to {
        return Ok(());
    }
    if to.starts_with(from) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the new folder is inside the current one",
        ));
    }
    let mut names: Vec<&str> = names.iter().map(String::as_str).collect();
    names.sort_unstable();
    names.dedup();
    names.retain(|n| from.join(n).exists());
    for n in &names {
        if to.join(n).exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{} already has a folder named {n}", to.display()),
            ));
        }
    }
    fs::create_dir_all(to)?;

    // Renaming is instant (and all or nothing per folder) on one drive.
    let mut renamed = Vec::new();
    let mut rename_failed = false;
    for n in &names {
        if fs::rename(from.join(n), to.join(n)).is_err() {
            rename_failed = true;
            break;
        }
        renamed.push(*n);
    }
    if !rename_failed {
        let _ = fs::remove_dir(from); // if that left it empty
        return Ok(());
    }
    for n in renamed {
        fs::rename(to.join(n), from.join(n))?;
    }

    // Another drive: copy everything, then delete the originals.
    let mut copied = Vec::new();
    for n in &names {
        if let Err(e) = copy_dir(&from.join(n), &to.join(n)) {
            let _ = fs::remove_dir_all(to.join(n));
            for c in copied {
                let _ = fs::remove_dir_all(to.join(c));
            }
            return Err(e);
        }
        copied.push(*n);
    }
    for n in &names {
        if let Err(e) = fs::remove_dir_all(from.join(n)) {
            tracing::warn!(
                "couldn't delete {} after copying it: {e}",
                from.join(n).display()
            );
        }
    }
    let _ = fs::remove_dir(from);
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_everywhere() {
        assert_eq!(
            safe_name("Solo Leveling: Ragnarok"),
            "Solo Leveling_ Ragnarok"
        );
        assert_eq!(safe_name("What?/Why\\ <not>|\"*"), "What__Why_ _not____");
        assert_eq!(safe_name("  The End...  "), "The End");
        assert_eq!(safe_name("tabs\tand\nnew  lines"), "tabs and new lines");
        assert_eq!(safe_name(""), "_");
        assert_eq!(safe_name(".."), "_");
        assert_eq!(safe_name("con"), "_con");
        assert_eq!(safe_name("NUL.txt"), "_NUL.txt");
        assert_eq!(safe_name("COM1"), "_COM1");
        assert_eq!(safe_name("Comic"), "Comic");
        assert_eq!(safe_name("Console"), "Console");
        assert_eq!(
            safe_name("Academy’s Genius Swordmaster"),
            "Academy’s Genius Swordmaster"
        );
        let long = "あ".repeat(200);
        assert_eq!(safe_name(&long).chars().count(), MAX_NAME);
        // Cut to length, it still doesn't end in a dot or space.
        let dotted = format!("{}. x", "a".repeat(MAX_NAME - 1));
        assert_eq!(safe_name(&dotted), "a".repeat(MAX_NAME - 1));
    }

    #[test]
    fn chapter_dir_stays_inside_root() {
        let root = Path::new("/r");
        assert_eq!(
            chapter_dir(root, "S/T/Chapter 1"),
            Path::new("/r/S/T/Chapter 1")
        );
        assert_eq!(chapter_dir(root, "../x/./y"), Path::new("/r/x/y"));
    }

    #[test]
    fn pages_are_saved_whole_and_found_again() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("S/T/Chapter 1");
        save_page(&dir, 0, 12, b"one", "image/jpeg").unwrap();
        save_page(&dir, 9, 12, b"ten", "image/png").unwrap();
        // A page that was being written when the app stopped.
        fs::write(dir.join("003.jpg.part"), b"half").unwrap();
        fs::write(dir.join("notes.txt"), b"").unwrap();
        let pages = saved_pages(&dir).unwrap();
        assert_eq!(pages.keys().copied().collect::<Vec<_>>(), [0, 9]);
        assert_eq!(pages[&9].file_name().unwrap(), "010.png");
        assert_eq!(fs::read(&pages[&0]).unwrap(), b"one");
        // Long chapters get wider numbers, so names sort.
        let p = save_page(&dir, 4, 1200, b"x", "image/webp").unwrap();
        assert_eq!(p.file_name().unwrap(), "0005.webp");
        assert!(saved_pages(&tmp.path().join("missing")).unwrap().is_empty());
    }

    #[test]
    fn removing_a_chapter_tidies_up_empty_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("downloads");
        save_page(&chapter_dir(&root, "S/T/One"), 0, 1, b"1", "image/png").unwrap();
        save_page(&chapter_dir(&root, "S/T/Two"), 0, 1, b"2", "image/png").unwrap();
        assert_eq!(size(&root), 2);
        remove_chapter(&root, "S/T/One").unwrap();
        assert!(root.join("S/T/Two").exists());
        remove_chapter(&root, "S/T/Two").unwrap();
        assert!(!root.join("S").exists());
        assert!(root.exists());
        // Already gone is fine.
        remove_chapter(&root, "S/T/Two").unwrap();
    }

    #[test]
    fn moving_the_downloads_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let (from, to) = (tmp.path().join("old"), tmp.path().join("new"));
        save_page(&from.join("A/T/One"), 0, 1, b"1", "image/png").unwrap();
        save_page(&from.join("B/T/One"), 0, 1, b"2", "image/png").unwrap();
        fs::write(from.join("theirs.txt"), b"not ours").unwrap();
        let names = ["A".to_owned(), "B".to_owned(), "gone".to_owned()];

        // Not into itself.
        assert!(move_folders(&from, &from.join("sub"), &names).is_err());
        // Not over a folder that's there.
        fs::create_dir_all(to.join("B")).unwrap();
        assert!(move_folders(&from, &to, &names).is_err());
        assert!(from.join("A/T/One/001.png").exists());
        fs::remove_dir(to.join("B")).unwrap();

        move_folders(&from, &to, &names).unwrap();
        assert_eq!(fs::read(to.join("A/T/One/001.png")).unwrap(), b"1");
        assert_eq!(fs::read(to.join("B/T/One/001.png")).unwrap(), b"2");
        assert!(!from.join("A").exists());
        // Only the downloads' folders move.
        assert!(from.join("theirs.txt").exists());

        let mut copied = tmp.path().join("copy");
        copy_dir(&to, &copied).unwrap();
        assert_eq!(size(&copied), 2);
        copied.push("A");
        assert!(copied.join("T/One/001.png").exists());
    }
}
