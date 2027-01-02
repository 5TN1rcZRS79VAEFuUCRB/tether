//! Tickets for waking phones for other servers.
//!
//! Apple and Google only take pushes for an app from whoever made it, so a
//! server somebody else runs can't wake the apps in the stores. A phone that's
//! on such a server gets a ticket here and hands it over there: the server can
//! have the phone woken with it, and learns nothing from it. The phone's push
//! token is in the ticket itself, sealed, so there's nothing to keep here.

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use hmac::{Hmac, Mac};
use rand::RngCore;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tether_proto::b64;

use crate::db::{now_ms, set_setting, setting};

/// A ticket is good in the quarter it's given out in, and so many more. The
/// apps get themselves new ones all the time; an old one is on a server that
/// its phone has left.
const GOOD_FOR: i64 = 4;
const QUARTER_MS: i64 = 91 * 24 * 3600 * 1000;
const NONCE: usize = 24;
const ABOUT: &[u8] = b"tether push ticket";

pub struct Tickets {
    seal: XChaCha20Poly1305,
    mark: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    /// As in `RegisterPush`.
    pub service: String,
    pub token: String,
    /// It's an iPhone's token for calls.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub voip: bool,
    quarter: i64,
}

impl Tickets {
    /// The key is made when it's first needed, and stays: without it, nobody
    /// on another server would be woken until they next open Tether.
    pub fn load(connection: &Connection) -> rusqlite::Result<Self> {
        const KEY: &str = "push_ticket_key";
        let kept = setting(connection, KEY)?.and_then(|key| hex::decode(key).ok()).filter(|key| key.len() == 32);
        let key = match kept {
            Some(key) => key,
            None => {
                let mut key = vec![0; 32];
                rand::thread_rng().fill_bytes(&mut key);
                set_setting(connection, KEY, &hex::encode(&key))?;
                key
            }
        };
        Ok(Self::new(&key))
    }

    fn new(key: &[u8]) -> Self {
        let derive = |what: &[u8]| -> [u8; 32] { hmac(key, &[what]) };
        Self { seal: XChaCha20Poly1305::new(&derive(b"seal").into()), mark: derive(b"mark") }
    }

    /// The same phone gets the same ticket for the same server: that's how
    /// the server notices when it's been set up anew.
    pub fn give(&self, service: &str, token: String, voip: bool, apart: &str) -> String {
        self.give_in(service, token, voip, apart, quarter())
    }

    fn give_in(&self, service: &str, token: String, voip: bool, apart: &str, quarter: i64) -> String {
        let ticket = Ticket { service: service.to_owned(), token, voip, quarter };
        let inside = serde_json::to_vec(&ticket).expect("plain data");
        let nonce = hmac(&self.mark, &[&(apart.len() as u64).to_be_bytes(), apart.as_bytes(), &inside]);
        let nonce = XNonce::from_slice(&nonce[..NONCE]);
        let sealed = self.seal.encrypt(nonce, Payload { msg: &inside, aad: ABOUT }).expect("small enough");
        b64::encode(&[nonce.as_slice(), &sealed].concat())
    }

    /// What's in a ticket, if it's from here and not too old.
    pub fn open(&self, ticket: &str) -> Option<Ticket> {
        let sealed = b64::decode(ticket).ok()?;
        let (nonce, sealed) = sealed.split_at_checked(NONCE)?;
        let inside = self.seal.decrypt(XNonce::from_slice(nonce), Payload { msg: sealed, aad: ABOUT }).ok()?;
        let ticket: Ticket = serde_json::from_slice(&inside).ok()?;
        (quarter() - ticket.quarter <= GOOD_FOR).then_some(ticket)
    }
}

fn quarter() -> i64 {
    now_ms() / QUARTER_MS
}

fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("any length will do");
    parts.iter().for_each(|part| mac.update(part));
    mac.finalize().into_bytes().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_server_can_read_them() {
        let (ours, theirs) = (Tickets::new(&[1; 32]), Tickets::new(&[2; 32]));
        let ticket = ours.give("fcm", "token".into(), false, "a");
        let read = ours.open(&ticket).unwrap();
        assert_eq!((read.service.as_str(), read.token.as_str(), read.voip), ("fcm", "token", false));
        assert!(ours.open(&ours.give("apns", "ab12".into(), true, "a")).unwrap().voip);
        assert_eq!(theirs.open(&ticket), None);
        let sealed = b64::decode(&ticket).unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("token"));
        for at in [0, 30, sealed.len() - 1] {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            assert_eq!(ours.open(&b64::encode(&changed)), None, "{at}");
        }
        for broken in ["", "?", "AAAA", &ticket[..40]] {
            assert_eq!(ours.open(broken), None, "{broken}");
        }
    }

    #[test]
    fn a_phone_gets_the_same_one_but_another_for_each_server() {
        let tickets = Tickets::new(&[1; 32]);
        let give = |token: &str, apart: &str| tickets.give("fcm", token.into(), false, apart);
        let nonce = |ticket: String| b64::decode(&ticket).unwrap()[..NONCE].to_vec();
        assert_eq!(give("one", "a"), give("one", "a"));
        assert_ne!(nonce(give("one", "a")), nonce(give("one", "b")));
        assert_ne!(nonce(give("one", "a")), nonce(give("two", "a")), "a nonce seals one thing only");
    }

    #[test]
    fn they_run_out() {
        let tickets = Tickets::new(&[1; 32]);
        let from = |ago: i64| tickets.give_in("fcm", "token".into(), false, "a", quarter() - ago);
        assert!(tickets.open(&from(GOOD_FOR)).is_some());
        assert_eq!(tickets.open(&from(GOOD_FOR + 1)), None);
    }

    #[test]
    fn the_key_stays() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)").unwrap();
        let ticket = Tickets::load(&connection).unwrap().give("fcm", "token".into(), false, "a");
        assert!(Tickets::load(&connection).unwrap().open(&ticket).is_some());
    }
}
