//! Short-lived signals, like "typing…", passed only to the devices that are
//! connected right now and never stored.
//!
//! They're encrypted with a key exported from the group's current epoch, so
//! the server can neither read nor forge them. They stay out of the MLS
//! message ratchets on purpose: a device that's asleep never sees them, and
//! a long run of skipped messages could otherwise leave it unable to read
//! the next real one.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use openmls_traits::OpenMlsProvider as _;
use rand::RngCore;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tether_proto::SendSignal;

use crate::{
    client::Client,
    error::{Error, Result},
    groups::load_group,
    provider::Provider,
    views::Event,
};

/// How long "typing" lasts unless it's said again.
const TYPING_FOR: Duration = Duration::from_secs(6);
/// How often a device that keeps typing says so again.
const TYPING_AGAIN: Duration = Duration::from_secs(3);
const LABEL: &str = "tether signal";

#[derive(Default)]
pub(crate) struct Typing {
    /// `(conversation, user)`: when they last said they're typing.
    others: HashMap<(String, String), Instant>,
    /// Conversations where this device last said it's typing, and when.
    sent: HashMap<String, Instant>,
}

#[derive(Serialize, Deserialize)]
struct Signal {
    user_id: String,
    device_id: String,
    kind: SignalKind,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum SignalKind {
    Typing {
        typing: bool,
    },
    #[serde(other)]
    Unknown,
}

fn associated_data(conversation_id: &str, epoch: u64) -> Vec<u8> {
    let mut data = conversation_id.as_bytes().to_vec();
    data.extend_from_slice(&epoch.to_be_bytes());
    data
}

impl Client {
    fn typing_state(&self) -> std::sync::MutexGuard<'_, Typing> {
        self.inner.typing.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Say whether you're typing in a conversation. Call it as the text
    /// changes; it sends at most every few seconds, and "stopped" only after
    /// "typing".
    pub async fn set_typing(&self, conversation_id: &str, typing: bool) -> Result<()> {
        {
            let mut state = self.typing_state();
            let now = Instant::now();
            if typing {
                if state.sent.get(conversation_id).is_some_and(|at| now.duration_since(*at) < TYPING_AGAIN) {
                    return Ok(());
                }
                state.sent.insert(conversation_id.to_owned(), now);
            } else if state.sent.remove(conversation_id).is_none() {
                return Ok(());
            }
        }
        let signal = Signal {
            user_id: self.account().user_id.clone(),
            device_id: self.account().device_id.clone(),
            kind: SignalKind::Typing { typing },
        };
        let payload = self.seal_signal(conversation_id, &signal)?;
        let result =
            self.api().post_empty(&format!("/v1/groups/{conversation_id}/signal"), &SendSignal { payload }).await;
        if result.is_err() && typing {
            // Try again on the next keystroke.
            self.typing_state().sent.remove(conversation_id);
        }
        result
    }

    /// Who's typing in a conversation right now, by username.
    pub fn typing(&self, conversation_id: &str) -> Vec<String> {
        let users: Vec<String> = {
            let state = self.typing_state();
            state
                .others
                .iter()
                .filter(|((conversation, _), at)| conversation == conversation_id && at.elapsed() < TYPING_FOR)
                .map(|((_, user), _)| user.clone())
                .collect()
        };
        let connection = self.db();
        let mut names: Vec<String> = users
            .iter()
            .filter_map(|user| {
                connection
                    .query_row("SELECT username FROM users WHERE user_id = ?1 AND blocked = 0", params![user], |row| {
                        row.get(0)
                    })
                    .optional()
                    .ok()
                    .flatten()
            })
            .collect();
        names.sort();
        names
    }

    /// A message from `user` arrived, so they've stopped typing.
    pub(crate) fn stopped_typing(&self, conversation_id: &str, user: &str, events: &mut Vec<Event>) {
        let removed = self.typing_state().others.remove(&(conversation_id.to_owned(), user.to_owned()));
        if removed.is_some() {
            events.push(Event::Typing { conversation_id: conversation_id.to_owned() });
        }
    }

    /// A signal arrived over the live connection.
    pub(crate) fn receive_signal(&self, conversation_id: &str, sender_user: &str, sender_device: &str, payload: &[u8]) {
        if sender_user == self.account().user_id {
            return;
        }
        let signal = match self.open_signal(conversation_id, payload) {
            Ok(signal) => signal,
            Err(error) => {
                tracing::debug!(group = %conversation_id, "dropped a signal: {error}");
                return;
            }
        };
        // The server says who sent it; the sealed contents must agree.
        if signal.user_id != sender_user || signal.device_id != sender_device {
            return;
        }
        let SignalKind::Typing { typing } = signal.kind else { return };
        // Shown where a merged conversation's messages show.
        let Ok(conversation_id) = crate::merge::shown_in(&self.db(), conversation_id) else { return };
        let conversation_id = conversation_id.as_str();
        let key = (conversation_id.to_owned(), sender_user.to_owned());
        {
            let mut state = self.typing_state();
            if typing {
                state.others.insert(key, Instant::now());
            } else if state.others.remove(&key).is_none() {
                return;
            }
        }
        self.emit(Event::Typing { conversation_id: conversation_id.to_owned() });
        if typing {
            // Tell the app again once it has run out, unless it was renewed.
            let client = self.clone();
            let conversation_id = conversation_id.to_owned();
            tokio::spawn(async move {
                tokio::time::sleep(TYPING_FOR + Duration::from_millis(50)).await;
                let expired = {
                    let mut state = client.typing_state();
                    let key = (conversation_id.clone(), signal.user_id.clone());
                    match state.others.get(&key) {
                        Some(at) if at.elapsed() >= TYPING_FOR => state.others.remove(&key).is_some(),
                        _ => false,
                    }
                };
                if expired {
                    client.emit(Event::Typing { conversation_id });
                }
            });
        }
    }

    /// The group's signal key for its current epoch, and that epoch.
    fn signal_key(&self, conversation_id: &str) -> Result<(Aes256Gcm, u64)> {
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        let group = load_group(&provider, conversation_id)?;
        if !group.is_active() {
            return Err(Error::Invalid("You're no longer in this conversation.".into()));
        }
        let key = group.export_secret(provider.crypto(), LABEL, &[], 32).map_err(Error::crypto)?;
        Ok((Aes256Gcm::new_from_slice(&key).map_err(Error::crypto)?, group.epoch().as_u64()))
    }

    /// `epoch (8 bytes) | nonce (12) | AES-256-GCM ciphertext`.
    fn seal_signal(&self, conversation_id: &str, signal: &Signal) -> Result<Vec<u8>> {
        let (cipher, epoch) = self.signal_key(conversation_id)?;
        let mut plaintext = Vec::new();
        ciborium::into_writer(signal, &mut plaintext).map_err(Error::crypto)?;
        let mut nonce = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce);
        let aad = associated_data(conversation_id, epoch);
        let ciphertext = cipher
            .encrypt((&nonce).into(), Payload { msg: &plaintext, aad: &aad })
            .map_err(|_| Error::Invalid("couldn't encrypt a signal".into()))?;
        let mut sealed = epoch.to_be_bytes().to_vec();
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&ciphertext);
        Ok(sealed)
    }

    fn open_signal(&self, conversation_id: &str, sealed: &[u8]) -> Result<Signal> {
        if sealed.len() < 8 + 12 + 16 {
            return Err(Error::Invalid("signal too short".into()));
        }
        let epoch = u64::from_be_bytes(sealed[..8].try_into().expect("8 bytes"));
        let (cipher, current) = self.signal_key(conversation_id)?;
        if epoch != current {
            return Err(Error::Invalid("signal from another epoch".into()));
        }
        let aad = associated_data(conversation_id, epoch);
        let plaintext = cipher
            .decrypt(sealed[8..20].into(), Payload { msg: &sealed[20..], aad: &aad })
            .map_err(|_| Error::Invalid("signal didn't decrypt".into()))?;
        ciborium::from_reader(plaintext.as_slice()).map_err(|error| Error::Invalid(error.to_string()))
    }
}
