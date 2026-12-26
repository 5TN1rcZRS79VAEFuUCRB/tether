//! Everybody has a colour: their name, the ring round their picture and their
//! piece of the line that ties everybody together wear it. Which of them each
//! number looks like is up to the apps.

use std::collections::HashMap;

use crate::{Client, error::Result};

/// How many colours there are.
pub const HUES: u8 = 9;

/// Where a device keeps who has which: "id=hue id=hue".
const KEPT: &str = "colours";

/// The one that goes with a name, the same on all devices.
pub fn hue(name: &str) -> u8 {
    // Both halves have a say: the end of this hash alone changes little from
    // one short name to the next.
    let hash = name.bytes().fold(5381u32, |hash, byte| hash.wrapping_mul(33) ^ u32::from(byte));
    ((hash ^ (hash >> 15)) % u32::from(HUES)) as u8
}

impl Client {
    /// The colours of you and these people (names by user id), by name. They
    /// know each other, so no two of them have the same, while there are
    /// enough; and whoever has one keeps it.
    pub fn hues(&self, people: HashMap<String, String>) -> Result<HashMap<String, u8>> {
        let kept = self.kept(KEPT)?.unwrap_or_default();
        let mut kept: HashMap<String, u8> = kept
            .split_whitespace()
            .filter_map(|pair| pair.rsplit_once('='))
            .filter_map(|(id, hue)| Some((id.to_owned(), hue.parse().ok()?)))
            .collect();
        let me = self.account().user_id;
        // The same order each time, whoever wrote last.
        let mut others: Vec<(String, String)> = people.into_iter().filter(|(id, _)| *id != me).collect();
        others.sort();
        let all: Vec<_> = [(me, self.username())].into_iter().chain(others).collect();
        if give_out(&all, &mut kept) {
            let kept: Vec<String> = kept.iter().map(|(id, hue)| format!("{id}={hue}")).collect();
            self.keep(KEPT, &kept.join(" "))?;
        }
        Ok(all.into_iter().filter_map(|(id, name)| Some((name, *kept.get(&id)?))).collect())
    }
}

/// `kept` has what was given out before, by user id; it changes only where
/// somebody is new. Returns whether it did.
fn give_out(people: &[(String, String)], kept: &mut HashMap<String, u8>) -> bool {
    let mut uses = [0u32; HUES as usize];
    for (id, _) in people {
        if let Some(uses) = kept.get(id).and_then(|hue| uses.get_mut(usize::from(*hue))) {
            *uses += 1;
        }
    }
    let mut changed = false;
    for (id, name) in people {
        if kept.get(id).is_some_and(|hue| *hue < HUES) {
            continue;
        }
        // Their name's, or else the next one that fewest have.
        let first = usize::from(hue(name));
        let fewest = uses.iter().min().copied().unwrap_or(0);
        let hue = (0..uses.len()).map(|step| (first + step * 4) % uses.len()).find(|hue| uses[*hue] == fewest);
        let hue = hue.unwrap_or(first);
        uses[hue] += 1;
        kept.insert(id.clone(), hue as u8);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friends_have_different_colours() {
        let person = |name: &str| (format!("id of {name}"), name.to_owned());
        let names = ["ada", "ben", "cleo", "dan", "eve", "finn", "gus", "hana", "ivo"];
        let people: Vec<_> = names.iter().map(|name| person(name)).collect();
        let mut kept = HashMap::new();
        assert!(give_out(&people, &mut kept));
        let mut hues: Vec<_> = kept.values().copied().collect();
        hues.sort_unstable();
        assert_eq!(hues, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        // Somebody else comes, and all the others stay as they are.
        let old = kept.clone();
        let more: Vec<_> = [person("jo")].into_iter().chain(people).collect();
        assert!(give_out(&more, &mut kept));
        assert!(old.iter().all(|(id, hue)| kept[id] == *hue));
        assert!(!give_out(&more, &mut kept));
        // And nobody is left with one that no longer exists.
        kept.insert("id of ada".into(), 200);
        assert!(give_out(&more, &mut kept));
        assert!(kept["id of ada"] < HUES);
    }

    #[test]
    fn a_name_has_the_same_colour_everywhere() {
        // They mustn't change: other devices may have an older version.
        for (name, expected) in [("", 8), ("alice", 5), ("bob", 0), ("noa", 6), ("Late shift", 6), ("Zoë", 1)] {
            assert_eq!(hue(name), expected, "{name}");
        }
    }
}
