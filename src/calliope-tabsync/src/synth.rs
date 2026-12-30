//! A generated band with a known, wandering tempo, for tests (feature `synth`).
//!
//! Everything comes out the same on every machine: the random numbers are our own, and only
//! `+ - * /` are used on floats (the sine of the platform's maths library may differ in the last bits).

use crate::events::{Group, Lane, TabEvents, TICKS_PER_QUARTER};

/// Sample rate of [`render`].
pub const RATE: u32 = 22_050;

const BPM: f64 = 120.0;
const BAR: u32 = 4 * TICKS_PER_QUARTER;
const EIGHTH: u32 = TICKS_PER_QUARTER / 2;
/// Silence before the first bar and after the last, in seconds.
const LEAD: f64 = 1.0;

const GUITAR: u32 = 0;
const BASS: u32 = 1;
const DRUMS: u32 = 2;
const KICK: u32 = 36;
const SNARE: u32 = 38;
const HI_HAT: u32 = 42;

/// xorshift64*.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        // Spread small seeds over all bits; the state must not be 0.
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x2545_F491_4F6C_DD1D);
        if rng.0 == 0 {
            rng.0 = 1;
        }
        for _ in 0..8 {
            rng.next();
        }
        rng
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// 0 to `n - 1`.
    fn below(&mut self, n: u32) -> u32 {
        ((self.next() >> 32) % u64::from(n)) as u32
    }

    /// 0 up to 1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// -1 up to 1.
    fn noise(&mut self) -> f32 {
        (self.unit() * 2.0 - 1.0) as f32
    }
}

/// Four riffs of eight bars each, played one after the other and then again from the first:
/// guitar in eighths, bass in quarters, hi-hat, kick and snare. 4/4 at 120 BPM.
pub fn song(seed: u64, bars: u32) -> TabEvents {
    const SCALE: [u32; 8] = [0, 2, 3, 5, 7, 8, 10, 12]; // natural minor
    const RIFF_BARS: usize = 8;

    struct RiffBar {
        guitar: [u32; 8],
        bass: [u32; 4],
        extra_kick: u32,
    }

    let mut rng = Rng::new(seed);
    // The guitar's lowest note: E2 to D#3.
    let root = 40 + rng.below(12);
    let riffs: Vec<RiffBar> = (0..4 * RIFF_BARS)
        .map(|_| {
            let step = SCALE[rng.below(7) as usize];
            let mut guitar = [0; 8];
            for (i, key) in guitar.iter_mut().enumerate() {
                let up = if i == 0 {
                    step
                } else {
                    SCALE[rng.below(8) as usize] + 12 * rng.below(2)
                };
                *key = root + up;
            }
            // C2 to B2, on the bar's step and its fifth.
            let low = |k: u32| 36 + k % 12;
            let mut bass = [low(root + step); 4];
            bass[2] = low(root + step + 7);
            bass[3] = low(root + SCALE[rng.below(7) as usize]);
            // An eighth with a second kick, never where the snare is.
            let extra_kick = [1, 3, 5, 7][rng.below(4) as usize];
            RiffBar {
                guitar,
                bass,
                extra_kick,
            }
        })
        .collect();

    let mut events = TabEvents {
        bars: Vec::new(),
        tempo: vec![(0, BPM)],
        lanes: [(GUITAR, 29, false), (BASS, 33, false), (DRUMS, 0, true)]
            .map(|(index, program, drums)| Lane {
                index,
                program,
                drums,
            })
            .to_vec(),
        notes: Vec::new(),
    };
    for bar in 0..bars {
        let start = bar * BAR;
        events.bars.push([start, start + BAR, bar]);
        let riff = &riffs[bar as usize % riffs.len()];
        for (i, &key) in riff.guitar.iter().enumerate() {
            let tick = start + i as u32 * EIGHTH;
            events.notes.push([tick, EIGHTH, key, GUITAR]);
            events.notes.push([tick, EIGHTH / 2, HI_HAT, DRUMS]);
        }
        for (i, &key) in riff.bass.iter().enumerate() {
            let tick = start + i as u32 * TICKS_PER_QUARTER;
            events.notes.push([tick, TICKS_PER_QUARTER, key, BASS]);
            let drum = if i % 2 == 0 { KICK } else { SNARE };
            events.notes.push([tick, EIGHTH, drum, DRUMS]);
        }
        let tick = start + riff.extra_kick * EIGHTH;
        events.notes.push([tick, EIGHTH, KICK, DRUMS]);
    }
    events
}

/// A tab made of the given bars of `events` (indices of played bars), in that order: parts cut
/// out, written twice or moved. Each keeps the number of the drawn bar; one tempo throughout.
pub fn arrange(events: &TabEvents, order: &[usize]) -> TabEvents {
    let mut out = TabEvents {
        bars: Vec::new(),
        notes: Vec::new(),
        ..events.clone()
    };
    let mut at = 0;
    for &i in order {
        let [start, end, drawn] = events.bars[i];
        out.bars.push([at, at + (end - start), drawn]);
        for n in &events.notes {
            if (start..end).contains(&n[0]) {
                out.notes.push([n[0] - start + at, n[1], n[2], n[3]]);
            }
        }
        at += end - start;
    }
    out
}

/// Where the bars of [`song`] are in the recording: the start of every bar in seconds, then the
/// end of the last one (`bars + 1` values). The tempo swings by about 10 % around 120 BPM.
pub fn clock(seed: u64, bars: u32) -> Vec<f64> {
    let mut rng = Rng::new(seed ^ 0xC10C);
    // One swing takes this many bars.
    let period = f64::from(28 + rng.below(13));
    let phase = rng.unit();
    let nominal = 4.0 * 60.0 / BPM;
    let mut times = vec![LEAD];
    let mut t = LEAD;
    for bar in 0..bars {
        let swing = 0.1 * sine(f64::from(bar) / period + phase);
        let jitter = 0.01 * (rng.unit() * 2.0 - 1.0);
        t += nominal / (1.0 + swing + jitter);
        times.push(t);
    }
    times
}

/// Plays the events at the given bar times (as [`clock`] gives them; even within a bar), every key
/// moved by `semitones` (-1: the recording is a semitone lower than the tab). One mono track per
/// group that has notes, all of the same length, at [`RATE`].
///
/// The events must be valid and `times` one longer than the bars.
pub fn render(events: &TabEvents, times: &[f64], semitones: i32) -> Vec<(Group, Vec<f32>)> {
    assert_eq!(times.len(), events.bars.len() + 1, "one time per bar line");
    let rate = f64::from(RATE);
    let samples = ((times[times.len() - 1] + LEAD) * rate) as usize;
    let time_of = |tick: u32| {
        let i = events
            .bars
            .partition_point(|b| b[0] <= tick)
            .saturating_sub(1);
        let [start, end, _] = events.bars[i];
        let part = f64::from(tick.saturating_sub(start)) / f64::from(end - start);
        times[i] + part.min(1.0) * (times[i + 1] - times[i])
    };

    let mut tracks: Vec<(Group, Vec<f32>)> = Vec::new();
    for &[tick, length, key, lane] in &events.notes {
        let lane = events.lanes.iter().find(|l| l.index == lane);
        let group = Group::of(lane.expect("a note in an unknown lane"));
        let at = match tracks.iter().position(|t| t.0 == group) {
            Some(at) => at,
            None => {
                tracks.push((group, vec![0.0; samples]));
                tracks.len() - 1
            }
        };
        let from = ((time_of(tick) * rate) as usize).min(samples);
        let out = &mut tracks[at].1[from..];
        if group == Group::Drums {
            // The noise depends on the hit only, so one hit always sounds the same.
            drum(out, key, u64::from(tick) << 8 | u64::from(key));
        } else {
            let end = (time_of(tick + length) * rate) as usize;
            let key = (key as i32 + semitones).clamp(0, 127) as u32;
            tone(out, key, end.saturating_sub(from));
        }
    }
    tracks
}

/// Six harmonics, each dying away, the higher ones faster.
fn tone(out: &mut [f32], key: u32, length: usize) {
    let rate = f64::from(RATE);
    let attack = (0.005 * rate) as usize;
    let release = (0.01 * rate) as usize;
    let length = length.min(out.len());
    for h in 1..=6u32 {
        let turns = frequency(key) * f64::from(h) / rate;
        if turns >= 0.5 {
            break;
        }
        // y[n] = 2 cos(w) y[n-1] - y[n-2] gives sin(n w).
        let twice_cos = 2.0 * sine(turns + 0.25);
        let (mut before, mut now) = (-sine(turns), 0.0);
        let fall = 1.0 - f64::from(h) / (0.6 * rate);
        let mut level = 0.2 / f64::from(h);
        for (n, sample) in out[..length].iter_mut().enumerate() {
            let fade = (n as f64 / attack as f64)
                .min((length - n) as f64 / release as f64)
                .min(1.0);
            *sample += (level * fade * now) as f32;
            (before, now) = (now, twice_cos * now - before);
            level *= fall;
        }
    }
}

/// Kick: a 60 Hz thump. Snare: a burst of noise. Anything else: a short, high hiss.
fn drum(out: &mut [f32], key: u32, seed: u64) {
    let rate = f64::from(RATE);
    // Seconds in which it falls to about a third, and how long it is played.
    let (decay, length, amplitude) = match key {
        35 | 36 => (0.05, 0.25, 0.8),
        SNARE => (0.04, 0.2, 0.4),
        _ => (0.012, 0.06, 0.2),
    };
    let fall = 1.0 - 1.0 / (decay * rate);
    let mut level = amplitude;
    let mut rng = Rng::new(seed);
    let mut previous = 0.0;
    for (n, sample) in out.iter_mut().take((length * rate) as usize).enumerate() {
        let wave = match key {
            35 | 36 => sine(60.0 * n as f64 / rate) as f32,
            SNARE => rng.noise(),
            _ => {
                // The difference of two noise values keeps mostly the high end.
                let noise = rng.noise();
                let high = (noise - previous) / 2.0;
                previous = noise;
                high
            }
        };
        *sample += level as f32 * wave;
        level *= fall;
    }
}

/// Equal temperament, A4 (key 69) = 440 Hz.
fn frequency(key: u32) -> f64 {
    // The octave from C4 (key 60).
    const OCTAVE: [f64; 12] = [
        261.625565, 277.182631, 293.664768, 311.126984, 329.627557, 349.228231, 369.994423,
        391.995436, 415.304698, 440.0, 466.163762, 493.883301,
    ];
    let mut f = OCTAVE[(key % 12) as usize];
    for _ in 5..key / 12 {
        f *= 2.0;
    }
    for _ in key / 12..5 {
        f /= 2.0;
    }
    f
}

/// `sin(2 pi turns)` for `turns >= 0`, from its series.
fn sine(turns: f64) -> f64 {
    let mut t = turns - turns.floor();
    let sign = if t >= 0.5 {
        t -= 0.5;
        -1.0
    } else {
        1.0
    };
    if t > 0.25 {
        t = 0.5 - t;
    }
    let x = t * std::f64::consts::TAU;
    let x2 = x * x;
    let series = 1.0
        - x2 / 6.0
            * (1.0
                - x2 / 20.0
                    * (1.0
                        - x2 / 42.0 * (1.0 - x2 / 72.0 * (1.0 - x2 / 110.0 * (1.0 - x2 / 156.0)))));
    sign * x * series
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::check;

    #[test]
    fn own_sine_and_pitches_are_right() {
        for i in 0..1000 {
            let turns = f64::from(i) / 317.0;
            let want = (turns * std::f64::consts::TAU).sin();
            assert!((sine(turns) - want).abs() < 1e-8, "{turns}");
        }
        for key in 0..128u32 {
            let want = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
            assert!((frequency(key) / want - 1.0).abs() < 1e-7, "{key}");
        }
    }

    #[test]
    fn the_song_is_valid_and_its_parts_repeat() {
        let e = song(0, 48);
        assert_eq!(check(&e), Ok(()));
        assert_eq!(e.bars.len(), 48);
        assert_eq!(e, song(0, 48));
        assert_ne!(e.notes, song(1, 48).notes);
        let pitched = |bar: u32| {
            e.notes
                .iter()
                .filter(|n| n[0] / BAR == bar && n[3] != DRUMS)
                .map(|n| [n[0] % BAR, n[1], n[2], n[3]])
                .collect::<Vec<_>>()
        };
        assert_eq!(pitched(0), pitched(32));
        assert_eq!(pitched(15), pitched(47));
        for (a, b) in [(0, 8), (8, 16), (16, 24), (0, 1)] {
            assert_ne!(pitched(a), pitched(b), "bars {a} and {b}");
        }
    }

    #[test]
    fn arranged_bars_keep_their_notes() {
        let e = song(0, 8);
        let a = arrange(&e, &[0, 1, 1, 7]);
        assert_eq!(check(&a), Ok(()));
        assert_eq!(a.bars.len(), 4);
        assert_eq!(a.bars[2], [2 * BAR, 3 * BAR, 1]);
        let of = |e: &TabEvents, bar: u32| {
            e.notes
                .iter()
                .filter(|n| n[0] / BAR == bar)
                .map(|n| [n[0] % BAR, n[1], n[2], n[3]])
                .collect::<Vec<_>>()
        };
        assert_eq!(of(&a, 1), of(&e, 1));
        assert_eq!(of(&a, 2), of(&e, 1));
        assert_eq!(of(&a, 3), of(&e, 7));
    }

    #[test]
    fn the_clock_is_far_from_any_constant_tempo() {
        for seed in 0..200 {
            let times = clock(seed, 48);
            assert_eq!(times.len(), 49);
            assert!(times.windows(2).all(|w| w[1] > w[0]));
            // The constant tempo that fits best: a least squares line through the bar times.
            let n = times.len() as f64;
            let mean_x = (n - 1.0) / 2.0;
            let mean_t = times.iter().sum::<f64>() / n;
            let (mut xy, mut xx) = (0.0, 0.0);
            for (i, t) in times.iter().enumerate() {
                let x = i as f64 - mean_x;
                xy += x * (t - mean_t);
                xx += x * x;
            }
            let bar = xy / xx;
            let off = times
                .iter()
                .enumerate()
                .map(|(i, t)| (t - mean_t - bar * (i as f64 - mean_x)).abs())
                .fold(0.0, f64::max);
            assert!(
                off > bar / 4.0,
                "seed {seed}: {off} s, beat {} s",
                bar / 4.0
            );
            for w in times.windows(2) {
                let ratio = 2.0 / (w[1] - w[0]);
                assert!((0.88..=1.12).contains(&ratio), "seed {seed}: {ratio}");
            }
        }
        assert_eq!(clock(3, 48), clock(3, 48));
    }

    #[test]
    fn renders_one_track_per_group_at_the_given_times() {
        let e = song(2, 8);
        let times = clock(2, 8);
        let tracks = render(&e, &times, 0);
        let groups: Vec<Group> = tracks.iter().map(|t| t.0).collect();
        assert_eq!(groups, [Group::Guitar, Group::Drums, Group::Bass]);
        let length = ((times[8] + LEAD) * f64::from(RATE)) as usize;
        let first = (times[0] * f64::from(RATE)) as usize;
        for (group, samples) in &tracks {
            assert_eq!(samples.len(), length, "{group:?}");
            assert!(samples[..first].iter().all(|&s| s == 0.0), "{group:?}");
            assert!(
                samples[first..first + 500].iter().any(|&s| s != 0.0),
                "{group:?}"
            );
            assert!(samples.iter().all(|s| s.abs() < 2.0), "{group:?}");
        }
        assert_eq!(tracks, render(&e, &times, 0));
        let lower = render(&e, &times, -1);
        assert_ne!(tracks[0], lower[0]);
        assert_eq!(tracks[1], lower[1], "drums have no pitch");
    }

    #[test]
    fn a_tone_has_the_asked_pitch() {
        let mut out = vec![0.0f32; RATE as usize];
        let n = out.len();
        tone(&mut out, 57, n); // A3, 220 Hz
        let power = |f: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, &s) in out.iter().enumerate() {
                let w = std::f64::consts::TAU * f * n as f64 / f64::from(RATE);
                re += f64::from(s) * w.cos();
                im += f64::from(s) * w.sin();
            }
            re * re + im * im
        };
        assert!(power(220.0) > 100.0 * power(233.08));
        assert!(power(220.0) > 100.0 * power(207.65));
        assert!(power(440.0) > 100.0 * power(466.16));
    }
}
