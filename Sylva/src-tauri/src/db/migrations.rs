use rusqlite::Connection;

pub fn run_migrations(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS pages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            url TEXT NOT NULL,
            title TEXT NOT NULL,
            domain TEXT NOT NULL,
            workspace_id TEXT NOT NULL,
            visited_at INTEGER NOT NULL,
            content_text TEXT NOT NULL,
            summary TEXT NOT NULL,
            content_hash TEXT NOT NULL,
            UNIQUE(url, content_hash)
        );

        CREATE INDEX IF NOT EXISTS idx_pages_workspace ON pages(workspace_id, visited_at DESC);
        CREATE INDEX IF NOT EXISTS idx_pages_domain ON pages(domain);

        CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts USING fts5(
            title,
            content_text,
            summary,
            content='pages',
            content_rowid='id'
        );

        CREATE TRIGGER IF NOT EXISTS pages_ai AFTER INSERT ON pages BEGIN
            INSERT INTO pages_fts(rowid, title, content_text, summary)
            VALUES (new.id, new.title, new.content_text, new.summary);
        END;

        CREATE TRIGGER IF NOT EXISTS pages_ad AFTER DELETE ON pages BEGIN
            INSERT INTO pages_fts(pages_fts, rowid, title, content_text, summary)
            VALUES ('delete', old.id, old.title, old.content_text, old.summary);
        END;

        CREATE TRIGGER IF NOT EXISTS pages_au AFTER UPDATE ON pages BEGIN
            INSERT INTO pages_fts(pages_fts, rowid, title, content_text, summary)
            VALUES ('delete', old.id, old.title, old.content_text, old.summary);
            INSERT INTO pages_fts(rowid, title, content_text, summary)
            VALUES (new.id, new.title, new.content_text, new.summary);
        END;

        CREATE TABLE IF NOT EXISTS searches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            query TEXT NOT NULL,
            workspace_id TEXT NOT NULL,
            ts INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS actions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id TEXT NOT NULL,
            workspace_id TEXT NOT NULL,
            tool TEXT NOT NULL,
            args_json TEXT NOT NULL,
            outcome TEXT NOT NULL,
            user_decision TEXT NOT NULL,
            ts INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS user_preferences (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            key TEXT NOT NULL UNIQUE,
            value TEXT NOT NULL,
            evidence_ids TEXT NOT NULL DEFAULT '[]',
            confidence REAL NOT NULL DEFAULT 1.0,
            created_at INTEGER NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            user_edited INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS workspace_summaries (
            workspace_id TEXT PRIMARY KEY,
            summary TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS task_metrics (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id TEXT NOT NULL,
            workspace_id TEXT NOT NULL,
            corrections_count INTEGER NOT NULL,
            denied_gates INTEGER NOT NULL,
            user_stops INTEGER NOT NULL,
            manual_redos INTEGER NOT NULL,
            ts INTEGER NOT NULL
        );
        "#,
    )
    .map_err(|e| format!("Failed to run DB migrations: {}", e))?;

    // Migrate legacy user_preferences(key, value, updated_at) if present
    let has_evidence: bool = conn
        .prepare("SELECT evidence_ids FROM user_preferences LIMIT 0")
        .is_ok();
    if !has_evidence {
        conn.execute_batch(
            r#"
            ALTER TABLE user_preferences RENAME TO user_preferences_old;
            CREATE TABLE user_preferences (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                key TEXT NOT NULL UNIQUE,
                value TEXT NOT NULL,
                evidence_ids TEXT NOT NULL DEFAULT '[]',
                confidence REAL NOT NULL DEFAULT 1.0,
                created_at INTEGER NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                user_edited INTEGER NOT NULL DEFAULT 0
            );
            INSERT INTO user_preferences (key, value, evidence_ids, confidence, created_at, enabled, user_edited)
            SELECT key, value, '[]', 1.0, updated_at, 1, 1 FROM user_preferences_old;
            DROP TABLE user_preferences_old;
            "#,
        )
        .map_err(|e| format!("Failed to migrate user_preferences: {}", e))?;
    }

    Ok(())
}

