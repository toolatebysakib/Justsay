use kotha_core::PillPosition;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow};

const DEFAULT_OVERLAY_WIDTH_LOGICAL: f64 = 280.0;
const DEFAULT_OVERLAY_HEIGHT_LOGICAL: f64 = 68.0;
const TOP_MARGIN_LOGICAL: f64 = 4.0;
const EDGE_MARGIN_LOGICAL: f64 = 14.0;

#[derive(Debug, Clone, Copy)]
pub struct LogicalHitRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

static OVERLAY_HIT_RECT: OnceLock<Mutex<Option<LogicalHitRect>>> = OnceLock::new();

fn hit_rect_store() -> &'static Mutex<Option<LogicalHitRect>> {
    OVERLAY_HIT_RECT.get_or_init(|| Mutex::new(None))
}

pub fn update_overlay_hit_rect(rect: LogicalHitRect) {
    if let Ok(mut guard) = hit_rect_store().lock() {
        *guard = if rect.width > 1.0 && rect.height > 1.0 {
            Some(rect)
        } else {
            None
        };
    }
}

/// Strict capsule hit-test with rounded semicircle endcaps and zero outer margin.
/// Ensures surrounding transparent window pixels never capture clicks or drags.
pub fn is_point_in_capsule(
    px: f64,
    py: f64,
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
) -> bool {
    let w = right - left;
    let h = bottom - top;
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    if px < left || px > right || py < top || py > bottom {
        return false;
    }

    let r = (h * 0.5).min(w * 0.5);
    let cy = top + h * 0.5;
    let dy = py - cy;

    if px < left + r {
        let dx = (left + r) - px;
        return dx * dx + dy * dy <= r * r;
    }
    if px > right - r {
        let dx = px - (right - r);
        return dx * dx + dy * dy <= r * r;
    }
    true
}

#[cfg(windows)]
unsafe fn get_window_long_compat(
    raw_hwnd: windows_sys::Win32::Foundation::HWND,
    index: windows_sys::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX,
) -> isize {
    #[cfg(any(target_arch = "aarch64", target_arch = "arm64ec", target_arch = "x86_64"))]
    {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(raw_hwnd, index)
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "arm64ec", target_arch = "x86_64")))]
    {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongW(raw_hwnd, index) as isize
    }
}

#[cfg(windows)]
unsafe fn set_window_long_compat(
    raw_hwnd: windows_sys::Win32::Foundation::HWND,
    index: windows_sys::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX,
    value: isize,
) {
    #[cfg(any(target_arch = "aarch64", target_arch = "arm64ec", target_arch = "x86_64"))]
    {
        windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(raw_hwnd, index, value);
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "arm64ec", target_arch = "x86_64")))]
    {
        windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongW(raw_hwnd, index, value as i32);
    }
}

/// Toggle WS_EX_TRANSPARENT | WS_EX_LAYERED directly on Windows WITHOUT going through
/// tao's `set_ignore_cursor_events`, which calls `ShowWindow(SW_HIDE)` whenever the
/// window was shown via Win32 `ShowWindow(SW_SHOWNOACTIVATE)` bypassing tao's VISIBLE flag.
#[cfg(windows)]
fn set_windows_click_through(
    raw_hwnd: windows_sys::Win32::Foundation::HWND,
    click_through: bool,
) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT,
    };
    unsafe {
        let base_flags = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize;
        let click_flags = (WS_EX_TRANSPARENT | WS_EX_LAYERED) as isize;
        let current = get_window_long_compat(raw_hwnd, GWL_EXSTYLE);
        let desired = if click_through {
            current | base_flags | click_flags
        } else {
            (current | base_flags) & !click_flags
        };
        if desired != current {
            set_window_long_compat(raw_hwnd, GWL_EXSTYLE, desired);
        }
    }
}

#[cfg(windows)]
static HITTEST_STARTED: OnceLock<()> = OnceLock::new();

#[cfg(windows)]
fn ensure_windows_capsule_hittest(app: &AppHandle) {
    if HITTEST_STARTED.get().is_some() {
        return;
    }
    let _ = HITTEST_STARTED.set(());
    let app_handle = app.clone();

    std::thread::Builder::new()
        .name("kotha-overlay-hittest".into())
        .spawn(move || {
            use windows_sys::Win32::Foundation::{POINT, RECT};
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                GetAsyncKeyState, VK_LBUTTON,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetCursorPos, GetWindowRect, IsWindowVisible,
            };

            let mut last_interactive: Option<bool> = None;

            loop {
                let Some(win) = app_handle.get_webview_window("overlay") else {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    continue;
                };

                let Ok(hwnd) = win.hwnd() else {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    continue;
                };
                let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;

                let is_visible = unsafe { IsWindowVisible(raw_hwnd) != 0 };
                if !is_visible {
                    if last_interactive != Some(false) {
                        set_windows_click_through(raw_hwnd, true);
                        last_interactive = Some(false);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(90));
                    continue;
                }

                let mut pt = POINT { x: 0, y: 0 };
                let mut wrect = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let got = unsafe {
                    GetCursorPos(&mut pt) != 0 && GetWindowRect(raw_hwnd, &mut wrect) != 0
                };

                if got {
                    let scale = win.scale_factor().unwrap_or(1.0).max(1.0);
                    let win_w = (wrect.right - wrect.left).max(1) as f64;
                    let win_h = (wrect.bottom - wrect.top).max(1) as f64;

                    let (cap_l, cap_t, cap_r, cap_b) = {
                        let maybe_rect = hit_rect_store().lock().ok().and_then(|g| *g);
                        if let Some(r) = maybe_rect {
                            let l = wrect.left as f64 + r.x * scale;
                            let t = wrect.top as f64 + r.y * scale;
                            (l, t, l + r.width * scale, t + r.height * scale)
                        } else {
                            // Default ultra-compact notch fallback until WebView paints initial rect
                            let cw = (56.0 * scale).min(win_w);
                            let ch = (14.0 * scale).min(win_h);
                            let l = wrect.left as f64 + (win_w - cw) * 0.5;
                            let t = wrect.top as f64 + (win_h - ch) * 0.5;
                            (l, t, l + cw, t + ch)
                        }
                    };

                    // Strict 0px margin on entry; subtle 1.5px hysteresis only while already hovering inside
                    let margin = if last_interactive == Some(true) {
                        1.5 * scale
                    } else {
                        0.0
                    };
                    let mut inside = is_point_in_capsule(
                        pt.x as f64,
                        pt.y as f64,
                        cap_l - margin,
                        cap_t - margin,
                        cap_r + margin,
                        cap_b + margin,
                    );

                    // Do not capture an active text-selection drag started outside the pill
                    let lbutton_down =
                        unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 };
                    if lbutton_down && last_interactive != Some(true) {
                        inside = false;
                    }

                    if last_interactive != Some(inside) {
                        set_windows_click_through(raw_hwnd, !inside);
                        last_interactive = Some(inside);
                    }
                }

                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        })
        .ok();
}

pub fn configure_overlay_window(app: &AppHandle) {
    let Some(win) = app.get_webview_window("overlay") else {
        return;
    };
    apply_non_focusing_flags(&win);
    #[cfg(windows)]
    ensure_windows_capsule_hittest(app);
}

pub fn apply_non_focusing_flags(win: &WebviewWindow) {
    let _ = win.set_always_on_top(true);
    let _ = win.set_skip_taskbar(true);
    let _ = win.set_focusable(false);

    #[cfg(not(windows))]
    {
        let _ = win.set_ignore_cursor_events(true);
    }

    #[cfg(windows)]
    {
        if let Ok(hwnd) = win.hwnd() {
            let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
            // Start click-through via direct Win32 style toggle (never tao set_ignore_cursor_events)
            set_windows_click_through(raw_hwnd, true);
        }
    }
}

/// Select the monitor currently containing the cursor, falling back to the window's monitor or primary monitor.
fn resolve_active_monitor(app: &AppHandle, win: &WebviewWindow) -> Option<Monitor> {
    if let (Ok(cursor), Ok(monitors)) = (app.cursor_position(), win.available_monitors()) {
        for m in monitors {
            let pos = m.position();
            let size = m.size();
            let left = pos.x as f64;
            let top = pos.y as f64;
            let right = left + size.width as f64;
            let bottom = top + size.height as f64;
            if cursor.x >= left && cursor.x < right && cursor.y >= top && cursor.y < bottom {
                return Some(m);
            }
        }
    }
    win.current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten())
}

pub fn compute_overlay_position(
    work_pos: PhysicalPosition<i32>,
    work_size: PhysicalSize<u32>,
    win_size: PhysicalSize<u32>,
    scale_factor: f64,
    position: PillPosition,
) -> PhysicalPosition<i32> {
    let scale = scale_factor.max(1.0);
    let top_margin = (TOP_MARGIN_LOGICAL * scale).round() as i32;
    let margin = (EDGE_MARGIN_LOGICAL * scale).round() as i32;
    let wa_x = work_pos.x;
    let wa_y = work_pos.y;
    let wa_w = work_size.width as i32;
    let wa_h = work_size.height as i32;
    let win_w = win_size.width as i32;
    let win_h = win_size.height as i32;

    let (x, y) = match position {
        PillPosition::BottomCenter => (
            wa_x + ((wa_w - win_w) / 2).max(0),
            wa_y + (wa_h - win_h - margin).max(0),
        ),
        PillPosition::TopCenter => (
            wa_x + ((wa_w - win_w) / 2).max(0),
            wa_y + top_margin,
        ),
        PillPosition::BottomRight => (
            wa_x + (wa_w - win_w - margin).max(0),
            wa_y + (wa_h - win_h - margin).max(0),
        ),
    };

    PhysicalPosition::new(x, y)
}

pub fn position_overlay_window(app: &AppHandle, position: PillPosition) {
    let Some(win) = app.get_webview_window("overlay") else {
        return;
    };
    let Some(monitor) = resolve_active_monitor(app, &win) else {
        return;
    };

    let scale = monitor.scale_factor();
    let work_area = monitor.work_area();
    let win_size = win.outer_size().unwrap_or_else(|_| {
        PhysicalSize::new(
            (DEFAULT_OVERLAY_WIDTH_LOGICAL * scale).round() as u32,
            (DEFAULT_OVERLAY_HEIGHT_LOGICAL * scale).round() as u32,
        )
    });

    let target = compute_overlay_position(
        work_area.position,
        work_area.size,
        win_size,
        scale,
        position,
    );
    let _ = win.set_position(tauri::Position::Physical(target));
}

pub fn show_overlay_without_focus(app: &AppHandle, position: PillPosition) {
    let Some(win) = app.get_webview_window("overlay") else {
        return;
    };
    apply_non_focusing_flags(&win);
    position_overlay_window(app, position);

    #[cfg(windows)]
    {
        ensure_windows_capsule_hittest(app);
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SW_SHOWNOACTIVATE,
        };
        if let Ok(hwnd) = win.hwnd() {
            let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
            unsafe {
                ShowWindow(raw_hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    raw_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            return;
        }
    }

    let _ = win.show();
    let _ = win.set_always_on_top(true);
}

pub fn hide_overlay_window_now(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("overlay") {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
            if let Ok(hwnd) = win.hwnd() {
                let raw_hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
                set_windows_click_through(raw_hwnd, true);
                unsafe {
                    ShowWindow(raw_hwnd, SW_HIDE);
                }
                return;
            }
        }
        #[cfg(not(windows))]
        {
            let _ = win.set_ignore_cursor_events(true);
            let _ = win.hide();
        }
    }
}

pub fn show_and_focus_studio(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("studio") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_positions_correctly_for_all_anchors() {
        let work_pos = PhysicalPosition::new(0, 40);
        let work_size = PhysicalSize::new(1920, 1000);
        let win_size = PhysicalSize::new(280, 68);

        let bc = compute_overlay_position(
            work_pos,
            work_size,
            win_size,
            1.0,
            PillPosition::BottomCenter,
        );
        assert_eq!(bc.x, (1920 - 280) / 2);
        assert_eq!(bc.y, 40 + 1000 - 68 - 14);

        let tc = compute_overlay_position(
            work_pos,
            work_size,
            win_size,
            1.0,
            PillPosition::TopCenter,
        );
        assert_eq!(tc.x, (1920 - 280) / 2);
        assert_eq!(tc.y, 40 + 4);

        let br = compute_overlay_position(
            work_pos,
            work_size,
            win_size,
            2.0,
            PillPosition::BottomRight,
        );
        assert_eq!(br.x, 1920 - 280 - 28);
        assert_eq!(br.y, 40 + 1000 - 68 - 28);
    }

    #[test]
    fn capsule_hit_test_rejects_outside_and_corners() {
        // Capsule spans x=[50..150], y=[10..30], radius r=10
        assert!(is_point_in_capsule(100.0, 20.0, 50.0, 10.0, 150.0, 30.0));
        assert!(is_point_in_capsule(55.0, 20.0, 50.0, 10.0, 150.0, 30.0));
        // Outer bounding corner (51, 11) lies outside circular endcap centered at (60, 20)
        assert!(!is_point_in_capsule(51.0, 11.0, 50.0, 10.0, 150.0, 30.0));
        // 1px outside box must never register
        assert!(!is_point_in_capsule(100.0, 9.0, 50.0, 10.0, 150.0, 30.0));
        assert!(!is_point_in_capsule(49.0, 20.0, 50.0, 10.0, 150.0, 30.0));
    }
}
