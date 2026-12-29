//! Who of a group isn't in its call, for the phone apps: see the core's
//! `call::absent`.

use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use tether_core::call::absent;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Ringing {
    /// They can be rung.
    No,
    /// It's ringing where they are.
    Now,
    /// It did, and they turned it down.
    TurnedDown,
    /// It did, and nobody came.
    NoAnswer,
}

#[derive(Default, uniffi::Object)]
pub struct Absent(Mutex<absent::Absent>);

#[uniffi::export]
impl Absent {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// Somebody in the call rings them. `false`: somebody else does already.
    pub fn ring(&self, user_id: String) -> bool {
        self.0.lock().unwrap().ring(&user_id, Instant::now())
    }

    pub fn turned_down(&self, user_id: String) {
        self.0.lock().unwrap().turned_down(&user_id, Instant::now());
    }

    /// They're there, or couldn't be rung.
    pub fn stop(&self, user_id: String) {
        self.0.lock().unwrap().stop(&user_id);
    }

    pub fn of(&self, user_id: String) -> Ringing {
        match self.0.lock().unwrap().of(&user_id, Instant::now()) {
            absent::Ringing::No => Ringing::No,
            absent::Ringing::Now => Ringing::Now,
            absent::Ringing::TurnedDown => Ringing::TurnedDown,
            absent::Ringing::NoAnswer => Ringing::NoAnswer,
        }
    }

    /// Whether anybody is being rung.
    pub fn rings(&self) -> bool {
        self.0.lock().unwrap().rings(Instant::now())
    }

    /// When any of this will be different without anything happening, in
    /// seconds.
    pub fn changes_in(&self) -> Option<f64> {
        self.0.lock().unwrap().changes_in(Instant::now()).map(|time| time.as_secs_f64())
    }
}
