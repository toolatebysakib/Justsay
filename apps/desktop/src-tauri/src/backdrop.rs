//! Lets the pill look like real glass: a WebView cannot see the desktop behind it, so this module
//! copies the few pixels behind the pill for the page to refract.
//!
//! The copy covers only the pill's own area. It goes straight to the overlay page and is dropped
//! with the next one: never saved, logged or sent anywhere. Nothing is copied while the pill is
//! hidden, during full-screen programs, or when the user turns the effect off.

use std::sync::Mutex;

/// The area to copy, in physical pixels of the virtual desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// First byte of every answer to the page.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Draw the glass without the desktop behind it.
    Unavailable = 0,
    /// The pill is hidden: ask again later.
    Hidden = 1,
    /// Nothing behind the pill changed since the last copy.
    Unchanged = 2,
    /// Pixels follow: width and height as u16, then RGBA rows.
    Pixels = 3,
}

/// Turns a rectangle of the page (CSS pixels) into desktop pixels inside the window.
pub fn area_in_window(
    window: (i32, i32, i32, i32),
    scale: f64,
    rect: (f64, f64, f64, f64),
) -> Option<Area> {
    let (left, top, right, bottom) = window;
    let (x, y, width, height) = rect;
    if ![x, y, width, height, scale].iter().all(|v| v.is_finite()) || scale <= 0.0 {
        return None;
    }
    let x0 = (left as f64 + x * scale).floor().max(left as f64) as i32;
    let y0 = (top as f64 + y * scale).floor().max(top as f64) as i32;
    let x1 = (left as f64 + (x + width) * scale).ceil().min(right as f64) as i32;
    let y1 = (top as f64 + (y + height) * scale).ceil().min(bottom as f64) as i32;
    (x1 - x0 >= 2 && y1 - y0 >= 2 && x1 - x0 <= 4096 && y1 - y0 <= 4096)
        .then(|| Area { x: x0, y: y0, width: x1 - x0, height: y1 - y0 })
}

/// Remembers a fingerprint of the last copy, so that a still desktop costs almost nothing.
#[derive(Default)]
pub struct LastCopy(Mutex<Option<(Area, u64)>>);

impl LastCopy {
    /// Whether these pixels differ from the last ones. `force` treats them as new.
    pub fn is_new(&self, area: Area, pixels: &[u8], force: bool) -> bool {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        pixels.hash(&mut hasher);
        let print = Some((area, hasher.finish()));
        let Ok(mut last) = self.0.lock() else { return true };
        let new = force || *last != print;
        *last = print;
        new
    }
}

pub fn answer(kind: Answer) -> Vec<u8> {
    vec![kind as u8]
}

pub fn answer_pixels(area: Area, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + rgba.len());
    out.extend_from_slice(&[Answer::Pixels as u8, 0, 0, 0]);
    out.extend_from_slice(&(area.width as u16).to_le_bytes());
    out.extend_from_slice(&(area.height as u16).to_le_bytes());
    out.extend_from_slice(rgba);
    out
}

#[cfg(windows)]
pub mod platform {
    use super::Area;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
        ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowDisplayAffinity, GetWindowRect, IsWindowVisible, SetWindowDisplayAffinity,
        WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    /// Keeps the pill out of the copy, or it would show itself. Needs Windows 10 version 2004.
    /// Other programs cannot record the pill either while this is on.
    pub fn exclude_from_capture(hwnd: HWND, exclude: bool) -> bool {
        let wanted = if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        unsafe {
            let mut current = 0u32;
            if GetWindowDisplayAffinity(hwnd, &mut current) != 0 && current == wanted {
                return true;
            }
            SetWindowDisplayAffinity(hwnd, wanted) != 0
                && GetWindowDisplayAffinity(hwnd, &mut current) != 0
                && current == wanted
        }
    }

    pub fn window_rect(hwnd: HWND) -> Option<(i32, i32, i32, i32)> {
        unsafe {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            (IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut r) != 0)
                .then_some((r.left, r.top, r.right, r.bottom))
        }
    }

    /// A game, a film or a presentation fills the screen: leave the graphics card alone.
    pub fn full_screen_program_is_running() -> bool {
        unsafe {
            let mut state = 0;
            SHQueryUserNotificationState(&mut state) == 0
                && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
        }
    }

    /// Copies `area` of the desktop as opaque RGBA rows from top to bottom.
    pub fn copy_screen(area: Area) -> Option<Vec<u8>> {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let memory = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: area.width,
                biHeight: -area.height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                screen,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            let mut pixels = None;
            if !memory.is_null() && !bitmap.is_null() && !bits.is_null() {
                let previous = SelectObject(memory, bitmap);
                let copied = BitBlt(
                    memory, 0, 0, area.width, area.height, screen, area.x, area.y, SRCCOPY,
                ) != 0;
                GdiFlush();
                if copied {
                    let len = area.width as usize * area.height as usize * 4;
                    let mut rgba = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
                    for px in rgba.chunks_exact_mut(4) {
                        px.swap(0, 2);
                        px[3] = 255;
                    }
                    pixels = Some(rgba);
                }
                SelectObject(memory, previous);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !memory.is_null() {
                DeleteDC(memory);
            }
            ReleaseDC(std::ptr::null_mut(), screen);
            pixels
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_the_area_of_the_pill() {
        let window = (820, 4, 1100, 72);
        assert_eq!(
            area_in_window(window, 1.0, (78.0, 16.0, 124.0, 36.0)),
            Some(Area { x: 898, y: 20, width: 124, height: 36 })
        );
        // A second monitor to the left, at 150 %.
        assert_eq!(
            area_in_window((-1200, -50, -780, 52), 1.5, (10.0, 10.0, 20.0, 20.0)),
            Some(Area { x: -1185, y: -35, width: 30, height: 30 })
        );
        // A request can never reach outside the pill's window.
        assert_eq!(
            area_in_window(window, 1.0, (-500.0, -500.0, 5000.0, 5000.0)),
            Some(Area { x: 820, y: 4, width: 280, height: 68 })
        );
        assert_eq!(area_in_window(window, 1.0, (400.0, 0.0, 10.0, 10.0)), None);
        assert_eq!(area_in_window(window, 1.0, (f64::NAN, 0.0, 10.0, 10.0)), None);
        assert_eq!(area_in_window(window, 0.0, (0.0, 0.0, 10.0, 10.0)), None);
    }

    #[test]
    fn a_still_desktop_is_reported_as_unchanged() {
        let area = Area { x: 0, y: 0, width: 2, height: 2 };
        let last = LastCopy::default();
        assert!(last.is_new(area, &[1; 16], false));
        assert!(!last.is_new(area, &[1; 16], false));
        assert!(last.is_new(area, &[1; 16], true));
        assert!(last.is_new(area, &[2; 16], false));
        assert!(last.is_new(Area { x: 1, ..area }, &[2; 16], false));
    }

    #[test]
    fn pixels_are_sent_with_their_size() {
        let out = answer_pixels(Area { x: 9, y: 9, width: 300, height: 1 }, &[7; 1200]);
        assert_eq!(&out[..8], &[3, 0, 0, 0, 44, 1, 1, 0]);
        assert_eq!(out.len(), 1208);
    }

    /// Opens two small windows for a moment, so it only runs when asked for:
    /// `cargo test -p kotha-desktop --lib shows_what_is_behind -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn shows_what_is_behind_an_excluded_window() {
        use windows_sys::Win32::Graphics::Gdi::*;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        // Like the real app. Otherwise Windows scales the window but not the copy.
        unsafe {
            use windows_sys::Win32::UI::HiDpi::*;
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        unsafe extern "system" fn proc(
            h: windows_sys::Win32::Foundation::HWND,
            m: u32,
            w: usize,
            l: isize,
        ) -> isize {
            DefWindowProcW(h, m, w, l)
        }
        // Colors are 0x00BBGGRR.
        let open = |name: &str, color: u32| unsafe {
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let mut class: WNDCLASSW = std::mem::zeroed();
            class.lpfnWndProc = Some(proc);
            class.hbrBackground = CreateSolidBrush(color);
            class.lpszClassName = name.as_ptr();
            RegisterClassW(&class);
            let none = std::ptr::null_mut();
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                name.as_ptr(),
                name.as_ptr(),
                WS_POPUP,
                30,
                40,
                160,
                60,
                none,
                none,
                none,
                std::ptr::null(),
            );
            // The first ShowWindow of a program can be overruled by whoever started it.
            let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, keep);
            hwnd
        };
        let wait = || unsafe {
            for _ in 0..20 {
                let mut msg = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        let area = Area { x: 60, y: 50, width: 100, height: 30 };
        let middle = |p: &[u8]| [p[15 * 400 + 200], p[15 * 400 + 201], p[15 * 400 + 202]];

        let behind = open("justsay-test-behind", 0x0000_00FF);
        wait();
        let pill = open("justsay-test-pill", 0x00FF_0000);
        wait();
        let covered = middle(&platform::copy_screen(area).unwrap());
        let excluded = platform::exclude_from_capture(pill, true);
        wait();
        let seen = middle(&platform::copy_screen(area).unwrap());
        // The same style changes that make the pill click-through.
        unsafe {
            let style = GetWindowLongPtrW(pill, GWL_EXSTYLE);
            SetWindowLongPtrW(pill, GWL_EXSTYLE, style | (WS_EX_TRANSPARENT | WS_EX_LAYERED) as isize);
        }
        let still_excluded = platform::exclude_from_capture(pill, true);
        wait();
        let seen_layered = middle(&platform::copy_screen(area).unwrap());
        let mut times: Vec<f64> = (0..60)
            .map(|_| {
                let t = std::time::Instant::now();
                platform::copy_screen(area).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(5));
                t.elapsed().as_secs_f64() * 1000.0 - 5.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("covered {covered:?} excluded {excluded} seen {seen:?} layered {still_excluded} {seen_layered:?}");
        println!("copy: median {:.2} ms, 95 % {:.2} ms", times[30], times[57]);
        println!("full screen program: {}", platform::full_screen_program_is_running());
        unsafe {
            DestroyWindow(pill);
            DestroyWindow(behind);
        }
        assert_eq!(covered, [0, 0, 255]);
        assert!(excluded && still_excluded);
        assert_eq!(seen, [255, 0, 0]);
        assert_eq!(seen_layered, [255, 0, 0]);
    }
}
