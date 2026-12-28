//! The numbers a network has learnt, out of an ONNX file. That's a protocol
//! buffer: numbered fields, each a number or bytes, which may hold fields too.

use std::collections::HashMap;

/// One file's tensors by name: the ones it calls initializers, and what its
/// constant steps give out.
pub struct Weights(HashMap<String, Vec<f32>>);

impl Weights {
    pub fn read(file: &[u8]) -> Self {
        let mut found = HashMap::new();
        for (_, graph) in fields(file).filter(|(number, _)| *number == 7) {
            for (number, bytes) in fields(graph) {
                match number {
                    1 => {
                        // A step. Its second field is what its output is called.
                        let name = fields(bytes).find(|(number, _)| *number == 2);
                        let attributes = fields(bytes).filter(|(number, _)| *number == 5);
                        let mut values = attributes.flat_map(|(_, attribute)| fields(attribute));
                        if let Some((_, name)) = name
                            && let Some((_, tensor)) = values.find(|(number, _)| *number == 5)
                        {
                            found.insert(String::from_utf8_lossy(name).into_owned(), numbers(tensor));
                        }
                    }
                    5 => {
                        if let Some((_, name)) = fields(bytes).find(|(number, _)| *number == 8) {
                            found.insert(String::from_utf8_lossy(name).into_owned(), numbers(bytes));
                        }
                    }
                    _ => {}
                }
            }
        }
        Self(found)
    }

    pub fn take(&mut self, name: &str, count: usize) -> Vec<f32> {
        let numbers = self.0.remove(name).unwrap_or_else(|| panic!("the model has no {name}"));
        assert_eq!(numbers.len(), count, "numbers in the model's {name}");
        numbers
    }
}

/// A tensor's, if it's one of floats.
fn numbers(tensor: &[u8]) -> Vec<f32> {
    let raw = fields(tensor).find(|(number, _)| *number == 9).map_or(&[][..], |(_, raw)| raw);
    raw.as_chunks().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect()
}

/// The fields that are bytes, with their numbers. Whatever isn't one ends it.
fn fields(mut bytes: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || {
        loop {
            let key = number(&mut bytes)?;
            let length = match key & 7 {
                0 => {
                    number(&mut bytes)?;
                    continue;
                }
                1 => 8,
                2 => number(&mut bytes)? as usize,
                5 => 4,
                _ => return None,
            };
            let (field, rest) = bytes.split_at_checked(length)?;
            bytes = rest;
            return Some((key >> 3, field));
        }
    })
}

/// Seven bits a byte, the lowest first, until one without the eighth.
fn number(bytes: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for shift in (0..64).step_by(7) {
        let (first, rest) = bytes.split_first()?;
        *bytes = rest;
        number |= u64::from(first & 127) << shift;
        if *first < 128 {
            return Some(number);
        }
    }
    None
}
