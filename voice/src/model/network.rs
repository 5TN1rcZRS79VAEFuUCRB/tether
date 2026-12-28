//! DeepFilterNet 3, a network by Hendrik Schröter (https://arxiv.org/abs/2305.08227).
//! It hears how loud a sound's bands are, and its lower tones, and tells how
//! much of each band is voice, and how to filter each of the lower tones.

use std::sync::LazyLock;

use super::learnt::Learnt;
use super::product::{add_product, tanh};

pub const BANDS: usize = 32;
/// The lower tones: 50 Hz apart, so up to 4.8 kHz, where most of a voice is.
pub const TONES: usize = 96;
/// Over how many frames a tone's filter goes.
pub const TAPS: usize = 5;

/// How many numbers it has about each band and each tone.
const WIDTH: usize = 64;
type About = [f32; WIDTH];
/// How many numbers a layer keeps from one frame to the next.
const KEPT: usize = 256;

/// What it hears: how loud the bands are, and the tones' real and imaginary parts.
pub struct Heard {
    pub bands: [f32; BANDS],
    pub tones: [[f32; TONES]; 2],
}

/// What it says to do: how much of each band to let through, and what to take
/// of each tone in this and the last frames, the oldest first.
pub struct Said {
    pub gains: [f32; BANDS],
    pub filters: [[[f32; 2]; TAPS]; TONES],
}

/// What it remembers of the sound.
pub struct Memory {
    /// What it heard in the last three frames, the newest last. Nothing is
    /// below the first and above the last of them, so there's a zero.
    bands: [[f32; BANDS + 2]; 3],
    tones: [[[f32; TONES + 2]; 3]; 2],
    layers: [[f32; KEPT]; 5],
}

impl Memory {
    pub fn new() -> Self {
        Self { bands: [[0.; _]; _], tones: [[[0.; _]; _]; _], layers: [[0.; _]; _] }
    }
}

/// What the network has learnt.
pub struct Network {
    bands: Blend,
    bands_down: [Step; 3],
    tones: Blend,
    tones_down: Step,
    tones_in: Groups<16>,
    all_in: Groups<16>,
    all: Layer,
    all_out: Groups<32>,

    gains_in: Groups<16>,
    gains: [Layer; 2],
    gains_out: Groups<32>,
    bands_beside: [[About; 2]; 4],
    bands_up: [Step; 3],
    gain: Vec<[f32; 8]>,
    gain_more: [f32; 1],

    filters_in: Groups<32>,
    filters: [Layer; 2],
    filters_beside: Groups<16>,
    filters_out: Groups<64>,
}

impl Network {
    pub fn hear(&self, memory: &mut Memory, heard: &Heard) -> Said {
        memory.bands.rotate_left(1);
        memory.bands[2][1..=BANDS].copy_from_slice(&heard.bands);
        for (frames, new) in memory.tones.iter_mut().zip(&heard.tones) {
            frames.rotate_left(1);
            frames[2][1..=TONES].copy_from_slice(new);
        }
        // The bands: 32, 16, 8, 8.
        let bands0: [About; BANDS] = std::array::from_fn(|band| self.bands.of(&around(&memory.bands, band)));
        let bands1: [About; BANDS / 2] = std::array::from_fn(|band| self.bands_down[0].at(&bands0, band * 2));
        let bands2: [About; BANDS / 4] = std::array::from_fn(|band| self.bands_down[1].at(&bands1, band * 2));
        let bands3: [About; BANDS / 4] = std::array::from_fn(|band| self.bands_down[2].at(&bands2, band));
        // The tones: 96, 48.
        let tones0: [About; TONES] = std::array::from_fn(|tone| {
            let mut near = [0.; 18];
            near[..9].copy_from_slice(&around(&memory.tones[0], tone));
            near[9..].copy_from_slice(&around(&memory.tones[1], tone));
            self.tones.of(&near)
        });
        let tones1: [About; TONES / 2] = std::array::from_fn(|tone| self.tones_down.at(&tones0, tone * 2));
        // Both together.
        let mut all: [f32; KEPT * 2] = self.tones_in.of(tones1.as_flattened());
        for (all, bands) in all.iter_mut().zip(bands3.as_flattened()) {
            *all = all.max(0.) + bands;
        }
        let [layer, gains_layers @ .., filters_layer0, filters_layer1] = &mut memory.layers;
        self.all.hear(&positive(self.all_in.of(&all)), layer);
        let all: [f32; KEPT * 2] = positive(self.all_out.of(layer));

        // How much to let through of each band, from 8 to 16 to 32.
        let mut last: &[f32; KEPT] = &positive(self.gains_in.of(&all));
        for (gains, layer) in self.gains.iter().zip(gains_layers) {
            gains.hear(last, layer);
            last = layer;
        }
        let up: [f32; KEPT * 2] = positive(self.gains_out.of(last));
        let up: [About; BANDS / 4] = std::array::from_fn(|band| self.beside(0, &bands3[band], &up.as_chunks().0[band]));
        let up: [About; BANDS / 4] =
            std::array::from_fn(|band| self.beside(1, &bands2[band], &self.bands_up[0].at(&up, band)));
        let up: [About; BANDS / 2] =
            std::array::from_fn(|band| self.beside(2, &bands1[band], &self.bands_up[1].between(&up, band)));
        let up: [About; BANDS] =
            std::array::from_fn(|band| self.beside(3, &bands0[band], &self.bands_up[2].between(&up, band)));
        let mut parts = [[0.; 8]; BANDS + 2];
        for (parts, up) in parts[1..=BANDS].iter_mut().zip(&up) {
            add_product(&self.gain, up, parts);
        }
        let mut gains =
            std::array::from_fn(|band| parts[band][0] + parts[band + 1][1] + parts[band + 2][2] + self.gain_more[0]);
        sigmoid(&mut gains);

        // How to filter each of the lower tones.
        self.filters[0].hear(&positive(self.filters_in.of(&all)), filters_layer0);
        self.filters[1].hear(filters_layer0, filters_layer1);
        let mut both: [f32; KEPT] = self.filters_beside.of(&all);
        both.iter_mut().zip(filters_layer1).for_each(|(both, layer)| *both += *layer);
        let out: [f32; 16 * WIDTH] = self.filters_out.of(&both);
        let mut filters = [[[0.; 2]; TAPS]; TONES];
        let out = out.as_chunks::<WIDTH>().0.iter().flat_map(|group| &group[..60]);
        for (filter, out) in filters.as_flattened_mut().as_flattened_mut().iter_mut().zip(out) {
            *filter = *out;
        }
        tanh(filters.as_flattened_mut().as_flattened_mut());
        Said { gains, filters }
    }

    /// What's known of a band by now, with what was known before it was put together with others.
    fn beside(&self, step: usize, before: &About, now: &About) -> About {
        let [weights, more] = &self.bands_beside[step];
        std::array::from_fn(|n| (before[n] * weights[n] + more[n]).max(0.) + now[n])
    }

    /// There's one for every sound that's cleaned.
    pub fn get() -> &'static Self {
        static READ: LazyLock<Network> = LazyLock::new(|| {
            let mut learnt = Learnt::new();
            let network = Network::read(&mut learnt);
            assert!(learnt.is_empty());
            network
        });
        &READ
    }

    /// In the order in which `build/main.rs` puts them down.
    fn read(from: &mut Learnt) -> Self {
        Self {
            bands: Blend::read(from, 9),
            bands_down: std::array::from_fn(|_| Step::read(from)),
            tones: Blend::read(from, 18),
            tones_down: Step::read(from),
            tones_in: Groups::read(from, 32, 96),
            all_in: Groups::read(from, 16, 32),
            all: Layer::read(from),
            all_out: Groups::read(from, 16, 16),
            gains_in: Groups::read(from, 16, 32),
            gains: std::array::from_fn(|_| Layer::read(from)),
            gains_out: Groups::read(from, 16, 16),
            bands_beside: std::array::from_fn(|_| [from.numbers(), from.numbers()]),
            bands_up: std::array::from_fn(|_| Step::read(from)),
            gain: from.weights(WIDTH),
            gain_more: from.numbers(),
            filters_in: Groups::read(from, 8, 64),
            filters: std::array::from_fn(|_| Layer::read(from)),
            filters_beside: Groups::read(from, 16, 32),
            filters_out: Groups::read(from, 16, 16),
        }
    }
}

fn positive<const N: usize>(mut numbers: [f32; N]) -> [f32; N] {
    numbers.iter_mut().for_each(|number| *number = number.max(0.));
    numbers
}

/// What was heard in three frames at a place and beside it.
fn around<const N: usize>(frames: &[[f32; N]; 3], place: usize) -> [f32; 9] {
    std::array::from_fn(|n| frames[n / 3][place + n % 3])
}

/// Each output from all inputs, and never below zero.
struct Blend {
    weights: Vec<About>,
    more: About,
}

impl Blend {
    fn read(from: &mut Learnt, inputs: usize) -> Self {
        Self { weights: from.weights(inputs), more: from.numbers() }
    }

    fn of(&self, input: &[f32]) -> About {
        let mut output = self.more;
        add_product(&self.weights, input, &mut output);
        positive(output)
    }
}

/// Each number about a place with the same ones about the places beside it,
/// then all of a place's.
struct Step {
    near: [About; 3],
    blend: Blend,
}

impl Step {
    fn read(from: &mut Learnt) -> Self {
        Self { near: std::array::from_fn(|_| from.numbers()), blend: Blend::read(from, WIDTH) }
    }

    fn at(&self, places: &[About], place: usize) -> About {
        const NONE: About = [0.; WIDTH];
        let below = place.checked_sub(1).map_or(&NONE, |below| &places[below]);
        let above = places.get(place + 1).unwrap_or(&NONE);
        let [a, b, c] = &self.near;
        self.blend
            .of(&std::array::from_fn::<_, WIDTH, _>(|n| below[n] * a[n] + places[place][n] * b[n] + above[n] * c[n]))
    }

    /// The other way, from places to twice as many.
    fn between(&self, places: &[About], place: usize) -> About {
        const NONE: About = [0.; WIDTH];
        let [a, b, c] = &self.near;
        let here = &places[place / 2];
        self.blend.of(&if place.is_multiple_of(2) {
            std::array::from_fn::<_, WIDTH, _>(|n| here[n] * b[n])
        } else {
            let above = places.get(place / 2 + 1).unwrap_or(&NONE);
            std::array::from_fn(|n| here[n] * c[n] + above[n] * a[n])
        })
    }
}

/// Numbers in groups, each output from the inputs of its group.
struct Groups<const O: usize>(Vec<Vec<[f32; O]>>);

impl<const O: usize> Groups<O> {
    fn read(from: &mut Learnt, groups: usize, inputs: usize) -> Self {
        Self((0..groups).map(|_| from.weights(inputs)).collect())
    }

    fn of<const N: usize>(&self, input: &[f32]) -> [f32; N] {
        let mut outputs = [0.; N];
        let inputs = input.chunks_exact(input.len() / self.0.len());
        for (output, (weights, input)) in outputs.as_chunks_mut().0.iter_mut().zip(self.0.iter().zip(inputs)) {
            add_product(weights, input, output);
        }
        outputs
    }
}

/// A layer that remembers (a gated recurrent unit).
struct Layer {
    /// How much of what it has kept stays, and how much of it counts for
    /// what's new: from what it hears and what it has kept.
    gates: [Rows; 8],
    /// What's new, from what it hears and from what it has kept.
    heard: [Rows; 4],
    kept: [Rows; 4],
}

impl Layer {
    fn read(from: &mut Learnt) -> Self {
        Self {
            gates: std::array::from_fn(|_| Rows::read(from, KEPT * 2)),
            heard: std::array::from_fn(|_| Rows::read(from, KEPT)),
            kept: std::array::from_fn(|_| Rows::read(from, KEPT)),
        }
    }

    fn hear(&self, input: &[f32; KEPT], state: &mut [f32; KEPT]) {
        let mut both = [0.; KEPT * 2];
        both[..KEPT].copy_from_slice(input);
        both[KEPT..].copy_from_slice(state);
        let mut gates: [f32; KEPT * 2] = each(&self.gates, &both);
        sigmoid(&mut gates);
        let (stays, counts) = gates.split_at(KEPT);
        let mut new: [f32; KEPT] = each(&self.heard, input);
        let kept: [f32; KEPT] = each(&self.kept, state);
        for (new, (kept, counts)) in new.iter_mut().zip(kept.iter().zip(counts)) {
            *new += counts * kept;
        }
        tanh(&mut new);
        for (state, (stays, new)) in state.iter_mut().zip(stays.iter().zip(new)) {
            *state = new + stays * (*state - new);
        }
    }
}

/// Some of a layer's outputs, each from all inputs, with the weights as small
/// whole numbers: these are most of what the network has learnt, and getting
/// them out of memory each time is what takes the longest.
struct Rows {
    /// What each input's and each output's weights are to be multiplied by.
    inputs: Vec<f32>,
    outputs: About,
    more: About,
    weights: &'static [[i8; WIDTH]],
}

impl Rows {
    fn read(from: &mut Learnt, inputs: usize) -> Self {
        let scales = from.weights(inputs).into_iter().map(|[scale]| scale);
        Self { inputs: scales.collect(), outputs: from.numbers(), more: from.numbers(), weights: from.small(inputs) }
    }

    fn of(&self, input: &[f32], output: &mut About) {
        let mut scaled = [0.; KEPT * 2];
        let scaled = &mut scaled[..input.len()];
        for (scaled, (input, scale)) in scaled.iter_mut().zip(input.iter().zip(&self.inputs)) {
            *scaled = input * scale;
        }
        add_product(self.weights, scaled, output);
        for (output, (scale, more)) in output.iter_mut().zip(self.outputs.iter().zip(&self.more)) {
            *output = *output * scale + more;
        }
    }
}

/// Every part of the outputs from the same inputs.
fn each<const N: usize>(rows: &[Rows], input: &[f32]) -> [f32; N] {
    let mut outputs = [0.; N];
    for (output, rows) in outputs.as_chunks_mut().0.iter_mut().zip(rows) {
        rows.of(input, output);
    }
    outputs
}

fn sigmoid(numbers: &mut [f32]) {
    numbers.iter_mut().for_each(|number| *number *= 0.5);
    tanh(numbers);
    numbers.iter_mut().for_each(|number| *number = 0.5 + 0.5 * *number);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What DeepFilterNet's own program says after the same 40 frames: about
    /// all bands, and about a few of the lower tones.
    #[rustfmt::skip]
    const GAINS: [f32; BANDS] = [
        0.3925, 0.3477, 0.6794, 0.0227, 0.0714, 0.1099, 0.2391, 0.1622,
        0.0864, 0.3432, 0.3505, 0.4071, 0.4482, 0.3291, 0.278, 0.1291,
        0.1257, 0.1365, 0.2127, 0.2474, 0.3386, 0.1516, 0.1581, 0.2689,
        0.2936, 0.4854, 0.5147, 0.7102, 0.8491, 0.9424, 0.9452, 0.9657,
    ];
    #[rustfmt::skip]
    const FILTERS: [(usize, [f32; TAPS * 2]); 4] = [
        (4, [0.0399, 0.0697, 0.1352, 0.0618, 0.278, -0.0092, 0.1025, -0.0755, 0.0417, -0.0531]),
        (10, [-0.0156, 0.0011, 0.0458, 0.058, 0.2528, -0.0034, 0.0436, -0.0441, -0.0127, 0.0004]),
        (26, [0.0014, -0.0019, -0.0009, 0.0082, 0.0553, -0.001, -0.0028, -0.0122, -0.0009, 0.0008]),
        (90, [0.0004, 0., -0.0009, -0.0015, 0.0554, 0., -0.0012, 0.001, 0.0003, 0.0001]),
    ];

    #[test]
    fn it_says_what_the_original_says() {
        let mut memory = Memory::new();
        let said = (0..40).map(|frame| {
            let wave = |n: usize, step: f32, turn: f32| (n as f32 * step + frame as f32 * turn).sin();
            let bands = std::array::from_fn(|n| 0.7 * wave(n, 0.3, 0.1));
            let tones = [0.4, 0.9].map(|turn| std::array::from_fn(|n| 0.3 * wave(n, 2.1, turn)));
            Network::get().hear(&mut memory, &Heard { bands, tones })
        });
        let said = said.last().unwrap();
        for (band, (gain, original)) in said.gains.iter().zip(GAINS).enumerate() {
            assert!((gain - original).abs() < 0.02, "band {band}: {gain}, not {original}");
        }
        for (tone, original) in FILTERS {
            let filter = said.filters[tone].as_flattened();
            let near = filter.iter().zip(original).all(|(part, original)| (part - original).abs() < 0.01);
            assert!(near, "tone {tone}: {filter:?}, not {original:?}");
        }
    }
}
