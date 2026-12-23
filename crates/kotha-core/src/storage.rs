//! Crash-safe file helpers for the small JSON files Justsay keeps on disk.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::error::Result;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `data` to a temporary file next to `path`, then renames it into place.
/// A crash or power cut leaves either the old file or the new one, never half of one.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(tmp_name);

    let written = (|| -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }

    // Antivirus scanners on Windows can hold the target open for a moment.
    let mut attempt = 0;
    loop {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(_) if attempt < 5 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(20 * attempt));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e.into());
            }
        }
    }
}

/// Reads a small text file. Bytes that are not valid text become replacement characters, so a
/// damaged file fails later as bad JSON and is set aside, instead of stopping the app from starting.
/// Antivirus and backup tools can lock a file for a moment, so a failure is retried.
pub fn read_text(path: &Path) -> Result<String> {
    let mut attempt = 0;
    loop {
        match std::fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                // Notepad and PowerShell may add a byte order mark, which JSON does not allow.
                return Ok(text.trim_start_matches('\u{feff}').to_string());
            }
            Err(e) if attempt < 5 && e.kind() != std::io::ErrorKind::NotFound => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(30 * attempt));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Keeps a copy of a file that is only partly readable, before a repaired version replaces it.
pub fn backup_damaged(path: &Path) -> Option<PathBuf> {
    let target = aside_path(path)?;
    std::fs::copy(path, &target).ok()?;
    tracing::warn!("Damaged file copied to {}", target.display());
    Some(target)
}

/// Moves an unreadable file aside so the app can start with defaults while the
/// original stays available for manual recovery.
pub fn set_aside_corrupt(path: &Path) -> Option<PathBuf> {
    let target = aside_path(path)?;
    if std::fs::rename(path, &target).is_err() {
        // Another program holds the file open. A copy still saves the content from being replaced.
        std::fs::copy(path, &target).ok()?;
    }
    tracing::warn!("Unreadable file moved to {}", target.display());
    Some(target)
}

fn aside_path(path: &Path) -> Option<PathBuf> {
    let mut name = path.file_name()?.to_os_string();
    name.push(format!(
        ".corrupt-{}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S%3f")
    ));
    Some(path.with_file_name(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_replaces_content_and_leaves_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("a.json");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }
}
