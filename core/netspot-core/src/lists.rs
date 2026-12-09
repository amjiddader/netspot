//! Blocklist download with an on-disk cache, so the last good list still works offline.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::blocklist::Blocklist;

#[derive(Serialize, Default, Debug)]
pub struct SyncReport {
    pub rules: usize,
    /// Domains found in each url, in the order the urls were given.
    pub counts: Vec<usize>,
    pub ok: usize,
    pub failed: usize,
    pub errors: Vec<String>,
}

fn cache_file(dir: &Path, url: &str) -> PathBuf {
    // FNV-1a keeps file names short and free of URL characters.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    dir.join(format!("{h:016x}.txt"))
}

/// Loads the cached lists only (no network). Used at start-up.
pub fn load_cached(list: &Blocklist, dir: &Path, urls: &[String]) -> usize {
    let texts: Vec<String> = urls.iter().filter_map(|u| std::fs::read_to_string(cache_file(dir, u)).ok()).collect();
    list.replace_from_texts(texts.iter().map(String::as_str))
}

/// Downloads every url, falls back to the cached copy per url, and replaces the list.
pub async fn sync(list: &Blocklist, dir: &Path, urls: &[String]) -> SyncReport {
    let mut report = SyncReport::default();
    let _ = std::fs::create_dir_all(dir);
    let mut texts = Vec::new();
    for url in urls {
        let before = texts.len();
        match crate::fetch::get(url).await {
            Ok(text) => {
                let _ = std::fs::write(cache_file(dir, url), &text);
                texts.push(text);
                report.ok += 1;
            }
            Err(e) => {
                report.failed += 1;
                report.errors.push(format!("{url}: {e}"));
                if let Ok(text) = std::fs::read_to_string(cache_file(dir, url)) {
                    texts.push(text);
                }
            }
        }
        report.counts.push(match texts.get(before) {
            Some(t) => Blocklist::new().replace_from_texts([t.as_str()]),
            None => 0,
        });
    }
    report.rules = list.replace_from_texts(texts.iter().map(String::as_str));
    report
}
