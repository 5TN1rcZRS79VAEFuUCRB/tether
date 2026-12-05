//! How loud each person's voice and each person's shared screen play, as
//! set on their call tiles. Kept by account, so all of someone's devices
//! follow it, for as long as Tether runs. It isn't written anywhere: the
//! database is encrypted, and a list of whom you turned up or down would
//! say whom you talk to.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

/// As sent.
pub const NORMAL: f64 = 1.0;
/// Twice as loud, at most.
pub const LOUDEST: f64 = 2.0;

static VOLUMES: LazyLock<Mutex<HashMap<(String, bool), f64>>> = LazyLock::new(Mutex::default);

/// The account part of a call identity ("user:device").
pub fn person(identity: &str) -> &str {
    identity.split_once(':').map_or(identity, |(user, _)| user)
}

/// The volume for someone's voice, or their shared screen's sound.
pub fn get(identity: &str, screen: bool) -> f64 {
    VOLUMES.lock().unwrap().get(&(person(identity).to_owned(), screen)).copied().unwrap_or(NORMAL)
}

pub fn set(identity: &str, screen: bool, volume: f64) {
    VOLUMES.lock().unwrap().insert((person(identity).to_owned(), screen), volume.clamp(0.0, LOUDEST));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_by_person_and_kind() {
        assert_eq!(get("alice:laptop", false), NORMAL);
        set("alice:laptop", true, 0.5);
        assert_eq!(get("alice:phone", true), 0.5, "her other devices too");
        assert_eq!(get("alice:phone", false), NORMAL, "her voice is separate");
        set("alice:laptop", false, 9.0);
        assert_eq!(get("alice:laptop", false), LOUDEST);
    }
}
