pub mod migrations;

use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::core::gate::{is_url_excluded, registrable_domain};

pub const MAX_PAGE_CONTENT_CHARS: usize = 16_000;
pub const MAX_PAGE_SUMMARY_CHARS: usize = 1_000;

pub struct DbState {
    pub conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemorySearchHit {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub domain: String,
    pub workspace_id: String,
    pub visited_at: i64,
    pub snippet: String,
    pub summary: String,
    pub from_memory: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageRecord {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub domain: String,
    pub workspace_id: String,
    pub visited_at: i64,
    pub content_text: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchRecord {
    pub id: i64,
    pub query: String,
    pub workspace_id: String,
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActionRecord {
    pub id: i64,
    pub session_id: String,
    pub workspace_id: String,
    pub tool: String,
    pub args_json: String,
    pub outcome: String,
    pub user_decision: String,
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryExport {
    pub pages: Vec<PageRecord>,
    pub searches: Vec<SearchRecord>,
    pub actions: Vec<ActionRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserPreference {
    pub id: i64,
    pub key: String,
    pub value: String,
    pub evidence_ids: Vec<i64>,
    pub confidence: f64,
    pub created_at: i64,
    pub enabled: bool,
    pub user_edited: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskMetric {
    pub id: i64,
    pub session_id: String,
    pub workspace_id: String,
    pub corrections_count: i64,
    pub denied_gates: i64,
    pub user_stops: i64,
    pub manual_redos: i64,
    pub ts: i64,
}

pub enum ForgetTarget {
    Id(i64),
    Domain(String),
    All,
}

fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in input.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", hash)
}

fn sanitize_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .filter_map(|tok| {
            let cleaned: String = tok
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("\"{}\"", cleaned))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl DbState {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create DB directory: {}", e))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("Failed to open SQLite DB: {}", e))?;
        migrations::run_migrations(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("Failed to open in-memory SQLite DB: {}", e))?;
        migrations::run_migrations(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn index_page(
        &self,
        url: &str,
        title: &str,
        workspace_id: &str,
        content_text: &str,
        summary: &str,
        allow_index: bool,
    ) -> Result<bool, String> {
        if !allow_index || url.trim().is_empty() || is_url_excluded(url) {
            return Ok(false);
        }
        let domain = match registrable_domain(url) {
            Some(d) => d,
            None => return Ok(false),
        };

        let capped_content: String = content_text.chars().take(MAX_PAGE_CONTENT_CHARS).collect();
        let capped_summary: String = summary.chars().take(MAX_PAGE_SUMMARY_CHARS).collect();
        let content_hash = fnv1a_hex(&capped_content);
        let visited_at = now_ts();
        let clean_title = if title.trim().is_empty() {
            url.to_string()
        } else {
            title.trim().chars().take(300).collect()
        };

        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;

        let updated = conn
            .execute(
                "UPDATE pages SET visited_at = ?1, title = ?2, summary = ?3 WHERE url = ?4 AND content_hash = ?5",
                params![visited_at, clean_title, capped_summary, url, content_hash],
            )
            .map_err(|e| format!("Failed to update existing page: {}", e))?;

        if updated == 0 {
            conn.execute(
                "INSERT INTO pages (url, title, domain, workspace_id, visited_at, content_text, summary, content_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    url,
                    clean_title,
                    domain,
                    workspace_id,
                    visited_at,
                    capped_content,
                    capped_summary,
                    content_hash
                ],
            )
            .map_err(|e| format!("Failed to insert page: {}", e))?;
        }

        Ok(true)
    }

    pub fn log_search(&self, query: &str, workspace_id: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO searches (query, workspace_id, ts) VALUES (?1, ?2, ?3)",
            params![query, workspace_id, now_ts()],
        )
        .map_err(|e| format!("Failed to log search: {}", e))?;
        Ok(())
    }

    pub fn log_action(
        &self,
        session_id: &str,
        workspace_id: &str,
        tool: &str,
        args_json: &str,
        outcome: &str,
        user_decision: &str,
    ) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO actions (session_id, workspace_id, tool, args_json, outcome, user_decision, ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session_id,
                workspace_id,
                tool,
                args_json,
                outcome,
                user_decision,
                now_ts()
            ],
        )
        .map_err(|e| format!("Failed to log action: {}", e))?;
        Ok(())
    }

    pub fn memory_search(
        &self,
        query: &str,
        workspace_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemorySearchHit>, String> {
        let lim = limit.clamp(1, 100) as i64;
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;

        let fts_query = sanitize_fts_query(query);
        if fts_query.is_empty() {
            let mut results = Vec::new();
            let sql = if workspace_id.is_some() {
                "SELECT id, url, title, domain, workspace_id, visited_at, substr(content_text, 1, 220), summary
                 FROM pages WHERE workspace_id = ?1 ORDER BY visited_at DESC LIMIT ?2"
            } else {
                "SELECT id, url, title, domain, workspace_id, visited_at, substr(content_text, 1, 220), summary
                 FROM pages ORDER BY visited_at DESC LIMIT ?1"
            };
            let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
            let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<MemorySearchHit> {
                Ok(MemorySearchHit {
                    id: row.get(0)?,
                    url: row.get(1)?,
                    title: row.get(2)?,
                    domain: row.get(3)?,
                    workspace_id: row.get(4)?,
                    visited_at: row.get(5)?,
                    snippet: row.get(6)?,
                    summary: row.get(7)?,
                    from_memory: true,
                })
            };
            let rows = if let Some(ws) = workspace_id {
                stmt.query_map(params![ws, lim], map_row)
            } else {
                stmt.query_map(params![lim], map_row)
            }
            .map_err(|e| e.to_string())?;
            for r in rows {
                results.push(r.map_err(|e| e.to_string())?);
            }
            return Ok(results);
        }

        let sql = if workspace_id.is_some() {
            "SELECT p.id, p.url, p.title, p.domain, p.workspace_id, p.visited_at,
                    snippet(pages_fts, 1, '[', ']', '...', 24), p.summary
             FROM pages_fts
             JOIN pages p ON p.id = pages_fts.rowid
             WHERE pages_fts MATCH ?1 AND p.workspace_id = ?2
             ORDER BY bm25(pages_fts)
             LIMIT ?3"
        } else {
            "SELECT p.id, p.url, p.title, p.domain, p.workspace_id, p.visited_at,
                    snippet(pages_fts, 1, '[', ']', '...', 24), p.summary
             FROM pages_fts
             JOIN pages p ON p.id = pages_fts.rowid
             WHERE pages_fts MATCH ?1
             ORDER BY bm25(pages_fts)
             LIMIT ?2"
        };

        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<MemorySearchHit> {
            Ok(MemorySearchHit {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                domain: row.get(3)?,
                workspace_id: row.get(4)?,
                visited_at: row.get(5)?,
                snippet: row.get(6)?,
                summary: row.get(7)?,
                from_memory: true,
            })
        };

        let rows = if let Some(ws) = workspace_id {
            stmt.query_map(params![fts_query, ws, lim], map_row)
        } else {
            stmt.query_map(params![fts_query, lim], map_row)
        }
        .map_err(|e| e.to_string())?;

        let mut results = Vec::new();
        for r in rows {
            results.push(r.map_err(|e| e.to_string())?);
        }
        Ok(results)
    }

    pub fn memory_forget(&self, target: ForgetTarget) -> Result<usize, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        match target {
            ForgetTarget::Id(id) => conn
                .execute("DELETE FROM pages WHERE id = ?1", params![id])
                .map_err(|e| format!("Failed to delete page {}: {}", id, e)),
            ForgetTarget::Domain(domain) => {
                let norm = domain.trim().to_ascii_lowercase();
                conn.execute("DELETE FROM pages WHERE domain = ?1", params![norm])
                    .map_err(|e| format!("Failed to delete domain '{}': {}", norm, e))
            }
            ForgetTarget::All => {
                let deleted = conn
                    .execute("DELETE FROM pages", [])
                    .map_err(|e| format!("Failed to clear pages: {}", e))?;
                conn.execute("DELETE FROM searches", [])
                    .map_err(|e| format!("Failed to clear searches: {}", e))?;
                conn.execute("DELETE FROM actions", [])
                    .map_err(|e| format!("Failed to clear actions: {}", e))?;
                // Remove model-proposed preferences whose evidence was cleared
                conn.execute("DELETE FROM user_preferences WHERE user_edited = 0", [])
                    .map_err(|e| format!("Failed to clear dependent preferences: {}", e))?;
                Ok(deleted)
            }
        }
    }

    pub fn memory_export(&self) -> Result<MemoryExport, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;

        let mut pages = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT id, url, title, domain, workspace_id, visited_at, content_text, summary FROM pages ORDER BY visited_at DESC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(PageRecord {
                        id: row.get(0)?,
                        url: row.get(1)?,
                        title: row.get(2)?,
                        domain: row.get(3)?,
                        workspace_id: row.get(4)?,
                        visited_at: row.get(5)?,
                        content_text: row.get(6)?,
                        summary: row.get(7)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                pages.push(r.map_err(|e| e.to_string())?);
            }
        }

        let mut searches = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT id, query, workspace_id, ts FROM searches ORDER BY ts DESC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(SearchRecord {
                        id: row.get(0)?,
                        query: row.get(1)?,
                        workspace_id: row.get(2)?,
                        ts: row.get(3)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                searches.push(r.map_err(|e| e.to_string())?);
            }
        }

        let mut actions = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT id, session_id, workspace_id, tool, args_json, outcome, user_decision, ts FROM actions ORDER BY ts DESC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(ActionRecord {
                        id: row.get(0)?,
                        session_id: row.get(1)?,
                        workspace_id: row.get(2)?,
                        tool: row.get(3)?,
                        args_json: row.get(4)?,
                        outcome: row.get(5)?,
                        user_decision: row.get(6)?,
                        ts: row.get(7)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                actions.push(r.map_err(|e| e.to_string())?);
            }
        }

        Ok(MemoryExport {
            pages,
            searches,
            actions,
        })
    }

    pub fn set_user_preference(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO user_preferences (key, value, evidence_ids, confidence, created_at, enabled, user_edited)
             VALUES (?1, ?2, '[]', 1.0, ?3, 1, 1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, enabled = 1, user_edited = 1",
            params![key, value, now_ts()],
        )
        .map_err(|e| format!("Failed to save user preference: {}", e))?;
        Ok(())
    }

    pub fn upsert_learned_preference(
        &self,
        key: &str,
        value: &str,
        evidence_ids: &[i64],
        confidence: f64,
    ) -> Result<bool, String> {
        if evidence_ids.is_empty() {
            return Ok(false);
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        let existing_edited: Option<i64> = conn
            .query_row(
                "SELECT user_edited FROM user_preferences WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .ok();
        if existing_edited == Some(1) {
            // User edits always override the model
            return Ok(false);
        }
        let ev_json = serde_json::to_string(evidence_ids).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "INSERT INTO user_preferences (key, value, evidence_ids, confidence, created_at, enabled, user_edited)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, 0)
             ON CONFLICT(key) DO UPDATE SET
               value = excluded.value,
               evidence_ids = excluded.evidence_ids,
               confidence = excluded.confidence",
            params![key, value, ev_json, confidence, now_ts()],
        )
        .map_err(|e| format!("Failed to save learned preference: {}", e))?;
        Ok(true)
    }

    pub fn list_user_preferences(&self) -> Result<Vec<UserPreference>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT id, key, value, evidence_ids, confidence, created_at, enabled, user_edited FROM user_preferences ORDER BY id DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let ev_str: String = row.get(3)?;
                let evidence_ids: Vec<i64> = serde_json::from_str(&ev_str).unwrap_or_default();
                Ok(UserPreference {
                    id: row.get(0)?,
                    key: row.get(1)?,
                    value: row.get(2)?,
                    evidence_ids,
                    confidence: row.get(4)?,
                    created_at: row.get(5)?,
                    enabled: row.get::<_, i64>(6)? != 0,
                    user_edited: row.get::<_, i64>(7)? != 0,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn get_user_preferences(&self) -> Result<Vec<(String, String)>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT key, value FROM user_preferences WHERE enabled = 1 ORDER BY confidence DESC, id DESC LIMIT 10")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn toggle_user_preference(&self, id: i64, enabled: bool) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        conn.execute(
            "UPDATE user_preferences SET enabled = ?1 WHERE id = ?2",
            params![if enabled { 1 } else { 0 }, id],
        )
        .map_err(|e| format!("Failed to toggle preference: {}", e))?;
        Ok(())
    }

    pub fn delete_user_preference(&self, id: i64) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        conn.execute("DELETE FROM user_preferences WHERE id = ?1", params![id])
            .map_err(|e| format!("Failed to delete preference: {}", e))?;
        Ok(())
    }

    pub fn prune_action_and_dependent_evidence(&self, action_id: i64) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        conn.execute("DELETE FROM actions WHERE id = ?1", params![action_id])
            .map_err(|e| format!("Failed to delete action {}: {}", action_id, e))?;

        let mut prefs = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT id, evidence_ids, user_edited FROM user_preferences")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                prefs.push(r.map_err(|e| e.to_string())?);
            }
        }

        for (pref_id, ev_str, user_edited) in prefs {
            let mut ids: Vec<i64> = serde_json::from_str(&ev_str).unwrap_or_default();
            let before = ids.len();
            ids.retain(|&id| id != action_id);
            if ids.len() != before {
                if ids.is_empty() && user_edited == 0 {
                    conn.execute("DELETE FROM user_preferences WHERE id = ?1", params![pref_id])
                        .map_err(|e| e.to_string())?;
                } else {
                    let updated = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_string());
                    conn.execute(
                        "UPDATE user_preferences SET evidence_ids = ?1 WHERE id = ?2",
                        params![updated, pref_id],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok(())
    }

    pub fn record_task_metric(
        &self,
        session_id: &str,
        workspace_id: &str,
        denied_gates: i64,
        user_stops: i64,
        manual_redos: i64,
    ) -> Result<(), String> {
        let corrections = denied_gates + user_stops + manual_redos;
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO task_metrics (session_id, workspace_id, corrections_count, denied_gates, user_stops, manual_redos, ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session_id,
                workspace_id,
                corrections,
                denied_gates,
                user_stops,
                manual_redos,
                now_ts()
            ],
        )
        .map_err(|e| format!("Failed to record task metric: {}", e))?;
        Ok(())
    }

    pub fn get_task_metrics(&self, limit: usize) -> Result<Vec<TaskMetric>, String> {
        let lim = limit.clamp(1, 200) as i64;
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, workspace_id, corrections_count, denied_gates, user_stops, manual_redos, ts
                 FROM task_metrics ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![lim], |row| {
                Ok(TaskMetric {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    workspace_id: row.get(2)?,
                    corrections_count: row.get(3)?,
                    denied_gates: row.get(4)?,
                    user_stops: row.get(5)?,
                    manual_redos: row.get(6)?,
                    ts: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        out.reverse();
        Ok(out)
    }

    pub fn recent_reflectable_actions(&self, limit: usize) -> Result<Vec<ActionRecord>, String> {
        let lim = limit.clamp(1, 100) as i64;
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, workspace_id, tool, args_json, outcome, user_decision, ts
                 FROM actions ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![lim], |row| {
                Ok(ActionRecord {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    workspace_id: row.get(2)?,
                    tool: row.get(3)?,
                    args_json: row.get(4)?,
                    outcome: row.get(5)?,
                    user_decision: row.get(6)?,
                    ts: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            let rec = r.map_err(|e| e.to_string())?;
            // Never reflect over excluded domains
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&rec.args_json) {
                if let Some(url) = val["url"].as_str() {
                    if is_url_excluded(url) {
                        continue;
                    }
                }
            }
            out.push(rec);
        }
        Ok(out)
    }

    pub fn upsert_workspace_summary(&self, workspace_id: &str, summary: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        let capped: String = summary.chars().take(1_500).collect();
        conn.execute(
            "INSERT INTO workspace_summaries (workspace_id, summary, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(workspace_id) DO UPDATE SET summary = excluded.summary, updated_at = excluded.updated_at",
            params![workspace_id, capped, now_ts()],
        )
        .map_err(|e| format!("Failed to save workspace summary: {}", e))?;
        Ok(())
    }

    pub fn get_workspace_summary(&self, workspace_id: &str) -> Result<Option<String>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "DbState lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare("SELECT summary FROM workspace_summaries WHERE workspace_id = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![workspace_id]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            Ok(Some(row.get(0).map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_domains_never_reach_any_table() {
        let db = DbState::open_in_memory().unwrap();
        assert!(!db
            .index_page(
                "http://localhost:8080/secret",
                "Local",
                "personal",
                "secret local token",
                "local",
                true
            )
            .unwrap());
        assert!(!db
            .index_page(
                "http://169.254.169.254/latest/meta-data",
                "Metadata",
                "personal",
                "iam credentials",
                "meta",
                true
            )
            .unwrap());
        assert!(!db
            .index_page(
                "file:///C:/Users/secret.txt",
                "File",
                "personal",
                "private file",
                "file",
                true
            )
            .unwrap());

        let export = db.memory_export().unwrap();
        assert!(export.pages.is_empty());
        assert!(db
            .memory_search("secret", None, 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn indexes_dedupes_searches_and_forgets_from_fts() {
        let db = DbState::open_in_memory().unwrap();
        assert!(db
            .index_page(
                "https://en.wikipedia.org/wiki/Photosynthesis",
                "Photosynthesis - Wikipedia",
                "research",
                "Photosynthesis is a process used by plants and other organisms to convert light energy.",
                "Plant light conversion",
                true
            )
            .unwrap());
        // Duplicate URL + content_text dedupes to 1 row
        assert!(db
            .index_page(
                "https://en.wikipedia.org/wiki/Photosynthesis",
                "Photosynthesis - Wikipedia",
                "research",
                "Photosynthesis is a process used by plants and other organisms to convert light energy.",
                "Plant light conversion",
                true
            )
            .unwrap());
        assert_eq!(db.memory_export().unwrap().pages.len(), 1);

        let hits = db
            .memory_search("photosynthesis", Some("research"), 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].from_memory);

        // Wrong workspace returns 0 hits when scoped
        assert!(db
            .memory_search("photosynthesis", Some("personal"), 10)
            .unwrap()
            .is_empty());

        // Deleting removes from both pages and FTS5
        let deleted = db.memory_forget(ForgetTarget::Id(hits[0].id)).unwrap();
        assert_eq!(deleted, 1);
        assert!(db
            .memory_search("photosynthesis", Some("research"), 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn logs_actions_and_respects_private_mode() {
        let db = DbState::open_in_memory().unwrap();
        assert!(!db
            .index_page(
                "https://example.com",
                "Example",
                "personal",
                "Private content",
                "summary",
                false
            )
            .unwrap());
        assert!(db.memory_export().unwrap().pages.is_empty());

        db.log_action(
            "sess-1",
            "personal",
            "click",
            r#"{"id":1}"#,
            "executed",
            "approved",
        )
        .unwrap();
        let export = db.memory_export().unwrap();
        assert_eq!(export.actions.len(), 1);
        assert_eq!(export.actions[0].user_decision, "approved");
    }
}
