use crate::models::{
    Analysis, Excerpt, ExcerptSummary, SaveExcerptInput, UpdateExcerptInput,
};
use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub fn open_user_db(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("无法创建数据目录：{e}"))?;
    }
    let conn = Connection::open(path).map_err(|e| format!("无法打开本地数据库：{e}"))?;
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        CREATE TABLE IF NOT EXISTS excerpts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            text TEXT NOT NULL,
            context TEXT NOT NULL DEFAULT '',
            source_app TEXT NOT NULL DEFAULT '',
            window_title TEXT NOT NULL DEFAULT '',
            source_title TEXT NOT NULL DEFAULT '',
            source_locator TEXT NOT NULL DEFAULT '',
            tags TEXT NOT NULL DEFAULT '',
            note TEXT NOT NULL DEFAULT '',
            analysis TEXT,
            model TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_excerpts_updated ON excerpts(updated_at DESC);
        CREATE TABLE IF NOT EXISTS lookup_cache (
            cache_key TEXT PRIMARY KEY,
            analysis TEXT NOT NULL,
            model TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
    )
    .map_err(|e| format!("初始化本地数据库失败：{e}"))?;
    Ok(conn)
}

fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn save_excerpt(conn: &Connection, input: &SaveExcerptInput) -> Result<i64, String> {
    let text = input.text.trim();
    if text.is_empty() {
        return Err("摘抄内容不能为空。".to_string());
    }
    let analysis_json = match &input.analysis {
        Some(a) => Some(serde_json::to_string(a).map_err(|e| e.to_string())?),
        None => None,
    };
    let model = input.analysis.as_ref().map(|a| a.model.clone());
    let ts = now();
    conn.execute(
        "INSERT INTO excerpts(text, context, source_app, window_title, source_title, source_locator, tags, note, analysis, model, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            text,
            input.context.trim(),
            input.source_app.trim(),
            input.window_title.trim(),
            input.source_title.trim(),
            input.source_locator.trim(),
            input.tags.trim(),
            input.note.trim(),
            analysis_json,
            model,
            ts
        ],
    )
    .map_err(|e| format!("保存摘抄失败：{e}"))?;
    Ok(conn.last_insert_rowid())
}

pub fn list_excerpts(conn: &Connection, query: &str) -> Result<Vec<ExcerptSummary>, String> {
    let q = query.trim();
    let mut out = Vec::new();
    let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<ExcerptSummary> {
        let has_analysis: i64 = row.get(10)?;
        Ok(ExcerptSummary {
            id: row.get(0)?,
            text: row.get(1)?,
            context: row.get(2)?,
            source_app: row.get(3)?,
            window_title: row.get(4)?,
            source_title: row.get(5)?,
            source_locator: row.get(6)?,
            tags: row.get(7)?,
            note: row.get(8)?,
            created_at: row.get(11)?,
            updated_at: row.get(12)?,
            has_analysis: has_analysis > 0,
            model: row.get(9)?,
        })
    };
    if q.is_empty() {
        let mut stmt = conn
            .prepare(
                "SELECT id,text,context,source_app,window_title,source_title,source_locator,tags,note,model,
                        CASE WHEN analysis IS NOT NULL AND analysis != '' THEN 1 ELSE 0 END,
                        created_at, updated_at
                 FROM excerpts ORDER BY updated_at DESC, id DESC LIMIT 500",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], map_row).map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    } else {
        let pattern = format!("%{q}%");
        let mut stmt = conn
            .prepare(
                "SELECT id,text,context,source_app,window_title,source_title,source_locator,tags,note,model,
                        CASE WHEN analysis IS NOT NULL AND analysis != '' THEN 1 ELSE 0 END,
                        created_at, updated_at
                 FROM excerpts
                 WHERE text LIKE ?1 OR source_title LIKE ?1 OR source_locator LIKE ?1 OR tags LIKE ?1 OR note LIKE ?1 OR window_title LIKE ?1
                 ORDER BY updated_at DESC, id DESC LIMIT 500",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![pattern], map_row)
            .map_err(|e| e.to_string())?;
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
    }
    Ok(out)
}

pub fn get_excerpt(conn: &Connection, id: i64) -> Result<Option<Excerpt>, String> {
    conn.query_row(
        "SELECT id,text,context,source_app,window_title,source_title,source_locator,tags,note,analysis,created_at,updated_at
         FROM excerpts WHERE id = ?1",
        params![id],
        |row| {
            let analysis_raw: Option<String> = row.get(9)?;
            let analysis: Option<Analysis> = analysis_raw
                .as_deref()
                .and_then(|s| serde_json::from_str::<Analysis>(s).ok());
            Ok(Excerpt {
                id: row.get(0)?,
                text: row.get(1)?,
                context: row.get(2)?,
                source_app: row.get(3)?,
                window_title: row.get(4)?,
                source_title: row.get(5)?,
                source_locator: row.get(6)?,
                tags: row.get(7)?,
                note: row.get(8)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
                analysis,
            })
        },
    )
    .optional()
    .map_err(|e| format!("读取摘抄失败：{e}"))
}

pub fn update_excerpt(conn: &Connection, input: &UpdateExcerptInput) -> Result<(), String> {
    let changed = conn
        .execute(
            "UPDATE excerpts SET source_title = ?2, source_locator = ?3, tags = ?4, note = ?5, updated_at = ?6 WHERE id = ?1",
            params![
                input.id,
                input.source_title.trim(),
                input.source_locator.trim(),
                input.tags.trim(),
                input.note.trim(),
                now()
            ],
        )
        .map_err(|e| format!("更新摘抄失败：{e}"))?;
    if changed == 0 {
        return Err("摘抄不存在或已被删除。".to_string());
    }
    Ok(())
}

pub fn delete_excerpt(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM excerpts WHERE id = ?1", params![id])
        .map_err(|e| format!("删除摘抄失败：{e}"))?;
    Ok(())
}

pub fn cache_get(conn: &Connection, key: &str) -> Option<Analysis> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT analysis FROM lookup_cache WHERE cache_key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    raw.and_then(|s| serde_json::from_str::<Analysis>(&s).ok())
}

pub fn cache_put(conn: &Connection, key: &str, analysis: &Analysis) -> Result<(), String> {
    let json = serde_json::to_string(analysis).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO lookup_cache(cache_key, analysis, model, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(cache_key) DO UPDATE SET analysis = excluded.analysis, model = excluded.model, created_at = excluded.created_at",
        params![key, json, analysis.model, now()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
