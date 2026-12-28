//! Where the database key lives: the desktop's keyring (Secret Service) on
//! Linux, or sealed with DPAPI on Windows, so the encrypted database is
//! useless without the logged-in user.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use rand::RngCore;

/// The folder for this profile's data.
pub fn data_dir(profile: Option<&str>) -> PathBuf {
    let base = gtk::glib::user_data_dir();
    match profile {
        Some(profile) => base.join(format!("tether-{profile}")),
        None => base.join("tether"),
    }
}

/// Get this profile's database key. `new`: there's no database yet, so make
/// one if there's none.
pub async fn db_key(profile: Option<String>, new: bool) -> Result<[u8; 32]> {
    // For test machines without a keyring.
    let file = std::env::var_os("TETHER_INSECURE_KEY_FILE").map(PathBuf::from);
    let found = match &file {
        Some(path) => std::fs::read(path).ok(),
        None => platform::find(profile.as_deref()).await?,
    };
    let (key, made) = found_or_made(found, new)?;
    if made {
        match &file {
            Some(path) => {
                std::fs::create_dir_all(path.parent().unwrap_or(path))?;
                std::fs::write(path, key)?;
            }
            None => platform::save(profile.as_deref(), &key).await.context("The key can't be saved")?,
        }
    }
    Ok(key)
}

/// The key, and whether it's a new one. That's never made once there's a
/// database: it wouldn't open it, and could take the place of the right one.
fn found_or_made(found: Option<Vec<u8>>, new: bool) -> Result<([u8; 32], bool)> {
    if let Some(key) = found {
        return Ok((key.as_slice().try_into().context("The stored key is damaged")?, false));
    }
    ensure!(new, NO_KEY);
    let mut key = [0; 32];
    rand::rngs::OsRng.fill_bytes(&mut key);
    Ok((key, true))
}

/// There's nothing left for this profile's key to open. One that Windows
/// won't unseal would be in the way of another.
pub fn forget(profile: Option<&str>) -> std::io::Result<()> {
    match std::fs::remove_file(sealed_key(profile)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Where Windows' own keeps it. Linux has a keyring for that.
fn sealed_key(profile: Option<&str>) -> PathBuf {
    data_dir(profile).join("database.key")
}

/// Why the messages here can't be opened, when they and their key aren't
/// together any more.
pub const NO_KEY: &str = if cfg!(windows) {
    "The key to the messages stored here is missing, or it belongs to another computer or Windows account."
} else {
    "Your keyring doesn't have the key to the messages stored here. If you've changed your desktop or your computer, \
     it's still in the old keyring."
};

#[cfg(target_os = "linux")]
mod platform {
    use std::collections::HashMap;

    use anyhow::{Context, Result};
    use oo7::Keyring;

    use crate::APP_ID;

    async fn keyring() -> Result<Keyring> {
        let keyring = Keyring::new().await.context("The keyring can't be opened")?;
        keyring.unlock().await.context("The keyring can't be unlocked")?;
        Ok(keyring)
    }

    fn attributes(profile: Option<&str>) -> HashMap<&'static str, &str> {
        HashMap::from([("application", APP_ID), ("profile", profile.unwrap_or("default"))])
    }

    pub async fn find(profile: Option<&str>) -> Result<Option<Vec<u8>>> {
        let items =
            keyring().await?.search_items(&attributes(profile)).await.context("The keyring can't be searched")?;
        let Some(item) = items.first() else { return Ok(None) };
        item.unlock().await.context("The key can't be unlocked")?;
        Ok(Some(item.secret().await.context("The key can't be read")?.to_vec()))
    }

    pub async fn save(profile: Option<&str>, key: &[u8]) -> Result<()> {
        keyring().await?.create_item("Tether database key", &attributes(profile), key.to_vec(), true).await?;
        Ok(())
    }
}

/// Windows: the key sits next to the database, sealed by DPAPI to this
/// Windows user, so copying the folder elsewhere gets nobody anything.
#[cfg(windows)]
mod platform {
    use std::{
        io::{ErrorKind, Write},
        time::Duration,
    };

    use anyhow::{Context, Result, bail};
    use windows_sys::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };

    use super::{NO_KEY, sealed_key};

    pub async fn find(profile: Option<&str>) -> Result<Option<Vec<u8>>> {
        let mut tries = 0;
        loop {
            match std::fs::read(sealed_key(profile)) {
                Ok(sealed) => return unseal(&sealed).context(NO_KEY).map(Some),
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                // A virus scanner or a backup can have it for a moment.
                Err(_) if tries < 20 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Err(error) => return Err(error).context("The key to your messages can't be read"),
            }
        }
    }

    pub async fn save(profile: Option<&str>, key: &[u8]) -> Result<()> {
        let sealed = seal(key)?;
        std::fs::create_dir_all(super::data_dir(profile))?;
        let mut file = std::fs::File::create(sealed_key(profile))?;
        file.write_all(&sealed)?;
        // On the disk for certain before there's anything it opens.
        Ok(file.sync_all()?)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_only_made_when_there_is_nothing_to_open_yet() {
        assert_eq!(found_or_made(Some(vec![7; 32]), false).unwrap(), ([7; 32], false));
        assert_eq!(found_or_made(Some(vec![7; 32]), true).unwrap(), ([7; 32], false));
        assert!(found_or_made(Some(vec![7; 31]), true).is_err());
        assert_eq!(found_or_made(None, false).unwrap_err().to_string(), NO_KEY);
        let (key, made) = found_or_made(None, true).unwrap();
        assert!(made);
        assert_ne!(key, found_or_made(None, true).unwrap().0);
    }
}
