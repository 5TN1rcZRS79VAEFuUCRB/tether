//! What the network has learnt: tables of numbers, one after the other, as
//! `build/main.rs` put them down.

pub struct Learnt(&'static [u8]);

impl Learnt {
    pub fn new() -> Self {
        Self(include_bytes!(concat!(env!("OUT_DIR"), "/learnt")))
    }

    fn take(&mut self, count: usize) -> &'static [u8] {
        self.0.split_off(..count).expect("as many as the build put down")
    }

    pub fn numbers<const N: usize>(&mut self) -> [f32; N] {
        let bytes = self.take(N * 4).as_chunks().0;
        std::array::from_fn(|n| f32::from_le_bytes(bytes[n]))
    }

    /// Each input's weights for all outputs.
    pub fn weights<const O: usize>(&mut self, inputs: usize) -> Vec<[f32; O]> {
        (0..inputs).map(|_| self.numbers()).collect()
    }

    /// The same, as small whole numbers. They stay where they are.
    pub fn small<const O: usize>(&mut self, inputs: usize) -> &'static [[i8; O]] {
        let bytes = self.take(inputs * O);
        // SAFETY: any byte is one of these too, and they can lie anywhere.
        unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast(), inputs) }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
