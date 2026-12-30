//! Short-time spectra at 50 frames per second: Hann window, frame k centred on sample
//! `round(k * rate / 50)`, zeros outside the signal. No resampler and no copy of the samples.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

/// Frames per second of all "fine" features.
pub const FPS: u32 = 50;
/// From this rate on two samples are averaged into one.
const HALVE_FROM: u32 = 32_000;
/// Samples are limited to this (full scale is 1), so that no sum in the FFT can overflow.
const LIMIT: f32 = 1e6;
/// Smaller ones are silence: subnormal numbers make an FFT many times slower.
const FLOOR: f32 = 1e-20;
/// Cancel is looked at once in so many frames.
const CANCEL_EVERY: usize = 256;

/// Mono samples as the matching hears them: not finite and all but zero ones are silence, high
/// rates are halved.
pub(crate) struct Signal<'a> {
    samples: &'a [f32],
    rate: u32,
    /// Samples averaged into one: 1 or 2.
    step: usize,
}

impl<'a> Signal<'a> {
    pub(crate) fn new(samples: &'a [f32], rate: u32) -> Signal<'a> {
        let step = if rate >= HALVE_FROM { 2 } else { 1 };
        Signal {
            samples,
            rate,
            step,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.samples.len() / self.step
    }

    /// Samples per second after halving.
    pub(crate) fn rate(&self) -> f64 {
        f64::from(self.rate) / self.step as f64
    }

    /// `rate * 50` of the halved signal, both as whole numbers.
    fn per_frame(&self) -> (u64, u64) {
        (u64::from(self.rate), u64::from(FPS) * self.step as u64)
    }

    /// Whether there is at least the time of one frame.
    pub(crate) fn lasts_a_frame(&self) -> bool {
        let (rate, per) = self.per_frame();
        self.len() as u64 * per >= rate
    }

    /// `ceil(length in frames) + 1`; `rate` must not be 0.
    pub(crate) fn frames(&self) -> usize {
        let (rate, per) = self.per_frame();
        (self.len() as u64 * per).div_ceil(rate) as usize + 1
    }

    fn centre(&self, frame: usize) -> usize {
        let (rate, per) = self.per_frame();
        ((2 * frame as u64 * rate + per) / (2 * per)) as usize
    }

    fn sample(&self, i: usize) -> f32 {
        let clean = |x: f32| {
            if x.is_finite() && x.abs() >= FLOOR {
                x.clamp(-LIMIT, LIMIT)
            } else {
                0.0
            }
        };
        if self.step == 1 {
            clean(self.samples[i])
        } else {
            (clean(self.samples[2 * i]) + clean(self.samples[2 * i + 1])) / 2.0
        }
    }
}

pub(crate) struct Stft {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
}

impl Stft {
    pub(crate) fn new(size: usize) -> Stft {
        let window = (0..size)
            .map(|i| {
                let turn = std::f64::consts::TAU * i as f64 / size as f64;
                (0.5 - 0.5 * turn.cos()) as f32
            })
            .collect();
        Stft {
            fft: RealFftPlanner::new().plan_fft_forward(size),
            window,
        }
    }

    /// Frequency of bin `k` in Hz.
    pub(crate) fn frequency(&self, k: usize, rate: f64) -> f64 {
        k as f64 * rate / self.window.len() as f64
    }

    pub(crate) fn bins(&self) -> usize {
        self.window.len() / 2 + 1
    }

    /// Calls `each` with every frame's spectrum, to be multiplied by the given factor
    /// (1 / sum of the window, as in scipy). False when cancelled.
    #[must_use]
    pub(crate) fn run(
        &self,
        signal: &Signal,
        cancel: &AtomicBool,
        mut each: impl FnMut(usize, &[Complex<f32>], f64),
    ) -> bool {
        let size = self.window.len();
        let scale = 2.0 / size as f64;
        let mut input = self.fft.make_input_vec();
        let mut output = self.fft.make_output_vec();
        let mut scratch = self.fft.make_scratch_vec();
        for frame in 0..signal.frames() {
            if frame.is_multiple_of(CANCEL_EVERY) && cancel.load(Ordering::Relaxed) {
                return false;
            }
            // The window starts half its size before the centre.
            let centre = signal.centre(frame);
            let first = (size / 2).saturating_sub(centre);
            let end = (signal.len() + size / 2).saturating_sub(centre).min(size);
            input.fill(0.0);
            let windowed = input.iter_mut().zip(&self.window).enumerate();
            for (i, (value, w)) in windowed.take(end).skip(first) {
                *value = signal.sample(centre + i - size / 2) * w;
            }
            self.fft
                .process_with_scratch(&mut input, &mut output, &mut scratch)
                .expect("the buffers are the FFT's own");
            each(frame, &output, scale);
        }
        true
    }
}
