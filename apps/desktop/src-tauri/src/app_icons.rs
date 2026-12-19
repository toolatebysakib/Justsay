use crate::injector::ActiveAppInfo;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAX_CACHED_ICONS: usize = 128;
const MAX_ICON_FILE_BYTES: u64 = 64 * 1024;

pub fn icons_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("app_icons")
}

pub fn sanitize_icon_stem(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else if ch == '.' || ch == ' ' {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "app".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub fn process_icon_key(process_name: &str) -> Option<String> {
    let clean = process_name.trim();
    if clean.is_empty() {
        return None;
    }
    let stem = clean.strip_suffix(".exe").or_else(|| clean.strip_suffix(".EXE")).unwrap_or(clean);
    Some(format!("proc_{}", sanitize_icon_stem(stem)))
}

pub fn icon_key_for_app(app: &ActiveAppInfo) -> String {
    let base = sanitize_icon_stem(
        app.process_name
            .strip_suffix(".exe")
            .or_else(|| app.process_name.strip_suffix(".EXE"))
            .unwrap_or(&app.process_name),
    );
    if let Some(ref path) = app.exe_path {
        let mut hash: u64 = 0xcbf29ce484222325;
        for b in path.to_ascii_lowercase().bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("{base}_{:08x}", (hash & 0xffff_ffff) as u32)
    } else {
        format!("proc_{base}")
    }
}

pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || rgba.len() != (width as usize * height as usize * 4) {
        return Err("Invalid RGBA buffer dimensions".to_string());
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("PNG header error: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("PNG encode error: {e}"))?;
    }
    Ok(out)
}

pub fn cache_icon_for_app(data_dir: &Path, app: &ActiveAppInfo) -> Option<String> {
    let key = icon_key_for_app(app);
    let dir = icons_dir(data_dir);
    let primary_path = dir.join(format!("{key}.png"));
    if primary_path.exists() {
        return Some(key);
    }

    #[cfg(windows)]
    {
        let png_bytes = windows_extract::extract_app_icon_png(app)?;
        if std::fs::create_dir_all(&dir).is_err() {
            return None;
        }
        if std::fs::write(&primary_path, &png_bytes).is_err() {
            return None;
        }
        if let Some(proc_key) = process_icon_key(&app.process_name) {
            let proc_path = dir.join(format!("{proc_key}.png"));
            if !proc_path.exists() {
                let _ = std::fs::write(&proc_path, &png_bytes);
            }
        }
        return Some(key);
    }

    #[cfg(not(windows))]
    {
        let _ = (data_dir, app);
        None
    }
}

pub fn load_cached_icons_map(data_dir: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let dir = icons_dir(data_dir);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return map;
    };

    for entry in entries.flatten() {
        if map.len() >= MAX_CACHED_ICONS {
            break;
        }
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("png") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ICON_FILE_BYTES {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Ok(bytes) = std::fs::read(&path) {
            map.insert(
                stem.to_string(),
                format!("data:image/png;base64,{}", BASE64.encode(bytes)),
            );
        }
    }
    map
}

#[cfg(windows)]
mod windows_extract {
    use super::encode_rgba_png;
    use crate::injector::ActiveAppInfo;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
    };
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, GCLP_HICON, GCLP_HICONSM,
        HICON, ICONINFO, ICON_BIG, ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
    };

    pub fn extract_app_icon_png(app: &ActiveAppInfo) -> Option<Vec<u8>> {
        // Priority 1..3: window-owned HICON (must NOT call DestroyIcon on these)
        // Check top-level hwnd first (ApplicationFrameHost holds UWP titlebar icons), then child icon_hwnd
        for candidate in [app.hwnd, app.icon_hwnd] {
            if let Some(raw_hwnd) = candidate {
                let hwnd = raw_hwnd as HWND;
                if !hwnd.is_null() {
                    if let Some(hicon) = get_window_hicon(hwnd) {
                        if let Some(png) = hicon_to_png(hicon) {
                            return Some(png);
                        }
                    }
                }
            }
        }

        // Priority 4: shell icon from exe path (caller owns HICON -> MUST call DestroyIcon)
        if let Some(ref exe_path) = app.exe_path {
            if !exe_path.trim().is_empty() {
                let wide: Vec<u16> = OsStr::new(exe_path)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let mut shfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
                let ok = unsafe {
                    SHGetFileInfoW(
                        wide.as_ptr(),
                        0,
                        &mut shfi,
                        std::mem::size_of::<SHFILEINFOW>() as u32,
                        SHGFI_ICON | SHGFI_LARGEICON,
                    )
                };
                if ok != 0 && !shfi.hIcon.is_null() {
                    let result = hicon_to_png(shfi.hIcon);
                    unsafe {
                        DestroyIcon(shfi.hIcon);
                    }
                    if result.is_some() {
                        return result;
                    }
                }
            }
        }

        None
    }

    fn get_window_hicon(hwnd: HWND) -> Option<HICON> {
        unsafe {
            for icon_kind in [ICON_BIG, ICON_SMALL2] {
                let mut res: usize = 0;
                let sent = SendMessageTimeoutW(
                    hwnd,
                    WM_GETICON,
                    icon_kind as usize,
                    0,
                    SMTO_ABORTIFHUNG,
                    120,
                    &mut res,
                );
                if sent != 0 && res != 0 {
                    return Some(res as HICON);
                }
            }

            #[cfg(any(target_arch = "aarch64", target_arch = "arm64ec", target_arch = "x86_64"))]
            {
                let h1 = GetClassLongPtrW(hwnd, GCLP_HICON);
                if h1 != 0 {
                    return Some(h1 as HICON);
                }
                let h2 = GetClassLongPtrW(hwnd, GCLP_HICONSM);
                if h2 != 0 {
                    return Some(h2 as HICON);
                }
            }
        }
        None
    }

    fn hicon_to_png(hicon: HICON) -> Option<Vec<u8>> {
        unsafe {
            let mut info: ICONINFO = std::mem::zeroed();
            if GetIconInfo(hicon, &mut info) == 0 {
                return None;
            }
            let hbm_color: HBITMAP = info.hbmColor;
            let hbm_mask: HBITMAP = info.hbmMask;

            let result = (|| -> Option<Vec<u8>> {
                let target_bm = if !hbm_color.is_null() { hbm_color } else { hbm_mask };
                if target_bm.is_null() {
                    return None;
                }

                let mut bm: BITMAP = std::mem::zeroed();
                if GetObjectW(
                    target_bm as HGDIOBJ,
                    std::mem::size_of::<BITMAP>() as i32,
                    &mut bm as *mut BITMAP as *mut core::ffi::c_void,
                ) == 0
                {
                    return None;
                }

                let width = bm.bmWidth.clamp(1, 256) as u32;
                let raw_h = bm.bmHeight.abs();
                let height = if hbm_color.is_null() {
                    (raw_h / 2).clamp(1, 256) as u32
                } else {
                    raw_h.clamp(1, 256) as u32
                };

                let hdc = CreateCompatibleDC(std::ptr::null_mut());
                if hdc.is_null() {
                    return None;
                }

                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = width as i32;
                bmi.bmiHeader.biHeight = -(height as i32); // top-down DIB
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;

                let mut bgra = vec![0u8; width as usize * height as usize * 4];
                let got = if !hbm_color.is_null() {
                    GetDIBits(
                        hdc,
                        hbm_color,
                        0,
                        height,
                        bgra.as_mut_ptr() as *mut core::ffi::c_void,
                        &mut bmi,
                        DIB_RGB_COLORS,
                    )
                } else {
                    GetDIBits(
                        hdc,
                        hbm_mask,
                        0,
                        height,
                        bgra.as_mut_ptr() as *mut core::ffi::c_void,
                        &mut bmi,
                        DIB_RGB_COLORS,
                    )
                };

                let all_alpha_zero = bgra.chunks_exact(4).all(|px| px[3] == 0);
                if all_alpha_zero && !hbm_mask.is_null() && !hbm_color.is_null() {
                    let mut mask_bgra = vec![0u8; width as usize * height as usize * 4];
                    let got_mask = GetDIBits(
                        hdc,
                        hbm_mask,
                        0,
                        height,
                        mask_bgra.as_mut_ptr() as *mut core::ffi::c_void,
                        &mut bmi,
                        DIB_RGB_COLORS,
                    );
                    if got_mask > 0 {
                        for (px, mpx) in bgra.chunks_exact_mut(4).zip(mask_bgra.chunks_exact(4)) {
                            // Mask white (non-zero) = transparent, mask black (0) = opaque
                            px[3] = if mpx[0] > 127 { 0 } else { 255 };
                        }
                    } else {
                        for px in bgra.chunks_exact_mut(4) {
                            px[3] = 255;
                        }
                    }
                }

                DeleteDC(hdc);

                if got == 0 {
                    return None;
                }

                // Convert BGRA -> RGBA in place
                for px in bgra.chunks_exact_mut(4) {
                    px.swap(0, 2);
                }

                encode_rgba_png(width, height, &bgra).ok()
            })();

            if !hbm_color.is_null() {
                DeleteObject(hbm_color as HGDIOBJ);
            }
            if !hbm_mask.is_null() {
                DeleteObject(hbm_mask as HGDIOBJ);
            }

            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_icon_keys_deterministically() {
        assert_eq!(sanitize_icon_stem("WhatsApp.Root.exe"), "whatsapp_root_exe");
        assert_eq!(process_icon_key("WhatsApp.exe").as_deref(), Some("proc_whatsapp"));
        let app = ActiveAppInfo {
            process_name: "Code.exe".into(),
            window_title: "main.rs".into(),
            display_name: "Code.exe — main.rs".into(),
            exe_path: Some(r"C:\Program Files\VS Code\Code.exe".into()),
            hwnd: None,
            icon_hwnd: None,
        };
        let k1 = icon_key_for_app(&app);
        let k2 = icon_key_for_app(&app);
        assert_eq!(k1, k2);
        assert!(k1.starts_with("code_"));
    }

    #[test]
    fn encodes_valid_rgba_png_header() {
        let rgba = [255u8, 80, 40, 255, 16, 185, 129, 255, 56, 189, 248, 255, 255, 255, 255, 0];
        let bytes = encode_rgba_png(2, 2, &rgba).unwrap();
        assert_eq!(&bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert!(bytes.len() > 24);
    }
}
