mod ai;
mod capture;
mod dictionary;
mod models;
mod settings;
mod storage;

use ai::AiConfig;
use models::{
    Analysis, CharDetail, Excerpt, ExcerptSummary, LocalLookup, LookupRequest, PublicSettings,
    SaveExcerptInput, SettingsInput, UpdateExcerptInput,
};
use rusqlite::{Connection, OpenFlags};
use settings::{StoredSettings, DEFAULT_HOTKEY};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

#[derive(Clone, Debug)]
pub struct ReplaceTarget {
    pub timestamp: i64,
    pub hwnd: isize,
    pub exe_path: String,
    pub raw_text: String,
    pub left_context: String,
    pub right_context: String,
}

pub struct AppState {
    pub dict: Mutex<Connection>,
    pub user_db: Mutex<Connection>,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub settings: Mutex<StoredSettings>,
    pub pending: Mutex<Option<LookupRequest>>,
    /// The live selection that "一键注音" is allowed to replace (only for real selection captures).
    pub replace_target: Mutex<Option<ReplaceTarget>>,
    pub http: reqwest::Client,
    pub dict_source: String,
}

fn resolve_dict_path(app: &AppHandle) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(res) = app.path().resource_dir() {
        candidates.push(res.join("dict.sqlite"));
        candidates.push(res.join("resources").join("dict.sqlite"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("dict.sqlite"));
            candidates.push(dir.join("resources").join("dict.sqlite"));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("resources").join("dict.sqlite"));
            }
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join("dict.sqlite"));
    for c in &candidates {
        if c.exists() {
            return Ok(c.clone());
        }
    }
    Err(format!(
        "找不到本地词典文件 dict.sqlite。已尝试：{}",
        candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("；")
    ))
}

fn show_main(app: &AppHandle, tab: Option<&str>) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        if let Some(tab) = tab {
            let _ = app.emit_to("main", "navigate", tab.to_string());
        }
    }
}

fn position_popup(window: &tauri::WebviewWindow) {
    let (cx, cy) = capture::cursor_position();
    let size = window.outer_size().unwrap_or(tauri::PhysicalSize::new(480, 620));
    let monitors = window.available_monitors().unwrap_or_default();
    let mon = monitors
        .iter()
        .find(|m| {
            let p = m.position();
            let s = m.size();
            cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32
        })
        .or_else(|| monitors.first());
    let (mx, my, mw, mh) = if let Some(m) = mon {
        (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32)
    } else {
        (0, 0, 1920, 1080)
    };
    let w = size.width as i32;
    let h = size.height as i32;
    let mut x = cx + 18;
    let mut y = cy + 20;
    if x + w > mx + mw - 8 {
        x = cx - w - 14;
    }
    if y + h > my + mh - 8 {
        y = cy - h - 14;
    }
    let min_x = mx + 8;
    let max_x = (mx + mw - w - 8).max(min_x);
    let min_y = my + 8;
    let max_y = (my + mh - h - 8).max(min_y);
    let x = x.clamp(min_x, max_x);
    let y = y.clamp(min_y, max_y);
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

static CAPTURE_BUSY: AtomicBool = AtomicBool::new(false);
/// Set once setup has managed `AppState`, so the frontend never invokes stateful commands too early.
static BACKEND_READY: AtomicBool = AtomicBool::new(false);

struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        CAPTURE_BUSY.store(false, Ordering::SeqCst);
    }
}

fn hide_popup_if_visible(app: &AppHandle) -> bool {
    if let Some(popup) = app.get_webview_window("popup") {
        if popup.is_visible().unwrap_or(false) {
            let focused = popup.is_focused().unwrap_or(false);
            capture::log_line(&format!(
                "hide visible popup before capture (popup_focused={focused})"
            ));
            let _ = popup.hide();
            thread::sleep(Duration::from_millis(150));
            return true;
        }
    }
    false
}

fn show_lookup_request(app: &AppHandle, req: LookupRequest, replace: Option<ReplaceTarget>) {
    capture::log_line(&format!(
        "show popup: source_app={}, method={}, text_len={}, has_context={}, warning={}, can_replace={}",
        req.source_app,
        req.method,
        req.text.chars().count(),
        !req.context.trim().is_empty(),
        req.warning.is_some(),
        replace.is_some()
    ));
    {
        let state = app.state::<AppState>();
        let mut pending = state.pending.lock().unwrap();
        *pending = Some(req.clone());
        let mut target = state.replace_target.lock().unwrap();
        *target = replace;
    }
    if let Some(popup) = app.get_webview_window("popup") {
        position_popup(&popup);
        let _ = popup.show();
        let _ = popup.set_focus();
        let _ = app.emit_to("popup", "lookup-request", &req);
    }
}

fn run_lookup(app: AppHandle, ignore_if_ours_focused: bool) {
    // Never run two captures concurrently (key auto-repeat / impatient double presses interleave
    // clipboard polling and popups and can make a valid capture appear to fail).
    if CAPTURE_BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        capture::log_line("hotkey ignored: another capture is already in progress");
        return;
    }
    let _busy = BusyGuard;

    // If one of our own windows is focused, the user pressed the hotkey while looking at our UI.
    // Hiding the popup here would not restore ArcMD's internal editor focus, so Ctrl+C would
    // silently produce nothing. Ignore the keypress and keep the current popup intact instead.
    if ignore_if_ours_focused {
        let popup_focused = app
            .get_webview_window("popup")
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        let main_focused = app
            .get_webview_window("main")
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        if popup_focused || main_focused {
            capture::log_line(&format!(
                "hotkey ignored: 笺注 window already has focus (popup={popup_focused}, main={main_focused}); click the reader and select text first"
            ));
            return;
        }
    }

    hide_popup_if_visible(&app);
    let cap = capture::capture_selection();
    let timestamp = chrono::Utc::now().timestamp_millis();
    let replace = if cap.can_replace && cap.source_hwnd != 0 {
        Some(ReplaceTarget {
            timestamp,
            hwnd: cap.source_hwnd,
            exe_path: cap.source_exe.clone(),
            raw_text: cap.raw_text.clone().unwrap_or_default(),
            left_context: cap.left_context.clone().unwrap_or_default(),
            right_context: cap.right_context.clone().unwrap_or_default(),
        })
    } else {
        None
    };
    let req = LookupRequest {
        text: cap.text,
        context: cap.context,
        source_app: cap.source_app,
        window_title: cap.window_title,
        method: cap.method,
        warning: cap.warning,
        timestamp,
        raw_text: cap.raw_text,
        can_replace: replace.is_some(),
    };
    show_lookup_request(&app, req, replace);
}

/// Directly look up the current clipboard text (no synthetic Ctrl+C). Useful when simulated copying
/// is blocked by a PDF reader or by Windows input permissions.
fn run_lookup_clipboard(app: AppHandle) {
    hide_popup_if_visible(&app);
    let (source_app, window_title) = capture::current_source();
    let (text, warning) = match capture::read_clipboard_text() {
        Some(t) => {
            let (t, truncated) = capture::truncate_chars(&t, 300);
            (
                t,
                if truncated {
                    Some("剪贴板内容较长，本次只解析前 300 个字符。".to_string())
                } else {
                    None
                },
            )
        }
        None => (
            String::new(),
            Some("剪贴板里没有可读取的文字。请先在阅读器中复制选中的古文，再重试。".to_string()),
        ),
    };
    let req = LookupRequest {
        text,
        context: String::new(),
        source_app,
        window_title,
        method: "clipboard".to_string(),
        warning,
        timestamp: chrono::Utc::now().timestamp_millis(),
        raw_text: None,
        can_replace: false,
    };
    show_lookup_request(&app, req, None);
}

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开摘抄本", true, None::<&str>)?;
    let lookup = MenuItem::with_id(app, "lookup", "取词查词（热键）", true, None::<&str>)?;
    let from_clipboard = MenuItem::with_id(app, "clipboard", "查剪贴板文字", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出笺注", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &lookup, &from_clipboard, &sep, &quit])?;

    let mut builder = TrayIconBuilder::with_id("zhuyin-tray")
        .tooltip("笺注 · 选中文字后按热键")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app, None),
            "lookup" => {
                let app = app.clone();
                thread::spawn(move || run_lookup(app, true));
            }
            "clipboard" => {
                let app = app.clone();
                thread::spawn(move || run_lookup_clipboard(app));
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle(), None);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[tauri::command]
fn backend_ready() -> bool {
    BACKEND_READY.load(Ordering::SeqCst)
}

#[tauri::command]
fn get_pending_lookup(state: State<'_, AppState>) -> Option<LookupRequest> {
    state.pending.lock().ok().and_then(|p| p.clone())
}

#[tauri::command]
fn trigger_lookup(app: AppHandle) {
    thread::spawn(move || run_lookup(app, false));
}

#[tauri::command]
fn lookup_clipboard_cmd(app: AppHandle) {
    thread::spawn(move || run_lookup_clipboard(app));
}

#[tauri::command]
fn hide_popup(app: AppHandle) {
    if let Some(popup) = app.get_webview_window("popup") {
        let _ = popup.hide();
    }
}

#[tauri::command]
fn open_main(app: AppHandle, tab: Option<String>) {
    if let Some(popup) = app.get_webview_window("popup") {
        let _ = popup.hide();
    }
    show_main(&app, tab.as_deref());
}

#[tauri::command]
fn local_lookup_cmd(state: State<'_, AppState>, text: String) -> Result<LocalLookup, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(LocalLookup {
            text: String::new(),
            char_hints: Vec::new(),
            terms: Vec::new(),
        });
    }
    let conn = state.dict.lock().map_err(|_| "词典被锁定".to_string())?;
    Ok(dictionary::local_lookup(&conn, text))
}

#[tauri::command]
fn lookup_char_cmd(state: State<'_, AppState>, ch: String) -> Result<CharDetail, String> {
    let mut chars = ch.chars();
    let c = chars.next().ok_or_else(|| "缺少汉字".to_string())?;
    if chars.next().is_some() {
        return Err("一次只能查询一个汉字".to_string());
    }
    let conn = state.dict.lock().map_err(|_| "词典被锁定".to_string())?;
    Ok(dictionary::lookup_char_detail(&conn, &c.to_string()))
}

#[tauri::command]
async fn analyze_text_cmd(
    state: State<'_, AppState>,
    text: String,
    context: String,
    force: bool,
) -> Result<Analysis, String> {
    let text = capture::clean_text(&text);
    let context = context.trim().to_string();
    if dictionary::han_chars(&text).is_empty() {
        return Err("选中的内容里没有可注音的汉字。".to_string());
    }
    let (truncated_text, was_truncated) = capture::truncate_chars(&text, 300);
    let text = truncated_text;

    let stored = state
        .settings
        .lock()
        .map_err(|_| "设置被锁定".to_string())?
        .clone();
    let api_key = stored.api_key()?;
    let cfg = AiConfig {
        base_url: stored.base_url.clone(),
        model: stored.model.clone(),
        api_key,
    };
    let local = {
        let conn = state.dict.lock().map_err(|_| "词典被锁定".to_string())?;
        dictionary::local_lookup(&conn, &text)
    };
    let key = ai::cache_key(&cfg.base_url, &cfg.model, &text, &context);
    if !force {
        let cached = {
            let conn = state.user_db.lock().map_err(|_| "本地数据库被锁定".to_string())?;
            storage::cache_get(&conn, &key)
        };
        if let Some(mut a) = cached {
            a.cached = true;
            return Ok(a);
        }
    }

    let mut analysis = ai::analyze_with_ai(&state.http, &cfg, &text, &context, &local).await?;
    if was_truncated {
        let extra = "原文超过 300 字，仅解析了前面的部分。";
        analysis.warning = Some(match analysis.warning.take() {
            Some(w) => format!("{w} {extra}"),
            None => extra.to_string(),
        });
    }
    if analysis.annotation_ok {
        if let Ok(conn) = state.user_db.lock() {
            let _ = storage::cache_put(&conn, &key, &analysis);
        }
    }
    Ok(analysis)
}

#[tauri::command]
fn save_excerpt_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    input: SaveExcerptInput,
) -> Result<i64, String> {
    let conn = state.user_db.lock().map_err(|_| "本地数据库被锁定".to_string())?;
    let id = storage::save_excerpt(&conn, &input)?;
    drop(conn);
    let _ = app.emit("excerpts-changed", id);
    Ok(id)
}

#[tauri::command]
fn list_excerpts_cmd(
    state: State<'_, AppState>,
    query: Option<String>,
) -> Result<Vec<ExcerptSummary>, String> {
    let conn = state.user_db.lock().map_err(|_| "本地数据库被锁定".to_string())?;
    storage::list_excerpts(&conn, query.as_deref().unwrap_or(""))
}

#[tauri::command]
fn get_excerpt_cmd(state: State<'_, AppState>, id: i64) -> Result<Excerpt, String> {
    let conn = state.user_db.lock().map_err(|_| "本地数据库被锁定".to_string())?;
    storage::get_excerpt(&conn, id)?.ok_or_else(|| "摘抄不存在或已被删除。".to_string())
}

#[tauri::command]
fn update_excerpt_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    input: UpdateExcerptInput,
) -> Result<(), String> {
    let conn = state.user_db.lock().map_err(|_| "本地数据库被锁定".to_string())?;
    storage::update_excerpt(&conn, &input)?;
    drop(conn);
    let _ = app.emit("excerpts-changed", input.id);
    Ok(())
}

#[tauri::command]
fn delete_excerpt_cmd(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.user_db.lock().map_err(|_| "本地数据库被锁定".to_string())?;
    storage::delete_excerpt(&conn, id)?;
    drop(conn);
    let _ = app.emit("excerpts-changed", id);
    Ok(())
}

#[tauri::command]
fn copy_text_cmd(text: String) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("无法访问剪贴板：{e}"))?;
    cb.set_text(text).map_err(|e| format!("无法写入剪贴板：{e}"))
}

fn restore_clipboard(old_text: Option<String>) {
    if let Some(old) = old_text {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text(old);
        }
    }
}

fn wait_for_foreground(target_hwnd: isize, timeout_ms: u64) -> bool {
    let start = std::time::Instant::now();
    loop {
        let fg = unsafe { GetForegroundWindow() } as isize;
        if fg == target_hwnd {
            return true;
        }
        if start.elapsed() >= Duration::from_millis(timeout_ms) {
            return false;
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn is_arcmd_exe(exe_path: &str) -> bool {
    std::path::Path::new(exe_path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("ArcMD.exe"))
        .unwrap_or(false)
}

fn truncate_log(s: &str, max: usize) -> String {
    let cleaned = s.replace(['\r', '\n'], " ");
    let mut out: String = cleaned.chars().take(max).collect();
    if cleaned.chars().count() > max {
        out.push('…');
    }
    out
}

/// Run the ArcMD CLI hidden, with a timeout, draining stdout/stderr on helper threads so large
/// JSON documents cannot deadlock on a full pipe. Returns (success, stdout, stderr).
fn run_arcmd_cli(exe: &str, args: &[String], timeout_ms: u64) -> Result<(bool, String, String), String> {
    let mut command = Command::new(exe);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000); // CREATE_NO_WINDOW
    let mut child = command
        .spawn()
        .map_err(|e| format!("无法启动 ArcMD CLI：{e}"))?;
    let stdout = child.stdout.take().ok_or_else(|| "无法读取 ArcMD 输出".to_string())?;
    let stderr = child.stderr.take().ok_or_else(|| "无法读取 ArcMD 错误输出".to_string())?;
    let out_thread = thread::spawn(move || {
        let mut s = String::new();
        let mut reader = std::io::BufReader::new(stdout);
        let _ = reader.read_to_string(&mut s);
        s
    });
    let err_thread = thread::spawn(move || {
        let mut s = String::new();
        let mut reader = std::io::BufReader::new(stderr);
        let _ = reader.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if start.elapsed() >= Duration::from_millis(timeout_ms) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("ArcMD CLI 响应超时（{timeout_ms} ms）"));
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("等待 ArcMD CLI 失败：{e}")),
        }
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    Ok((status.success(), out, err))
}

fn parse_cli_json(out: &str) -> Option<serde_json::Value> {
    let trimmed = out.trim();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return Some(v);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<serde_json::Value>(&trimmed[start..=end]).ok()
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// Use ArcMD's built-in live CLI to patch the active Markdown document. This is much more reliable
/// than simulated paste for ArcMD because its custom editor clears the visual selection when our
/// popup takes focus. Returns Ok(true) when edited, Ok(false) when the CLI is unavailable and the
/// caller should fall back to paste, or Err with a user-facing reason.
fn annotate_via_arcmd_cli(target: &ReplaceTarget, annotated: &str) -> Result<bool, String> {
    let exe = target.exe_path.as_str();
    let raw = target.raw_text.as_str();
    if raw.trim().is_empty() {
        return Ok(false);
    }
    // ArcMD CLI flags are passed on the command line; stay well below the Windows 32k limit.
    if raw.chars().count() + annotated.chars().count() > 16000 {
        capture::log_line("arcmd cli: selection too long for command line, falling back to paste");
        return Ok(false);
    }

    // 1. Ask the running ArcMD window which document is active.
    let (success, out, err) = match run_arcmd_cli(exe, &["active".to_string(), "json".to_string()], 4500) {
        Ok(v) => v,
        Err(e) => {
            capture::log_line(&format!("arcmd cli active unavailable: {e}; falling back to paste"));
            return Ok(false);
        }
    };
    if !success {
        capture::log_line(&format!(
            "arcmd cli active failed: {} / {}; falling back to paste",
            truncate_log(&out, 160),
            truncate_log(&err, 160)
        ));
        return Ok(false);
    }
    let Some(active) = parse_cli_json(&out) else {
        capture::log_line("arcmd cli active returned non-JSON; falling back to paste");
        return Ok(false);
    };
    let res = &active["result"];
    if active["ok"].as_bool() != Some(true)
        || res["hasActive"].as_bool() != Some(true)
        || res["liveWindow"].as_bool() != Some(true)
    {
        capture::log_line("arcmd cli: no active live document; falling back to paste");
        return Ok(false);
    }
    let kind = res["kind"].as_str().unwrap_or("");
    if !kind.is_empty() && kind != "markdown" {
        return Err("当前 ArcMD 文档不是 Markdown，无法写回注音。".to_string());
    }
    let space = res["spaceID"]
        .as_str()
        .or_else(|| res["space"].as_str())
        .unwrap_or("");
    let path = res["path"].as_str().unwrap_or("");
    if space.is_empty() || path.is_empty() {
        capture::log_line("arcmd cli: active document has no space/path; falling back to paste");
        return Ok(false);
    }

    // 2. Read the active document through the same live IPC and check uniqueness before editing.
    let read_args = vec![
        format!("space={space}"),
        "read".to_string(),
        format!("file={path}"),
        "json".to_string(),
    ];
    let (success, out, err) = match run_arcmd_cli(exe, &read_args, 5500) {
        Ok(v) => v,
        Err(e) => {
            capture::log_line(&format!("arcmd cli read unavailable: {e}; falling back to paste"));
            return Ok(false);
        }
    };
    if !success {
        capture::log_line(&format!(
            "arcmd cli read failed: {} / {}; falling back to paste",
            truncate_log(&out, 160),
            truncate_log(&err, 160)
        ));
        return Ok(false);
    }
    let Some(doc) = parse_cli_json(&out) else {
        capture::log_line("arcmd cli read returned non-JSON; falling back to paste");
        return Ok(false);
    };
    if doc["ok"].as_bool() != Some(true) {
        capture::log_line("arcmd cli read was not ok; falling back to paste");
        return Ok(false);
    }
    let content = doc["result"]["content"].as_str().unwrap_or("");
    let content_n = normalize_newlines(content);
    let raw_n = normalize_newlines(raw);
    let occurrences = content_n.matches(&raw_n).count();
    capture::log_line(&format!(
        "arcmd cli: active path={path:?}, doc_chars={}, raw_chars={}, occurrences={occurrences}",
        content.chars().count(),
        raw_n.chars().count()
    ));

    if occurrences == 0 {
        return Err(
            "未在当前 Markdown 文档中找到与选区完全一致的原文（可能选区含有格式标记，或文档刚刚变化）。请在 ArcMD 中重新选中原文后再试。"
                .to_string(),
        );
    }
    // Decide which exact occurrence to patch. If the selected text occurs more than once,
    // locate the selected position using the context on BOTH sides captured from ArcMD:
    //   [left context suffix] + [selected text] + [right context prefix]
    // A match is accepted only when this whole window occurs exactly once in the document, so
    // other identical characters are never touched. At the start of a paragraph the left side
    // may be empty and the right context disambiguates (and vice versa at the end of a line).
    let (old_text, new_text, match_kind) = if occurrences == 1 {
        (raw_n.clone(), annotated.to_string(), "unique")
    } else {
        let left_n = normalize_newlines(&target.left_context);
        let left_line = left_n.trim_end_matches('\n');
        let left_line = match left_line.rfind('\n') {
            Some(idx) => &left_line[idx + 1..],
            None => left_line,
        };
        let right_n = normalize_newlines(&target.right_context);
        let right_line = right_n.split('\n').next().unwrap_or("");
        let left_chars: Vec<char> = left_line.chars().collect();
        let right_chars: Vec<char> = right_line.chars().collect();
        let (lf, rf) = (left_chars.len(), right_chars.len());

        // Full context window first: if it repeats, no shorter window can be unique.
        let full_left: String = left_chars.iter().collect();
        let full_right: String = right_chars.iter().collect();
        let full_anchor = format!("{full_left}{raw_n}{full_right}");
        let full_count = content_n.matches(&full_anchor).count();
        capture::log_line(&format!(
            "arcmd cli: context window left={lf}, right={rf}, occurrences={full_count} (raw occurrences={occurrences})"
        ));

        let mut chosen: Option<(String, String, &'static str)> = if full_count == 1 {
            Some((
                full_anchor,
                format!("{full_left}{annotated}{full_right}"),
                "context-window",
            ))
        } else if full_count > 1 {
            None
        } else {
            // The copied plain-text context can differ at its far edges from the raw Markdown
            // source (formatting markers, whitespace). Try shorter windows inward from both
            // sides and accept the first (largest) window that occurs exactly once.
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            for a in 0..=lf {
                for b in 0..=rf {
                    if a + b >= 2 && !(a == lf && b == rf) {
                        pairs.push((a, b));
                    }
                }
            }
            pairs.sort_by(|x, y| {
                (y.0 + y.1)
                    .cmp(&(x.0 + x.1))
                    .then_with(|| y.0.cmp(&x.0))
            });
            let mut found: Option<(String, String, &'static str)> = None;
            for (a, b) in pairs {
                let left_suffix: String = left_chars[lf - a..].iter().collect();
                let right_prefix: String = right_chars[..b].iter().collect();
                let anchor = format!("{left_suffix}{raw_n}{right_prefix}");
                if content_n.matches(&anchor).count() == 1 {
                    let replacement = format!("{left_suffix}{annotated}{right_prefix}");
                    capture::log_line(&format!(
                        "arcmd cli: context window trimmed to left={a}, right={b} (unique)"
                    ));
                    found = Some((anchor, replacement, "context-window"));
                    break;
                }
            }
            found
        };

        // Extremely defensive fallback: if there was no context at all but the full raw anchor
        // is somehow unique, use it; otherwise report that the position cannot be identified.
        if chosen.is_none() && full_count == 0 {
            if occurrences == 1 {
                chosen = Some((raw_n.clone(), annotated.to_string(), "unique"));
            }
        }

        match chosen {
            Some((old, new, kind)) => (old, new, kind),
            None => {
                return Err(format!(
                    "所选文字在当前文档中出现了 {occurrences} 次，且选区两侧的上下文也无法唯一定位到选中的那一处（可能是重复段落或选区位于文档首尾）。请多选几个字或整句后再点“一键注音”。"
                ));
            }
        }
    };

    // 3. Apply the patch in place via ArcMD's live control bus; ArcMD updates the editor and saves.
    let edit_args = vec![
        format!("space={space}"),
        "doc".to_string(),
        "edit".to_string(),
        "-mode".to_string(),
        "patch".to_string(),
        "-old".to_string(),
        old_text,
        "-new".to_string(),
        new_text,
        path.to_string(),
    ];
    let (success, out, err) = match run_arcmd_cli(exe, &edit_args, 6500) {
        Ok(v) => v,
        Err(e) => return Err(format!("调用 ArcMD 写入失败：{e}")),
    };
    let parsed = parse_cli_json(&out);
    let ok = success
        && parsed
            .as_ref()
            .and_then(|v| v["ok"].as_bool())
            .unwrap_or(false);
    if !ok {
        let detail = parsed
            .as_ref()
            .and_then(|v| {
                v["error"]
                    .as_str()
                    .or_else(|| v["message"].as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| format!("{} {}", truncate_log(&out, 120), truncate_log(&err, 120)));
        capture::log_line(&format!("arcmd cli edit failed: {detail}"));
        return Err(format!(
            "ArcMD 未能完成写回：{}",
            truncate_log(detail.trim(), 140)
        ));
    }
    capture::log_line(&format!(
        "arcmd cli edit ok: path={path:?}, mode=patch, match={match_kind}"
    ));
    Ok(true)
}

fn clear_replace_target(state: &AppState) {
    if let Ok(mut guard) = state.replace_target.lock() {
        *guard = None;
    }
}

fn show_popup_again(app: &AppHandle) {
    if let Some(popup) = app.get_webview_window("popup") {
        let _ = popup.show();
        let _ = popup.set_focus();
    }
}

/// Hide the popup and wait until focus returns to the original editor window. The target
/// handle is verified so simulated input can never land in the wrong application.
fn hide_popup_and_focus(app: &AppHandle, target_hwnd: isize) -> Result<(), String> {
    if let Some(popup) = app.get_webview_window("popup") {
        let _ = popup.hide();
    }
    // Hiding the popup normally returns focus to the window that had it before. Verify it.
    let mut focused = wait_for_foreground(target_hwnd, 600);
    if !focused {
        unsafe {
            SetForegroundWindow(target_hwnd as HWND);
        }
        focused = wait_for_foreground(target_hwnd, 500);
    }
    if !focused {
        let fg = unsafe { GetForegroundWindow() } as isize;
        return Err(format!(
            "未能把焦点切回原编辑窗口（目标 {:#x}，当前 {:#x}），已取消写回，避免粘贴到错误位置。请点击原窗口后重试。",
            target_hwnd, fg
        ));
    }
    Ok(())
}

/// Compare the live copied selection with the text captured when the popup opened. Line endings
/// and trailing block newlines may differ slightly between two copies of the same selection.
fn selection_matches(live: &str, raw: &str) -> bool {
    let norm = |s: &str| normalize_newlines(s);
    let a = norm(live);
    let b = norm(raw);
    let a = a.trim_end_matches('\n');
    let b = b.trim_end_matches('\n');
    a == b || a.trim() == b.trim()
}

/// Replace the live selection in the original window with the annotated text produced by the
/// popup. The popup hides so focus returns to the original window, then Ctrl+V is simulated and
/// the previous clipboard text restored; the target window handle is verified first so text can
/// never land in the wrong application.
///
/// ArcMD keeps its text selection while the popup has focus, so pasting over the selection keeps
/// the caret right after the annotated text (and keeps ArcMD's own undo/auto-save behavior). The
/// live selection is copied back and compared with the captured text first; if it no longer
/// matches, the edit falls back to ArcMD's live CLI patch anchored by the captured context.
#[tauri::command]
fn annotate_selection(
    app: AppHandle,
    state: State<'_, AppState>,
    annotated: String,
    timestamp: i64,
) -> Result<(), String> {
    if annotated.trim().is_empty() {
        return Err("注音结果为空，无法写回。".to_string());
    }
    if annotated.chars().count() > 12000 {
        return Err("选区太长，无法写回。请只选择需要注音的句子或段落。".to_string());
    }
    let target = {
        let guard = state
            .replace_target
            .lock()
            .map_err(|_| "状态被锁定".to_string())?;
        guard.clone()
    };
    let Some(target) = target else {
        return Err(
            "当前浮窗不是从编辑器选区打开的，无法写回。请先选中文字，再按热键打开浮窗。".to_string(),
        );
    };
    if target.timestamp != timestamp {
        return Err("选区已更新，请重新按热键取词后再点“一键注音”。".to_string());
    }
    if target.hwnd == 0 {
        return Err("找不到原来的编辑窗口，无法写回。".to_string());
    }

    if is_arcmd_exe(&target.exe_path) {
        let old_clipboard = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok());
        let attempt: Result<bool, String> = (|| {
            hide_popup_and_focus(&app, target.hwnd)?;
            // Give the editor a moment to settle focus/selection before copying it back.
            thread::sleep(Duration::from_millis(130));
            capture::wait_modifiers_released(300);
            let live = capture::copy_selection_with_wait(650);
            let live_ok = live
                .as_deref()
                .map(|t| selection_matches(t, &target.raw_text))
                .unwrap_or(false);
            capture::log_line(&format!(
                "arcmd paste: live selection matches={live_ok} (live_len={}, raw_len={})",
                live.as_deref().map(|s| s.chars().count()).unwrap_or(0),
                target.raw_text.chars().count()
            ));
            if !live_ok {
                return Ok(false);
            }
            {
                let mut cb =
                    arboard::Clipboard::new().map_err(|e| format!("无法访问剪贴板：{e}"))?;
                cb.set_text(annotated.clone())
                    .map_err(|e| format!("无法写入剪贴板：{e}"))?;
            }
            thread::sleep(Duration::from_millis(60));
            capture::send_ctrl_v();
            thread::sleep(Duration::from_millis(650));
            let fg_after = unsafe { GetForegroundWindow() } as isize;
            capture::log_line(&format!(
                "arcmd paste: Ctrl+V sent to target_hwnd={}, fg_after={fg_after}",
                target.hwnd
            ));
            Ok(true)
        })();
        restore_clipboard(old_clipboard);

        match attempt {
            Ok(true) => {
                clear_replace_target(&state);
                capture::log_line("annotate ok: ArcMD selection replaced via paste (caret kept)");
                return Ok(());
            }
            Ok(false) => {
                capture::log_line(
                    "arcmd paste skipped (live selection mismatch); falling back to live CLI patch",
                );
                match annotate_via_arcmd_cli(&target, &annotated) {
                    Ok(true) => {
                        if let Some(popup) = app.get_webview_window("popup") {
                            let _ = popup.hide();
                        }
                        clear_replace_target(&state);
                        capture::log_line("annotate ok: ArcMD document patched via live CLI");
                        return Ok(());
                    }
                    Ok(false) => {
                        show_popup_again(&app);
                        capture::log_line(
                            "ArcMD CLI unavailable and live selection mismatch; aborting paste",
                        );
                        return Err(
                            "ArcMD 选区已变化，无法确认要修改的位置。请在 ArcMD 中重新选中文字后再试。"
                                .to_string(),
                        );
                    }
                    Err(e) => {
                        show_popup_again(&app);
                        capture::log_line(&format!("ArcMD CLI annotate failed: {e}"));
                        return Err(e);
                    }
                }
            }
            Err(e) => {
                show_popup_again(&app);
                capture::log_line(&format!("arcmd paste failed: {e}"));
                return Err(e);
            }
        }
    }

    let old_clipboard = arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok());
    {
        let mut cb = arboard::Clipboard::new().map_err(|e| format!("无法访问剪贴板：{e}"))?;
        cb.set_text(annotated.clone())
            .map_err(|e| format!("无法写入剪贴板：{e}"))?;
    }
    capture::log_line(&format!(
        "annotate start: text_len={}, target_hwnd={}",
        annotated.chars().count(),
        target.hwnd
    ));

    let attempt: Result<(), String> = (|| {
        hide_popup_and_focus(&app, target.hwnd)?;
        // Give the editor a moment to restore its selection highlight, then paste.
        thread::sleep(Duration::from_millis(140));
        capture::wait_modifiers_released(300);
        capture::send_ctrl_v();
        thread::sleep(Duration::from_millis(520));
        let fg_after = unsafe { GetForegroundWindow() } as isize;
        capture::log_line(&format!(
            "annotate: Ctrl+V sent to target_hwnd={}, fg_after={fg_after}",
            target.hwnd
        ));
        Ok(())
    })();

    restore_clipboard(old_clipboard);

    if let Err(e) = attempt {
        show_popup_again(&app);
        capture::log_line(&format!("annotate failed: {e}"));
        return Err(e);
    }

    clear_replace_target(&state);
    capture::log_line("annotate ok: selection replaced");
    Ok(())
}

fn public_settings(state: &AppState) -> PublicSettings {
    let stored = state.settings.lock().unwrap().clone();
    let has_api_key = stored.has_api_key();
    PublicSettings {
        base_url: stored.base_url,
        model: stored.model,
        hotkey: stored.hotkey,
        has_api_key,
        data_dir: state.data_dir.display().to_string(),
        dict_source: state.dict_source.clone(),
        annotation_format: stored.annotation_format,
    }
}

#[tauri::command]
fn get_settings_cmd(state: State<'_, AppState>) -> PublicSettings {
    public_settings(&state)
}

#[tauri::command]
fn save_settings_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    input: SettingsInput,
) -> Result<PublicSettings, String> {
    let base_url = input.base_url.trim().trim_end_matches('/').to_string();
    if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
        return Err("接口地址必须以 http:// 或 https:// 开头。".to_string());
    }
    let model = input.model.trim().to_string();
    if model.is_empty() {
        return Err("模型名称不能为空。".to_string());
    }
    let hotkey = input.hotkey.trim().to_string();
    if hotkey.is_empty() {
        return Err("热键不能为空，例如 Alt+Q。".to_string());
    }

    let current = state
        .settings
        .lock()
        .map_err(|_| "设置被锁定".to_string())?
        .clone();
    let mut updated = current.clone();
    updated.base_url = base_url;
    updated.model = model;
    updated.hotkey = hotkey.clone();
    if let Some(fmt) = input.annotation_format.as_deref() {
        match fmt.trim() {
            "paren" => updated.annotation_format = "paren".to_string(),
            "ruby" => updated.annotation_format = "ruby".to_string(),
            other => {
                return Err(format!(
                    "未知的注音写入格式“{other}”，可选 paren 或 ruby。"
                ))
            }
        }
    }

    if input.clear_api_key {
        updated.api_key_enc = None;
    } else if let Some(key) = input.api_key.as_deref() {
        if !key.trim().is_empty() {
            updated.set_api_key(key)?;
        }
    }

    let hotkey_changed = updated.hotkey != current.hotkey;
    if hotkey_changed {
        let gs = app.global_shortcut();
        let _ = gs.unregister(current.hotkey.as_str());
        if let Err(e) = gs.register(updated.hotkey.as_str()) {
            let _ = gs.register(current.hotkey.as_str());
            return Err(format!(
                "无法注册热键「{}」：{}。它可能已被其他程序占用，请换一个组合。",
                updated.hotkey, e
            ));
        }
    }

    if let Err(e) = updated.persist(&state.config_dir) {
        if hotkey_changed {
            let gs = app.global_shortcut();
            let _ = gs.unregister(updated.hotkey.as_str());
            let _ = gs.register(current.hotkey.as_str());
        }
        return Err(e);
    }

    {
        let mut guard = state.settings.lock().map_err(|_| "设置被锁定".to_string())?;
        *guard = updated;
    }
    Ok(public_settings(&state))
}

/// Test the AI endpoint using the values currently in the settings form. Unsaved input is
/// accepted; blank fields fall back to saved settings (and a blank API key uses the saved key).
/// Nothing is persisted by this command.
#[tauri::command]
async fn test_ai_cmd(
    state: State<'_, AppState>,
    base_url: Option<String>,
    model: Option<String>,
    api_key: Option<String>,
) -> Result<String, String> {
    let stored = state
        .settings
        .lock()
        .map_err(|_| "设置被锁定".to_string())?
        .clone();

    let base_input = base_url.unwrap_or_default().trim().to_string();
    let base = if base_input.is_empty() {
        stored.base_url.clone()
    } else {
        base_input
    };
    if base.is_empty() {
        return Err("请填写接口地址 Base URL（例如 https://api.deepseek.com/v1）。".to_string());
    }
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err("接口地址需以 https:// 或 http:// 开头。".to_string());
    }
    let model_input = model.unwrap_or_default().trim().to_string();
    let model = if model_input.is_empty() {
        stored.model.clone()
    } else {
        model_input
    };
    if model.is_empty() {
        return Err("请填写模型名称，例如 deepseek-chat。".to_string());
    }
    let key_input = api_key.unwrap_or_default().trim().to_string();
    let resolved_key = if key_input.is_empty() {
        stored
            .api_key()
            .map_err(|_| "请填写 API Key 后再测试连接（或先保存已配置的密钥）。".to_string())?
    } else {
        key_input
    };
    let cfg = AiConfig {
        base_url: base,
        model,
        api_key: resolved_key,
    };
    let reply = ai::test_ai(&state.http, &cfg).await?;
    Ok(format!("连接成功（{}）：{}", cfg.model, reply))
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == "--clipboard") {
                let app = app.clone();
                thread::spawn(move || run_lookup_clipboard(app));
            } else if args.iter().any(|a| a == "--lookup") {
                let app = app.clone();
                thread::spawn(move || run_lookup(app, true));
            } else {
                show_main(app, None);
            }
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        capture::log_line(&format!("global hotkey pressed: {shortcut:?}"));
                        let app = app.clone();
                        thread::spawn(move || run_lookup(app, true));
                    }
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();
            let config_dir = app.path().app_config_dir()?;
            let data_dir = app.path().app_data_dir()?;
            let _ = std::fs::create_dir_all(&config_dir);
            capture::set_log_path(config_dir.join("capture.log"));
            capture::log_line("app started");
            let dict_path = resolve_dict_path(&handle).map_err(|e| {
                eprintln!("[zhuyin] {e}");
                Box::<dyn std::error::Error>::from(e)
            })?;
            let dict = Connection::open_with_flags(
                &dict_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            let dict_source = dict
                .query_row("SELECT value FROM meta WHERE key = 'moe_source'", [], |r| r.get::<_, String>(0))
                .unwrap_or_else(|_| "本地词典".to_string());
            let user_db = storage::open_user_db(&data_dir.join("zhuyin.db"))
                .map_err(|e| Box::<dyn std::error::Error>::from(e))?;
            let stored = StoredSettings::load(&config_dir);
            let http = reqwest::Client::builder()
                .timeout(Duration::from_secs(90))
                .connect_timeout(Duration::from_secs(12))
                .user_agent("zhuyin/0.1")
                .build()?;
            let state = AppState {
                dict: Mutex::new(dict),
                user_db: Mutex::new(user_db),
                config_dir,
                data_dir,
                settings: Mutex::new(stored.clone()),
                pending: Mutex::new(None),
                replace_target: Mutex::new(None),
                http,
                dict_source: format!("{dict_source} + Unihan"),
            };
            app.manage(state);

            setup_tray(app)?;

            let gs = app.global_shortcut();
            if let Err(e) = gs.register(stored.hotkey.as_str()) {
                eprintln!("[zhuyin] 注册热键 {} 失败：{e}，回退到 {}", stored.hotkey, DEFAULT_HOTKEY);
                if stored.hotkey != DEFAULT_HOTKEY {
                    let _ = gs.register(DEFAULT_HOTKEY);
                }
            }
            BACKEND_READY.store(true, Ordering::SeqCst);
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                if window.label() == "main" || window.label() == "popup" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            backend_ready,
            get_pending_lookup,
            trigger_lookup,
            lookup_clipboard_cmd,
            hide_popup,
            open_main,
            local_lookup_cmd,
            lookup_char_cmd,
            analyze_text_cmd,
            save_excerpt_cmd,
            list_excerpts_cmd,
            get_excerpt_cmd,
            update_excerpt_cmd,
            delete_excerpt_cmd,
            copy_text_cmd,
            annotate_selection,
            get_settings_cmd,
            save_settings_cmd,
            test_ai_cmd
        ])
        .run(tauri::generate_context!())
        .expect("error while running 笺注");
}
