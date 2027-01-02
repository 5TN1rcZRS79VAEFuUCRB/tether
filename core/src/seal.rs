//! Small pieces of symmetric and ephemeral encryption outside MLS:
//! attachments, device linking, and safety numbers.

use aes_gcm::{Aes256Gcm, KeyInit, aead::Aead};
use chacha20poly1305::ChaCha20Poly1305;
use hkdf::Hkdf;
use rand::RngCore;
use sha2::{Digest, Sha256, Sha512};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::error::{Error, Result};

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes
}

/// An attachment, encrypted with a fresh key: `(ciphertext, key, sha256 of ciphertext)`.
/// The ciphertext is the 12-byte nonce followed by the AES-256-GCM output.
pub fn encrypt_attachment(plaintext: &[u8]) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let key = random::<32>();
    let nonce = random::<12>();
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(Error::crypto)?;
    let mut ciphertext = nonce.to_vec();
    ciphertext.extend(cipher.encrypt(&nonce.into(), plaintext).map_err(Error::crypto)?);
    let hash = Sha256::digest(&ciphertext).to_vec();
    Ok((ciphertext, key.to_vec(), hash))
}

pub fn decrypt_attachment(ciphertext: &[u8], key: &[u8], sha256: &[u8]) -> Result<Vec<u8>> {
    if Sha256::digest(ciphertext).as_slice() != sha256 {
        return Err(Error::Crypto("the attachment was changed on the server".into()));
    }
    if ciphertext.len() < 12 {
        return Err(Error::Crypto("the attachment is truncated".into()));
    }
    let (nonce, body) = ciphertext.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(Error::crypto)?;
    let nonce: [u8; 12] = nonce.try_into().expect("split at 12");
    cipher.decrypt(&nonce.into(), body).map_err(|_| Error::Crypto("the attachment can't be decrypted".into()))
}

/// The new device's half of a device link.
pub struct LinkKey {
    secret: StaticSecret,
}

impl LinkKey {
    pub fn generate() -> Self {
        Self { secret: StaticSecret::from(random::<32>()) }
    }

    /// One that was kept (see `to_bytes`).
    pub fn from_bytes(secret: [u8; 32]) -> Self {
        Self { secret: StaticSecret::from(secret) }
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        self.secret.to_bytes()
    }

    pub fn public(&self) -> [u8; 32] {
        PublicKey::from(&self.secret).to_bytes()
    }

    /// Open what the existing device sealed to us (and, for a short code,
    /// the key both sides got from the code).
    pub fn open(&self, sealed: &[u8], code_key: Option<&[u8]>) -> Result<Vec<u8>> {
        if sealed.len() < 32 + 12 {
            return Err(Error::Crypto("the link answer is truncated".into()));
        }
        let (their_public, rest) = sealed.split_at(32);
        let (nonce, ciphertext) = rest.split_at(12);
        let their_public: [u8; 32] = their_public.try_into().expect("split at 32");
        let shared = self.secret.diffie_hellman(&PublicKey::from(their_public));
        let key = link_key(shared.as_bytes(), &their_public, &self.public(), code_key);
        let nonce: [u8; 12] = nonce.try_into().expect("split at 12");
        ChaCha20Poly1305::new(&key.into())
            .decrypt(&nonce.into(), ciphertext)
            .map_err(|_| Error::Crypto("the link answer can't be decrypted".into()))
    }
}

/// Seal account secrets to a new device's link key.
pub fn seal_for_link(new_device_public: &[u8; 32], code_key: Option<&[u8]>, plaintext: &[u8]) -> Result<Vec<u8>> {
    let ours = StaticSecret::from(random::<32>());
    let our_public = PublicKey::from(&ours).to_bytes();
    let shared = ours.diffie_hellman(&PublicKey::from(*new_device_public));
    let key = link_key(shared.as_bytes(), &our_public, new_device_public, code_key);
    let nonce = random::<12>();
    let ciphertext = ChaCha20Poly1305::new(&key.into()).encrypt(&nonce.into(), plaintext).map_err(Error::crypto)?;
    let mut sealed = our_public.to_vec();
    sealed.extend_from_slice(&nonce);
    sealed.extend(ciphertext);
    Ok(sealed)
}

/// A short code's key goes in as the salt: without the code, a server that
/// swapped in its own link key still can't open the answer.
fn link_key(shared: &[u8], sender_public: &[u8], receiver_public: &[u8], code_key: Option<&[u8]>) -> [u8; 32] {
    let mut info = b"tether link v1".to_vec();
    info.extend_from_slice(sender_public);
    info.extend_from_slice(receiver_public);
    let mut key = [0; 32];
    Hkdf::<Sha256>::new(code_key, shared).expand(&info, &mut key).expect("32 bytes is a valid HKDF length");
    key
}

/// 30 digits that stand for one person's identity key.
fn fingerprint_digits(user_id: &str, identity_key: &[u8]) -> String {
    let mut hash = Sha512::new();
    hash.update(b"tether safety number v1\0");
    hash.update(user_id.as_bytes());
    hash.update([0]);
    hash.update(identity_key);
    let mut digest = hash.finalize().to_vec();
    for _ in 0..1023 {
        digest = Sha512::digest(&digest).to_vec();
    }
    digest
        .chunks(5)
        .take(6)
        .map(|chunk| {
            let value = chunk.iter().fold(0u64, |value, byte| (value << 8) | u64::from(*byte));
            format!("{:05}", value % 100_000)
        })
        .collect()
}

/// The 60-digit safety number two people compare. Both see the same digits.
pub fn safety_number(a: (&str, &[u8]), b: (&str, &[u8])) -> String {
    let mut halves = [fingerprint_digits(a.0, a.1), fingerprint_digits(b.0, b.1)];
    halves.sort();
    let digits = halves.concat();
    digits
        .as_bytes()
        .chunks(5)
        .map(|chunk| std::str::from_utf8(chunk).expect("digits are ASCII"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_round_trip_and_detect_tampering() {
        let (ciphertext, key, hash) = encrypt_attachment(b"hello there").unwrap();
        assert_eq!(decrypt_attachment(&ciphertext, &key, &hash).unwrap(), b"hello there");
        let mut tampered = ciphertext.clone();
        tampered[20] ^= 1;
        assert!(decrypt_attachment(&tampered, &key, &hash).is_err());
        let tampered_hash = Sha256::digest(&tampered).to_vec();
        assert!(decrypt_attachment(&tampered, &key, &tampered_hash).is_err());
    }

    #[test]
    fn link_seal_round_trip() {
        let new_device = LinkKey::generate();
        let sealed = seal_for_link(&new_device.public(), None, b"secrets").unwrap();
        assert_eq!(new_device.open(&sealed, None).unwrap(), b"secrets");
        assert!(LinkKey::generate().open(&sealed, None).is_err());
        // With a short code, its key is needed too.
        let sealed = seal_for_link(&new_device.public(), Some(b"code key"), b"secrets").unwrap();
        assert_eq!(new_device.open(&sealed, Some(b"code key")).unwrap(), b"secrets");
        assert!(new_device.open(&sealed, Some(b"another")).is_err());
        assert!(new_device.open(&sealed, None).is_err());
    }

    #[test]
    fn safety_numbers_are_symmetric() {
        let one = safety_number(("a", &[1; 32]), ("b", &[2; 32]));
        let two = safety_number(("b", &[2; 32]), ("a", &[1; 32]));
        assert_eq!(one, two);
        assert_eq!(one.len(), 60 + 11);
        assert_ne!(one, safety_number(("a", &[1; 32]), ("b", &[3; 32])));
    }
}
