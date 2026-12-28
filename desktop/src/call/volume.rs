//! How loud each person's voice and each person's shared screen play, as
//! set on their call tiles. Kept by account, so all of someone's devices
//! follow it, and remembered for the next calls.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use tether_core::{Client, volume_of};
pub use tether_core::{LOUDEST_VOLUME as LOUDEST, NORMAL_VOLUME as NORMAL};

/// What's been set since Tether started, or was in earlier calls.
static VOLUMES: LazyLock<Mutex<HashMap<String, f64>>> = LazyLock::new(Mutex::default);

/// The account part of a call identity ("user:device").
pub fn person(identity: &str) -> &str {
    identity.split_once(':').map_or(identity, |(user, _)| user)
}

/// The volume for someone's voice, or their shared screen's sound.
pub fn get(identity: &str, screen: bool) -> f64 {
    VOLUMES.lock().unwrap().get(&volume_of(person(identity), screen)).copied().unwrap_or(NORMAL)
}

pub fn set(identity: &str, screen: bool, volume: f64) {
    VOLUMES.lock().unwrap().insert(volume_of(person(identity), screen), volume.clamp(0.0, LOUDEST));
}

/// Play them in the next calls as they're set now.
pub fn remember(client: &Client, identity: &str, screen: bool) {
    let volume = get(identity, screen);
    if let Err(error) = client.remember_volume(&volume_of(person(identity), screen), volume) {
        tracing::warn!(%error, "couldn't remember a volume");
    }
}

/// Play them as they were set in earlier calls.
pub fn recall(client: &Client) {
    match client.volumes() {
        Ok(volumes) => take(volumes),
        Err(error) => tracing::warn!(%error, "couldn't read the volumes of earlier calls"),
    }
}

/// Whatever was set since Tether started stays: not all of it is remembered.
fn take(earlier: HashMap<String, f64>) {
    let mut volumes = VOLUMES.lock().unwrap();
    for (whose, volume) in earlier {
        volumes.entry(whose).or_insert(volume);
    }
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

    #[test]
    fn as_in_earlier_calls_unless_set_since() {
        set("bob:laptop", false, 0.0);
        take(HashMap::from([(volume_of("bob", false), 0.4), (volume_of("bob", true), 1.4)]));
        assert_eq!(get("bob:laptop", false), 0.0, "silenced a moment ago");
        assert_eq!(get("bob:laptop", true), 1.4);
    }
}
