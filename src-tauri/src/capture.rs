use crate::dictionary::is_han;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};
use uiautomation::core::UIElement;
use uiautomation::patterns::UITextPattern;
use uiautomation::types::TextUnit;
use uiautomation::UIAutomation;
use windows_sys::Win32::Foundation::{CloseHandle, POINT};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, GetAsyncKeyState, MapVirtualKeyW, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId,
};

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Configure a small diagnostics log (no selected text is ever written to it).
pub fn set_log_path(path: PathBuf) {
    let _ = LOG_PATH.set(path);
}

pub fn log_line(msg: &str) {
    let Some(path) = LOG_PATH.get() else {
        return;
    };
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() > 512 * 1024 {
            let _ = std::fs::write(path, b"");
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(file, "[{ts}] {msg}");
    }
}

#[derive(Clone, Debug)]
pub struct Captured {
    pub text: String,
    pub context: String,
    pub source_app: String,
    pub window_title: String,
    pub method: String,
    pub warning: Option<String>,
    /// Original selected text before whitespace cleanup, used for faithful write-back.
    pub raw_text: Option<String>,
    /// True if the popup came from a live selection that can be replaced by pasting.
    pub can_replace: bool,
    /// Top-level window that owned the selection (foreground window before the popup appeared).
    pub source_hwnd: isize,
    /// Full path of the process that owned the selection (used for ArcMD's live CLI).
    pub source_exe: String,
    /// A few characters immediately before/after the selection (ArcMD short selections only),
    /// used to patch the exact occurrence when the selected text appears multiple times.
    pub left_context: Option<String>,
    pub right_context: Option<String>,
}

pub fn truncate_chars(s: &str, max: usize) -> (String, bool) {
    let mut it = s.chars();
    let out: String = it.by_ref().take(max).collect();
    let truncated = it.next().is_some();
    (out, truncated)
}

fn is_cjk_like(c: char) -> bool {
    is_han(c) || matches!(c as u32, 0x3000..=0x303F | 0xFF00..=0xFFEF | 0x2018..=0x201D | 0x2014 | 0x2026)
}

/// Collapse whitespace and remove spaces that were introduced by line wraps inside Chinese text.
pub fn clean_text(raw: &str) -> String {
    let mut collapsed = String::new();
    let mut in_ws = false;
    for ch in raw.chars() {
        if ch.is_whitespace() || ch == '\u{200b}' || ch == '\u{feff}' {
            if !in_ws {
                collapsed.push(' ');
                in_ws = true;
            }
        } else {
            collapsed.push(ch);
            in_ws = false;
        }
    }
    let chars: Vec<char> = collapsed.trim().chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' {
            let prev = i.checked_sub(1).and_then(|j| chars.get(j)).copied();
            let next = chars.get(i + 1).copied();
            if let (Some(a), Some(b)) = (prev, next) {
                if is_cjk_like(a) && is_cjk_like(b) {
                    continue;
                }
            }
        }
        out.push(c);
    }
    out.trim().to_string()
}

fn crop_context(context: &str, text: &str) -> String {
    let ctx = clean_text(context);
    let text = clean_text(text);
    if ctx.is_empty() || ctx == text {
        return String::new();
    }
    if let Some(idx) = ctx.find(&text) {
        let before: String = ctx[..idx].chars().rev().take(140).collect::<Vec<_>>().into_iter().rev().collect();
        let after_part = &ctx[idx + text.len()..];
        let after: String = after_part.chars().take(140).collect();
        let truncated_before = ctx[..idx].chars().count() > 140;
        let truncated_after = after_part.chars().count() > 140;
        return format!(
            "{}{}{}{}{}",
            if truncated_before { "…" } else { "" },
            before,
            text,
            after,
            if truncated_after { "…" } else { "" }
        );
    }
    let (c, _) = truncate_chars(&ctx, 360);
    if c == text {
        String::new()
    } else {
        c
    }
}

/// Returns (raw selected text, cleaned text, surrounding context).
fn selection_from_element(element: &UIElement) -> Result<(String, String, String), String> {
    let pattern: UITextPattern = element.get_pattern().map_err(|e| {
        format!(
            "no text pattern (name={:?}, class={:?}, type={:?}): {e}",
            element.get_name().ok(),
            element.get_classname().ok(),
            element.get_control_type().ok()
        )
    })?;
    let ranges = pattern
        .get_selection()
        .map_err(|e| format!("get_selection failed: {e}"))?;
    let range = ranges
        .first()
        .ok_or_else(|| "selection range is empty".to_string())?;
    let raw = range
        .get_text(-1)
        .map_err(|e| format!("get_text failed: {e}"))?;
    let text = clean_text(&raw);
    if text.is_empty() {
        return Err("selected text is empty".to_string());
    }
    let mut context = String::new();
    let ctx_range = range.clone();
    if ctx_range.expand_to_enclosing_unit(TextUnit::Paragraph).is_ok() {
        if let Ok(ctx_raw) = ctx_range.get_text(-1) {
            context = crop_context(&ctx_raw, &text);
        }
    }
    Ok((raw, text, context))
}

fn uia_selection() -> Result<(String, String, String), String> {
    let automation = UIAutomation::new().map_err(|e| format!("init uiautomation: {e}"))?;
    let focused = automation
        .get_focused_element()
        .map_err(|e| format!("get_focused_element failed: {e}"))?;

    // Try the focused element first, then walk up a few ancestors: in several editors and
    // WebView-based readers the focused node is a child that doesn't expose TextPattern itself.
    let mut candidates: Vec<UIElement> = vec![focused.clone()];
    if let Ok(walker) = automation.create_tree_walker() {
        let mut current = focused;
        for _ in 0..5 {
            match walker.get_parent(&current) {
                Ok(parent) => {
                    candidates.push(parent.clone());
                    current = parent;
                }
                Err(_) => break,
            }
        }
    }

    let mut errors: Vec<String> = Vec::new();
    for element in &candidates {
        match selection_from_element(element) {
            Ok(found) => return Ok(found),
            Err(e) => errors.push(e),
        }
    }
    Err(format!("{} candidate(s): {}", candidates.len(), errors.join(" | ")))
}

const MODIFIER_KEYS: &[(i32, &str)] = &[
    (0x12, "Alt"),
    (0xA4, "LeftAlt"),
    (0xA5, "RightAlt"),
    (0x11, "Ctrl"),
    (0xA2, "LeftCtrl"),
    (0xA3, "RightCtrl"),
    (0x10, "Shift"),
    (0xA0, "LeftShift"),
    (0xA1, "RightShift"),
    (0x5B, "LeftWin"),
    (0x5C, "RightWin"),
];

fn held_modifier() -> Option<&'static str> {
    for (vk, name) in MODIFIER_KEYS {
        let state = unsafe { GetAsyncKeyState(*vk) };
        if (state as u16 & 0x8000) != 0 {
            return Some(*name);
        }
    }
    None
}

fn release_modifier_keys() {
    unsafe {
        for (vk, _) in MODIFIER_KEYS {
            let scan = MapVirtualKeyW(*vk as u32, 0) as u8;
            keybd_event(*vk as u8, scan, KEYEVENTF_KEYUP, 0);
        }
    }
}

/// The global hotkey fires on key-down, while Alt/Ctrl/Shift are still physically held.
/// Sending Ctrl+C at that moment actually produces Ctrl+Alt+C, which most readers ignore.
/// Wait for the user to let go of the hotkey before reading or simulating copy.
fn focused_is_menu_bar() -> bool {
    let Ok(automation) = UIAutomation::new() else {
        return false;
    };
    let Ok(element) = automation.get_focused_element() else {
        return false;
    };
    matches!(element.get_control_type(), Ok(ct) if format!("{ct:?}").eq_ignore_ascii_case("MenuBar"))
}

fn send_escape() {
    unsafe {
        let scan = MapVirtualKeyW(0x1B, 0) as u8;
        keybd_event(0x1B, scan, 0, 0);
        thread::sleep(Duration::from_millis(28));
        keybd_event(0x1B, scan, KEYEVENTF_KEYUP, 0);
    }
}

/// Pressing Alt+Q with a physical keyboard can make ArcMD's native window menu bar
/// ("应用程序") take focus even though Q is swallowed by the global hotkey. ArcMD then keeps
/// its text selection, but Ctrl+C goes to the menu instead of the editor and copies nothing.
/// An Escape closes the menu and returns focus to the editor without clearing the selection.
fn dismiss_menu_bar_if_active() -> bool {
    if !focused_is_menu_bar() {
        return false;
    }
    log_line("focused control is a MenuBar (Alt activated the app menu); sending Escape to restore editor focus");
    send_escape();
    thread::sleep(Duration::from_millis(170));
    if focused_is_menu_bar() {
        send_escape();
        thread::sleep(Duration::from_millis(140));
    }
    let still_menu = focused_is_menu_bar();
    log_line(&format!(
        "menu dismiss finished: still_menubar={still_menu}"
    ));
    true
}

pub(crate) fn wait_modifiers_released(max_wait_ms: u64) -> u64 {
    let start = Instant::now();
    loop {
        if let Some(name) = held_modifier() {
            if start.elapsed() >= Duration::from_millis(max_wait_ms) {
                log_line(&format!(
                    "modifier {name} still held after {max_wait_ms}ms; releasing modifier keys"
                ));
                release_modifier_keys();
                thread::sleep(Duration::from_millis(35));
                return start.elapsed().as_millis() as u64;
            }
            thread::sleep(Duration::from_millis(20));
        } else {
            let waited = start.elapsed().as_millis() as u64;
            if waited >= 25 {
                log_line(&format!("waited {waited}ms for hotkey modifiers to be released"));
            }
            return waited;
        }
    }
}

fn send_ctrl_c() {
    unsafe {
        // Virtual-key codes: Ctrl = 0x11, C = 0x43. Include scan codes for apps that read them.
        let ctrl_scan = MapVirtualKeyW(0x11, 0) as u8;
        let c_scan = MapVirtualKeyW(0x43, 0) as u8;
        keybd_event(0x11, ctrl_scan, 0, 0);
        thread::sleep(Duration::from_millis(16));
        keybd_event(0x43, c_scan, 0, 0);
        thread::sleep(Duration::from_millis(24));
        keybd_event(0x43, c_scan, KEYEVENTF_KEYUP, 0);
        thread::sleep(Duration::from_millis(10));
        keybd_event(0x11, ctrl_scan, KEYEVENTF_KEYUP, 0);
    }
}

fn tap_extended_key(vk: u8, hold_ms: u64, gap_ms: u64) {
    unsafe {
        let scan = MapVirtualKeyW(vk as u32, 0) as u8;
        keybd_event(vk, scan, KEYEVENTF_EXTENDEDKEY, 0);
        thread::sleep(Duration::from_millis(hold_ms));
        keybd_event(vk, scan, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
    }
    thread::sleep(Duration::from_millis(gap_ms));
}

fn hold_shift(key_ms: u64) {
    unsafe {
        let scan = MapVirtualKeyW(0x10, 0) as u8;
        keybd_event(0x10, scan, 0, 0);
    }
    thread::sleep(Duration::from_millis(key_ms));
}

fn release_shift(key_ms: u64) {
    unsafe {
        let scan = MapVirtualKeyW(0x10, 0) as u8;
        keybd_event(0x10, scan, KEYEVENTF_KEYUP, 0);
    }
    thread::sleep(Duration::from_millis(key_ms));
}

fn copy_with_clipboard_wait(timeout_ms: u64) -> Option<String> {
    let before = unsafe { GetClipboardSequenceNumber() };
    send_ctrl_c();
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(25));
        if unsafe { GetClipboardSequenceNumber() } != before {
            thread::sleep(Duration::from_millis(55));
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(text) = cb.get_text() {
                    return Some(text);
                }
            }
        }
    }
    None
}

/// Simulate Ctrl+C and wait for the clipboard to change, returning the copied plain text.
/// Used by the ArcMD paste path to verify the live selection still matches what was captured.
pub(crate) fn copy_selection_with_wait(timeout_ms: u64) -> Option<String> {
    copy_with_clipboard_wait(timeout_ms)
}

const CONTEXT_CHARS: usize = 12;

/// ArcMD's custom clipboard only contains the selected text (no offsets). To locate the exact
/// selected occurrence later, capture a few characters on BOTH sides of the selection:
///   original [S..E]
///   Left -> collapse to S; Shift+Left N -> left context (copy)
///   Right -> collapse back to S; Shift+Right (len+N) -> selected + right context (copy)
///   Left -> collapse to S; Shift+Right len -> restore the original selection
/// The document itself is never modified here.
fn extract_arcmd_contexts(raw_selected: &str) -> (Option<String>, Option<String>) {
    if raw_selected.contains('\n') || raw_selected.contains('\r') {
        return (None, None);
    }
    let sel = raw_selected.trim();
    let sel_len = sel.chars().count();
    if sel.is_empty() || sel_len > 8 {
        return (None, None);
    }
    log_line(&format!(
        "arcmd context: capturing up to {CONTEXT_CHARS} chars on each side of a {sel_len}-char selection"
    ));

    // ---- left context ----
    tap_extended_key(0x25, 12, 28); // VK_LEFT: collapse selection to its start S
    hold_shift(25);
    for _ in 0..CONTEXT_CHARS {
        tap_extended_key(0x25, 10, 9);
    }
    release_shift(50);
    let left_raw = copy_with_clipboard_wait(650);

    // ---- right context ----
    // Right collapses the left-context selection to its end (= S), then Shift+Right selects
    // the original selection plus CONTEXT_CHARS characters after it.
    tap_extended_key(0x27, 12, 32); // VK_RIGHT
    hold_shift(25);
    for _ in 0..(sel_len + CONTEXT_CHARS) {
        tap_extended_key(0x27, 10, 9);
    }
    release_shift(50);
    let right_ext = copy_with_clipboard_wait(700);
    let right_ctx = right_ext.and_then(|ext| {
        let normalized = ext.replace("\r\n", "\n").replace('\r', "\n");
        if !normalized.starts_with(sel) {
            log_line("arcmd context: right-context copy did not start with the selection");
            return None;
        }
        let rest = &normalized[sel.len()..];
        let rest = rest.split('\n').next().unwrap_or("");
        if rest.is_empty() {
            None
        } else {
            Some(rest.to_string())
        }
    });

    // ---- restore the original selection ----
    // The right-context selection spans [S..E+N]; Left collapses to its start S, then
    // Shift+Right len(sel) selects the original selection again.
    tap_extended_key(0x25, 12, 32); // VK_LEFT
    hold_shift(25);
    for _ in 0..sel_len {
        tap_extended_key(0x27, 10, 9);
    }
    release_shift(50);
    let restored = copy_with_clipboard_wait(650);
    let restored_ok = restored
        .as_deref()
        .map(|t| t.trim_matches('\n') == sel)
        .unwrap_or(false);

    let left_ctx = left_raw.and_then(|raw| {
        let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
        let trimmed = normalized.trim_end_matches('\n');
        // Context spanning a line/block boundary is unreliable as a raw-Markdown anchor; keep
        // only the part after the last line break.
        let line = match trimmed.rfind('\n') {
            Some(idx) => &trimmed[idx + 1..],
            None => trimmed,
        };
        if line.trim().is_empty() {
            None
        } else {
            Some(line.to_string())
        }
    });
    log_line(&format!(
        "arcmd context: left_chars={}, right_chars={}, selection_restored={restored_ok}",
        left_ctx.as_ref().map(|s| s.chars().count()).unwrap_or(0),
        right_ctx.as_ref().map(|s| s.chars().count()).unwrap_or(0),
    ));
    (left_ctx, right_ctx)
}

fn is_arcmd_path(exe_path: &str) -> bool {
    std::path::Path::new(exe_path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("ArcMD.exe"))
        .unwrap_or(false)
}

pub(crate) fn send_ctrl_v() {
    unsafe {
        let ctrl_scan = MapVirtualKeyW(0x11, 0) as u8;
        let v_scan = MapVirtualKeyW(0x56, 0) as u8;
        keybd_event(0x11, ctrl_scan, 0, 0);
        thread::sleep(Duration::from_millis(16));
        keybd_event(0x56, v_scan, 0, 0);
        thread::sleep(Duration::from_millis(24));
        keybd_event(0x56, v_scan, KEYEVENTF_KEYUP, 0);
        thread::sleep(Duration::from_millis(10));
        keybd_event(0x11, ctrl_scan, KEYEVENTF_KEYUP, 0);
    }
}

/// Returns (raw copied text, cleaned text).
fn clipboard_selection(
    capture_context: bool,
) -> Result<(String, String, Option<String>, Option<String>), String> {
    let old_text = match arboard::Clipboard::new() {
        Ok(mut c) => c.get_text().ok(),
        Err(e) => {
            log_line(&format!("initial clipboard open failed: {e}"));
            None
        }
    };
    // Make sure no hotkey modifier is still down (e.g. Alt from Alt+Q), otherwise Ctrl+C
    // is delivered as Ctrl+Alt+C and many apps won't copy the selection.
    wait_modifiers_released(900);
    // If Alt activated the foreground app's native menu bar, close it so keyboard focus returns
    // to the text control while keeping the selection intact.
    dismiss_menu_bar_if_active();
    thread::sleep(Duration::from_millis(25));

    let mut copied: Option<(String, String)> = None;
    let mut last_error: Option<String> = None;
    let mut saw_seq_change = false;

    // Try twice: the first copy can be dropped transiently if the target app is still busy
    // finishing its selection UI or another process briefly holds the clipboard.
    'attempts: for attempt in 0..2 {
        if attempt > 0 {
            log_line("clipboard fallback: first Ctrl+C produced no text, retrying");
            wait_modifiers_released(300);
            thread::sleep(Duration::from_millis(90));
        }
        let before = unsafe { GetClipboardSequenceNumber() };
        send_ctrl_c();
        let deadline =
            Instant::now() + Duration::from_millis(if attempt == 0 { 900 } else { 1200 });
        while Instant::now() < deadline {
            thread::sleep(Duration::from_millis(30));
            let seq = unsafe { GetClipboardSequenceNumber() };
            if seq != before {
                saw_seq_change = true;
                // Give slow apps (WPS, large PDFs) a moment to finish writing the clipboard.
                thread::sleep(Duration::from_millis(60));
                match arboard::Clipboard::new() {
                    Ok(mut cb) => match cb.get_text() {
                        Ok(raw) => {
                            let cleaned = clean_text(&raw);
                            if !cleaned.is_empty() {
                                copied = Some((raw, cleaned));
                                break 'attempts;
                            }
                            last_error = Some("clipboard text is empty".to_string());
                        }
                        Err(e) => last_error = Some(format!("get_text: {e}")),
                    },
                    Err(e) => last_error = Some(format!("open clipboard: {e}")),
                }
            }
        }
    }
    // For short ArcMD selections, capture surrounding left/right context so a later "一键注音"
    // can patch this exact occurrence even when the same word/character appears several times
    // (including words at the very start of a paragraph, where there is no left context).
    let mut left_context: Option<String> = None;
    let mut right_context: Option<String> = None;
    if capture_context {
        if let Some((raw, cleaned)) = copied.as_ref() {
            if raw.trim() == cleaned.as_str()
                && !cleaned.is_empty()
                && cleaned.chars().count() <= 8
            {
                let (left, right) = extract_arcmd_contexts(raw);
                left_context = left;
                right_context = right;
            }
        }
    }

    // Restore text clipboard content if there was any. Non-text clipboard contents cannot be restored here.
    if let Some(old) = old_text {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text(old);
        }
    }
    match copied {
        Some((raw, cleaned)) => Ok((raw, cleaned, left_context, right_context)),
        None => Err(format!(
            "simulated Ctrl+C got no text after 2 attempts (sequence_changed={saw_seq_change}, detail={})",
            last_error.unwrap_or_else(|| "no clipboard change before timeout".to_string())
        )),
    }
}

fn friendly_app_name(exe_name: &str) -> String {
    let lower = exe_name.to_lowercase();
    match lower.as_str() {
        "readest.exe" => "Readest".to_string(),
        "reeden.exe" => "Reeden".to_string(),
        "wps.exe" | "wpp.exe" | "et.exe" | "wpspdf.exe" | "wpscloudsvr.exe" => "WPS".to_string(),
        "typora.exe" => "Typora".to_string(),
        "code.exe" | "code - insiders.exe" => "VS Code".to_string(),
        "obsidian.exe" => "Obsidian".to_string(),
        "arcmd.exe" => "arcmd".to_string(),
        "notepad.exe" => "记事本".to_string(),
        "windowsterminal.exe" => "Windows Terminal".to_string(),
        "acrobat.exe" | "acrord32.exe" => "Acrobat".to_string(),
        "foxitpdfreader.exe" | "foxitphantompdf.exe" => "Foxit".to_string(),
        _ => exe_name
            .strip_suffix(".exe")
            .or_else(|| exe_name.strip_suffix(".EXE"))
            .unwrap_or(exe_name)
            .to_string(),
    }
}

/// Returns (friendly app name, window title, full executable path).
fn foreground_info() -> (String, String, String) {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return ("未知应用".to_string(), String::new(), String::new());
        }
        let len = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0u16; (len.max(0) as usize).min(512) + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        let title = truncate_chars(title.trim(), 120).0;

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut app = "未知应用".to_string();
        let mut exe_path = String::new();
        if pid != 0 {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !process.is_null() {
                let mut path_buf = vec![0u16; 1024];
                let mut size = path_buf.len() as u32;
                if QueryFullProcessImageNameW(process, 0, path_buf.as_mut_ptr(), &mut size) != 0 {
                    let path = String::from_utf16_lossy(&path_buf[..size as usize]);
                    if let Some(name) = path.rsplit(['\\', '/']).next() {
                        app = friendly_app_name(name);
                    }
                    exe_path = path;
                }
                CloseHandle(process);
            }
        }
        (app, title, exe_path)
    }
}

pub fn current_source() -> (String, String) {
    let (app, title, _) = foreground_info();
    (app, title)
}

pub fn read_clipboard_text() -> Option<String> {
    arboard::Clipboard::new()
        .ok()
        .and_then(|mut c| c.get_text().ok())
        .map(|t| clean_text(&t))
        .filter(|t| !t.is_empty())
}

pub fn cursor_position() -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt) != 0 {
            (pt.x, pt.y)
        } else {
            (200, 200)
        }
    }
}

pub fn capture_selection() -> Captured {
    let (source_app, window_title, source_exe) = foreground_info();
    let source_hwnd = unsafe { GetForegroundWindow() } as isize;
    log_line(&format!(
        "capture start: source_app={source_app}, title={window_title:?}, hwnd={source_hwnd}, exe={source_exe:?}"
    ));

    // Wait until Alt/Q (or Ctrl/Shift if the user changed the hotkey) are physically released.
    let waited = wait_modifiers_released(900);
    // Physical Alt presses can activate ArcMD's native menu bar; dismiss it right away.
    let menu_dismissed = dismiss_menu_bar_if_active();
    if menu_dismissed {
        log_line("menu bar was focused after Alt+Q; dismissed before reading selection");
    }
    let mut text = String::new();
    let mut context = String::new();
    let mut method = "none".to_string();
    let mut raw_text: Option<String> = None;
    let mut left_context: Option<String> = None;
    let mut right_context: Option<String> = None;

    if held_modifier().is_none() {
        match uia_selection() {
            Ok((raw, t, c)) => {
                log_line(&format!(
                    "uia ok: text_len={}, raw_len={}, context_len={}",
                    t.chars().count(),
                    raw.chars().count(),
                    c.chars().count()
                ));
                raw_text = Some(raw);
                text = t;
                context = c;
                method = "uia".to_string();
            }
            Err(e) => log_line(&format!("uia failed (after {waited}ms wait): {e}")),
        }
    } else {
        log_line("uia skipped: modifier still held after wait");
    }

    if text.is_empty() {
        let capture_context = is_arcmd_path(&source_exe);
        match clipboard_selection(capture_context) {
            Ok((raw, t, left, right)) => {
                log_line(&format!(
                    "clipboard fallback ok: text_len={}, raw_len={}, left_context_chars={}, right_context_chars={}",
                    t.chars().count(),
                    raw.chars().count(),
                    left.as_ref().map(|s| s.chars().count()).unwrap_or(0),
                    right.as_ref().map(|s| s.chars().count()).unwrap_or(0)
                ));
                raw_text = Some(raw);
                left_context = left;
                right_context = right;
                text = t;
                context = String::new();
                method = "clipboard".to_string();
            }
            Err(e) => log_line(&format!("clipboard fallback failed: {e}")),
        }
    }

    let mut warning = None;
    let mut can_replace = raw_text.is_some();
    if text.is_empty() {
        log_line("capture finished: no text obtained");
        warning = Some(
            "没有获取到选中的文字。请先在阅读器里拖选一个分句或词语，再按热键；如果仍然失败，请确认应用允许复制（Reeden 可在设置中开启 Ctrl+C 复制选中文本）。"
                .to_string(),
        );
        can_replace = false;
    } else {
        let (truncated, was_truncated) = truncate_chars(&text, 300);
        if was_truncated {
            warning = Some("选中的内容较长，本次只解析前 300 个字符。".to_string());
            // Don't offer write-back for a truncated selection, otherwise the tail would be lost.
            can_replace = false;
            raw_text = None;
            left_context = None;
            right_context = None;
        }
        // Keep raw write-back text bounded and non-empty.
        if let Some(raw) = raw_text.as_ref() {
            if raw.trim().is_empty() || raw.chars().count() > 4000 {
                raw_text = None;
                left_context = None;
                right_context = None;
                can_replace = false;
            }
        }
        text = truncated;
        if context.chars().count() > 800 {
            context = context.chars().take(800).collect();
        }
        log_line(&format!(
            "capture finished: method={method}, text_len={}, context_len={}, can_replace={can_replace}",
            text.chars().count(),
            context.chars().count()
        ));
    }

    Captured {
        text,
        context,
        source_app,
        window_title,
        method,
        warning,
        raw_text,
        can_replace,
        source_hwnd,
        source_exe,
        left_context,
        right_context,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_pdf_line_wraps() {
        assert_eq!(clean_text("学而时习之，\r\n不亦说乎？"), "学而时习之，不亦说乎？");
        assert_eq!(clean_text("學而時習之，\n不亦說乎？"), "學而時習之，不亦說乎？");
    }

    #[test]
    fn cleans_han_spaces_but_keeps_latin() {
        assert_eq!(clean_text("学 而 时 习 之  hello  world"), "学而时习之 hello world");
    }
}
