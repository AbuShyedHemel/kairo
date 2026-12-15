// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScratchpadNote {
    pub id: String,
    pub title: String,
    pub content: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStats {
    pub chars: usize,
    pub words: usize,
    pub lines: usize,
}

pub fn text_stats(content: &str) -> TextStats {
    TextStats {
        chars: content.chars().count(),
        words: content.split_whitespace().count(),
        lines: if content.is_empty() {
            0
        } else {
            content.lines().count()
        },
    }
}

pub struct ScratchpadStore {
    dir: PathBuf,
}

impl ScratchpadStore {
    pub fn open(data_dir: &Path) -> Result<Self> {
        let dir = data_dir.join("scratchpad");
        fs::create_dir_all(&dir)?;
        let store = Self { dir };
        if store.list()?.is_empty() {
            store.save(&ScratchpadNote {
                id: "note-1".to_string(),
                title: "Scratchpad 1".to_string(),
                content: "# Kairo Scratchpad\n\nAutosaved local Markdown notes.\n".to_string(),
                updated_at: Utc::now().timestamp_millis(),
            })?;
        }
        Ok(store)
    }

    pub fn list(&self) -> Result<Vec<ScratchpadNote>> {
        let mut notes = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && let Ok(raw) = fs::read_to_string(&path)
                && let Ok(note) = serde_json::from_str::<ScratchpadNote>(&raw)
            {
                notes.push(note);
            }
        }
        notes.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(notes)
    }

    pub fn save(&self, note: &ScratchpadNote) -> Result<()> {
        let safe_id: String = note
            .id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let path = self.dir.join(format!("{safe_id}.json"));
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(note)?)?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let safe_id: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        let path = self.dir.join(format!("{safe_id}.json"));
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratchpad_stats_and_persistence_work() {
        let dir = std::env::temp_dir().join(format!("kairo-pad-test-{}", uuid::Uuid::new_v4()));
        let store = ScratchpadStore::open(&dir).unwrap();
        let notes = store.list().unwrap();
        assert_eq!(notes.len(), 1);
        let stats = text_stats("hello world\nkairo");
        assert_eq!(stats.words, 3);
        assert_eq!(stats.lines, 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
