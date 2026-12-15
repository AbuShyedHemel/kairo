// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::Result;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snippet {
    pub id: String,
    pub trigger: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct SnippetStore {
    path: PathBuf,
    snippets: Vec<Snippet>,
}

impl SnippetStore {
    pub fn load_or_init(data_dir: &Path) -> Result<Self> {
        fs::create_dir_all(data_dir)?;
        let path = data_dir.join("snippets.json");
        let snippets = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str(&raw).unwrap_or_else(|_| default_snippets())
        } else {
            let defaults = default_snippets();
            let raw = serde_json::to_string_pretty(&defaults)?;
            fs::write(&path, raw)?;
            defaults
        };
        Ok(Self { path, snippets })
    }

    pub fn list(&self) -> &[Snippet] {
        &self.snippets
    }

    pub fn search(&self, query: &str) -> Vec<&Snippet> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.snippets.iter().collect();
        }
        self.snippets
            .iter()
            .filter(|s| {
                s.trigger.to_lowercase().contains(&q)
                    || s.title.to_lowercase().contains(&q)
                    || s.body.to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn upsert(&mut self, snippet: Snippet) -> Result<()> {
        if let Some(existing) = self.snippets.iter_mut().find(|s| s.id == snippet.id) {
            *existing = snippet;
        } else {
            self.snippets.push(snippet);
        }
        self.save()
    }

    pub fn remove(&mut self, id: &str) -> Result<bool> {
        let before = self.snippets.len();
        self.snippets.retain(|s| s.id != id);
        if self.snippets.len() != before {
            self.save()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn save(&self) -> Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(&self.snippets)?)?;
        fs::rename(tmp, &self.path)?;
        Ok(())
    }
}

pub fn expand_snippet(body: &str, clipboard: Option<&str>) -> String {
    let now = Local::now();
    let date = now.format("%Y-%m-%d").to_string();
    let time = now.format("%H:%M:%S").to_string();
    let datetime = now.format("%Y-%m-%d %H:%M").to_string();
    let clip = clipboard.unwrap_or("");
    let uuid = Uuid::new_v4().to_string();

    body.replace("{{date}}", &date)
        .replace("{{time}}", &time)
        .replace("{{datetime}}", &datetime)
        .replace("{{clipboard}}", clip)
        .replace("{{uuid}}", &uuid)
}

fn default_snippets() -> Vec<Snippet> {
    vec![
        Snippet {
            id: "iso-date".to_string(),
            trigger: ";date".to_string(),
            title: "Today's ISO Date".to_string(),
            body: "{{date}}".to_string(),
        },
        Snippet {
            id: "timestamp".to_string(),
            trigger: ";now".to_string(),
            title: "Date & Time Stamp".to_string(),
            body: "{{datetime}}".to_string(),
        },
        Snippet {
            id: "uuid".to_string(),
            trigger: ";uuid".to_string(),
            title: "Random UUID v4".to_string(),
            body: "{{uuid}}".to_string(),
        },
        Snippet {
            id: "md-link".to_string(),
            trigger: ";link".to_string(),
            title: "Markdown Link from Clipboard".to_string(),
            body: "[link]({{clipboard}})".to_string(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_expansion_substitutes_variables() {
        let out = expand_snippet(
            "Clip={{clipboard}} UUID={{uuid}}",
            Some("https://kairo.dev"),
        );
        assert!(out.starts_with("Clip=https://kairo.dev UUID="));
        assert_eq!(out.len(), "Clip=https://kairo.dev UUID=".len() + 36);
    }
}
