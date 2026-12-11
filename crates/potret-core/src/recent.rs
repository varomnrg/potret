//! The last uploads, newest first, kept in a small JSON file. It holds public links only.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// How many uploads are remembered.
pub const MAX: usize = 5;

/// One remembered upload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub code: String,
    pub url: String,
    pub title: String,
}

/// The remembered uploads: at most [`MAX`], newest first, no two with the same code.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    entries: Vec<Entry>,
}

impl Recent {
    /// Read the list; a missing or unreadable file gives an empty list.
    pub fn load(path: &Path) -> Recent {
        let mut r: Recent = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        r.normalise();
        r
    }

    /// Write the list (through a temporary file, so a crash never leaves half a file).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }

    /// Add an upload as the newest. Returns the entries that fell off the end, whose
    /// thumbnails can be deleted.
    pub fn push(&mut self, entry: Entry) -> Vec<Entry> {
        self.entries.retain(|e| e.code != entry.code);
        self.entries.insert(0, entry);
        self.entries.split_off(MAX.min(self.entries.len()))
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn find(&self, code: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.code == code)
    }

    fn normalise(&mut self) {
        let mut seen = Vec::new();
        self.entries.retain(|e| {
            let fresh = !seen.contains(&e.code);
            seen.push(e.code.clone());
            fresh
        });
        self.entries.truncate(MAX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: usize) -> Entry {
        Entry {
            code: format!("code{n}"),
            url: format!("https://g.test/code{n}"),
            title: format!("Screenshot {n}"),
        }
    }

    // LAB-97-P3
    #[test]
    fn keeps_five_newest_first_without_duplicates() {
        let mut r = Recent::default();
        for n in 1..=7 {
            r.push(entry(n));
        }
        let codes: Vec<_> = r.entries().iter().map(|e| e.code.as_str()).collect();
        assert_eq!(codes, ["code7", "code6", "code5", "code4", "code3"]);

        let dropped = r.push(entry(4));
        assert!(dropped.is_empty());
        let codes: Vec<_> = r.entries().iter().map(|e| e.code.as_str()).collect();
        assert_eq!(codes, ["code4", "code7", "code6", "code5", "code3"]);

        let dropped = r.push(entry(8));
        assert_eq!(dropped, [entry(3)]);
        assert_eq!(r.entries().len(), MAX);
    }

    // LAB-97-P3
    #[test]
    fn survives_a_write_then_a_read() {
        let dir = std::env::temp_dir().join(format!("potret-recent-{}", std::process::id()));
        let path = dir.join("recent.json");
        let mut r = Recent::default();
        for n in 1..=6 {
            r.push(entry(n));
        }
        r.save(&path).unwrap();
        assert_eq!(Recent::load(&path), r);
        assert_eq!(Recent::load(&path).find("code6"), Some(&entry(6)));
        assert!(Recent::load(&dir.join("missing.json")).entries().is_empty());
        std::fs::write(&path, b"not json").unwrap();
        assert!(Recent::load(&path).entries().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_hand_edited_file_is_tidied_on_load() {
        let dir = std::env::temp_dir().join(format!("potret-recent-tidy-{}", std::process::id()));
        let path = dir.join("recent.json");
        let messy = Recent {
            entries: (1..=9).chain([1]).map(entry).collect(),
        };
        messy.save(&path).unwrap();
        let r = Recent::load(&path);
        assert_eq!(r.entries().len(), MAX);
        assert_eq!(r.entries()[0], entry(1));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
