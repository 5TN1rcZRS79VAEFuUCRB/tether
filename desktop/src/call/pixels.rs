//! The memory of a video's pictures. Each is up to 8 MB, 30 times a second:
//! asking the system for that anew is slow, and the C library keeps blocks of
//! that size for every thread that ever had one.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

/// As many as there are of one video at a time: what's on the screen, what it
/// takes the place of, what waits for the window, and what's being made.
const MOST: usize = 4;

/// What pictures leave behind for the next ones.
#[derive(Clone, Default)]
pub struct Spare(Arc<Mutex<Vec<Vec<u8>>>>);

/// The bytes of a picture.
pub struct Pixels {
    bytes: Vec<u8>,
    spare: Spare,
}

impl Spare {
    /// Room for a picture. What's in it may be from an earlier one.
    pub fn pixels(&self, size: usize) -> Pixels {
        let before = self.0.lock().unwrap().pop();
        let bytes = match before {
            // Not one that's far too big, after the picture became small.
            Some(mut bytes) if (size..=size.saturating_mul(4)).contains(&bytes.capacity()) => {
                bytes.resize(size, 0);
                bytes
            }
            _ => vec![0; size],
        };
        Pixels { bytes, spare: self.clone() }
    }
}

impl From<Vec<u8>> for Pixels {
    fn from(bytes: Vec<u8>) -> Self {
        Self { bytes, spare: Spare::default() }
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        let mut spare = self.spare.0.lock().unwrap();
        if spare.len() < MOST {
            spare.push(std::mem::take(&mut self.bytes));
        }
    }
}

impl Deref for Pixels {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl DerefMut for Pixels {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST, Spare};

    #[test]
    fn pictures_take_the_memory_of_those_before() {
        let spare = Spare::default();
        let first = spare.pixels(1000);
        let place = first.as_ptr();
        // Both are there at once.
        let second = spare.pixels(1000);
        assert_ne!(second.as_ptr(), place);
        drop(first);
        let mut third = spare.pixels(900);
        assert_eq!((third.as_ptr(), third.len()), (place, 900));
        third.fill(7);
        drop(third);
        // Larger again, and not the other way round: all of it can be written to.
        let fourth = spare.pixels(1000);
        assert_eq!((fourth.as_ptr(), fourth.len()), (place, 1000));
        drop((second, fourth));
        // Too small for the next, or much too big for it.
        assert_eq!(spare.pixels(5000).len(), 5000);
        assert!(spare.pixels(20).bytes.capacity() < 100);
        // Never more than there are at a time.
        drop((0..MOST * 3).map(|_| spare.pixels(1000)).collect::<Vec<_>>());
        assert_eq!(spare.0.lock().unwrap().len(), MOST);
    }
}
