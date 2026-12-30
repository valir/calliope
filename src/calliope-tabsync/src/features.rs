//! What is compared: per group and frame the pitch classes that sound, the notes that start and
//! the drum hits, made from the recording ([`AudioFeatures`]) and from the tab ([`tab_features`]).

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::events::{Group, Tab};
use crate::stft::{Signal, Stft, FPS};

/// The groups with a pitch, in the order of [`Features::pitched`].
pub const PITCHED: [Group; 3] = [Group::Guitar, Group::Bass, Group::Rest];
/// Fine frames in one coarse frame.
pub const COARSE_STEP: usize = 10;

/// Longer recordings are refused.
const MAX_AUDIO_SECONDS: u64 = 20 * 60;
const CHROMA_WINDOW: usize = 4096;
const ONSET_WINDOW: usize = 2048;
const DRUM_WINDOW: usize = 1024;
/// Highest and lowest frequency of the drum bands: kick, snare and toms, cymbals.
const DRUM_BANDS: [(f64, f64); 3] = [(30.0, 120.0), (150.0, 3000.0), (5000.0, 11000.0)];
/// Frames an onset lasts.
const DECAY_FRAMES: usize = 6;
/// A group of the tab with fewer notes is not compared.
const MIN_NOTES: usize = 8;
/// A note is followed for this long; by then it is down to 2e-9.
const MAX_NOTE_SECONDS: u32 = 30;
/// Lowest semitone of the [`Tones`] and how many there are: MIDI keys 24 to 107.
pub(crate) const TONE_LOW: u32 = 24;
pub(crate) const TONES: usize = 84;
/// [`Tones`] are kept as `(L - TONE_FLOOR) * TONE_STEPS` in 2 bytes.
const TONE_FLOOR: f64 = -4.0;
const TONE_STEPS: f64 = 4096.0;

/// The energy of every semitone per fine frame, for the notes that are not heard (guitar and
/// bass): `L = log10(1e-4 + band energy / (P95(frame energy) / 200))`, window 4096.
/// Ten minutes take 5 MB per group.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tones(Vec<[u16; TONES]>);

impl Tones {
    pub(crate) fn frames(&self) -> usize {
        self.0.len()
    }

    /// `L` of semitone `TONE_LOW + k` in frame `t`.
    pub(crate) fn at(&self, t: usize, k: usize) -> f64 {
        f64::from(self.0[t][k]) / TONE_STEPS + TONE_FLOOR
    }
}

/// Collected while the chroma's spectra are made, then made into [`Tones`].
struct Bands {
    /// Bins `from..to` of every semitone.
    bins: Vec<(usize, usize)>,
    energy: Vec<[f32; TONES]>,
    /// Energy of all bins, per frame.
    total: Vec<f64>,
}

impl Bands {
    fn new(stft: &Stft, rate: f64) -> Bands {
        let frequency = |key: f64| 440.0 * ((key - 69.0) / 12.0).exp2();
        let bins = (0..TONES)
            .map(|k| {
                let key = f64::from(TONE_LOW) + k as f64;
                let (low, high) = (frequency(key - 0.5), frequency(key + 0.5));
                let from = (0..stft.bins()).find(|&b| stft.frequency(b, rate) > low);
                let from = from.unwrap_or(stft.bins());
                let to = (from..stft.bins())
                    .find(|&b| stft.frequency(b, rate) > high)
                    .unwrap_or(stft.bins());
                if to > from {
                    return (from, to);
                }
                // No bin in the band: the one nearest to the semitone.
                let off = |b: usize| (stft.frequency(b, rate) - frequency(key)).abs();
                let nearest = (0..stft.bins())
                    .min_by(|&a, &b| off(a).total_cmp(&off(b)))
                    .unwrap_or(0);
                (nearest, nearest + 1)
            })
            .collect();
        Bands {
            bins,
            energy: Vec::new(),
            total: Vec::new(),
        }
    }

    fn add(&mut self, power: &[f64]) {
        self.total.push(power.iter().sum());
        self.energy.push(std::array::from_fn(|k| {
            let (from, to) = self.bins[k];
            power[from..to].iter().sum::<f64>() as f32
        }));
    }

    /// `None` when at least 95 % of the frames are silent.
    fn tones(mut self) -> Option<Tones> {
        let reference = percentile(&mut self.total, 95.0) / 200.0;
        if reference <= 0.0 {
            return None;
        }
        Some(Tones(
            self.energy
                .into_iter()
                .map(|row| {
                    row.map(|e| {
                        let level = (1e-4 + f64::from(e) / reference).log10();
                        ((level - TONE_FLOOR) * TONE_STEPS).round() as u16
                    })
                })
                .collect(),
        ))
    }
}

/// One pitched group, one entry per frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pitched {
    /// Pitch classes (0 = C), length 1 where something sounds.
    pub chroma: Vec<[f32; 12]>,
    /// 1 where the group sounds, else 0; in coarse frames the share of such frames.
    pub active: Vec<f32>,
    /// Starting notes per pitch class, 0 to 1.
    pub onsets: Vec<[f32; 12]>,
}

/// Features of a recording or of a tab. All present parts have at least `frames` entries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Features {
    pub frames: usize,
    /// In the order of [`PITCHED`]; `None` when the group is absent.
    pub pitched: [Option<Pitched>; 3],
    /// Hits in the three drum bands, 0 to 1.
    pub drums: Option<Vec<[f32; 3]>>,
}

impl Features {
    /// A pitched group; `None` for [`Group::Drums`] and absent groups.
    pub fn group(&self, group: Group) -> Option<&Pitched> {
        self.pitched[PITCHED.iter().position(|&g| g == group)?].as_ref()
    }

    /// The frames the matching looks at, `step` of these in one ([`COARSE_STEP`] for the coarse
    /// pass, 1 for the fine one): chroma = mean of (chroma x active) at length 1, active = mean,
    /// onsets and drums = maximum. A rest of less than `step` frames at the end is left out.
    pub fn packed(&self, step: usize) -> Features {
        let step = step.max(1);
        let frames = self.frames / step;
        let pitched = std::array::from_fn(|g| {
            let p = self.pitched[g].as_ref()?;
            let mut out = Pitched::default();
            for i in 0..frames {
                let range = i * step..(i + 1) * step;
                let mut sum = [0.0f32; 12];
                let mut active = 0.0;
                for t in range.clone() {
                    for (s, c) in sum.iter_mut().zip(p.chroma[t]) {
                        *s += c * p.active[t];
                    }
                    active += p.active[t];
                }
                let mean = sum.map(|s| s / step as f32);
                let norm = mean.iter().map(|m| m * m).sum::<f32>().sqrt().max(1e-6);
                out.chroma.push(mean.map(|m| m / norm));
                out.active.push(active / step as f32);
                out.onsets.push(maximum(&p.onsets[range]));
            }
            Some(out)
        });
        let drums = self.drums.as_ref().map(|d| {
            (0..frames)
                .map(|i| maximum(&d[i * step..(i + 1) * step]))
                .collect()
        });
        Features {
            frames,
            pitched,
            drums,
        }
    }
}

/// Column-wise maximum of values that are 0 or more.
fn maximum<const N: usize>(rows: &[[f32; N]]) -> [f32; N] {
    rows.iter().fold([0.0; N], |mut most, row| {
        for (m, &v) in most.iter_mut().zip(row) {
            *m = m.max(v);
        }
        most
    })
}

/// Why [`AudioFeatures::add`] took nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddError {
    Cancelled,
    /// More than 20 minutes.
    TooLong,
    /// A sample rate of 0.
    Rate,
}

impl fmt::Display for AddError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AddError::Cancelled => "Cancelled.",
            AddError::TooLong => "The recording is longer than 20 minutes.",
            AddError::Rate => "The recording has no sample rate.",
        })
    }
}

impl std::error::Error for AddError {}

/// The work was given up because the cancel flag was set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

/// Features of the recording, made group by group. The samples are not kept. Ten minutes with
/// all groups take 20 MB, half of it the semitone spectra of guitar and bass.
#[derive(Debug, Clone, Default)]
pub struct AudioFeatures {
    features: Features,
    /// Of the guitar and the bass, in the order of [`PITCHED`].
    tones: [Option<Tones>; 2],
    full_audio: bool,
}

impl AudioFeatures {
    /// For a recording with stems.
    pub fn new() -> AudioFeatures {
        AudioFeatures::default()
    }

    /// For a recording without stems: the caller [`add`](Self::add)s the full audio for every
    /// group. The matching then asks for other limits to accept a tab (plan 2.5).
    pub fn of_full_audio() -> AudioFeatures {
        AudioFeatures {
            full_audio: true,
            ..AudioFeatures::default()
        }
    }

    pub fn is_full_audio(&self) -> bool {
        self.full_audio
    }

    /// Takes the mono samples of what `group` is compared with: its stem (for [`Group::Rest`]
    /// vocals + other + piano added up by the caller), or the full audio. A silent or very short
    /// signal leaves the group absent. A second call for a group replaces the first; after an
    /// error nothing has changed.
    pub fn add(
        &mut self,
        group: Group,
        samples: &[f32],
        rate: u32,
        cancel: &AtomicBool,
    ) -> Result<(), AddError> {
        if rate == 0 {
            return Err(AddError::Rate);
        }
        if samples.len() as u64 > MAX_AUDIO_SECONDS * u64::from(rate) {
            return Err(AddError::TooLong);
        }
        let signal = Signal::new(samples, rate);
        let heard = signal.lasts_a_frame();
        match PITCHED.iter().position(|&g| g == group) {
            Some(at) => {
                let (features, tones) = if heard {
                    pitched(&signal, group == Group::Bass, at < self.tones.len(), cancel)?
                } else {
                    (None, None)
                };
                self.features.pitched[at] = features;
                if let Some(kept) = self.tones.get_mut(at) {
                    *kept = tones;
                }
            }
            None => {
                self.features.drums = if heard { drums(&signal, cancel)? } else { None };
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(AddError::Cancelled);
        }
        self.count_frames();
        Ok(())
    }

    /// Cuts all groups to the length of the shortest one. Call after the last [`add`](Self::add).
    pub fn finish(&mut self) {
        let n = self.features.frames;
        for p in self.features.pitched.iter_mut().flatten() {
            cut(&mut p.chroma, n);
            cut(&mut p.active, n);
            cut(&mut p.onsets, n);
        }
        if let Some(d) = &mut self.features.drums {
            cut(d, n);
        }
        for t in self.tones.iter_mut().flatten() {
            cut(&mut t.0, n);
        }
    }

    pub(crate) fn tones(&self, group: Group) -> Option<&Tones> {
        let at = PITCHED.iter().position(|&g| g == group)?;
        self.tones.get(at)?.as_ref()
    }

    pub fn features(&self) -> &Features {
        &self.features
    }

    fn count_frames(&mut self) {
        let f = &self.features;
        let shortest = f
            .pitched
            .iter()
            .flatten()
            .map(|p| p.active.len())
            .chain(f.drums.as_ref().map(Vec::len))
            .min();
        self.features.frames = shortest.unwrap_or(0);
    }
}

fn cut<T>(v: &mut Vec<T>, n: usize) {
    v.truncate(n);
    v.shrink_to_fit();
}

/// Energy per pitch class and frame, of the bins between `low` and `high` Hz.
fn energies(
    signal: &Signal,
    size: usize,
    (low, high): (f64, f64),
    mut bands: Option<&mut Bands>,
    cancel: &AtomicBool,
) -> Result<Vec<[f64; 12]>, AddError> {
    let stft = Stft::new(size);
    let classes: Vec<(usize, usize)> = (0..stft.bins())
        .filter_map(|k| {
            let f = stft.frequency(k, signal.rate());
            (f > low && f < high).then(|| {
                let key = (12.0 * (f / 440.0).log2() + 69.0).round_ties_even();
                (k, (key as i64).rem_euclid(12) as usize)
            })
        })
        .collect();
    let mut out = Vec::with_capacity(signal.frames());
    let mut power = Vec::new();
    let done = stft.run(signal, cancel, |_, spectrum, scale| {
        let mut e = [0.0f64; 12];
        for &(k, class) in &classes {
            let (re, im) = (f64::from(spectrum[k].re), f64::from(spectrum[k].im));
            e[class] += (re * re + im * im) * scale * scale;
        }
        out.push(e);
        if let Some(bands) = bands.as_deref_mut() {
            power.clear();
            power.extend(spectrum.iter().map(|c| {
                let (re, im) = (f64::from(c.re), f64::from(c.im));
                (re * re + im * im) * scale * scale
            }));
            bands.add(&power);
        }
    });
    done.then_some(out).ok_or(AddError::Cancelled)
}

/// `None` when the signal is silent. With `judged` the [`Tones`] too.
fn pitched(
    signal: &Signal,
    bass: bool,
    judged: bool,
    cancel: &AtomicBool,
) -> Result<(Option<Pitched>, Option<Tones>), AddError> {
    let range = if bass { (60.0, 1000.0) } else { (75.0, 2500.0) };

    let mut bands = judged.then(|| Bands::new(&Stft::new(CHROMA_WINDOW), signal.rate()));
    let classes = energies(signal, CHROMA_WINDOW, range, bands.as_mut(), cancel)?;
    let total: Vec<f64> = classes.iter().map(|c| c.iter().sum()).collect();
    let loud = percentile(&mut total.clone(), 95.0);
    if loud <= 0.0 {
        return Ok((None, None));
    }
    let tones = bands.and_then(Bands::tones);
    let chroma = classes
        .iter()
        .zip(&total)
        .map(|(c, e)| {
            let norm = e.sqrt().max(1e-9);
            c.map(|v| (v.sqrt() / norm) as f32)
        })
        .collect();
    let active = total
        .iter()
        .map(|&e| f32::from(u8::from(e > 0.001 * loud)))
        .collect();
    drop(classes);

    // The rise of each pitch class in a shorter window, against the same loudness.
    let classes = energies(signal, ONSET_WINDOW, range, None, cancel)?;
    let mut before = None;
    let mut rise: Vec<[f64; 12]> = classes
        .iter()
        .map(|c| {
            let now = c.map(|v| (1000.0 * v / loud).ln_1p());
            let last = before.replace(now).unwrap_or(now);
            std::array::from_fn(|k| (now[k] - last[k]).max(0.0))
        })
        .collect();
    drop(classes);
    let floor = percentile(&mut rise.as_flattened().to_vec(), 70.0);
    for v in rise.as_flattened_mut() {
        if *v < floor {
            *v = 0.0;
        }
    }
    let mut most: Vec<f64> = rise
        .iter()
        .map(|r| r.iter().fold(0.0, |a: f64, &b| a.max(b)))
        .collect();
    let scale = percentile(&mut most, 95.0);
    let rise: Vec<[f32; 12]> = rise
        .iter()
        .map(|r| r.map(|v| over(v, scale).min(f64::from(f32::MAX)) as f32))
        .collect();
    let mut onsets = decay(&rise);
    for v in onsets.as_flattened_mut() {
        *v = v.min(1.0);
    }
    let features = Pitched {
        chroma,
        active,
        onsets,
    };
    Ok((Some(features), tones))
}

/// `value / by` for values of 0 or more, where nothing over nothing is nothing.
fn over(value: f64, by: f64) -> f64 {
    if value > 0.0 {
        value / by
    } else {
        0.0
    }
}

/// `None` when nothing is heard in any band.
fn drums(signal: &Signal, cancel: &AtomicBool) -> Result<Option<Vec<[f32; 3]>>, AddError> {
    let stft = Stft::new(DRUM_WINDOW);
    let bins: [Vec<usize>; 3] = DRUM_BANDS.map(|(low, high)| {
        (0..stft.bins())
            .filter(|&k| {
                let f = stft.frequency(k, signal.rate());
                f > low && f < high
            })
            .collect()
    });
    let frames = signal.frames();
    // Magnitudes of each band, frame after frame.
    let mut bands: [Vec<f32>; 3] =
        std::array::from_fn(|b| Vec::with_capacity(frames * bins[b].len()));
    let done = stft.run(signal, cancel, |_, spectrum, scale| {
        for (band, bins) in bands.iter_mut().zip(&bins) {
            band.extend(bins.iter().map(|&k| {
                let (re, im) = (f64::from(spectrum[k].re), f64::from(spectrum[k].im));
                (re.hypot(im) * scale) as f32
            }));
        }
    });
    if !done {
        return Err(AddError::Cancelled);
    }

    let mut out = vec![[0.0f32; 3]; frames];
    let mut heard = false;
    for (b, band) in bands.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(AddError::Cancelled);
        }
        let width = bins[b].len();
        let top = band.iter().fold(0.0, |a: f32, &v| a.max(v));
        if top <= 0.0 {
            continue;
        }
        heard = true;
        let mut reference = percentile(&mut band.clone(), 99.0);
        // Less than 1 % of the values are not silent (a few hits in digital silence).
        if reference <= 0.0 {
            reference = top;
        }
        let level = |v: f32| (100.0 * f64::from(v) / f64::from(reference)).ln_1p();
        let mut rise = vec![0.0f64; frames];
        let mut before: Vec<f64> = band[..width].iter().map(|&v| level(v)).collect();
        for (t, frame) in band.chunks_exact(width).enumerate() {
            for (last, &v) in before.iter_mut().zip(frame) {
                let now = level(v);
                rise[t] += (now - *last).max(0.0);
                *last = now;
            }
        }
        drop(band);
        let scale = percentile(&mut rise.clone(), 97.0);
        for (row, v) in out.iter_mut().zip(rise) {
            let hit = over(v, scale).min(1.0) as f32;
            row[b] = if hit < 0.25 { 0.0 } else { hit };
        }
    }
    Ok(heard.then_some(out))
}

/// `out[t] = max over i = 0..5 of rows[t - i] * exp(-i / 2.5)`.
fn decay<const N: usize>(rows: &[[f32; N]]) -> Vec<[f32; N]> {
    let weights: [f32; DECAY_FRAMES] = std::array::from_fn(|i| (-(i as f64) / 2.5).exp() as f32);
    (0..rows.len())
        .map(|t| {
            let mut out = [0.0f32; N];
            for (i, w) in weights.iter().enumerate().take(t + 1) {
                for (o, v) in out.iter_mut().zip(rows[t - i]) {
                    *o = o.max(v * w);
                }
            }
            out
        })
        .collect()
}

/// Percentile as numpy's default (linear between the two nearest ranks). Reorders the values;
/// 0 for none.
fn percentile<T: Copy + Into<f64> + FromF64>(values: &mut [T], percent: f64) -> T {
    if values.is_empty() {
        return T::from_f64(0.0);
    }
    let rank = percent / 100.0 * (values.len() - 1) as f64;
    let low = rank.floor() as usize;
    let order = |a: &T, b: &T| (*a).into().total_cmp(&(*b).into());
    let (_, &mut a, above) = values.select_nth_unstable_by(low, order);
    let b = above.iter().copied().min_by(order).unwrap_or(a);
    let (a, b) = (a.into(), b.into());
    T::from_f64(a + (b - a) * (rank - low as f64))
}

trait FromF64 {
    fn from_f64(value: f64) -> Self;
}

impl FromF64 for f64 {
    fn from_f64(value: f64) -> f64 {
        value
    }
}

impl FromF64 for f32 {
    fn from_f64(value: f64) -> f32 {
        value as f32
    }
}

/// Features of the tab on its own time: at the file's tempo times `tempo` (taken as 1 when not
/// finite or not above 0; limited to 0.1 to 10), with `shift` semitones added to every pitch.
pub fn tab_features(
    tab: &Tab,
    tempo: f64,
    shift: i32,
    cancel: &AtomicBool,
) -> Result<Features, Cancelled> {
    let tempo = if tempo.is_finite() && tempo > 0.0 {
        tempo.clamp(0.1, 10.0)
    } else {
        1.0
    };
    let fps = f64::from(FPS);
    let seconds = |tick: u32| tab.seconds(tick) / tempo;
    let frames = (tab.duration() / tempo * fps) as usize + 2;
    let frame = |tick: u32| (seconds(tick) * fps).round_ties_even() as usize;
    // Weight of a note so many frames after its start.
    let fade: Vec<f64> = (0..(MAX_NOTE_SECONDS * FPS) as usize)
        .map(|i| (-(i as f64) / fps / 1.5).exp())
        .collect();
    let lanes: Vec<(u32, Group)> = tab
        .lanes()
        .iter()
        .map(|l| (l.index, Group::of(l)))
        .collect();
    let group_of = |lane: u32| lanes.iter().find(|l| l.0 == lane).map(|l| l.1);
    let notes_of = |group: Group| {
        tab.notes()
            .iter()
            .filter(move |n| group_of(n[3]) == Some(group))
    };
    let stop = |i: usize| {
        if i.is_multiple_of(256) && cancel.load(Ordering::Relaxed) {
            Err(Cancelled)
        } else {
            Ok(())
        }
    };

    let mut out = Features {
        frames,
        ..Features::default()
    };
    for (at, &group) in PITCHED.iter().enumerate() {
        stop(0)?;
        if notes_of(group).nth(MIN_NOTES - 1).is_none() {
            continue;
        }
        let mut sum = vec![[0.0f64; 12]; frames];
        let mut starts = vec![[0.0f32; 12]; frames];
        for (i, &[tick, length, key, _]) in notes_of(group).enumerate() {
            stop(i)?;
            let class = (i64::from(key) + i64::from(shift)).rem_euclid(12) as usize;
            let from = frame(tick).min(frames - 1);
            let to = frame(tick + length).min(frames).max(from + 1);
            for (row, w) in sum[from..to].iter_mut().zip(&fade) {
                row[class] += w;
                row[(class + 7) % 12] += 0.2 * w;
            }
            starts[from][class] = 1.0;
        }
        out.pitched[at] = Some(Pitched {
            chroma: sum
                .iter()
                .map(|row| {
                    let norm = row.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-9);
                    row.map(|v| (v / norm) as f32)
                })
                .collect(),
            active: sum
                .iter()
                .map(|row| f32::from(u8::from(row.iter().sum::<f64>() > 0.05)))
                .collect(),
            onsets: decay(&starts),
        });
    }
    stop(0)?;
    if notes_of(Group::Drums).nth(MIN_NOTES - 1).is_some() {
        let mut starts = vec![[0.0f32; 3]; frames];
        for &[tick, _, key, _] in notes_of(Group::Drums) {
            let band = match key {
                35 | 36 => 0,
                37..=41 | 43 | 45 | 47 | 48 | 50 => 1,
                _ => 2,
            };
            starts[frame(tick).min(frames - 1)][band] = 1.0;
        }
        out.drums = Some(decay(&starts));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::events::{Lane, TabEvents, TICKS_PER_QUARTER};

    const ALL: [Group; 4] = [Group::Guitar, Group::Bass, Group::Rest, Group::Drums];

    fn go() -> AtomicBool {
        AtomicBool::new(false)
    }

    /// Silence, with `frequency` Hz from `from` to `to` seconds.
    fn tone(rate: u32, seconds: f64, frequency: f64, from: f64, to: f64) -> Vec<f32> {
        (0..(seconds * f64::from(rate)) as usize)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                if t >= from && t < to {
                    (0.5 * (std::f64::consts::TAU * frequency * t).sin()) as f32
                } else {
                    0.0
                }
            })
            .collect()
    }

    fn noise(n: usize) -> Vec<f32> {
        let mut x = 1u32;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 8) as f32 / (1u32 << 23) as f32 - 1.0
            })
            .collect()
    }

    fn all_finite(f: &Features) -> bool {
        f.pitched.iter().flatten().all(|p| {
            p.chroma
                .as_flattened()
                .iter()
                .chain(&p.active)
                .chain(p.onsets.as_flattened())
                .all(|v| v.is_finite())
        }) && f
            .drums
            .iter()
            .all(|d| d.as_flattened().iter().all(|v| v.is_finite()))
    }

    #[test]
    fn a_440_hz_tone_is_an_a_where_it_sounds() {
        for rate in [22_050, 44_100, 48_000] {
            let samples = tone(rate, 4.0, 440.0, 1.0, 3.0);
            for group in PITCHED {
                let mut audio = AudioFeatures::new();
                audio.add(group, &samples, rate, &go()).unwrap();
                audio.finish();
                let f = audio.features();
                assert_eq!(f.frames, 201);
                let p = f.group(group).unwrap();
                // The window of 4096 reaches about 0.1 s to each side.
                for t in 0..f.frames {
                    if (55..=145).contains(&t) {
                        assert_eq!(p.active[t], 1.0, "{rate} {group:?} {t}");
                        let c = p.chroma[t];
                        assert!(c[9] > 0.95, "{rate} {group:?} {t}: {c:?}");
                    } else if !(45..=155).contains(&t) {
                        assert_eq!(p.active[t], 0.0, "{rate} {group:?} {t}");
                    }
                }
                // Its start is an onset.
                assert!(p.onsets.iter().take(44).all(|o| o[9] == 0.0));
                assert!((46..=54).any(|t| p.onsets[t][9] == 1.0));
                assert!(all_finite(f));
            }
        }
    }

    #[test]
    fn a_click_at_one_second_is_in_frame_50() {
        for rate in [44_100, 48_000, 22_050] {
            for seconds in [2, 30] {
                let mut samples = vec![0.0f32; seconds * rate as usize];
                // Two samples, so that halving cannot lose it.
                samples[rate as usize..][..2].fill(1.0);
                let mut audio = AudioFeatures::new();
                audio.add(Group::Drums, &samples, rate, &go()).unwrap();
                let drums = audio.features().drums.as_ref().unwrap();
                for band in 0..3 {
                    let most = drums.iter().fold(0.0, |a: f32, d| a.max(d[band]));
                    // The lowest band has four bins: it must still have seen the click.
                    assert_eq!(most, 1.0, "{rate} {seconds} band {band}");
                    let first = drums.iter().position(|d| d[band] == most).unwrap();
                    assert!((49..=51).contains(&first), "{rate} band {band}: {first}");
                }
                assert!(all_finite(audio.features()));
            }
        }
    }

    #[test]
    fn nothing_to_hear_leaves_the_group_absent() {
        let silence = vec![0.0f32; 44_100];
        let not_numbers = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY].repeat(10_000);
        let one = [0.5f32];
        let two = [0.5f32, 0.5];
        let signals: [&[f32]; 5] = [&silence, &not_numbers, &[], &one, &two];
        for samples in signals {
            for rate in [44_100, 22_050, 48_000] {
                let mut audio = AudioFeatures::new();
                for group in ALL {
                    audio.add(group, samples, rate, &go()).unwrap();
                }
                audio.finish();
                assert_eq!(audio.features(), &Features::default(), "{}", samples.len());
                assert_eq!(audio.features().packed(COARSE_STEP), Features::default());
            }
        }
    }

    #[test]
    fn odd_values_and_rates_give_finite_features() {
        let mut odd = noise(4_000);
        for (i, s) in odd.iter_mut().enumerate() {
            match i % 7 {
                0 => *s = f32::NAN,
                1 => *s = f32::MAX,
                2 => *s = -f32::MAX,
                3 => *s = f32::INFINITY,
                _ => {}
            }
        }
        let tiny: Vec<f32> = noise(4_000).iter().map(|s| s * 1e-15).collect();
        let rare: Vec<f32> = (0..20_000)
            .map(|i| if i == 10_000 { 1e-15 } else { 0.0 })
            .collect();
        for samples in [&odd, &tiny, &rare, &noise(4_000)] {
            for rate in [1, 7, 50, 99, 8_000, 31_999, 32_000, 192_000, u32::MAX] {
                let mut audio = AudioFeatures::new();
                for group in ALL {
                    // Low rates make these samples last for hours.
                    let got = audio.add(group, samples, rate, &go());
                    let long = samples.len() as u64 > 1200 * u64::from(rate);
                    let want = if long { Err(AddError::TooLong) } else { Ok(()) };
                    assert_eq!(got, want);
                }
                audio.finish();
                assert!(all_finite(audio.features()), "{rate}");
                assert!(all_finite(&audio.features().packed(COARSE_STEP)), "{rate}");
            }
        }
    }

    #[test]
    fn refuses_a_rate_of_0_and_more_than_20_minutes() {
        let mut audio = AudioFeatures::new();
        let add = |a: &mut AudioFeatures, n: usize, rate| {
            a.add(Group::Guitar, &vec![0.0; n], rate, &go())
        };
        assert_eq!(add(&mut audio, 10, 0), Err(AddError::Rate));
        assert_eq!(add(&mut audio, 1200 * 100, 100), Ok(()));
        assert_eq!(add(&mut audio, 1200 * 100 + 1, 100), Err(AddError::TooLong));
    }

    #[test]
    fn groups_are_cut_to_the_shortest() {
        let mut audio = AudioFeatures::new();
        let samples = noise(44_100);
        audio.add(Group::Guitar, &samples, 22_050, &go()).unwrap();
        audio
            .add(Group::Drums, &samples[..22_050], 22_050, &go())
            .unwrap();
        assert_eq!(audio.features().frames, 51);
        audio.finish();
        assert_eq!(
            audio.features().group(Group::Guitar).unwrap().onsets.len(),
            51
        );
        assert_eq!(audio.features().drums.as_ref().unwrap().len(), 51);
        assert!(audio.features().group(Group::Bass).is_none());
        assert_eq!(audio.features().packed(COARSE_STEP).frames, 5);
    }

    #[test]
    fn percentiles_are_those_of_numpy() {
        // np.percentile(v, p) for p = 30, 70, 95, 99.
        let v: [f64; 10] = [7.0, 1.5, 9.0, 0.0, 3.25, 8.0, 2.0, 6.5, 4.0, 11.0];
        for (p, want) in [(30.0, 2.875), (70.0, 7.3), (95.0, 10.1), (99.0, 10.82)] {
            let got = percentile(&mut v.to_vec(), p);
            assert!((got - want).abs() < 1e-12, "{p}: {got}");
            let got = percentile(&mut v.map(|x| x as f32).to_vec(), p);
            assert!((f64::from(got) - want).abs() < 1e-6, "{p}: {got}");
        }
        assert_eq!(percentile(&mut [3.0f64], 95.0), 3.0);
        assert_eq!(percentile::<f64>(&mut [], 95.0), 0.0);
    }

    #[test]
    fn cancel_ends_the_work_quickly() {
        // Ten minutes: far more work than the time until cancel.
        let samples = noise(600 * 44_100);
        for group in [Group::Guitar, Group::Drums] {
            let cancel = go();
            let mut audio = AudioFeatures::new();
            let (got, late) = std::thread::scope(|s| {
                let set = s.spawn(|| {
                    std::thread::sleep(Duration::from_millis(50));
                    cancel.store(true, Ordering::Relaxed);
                    Instant::now()
                });
                let got = audio.add(group, &samples, 44_100, &cancel);
                let end = Instant::now();
                (got, end.saturating_duration_since(set.join().unwrap()))
            });
            assert_eq!(got, Err(AddError::Cancelled));
            assert!(late < Duration::from_millis(200), "{group:?}: {late:?}");
            assert_eq!(audio.features(), &Features::default());
        }
        let cancelled = AtomicBool::new(true);
        let tab = Tab::new(&events()).unwrap();
        assert_eq!(tab_features(&tab, 1.0, 0, &cancelled), Err(Cancelled));
    }

    const QUARTER: u32 = TICKS_PER_QUARTER;

    /// One bar of 4/4 at 60 BPM: a quarter is a second. Eight A's, seven bass notes, drums.
    fn events() -> TabEvents {
        let lane = |index, program, drums| Lane {
            index,
            program,
            drums,
        };
        let mut notes = vec![[0, QUARTER, 45, 0]];
        notes.extend([[2 * QUARTER, QUARTER / 100, 57, 0]; 7]);
        notes.extend([[0, QUARTER, 40, 1]; 7]);
        for key in [36, 38, 42, 35, 50, 49, 37, 44] {
            notes.push([QUARTER, QUARTER, key, 2]);
        }
        TabEvents {
            bars: vec![[0, 4 * QUARTER, 0]],
            tempo: vec![(0, 60.0)],
            lanes: vec![lane(0, 29, false), lane(1, 33, false), lane(2, 0, true)],
            notes,
        }
    }

    #[test]
    fn the_tab_on_its_own_time() {
        let tab = Tab::new(&events()).unwrap();
        let f = tab_features(&tab, 1.0, 0, &go()).unwrap();
        assert_eq!(f.frames, 202);
        // Seven bass notes are too few; nothing is in `Rest`.
        assert!(f.group(Group::Bass).is_none() && f.group(Group::Rest).is_none());
        let p = f.group(Group::Guitar).unwrap();
        // An A with a fifth (E) of 0.2 above it.
        let norm = 1.04f32.sqrt();
        assert!((p.chroma[10][9] - 1.0 / norm).abs() < 1e-6);
        assert!((p.chroma[10][4] - 0.2 / norm).abs() < 1e-6);
        assert_eq!(p.chroma[10].iter().filter(|&&c| c > 0.0).count(), 2);
        assert_eq!((p.active[49], p.active[50], p.active[100]), (1.0, 0.0, 1.0));
        // A note shorter than a frame lasts one frame.
        assert_eq!(p.active[101], 0.0);
        assert_eq!(p.onsets[0][9], 1.0);
        for i in 0..DECAY_FRAMES {
            let want = (-(i as f32) / 2.5).exp();
            assert!((p.onsets[100 + i][9] - want).abs() < 1e-6, "{i}");
        }
        assert_eq!(p.onsets[106][9], 0.0);
        let drums = f.drums.as_ref().unwrap();
        assert_eq!(drums[50], [1.0, 1.0, 1.0]);
        assert_eq!(drums[49], [0.0, 0.0, 0.0]);

        // A semitone down; twice the tempo.
        let f = tab_features(&tab, 2.0, -1, &go()).unwrap();
        assert_eq!(f.frames, 102);
        let p = f.group(Group::Guitar).unwrap();
        assert!(p.chroma[10][8] > 0.9 && p.chroma[10][9] == 0.0);
        assert_eq!(p.onsets[50][8], 1.0);
        for tempo in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                tab_features(&tab, tempo, i32::MIN, &go()).unwrap().frames,
                202
            );
        }
    }

    #[test]
    fn packed_frames_are_means_and_maxima() {
        let tab = Tab::new(&events()).unwrap();
        let f = tab_features(&tab, 1.0, 0, &go()).unwrap();
        let c = f.packed(COARSE_STEP);
        assert_eq!(c.frames, 20);
        let p = c.group(Group::Guitar).unwrap();
        assert_eq!(p.chroma.len(), 20);
        // One active frame of ten.
        assert!((p.active[10] - 0.1).abs() < 1e-6);
        let length: f32 = p.chroma[10].iter().map(|v| v * v).sum();
        assert!((length - 1.0).abs() < 1e-5);
        assert_eq!(p.onsets[10][9], 1.0);
        assert_eq!(c.drums.as_ref().unwrap()[5], [1.0, 1.0, 1.0]);
        // Step 1: silent frames get no chroma.
        let fine = f.packed(1);
        let p = fine.group(Group::Guitar).unwrap();
        assert_eq!(p.chroma[60], [0.0; 12]);
        assert_eq!(fine.frames, f.frames);
    }
}
