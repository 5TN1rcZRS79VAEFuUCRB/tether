//! How loud somebody's voice, and the sound of the screen they share, play on
//! this device when it's not as they're sent. That goes for the next calls,
//! too. It's in the database, which is encrypted: whom you turn up or down says
//! whom you talk to.

use std::collections::HashMap;

use crate::{client::Client, error::Result};

/// As sent.
pub const NORMAL_VOLUME: f64 = 1.0;
/// Twice as loud, at most.
pub const LOUDEST_VOLUME: f64 = 2.0;

/// What a volume's name begins with among what's kept.
const VOLUME: &str = "volume/";

/// Whose volume it is: an account's, or its shared screen's.
pub fn volume_of(user_id: &str, screen: bool) -> String {
    if screen { format!("{user_id}/screen") } else { user_id.to_owned() }
}

impl Client {
    /// How loud to play those (`volume_of`) who aren't played as they're sent.
    pub fn volumes(&self) -> Result<HashMap<String, f64>> {
        let kept = self.all_kept(VOLUME)?.into_iter();
        Ok(kept.filter_map(|(whose, percent)| Some((whose, percent.parse::<f64>().ok()? / 100.0))).collect())
    }

    /// Play them this loud in the next calls. Only if one hears something: the
    /// week after, nobody would know any more why somebody doesn't say a word.
    pub fn remember_volume(&self, whose: &str, volume: f64) -> Result<()> {
        let name = format!("{VOLUME}{whose}");
        let percent = (volume.clamp(0.0, LOUDEST_VOLUME) * 100.0).round();
        if percent > 0.0 && percent != NORMAL_VOLUME * 100.0 {
            self.keep(&name, &percent.to_string())
        } else {
            self.drop_kept(&name)
        }
    }
}
