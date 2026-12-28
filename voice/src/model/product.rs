//! What nearly all of the network's work comes down to: numbers times weights.

#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

/// Adds to each output every input times its weight for it. The weights of the
/// first input come first, one for each output.
pub fn add_product<W: Weight, const O: usize>(weights: &[[W; O]], input: &[f32], output: &mut [f32; O]) {
    assert_eq!(weights.len(), input.len());
    #[cfg(target_arch = "x86_64")]
    if fast::there() {
        // SAFETY: this processor can do it.
        return unsafe { fast::add_product(weights, input, output) };
    }
    add_one_by_one(weights, input, output);
}

fn add_one_by_one<W: Weight, const O: usize>(weights: &[[W; O]], input: &[f32], output: &mut [f32; O]) {
    for (weights, input) in weights.iter().zip(input) {
        for (output, weight) in output.iter_mut().zip(weights) {
            *output += weight.number() * input;
        }
    }
}

/// A weight, or a small whole number in place of one.
pub trait Weight: Copy {
    fn number(self) -> f32;

    /// Eight weights from here on, as numbers.
    ///
    /// # Safety
    /// They have to be there, and the processor has to know AVX2.
    #[cfg(target_arch = "x86_64")]
    unsafe fn eight(at: *const Self) -> __m256;
}

impl Weight for f32 {
    fn number(self) -> f32 {
        self
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    unsafe fn eight(at: *const Self) -> __m256 {
        unsafe { _mm256_loadu_ps(at) }
    }
}

impl Weight for i8 {
    fn number(self) -> f32 {
        f32::from(self)
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    unsafe fn eight(at: *const Self) -> __m256 {
        unsafe { _mm256_cvtepi32_ps(_mm256_cvtepi8_epi32(_mm_loadl_epi64(at.cast()))) }
    }
}

/// To within a millionth.
pub fn tanh(numbers: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    if fast::there() {
        // SAFETY: this processor can do it.
        return unsafe { fast::tanh(numbers) };
    }
    tanh_of(numbers);
}

#[inline(always)]
fn tanh_of(numbers: &mut [f32]) {
    for number in numbers {
        let x = number.clamp(-8.5, 8.5);
        let y = x * x;
        let above = (((-5.451_057e-9 * y + 6.751_658_4e-6) * y + 2.638_748_4e-3) * y + 0.126_540_74) * y + 0.999_998_5;
        let below = ((1.895_125_3e-4 * y + 2.260_053_7e-2) * y + 0.459_868_72) * y + 1.;
        *number = x * above / below;
    }
}

/// The same with AVX2, which computers have had since about 2013: many times
/// as fast.
#[cfg(target_arch = "x86_64")]
mod fast {
    use super::*;

    pub fn there() -> bool {
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
    }

    #[target_feature(enable = "avx2,fma")]
    pub fn add_product<W: Weight, const O: usize>(weights: &[[W; O]], input: &[f32], output: &mut [f32; O]) {
        const { assert!(O.is_multiple_of(8) && O <= 64) };
        // SAFETY: eight at a time of `O`, which is as long as `output` and each of `weights` are.
        unsafe {
            let mut sums = [_mm256_setzero_ps(); 8];
            for (n, sum) in sums.iter_mut().take(O / 8).enumerate() {
                *sum = _mm256_loadu_ps(output.as_ptr().add(n * 8));
            }
            for (weights, input) in weights.iter().zip(input) {
                let input = _mm256_set1_ps(*input);
                for (n, sum) in sums.iter_mut().take(O / 8).enumerate() {
                    *sum = _mm256_fmadd_ps(W::eight(weights.as_ptr().add(n * 8)), input, *sum);
                }
            }
            for (n, sum) in sums.iter().take(O / 8).enumerate() {
                _mm256_storeu_ps(output.as_mut_ptr().add(n * 8), *sum);
            }
        }
    }

    #[target_feature(enable = "avx2,fma")]
    pub fn tanh(numbers: &mut [f32]) {
        tanh_of(numbers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_tanh_to_a_millionth() {
        let numbers: Vec<f32> = (-12_000..=12_000).map(|n| n as f32 / 1_000.).collect();
        let (mut found, mut slowly) = (numbers.clone(), numbers.clone());
        tanh(&mut found);
        tanh_of(&mut slowly);
        for (number, (found, slowly)) in numbers.iter().zip(found.iter().zip(&slowly)) {
            let right = f64::from(*number).tanh();
            assert!((f64::from(*found) - right).abs() < 1e-6, "{found} for {number}");
            assert!((f64::from(*slowly) - right).abs() < 1e-6, "{slowly} for {number}");
        }
    }

    #[test]
    fn it_is_the_same_without_avx2() {
        fn compare<W: Weight, const O: usize>(weight: fn(f32) -> W) {
            let mut random = 1u32;
            let mut random = || {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (random >> 8) as f32 / (1 << 23) as f32 - 1.
            };
            let weights: Vec<[W; O]> = (0..96).map(|_| std::array::from_fn(|_| weight(random()))).collect();
            let input: [f32; 96] = std::array::from_fn(|_| random());
            let before: [f32; O] = std::array::from_fn(|_| random());
            let (mut found, mut slowly) = (before, before);
            add_product(&weights, &input, &mut found);
            add_one_by_one(&weights, &input, &mut slowly);
            let largest = slowly.iter().fold(0f32, |largest, number| largest.max(number.abs()));
            for (found, slowly) in found.iter().zip(&slowly) {
                assert!((found - slowly).abs() < largest * 1e-5, "{found} and {slowly} of {O}");
            }
        }
        compare::<f32, 8>(|weight| weight);
        compare::<f32, 16>(|weight| weight);
        compare::<f32, 32>(|weight| weight);
        compare::<f32, 64>(|weight| weight);
        compare::<i8, 64>(|weight| (weight * 127.) as i8);
    }
}
