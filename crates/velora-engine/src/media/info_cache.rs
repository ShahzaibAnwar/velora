//! Video details yt-dlp already fetched, kept on disk for a few hours.
//!
//! Sites such as YouTube throttle a connection that asks for details too often. The Add dialog needs
//! them to list qualities and the download needs them again to find the streams; keeping them means
//! the site is asked once. The files hold temporary stream links, so they are removed when those
//! links would have expired.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

/// Stream links on YouTube stay valid for about six hours.
const MAX_AGE: Duration = Duration::from_secs(5 * 3600);

pub struct InfoCache {
    dir: Option<PathBuf>,
}

impl InfoCache {
    pub fn new(dir: Option<PathBuf>) -> Self {
        let cache = Self { dir };
        cache.purge();
        cache
    }

    fn path(&self, url: &str) -> Option<PathBuf> {
        let name: String = Sha256::digest(url.as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect();
        self.dir.as_ref().map(|d| d.join(format!("{name}.json")))
    }

    pub fn put(&self, url: &str, json: &[u8]) {
        self.purge();
        let (Some(dir), Some(path)) = (&self.dir, self.path(url)) else { return };
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, json)) {
            tracing::warn!(error = %e, "couldn't keep video details");
        }
    }

    /// The details for `url` if they are at most `max_age` old.
    pub fn get(&self, url: &str, max_age: Duration) -> Option<PathBuf> {
        self.path(url).filter(|p| age(p).is_some_and(|a| a <= max_age.min(MAX_AGE)))
    }

    /// The details for a download, as long as their stream links should still work.
    pub fn get_for_download(&self, url: &str) -> Option<PathBuf> {
        self.get(url, MAX_AGE)
    }

    pub fn remove(&self, url: &str) {
        if let Some(p) = self.path(url) {
            let _ = std::fs::remove_file(p);
        }
    }

    fn purge(&self) {
        let Some(entries) = self.dir.as_ref().and_then(|d| std::fs::read_dir(d).ok()) else { return };
        for p in entries.flatten().map(|e| e.path()) {
            if p.extension().is_some_and(|e| e == "json") && age(&p).is_some_and(|a| a > MAX_AGE) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

fn age(path: &std::path::Path) -> Option<Duration> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    Some(SystemTime::now().duration_since(modified).unwrap_or_default())
}
