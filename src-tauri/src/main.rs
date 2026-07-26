mod ai;
mod capture;
mod export;
mod key_store;
mod models;
mod storage;

use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

use directories::ProjectDirs;
use reqwest::Client;
use rusqlite::Connection;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::models::{
    AppPaths, AppSettings, Capture, DailySummary, DashboardData, Entry, EntryImage,
    ManualEntryInput, SaveSettingsInput,
};

pub struct AppState {
    db: Mutex<Connection>,
    paths: AppPaths,
    client: Client,
    shortcut_editor_active: AtomicBool,
}

#[tauri::command]
fn get_dashboard(state: State<'_, AppState>, date: String) -> Result<DashboardData, String> {
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    let settings = storage::load_settings(&conn, &state.paths)?;
    Ok(DashboardData {
        date: date.clone(),
        captures: storage::list_captures(&conn, &date)?,
        entries: storage::list_entries(&conn, &date)?,
        summary: storage::get_daily_summary(&conn, &date)?,
        settings,
        has_api_key: key_store::get_api_key()?.is_some(),
    })
}

#[tauri::command]
async fn record_screenshot(app: AppHandle) -> Result<Capture, String> {
    let (settings, has_key) = {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        (
            storage::load_settings(&conn, &state.paths)?,
            key_store::get_api_key()?.is_some(),
        )
    };
    let mut capture = capture::create_screen_capture(&settings)?;
    if !has_key {
        capture.status = "pending_config".to_string();
    }
    {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::insert_capture(&conn, &capture)?;
    }
    let _ = app.emit("capture-updated", &capture.id);
    if has_key {
        spawn_analysis(app.clone(), capture.id.clone());
    }
    Ok(capture)
}

#[tauri::command]
async fn import_image(app: AppHandle, path: String) -> Result<Capture, String> {
    let (settings, has_key) = {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        (
            storage::load_settings(&conn, &state.paths)?,
            key_store::get_api_key()?.is_some(),
        )
    };
    let mut capture = capture::import_capture_file(&path, &settings)?;
    if !has_key {
        capture.status = "pending_config".to_string();
    }
    {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::insert_capture(&conn, &capture)?;
    }
    let _ = app.emit("capture-updated", &capture.id);
    if has_key {
        spawn_analysis(app.clone(), capture.id.clone());
    }
    Ok(capture)
}

#[tauri::command]
async fn read_image_data_url(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || capture::image_data_url(&path))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn read_image_thumbnail_data_url(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || capture::thumbnail_data_url(&path))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
async fn retry_capture_analysis(app: AppHandle, capture_id: String) -> Result<(), String> {
    if key_store::get_api_key()?.is_none() {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::update_capture_status(
            &conn,
            &capture_id,
            "pending_config",
            Some("请先在设置中保存 API Key"),
            None,
        )?;
        let _ = app.emit("capture-updated", &capture_id);
        return Err("请先在设置中保存 API Key".to_string());
    }
    {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::update_capture_status(&conn, &capture_id, "queued", None, None)?;
    }
    spawn_analysis(app.clone(), capture_id.clone());
    let _ = app.emit("capture-updated", &capture_id);
    Ok(())
}

#[tauri::command]
async fn create_manual_entry(
    state: State<'_, AppState>,
    input: ManualEntryInput,
) -> Result<Entry, String> {
    if input.title.trim().is_empty() || input.description.trim().is_empty() {
        return Err("标题和描述不能为空".to_string());
    }
    validate_exact_time(&input.fuzzy_time)?;
    let image_paths = input.image_paths.clone();
    let settings = {
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::load_settings(&conn, &state.paths)?
    };
    let entry_date = input.date.clone();
    let imported_images =
        import_entry_images_in_background(image_paths, settings.clone(), entry_date, 4).await?;
    let entry = {
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::insert_manual_entry(&conn, input)?
    };
    for image in imported_images {
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::attach_entry_image(
            &conn,
            &entry.id,
            &image.file_path,
            Some(&image.thumbnail_path),
            2,
        )?;
    }
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    storage::get_entry(&conn, &entry.id)
}

#[tauri::command]
fn update_entry(state: State<'_, AppState>, entry: Entry) -> Result<Entry, String> {
    if entry.title.trim().is_empty() || entry.description.trim().is_empty() {
        return Err("标题和描述不能为空".to_string());
    }
    validate_exact_time(&entry.fuzzy_time)?;
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    storage::update_entry(&conn, &entry)
}

#[tauri::command]
async fn add_entry_images(
    state: State<'_, AppState>,
    entry_id: String,
    paths: Vec<String>,
) -> Result<Vec<EntryImage>, String> {
    let (settings, entry) = {
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        (
            storage::load_settings(&conn, &state.paths)?,
            storage::get_entry(&conn, &entry_id)?,
        )
    };
    let remaining = 4_usize.saturating_sub(entry.images.len());
    if remaining == 0 {
        return Err("每条日程最多只能保存 4 张图片".to_string());
    }
    let imported_images =
        import_entry_images_in_background(paths, settings, entry.date.clone(), remaining).await?;
    let mut images = Vec::new();
    for image in imported_images {
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        images.push(storage::attach_entry_image(
            &conn,
            &entry_id,
            &image.file_path,
            Some(&image.thumbnail_path),
            2,
        )?);
    }
    Ok(images)
}

#[tauri::command]
fn delete_entry_image(state: State<'_, AppState>, image_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    let paths = storage::delete_entry_image(&conn, &image_id)?;
    drop(conn);
    if let Some((path, thumbnail_path)) = paths {
        let _ = std::fs::remove_file(path);
        if let Some(thumbnail_path) = thumbnail_path {
            let _ = std::fs::remove_file(thumbnail_path);
        }
    }
    Ok(())
}

#[tauri::command]
fn delete_entry(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    storage::delete_entry(&conn, &id)
}

#[tauri::command]
fn delete_capture(state: State<'_, AppState>, id: String, delete_file: bool) -> Result<(), String> {
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    let path = storage::delete_capture(&conn, &id)?;
    drop(conn);
    if delete_file {
        if let Some(path) = path {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

#[tauri::command]
async fn generate_daily_summary(
    app: AppHandle,
    date: String,
    force: bool,
) -> Result<DailySummary, String> {
    let (settings, entries, existing) = {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        (
            storage::load_settings(&conn, &state.paths)?,
            storage::list_entries(&conn, &date)?,
            storage::get_daily_summary(&conn, &date)?,
        )
    };
    if entries.is_empty() {
        return Err("当天还没有可总结的活动条目".to_string());
    }
    if existing.as_ref().is_some_and(|summary| summary.user_edited) && !force {
        return Err("当前日总结已被手动编辑；如需覆盖，请使用强制重写".to_string());
    }
    let api_key =
        key_store::get_api_key()?.ok_or_else(|| "请先在设置中保存 API Key".to_string())?;
    let client = app.state::<AppState>().client.clone();
    let (body, _) =
        ai::generate_daily_summary(&client, &settings, &api_key, &date, &entries).await?;
    let summary = DailySummary {
        date: date.clone(),
        body,
        generated_at: storage::now_string(),
        model: settings.model,
        user_edited: false,
    };
    {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::save_daily_summary(&conn, &summary)?;
    }
    let _ = app.emit("entry-updated", &date);
    Ok(summary)
}

#[tauri::command]
fn save_daily_summary(
    state: State<'_, AppState>,
    date: String,
    body: String,
) -> Result<DailySummary, String> {
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    let settings = storage::load_settings(&conn, &state.paths)?;
    let summary = DailySummary {
        date,
        body,
        generated_at: storage::now_string(),
        model: settings.model,
        user_edited: true,
    };
    storage::save_daily_summary(&conn, &summary)?;
    Ok(summary)
}

#[tauri::command]
fn export_day(state: State<'_, AppState>, date: String, format: String) -> Result<String, String> {
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    let settings = storage::load_settings(&conn, &state.paths)?;
    export::export_day(&conn, &settings, &date, &format)
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    payload: SaveSettingsInput,
) -> Result<AppSettings, String> {
    validate_settings(&payload.settings)?;
    std::fs::create_dir_all(&payload.settings.screenshot_dir).map_err(|err| err.to_string())?;
    std::fs::create_dir_all(&payload.settings.export_dir).map_err(|err| err.to_string())?;
    let current_settings = {
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::load_settings(&conn, &state.paths)?
    };
    if let Some(api_key) = payload
        .api_key
        .as_ref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        key_store::set_api_key(api_key)?;
    }
    replace_global_shortcut(&app, &current_settings.shortcut, &payload.settings.shortcut)?;
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    if let Err(error) = storage::save_settings(&conn, &payload.settings) {
        let _ =
            replace_global_shortcut(&app, &payload.settings.shortcut, &current_settings.shortcut);
        return Err(error);
    }
    Ok(payload.settings)
}

#[tauri::command]
fn clear_api_key() -> Result<(), String> {
    key_store::clear_api_key()
}

#[tauri::command]
fn set_shortcut_capture_mode(state: State<'_, AppState>, active: bool) {
    state
        .shortcut_editor_active
        .store(active, Ordering::Release);
}

#[tauri::command]
fn open_release_page(state: State<'_, AppState>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    let settings = storage::load_settings(&conn, &state.paths)?;
    open_url(&settings.release_url)
}

fn main() {
    if let Err(err) = run() {
        eprintln!("奶酪日记启动失败：{err}");
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let paths = init_paths()?;
    std::fs::create_dir_all(&paths.default_capture_dir)?;
    std::fs::create_dir_all(&paths.default_export_dir)?;
    let conn = storage::init_database(&paths.database_path)?;
    let state = AppState {
        db: Mutex::new(conn),
        paths,
        client: Client::new(),
        shortcut_editor_active: AtomicBool::new(false),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed
                        && !app
                            .state::<AppState>()
                            .shortcut_editor_active
                            .load(Ordering::Acquire)
                    {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = record_screenshot(app).await;
                        });
                    }
                })
                .build(),
        )
        .manage(state)
        .setup(|app| {
            setup_tray(app)?;
            setup_initial_shortcut(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard,
            record_screenshot,
            import_image,
            read_image_data_url,
            read_image_thumbnail_data_url,
            retry_capture_analysis,
            create_manual_entry,
            update_entry,
            add_entry_images,
            delete_entry_image,
            delete_entry,
            delete_capture,
            generate_daily_summary,
            save_daily_summary,
            export_day,
            save_settings,
            clear_api_key,
            set_shortcut_capture_mode,
            open_release_page
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .run(tauri::generate_context!())?;
    Ok(())
}

fn init_paths() -> Result<AppPaths, String> {
    let project = ProjectDirs::from("com", "CheeseDiary", "CheeseDiary")
        .ok_or_else(|| "无法定位应用数据目录".to_string())?;
    let data_dir = project.data_dir().to_path_buf();
    let default_capture_dir = data_dir.join("captures");
    let default_export_dir = data_dir.join("exports");
    Ok(AppPaths {
        database_path: data_dir
            .join("cheese-diary.sqlite3")
            .to_string_lossy()
            .to_string(),
        data_dir: data_dir.to_string_lossy().to_string(),
        default_capture_dir: default_capture_dir.to_string_lossy().to_string(),
        default_export_dir: default_export_dir.to_string_lossy().to_string(),
    })
}

fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开奶酪日记", true, None::<&str>)?;
    let capture = MenuItem::with_id(app, "capture", "截图记录", true, None::<&str>)?;
    let today = MenuItem::with_id(app, "today", "今日记录", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)?;
    let update = MenuItem::with_id(app, "update", "检查更新", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &capture, &today, &settings, &update, &quit])?;
    let icon = app.default_window_icon().cloned();
    let mut tray = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .show_menu_on_left_click(true);
    if let Some(icon) = icon {
        tray = tray.icon(icon);
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "open" => show_main_window(app, "today"),
        "capture" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = record_screenshot(app).await;
            });
        }
        "today" => show_main_window(app, "today"),
        "settings" => show_main_window(app, "settings"),
        "update" => {
            if let Ok(release_url) = release_url_from_app(app) {
                let _ = open_url(&release_url);
            }
        }
        "quit" => app.exit(0),
        _ => {}
    })
    .build(app)?;
    Ok(())
}

fn show_main_window(app: &AppHandle, tab: &str) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
        let _ = app.emit("navigate", tab);
    }
}

fn setup_initial_shortcut(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let shortcut_text = {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::load_settings(&conn, &state.paths)?.shortcut
    };
    let shortcut =
        shortcut_from_text(&shortcut_text).map_err(|err| format!("快捷键配置错误：{err}"))?;
    app.global_shortcut().register(shortcut)?;
    Ok(())
}

fn replace_global_shortcut(
    app: &AppHandle,
    previous_text: &str,
    next_text: &str,
) -> Result<(), String> {
    if previous_text.eq_ignore_ascii_case(next_text) {
        return Ok(());
    }

    let previous = shortcut_from_text(previous_text)?;
    let next = shortcut_from_text(next_text)?;
    let manager = app.global_shortcut();

    manager
        .register(next)
        .map_err(|err| format!("无法注册新的快捷键 {next_text}：{err}"))?;

    if let Err(error) = manager.unregister(previous) {
        let _ = manager.unregister(next);
        return Err(format!("无法停用原快捷键 {previous_text}：{error}"));
    }

    Ok(())
}

fn spawn_analysis(app: AppHandle, capture_id: String) {
    tauri::async_runtime::spawn(async move {
        let result = analyze_capture_inner(&app, &capture_id).await;
        if let Err(err) = result {
            let state = app.state::<AppState>();
            if let Ok(conn) = state.db.lock() {
                let _ =
                    storage::update_capture_status(&conn, &capture_id, "failed", Some(&err), None);
            };
        }
        let _ = app.emit("capture-updated", &capture_id);
        let _ = app.emit("entry-updated", &capture_id);
    });
}

async fn analyze_capture_inner(app: &AppHandle, capture_id: &str) -> Result<(), String> {
    let api_key = match key_store::get_api_key()? {
        Some(value) => value,
        None => {
            let state = app.state::<AppState>();
            let conn = state.db.lock().map_err(|err| err.to_string())?;
            storage::update_capture_status(
                &conn,
                capture_id,
                "pending_config",
                Some("请先在设置中保存 API Key"),
                None,
            )?;
            return Ok(());
        }
    };
    let (capture, settings) = {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        storage::update_capture_status(&conn, capture_id, "analyzing", None, None)?;
        (
            storage::get_capture(&conn, capture_id)?,
            storage::load_settings(&conn, &state.paths)?,
        )
    };
    let client = app.state::<AppState>().client.clone();
    let (draft, raw) = ai::analyze_capture(&client, &settings, &api_key, &capture).await?;
    let capture_path = capture.file_path.clone();
    let capture_date = capture.local_date.clone();
    let thumbnail_path = tauri::async_runtime::spawn_blocking(move || {
        capture::create_entry_thumbnail(&capture_path, &settings, &capture_date)
    })
    .await
    .ok()
    .and_then(Result::ok);
    {
        let state = app.state::<AppState>();
        let conn = state.db.lock().map_err(|err| err.to_string())?;
        let entry = storage::upsert_ai_entry(&conn, capture_id, &draft, &capture.local_date, &raw)?;
        if let Some(thumbnail_path) = thumbnail_path.as_deref() {
            let _ = storage::attach_entry_image(
                &conn,
                &entry.id,
                &capture.file_path,
                Some(thumbnail_path),
                2,
            );
        }
        storage::update_capture_status(&conn, capture_id, "done", None, Some(&raw))?;
    }
    Ok(())
}

async fn import_entry_images_in_background(
    paths: Vec<String>,
    settings: AppSettings,
    date: String,
    limit: usize,
) -> Result<Vec<capture::ImportedEntryImage>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let paths = paths.into_iter().take(limit).collect::<Vec<_>>();
        let mut images = Vec::with_capacity(paths.len());
        for batch in paths.chunks(2) {
            let workers = batch
                .iter()
                .cloned()
                .map(|path| {
                    let settings = settings.clone();
                    let date = date.clone();
                    std::thread::spawn(move || capture::import_entry_image(&path, &settings, &date))
                })
                .collect::<Vec<_>>();
            for worker in workers {
                images.push(
                    worker
                        .join()
                        .map_err(|_| "图片处理线程意外终止".to_string())??,
                );
            }
        }
        Ok(images)
    })
    .await
    .map_err(|err| err.to_string())?
}

fn validate_settings(settings: &AppSettings) -> Result<(), String> {
    if settings.base_url.trim().is_empty() {
        return Err("Base URL 不能为空".to_string());
    }
    if settings.model.trim().is_empty() {
        return Err("Model 不能为空".to_string());
    }
    if !matches!(settings.api_mode.as_str(), "chat_completions" | "responses") {
        return Err("接口类型只能是 chat_completions 或 responses".to_string());
    }
    validate_exact_time(&settings.daily_start_time)?;
    shortcut_from_text(&settings.shortcut).map(|_| ())
}

fn validate_exact_time(value: &str) -> Result<(), String> {
    chrono::NaiveTime::parse_from_str(value, "%H:%M")
        .map(|_| ())
        .map_err(|_| "时间格式必须为 HH:mm".to_string())
}

fn shortcut_from_text(text: &str) -> Result<Shortcut, String> {
    let mut modifiers = Modifiers::empty();
    let mut code = None;
    for raw in text.split('+') {
        let part = raw.trim().to_ascii_uppercase();
        match part.as_str() {
            "CTRL" | "CONTROL" => modifiers |= Modifiers::CONTROL,
            "ALT" => modifiers |= Modifiers::ALT,
            "SHIFT" => modifiers |= Modifiers::SHIFT,
            "CMD" | "COMMAND" | "SUPER" | "WIN" | "META" => modifiers |= Modifiers::SUPER,
            "A" => code = Some(Code::KeyA),
            "B" => code = Some(Code::KeyB),
            "C" => code = Some(Code::KeyC),
            "D" => code = Some(Code::KeyD),
            "E" => code = Some(Code::KeyE),
            "F" => code = Some(Code::KeyF),
            "G" => code = Some(Code::KeyG),
            "H" => code = Some(Code::KeyH),
            "I" => code = Some(Code::KeyI),
            "J" => code = Some(Code::KeyJ),
            "K" => code = Some(Code::KeyK),
            "L" => code = Some(Code::KeyL),
            "M" => code = Some(Code::KeyM),
            "N" => code = Some(Code::KeyN),
            "O" => code = Some(Code::KeyO),
            "P" => code = Some(Code::KeyP),
            "Q" => code = Some(Code::KeyQ),
            "R" => code = Some(Code::KeyR),
            "S" => code = Some(Code::KeyS),
            "T" => code = Some(Code::KeyT),
            "U" => code = Some(Code::KeyU),
            "V" => code = Some(Code::KeyV),
            "W" => code = Some(Code::KeyW),
            "X" => code = Some(Code::KeyX),
            "Y" => code = Some(Code::KeyY),
            "Z" => code = Some(Code::KeyZ),
            "0" => code = Some(Code::Digit0),
            "1" => code = Some(Code::Digit1),
            "2" => code = Some(Code::Digit2),
            "3" => code = Some(Code::Digit3),
            "4" => code = Some(Code::Digit4),
            "5" => code = Some(Code::Digit5),
            "6" => code = Some(Code::Digit6),
            "7" => code = Some(Code::Digit7),
            "8" => code = Some(Code::Digit8),
            "9" => code = Some(Code::Digit9),
            _ => return Err(format!("暂不支持的快捷键片段：{raw}")),
        }
    }
    let code = code.ok_or_else(|| "快捷键必须包含一个字母或数字键".to_string())?;
    if modifiers.is_empty() {
        return Err("快捷键至少需要一个修饰键，例如 Ctrl+Alt+R".to_string());
    }
    Ok(Shortcut::new(Some(modifiers), code))
}

fn release_url_from_app(app: &AppHandle) -> Result<String, String> {
    let state = app.state::<AppState>();
    let conn = state.db.lock().map_err(|err| err.to_string())?;
    Ok(storage::load_settings(&conn, &state.paths)?.release_url)
}

fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|err| err.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|err| err.to_string())?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|err| err.to_string())?;
        return Ok(());
    }
    #[allow(unreachable_code)]
    Err("当前平台不支持打开链接".to_string())
}

#[cfg(test)]
mod tests {
    use super::shortcut_from_text;

    #[test]
    fn parses_default_shortcut() {
        assert!(shortcut_from_text("Ctrl+Alt+R").is_ok());
    }
}
