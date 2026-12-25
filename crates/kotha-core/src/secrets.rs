//! Encrypts API keys before they are written to disk.
//!
//! On Windows this uses DPAPI, which ties the data to the signed-in Windows account:
//! another account, or a copy of the file on another PC, cannot read it.
//! Other systems have no equivalent here, so the key file relies on `0600` permissions.

use crate::error::Result;

pub const SEALED_PREFIX: &str = "dpapi:v1:";

pub fn is_sealed(stored: &str) -> bool {
    stored.starts_with(SEALED_PREFIX)
}

/// True when this platform can encrypt keys at rest.
pub const fn can_seal() -> bool {
    cfg!(windows)
}

#[cfg(windows)]
pub fn seal(plain: &str) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
    if plain.is_empty() {
        return Ok(String::new());
    }
    let bytes = dpapi::protect(plain.as_bytes())?;
    // The plain key is about to be replaced on disk, so make sure this account can read it back.
    if dpapi::unprotect(&bytes)? != plain.as_bytes() {
        return Err(crate::error::KothaError::Config(
            "Windows could not read back the encrypted API key".into(),
        ));
    }
    Ok(format!("{SEALED_PREFIX}{}", BASE64.encode(bytes)))
}

#[cfg(windows)]
pub fn unseal(stored: &str) -> Result<String> {
    use crate::error::KothaError;
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
    let Some(encoded) = stored.strip_prefix(SEALED_PREFIX) else {
        return Ok(stored.to_string());
    };
    let bytes = BASE64
        .decode(encoded)
        .map_err(|_| KothaError::Config("Stored API key is damaged".into()))?;
    let plain = dpapi::unprotect(&bytes)?;
    String::from_utf8(plain).map_err(|_| KothaError::Config("Stored API key is damaged".into()))
}

#[cfg(not(windows))]
pub fn seal(plain: &str) -> Result<String> {
    Ok(plain.to_string())
}

#[cfg(not(windows))]
pub fn unseal(stored: &str) -> Result<String> {
    if is_sealed(stored) {
        return Err(crate::error::KothaError::Config(
            "This API key was encrypted on a Windows PC".into(),
        ));
    }
    Ok(stored.to_string())
}

#[cfg(windows)]
mod dpapi {
    use crate::error::{KothaError, Result};
    use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn run(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
        let source = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: `source` points at `input` for the whole call and is only read.
        // On success Windows allocates `output`, which is copied and then freed with LocalFree.
        unsafe {
            let ok = if encrypt {
                CryptProtectData(
                    &source,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &source,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            };
            if ok == 0 || output.pbData.is_null() {
                return Err(KothaError::Config(format!(
                    "Windows could not {} the API key (error {})",
                    if encrypt { "encrypt" } else { "decrypt" },
                    GetLastError()
                )));
            }
            let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData as _);
            Ok(bytes)
        }
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>> {
        run(plain, true)
    }

    pub fn unprotect(sealed: &[u8]) -> Result<Vec<u8>> {
        run(sealed, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_keys_round_trip() {
        let sealed = seal("AIzaExampleKeyForTests").unwrap();
        assert_eq!(is_sealed(&sealed), can_seal());
        if can_seal() {
            assert!(!sealed.contains("Example"));
        }
        assert_eq!(unseal(&sealed).unwrap(), "AIzaExampleKeyForTests");
        assert_eq!(seal("").unwrap(), "");
        // Keys saved in plain text by 2.4.0 and earlier must still load.
        assert_eq!(unseal("AIzaOldPlainKey").unwrap(), "AIzaOldPlainKey");
    }
}
