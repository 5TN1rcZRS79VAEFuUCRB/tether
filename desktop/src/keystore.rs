//! Where the database key lives: the desktop's keyring (Secret Service on
//! Linux), so the encrypted database is useless without the logged-in user.

use std::{collections::HashMap, path::PathBuf};

use anyhow::{Context, Result};
use rand::RngCore;

use crate::APP_ID;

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
