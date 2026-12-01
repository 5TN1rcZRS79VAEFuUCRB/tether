//! Device certificates: an account's identity key vouching for one device.
//!
//! Encoding: the signed body followed by the 64-byte Ed25519 signature. The
//! body is `"tether device cert v1\0"`, then the user id, device id and the
//! device's signature key, each as a big-endian u16 length and the bytes, then
//! the issue time as a big-endian i64 (milliseconds since the Unix epoch).

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

const DOMAIN: &[u8] = b"tether device cert v1\0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCertificate {
    pub user_id: String,
    pub device_id: String,
    /// The device's Ed25519 public key (its MLS signature key).
    pub signature_key: Vec<u8>,
    pub issued_at: i64,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CertError {
    #[error("the certificate is malformed")]
    Malformed,
    #[error("the identity key is not a valid Ed25519 key")]
    BadIdentityKey,
    #[error("the certificate's signature does not match the identity key")]
    BadSignature,
}

impl DeviceCertificate {
    fn body(&self) -> Vec<u8> {
        let mut body = DOMAIN.to_vec();
        for field in [self.user_id.as_bytes(), self.device_id.as_bytes(), &self.signature_key] {
            body.extend_from_slice(&(field.len() as u16).to_be_bytes());
            body.extend_from_slice(field);
        }
        body.extend_from_slice(&self.issued_at.to_be_bytes());
        body
    }

    /// Sign with the account's identity key.
    pub fn sign(&self, identity: &SigningKey) -> Vec<u8> {
        let mut bytes = self.body();
        let signature = identity.sign(&bytes);
        bytes.extend_from_slice(&signature.to_bytes());
        bytes
    }

    /// Read a certificate and check it was signed by `identity_key`.
    pub fn verify(bytes: &[u8], identity_key: &[u8]) -> Result<Self, CertError> {
        let identity_key: [u8; 32] = identity_key.try_into().map_err(|_| CertError::BadIdentityKey)?;
        let identity_key = VerifyingKey::from_bytes(&identity_key).map_err(|_| CertError::BadIdentityKey)?;
        let split = bytes.len().checked_sub(64).ok_or(CertError::Malformed)?;
        let (body, signature) = bytes.split_at(split);
        let certificate = Self::parse(body)?;
        let signature = Signature::from_slice(signature).map_err(|_| CertError::Malformed)?;
        identity_key
            .verify_strict(body, &signature)
            .map_err(|_| CertError::BadSignature)?;
        Ok(certificate)
    }

    fn parse(body: &[u8]) -> Result<Self, CertError> {
        let mut rest = body.strip_prefix(DOMAIN).ok_or(CertError::Malformed)?;
        let mut field = || -> Result<Vec<u8>, CertError> {
            if rest.len() < 2 {
                return Err(CertError::Malformed);
            }
            let len = u16::from_be_bytes([rest[0], rest[1]]) as usize;
            let value = rest.get(2..2 + len).ok_or(CertError::Malformed)?.to_vec();
            rest = &rest[2 + len..];
            Ok(value)
        };
        let user_id = String::from_utf8(field()?).map_err(|_| CertError::Malformed)?;
        let device_id = String::from_utf8(field()?).map_err(|_| CertError::Malformed)?;
        let signature_key = field()?;
        let issued_at: [u8; 8] = rest.try_into().map_err(|_| CertError::Malformed)?;
        Ok(Self {
            user_id,
            device_id,
            signature_key,
            issued_at: i64::from_be_bytes(issued_at),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    #[test]
    fn round_trip_and_tamper() {
        let identity = key(1);
        let certificate = DeviceCertificate {
            user_id: "user".into(),
            device_id: "device".into(),
            signature_key: vec![7; 32],
            issued_at: 1_700_000_000_000,
        };
        let bytes = certificate.sign(&identity);
        let public = identity.verifying_key().to_bytes();
        assert_eq!(DeviceCertificate::verify(&bytes, &public), Ok(certificate));

        let other = key(2).verifying_key().to_bytes();
        assert_eq!(DeviceCertificate::verify(&bytes, &other), Err(CertError::BadSignature));

        let mut tampered = bytes.clone();
        tampered[DOMAIN.len() + 3] ^= 1;
        assert_eq!(DeviceCertificate::verify(&tampered, &public), Err(CertError::BadSignature));
        assert_eq!(DeviceCertificate::verify(&bytes[..10], &public), Err(CertError::Malformed));
    }
}
