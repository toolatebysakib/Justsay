use arboard::{Clipboard, ImageData};
use kotha_core::{AppConfig, PasteProfile, PasteStrategy};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const MODIFIER_WAIT_TIMEOUT: Duration = Duration::from_millis(220);
const MODIFIER_POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveAppInfo {
    pub process_name: String,
    pub window_title: String,
    pub display_name: String,
    #[serde(default)]
    pub exe_path: Option<String>,
    #[serde(skip)]
    pub hwnd: Option<isize>,
    #[serde(skip)]
    pub icon_hwnd: Option<isize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InsertionStatus {
    Inserted,
    CopiedFallback,
    /// Neither pasted nor copied. The text is only in the Audio Vault.
    Failed,
    Empty,
}

impl InsertionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Inserted => "Inserted",
            Self::CopiedFallback => "CopiedFallback",
            Self::Failed => "Failed",
            Self::Empty => "Empty",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InsertionOutcome {
    pub status: InsertionStatus,
    pub target_app: Option<String>,
    pub profile_id: String,
    pub strategy_used: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectTypingStep {
    Text(String),
    ShiftEnter,
    Enter,
}

#[derive(Debug, Clone, PartialEq)]
enum ClipboardSnapshot {
    Text(String),
    /// Formatted text with its plain version, as copied from a browser or Word.
    Html {
        html: String,
        text: String,
    },
    /// Files copied in Explorer.
    Files(Vec<PathBuf>),
    Image {
        width: usize,
        height: usize,
        bytes: Vec<u8>,
    },
}

/// What was on the clipboard before Justsay put a transcript there.
#[derive(Debug)]
struct PendingRestore {
    id: u64,
    prior: Option<ClipboardSnapshot>,
    written: String,
    seq: Option<u32>,
}

impl PendingRestore {
    /// Whether the clipboard still holds the transcript, untouched by the user or another app.
    fn is_untouched(&self, seq: Option<u32>, text: Option<&str>) -> bool {
        let same_seq = match (self.seq, seq) {
            (Some(ours), Some(now)) => ours == now,
            _ => true,
        };
        same_seq && text == Some(self.written.as_str())
    }
}

/// Holds the restore that is still due. Pasting and restoring both lock it, so two dictations in
/// quick succession cannot mix up the clipboard.
static PENDING_RESTORE: Mutex<Option<PendingRestore>> = Mutex::new(None);

static NEXT_RESTORE_ID: AtomicU64 = AtomicU64::new(1);

fn lock_pending_restore() -> MutexGuard<'static, Option<PendingRestore>> {
    PENDING_RESTORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// What to put back after the next paste. If the clipboard still holds our previous transcript,
/// the user's own content is the one saved before that, not the transcript.
fn prior_for_next_paste(
    pending: Option<PendingRestore>,
    seq: Option<u32>,
    text: Option<&str>,
    snapshot: impl FnOnce() -> Option<ClipboardSnapshot>,
) -> Option<ClipboardSnapshot> {
    match pending {
        Some(p) if p.is_untouched(seq, text) => p.prior,
        _ => snapshot(),
    }
}

/// Select the best matching `PasteProfile` by checking executable/process/bundle identifier first,
/// then falling back to active window title (supporting web apps such as WhatsApp Web, Instagram Web, Claude).
pub fn select_paste_profile(
    config: &AppConfig,
    process_name: &str,
    window_title: &str,
) -> PasteProfile {
    let proc_clean = process_name.trim();
    if !proc_clean.is_empty() {
        let by_proc = config.match_paste_profile(proc_clean);
        if by_proc.id != "default" {
            return by_proc;
        }
    }

    let title_clean = window_title.trim();
    if !title_clean.is_empty() {
        let by_title = config.match_paste_profile(title_clean);
        // A title says little about the program: a video project called "Terminal" is not a
        // terminal, and Ctrl+Shift+V does something else there.
        if by_title.id != "default" && (proc_clean.is_empty() || !by_title.use_shift_paste) {
            return by_title;
        }
    }
    config.match_paste_profile("")
}

/// Normalize CRLF/CR into LF and produce clean typing steps respecting `shift_enter_newlines`.
pub fn build_direct_typing_steps(text: &str, shift_enter_newlines: bool) -> Vec<DirectTypingStep> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let parts: Vec<&str> = normalized.split('\n').collect();
    let mut steps = Vec::with_capacity(parts.len() * 2);
    for (idx, part) in parts.iter().enumerate() {
        if !part.is_empty() {
            steps.push(DirectTypingStep::Text((*part).to_string()));
        }
        if idx + 1 < parts.len() {
            steps.push(if shift_enter_newlines {
                DirectTypingStep::ShiftEnter
            } else {
                DirectTypingStep::Enter
            });
        }
    }
    steps
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut cb = Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    cb.set_text(text.to_string())
        .map_err(|e| format!("Failed to write clipboard: {e}"))?;
    Ok(())
}

pub fn detect_foreground_app() -> Option<ActiveAppInfo> {
    platform::detect_foreground_app()
}

/// Computes the exact Unicode scalar (`.chars()`) common prefix between `already_typed`
/// and `desired`, returning `(backspaces_needed, suffix_to_type)`.
pub fn compute_live_diff<'a>(already_typed: &str, desired: &'a str) -> (usize, &'a str) {
    let mut already_iter = already_typed.chars();
    let mut desired_indices = desired.char_indices();
    let mut byte_split = desired.len();
    let mut matched = true;

    while let Some(dc) = desired_indices.next() {
        match already_iter.next() {
            Some(ac) if ac == dc.1 => continue,
            Some(_) => {
                byte_split = dc.0;
                matched = false;
                break;
            }
            None => {
                byte_split = dc.0;
                matched = false;
                break;
            }
        }
    }

    if matched {
        byte_split = desired.len();
    }

    let common_chars = desired[..byte_split].chars().count();
    let already_chars = already_typed.chars().count();
    let backspaces = already_chars.saturating_sub(common_chars);
    (backspaces, &desired[byte_split..])
}

#[cfg(windows)]
pub fn is_same_foreground_window(expected_hwnd: Option<isize>) -> bool {
    platform::is_same_foreground_window(expected_hwnd)
}

#[cfg(not(windows))]
pub fn is_same_foreground_window(_expected_hwnd: Option<isize>) -> bool {
    false
}

/// Applies incremental Unicode backspaces + typing to the active Windows text box.
/// Returns `Ok(true)` if applied (or already identical), `Ok(false)` if skipped because
/// the foreground window changed or the diff exceeds `max_backspaces`.
pub fn apply_live_text_delta(
    already_typed: &str,
    desired: &str,
    expected_hwnd: Option<isize>,
    shift_enter_newlines: bool,
    max_backspaces: usize,
) -> Result<bool, String> {
    #[cfg(windows)]
    {
        if !is_same_foreground_window(expected_hwnd) || platform::foreground_blocks_input() {
            return Ok(false);
        }
        let (backspaces, suffix) = compute_live_diff(already_typed, desired);
        if backspaces == 0 && suffix.is_empty() {
            return Ok(true);
        }
        if backspaces > max_backspaces {
            return Ok(false);
        }
        platform::send_backspaces_and_unicode(backspaces, suffix, shift_enter_newlines)?;
        Ok(true)
    }

    #[cfg(not(windows))]
    {
        let _ = (already_typed, desired, expected_hwnd, shift_enter_newlines, max_backspaces);
        Ok(false)
    }
}

/// Whether text may be pasted into the window that is in front now. Transcribing takes a moment, and
/// the user may have opened another chat or program meanwhile. With no window in front the paste
/// would go nowhere. macOS and Linux do not report windows, so nothing is expected there.
fn is_expected_window(current: Option<isize>, expected: &[isize]) -> bool {
    match current {
        Some(hwnd) if !expected.is_empty() => expected.contains(&hwnd),
        _ => expected.is_empty(),
    }
}

/// Leaves the text on the clipboard for the user to paste. No restore may follow.
pub fn copy_instead_of_pasting(
    text: &str,
    target_app: Option<String>,
    reason: &str,
) -> InsertionOutcome {
    let mut pending = lock_pending_restore();
    *pending = None;
    let written = Clipboard::new().and_then(|mut cb| write_clipboard_text(&mut cb, text));
    InsertionOutcome {
        status: match written {
            Ok(()) => InsertionStatus::CopiedFallback,
            Err(_) => InsertionStatus::Failed,
        },
        target_app,
        profile_id: "none".into(),
        strategy_used: "copied_fallback".into(),
        message: Some(match written {
            Ok(()) => reason.to_string(),
            Err(e) => format!("{reason}, and the clipboard is unavailable: {e}"),
        }),
    }
}

/// `expected_windows` are the windows that were in front when the dictation started and stopped.
pub fn inject_text(
    text: &str,
    config: &AppConfig,
    fallback_app: Option<&ActiveAppInfo>,
    expected_windows: &[isize],
) -> InsertionOutcome {
    if text.trim().is_empty() {
        return InsertionOutcome {
            status: InsertionStatus::Empty,
            target_app: fallback_app.map(|a| a.display_name.clone()),
            profile_id: "none".into(),
            strategy_used: "none".into(),
            message: None,
        };
    }

    let front = || detect_foreground_app().filter(|a| !is_self_overlay_app(a));
    let mut current_app = front();
    // While Windows switches between two windows, neither is in front for a moment.
    for _ in 0..5 {
        if current_app.is_some() || expected_windows.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
        current_app = front();
    }
    let current_hwnd = current_app.as_ref().and_then(|a| a.hwnd);
    if !is_expected_window(current_hwnd, expected_windows) {
        let target = fallback_app.map(|a| a.display_name.clone());
        return copy_instead_of_pasting(text, target, "Another window was opened");
    }
    if platform::foreground_blocks_input() {
        let target = current_app.map(|a| a.display_name);
        return copy_instead_of_pasting(text, target, "This program runs as administrator");
    }
    let app_info = current_app.as_ref().or(fallback_app);
    let (proc_name, win_title, target_display) = match app_info {
        Some(a) => (
            a.process_name.as_str(),
            a.window_title.as_str(),
            Some(a.display_name.clone()),
        ),
        None => ("", "", None),
    };

    let profile = select_paste_profile(config, proc_name, win_title);
    let effective_strategy = match profile.strategy {
        PasteStrategy::AutoDetect => PasteStrategy::ClipboardPaste,
        other => other,
    };

    match effective_strategy {
        PasteStrategy::DirectUnicode => {
            wait_for_modifiers_release(MODIFIER_WAIT_TIMEOUT);
            match platform::send_direct_unicode(text, profile.shift_enter_newlines) {
                Ok(()) => InsertionOutcome {
                    status: InsertionStatus::Inserted,
                    target_app: target_display,
                    profile_id: profile.id,
                    strategy_used: "direct_unicode".into(),
                    message: None,
                },
                Err(direct_err) => {
                    tracing::warn!("DirectUnicode injection failed ({direct_err}); falling back to ClipboardPaste");
                    inject_via_clipboard(text, config, &profile, target_display)
                }
            }
        }
        PasteStrategy::ClipboardPaste | PasteStrategy::AutoDetect => {
            inject_via_clipboard(text, config, &profile, target_display)
        }
    }
}

fn is_self_overlay_app(app: &ActiveAppInfo) -> bool {
    let title_lower = app.window_title.to_lowercase();
    title_lower == "justsay hud" || title_lower == "kotha hud"
}

fn inject_via_clipboard(
    text: &str,
    config: &AppConfig,
    profile: &PasteProfile,
    target_display: Option<String>,
) -> InsertionOutcome {
    let failed = |message: String| InsertionOutcome {
        status: InsertionStatus::Failed,
        target_app: target_display.clone(),
        profile_id: profile.id.clone(),
        strategy_used: "failed".into(),
        message: Some(message),
    };
    let mut pending = lock_pending_restore();
    let mut clipboard = match Clipboard::new() {
        Ok(cb) => cb,
        Err(e) => return failed(format!("System clipboard unavailable: {e}")),
    };

    let earlier = pending.take();
    let prior = if config.restore_clipboard {
        let seq = platform::clipboard_sequence_number();
        let current = earlier.as_ref().and_then(|_| clipboard.get_text().ok());
        prior_for_next_paste(earlier, seq, current.as_deref(), || {
            snapshot_clipboard(&mut clipboard)
        })
    } else {
        None
    };

    if let Err(e) = write_clipboard_text(&mut clipboard, text) {
        return failed(format!("Could not write to the clipboard: {e}"));
    }

    let seq_after_write = platform::clipboard_sequence_number();

    // Release / wait for lingering hotkey modifiers (Ctrl/Alt/Shift/Meta) up to 220ms
    wait_for_modifiers_release(MODIFIER_WAIT_TIMEOUT);

    if profile.pre_paste_delay_ms > 0 {
        std::thread::sleep(Duration::from_millis(profile.pre_paste_delay_ms));
    }

    match platform::send_paste_chord(profile.use_shift_paste) {
        Ok(()) => {
            if prior.is_some() {
                let id = NEXT_RESTORE_ID.fetch_add(1, Ordering::Relaxed);
                *pending = Some(PendingRestore {
                    id,
                    prior,
                    written: text.to_string(),
                    seq: seq_after_write,
                });
                spawn_delayed_clipboard_restore(id, profile.restore_delay_ms);
            }
            InsertionOutcome {
                status: InsertionStatus::Inserted,
                target_app: target_display,
                profile_id: profile.id.clone(),
                strategy_used: if profile.use_shift_paste {
                    "clipboard_shift_paste".into()
                } else {
                    "clipboard_paste".into()
                },
                message: None,
            }
        }
        Err(err) => {
            tracing::warn!("OS paste chord failed ({err}); keeping transcript on clipboard");
            InsertionOutcome {
                status: InsertionStatus::CopiedFallback,
                target_app: target_display,
                profile_id: profile.id.clone(),
                strategy_used: "copied_fallback".into(),
                message: Some(format!(
                    "Transcript copied to clipboard ({err}). Press paste to insert."
                )),
            }
        }
    }
}

/// Another program can hold the clipboard open for a moment, so one failure is not final.
fn write_clipboard_text(cb: &mut Clipboard, text: &str) -> Result<(), arboard::Error> {
    let mut attempts = 0;
    loop {
        match cb.set_text(text.to_string()) {
            Err(_) if attempts < 4 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(30));
            }
            result => return result,
        }
    }
}

fn snapshot_clipboard(cb: &mut Clipboard) -> Option<ClipboardSnapshot> {
    if let Ok(files) = cb.get().file_list() {
        if !files.is_empty() {
            return Some(ClipboardSnapshot::Files(files));
        }
    }
    if let Ok(text) = cb.get_text() {
        return Some(match cb.get().html() {
            Ok(html) if !html.trim().is_empty() => ClipboardSnapshot::Html { html, text },
            _ => ClipboardSnapshot::Text(text),
        });
    }
    if let Ok(img) = cb.get_image() {
        return Some(ClipboardSnapshot::Image {
            width: img.width,
            height: img.height,
            bytes: img.bytes.into_owned(),
        });
    }
    None
}

fn restore_clipboard_snapshot(cb: &mut Clipboard, snap: ClipboardSnapshot) {
    let result = match snap {
        ClipboardSnapshot::Text(t) => cb.set_text(t),
        ClipboardSnapshot::Html { html, text } => cb.set_html(html, Some(text)),
        ClipboardSnapshot::Files(files) => cb.set().file_list(&files),
        ClipboardSnapshot::Image {
            width,
            height,
            bytes,
        } => cb.set_image(ImageData {
            width,
            height,
            bytes: Cow::Owned(bytes),
        }),
    };
    if let Err(e) = result {
        tracing::warn!("Could not restore the clipboard: {e}");
    }
}

/// A busy program reads the clipboard late. If the old content is back by then, that is what it
/// pastes, so the wait is never shorter than this.
const MIN_RESTORE_DELAY_MS: u64 = 900;

fn spawn_delayed_clipboard_restore(id: u64, delay_ms: u64) {
    let wait_ms = delay_ms.max(MIN_RESTORE_DELAY_MS);
    std::thread::Builder::new()
        .name("kotha-clipboard-restore".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(wait_ms));
            let mut pending = lock_pending_restore();
            // A newer dictation took over the restore, including the original content.
            if pending.as_ref().map(|p| p.id) != Some(id) {
                return;
            }
            let Some(due) = pending.take() else { return };
            let Ok(mut cb) = Clipboard::new() else {
                return;
            };
            let seq = platform::clipboard_sequence_number();
            if !due.is_untouched(seq, cb.get_text().ok().as_deref()) {
                tracing::debug!("Clipboard changed before restore; leaving it alone");
                return;
            }
            if let Some(prior) = due.prior {
                restore_clipboard_snapshot(&mut cb, prior);
            }
        })
        .ok();
}

fn wait_for_modifiers_release(timeout: Duration) {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if !platform::any_modifier_pressed() {
            return;
        }
        std::thread::sleep(MODIFIER_POLL_INTERVAL);
    }
    platform::release_stuck_modifiers();
}

// ---------------------------------------------------------------------------
// Platform implementations: Windows, macOS, Linux (X11)
// ---------------------------------------------------------------------------

#[cfg(windows)]
pub(crate) mod platform {
    use super::{build_direct_typing_steps, ActiveAppInfo, DirectTypingStep};
    use std::path::Path;
    use windows_sys::Win32::Foundation::{
        GetLastError, BOOL, CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
        VK_BACK, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
        VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, GetClassNameW, GetForegroundWindow, GetWindowTextW,
        GetWindowThreadProcessId,
    };

    pub fn clipboard_sequence_number() -> Option<u32> {
        Some(unsafe { GetClipboardSequenceNumber() })
    }

    pub fn is_same_foreground_window(expected_hwnd: Option<isize>) -> bool {
        let Some(target) = expected_hwnd else {
            return false;
        };
        if target == 0 {
            return false;
        }
        let fg = unsafe { GetForegroundWindow() };
        !fg.is_null() && (fg as isize) == target
    }

    /// `None` when Windows gives no clear answer.
    pub(super) unsafe fn is_elevated(process: HANDLE) -> Option<bool> {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            // An ordinary program may not look into one that runs as administrator.
            return (GetLastError() == ERROR_ACCESS_DENIED).then_some(true);
        }
        let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut info as *mut TOKEN_ELEVATION as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        (ok != 0).then_some(info.TokenIsElevated != 0)
    }

    /// Windows ignores simulated keys for programs that run as administrator, and `SendInput`
    /// reports success all the same, so the transcript would vanish without a message.
    pub fn foreground_blocks_input() -> bool {
        unsafe {
            if is_elevated(GetCurrentProcess()) != Some(false) {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
            if pid == 0 {
                return false;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return false;
            }
            let elevated = is_elevated(process);
            CloseHandle(process);
            elevated == Some(true)
        }
    }

    unsafe fn query_process_exe(pid: u32) -> Option<(String, String)> {
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut path_buf = [0u16; 1024];
        let mut size = path_buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            path_buf.as_mut_ptr(),
            &mut size,
        ) != 0;
        CloseHandle(handle);
        if !ok || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&path_buf[..size as usize]);
        let name = Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            None
        } else {
            Some((name, full))
        }
    }

    struct UwpSearchCtx {
        parent_pid: u32,
        found_hwnd: HWND,
        found_pid: u32,
    }

    unsafe extern "system" fn enum_uwp_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam as *mut UwpSearchCtx);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 && pid != ctx.parent_pid {
            let mut class_buf = [0u16; 128];
            let len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
            if len > 0 {
                let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
                if class_name == "Windows.UI.Core.CoreWindow" {
                    ctx.found_hwnd = hwnd;
                    ctx.found_pid = pid;
                    return 0; // stop enumeration
                }
            }
            if ctx.found_pid == 0 {
                ctx.found_hwnd = hwnd;
                ctx.found_pid = pid;
            }
        }
        1
    }

    pub fn detect_foreground_app() -> Option<ActiveAppInfo> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }

            let mut title_buf = [0u16; 512];
            let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
            let window_title = if title_len > 0 {
                String::from_utf16_lossy(&title_buf[..title_len as usize])
            } else {
                String::new()
            };

            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let mut icon_hwnd = hwnd;
            let (mut process_name, mut exe_path) = match query_process_exe(pid) {
                Some((n, p)) => (n, Some(p)),
                None => (String::new(), None),
            };

            // Resolve real UWP app hosted inside ApplicationFrameHost.exe (e.g. Store WhatsApp)
            if process_name.eq_ignore_ascii_case("ApplicationFrameHost.exe") && pid != 0 {
                let mut ctx = UwpSearchCtx {
                    parent_pid: pid,
                    found_hwnd: std::ptr::null_mut(),
                    found_pid: 0,
                };
                EnumChildWindows(
                    hwnd,
                    Some(enum_uwp_child),
                    &mut ctx as *mut UwpSearchCtx as LPARAM,
                );
                if ctx.found_pid != 0 {
                    if let Some((child_name, child_path)) = query_process_exe(ctx.found_pid) {
                        process_name = child_name;
                        exe_path = Some(child_path);
                        if !ctx.found_hwnd.is_null() {
                            icon_hwnd = ctx.found_hwnd;
                        }
                    }
                }
            }

            let display_name = if !window_title.trim().is_empty() && !process_name.is_empty() {
                format!("{process_name} — {window_title}")
            } else if !process_name.is_empty() {
                process_name.clone()
            } else {
                window_title.clone()
            };

            if display_name.trim().is_empty() {
                return None;
            }

            Some(ActiveAppInfo {
                process_name,
                window_title,
                display_name,
                exe_path,
                hwnd: Some(hwnd as isize),
                icon_hwnd: Some(icon_hwnd as isize),
            })
        }
    }

    const MOD_KEYS: &[VIRTUAL_KEY] = &[
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LWIN,
        VK_RWIN,
    ];

    pub fn any_modifier_pressed() -> bool {
        unsafe {
            MOD_KEYS
                .iter()
                .any(|&vk| (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0)
        }
    }

    pub fn release_stuck_modifiers() {
        let mut inputs = Vec::new();
        for &vk in MOD_KEYS {
            let down = unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
            if down {
                inputs.push(vk_input(vk, KEYEVENTF_KEYUP));
            }
        }
        if !inputs.is_empty() {
            let _ = send_inputs(&inputs);
        }
    }

    pub fn send_paste_chord(use_shift_paste: bool) -> Result<(), String> {
        let mut inputs = Vec::with_capacity(6);
        inputs.push(vk_input(VK_CONTROL, 0));
        if use_shift_paste {
            inputs.push(vk_input(VK_SHIFT, 0));
        }
        inputs.push(vk_input(VK_V, 0));
        inputs.push(vk_input(VK_V, KEYEVENTF_KEYUP));
        if use_shift_paste {
            inputs.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
        }
        inputs.push(vk_input(VK_CONTROL, KEYEVENTF_KEYUP));
        send_inputs(&inputs)
    }

    pub fn send_backspaces_and_unicode(
        backspaces: usize,
        text: &str,
        shift_enter_newlines: bool,
    ) -> Result<(), String> {
        let mut inputs = Vec::with_capacity(backspaces * 2 + text.len() * 2);
        for _ in 0..backspaces {
            inputs.push(vk_input(VK_BACK, 0));
            inputs.push(vk_input(VK_BACK, KEYEVENTF_KEYUP));
        }
        append_direct_unicode_inputs(&mut inputs, text, shift_enter_newlines);
        if inputs.is_empty() {
            return Ok(());
        }
        send_inputs(&inputs)
    }

    pub fn send_direct_unicode(text: &str, shift_enter_newlines: bool) -> Result<(), String> {
        let mut inputs = Vec::new();
        append_direct_unicode_inputs(&mut inputs, text, shift_enter_newlines);
        if inputs.is_empty() {
            return Ok(());
        }
        send_inputs(&inputs)
    }

    fn append_direct_unicode_inputs(
        inputs: &mut Vec<INPUT>,
        text: &str,
        shift_enter_newlines: bool,
    ) {
        let steps = build_direct_typing_steps(text, shift_enter_newlines);
        for step in steps {
            match step {
                DirectTypingStep::Text(seg) => {
                    for unit in seg.encode_utf16() {
                        inputs.push(unicode_input(unit, 0));
                        inputs.push(unicode_input(unit, KEYEVENTF_KEYUP));
                    }
                }
                DirectTypingStep::ShiftEnter => {
                    inputs.push(vk_input(VK_SHIFT, 0));
                    inputs.push(vk_input(VK_RETURN, 0));
                    inputs.push(vk_input(VK_RETURN, KEYEVENTF_KEYUP));
                    inputs.push(vk_input(VK_SHIFT, KEYEVENTF_KEYUP));
                }
                DirectTypingStep::Enter => {
                    inputs.push(vk_input(VK_RETURN, 0));
                    inputs.push(vk_input(VK_RETURN, KEYEVENTF_KEYUP));
                }
            }
        }
    }

    pub(super) fn vk_input(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        // Without this flag Windows takes the right-hand Ctrl and Alt for the left-hand ones, and
        // the key that should be released stays down.
        let flags = match vk {
            VK_RCONTROL | VK_RMENU | VK_LWIN | VK_RWIN => flags | KEYEVENTF_EXTENDEDKEY,
            _ => flags,
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn unicode_input(scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: scan,
                    dwFlags: KEYEVENTF_UNICODE | flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send_inputs(inputs: &[INPUT]) -> Result<(), String> {
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if (sent as usize) < inputs.len() {
            Err(format!(
                "Windows accepted {sent} of {} key events (the target may run as administrator)",
                inputs.len()
            ))
        } else {
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{build_direct_typing_steps, ActiveAppInfo, DirectTypingStep};
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, CGKeyCode, KeyCode};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    use std::process::Command;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(stateID: u32, key: u16) -> bool;
    }

    const KEYCODE_V: CGKeyCode = 0x09;
    const MOD_KEYCODES: &[CGKeyCode] = &[
        KeyCode::COMMAND,
        KeyCode::RIGHT_COMMAND,
        KeyCode::SHIFT,
        KeyCode::RIGHT_SHIFT,
        KeyCode::OPTION,
        KeyCode::RIGHT_OPTION,
        KeyCode::CONTROL,
        KeyCode::RIGHT_CONTROL,
    ];

    pub fn clipboard_sequence_number() -> Option<u32> {
        None
    }

    pub fn foreground_blocks_input() -> bool {
        false
    }

    pub fn detect_foreground_app() -> Option<ActiveAppInfo> {
        let script = r#"
            tell application "System Events"
                set frontProc to first application process whose frontmost is true
                set appName to name of frontProc
                set bundleId to ""
                try
                    set bundleId to bundle identifier of frontProc
                end try
                set winTitle to ""
                try
                    set winTitle to name of front window of frontProc
                end try
                return appName & "\n" & bundleId & "\n" & winTitle
            end tell
        "#;
        let out = Command::new("osascript")
            .args(["-e", script])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        let app_name = lines.next().unwrap_or("").trim().to_string();
        let bundle_id = lines.next().unwrap_or("").trim().to_string();
        let win_title = lines.next().unwrap_or("").trim().to_string();
        if app_name.is_empty() && bundle_id.is_empty() {
            return None;
        }
        let process_name = if !bundle_id.is_empty() && !app_name.is_empty() {
            format!("{app_name} ({bundle_id})")
        } else if !app_name.is_empty() {
            app_name.clone()
        } else {
            bundle_id
        };
        let display_name = if !win_title.is_empty() && !app_name.is_empty() {
            format!("{app_name} — {win_title}")
        } else {
            app_name
        };
        Some(ActiveAppInfo {
            process_name,
            window_title: win_title,
            display_name,
            exe_path: None,
            hwnd: None,
            icon_hwnd: None,
        })
    }

    pub fn any_modifier_pressed() -> bool {
        unsafe { MOD_KEYCODES.iter().any(|&kc| CGEventSourceKeyState(1, kc)) }
    }

    pub fn release_stuck_modifiers() {}

    pub fn send_paste_chord(use_shift_paste: bool) -> Result<(), String> {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|_| "Failed to create macOS CGEventSource".to_string())?;
        let mut flags = CGEventFlags::CGEventFlagCommand;
        if use_shift_paste {
            flags |= CGEventFlags::CGEventFlagShift;
        }

        let down = CGEvent::new_keyboard_event(source.clone(), KEYCODE_V, true)
            .map_err(|_| "Failed to create CGEvent keydown".to_string())?;
        down.set_flags(flags);
        down.post(CGEventTapLocation::HID);

        let up = CGEvent::new_keyboard_event(source, KEYCODE_V, false)
            .map_err(|_| "Failed to create CGEvent keyup".to_string())?;
        up.set_flags(flags);
        up.post(CGEventTapLocation::HID);
        Ok(())
    }

    pub fn send_direct_unicode(text: &str, shift_enter_newlines: bool) -> Result<(), String> {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|_| "Failed to create macOS CGEventSource".to_string())?;
        let steps = build_direct_typing_steps(text, shift_enter_newlines);

        for step in steps {
            match step {
                DirectTypingStep::Text(seg) => {
                    // CGEventKeyboardSetUnicodeString safely supports chunks up to 20 UTF-16 units
                    let units: Vec<u16> = seg.encode_utf16().collect();
                    for chunk in units.chunks(20) {
                        let ev_down = CGEvent::new_keyboard_event(source.clone(), 0, true)
                            .map_err(|_| "Failed to create CGEvent".to_string())?;
                        ev_down.set_flags(CGEventFlags::CGEventFlagNull);
                        ev_down.set_string_from_utf16_unchecked(chunk);
                        ev_down.post(CGEventTapLocation::HID);

                        let ev_up = CGEvent::new_keyboard_event(source.clone(), 0, false)
                            .map_err(|_| "Failed to create CGEvent".to_string())?;
                        ev_up.set_flags(CGEventFlags::CGEventFlagNull);
                        ev_up.set_string_from_utf16_unchecked(chunk);
                        ev_up.post(CGEventTapLocation::HID);
                    }
                }
                DirectTypingStep::ShiftEnter => {
                    let down = CGEvent::new_keyboard_event(source.clone(), KeyCode::RETURN, true)
                        .map_err(|_| "Failed to create Return event".to_string())?;
                    down.set_flags(CGEventFlags::CGEventFlagShift);
                    down.post(CGEventTapLocation::HID);

                    let up = CGEvent::new_keyboard_event(source.clone(), KeyCode::RETURN, false)
                        .map_err(|_| "Failed to create Return event".to_string())?;
                    up.set_flags(CGEventFlags::CGEventFlagShift);
                    up.post(CGEventTapLocation::HID);
                }
                DirectTypingStep::Enter => {
                    let down = CGEvent::new_keyboard_event(source.clone(), KeyCode::RETURN, true)
                        .map_err(|_| "Failed to create Return event".to_string())?;
                    down.post(CGEventTapLocation::HID);
                    let up = CGEvent::new_keyboard_event(source.clone(), KeyCode::RETURN, false)
                        .map_err(|_| "Failed to create Return event".to_string())?;
                    up.post(CGEventTapLocation::HID);
                }
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::ActiveAppInfo;
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_int, c_uchar, c_ulong};
    use std::ptr;
    use x11_dl::keysym;
    use x11_dl::xlib;
    use x11_dl::xtest;

    pub fn clipboard_sequence_number() -> Option<u32> {
        None
    }

    pub fn foreground_blocks_input() -> bool {
        false
    }

    pub fn detect_foreground_app() -> Option<ActiveAppInfo> {
        if std::env::var_os("DISPLAY")
            .map(|v| v.is_empty())
            .unwrap_or(true)
        {
            return None;
        }
        let xlib = xlib::Xlib::open().ok()?;
        unsafe {
            let display = (xlib.XOpenDisplay)(ptr::null());
            if display.is_null() {
                return None;
            }
            let root = (xlib.XDefaultRootWindow)(display);
            let active_atom_name = CString::new("_NET_ACTIVE_WINDOW").ok()?;
            let active_atom = (xlib.XInternAtom)(display, active_atom_name.as_ptr(), 1);
            if active_atom == 0 {
                (xlib.XCloseDisplay)(display);
                return None;
            }

            let mut actual_type: c_ulong = 0;
            let mut actual_format: c_int = 0;
            let mut nitems: c_ulong = 0;
            let mut bytes_after: c_ulong = 0;
            let mut prop: *mut c_uchar = ptr::null_mut();

            let status = (xlib.XGetWindowProperty)(
                display,
                root,
                active_atom,
                0,
                1,
                0,
                xlib::XA_WINDOW,
                &mut actual_type,
                &mut actual_format,
                &mut nitems,
                &mut bytes_after,
                &mut prop,
            );
            if status != 0 || prop.is_null() || nitems == 0 {
                if !prop.is_null() {
                    (xlib.XFree)(prop.cast());
                }
                (xlib.XCloseDisplay)(display);
                return None;
            }

            let active_win = *(prop as *const c_ulong);
            (xlib.XFree)(prop.cast());
            if active_win == 0 {
                (xlib.XCloseDisplay)(display);
                return None;
            }

            // Read WM_CLASS (instance\0class\0)
            let wm_class_atom = (xlib.XInternAtom)(
                display,
                CString::new("WM_CLASS").unwrap().as_ptr(),
                1,
            );
            let mut process_name = String::new();
            if wm_class_atom != 0 {
                let mut t: c_ulong = 0;
                let mut fmt: c_int = 0;
                let mut items: c_ulong = 0;
                let mut after: c_ulong = 0;
                let mut data: *mut c_uchar = ptr::null_mut();
                if (xlib.XGetWindowProperty)(
                    display,
                    active_win,
                    wm_class_atom,
                    0,
                    256,
                    0,
                    xlib::XA_STRING,
                    &mut t,
                    &mut fmt,
                    &mut items,
                    &mut after,
                    &mut data,
                ) == 0
                    && !data.is_null()
                    && items > 0
                {
                    let bytes = std::slice::from_raw_parts(data, items as usize);
                    let parts: Vec<String> = bytes
                        .split(|&b| b == 0)
                        .filter(|s| !s.is_empty())
                        .map(|s| String::from_utf8_lossy(s).to_string())
                        .collect();
                    process_name = parts.join(" ");
                    (xlib.XFree)(data.cast());
                }
            }

            // Read _NET_WM_NAME or fallback to XFetchName
            let mut window_title = read_utf8_property(&xlib, display, active_win, "_NET_WM_NAME")
                .unwrap_or_default();
            if window_title.is_empty() {
                let mut name_ptr: *mut c_char = ptr::null_mut();
                if (xlib.XFetchName)(display, active_win, &mut name_ptr) != 0 && !name_ptr.is_null()
                {
                    window_title = CStr::from_ptr(name_ptr).to_string_lossy().to_string();
                    (xlib.XFree)(name_ptr.cast());
                }
            }

            (xlib.XCloseDisplay)(display);

            let display_name = if !window_title.trim().is_empty() && !process_name.is_empty() {
                format!("{process_name} — {window_title}")
            } else if !process_name.is_empty() {
                process_name.clone()
            } else {
                window_title.clone()
            };

            if display_name.trim().is_empty() {
                return None;
            }

            Some(ActiveAppInfo {
                process_name,
                window_title,
                display_name,
                exe_path: None,
                hwnd: None,
                icon_hwnd: None,
            })
        }
    }

    unsafe fn read_utf8_property(
        xlib: &xlib::Xlib,
        display: *mut xlib::Display,
        win: c_ulong,
        atom_name: &str,
    ) -> Option<String> {
        let atom = (xlib.XInternAtom)(display, CString::new(atom_name).ok()?.as_ptr(), 1);
        let utf8 = (xlib.XInternAtom)(display, CString::new("UTF8_STRING").ok()?.as_ptr(), 1);
        if atom == 0 || utf8 == 0 {
            return None;
        }
        let mut t: c_ulong = 0;
        let mut fmt: c_int = 0;
        let mut items: c_ulong = 0;
        let mut after: c_ulong = 0;
        let mut data: *mut c_uchar = ptr::null_mut();
        let rc = (xlib.XGetWindowProperty)(
            display,
            win,
            atom,
            0,
            512,
            0,
            utf8,
            &mut t,
            &mut fmt,
            &mut items,
            &mut after,
            &mut data,
        );
        if rc != 0 || data.is_null() || items == 0 {
            if !data.is_null() {
                (xlib.XFree)(data.cast());
            }
            return None;
        }
        let bytes = std::slice::from_raw_parts(data, items as usize);
        let out = String::from_utf8_lossy(bytes).to_string();
        (xlib.XFree)(data.cast());
        Some(out)
    }

    const MOD_KEYSYMS: &[c_ulong] = &[
        keysym::XK_Control_L as c_ulong,
        keysym::XK_Control_R as c_ulong,
        keysym::XK_Alt_L as c_ulong,
        keysym::XK_Alt_R as c_ulong,
        keysym::XK_Shift_L as c_ulong,
        keysym::XK_Shift_R as c_ulong,
        keysym::XK_Super_L as c_ulong,
        keysym::XK_Super_R as c_ulong,
    ];

    pub fn any_modifier_pressed() -> bool {
        let Ok(xlib) = xlib::Xlib::open() else {
            return false;
        };
        unsafe {
            let display = (xlib.XOpenDisplay)(ptr::null());
            if display.is_null() {
                return false;
            }
            let mut keymap = [0 as c_char; 32];
            (xlib.XQueryKeymap)(display, keymap.as_mut_ptr());
            let mut pressed = false;
            for &sym in MOD_KEYSYMS {
                let code = (xlib.XKeysymToKeycode)(display, sym);
                if code != 0 {
                    let byte = keymap[(code / 8) as usize] as u8;
                    if (byte & (1 << (code % 8))) != 0 {
                        pressed = true;
                        break;
                    }
                }
            }
            (xlib.XCloseDisplay)(display);
            pressed
        }
    }

    pub fn release_stuck_modifiers() {
        let Ok(xlib) = xlib::Xlib::open() else {
            return;
        };
        let Ok(xtest) = xtest::Xf86vmode::open() else {
            return;
        };
        unsafe {
            let display = (xlib.XOpenDisplay)(ptr::null());
            if display.is_null() {
                return;
            }
            let mut keymap = [0 as c_char; 32];
            (xlib.XQueryKeymap)(display, keymap.as_mut_ptr());
            for &sym in MOD_KEYSYMS {
                let code = (xlib.XKeysymToKeycode)(display, sym);
                if code != 0 {
                    let byte = keymap[(code / 8) as usize] as u8;
                    if (byte & (1 << (code % 8))) != 0 {
                        (xtest.XTestFakeKeyEvent)(display, code as u32, 0, 0);
                    }
                }
            }
            (xlib.XFlush)(display);
            (xlib.XCloseDisplay)(display);
        }
    }

    pub fn send_paste_chord(use_shift_paste: bool) -> Result<(), String> {
        if std::env::var_os("DISPLAY")
            .map(|v| v.is_empty())
            .unwrap_or(true)
        {
            return Err("No X11 DISPLAY available".to_string());
        }
        let xlib = xlib::Xlib::open().map_err(|e| format!("libX11 unavailable: {e}"))?;
        let xtest = xtest::Xf86vmode::open().map_err(|e| format!("libXtst unavailable: {e}"))?;

        unsafe {
            let display = (xlib.XOpenDisplay)(ptr::null());
            if display.is_null() {
                return Err("Unable to open X11 display".to_string());
            }

            let mut dummy = 0;
            if (xtest.XTestQueryExtension)(display, &mut dummy, &mut dummy, &mut dummy, &mut dummy)
                == 0
            {
                (xlib.XCloseDisplay)(display);
                return Err("XTest extension not available on X11 server".to_string());
            }

            let ctrl = (xlib.XKeysymToKeycode)(display, keysym::XK_Control_L as c_ulong);
            let shift = (xlib.XKeysymToKeycode)(display, keysym::XK_Shift_L as c_ulong);
            let key_v = (xlib.XKeysymToKeycode)(display, keysym::XK_v as c_ulong);
            if ctrl == 0 || key_v == 0 {
                (xlib.XCloseDisplay)(display);
                return Err("Failed to map Ctrl+V X11 keycodes".to_string());
            }

            (xtest.XTestFakeKeyEvent)(display, ctrl as u32, 1, 0);
            if use_shift_paste && shift != 0 {
                (xtest.XTestFakeKeyEvent)(display, shift as u32, 1, 0);
            }
            (xtest.XTestFakeKeyEvent)(display, key_v as u32, 1, 0);
            (xtest.XTestFakeKeyEvent)(display, key_v as u32, 0, 0);
            if use_shift_paste && shift != 0 {
                (xtest.XTestFakeKeyEvent)(display, shift as u32, 0, 0);
            }
            (xtest.XTestFakeKeyEvent)(display, ctrl as u32, 0, 0);

            (xlib.XFlush)(display);
            (xlib.XSync)(display, 0);
            (xlib.XCloseDisplay)(display);
        }
        Ok(())
    }

    pub fn send_direct_unicode(text: &str, shift_enter_newlines: bool) -> Result<(), String> {
        // X11 XTest cannot directly emit arbitrary Unicode codepoints (e.g. Bangla script)
        // reliably without XIM/layout remapping; only type pure printable ASCII directly if requested.
        if !text
            .chars()
            .all(|c| c == '\n' || c == '\r' || c.is_ascii_graphic() || c == ' ')
        {
            return Err("Non-ASCII Unicode requires clipboard paste on Linux X11".to_string());
        }
        if std::env::var_os("DISPLAY")
            .map(|v| v.is_empty())
            .unwrap_or(true)
        {
            return Err("No X11 DISPLAY available".to_string());
        }
        let xlib = xlib::Xlib::open().map_err(|e| format!("libX11 unavailable: {e}"))?;
        let xtest = xtest::Xf86vmode::open().map_err(|e| format!("libXtst unavailable: {e}"))?;
        let steps = super::build_direct_typing_steps(text, shift_enter_newlines);

        unsafe {
            let display = (xlib.XOpenDisplay)(ptr::null());
            if display.is_null() {
                return Err("Unable to open X11 display".to_string());
            }
            let shift = (xlib.XKeysymToKeycode)(display, keysym::XK_Shift_L as c_ulong);
            let ret = (xlib.XKeysymToKeycode)(display, keysym::XK_Return as c_ulong);

            for step in steps {
                match step {
                    super::DirectTypingStep::Text(seg) => {
                        for ch in seg.chars() {
                            let sym = ch as c_ulong;
                            let code = (xlib.XKeysymToKeycode)(display, sym);
                            if code == 0 {
                                (xlib.XCloseDisplay)(display);
                                return Err(format!("Unmapped ASCII char '{ch}' on X11"));
                            }
                            let need_shift = ch.is_ascii_uppercase();
                            if need_shift && shift != 0 {
                                (xtest.XTestFakeKeyEvent)(display, shift as u32, 1, 0);
                            }
                            (xtest.XTestFakeKeyEvent)(display, code as u32, 1, 0);
                            (xtest.XTestFakeKeyEvent)(display, code as u32, 0, 0);
                            if need_shift && shift != 0 {
                                (xtest.XTestFakeKeyEvent)(display, shift as u32, 0, 0);
                            }
                        }
                    }
                    super::DirectTypingStep::ShiftEnter => {
                        if shift != 0 && ret != 0 {
                            (xtest.XTestFakeKeyEvent)(display, shift as u32, 1, 0);
                            (xtest.XTestFakeKeyEvent)(display, ret as u32, 1, 0);
                            (xtest.XTestFakeKeyEvent)(display, ret as u32, 0, 0);
                            (xtest.XTestFakeKeyEvent)(display, shift as u32, 0, 0);
                        }
                    }
                    super::DirectTypingStep::Enter => {
                        if ret != 0 {
                            (xtest.XTestFakeKeyEvent)(display, ret as u32, 1, 0);
                            (xtest.XTestFakeKeyEvent)(display, ret as u32, 0, 0);
                        }
                    }
                }
            }
            (xlib.XFlush)(display);
            (xlib.XSync)(display, 0);
            (xlib.XCloseDisplay)(display);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_whatsapp_instagram_claude_and_terminal_profiles() {
        let cfg = AppConfig::default();

        let wa = select_paste_profile(&cfg, "WhatsApp.exe", "Chat with Ammu");
        assert_eq!(wa.id, "whatsapp");
        assert_eq!(wa.strategy, PasteStrategy::ClipboardPaste);
        assert_eq!(wa.pre_paste_delay_ms, 60);
        assert_eq!(wa.restore_delay_ms, 580);
        assert!(wa.shift_enter_newlines);
        assert!(!wa.use_shift_paste);

        let wa_web = select_paste_profile(&cfg, "chrome.exe", "WhatsApp — Google Chrome");
        assert_eq!(wa_web.id, "whatsapp");
        assert_eq!(wa_web.restore_delay_ms, 580);

        let ig = select_paste_profile(&cfg, "Safari", "Instagram Direct");
        assert_eq!(ig.id, "instagram");
        assert_eq!(ig.strategy, PasteStrategy::ClipboardPaste);
        assert_eq!(ig.pre_paste_delay_ms, 45);
        assert_eq!(ig.restore_delay_ms, 460);

        let claude = select_paste_profile(&cfg, "Claude.exe", "Claude");
        assert_eq!(claude.id, "claude");
        assert_eq!(claude.strategy, PasteStrategy::ClipboardPaste);

        // Terminal in a directory named "whatsapp" must STILL match terminals via process_name first
        let term = select_paste_profile(&cfg, "WindowsTerminal.exe", "pwsh ~/whatsapp");
        assert_eq!(term.id, "terminals");
        assert!(term.use_shift_paste);
        assert!(!term.shift_enter_newlines);

        let linux_term = select_paste_profile(&cfg, "gnome-terminal-server", "bash");
        assert_eq!(linux_term.id, "terminals");
        assert!(linux_term.use_shift_paste);

        let vscode = select_paste_profile(&cfg, "Code.exe", "main.rs - Visual Studio Code");
        assert_eq!(vscode.id, "vscode");
        assert!(!vscode.use_shift_paste);

        let video = select_paste_profile(&cfg, "Adobe Premiere Pro.exe", "Airport terminal.prproj");
        assert_eq!(video.id, "default");
        assert!(!video.use_shift_paste);
        assert!(select_paste_profile(&cfg, "", "Terminal").use_shift_paste, "only the title is known");
    }

    #[test]
    fn direct_typing_handles_shift_enter_and_regular_newlines() {
        let steps_shift = build_direct_typing_steps("Hello\r\nWorld\n\n!", true);
        assert_eq!(
            steps_shift,
            vec![
                DirectTypingStep::Text("Hello".into()),
                DirectTypingStep::ShiftEnter,
                DirectTypingStep::Text("World".into()),
                DirectTypingStep::ShiftEnter,
                DirectTypingStep::ShiftEnter,
                DirectTypingStep::Text("!".into()),
            ]
        );

        let steps_enter = build_direct_typing_steps("Line 1\nLine 2", false);
        assert_eq!(
            steps_enter,
            vec![
                DirectTypingStep::Text("Line 1".into()),
                DirectTypingStep::Enter,
                DirectTypingStep::Text("Line 2".into()),
            ]
        );
    }

    #[test]
    fn compute_live_diff_handles_unicode_and_bangla_cleanly() {
        assert_eq!(compute_live_diff("hello", "hello world"), (0, " world"));
        assert_eq!(compute_live_diff("hello", "hello"), (0, ""));
        assert_eq!(compute_live_diff("hello wrld", "hello world"), (3, "orld"));
        assert_eq!(compute_live_diff("আম", "আমি বাংলা লিখছি"), (0, "ি বাংলা লিখছি"));
        assert_eq!(compute_live_diff("আমি কথা বলি", "আমি কথা বলছি"), (1, "ছি"));
    }

    #[test]
    fn text_is_not_pasted_into_a_window_opened_meanwhile() {
        assert!(is_expected_window(Some(7), &[7, 9]));
        assert!(is_expected_window(Some(9), &[7, 9]));
        assert!(!is_expected_window(Some(8), &[7, 9]));
        assert!(is_expected_window(Some(8), &[]), "nothing known to compare with");
        assert!(!is_expected_window(None, &[7]), "nothing is in front to paste into");
        assert!(is_expected_window(None, &[]));
    }

    #[cfg(windows)]
    #[test]
    fn right_hand_modifiers_are_released_as_extended_keys() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
        let flags = |vk| unsafe { platform::vk_input(vk, KEYEVENTF_KEYUP).Anonymous.ki.dwFlags };
        assert_ne!(flags(VK_RCONTROL) & KEYEVENTF_EXTENDEDKEY, 0);
        assert_ne!(flags(VK_RMENU) & KEYEVENTF_EXTENDEDKEY, 0);
        assert_eq!(flags(VK_LCONTROL) & KEYEVENTF_EXTENDEDKEY, 0);
        assert_eq!(flags(VK_V), KEYEVENTF_KEYUP);
    }

    fn pending(prior: &str, written: &str) -> PendingRestore {
        PendingRestore {
            id: 1,
            prior: Some(ClipboardSnapshot::Text(prior.into())),
            written: written.into(),
            seq: Some(10),
        }
    }

    #[test]
    fn second_dictation_keeps_the_users_clipboard_not_the_first_transcript() {
        let text = |s: &str| Some(ClipboardSnapshot::Text(s.into()));
        let prior = prior_for_next_paste(
            Some(pending("my notes", "first transcript")),
            Some(10),
            Some("first transcript"),
            || text("first transcript"),
        );
        assert_eq!(prior, text("my notes"));

        // The user copied something between the two dictations.
        let prior = prior_for_next_paste(
            Some(pending("my notes", "first transcript")),
            Some(11),
            Some("new copy"),
            || text("new copy"),
        );
        assert_eq!(prior, text("new copy"));
    }

    #[test]
    fn restore_is_skipped_when_anything_else_wrote_to_the_clipboard() {
        let p = pending("my notes", "transcript");
        assert!(p.is_untouched(Some(10), Some("transcript")));
        assert!(!p.is_untouched(Some(12), Some("transcript")));
        assert!(!p.is_untouched(Some(10), Some("other")));
        assert!(!p.is_untouched(Some(10), None));
        assert!(p.is_untouched(None, Some("transcript")), "no sequence numbers on macOS or Linux");
    }

    #[test]
    fn own_overlay_is_never_the_paste_target() {
        let mut app = ActiveAppInfo {
            process_name: "Justsay.exe".into(),
            window_title: "Justsay HUD".into(),
            display_name: String::new(),
            exe_path: None,
            hwnd: None,
            icon_hwnd: None,
        };
        assert!(is_self_overlay_app(&app));
        app.window_title = "Notes".into();
        assert!(!is_self_overlay_app(&app));
    }
}
