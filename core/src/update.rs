//! Getting a new version of the app. The Tether server says where it is;
//! what comes from there is only used if it was signed with the key the
//! releases are signed with, which neither that server nor GitHub has (see
//! tools/sign-release.sh).

use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use tether_proto::Release;

use crate::{
    Client,
    api::Api,
    error::{Error, Result},
};

const KEY: [u8; 32] = [
    0x58, 0x96, 0xb8, 0x5e, 0x39, 0xf0, 0x84, 0x30, 0x4b, 0x3d, 0xf3, 0x96, 0x6e, 0x47, 0xbc, 0xc4, 0xfe, 0x60, 0x91,
    0x5d, 0xa1, 0xb4, 0xe0, 0x93, 0xa7, 0x9b, 0x20, 0xf8, 0x3c, 0x13, 0xbb, 0x9b,
];

/// What's signed. The version is in it, so an old release can't be passed
/// off as a new one.
fn statement(version: &str, name: &str, bytes: &[u8]) -> String {
    format!("tether release\n{version}\n{name}\n{}\n", hex::encode(Sha256::digest(bytes)))
}

fn signed(key: &[u8; 32], signature: &[u8], version: &str, name: &str, bytes: &[u8]) -> bool {
    let signature = std::str::from_utf8(signature).ok().and_then(|text| hex::decode(text.trim()).ok());
    let (Some(signature), Ok(key)) = (signature, VerifyingKey::from_bytes(key)) else { return false };
    Signature::from_slice(&signature)
        .is_ok_and(|signature| key.verify_strict(statement(version, name, bytes).as_bytes(), &signature).is_ok())
}

/// Where the signature is kept, next to what it's for.
fn signature_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".sig");
    name.into()
}

/// The name of what's at this address, if it can be a file's here, too.
fn name_of(url: &str) -> Option<&str> {
    let name = url.rsplit('/').next()?;
    let fine = !name.is_empty() && !name.starts_with('.');
    (fine && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))).then_some(name)
}

/// Whether what's there is still what was signed.
async fn intact(key: &[u8; 32], version: &str, path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let (bytes, signature) = (tokio::fs::read(path).await, tokio::fs::read(signature_of(path)).await);
    bytes.is_ok_and(|bytes| signature.is_ok_and(|signature| signed(key, &signature, version, name, &bytes)))
}

/// Where `fetch` put it, if all of it is still there.
async fn kept(key: &[u8; 32], version: &str, url: &str, folder: &Path) -> Option<PathBuf> {
    let path = folder.join(name_of(url)?);
    intact(key, version, &path).await.then_some(path)
}

async fn fetch(key: &[u8; 32], version: &str, url: &str, folder: &Path, progress: impl Fn(u8)) -> Result<PathBuf> {
    let storage = |error: std::io::Error| Error::Storage(error.to_string());
    let name = name_of(url).ok_or_else(|| Error::Invalid("That isn't a Tether release.".into()))?;
    // Not the server's: it goes elsewhere, without saying who's asking.
    let api = Api::new("")?;
    let signature = api.download(&format!("{url}.sig")).await?;
    let path = folder.join(name);
    // From the last time.
    if let Ok(bytes) = tokio::fs::read(&path).await
        && signed(key, &signature, version, name, &bytes)
    {
        tokio::fs::write(signature_of(&path), &signature).await.map_err(storage)?;
        return Ok(path);
    }
    let bytes = api.download_telling(url, progress).await?;
    if !signed(key, &signature, version, name, &bytes) {
        tracing::warn!(url, "a release with a wrong signature");
        return Err(Error::Invalid("That download isn't a real Tether release, so it was thrown away.".into()));
    }
    let _ = tokio::fs::remove_dir_all(folder).await;
    tokio::fs::create_dir_all(folder).await.map_err(storage)?;
    let part = folder.join("part");
    tokio::fs::write(&part, bytes).await.map_err(storage)?;
    tokio::fs::write(signature_of(&path), &signature).await.map_err(storage)?;
    let mut tries = 0;
    // A virus scanner may be looking at it.
    while let Err(error) = tokio::fs::rename(&part, &path).await {
        if tries == 20 {
            return Err(storage(error));
        }
        tries += 1;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    Ok(path)
}

/// Takes the progress away however it ends.
struct Over<'a>(&'a Client);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        *self.0.inner.updating.lock().expect("updating lock") = None;
    }
}

impl Client {
    /// Download what `url` in a release has, or find it there from the last
    /// time, and return where it is in `folder`, which is for this alone.
    pub async fn download_release(&self, release: &Release, url: &str, folder: &Path) -> Result<PathBuf> {
        let progress = |percent| *self.inner.updating.lock().expect("updating lock") = Some(percent);
        progress(0);
        let _over = Over(self);
        fetch(&KEY, &release.version, url, folder, progress).await
    }

    /// Where `download_release` put it, if all of it is here from the last
    /// time.
    pub async fn release_here(&self, release: &Release, url: &str, folder: &Path) -> Option<PathBuf> {
        kept(&KEY, &release.version, url, folder).await
    }

    /// Whether what `download_release` got is still what was signed.
    pub async fn release_intact(&self, release: &Release, path: &Path) -> bool {
        intact(&KEY, &release.version, path).await
    }

    /// How many percent of a new version are here, while it's coming.
    pub fn release_downloaded(&self) -> Option<u8> {
        *self.inner.updating.lock().expect("updating lock")
    }
}

#[cfg(test)]
mod tests {
    use axum::{Router, routing::get};
    use ed25519_dalek::{Signer, SigningKey};

    use super::*;

    #[tokio::test]
    async fn only_a_signed_release_is_kept() {
        let secret = SigningKey::from_bytes(&[7; 32]);
        let key = secret.verifying_key().to_bytes();
        let sign = |version: &str, name: &str, bytes: &[u8]| {
            hex::encode(secret.sign(statement(version, name, bytes).as_bytes()).to_bytes()) + "\n"
        };
        let (good, old) = (sign("0.3.0", "good.exe", b"new"), sign("0.2.0", "old.exe", b"old"));
        let changed = sign("0.3.0", "changed.exe", b"new");
        let site = Router::new()
            .route("/good.exe", get(|| async { "new" }))
            .route("/good.exe.sig", get(move || async { good }))
            .route("/old.exe", get(|| async { "old" }))
            .route("/old.exe.sig", get(move || async { old }))
            .route("/changed.exe", get(|| async { "changed" }))
            .route("/changed.exe.sig", get(move || async { changed }))
            .route("/unsigned.exe", get(|| async { "new" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let served = tokio::spawn(async move { axum::serve(listener, site).await });

        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("update");
        let get = async |name: &str| fetch(&key, "0.3.0", &format!("{base}/{name}"), &folder, |_| {}).await;
        for (name, why) in [("old.exe", "an old one"), ("changed.exe", "not what was signed"), ("..", "no name")] {
            assert!(matches!(get(name).await, Err(Error::Invalid(_))), "{why}");
        }
        assert!(matches!(get("unsigned.exe").await, Err(Error::Server { status: 404, .. })));
        assert!(!folder.exists());

        let path = get("good.exe").await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert!(intact(&key, "0.3.0", &path).await);
        assert!(!intact(&key, "0.3.1", &path).await);
        // The next time it's there without asking for it.
        let url = |name: &str| format!("{base}/{name}");
        assert_eq!(kept(&key, "0.3.0", &url("good.exe"), &folder).await, Some(path.clone()));
        assert_eq!(kept(&key, "0.3.1", &url("good.exe"), &folder).await, None);
        assert_eq!(kept(&key, "0.3.0", &url("old.exe"), &folder).await, None);
        // Damaged since: again.
        std::fs::write(&path, b"nw").unwrap();
        assert!(!intact(&key, "0.3.0", &path).await);
        assert_eq!(kept(&key, "0.3.0", &url("good.exe"), &folder).await, None);
        assert_eq!(std::fs::read(get("good.exe").await.unwrap()).unwrap(), b"new");
        served.abort();
    }

    #[test]
    fn only_a_plain_name_becomes_a_file() {
        assert_eq!(name_of("https://example.com/v1/Tether-0.3.0-setup.exe"), Some("Tether-0.3.0-setup.exe"));
        for url in ["https://example.com/", "a/..", "a/.hidden", "a/b?c", "a/b\\c", "a/C:evil", "a/%2e%2e", ""] {
            assert_eq!(name_of(url), None, "{url}");
        }
    }

    #[test]
    fn takes_what_the_script_signs() {
        let signature = b"3cb01e1efb376e3274d96ecae615338d70317c6af4074e94546c33cf389f5917\
            882a5386cf4eea58969be6b95d1b59b0284d71f605bae11e59ee59564f94a503";
        assert!(signed(&KEY, signature, "0.3.0", "Tether.exe", b"a release"));
        assert!(!signed(&KEY, signature, "0.3.1", "Tether.exe", b"a release"));
    }
}
