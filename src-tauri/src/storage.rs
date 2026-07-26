use std::collections::HashMap;
use std::path::Path;

use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::models::{
    AppPaths, AppSettings, Capture, DailySummary, Entry, EntryImage, ManualEntryInput,
    DEFAULT_API_MODE, DEFAULT_KIMI_BASE_URL, DEFAULT_KIMI_MODEL, LEGACY_OPENAI_BASE_URL,
    LEGACY_OPENAI_MODEL,
};

pub fn init_database(database_path: &str) -> Result<Connection, String> {
    if let Some(parent) = Path::new(database_path).parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let conn = Connection::open(database_path).map_err(|err| err.to_string())?;
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS captures (
            id TEXT PRIMARY KEY,
            file_path TEXT NOT NULL,
            created_at TEXT NOT NULL,
            local_date TEXT NOT NULL,
            app_name TEXT,
            process_name TEXT,
            window_title TEXT,
            status TEXT NOT NULL,
            error_message TEXT,
            raw_ai_output TEXT
        );

        CREATE TABLE IF NOT EXISTS entries (
            id TEXT PRIMARY KEY,
            capture_id TEXT,
            date TEXT NOT NULL,
            fuzzy_time TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL,
            location TEXT,
            people TEXT,
            task TEXT,
            confidence REAL,
            source_type TEXT NOT NULL,
            user_locked INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            start_time TEXT,
            end_time TEXT,
            duration_minutes INTEGER,
            FOREIGN KEY(capture_id) REFERENCES captures(id) ON DELETE SET NULL
        );

        CREATE TABLE IF NOT EXISTS entry_images (
            id TEXT PRIMARY KEY,
            entry_id TEXT NOT NULL,
            file_path TEXT NOT NULL,
            thumbnail_path TEXT,
            thumbnail_version INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            FOREIGN KEY(entry_id) REFERENCES entries(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS daily_summaries (
            date TEXT PRIMARY KEY,
            body TEXT NOT NULL,
            generated_at TEXT NOT NULL,
            model TEXT NOT NULL,
            user_edited INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        "#,
    )
    .map_err(|err| err.to_string())?;
    migrate_entry_image_thumbnails(&conn)?;
    Ok(conn)
}

fn migrate_entry_image_thumbnails(conn: &Connection) -> Result<(), String> {
    let mut statement = conn
        .prepare("PRAGMA table_info(entry_images)")
        .map_err(|err| err.to_string())?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|err| err.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    if !columns.iter().any(|column| column == "thumbnail_path") {
        conn.execute(
            "ALTER TABLE entry_images ADD COLUMN thumbnail_path TEXT",
            [],
        )
        .map_err(|err| err.to_string())?;
    }
    if !columns.iter().any(|column| column == "thumbnail_version") {
        conn.execute(
            "ALTER TABLE entry_images ADD COLUMN thumbnail_version INTEGER NOT NULL DEFAULT 1",
            [],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn load_settings(conn: &Connection, paths: &AppPaths) -> Result<AppSettings, String> {
    let defaults = AppSettings::defaults(paths);
    let mut stmt = conn
        .prepare("SELECT key, value FROM settings")
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|err| err.to_string())?;
    let mut values = HashMap::new();
    for row in rows {
        let (key, value) = row.map_err(|err| err.to_string())?;
        values.insert(key, value);
    }
    let mut settings = AppSettings {
        base_url: values.remove("base_url").unwrap_or(defaults.base_url),
        model: values.remove("model").unwrap_or(defaults.model),
        api_mode: values.remove("api_mode").unwrap_or(defaults.api_mode),
        shortcut: values.remove("shortcut").unwrap_or(defaults.shortcut),
        daily_start_time: values
            .remove("daily_start_time")
            .unwrap_or(defaults.daily_start_time),
        screenshot_dir: values
            .remove("screenshot_dir")
            .unwrap_or(defaults.screenshot_dir),
        export_dir: values.remove("export_dir").unwrap_or(defaults.export_dir),
        language: values.remove("language").unwrap_or(defaults.language),
        release_url: values.remove("release_url").unwrap_or(defaults.release_url),
    };
    migrate_legacy_openai_defaults(&mut settings);
    Ok(settings)
}

fn migrate_legacy_openai_defaults(settings: &mut AppSettings) {
    if settings.base_url == LEGACY_OPENAI_BASE_URL && settings.model == LEGACY_OPENAI_MODEL {
        settings.base_url = DEFAULT_KIMI_BASE_URL.to_string();
        settings.model = DEFAULT_KIMI_MODEL.to_string();
        settings.api_mode = DEFAULT_API_MODE.to_string();
    }
}

pub fn save_settings(conn: &Connection, settings: &AppSettings) -> Result<(), String> {
    let pairs = [
        ("base_url", settings.base_url.as_str()),
        ("model", settings.model.as_str()),
        ("api_mode", settings.api_mode.as_str()),
        ("shortcut", settings.shortcut.as_str()),
        ("daily_start_time", settings.daily_start_time.as_str()),
        ("screenshot_dir", settings.screenshot_dir.as_str()),
        ("export_dir", settings.export_dir.as_str()),
        ("language", settings.language.as_str()),
        ("release_url", settings.release_url.as_str()),
    ];
    for (key, value) in pairs {
        conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|err| err.to_string())?;
    }
    Ok(())
}

pub fn insert_capture(conn: &Connection, capture: &Capture) -> Result<(), String> {
    conn.execute(
        "INSERT INTO captures(id, file_path, created_at, local_date, app_name, process_name, window_title, status, error_message, raw_ai_output)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            &capture.id,
            &capture.file_path,
            &capture.created_at,
            &capture.local_date,
            capture.app_name.as_deref(),
            capture.process_name.as_deref(),
            capture.window_title.as_deref(),
            &capture.status,
            capture.error_message.as_deref(),
            capture.raw_ai_output.as_deref()
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn get_capture(conn: &Connection, id: &str) -> Result<Capture, String> {
    conn.query_row(
        "SELECT id, file_path, created_at, local_date, app_name, process_name, window_title, status, error_message, raw_ai_output
         FROM captures WHERE id = ?1",
        params![id],
        capture_from_row,
    )
    .map_err(|err| err.to_string())
}

pub fn list_captures(conn: &Connection, date: &str) -> Result<Vec<Capture>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, file_path, created_at, local_date, app_name, process_name, window_title, status, error_message, raw_ai_output
             FROM captures WHERE local_date = ?1 ORDER BY created_at DESC",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params![date], capture_from_row)
        .map_err(|err| err.to_string())?;
    collect_rows(rows)
}

pub fn update_capture_status(
    conn: &Connection,
    id: &str,
    status: &str,
    error_message: Option<&str>,
    raw_ai_output: Option<&str>,
) -> Result<(), String> {
    conn.execute(
        "UPDATE captures SET status = ?2, error_message = ?3, raw_ai_output = COALESCE(?4, raw_ai_output) WHERE id = ?1",
        params![id, status, error_message, raw_ai_output],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn delete_capture(conn: &Connection, id: &str) -> Result<Option<String>, String> {
    let path: Option<String> = conn
        .query_row(
            "SELECT file_path FROM captures WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|err| err.to_string())?;
    conn.execute("DELETE FROM entries WHERE capture_id = ?1", params![id])
        .map_err(|err| err.to_string())?;
    conn.execute("DELETE FROM captures WHERE id = ?1", params![id])
        .map_err(|err| err.to_string())?;
    Ok(path)
}

pub fn upsert_ai_entry(
    conn: &Connection,
    capture_id: &str,
    draft: &crate::models::AiEntryDraft,
    fallback_date: &str,
    raw: &str,
) -> Result<Entry, String> {
    if let Some(existing) = find_entry_by_capture(conn, capture_id)? {
        if existing.user_locked {
            return Ok(existing);
        }
        let now = now_string();
        let date = draft
            .date
            .clone()
            .unwrap_or_else(|| fallback_date.to_string());
        let fuzzy_time = draft
            .fuzzy_time
            .clone()
            .unwrap_or_else(|| "今天".to_string());
        conn.execute(
            "UPDATE entries SET date = ?2, fuzzy_time = ?3, title = ?4, description = ?5, location = ?6, people = ?7, task = ?8, confidence = ?9, updated_at = ?10 WHERE id = ?1",
            params![
                &existing.id,
                &date,
                &fuzzy_time,
                &draft.title,
                &draft.description,
                draft.location.as_deref(),
                draft.people.as_deref(),
                draft.task.as_deref(),
                draft.confidence,
                &now
            ],
        )
        .map_err(|err| err.to_string())?;
        if let Ok(capture) = get_capture(conn, capture_id) {
            let _ = attach_entry_image(conn, &existing.id, &capture.file_path, None, 1);
        }
        return get_entry(conn, &existing.id);
    }

    let now = now_string();
    let entry = Entry {
        id: Uuid::new_v4().to_string(),
        capture_id: Some(capture_id.to_string()),
        date: draft
            .date
            .clone()
            .unwrap_or_else(|| fallback_date.to_string()),
        fuzzy_time: draft
            .fuzzy_time
            .clone()
            .unwrap_or_else(|| "今天".to_string()),
        title: draft.title.clone(),
        description: draft.description.clone(),
        location: empty_to_none(draft.location.clone()),
        people: empty_to_none(draft.people.clone()),
        task: empty_to_none(draft.task.clone()),
        confidence: draft.confidence,
        source_type: "ai".to_string(),
        user_locked: false,
        created_at: now.clone(),
        updated_at: now,
        start_time: None,
        end_time: None,
        duration_minutes: None,
        images: Vec::new(),
    };
    insert_entry(conn, &entry)?;
    if let Ok(capture) = get_capture(conn, capture_id) {
        let _ = attach_entry_image(conn, &entry.id, &capture.file_path, None, 1);
    }
    conn.execute(
        "UPDATE captures SET raw_ai_output = ?2 WHERE id = ?1",
        params![capture_id, raw],
    )
    .map_err(|err| err.to_string())?;
    Ok(entry)
}

pub fn insert_manual_entry(conn: &Connection, input: ManualEntryInput) -> Result<Entry, String> {
    let now = now_string();
    let entry = Entry {
        id: Uuid::new_v4().to_string(),
        capture_id: None,
        date: input.date,
        fuzzy_time: input.fuzzy_time,
        title: input.title,
        description: input.description,
        location: empty_to_none(input.location),
        people: empty_to_none(input.people),
        task: empty_to_none(input.task),
        confidence: Some(1.0),
        source_type: "manual".to_string(),
        user_locked: true,
        created_at: now.clone(),
        updated_at: now,
        start_time: empty_to_none(input.start_time),
        end_time: empty_to_none(input.end_time),
        duration_minutes: input.duration_minutes,
        images: Vec::new(),
    };
    insert_entry(conn, &entry)?;
    Ok(entry)
}

pub fn insert_entry(conn: &Connection, entry: &Entry) -> Result<(), String> {
    conn.execute(
        "INSERT INTO entries(id, capture_id, date, fuzzy_time, title, description, location, people, task, confidence, source_type, user_locked, created_at, updated_at, start_time, end_time, duration_minutes)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            &entry.id,
            entry.capture_id.as_deref(),
            &entry.date,
            &entry.fuzzy_time,
            &entry.title,
            &entry.description,
            entry.location.as_deref(),
            entry.people.as_deref(),
            entry.task.as_deref(),
            entry.confidence,
            &entry.source_type,
            bool_to_int(entry.user_locked),
            &entry.created_at,
            &entry.updated_at,
            entry.start_time.as_deref(),
            entry.end_time.as_deref(),
            entry.duration_minutes
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn get_entry(conn: &Connection, id: &str) -> Result<Entry, String> {
    let mut entry = conn
        .query_row(
        "SELECT id, capture_id, date, fuzzy_time, title, description, location, people, task, confidence, source_type, user_locked, created_at, updated_at, start_time, end_time, duration_minutes
         FROM entries WHERE id = ?1",
        params![id],
        entry_from_row,
    )
        .map_err(|err| err.to_string())?;
    entry.images = list_entry_images(conn, &entry.id)?;
    Ok(entry)
}

pub fn list_entries(conn: &Connection, date: &str) -> Result<Vec<Entry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, capture_id, date, fuzzy_time, title, description, location, people, task, confidence, source_type, user_locked, created_at, updated_at, start_time, end_time, duration_minutes
             FROM entries WHERE date = ?1 ORDER BY created_at ASC",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params![date], entry_from_row)
        .map_err(|err| err.to_string())?;
    let mut entries = collect_rows(rows)?;
    hydrate_entry_images(conn, &mut entries)?;
    Ok(entries)
}

pub fn update_entry(conn: &Connection, entry: &Entry) -> Result<Entry, String> {
    let now = now_string();
    conn.execute(
        "UPDATE entries SET date = ?2, fuzzy_time = ?3, title = ?4, description = ?5, location = ?6, people = ?7, task = ?8, confidence = ?9, source_type = ?10, user_locked = 1, updated_at = ?11, start_time = ?12, end_time = ?13, duration_minutes = ?14 WHERE id = ?1",
        params![
            &entry.id,
            &entry.date,
            &entry.fuzzy_time,
            &entry.title,
            &entry.description,
            entry.location.as_deref(),
            entry.people.as_deref(),
            entry.task.as_deref(),
            entry.confidence,
            &entry.source_type,
            &now,
            entry.start_time.as_deref(),
            entry.end_time.as_deref(),
            entry.duration_minutes
        ],
    )
    .map_err(|err| err.to_string())?;
    get_entry(conn, &entry.id)
}

pub fn delete_entry(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM entries WHERE id = ?1", params![id])
        .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn attach_entry_image(
    conn: &Connection,
    entry_id: &str,
    file_path: &str,
    thumbnail_path: Option<&str>,
    thumbnail_version: i64,
) -> Result<EntryImage, String> {
    if image_count(conn, entry_id)? >= 4 {
        return Err("每条日程最多只能保存 4 张图片".to_string());
    }
    let existing = conn
        .query_row(
            "SELECT id, entry_id, file_path, thumbnail_path, thumbnail_version, created_at FROM entry_images WHERE entry_id = ?1 AND file_path = ?2 LIMIT 1",
            params![entry_id, file_path],
            entry_image_from_row,
        )
        .optional()
        .map_err(|err| err.to_string())?;
    if let Some(image) = existing {
        if image.thumbnail_path.is_none() && thumbnail_path.is_some() {
            conn.execute(
                "UPDATE entry_images SET thumbnail_path = ?2, thumbnail_version = ?3 WHERE id = ?1",
                params![&image.id, thumbnail_path, thumbnail_version],
            )
            .map_err(|err| err.to_string())?;
            return get_entry_image(conn, &image.id);
        }
        return Ok(image);
    }
    let image = EntryImage {
        id: Uuid::new_v4().to_string(),
        entry_id: entry_id.to_string(),
        file_path: file_path.to_string(),
        thumbnail_path: thumbnail_path.map(str::to_string),
        thumbnail_version,
        created_at: now_string(),
    };
    conn.execute(
        "INSERT INTO entry_images(id, entry_id, file_path, thumbnail_path, thumbnail_version, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            &image.id,
            &image.entry_id,
            &image.file_path,
            image.thumbnail_path.as_deref(),
            image.thumbnail_version,
            &image.created_at
        ],
    )
    .map_err(|err| err.to_string())?;
    Ok(image)
}

pub fn delete_entry_image(
    conn: &Connection,
    image_id: &str,
) -> Result<Option<(String, Option<String>)>, String> {
    let paths: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT file_path, thumbnail_path FROM entry_images WHERE id = ?1",
            params![image_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|err| err.to_string())?;
    conn.execute("DELETE FROM entry_images WHERE id = ?1", params![image_id])
        .map_err(|err| err.to_string())?;
    Ok(paths)
}

pub fn find_entry_by_capture(conn: &Connection, capture_id: &str) -> Result<Option<Entry>, String> {
    conn.query_row(
        "SELECT id, capture_id, date, fuzzy_time, title, description, location, people, task, confidence, source_type, user_locked, created_at, updated_at, start_time, end_time, duration_minutes
         FROM entries WHERE capture_id = ?1 LIMIT 1",
        params![capture_id],
        entry_from_row,
    )
    .optional()
    .map_err(|err| err.to_string())
}

pub fn get_daily_summary(conn: &Connection, date: &str) -> Result<Option<DailySummary>, String> {
    conn.query_row(
        "SELECT date, body, generated_at, model, user_edited FROM daily_summaries WHERE date = ?1",
        params![date],
        |row| {
            Ok(DailySummary {
                date: row.get(0)?,
                body: row.get(1)?,
                generated_at: row.get(2)?,
                model: row.get(3)?,
                user_edited: row.get::<_, i64>(4)? != 0,
            })
        },
    )
    .optional()
    .map_err(|err| err.to_string())
}

pub fn save_daily_summary(conn: &Connection, summary: &DailySummary) -> Result<(), String> {
    conn.execute(
        "INSERT INTO daily_summaries(date, body, generated_at, model, user_edited)
         VALUES(?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(date) DO UPDATE SET body = excluded.body, generated_at = excluded.generated_at, model = excluded.model, user_edited = excluded.user_edited",
        params![&summary.date, &summary.body, &summary.generated_at, &summary.model, bool_to_int(summary.user_edited)],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub fn now_string() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn capture_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Capture> {
    Ok(Capture {
        id: row.get(0)?,
        file_path: row.get(1)?,
        created_at: row.get(2)?,
        local_date: row.get(3)?,
        app_name: row.get(4)?,
        process_name: row.get(5)?,
        window_title: row.get(6)?,
        status: row.get(7)?,
        error_message: row.get(8)?,
        raw_ai_output: row.get(9)?,
    })
}

fn entry_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        capture_id: row.get(1)?,
        date: row.get(2)?,
        fuzzy_time: row.get(3)?,
        title: row.get(4)?,
        description: row.get(5)?,
        location: row.get(6)?,
        people: row.get(7)?,
        task: row.get(8)?,
        confidence: row.get(9)?,
        source_type: row.get(10)?,
        user_locked: row.get::<_, i64>(11)? != 0,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        start_time: row.get(14)?,
        end_time: row.get(15)?,
        duration_minutes: row.get(16)?,
        images: Vec::new(),
    })
}

fn hydrate_entry_images(conn: &Connection, entries: &mut [Entry]) -> Result<(), String> {
    for entry in entries {
        entry.images = list_entry_images(conn, &entry.id)?;
    }
    Ok(())
}

fn list_entry_images(conn: &Connection, entry_id: &str) -> Result<Vec<EntryImage>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, entry_id, file_path, thumbnail_path, thumbnail_version, created_at FROM entry_images WHERE entry_id = ?1 ORDER BY created_at ASC",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map(params![entry_id], entry_image_from_row)
        .map_err(|err| err.to_string())?;
    collect_rows(rows)
}

fn get_entry_image(conn: &Connection, image_id: &str) -> Result<EntryImage, String> {
    conn.query_row(
        "SELECT id, entry_id, file_path, thumbnail_path, thumbnail_version, created_at FROM entry_images WHERE id = ?1",
        params![image_id],
        entry_image_from_row,
    )
    .map_err(|err| err.to_string())
}

fn image_count(conn: &Connection, entry_id: &str) -> Result<i64, String> {
    conn.query_row(
        "SELECT COUNT(*) FROM entry_images WHERE entry_id = ?1",
        params![entry_id],
        |row| row.get(0),
    )
    .map_err(|err| err.to_string())
}

fn entry_image_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EntryImage> {
    Ok(EntryImage {
        id: row.get(0)?,
        entry_id: row.get(1)?,
        file_path: row.get(2)?,
        thumbnail_path: row.get(3)?,
        thumbnail_version: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn collect_rows<T, I>(rows: I) -> Result<Vec<T>, String>
where
    I: IntoIterator<Item = rusqlite::Result<T>>,
{
    let mut values = Vec::new();
    for row in rows {
        values.push(row.map_err(|err| err.to_string())?);
    }
    Ok(values)
}

fn bool_to_int(value: bool) -> i64 {
    if value {
        1
    } else {
        0
    }
}

fn empty_to_none(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}
