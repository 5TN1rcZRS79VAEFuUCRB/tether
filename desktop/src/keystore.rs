//! Where the database key lives: the desktop's keyring (Secret Service) on
//! Linux, or sealed with DPAPI on Windows, so the encrypted database is
//! useless without the logged-in user.

use std::path::PathBuf;

use anyhow::{Context, Result};
use rand::RngCore;

/// The folder for this profile's data.
pub fn data_dir(profile: Option<&str>) -> PathBuf {
    let base = gtk::glib::user_data_dir();
    match profile {
        Some(profile) => base.join(format!("tether-{profile}")),
        None => base.join("tether"),
    }
}

/// Get this profile's database key, making one the first time.
pub async fn db_key(profile: Option<String>) -> Result<[u8; 32]> {
    // For test machines without a keyring.
    if let Ok(path) = std::env::var("TETHER_INSECURE_KEY_FILE") {
        return file_key(PathBuf::from(path));
    }
    platform::db_key(profile).await
}

#[cfg(target_os = "linux")]
mod platform {
    use std::collections::HashMap;

    use anyhow::{Context, Result};
    use rand::RngCore;

    use crate::APP_ID;

    pub async fn db_key(profile: Option<String>) -> Result<[u8; 32]> {
        let profile = profile.unwrap_or_else(|| "default".into());
        let keyring = oo7::Keyring::new().await.context("opening the keyring")?;
        keyring.unlock().await.context("unlocking the keyring")?;
        let attributes = HashMap::from([("application", APP_ID), ("profile", profile.as_str())]);
        let items = keyring.search_items(&attributes).await.context("searching the keyring")?;
        if let Some(item) = items.first() {
            item.unlock().await.context("unlocking the key")?;
            let secret = item.secret().await.context("reading the key")?;
            return <[u8; 32]>::try_from(&secret[..]).context("the stored key is damaged");
        }
        let mut key = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut key);
        keyring.create_item("Tether database key", &attributes, key.to_vec(), true).await.context("saving the key")?;
        Ok(key)
    }
}

/// Windows: the key sits next to the database, sealed by DPAPI to this
/// Windows user, so copying the folder elsewhere gets nobody anything.
#[cfg(windows)]
mod platform {
    use anyhow::{Context, Result, bail};
    use rand::RngCore;
    use windows_sys::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };

    pub async fn db_key(profile: Option<String>) -> Result<[u8; 32]> {
        let path = super::data_dir(profile.as_deref()).join("database.key");
        if let Ok(sealed) = std::fs::read(&path) {
            let key = unseal(&sealed).context("Windows wouldn't unseal the database key")?;
            return <[u8; 32]>::try_from(key.as_slice()).context("the stored key is damaged");
        }
        let mut key = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, seal(&key)?).context("saving the key")?;
        Ok(key)
    }

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() }
    }

    /// Copy out what Windows allocated, then free it.
    fn take(output: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: Windows returned `cbData` bytes at `pbData`, which we own
        // and must release with LocalFree.
        unsafe {
            let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData as HLOCAL);
            bytes
        }
    }

    fn seal(key: &[u8]) -> Result<Vec<u8>> {
        let input = blob(key);
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: the blobs point at live memory for the duration of the call.
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            bail!("CryptProtectData failed: {}", std::io::Error::last_os_error());
        }
        Ok(take(output))
    }

    fn unseal(sealed: &[u8]) -> Result<Vec<u8>> {
        let input = blob(sealed);
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: as in `seal`.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            bail!("CryptUnprotectData failed: {}", std::io::Error::last_os_error());
        }
        Ok(take(output))
    }
}

fn file_key(path: PathBuf) -> Result<[u8; 32]> {
    if let Ok(bytes) = std::fs::read(&path) {
        return <[u8; 32]>::try_from(bytes.as_slice()).context("the key file is damaged");
    }
    let mut key = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut key);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, key)?;
    Ok(key)
}
