//! A recovery key: restores the account on a new device when every old
//! one is lost. Shown once, never stored: 20 random bytes, written as 32
//! letters and digits in groups of four.
//!
//! From it come two keys. One proves to the server that you have it (the
//! server keeps only its hash); the other encrypts the account's identity
//! secret, which the server keeps but can't open. With both, a new device
//! gets the identity secret back, signs itself in as the account's only
//! device (the old ones are signed out and removed), takes in the history
//! backup, and the people in its conversations add it back.

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use ed25519_dalek::SigningKey;
use hkdf::Hkdf;
use rand::RngCore;
use sha2::{Digest, Sha256};
use tether_proto::{BackupStatus, NewDevice, RecoverInfo, RecoverRequest, RecoverStart, SessionResponse, SetRecovery};

use crate::{
    Client, ClientConfig,
    api::Api,
    client::{certificate, check_platform, signer_for},
    error::{Error, Result},
};

const KEY_BYTES: usize = 20;
/// Crockford's base32: no I, L, O or U.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The recovery key as shown: `ABCD-EFGH-…`, eight groups of four.
fn format(key: &[u8; KEY_BYTES]) -> String {
    let mut bits = 0u32;
    let mut count = 0;
    let mut letters = String::new();
    for byte in key {
        bits = (bits << 8) | u32::from(*byte);
        count += 8;
        while count >= 5 {
            count -= 5;
            letters.push(ALPHABET[((bits >> count) & 31) as usize] as char);
        }
    }
    letters.as_bytes().chunks(4).map(|group| std::str::from_utf8(group).expect("ASCII")).collect::<Vec<_>>().join("-")
}

/// Read a recovery key as typed: any case, with or without dashes and
/// spaces, and the letters people mix up with digits.
fn parse(text: &str) -> Result<[u8; KEY_BYTES]> {
    let wrong = || Error::Invalid("That isn't a recovery key. It's 32 letters and digits, like ABCD-EFGH-….".into());
    let letters: Vec<char> = text.chars().filter(|letter| !matches!(letter, '-' | ' ' | '\t' | '\n')).collect();
    // Exactly 32: 160 bits, nothing left over.
    if letters.len() != KEY_BYTES * 8 / 5 {
        return Err(wrong());
    }
    let mut bits = 0u32;
    let mut count = 0;
    let mut bytes = Vec::with_capacity(KEY_BYTES);
    for letter in letters {
        let letter = match letter.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        };
        let value = ALPHABET.iter().position(|&known| known as char == letter).ok_or_else(wrong)?;
        bits = (bits << 5) | value as u32;
        count += 5;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    bytes.try_into().map_err(|_| wrong())
}

fn derive(key: &[u8; KEY_BYTES], purpose: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    Hkdf::<Sha256>::new(Some(b"tether"), key)
        .expand(purpose, &mut out)
        .expect("32 bytes is a valid HKDF output length");
    out
}

/// What proves the key to the server.
fn auth(key: &[u8; KEY_BYTES]) -> [u8; 32] {
    derive(key, b"tether recovery auth v1")
}

fn wrap(key: &[u8; KEY_BYTES], user_id: &str, identity_secret: &[u8; 32]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(&derive(key, b"tether recovery wrap v1")).map_err(Error::crypto)?;
    let mut nonce = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce);
    let mut wrapped = nonce.to_vec();
    wrapped.extend(
        cipher
            .encrypt(&nonce.into(), Payload { msg: identity_secret, aad: user_id.as_bytes() })
            .map_err(Error::crypto)?,
    );
    Ok(wrapped)
}

fn unwrap(key: &[u8; KEY_BYTES], user_id: &str, wrapped: &[u8]) -> Result<[u8; 32]> {
    let broken = || Error::Crypto("the recovery key doesn't open this account's key".into());
    if wrapped.len() < 12 {
        return Err(broken());
    }
    let (nonce, body) = wrapped.split_at(12);
    let nonce: [u8; 12] = nonce.try_into().expect("split at 12");
    let cipher = Aes256Gcm::new_from_slice(&derive(key, b"tether recovery wrap v1")).map_err(Error::crypto)?;
    let secret = cipher.decrypt(&nonce.into(), Payload { msg: body, aad: user_id.as_bytes() }).map_err(|_| broken())?;
    secret.try_into().map_err(|_| broken())
}

impl Client {
    /// Make a new recovery key (replacing any earlier one, which stops
    /// working) and return it to show once. Also backs up the history now.
    pub async fn set_up_recovery(&self) -> Result<String> {
        let mut key = [0u8; KEY_BYTES];
        rand::thread_rng().fill_bytes(&mut key);
        let wrapped = wrap(&key, &self.account().user_id, &self.inner.identity.to_bytes())?;
        self.api()
            .put_empty(
                "/v1/account/recovery",
                &SetRecovery { auth_hash: Sha256::digest(auth(&key)).to_vec(), wrapped_identity: wrapped },
            )
            .await?;
        if let Err(error) = self.share_history_now(true).await {
            tracing::warn!("couldn't back up the history yet: {error}");
        }
        Ok(format(&key))
    }

    /// Stop the recovery key from working. History sharing between this
    /// account's devices goes on.
    pub async fn turn_off_recovery(&self) -> Result<()> {
        self.api().delete("/v1/account/recovery").await
    }

    /// Whether a recovery key is set up for this account.
    pub async fn recovery_enabled(&self) -> Result<bool> {
        let status: BackupStatus = self.api().get("/v1/account/backup").await?;
        Ok(status.enabled)
    }

    /// Restore an account on this device with its recovery key. Every other
    /// device of the account is signed out and removed.
    pub async fn recover(
        config: ClientConfig,
        username: &str,
        recovery_key: &str,
        device_name: &str,
        platform: &str,
    ) -> Result<Self> {
        check_platform(platform)?;
        if config.db_path().exists() {
            return Err(Error::Invalid("This device already has an account.".into()));
        }
        let key = parse(recovery_key)?;
        let username = username.trim().trim_start_matches('@').to_lowercase();
        let api = Api::new(&config.server_url)?;
        api.check_clock().await?;
        let proof = RecoverStart { username: username.clone(), auth: auth(&key).to_vec() };
        let info: RecoverInfo = api.post("/v1/recover/start", &proof).await?;
        let identity = SigningKey::from_bytes(&unwrap(&key, &info.user_id, &info.wrapped_identity)?);
        let device_key = SigningKey::generate(&mut rand::rngs::OsRng);
        let signer = signer_for(&device_key);
        let device_id = uuid::Uuid::new_v4().to_string();
        let session: SessionResponse = api
            .post(
                "/v1/recover",
                &RecoverRequest {
                    username: username.clone(),
                    auth: proof.auth,
                    device_id: device_id.clone(),
                    device: NewDevice {
                        name: device_name.to_owned(),
                        platform: platform.to_owned(),
                        signature_key: signer.public().to_vec(),
                    },
                    certificate: certificate(&identity, &info.user_id, &device_id, signer.public()),
                },
            )
            .await?;
        let client = Client::finish_setup(config, api, identity, device_key, session, &username).await?;
        client.note_restored()?;
        // The conversations so far. The account works without them.
        if info.has_backup
            && let Err(error) = client.share_history_now(false).await
        {
            tracing::warn!("couldn't bring back the history: {error}");
        }
        Ok(client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_back_as_typed() {
        let key: [u8; KEY_BYTES] = std::array::from_fn(|index| (index * 37 + 11) as u8);
        let shown = format(&key);
        assert_eq!(shown.len(), 8 * 4 + 7);
        assert_eq!(parse(&shown).unwrap(), key);
        assert_eq!(parse(&shown.to_lowercase().replace('-', " ")).unwrap(), key);
        let confusable = shown.replace('0', "o").replace('1', "l");
        assert_eq!(parse(&confusable).unwrap(), key);
        assert!(parse(&shown[..shown.len() - 1]).is_err(), "too short");
        assert!(parse(&format!("{shown}A")).is_err(), "too long");
        assert!(parse("UUUU").is_err());
    }

    #[test]
    fn only_the_key_opens_the_identity() {
        let key = [3u8; KEY_BYTES];
        let secret = [9u8; 32];
        let wrapped = wrap(&key, "alice", &secret).unwrap();
        assert_eq!(unwrap(&key, "alice", &wrapped).unwrap(), secret);
        assert!(unwrap(&[4u8; KEY_BYTES], "alice", &wrapped).is_err());
        assert!(unwrap(&key, "bob", &wrapped).is_err());
        assert_ne!(
            auth(&key),
            derive(&key, b"tether recovery wrap v1"),
            "the server can't unwrap with what it's shown"
        );
    }
}
