//! On-disk cache for page images and covers, and content-type sniffing.
//!
//! Entries are keyed by the image URL and stored as `<dir>/<ab>/<sha256>`.
//! Reading an entry bumps its modification time; when the cache grows past
//! its limit, the least recently used entries are deleted.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use sha2::{Digest, Sha256};

/// Detects the image type from its first bytes. Hosts often send
/// `application/octet-stream` (MangaKatana) or the wrong type, so the
/// declared content type isn't trusted.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    let b = bytes;
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.len() >= 12 && &b[4..8] == b"ftyp" && matches!(&b[8..12], b"avif" | b"avis") {
        Some("image/avif")
    } else if b.starts_with(&[0xFF, 0x0A])
        || b.starts_with(&[
            0, 0, 0, 0x0C, b'J', b'X', b'L', b' ', 0x0D, 0x0A, 0x87, 0x0A,
        ])
    {
        Some("image/jxl")
    } else if b.starts_with(b"BM") && b.len() > 14 {
        Some("image/bmp")
    } else {
        None
    }
}

#[derive(Debug)]
pub struct ImageCache {
    dir: PathBuf,
    max_bytes: u64,
    total: AtomicU64,
    evicting: Mutex<()>,
    tmp_counter: AtomicU64,
}

impl ImageCache {
    /// Opens (creating if needed) a cache in `dir` that keeps at most
    /// `max_bytes` (approximately; eviction runs after writes).
    pub fn open(dir: impl Into<PathBuf>, max_bytes: u64) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let total = entries(&dir)?.iter().map(|e| e.size).sum();
        Ok(Self {
            dir,
            max_bytes,
            total: AtomicU64::new(total),
            evicting: Mutex::new(()),
            tmp_counter: AtomicU64::new(0),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Bytes currently stored.
    pub fn size(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    fn path(&self, key: &str) -> PathBuf {
        let hash = hex::encode(Sha256::digest(key.as_bytes()));
        self.dir.join(&hash[..2]).join(hash)
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.path(key);
        let bytes = fs::read(&path).ok()?;
        // Mark as recently used. Failure only affects eviction order.
        if let Ok(f) = fs::File::options().write(true).open(&path) {
            let _ = f.set_modified(SystemTime::now());
        }
        Some(bytes)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.path(key).is_file()
    }

    pub fn put(&self, key: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(key);
        let dir = path.parent().expect("cache paths have a parent");
        fs::create_dir_all(dir)?;
        let n = self.tmp_counter.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{}-{n}.tmp", std::process::id()));
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(bytes)?;
        }
        let replaced = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        let len = bytes.len() as u64;
        let total = if len >= replaced {
            self.total.fetch_add(len - replaced, Ordering::Relaxed) + (len - replaced)
        } else {
            self.total.fetch_sub(replaced - len, Ordering::Relaxed) - (replaced - len)
        };
        if total > self.max_bytes {
            self.evict()?;
        }
        Ok(())
    }

    /// Deletes least recently used entries until the cache is at 90% of its limit.
    fn evict(&self) -> io::Result<()> {
        let Ok(_guard) = self.evicting.try_lock() else {
            return Ok(()); // someone else is already evicting
        };
        let mut all = entries(&self.dir)?;
        let mut total: u64 = all.iter().map(|e| e.size).sum();
        let target = self.max_bytes / 10 * 9;
        all.sort_by_key(|e| e.modified);
        for e in all {
            if total <= target {
                break;
            }
            if fs::remove_file(&e.path).is_ok() {
                total -= e.size;
            }
        }
        self.total.store(total, Ordering::Relaxed);
        Ok(())
    }

    pub fn clear(&self) -> io::Result<()> {
        let _guard = self.evicting.lock().unwrap();
        for e in entries(&self.dir)? {
            let _ = fs::remove_file(e.path);
        }
        self.total.store(0, Ordering::Relaxed);
        Ok(())
    }
}

struct Entry {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

fn entries(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for shard in fs::read_dir(dir)? {
        let shard = shard?;
        if !shard.file_type()?.is_dir() {
            continue;
        }
        for file in fs::read_dir(shard.path())? {
            let file = file?;
            let name = file.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue; // temp file of an in-progress write
            }
            let meta = file.metadata()?;
            if meta.is_file() {
                out.push(Entry {
                    path: file.path(),
                    size: meta.len(),
                    modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn sniffs_common_formats() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]), Some("image/jpeg"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(sniff(b"GIF89a...."), Some("image/gif"));
        assert_eq!(sniff(b"RIFF\x10\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"\0\0\0\x1cftypavif\0\0"), Some("image/avif"));
        assert_eq!(sniff(b"<!DOCTYPE html>"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn stores_reads_and_evicts_least_recently_used() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(dir.path(), 2500).unwrap();
        cache.put("a", &[1; 1000]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        cache.put("b", &[2; 1000]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        // Touch "a" so "b" becomes the oldest.
        assert_eq!(cache.get("a").unwrap().len(), 1000);
        std::thread::sleep(Duration::from_millis(20));
        cache.put("c", &[3; 1000]).unwrap();

        assert!(cache.contains("a"));
        assert!(!cache.contains("b"));
        assert!(cache.contains("c"));
        assert_eq!(cache.size(), 2000);

        // Reopening recomputes the size; replacing an entry doesn't double count.
        let cache = ImageCache::open(dir.path(), 2500).unwrap();
        assert_eq!(cache.size(), 2000);
        cache.put("c", &[4; 500]).unwrap();
        assert_eq!(cache.size(), 1500);
        assert_eq!(cache.get("c").unwrap(), vec![4; 500]);

        cache.clear().unwrap();
        assert_eq!(cache.size(), 0);
        assert!(cache.get("a").is_none());
    }
}
