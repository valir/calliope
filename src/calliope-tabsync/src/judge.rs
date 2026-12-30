//! Which notes are red (plan 2.6): chords that are not heard in their lane's stem, bars that fit
//! better when moved, and bars with a hole or without a time.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::align::{lines, Alignment, TEMPO};
use crate::bars::{median_pace, Line};
use crate::coarse::{Costs, CANCEL_ROWS};
use crate::events::{Group, Tab};
use crate::features::{AudioFeatures, Features, Tones, TONES, TONE_LOW};
use crate::stft::FPS;

/// Semitones above the note at which it is looked for, and their weights.
const HARMONICS: [(i64, f64); 4] = [(0, 1.0), (12, 0.8), (19, 0.6), (24, 0.4)];
/// A lane's notes moved by these tell what evidence a wrong note gets; note k takes entry k mod 10.
const WRONG: [i64; 10] = [-6, -4, -3, -2, -1, 1, 2, 3, 4, 6];
/// Frames after a note's start in which it is looked for.
const HEARD_FRAMES: std::ops::RangeInclusive<usize> = 1..=7;
/// The note's frame is kept this far from both ends of the recording.
const HEAD: usize = 6;
const TAIL: usize = 16;
/// A lane with fewer notes is not judged.
const MIN_NOTES: usize = 100;
/// Nor one whose right and wrong notes get evidence closer than this.
const MIN_SPREAD: f64 = 0.5;

/// A bar is moved by up to this many frames to see whether it fits better.
const LAGS: usize = 25;
/// Moves within this many frames count as "where it is".
const NEAR: usize = 2;
/// Out of time: the best move is at least this many frames,
const OFF: usize = 3;
/// and better than "where it is" by this; by the second when little could be compared.
const GAIN: (f64, f64) = (0.02, 0.04);
/// Fewer bars with a time are not judged.
const MIN_BARS: usize = 4;

/// Why all notes of a played bar are red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// A part of the recording that is not in the tab follows its start: a long bar.
    Hole,
    /// The bar is not in the recording: it has no time.
    Missing,
    /// It fits better when moved: may be out of time.
    Time,
}

impl Doubt {
    /// The word in `tablature.json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Doubt::Hole => "hole",
            Doubt::Missing => "missing",
            Doubt::Time => "time",
        }
    }
}

/// A lane that could be judged by "not heard".
#[derive(Debug, Clone, PartialEq)]
pub struct LaneHeard {
    pub lane: u32,
    /// Chords (same tick) in bars that have a time.
    pub chords: usize,
    /// The ticks of those not heard, rising.
    pub unheard: Vec<u32>,
    /// Evidence of the lane's notes less that of wrong ones, both medians.
    pub spread: f64,
}

/// Where the tab is in the recording.
struct Places<'a> {
    lines: &'a [Line],
    bars: &'a [Option<f64>],
    /// Where each bar with a time ends.
    ends: Vec<f64>,
}

impl<'a> Places<'a> {
    fn new(lines: &'a [Line], alignment: &'a Alignment) -> Places<'a> {
        let bars = alignment.bars.as_slice();
        let pace = median_pace(bars, alignment.end, lines);
        let mut ends = vec![0.0; bars.len()];
        // The start of the next bar that has a time.
        let mut later: Option<f64> = None;
        for q in (0..bars.len()).rev() {
            let Some(start) = bars[q] else { continue };
            ends[q] = match (bars.get(q + 1).copied().flatten(), later) {
                (Some(next), _) => next,
                // Bars without a time follow: it has its normal length, as far as there is room.
                (None, Some(next)) => next.min(start + (lines[q + 1].time - lines[q].time) * pace),
                (None, None) => alignment.end,
            };
            later = Some(start);
        }
        for &(q, end) in &alignment.holes {
            if let Some(e) = ends.get_mut(q) {
                *e = end;
            }
        }
        Places { lines, bars, ends }
    }

    /// The played bar at a time of the tab.
    fn bar(&self, tab_time: f64) -> usize {
        let starts = &self.lines[..self.bars.len()];
        starts
            .partition_point(|l| l.time <= tab_time + 1e-6)
            .saturating_sub(1)
    }

    /// Seconds of the recording at a time of the tab; `None` in a bar without a time.
    fn at(&self, tab_time: f64) -> Option<f64> {
        let q = self.bar(tab_time);
        let start = self.bars[q]?;
        let (from, to) = (self.lines[q].time, self.lines[q + 1].time);
        let part = ((tab_time - from) / (to - from)).clamp(0.0, 1.0);
        Some(start + part * (self.ends[q] - start))
    }
}

/// How much more the note's harmonics sound than their neighbours, right after its start.
fn evidence(tones: &Tones, time: f64, key: i64) -> f64 {
    let t = ((time * f64::from(FPS)).round_ties_even() as usize)
        .max(HEAD)
        .min(tones.frames() - TAIL);
    let sum: f64 = HARMONICS
        .iter()
        .map(|&(up, weight)| {
            let k = (key - i64::from(TONE_LOW) + up).clamp(2, TONES as i64 - 3) as usize;
            let (mut near, mut side) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            for d in HEARD_FRAMES {
                near = near.max(tones.at(t + d, k));
                side = side.max(tones.at(t + d, k - 1)).max(tones.at(t + d, k + 1));
            }
            weight * (near - side)
        })
        .sum();
    sum / HARMONICS.iter().map(|h| h.1).sum::<f64>()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n => (v[(n - 1) / 2] + v[n / 2]) / 2.0,
    }
}

/// The middle one of three.
fn middle(a: f64, b: f64, c: f64) -> f64 {
    a.min(b).max(a.max(b).min(c))
}

/// A lane's "not heard" chords; `None` when the lane cannot be judged.
fn lane_heard(
    tab: &Tab,
    lane: u32,
    tones: &Tones,
    places: &Places,
    (tempo, shift): (f64, i64),
) -> Option<LaneHeard> {
    if tones.frames() <= HEAD + TAIL {
        return None;
    }
    let mut notes: Vec<[u32; 3]> = tab
        .notes()
        .iter()
        .filter(|n| n[3] == lane)
        .map(|n| [n[0], n[1], n[2]])
        .collect();
    notes.sort_unstable();
    // Tick, time and key as the recording has it.
    let notes: Vec<(u32, f64, i64)> = notes
        .into_iter()
        .filter_map(|[tick, _, key]| {
            let time = places.at(tab.seconds(tick) / tempo)?;
            Some((tick, time, i64::from(key) + shift))
        })
        .collect();
    if notes.len() < MIN_NOTES {
        return None;
    }
    let right: Vec<f64> = notes
        .iter()
        .map(|&(_, t, key)| evidence(tones, t, key))
        .collect();
    let wrong = notes
        .iter()
        .enumerate()
        .map(|(k, &(_, t, key))| evidence(tones, t, key + WRONG[k % WRONG.len()]))
        .collect();
    let (usual, none) = (median(right.clone()), median(wrong));
    let spread = usual - none;
    if spread.is_nan() || spread < MIN_SPREAD {
        return None;
    }
    // Per chord its tick and the mean of its notes.
    let mut chords: Vec<(u32, f64)> = Vec::new();
    let mut at = 0;
    while at < notes.len() {
        let tick = notes[at].0;
        let count = notes[at..].iter().take_while(|n| n.0 == tick).count();
        let sum: f64 = right[at..at + count]
            .iter()
            .map(|e| (e - none) / spread)
            .sum();
        chords.push((tick, sum / count as f64));
        at += count;
    }
    let last = chords.len() - 1;
    let unheard = (0..chords.len())
        .filter(|&i| {
            let of = |i: usize| chords[i].1;
            middle(of(i.saturating_sub(1)), of(i), of((i + 1).min(last))) < 0.0
        })
        .map(|i| chords[i].0)
        .collect();
    Some(LaneHeard {
        lane,
        chords: chords.len(),
        unheard,
        spread,
    })
}

/// Tempo and shift of a result, within what the matching gives.
pub(crate) fn tempo_shift(alignment: &Alignment) -> (f64, i32) {
    let tempo = alignment.fit.tempo;
    let tempo = if tempo.is_finite() {
        tempo.clamp(TEMPO.0, TEMPO.1)
    } else {
        1.0
    };
    (tempo, -(alignment.fit.key.clamp(-127, 127)))
}

fn judged(
    tab: &Tab,
    audio: &AudioFeatures,
    places: &Places,
    (tempo, shift): (f64, i32),
    go: &dyn Fn() -> bool,
) -> Option<Vec<LaneHeard>> {
    let mut lanes: Vec<_> = tab.lanes().to_vec();
    lanes.sort_by_key(|l| l.index);
    let mut out = Vec::new();
    for lane in lanes {
        if !go() {
            return None;
        }
        // Drums have no pitch; voices and keys share their stems and are not judged.
        let group = Group::of(&lane);
        if !matches!(group, Group::Guitar | Group::Bass) {
            continue;
        }
        if let Some(tones) = audio.tones(group) {
            let how = (tempo, i64::from(shift));
            out.extend(lane_heard(tab, lane.index, tones, places, how));
        }
    }
    Some(out)
}

/// The lanes of `tab` that can be judged by "not heard", with their chords at the bar times of
/// `alignment` (one of this tab and `audio`, else nothing). What
/// [`Alignment::unheard`] holds, and how many chords there were to judge.
pub fn heard(tab: &Tab, audio: &AudioFeatures, alignment: &Alignment) -> Vec<LaneHeard> {
    if alignment.bars.len() != tab.bars().len() {
        return Vec::new();
    }
    let (tempo, shift) = tempo_shift(alignment);
    let frames = (tab.duration() / tempo * f64::from(FPS)) as usize + 2;
    let lines = lines(tab, tempo, frames);
    let places = Places::new(&lines, alignment);
    judged(tab, audio, &places, (tempo, shift), &|| true).unwrap_or_default()
}

/// The bars that fit better when moved. `x`, `y`: the fine frames of tab and audio.
fn out_of_time(
    (x, y): (&Features, &Features),
    places: &Places,
    gain: f64,
    cancel: &AtomicBool,
) -> Option<Vec<bool>> {
    const MOVES: usize = 2 * LAGS + 1;
    let count = places.bars.len();
    let mut out = vec![false; count];
    if places.bars.iter().flatten().count() < MIN_BARS {
        return Some(out);
    }
    let costs = Costs::new(x, y, 2.0);
    let fps = f64::from(FPS);
    // Per bar the cost of its frames for every move, and how many frames there are.
    let mut sums = vec![[0.0f64; MOVES]; count];
    let mut frames = vec![0usize; count];
    for i in 0..x.frames {
        if i % CANCEL_ROWS == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        let time = i as f64 / fps;
        let q = places.bar(time);
        let Some(at) = places.at(time) else { continue };
        let j = (at * fps).round_ties_even() as i64;
        frames[q] += 1;
        for (k, sum) in sums[q].iter_mut().enumerate() {
            let j = j + k as i64 - LAGS as i64;
            *sum += match usize::try_from(j) {
                Ok(j) if j < y.frames => f64::from(costs.at(i, j) as f32),
                _ => 1.0,
            };
        }
    }
    for (q, flag) in out.iter_mut().enumerate() {
        if places.bars[q].is_none() {
            continue;
        }
        // With the bars beside it.
        let around = q.saturating_sub(1)..(q + 2).min(count);
        let n: usize = frames[around.clone()].iter().sum();
        if n == 0 {
            continue;
        }
        let mean: [f64; MOVES] = std::array::from_fn(|k| {
            sums[around.clone()].iter().map(|s| s[k]).sum::<f64>() / n as f64
        });
        // The first of the smallest.
        let best = (1..MOVES).fold(0, |b, k| if mean[k] < mean[b] { k } else { b });
        let here = mean[LAGS - NEAR..=LAGS + NEAR]
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        *flag = best.abs_diff(LAGS) >= OFF && here - mean[best] > gain;
    }
    Some(out)
}

/// Fills in [`Alignment::doubtful`] and [`Alignment::unheard`] from its bar times and holes.
/// `x`, `y`: the fine frames of tab (at its tempo and key) and audio. `None` when cancelled.
pub(crate) fn mark(
    tab: &Tab,
    audio: &AudioFeatures,
    (x, y): (&Features, &Features),
    alignment: &mut Alignment,
    cancel: &AtomicBool,
) -> Option<()> {
    let (tempo, shift) = tempo_shift(alignment);
    let lines = lines(tab, tempo, x.frames);
    let places = Places::new(&lines, alignment);
    let gain = if alignment.weak { GAIN.1 } else { GAIN.0 };
    let off = out_of_time((x, y), &places, gain, cancel)?;
    let go = || !cancel.load(Ordering::Relaxed);
    let lanes = judged(tab, audio, &places, (tempo, shift), &go)?;

    let mut doubtful = BTreeMap::new();
    for (q, &time) in alignment.bars.iter().enumerate() {
        let doubt = if time.is_none() {
            Doubt::Missing
        } else if alignment.holes.iter().any(|h| h.0 == q) {
            Doubt::Hole
        } else if off[q] {
            Doubt::Time
        } else {
            continue;
        };
        doubtful.insert(q, doubt);
    }
    alignment.doubtful = doubtful;
    alignment.unheard = lanes
        .iter()
        .flat_map(|l| l.unheard.iter().map(|&tick| (l.lane, tick)))
        .collect();
    Some(())
}

#[cfg(all(test, feature = "synth"))]
mod tests {
    use super::*;
    use crate::align::{align, Progress};
    use crate::features::tab_features;
    use crate::synth::{clock, render, song, RATE};

    #[test]
    fn bars_moved_by_200_ms_are_out_of_time() {
        let cancel = AtomicBool::new(false);
        for seed in 0..3 {
            let (events, times) = (song(seed, 48), clock(seed, 48));
            let mut audio = AudioFeatures::new();
            for (group, samples) in render(&events, &times, 0) {
                audio.add(group, &samples, RATE, &cancel).unwrap();
            }
            audio.finish();
            let tab = Tab::new(&events).unwrap();
            let report = |_| {};
            let got = align(&tab, &audio, &Progress::new(&cancel, &report)).unwrap();
            let x = tab_features(&tab, got.fit.tempo, -got.fit.key, &cancel)
                .unwrap()
                .packed(1);
            let y = audio.features().packed(1);
            for by in [0.2, -0.2] {
                let mut moved = got.clone();
                for t in &mut moved.bars[20..28] {
                    *t = t.map(|t| t + by);
                }
                mark(&tab, &audio, (&x, &y), &mut moved, &cancel).unwrap();
                let flagged: Vec<usize> = moved
                    .doubtful
                    .iter()
                    .filter(|d| *d.1 == Doubt::Time)
                    .map(|d| *d.0)
                    .collect();
                let inside = flagged.iter().filter(|q| (20..28).contains(*q)).count();
                println!("seed {seed}, {by} s: {flagged:?}");
                assert!(inside >= 6, "seed {seed}, {by}: {flagged:?}");
                assert!(
                    flagged.iter().all(|q| (18..30).contains(q) || *q >= 46),
                    "{flagged:?}"
                );
            }
        }
    }

    #[test]
    fn the_middle_of_three() {
        for (a, b, c) in [(1.0, 2.0, 3.0), (3.0, 1.0, 2.0), (2.0, 3.0, 1.0)] {
            assert_eq!(middle(a, b, c), 2.0);
        }
        assert_eq!(middle(5.0, 5.0, 1.0), 5.0);
        assert_eq!(median(vec![4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(median(Vec::new()), 0.0);
    }
}
