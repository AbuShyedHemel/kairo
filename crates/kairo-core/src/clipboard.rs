// SPDX-License-Identifier: GPL-3.0-or-later

use crate::url_cleaner::{clean_url, looks_like_http_url};
use anyhow::Result;
use chrono::Utc;
use regex::RegexBuilder;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClipboardItemKind {
    Text,
    Url,
    Image,
    Files,
}

impl ClipboardItemKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ClipboardItemKind::Text => "text",
            ClipboardItemKind::Url => "url",
            ClipboardItemKind::Image => "image",
            ClipboardItemKind::Files => "files",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "url" => ClipboardItemKind::Url,
            "image" => ClipboardItemKind::Image,
            "files" => ClipboardItemKind::Files,
            _ => ClipboardItemKind::Text,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardEntry {
    pub id: i64,
    pub sha256: String,
    pub kind: ClipboardItemKind,
    pub text_content: Option<String>,
    pub mime_type: String,
    pub blob_path: Option<String>,
    pub preview: String,
    pub byte_size: usize,
    pub pinned: bool,
    pub source_app: Option<String>,
    pub created_at: i64,
    pub last_used_at: i64,
}

pub struct ClipboardStore {
    conn: Connection,
    blobs_dir: PathBuf,
}

impl ClipboardStore {
    pub fn open(data_dir: &Path) -> Result<Self> {
        fs::create_dir_all(data_dir)?;
        let blobs_dir = data_dir.join("clipboard-blobs");
        fs::create_dir_all(&blobs_dir)?;
        let db_path = data_dir.join("clipboard.db");
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS entries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                sha256 TEXT NOT NULL UNIQUE,
                kind TEXT NOT NULL,
                text_content TEXT,
                mime_type TEXT NOT NULL,
                blob_path TEXT,
                preview TEXT NOT NULL,
                byte_size INTEGER NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                source_app TEXT,
                created_at INTEGER NOT NULL,
                last_used_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_entries_sort ON entries(pinned DESC, last_used_at DESC);",
        )?;
        Ok(Self { conn, blobs_dir })
    }

    pub fn count(&self) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }

    pub fn insert_text(
        &self,
        raw_text: &str,
        source_app: Option<&str>,
        auto_clean_urls: bool,
        max_history: usize,
    ) -> Result<(ClipboardEntry, Option<String>)> {
        let mut cleaned_notice: Option<String> = None;
        let final_text = if auto_clean_urls {
            if let Some(cleaned) = clean_url(raw_text) {
                cleaned_notice = Some(cleaned.cleaned.clone());
                cleaned.cleaned
            } else {
                raw_text.to_string()
            }
        } else {
            raw_text.to_string()
        };

        let kind = if looks_like_http_url(&final_text) {
            ClipboardItemKind::Url
        } else {
            ClipboardItemKind::Text
        };
        let preview = make_preview(&final_text, 120);
        let hash = sha256_hex(final_text.as_bytes());
        let now = Utc::now().timestamp_millis();
        let byte_size = final_text.len();

        self.conn.execute(
            "INSERT INTO entries (sha256, kind, text_content, mime_type, blob_path, preview, byte_size, pinned, source_app, created_at, last_used_at)
             VALUES (?1, ?2, ?3, 'text/plain', NULL, ?4, ?5, 0, ?6, ?7, ?7)
             ON CONFLICT(sha256) DO UPDATE SET last_used_at = excluded.last_used_at, source_app = COALESCE(excluded.source_app, entries.source_app)",
            params![hash, kind.as_str(), final_text, preview, byte_size as i64, source_app, now],
        )?;

        self.trim_unpinned(max_history)?;
        let entry = self.get_by_hash(&hash)?;
        Ok((entry, cleaned_notice))
    }

    pub fn insert_image_png(
        &self,
        png_bytes: &[u8],
        source_app: Option<&str>,
        max_history: usize,
    ) -> Result<ClipboardEntry> {
        let hash = sha256_hex(png_bytes);
        let blob_file = self.blobs_dir.join(format!("{hash}.png"));
        if !blob_file.exists() {
            fs::write(&blob_file, png_bytes)?;
        }
        let now = Utc::now().timestamp_millis();
        let preview = format!(
            "Image ({})",
            crate::metrics::format_bytes(png_bytes.len() as u64)
        );

        self.conn.execute(
            "INSERT INTO entries (sha256, kind, text_content, mime_type, blob_path, preview, byte_size, pinned, source_app, created_at, last_used_at)
             VALUES (?1, 'image', NULL, 'image/png', ?2, ?3, ?4, 0, ?5, ?6, ?6)
             ON CONFLICT(sha256) DO UPDATE SET last_used_at = excluded.last_used_at",
            params![
                hash,
                blob_file.to_string_lossy().as_ref(),
                preview,
                png_bytes.len() as i64,
                source_app,
                now
            ],
        )?;

        self.trim_unpinned(max_history)?;
        self.get_by_hash(&hash)
    }

    pub fn query(
        &self,
        search: &str,
        regex_mode: bool,
        limit: usize,
    ) -> Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, sha256, kind, text_content, mime_type, blob_path, preview, byte_size, pinned, source_app, created_at, last_used_at
             FROM entries
             ORDER BY pinned DESC, last_used_at DESC
             LIMIT ?1",
        )?;
        let fetch_limit = if search.trim().is_empty() {
            limit as i64
        } else {
            (limit * 4).max(500) as i64
        };
        let rows = stmt.query_map([fetch_limit], row_to_entry)?;
        let needle = search.trim();
        let compiled_re = if regex_mode && !needle.is_empty() {
            RegexBuilder::new(needle)
                .case_insensitive(true)
                .build()
                .ok()
        } else {
            None
        };
        let lower_needle = needle.to_lowercase();

        let mut results = Vec::new();
        for row in rows {
            let entry = row?;
            if needle.is_empty() {
                results.push(entry);
            } else {
                let hay = entry.text_content.as_deref().unwrap_or(&entry.preview);
                let matched = if let Some(ref re) = compiled_re {
                    re.is_match(hay)
                } else {
                    hay.to_lowercase().contains(&lower_needle)
                };
                if matched {
                    results.push(entry);
                }
            }
            if results.len() >= limit {
                break;
            }
        }
        Ok(results)
    }

    pub fn get_by_id(&self, id: i64) -> Result<Option<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, sha256, kind, text_content, mime_type, blob_path, preview, byte_size, pinned, source_app, created_at, last_used_at
             FROM entries WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map([id], row_to_entry)?;
        if let Some(row) = rows.next() {
            Ok(Some(row?))
        } else {
            Ok(None)
        }
    }

    fn get_by_hash(&self, hash: &str) -> Result<ClipboardEntry> {
        let mut stmt = self.conn.prepare(
            "SELECT id, sha256, kind, text_content, mime_type, blob_path, preview, byte_size, pinned, source_app, created_at, last_used_at
             FROM entries WHERE sha256 = ?1",
        )?;
        Ok(stmt.query_row([hash], row_to_entry)?)
    }

    pub fn touch_used(&self, id: i64) -> Result<()> {
        let now = Utc::now().timestamp_millis();
        self.conn.execute(
            "UPDATE entries SET last_used_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }

    pub fn toggle_pin(&self, id: i64) -> Result<bool> {
        let current: i64 =
            self.conn
                .query_row("SELECT pinned FROM entries WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
        let next = if current == 0 { 1 } else { 0 };
        self.conn.execute(
            "UPDATE entries SET pinned = ?1 WHERE id = ?2",
            params![next, id],
        )?;
        Ok(next == 1)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        if let Some(entry) = self.get_by_id(id)?
            && let Some(blob) = entry.blob_path
        {
            let _ = fs::remove_file(blob);
        }
        self.conn
            .execute("DELETE FROM entries WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn clear(&self, keep_pinned: bool) -> Result<usize> {
        let mut stmt = if keep_pinned {
            self.conn.prepare(
                "SELECT blob_path FROM entries WHERE pinned = 0 AND blob_path IS NOT NULL",
            )?
        } else {
            self.conn
                .prepare("SELECT blob_path FROM entries WHERE blob_path IS NOT NULL")?
        };
        let paths: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
            .collect();
        for p in paths {
            let _ = fs::remove_file(p);
        }

        let deleted = if keep_pinned {
            self.conn
                .execute("DELETE FROM entries WHERE pinned = 0", [])?
        } else {
            self.conn.execute("DELETE FROM entries", [])?
        };
        Ok(deleted)
    }

    pub fn prune_older_than_minutes(&self, minutes: u64) -> Result<usize> {
        let cutoff = Utc::now().timestamp_millis() - (minutes as i64 * 60_000);
        let mut stmt = self.conn.prepare(
            "SELECT blob_path FROM entries WHERE pinned = 0 AND last_used_at < ?1 AND blob_path IS NOT NULL",
        )?;
        let paths: Vec<String> = stmt
            .query_map([cutoff], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
            .collect();
        for p in paths {
            let _ = fs::remove_file(p);
        }
        let deleted = self.conn.execute(
            "DELETE FROM entries WHERE pinned = 0 AND last_used_at < ?1",
            [cutoff],
        )?;
        Ok(deleted)
    }

    fn trim_unpinned(&self, max_history: usize) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT id, blob_path FROM entries WHERE pinned = 0 ORDER BY last_used_at DESC LIMIT -1 OFFSET ?1",
        )?;
        let stale: Vec<(i64, Option<String>)> = stmt
            .query_map([max_history as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .filter_map(Result::ok)
            .collect();
        for (id, blob) in stale {
            if let Some(p) = blob {
                let _ = fs::remove_file(p);
            }
            self.conn
                .execute("DELETE FROM entries WHERE id = ?1", [id])?;
        }
        Ok(())
    }
}

fn row_to_entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<ClipboardEntry> {
    let kind_str: String = r.get(2)?;
    let pinned_int: i64 = r.get(8)?;
    let byte_size: i64 = r.get(7)?;
    Ok(ClipboardEntry {
        id: r.get(0)?,
        sha256: r.get(1)?,
        kind: ClipboardItemKind::from_db_str(&kind_str),
        text_content: r.get(3)?,
        mime_type: r.get(4)?,
        blob_path: r.get(5)?,
        preview: r.get(6)?,
        byte_size: byte_size.max(0) as usize,
        pinned: pinned_int != 0,
        source_app: r.get(9)?,
        created_at: r.get(10)?,
        last_used_at: r.get(11)?,
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn make_preview(text: &str, max_chars: usize) -> String {
    let single_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single_line.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_store_inserts_dedups_pins_searches_and_clears() {
        let dir = std::env::temp_dir().join(format!("kairo-clip-test-{}", uuid::Uuid::new_v4()));
        let store = ClipboardStore::open(&dir).unwrap();

        let (e1, cleaned) = store
            .insert_text(
                "https://example.com/?utm_source=test&id=7",
                Some("firefox"),
                true,
                10,
            )
            .unwrap();
        assert_eq!(cleaned.as_deref(), Some("https://example.com/?id=7"));
        assert_eq!(e1.kind, ClipboardItemKind::Url);

        let (e2, _) = store
            .insert_text("hello kairo world", None, true, 10)
            .unwrap();
        assert!(store.toggle_pin(e2.id).unwrap());

        let found = store.query("kairo", false, 10).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].pinned);

        store.clear(true).unwrap();
        assert_eq!(store.count().unwrap(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
