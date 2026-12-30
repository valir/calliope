//! Red notes and points set by hand, on the generated band.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use calliope_tabsync::synth::{arrange, clock, render, song, RATE};
use calliope_tabsync::{
    align, heard, rematch, Alignment, AudioFeatures, Doubt, Group, PointError, Progress, Tab,
    TabEvents,
};

const GROUPS: [Group; 4] = [Group::Guitar, Group::Bass, Group::Rest, Group::Drums];
const GUITAR: u32 = 0;

fn go() -> AtomicBool {
    AtomicBool::new(false)
}

fn stems(tracks: &[(Group, Vec<f32>)]) -> AudioFeatures {
    let mut audio = AudioFeatures::new();
    for (group, samples) in tracks {
        audio.add(*group, samples, RATE, &go()).unwrap();
    }
    audio.finish();
    audio
}

fn full_audio(tracks: &[(Group, Vec<f32>)]) -> AudioFeatures {
    let mut mix = vec![0.0; tracks[0].1.len()];
    for (_, samples) in tracks {
        for (m, s) in mix.iter_mut().zip(samples) {
            *m += s;
        }
    }
    let mut audio = AudioFeatures::of_full_audio();
    for group in GROUPS {
        audio.add(group, &mix, RATE, &go()).unwrap();
    }
    audio.finish();
    audio
}

fn matched(tab: &Tab, audio: &AudioFeatures) -> Alignment {
    let (cancel, report) = (go(), |_| {});
    align(tab, audio, &Progress::new(&cancel, &report)).unwrap()
}

fn set(
    tab: &Tab,
    audio: &AudioFeatures,
    alignment: &mut Alignment,
    bar: usize,
    ms: Option<i64>,
) -> Result<(), PointError> {
    let (cancel, report) = (go(), |_| {});
    let progress = Progress::new(&cancel, &report);
    rematch(tab, audio, alignment, bar, ms, &progress)
}

/// The tab, the recording and where the bar lines are.
type Band = (TabEvents, Vec<(Group, Vec<f32>)>, Vec<f64>);

fn band(seed: u64) -> Band {
    let (events, times) = (song(seed, 48), clock(seed, 48));
    let tracks = render(&events, &times, 0);
    (events, tracks, times)
}

/// Share of red chords of the judged lanes, which are guitar and bass.
fn red_share(tab: &Tab, audio: &AudioFeatures, got: &Alignment) -> f64 {
    let lanes = heard(tab, audio, got);
    assert_eq!(lanes.iter().map(|l| l.lane).collect::<Vec<_>>(), [0, 1]);
    assert_eq!(
        lanes.iter().map(|l| l.unheard.len()).sum::<usize>(),
        got.unheard.len()
    );
    for l in &lanes {
        println!(
            "  lane {}: {} of {} red, spread {:.2}",
            l.lane,
            l.unheard.len(),
            l.chords,
            l.spread
        );
    }
    let chords: usize = lanes.iter().map(|l| l.chords).sum();
    got.unheard.len() as f64 / chords as f64
}

#[test]
fn the_untouched_band_is_hardly_red() {
    for seed in 0..3 {
        let (events, tracks, _) = band(seed);
        let tab = Tab::new(&events).unwrap();
        for audio in [stems(&tracks), full_audio(&tracks)] {
            let got = matched(&tab, &audio);
            println!(
                "seed {seed}, full audio {}: {:?}",
                audio.is_full_audio(),
                got.doubtful
            );
            assert!(red_share(&tab, &audio, &got) <= 0.01);
            assert!(got.doubtful.keys().all(|&q| q >= 46), "{:?}", got.doubtful);
            assert!(got.points.is_empty());
        }
    }
}

/// A semitone off: the right note sounds beside the one looked for, the clearest case. Wrong notes
/// that are further off are caught only in part (about a third on real songs).
#[test]
fn twelve_wrong_chords_are_red_in_their_lane() {
    for seed in 0..3 {
        let (events, tracks, _) = band(seed);
        let audio = stems(&tracks);
        let mut wrong = events.clone();
        let ticks: Vec<u32> = wrong
            .notes
            .iter()
            .filter(|n| n[3] == GUITAR)
            .map(|n| n[0])
            .skip(100)
            .take(12)
            .collect();
        for n in &mut wrong.notes {
            if n[3] == GUITAR && ticks.contains(&n[0]) {
                n[2] += 1;
            }
        }
        let tab = Tab::new(&wrong).unwrap();
        let got = matched(&tab, &audio);
        let red = got
            .unheard
            .iter()
            .filter(|u| u.0 == GUITAR && ticks.contains(&u.1))
            .count();
        println!("seed {seed}: {red} of 12; {:?}", got.unheard);
        assert!(red >= 8, "seed {seed}: {red}");
        assert!(
            got.unheard.iter().all(|u| u.0 == GUITAR),
            "seed {seed}: {:?}",
            got.unheard
        );
    }
}

#[test]
fn a_tab_in_another_key_is_judged_in_the_recordings_key() {
    let (events, times) = (song(1, 48), clock(1, 48));
    let audio = stems(&render(&events, &times, -1));
    let tab = Tab::new(&events).unwrap();
    let got = matched(&tab, &audio);
    assert_eq!(got.fit.key, 1);
    assert!(red_share(&tab, &audio, &got) <= 0.01);
}

#[test]
fn bars_without_a_time_and_long_bars_are_doubtful() {
    let (events, tracks, _) = band(0);
    let audio = stems(&tracks);
    let twice: Vec<usize> = (0..16).chain(8..48).collect();
    let tab = Tab::new(&arrange(&events, &twice)).unwrap();
    let got = matched(&tab, &audio);
    let missing: Vec<usize> = (0..56).filter(|&q| got.bars[q].is_none()).collect();
    assert_eq!(missing.len(), 8);
    for q in 0..56 {
        assert_eq!(
            got.doubtful.get(&q) == Some(&Doubt::Missing),
            missing.contains(&q),
            "bar {q}: {:?}",
            got.doubtful
        );
    }

    let cut: Vec<usize> = (0..16).chain(24..48).collect();
    let tab = Tab::new(&arrange(&events, &cut)).unwrap();
    let got = matched(&tab, &audio);
    assert_eq!(got.doubtful.get(&15), Some(&Doubt::Hole));
    assert_eq!(got.doubtful[&15].as_str(), "hole");
    assert!(
        got.doubtful
            .keys()
            .all(|&q| q == 15 || q >= 38 || (14..=16).contains(&q)),
        "{:?}",
        got.doubtful
    );
}

/// Bars written twice stay missing when points are set: far from them, beside them and on both
/// sides. No other bar goes wrong or loses its time.
#[test]
fn a_point_keeps_repeated_bars_missing() {
    for seed in 0..2 {
        let (events, tracks, times) = band(seed);
        let audio = stems(&tracks);
        // Tab bars 16 to 23 are 8 to 15 once more.
        let twice: Vec<usize> = (0..16).chain(8..48).collect();
        let tab = Tab::new(&arrange(&events, &twice)).unwrap();
        let first = matched(&tab, &audio);
        let ms = |q: usize| (times[twice[q]] * 1000.0).round() as i64;
        for points in [&[44][..], &[3], &[25], &[7], &[7, 25]] {
            let mut got = first.clone();
            for &q in points {
                set(&tab, &audio, &mut got, q, Some(ms(q))).unwrap();
            }
            let missing: Vec<usize> = (0..56).filter(|&q| got.bars[q].is_none()).collect();
            // Which of the two copies is left out may differ: they sound the same.
            let k = missing[0];
            assert_eq!(missing, (k..k + 8).collect::<Vec<_>>(), "{points:?}");
            assert!((8..=16).contains(&k), "{points:?}: {missing:?}");
            for (q, bar) in got.bars.iter().enumerate() {
                if let Some(t) = bar {
                    let played = if q < k { q } else { q - 8 };
                    assert!((t - times[played]).abs() <= 0.05, "{points:?}, bar {q}");
                }
            }
            for &q in &missing {
                assert_eq!(got.doubtful.get(&q), Some(&Doubt::Missing), "{points:?}");
            }
            for &q in points {
                set(&tab, &audio, &mut got, q, None).unwrap();
            }
            assert_eq!(got, first, "{points:?}");
        }
    }
}

/// With one guitar the drum stem places the bars, and it looks past the end of a stretch.
#[test]
fn the_order_of_points_does_not_matter() {
    let (mut events, tracks, times) = band(3);
    let audio = stems(&tracks);
    events.notes.retain(|n| n[3] == GUITAR);
    events.lanes.retain(|l| l.index == GUITAR);
    let tab = Tab::new(&events).unwrap();
    let first = matched(&tab, &audio);
    let ms = |q: usize| (times[q] * 1000.0).round() as i64;
    let both = |order: [usize; 2]| {
        let mut got = first.clone();
        for q in order {
            set(&tab, &audio, &mut got, q, Some(ms(q))).unwrap();
        }
        got
    };
    assert_eq!(both([16, 24]), both([24, 16]));
}

/// The bar times are those of `without` outside the bars `changed`.
fn same_outside(got: &Alignment, without: &Alignment, changed: std::ops::Range<usize>) {
    for q in 0..got.bars.len() {
        if !changed.contains(&q) {
            assert_eq!(got.bars[q], without.bars[q], "bar {q}");
        }
    }
}

#[test]
fn points_are_exact_local_and_can_be_taken_away() {
    let (events, tracks, times) = band(2);
    let audio = stems(&tracks);
    let tab = Tab::new(&events).unwrap();
    let first = matched(&tab, &audio);
    let ms = |q: usize| (times[q] * 1000.0).round() as i64;
    let exact = |got: &Alignment, q: usize, at: i64| {
        assert_eq!(got.bars[q], Some(at as f64 / 1000.0), "bar {q}");
        assert_eq!(got.points[&q], at as u32);
    };
    // Every bar close to the truth, but for those next to a point that is off on purpose.
    let close = |got: &Alignment, but: &[usize]| {
        for (q, time) in times.iter().enumerate().take(48) {
            if !but.contains(&q) {
                let d = got.bars[q].unwrap() - time;
                assert!(d.abs() <= 0.05, "bar {q}: {d}");
            }
        }
        assert!(
            (got.end - times[48]).abs() <= 0.05,
            "end {} {} {:?}",
            got.end,
            times[48],
            &got.bars[40..]
        );
    };

    let mut got = first.clone();
    set(&tab, &audio, &mut got, 12, Some(ms(12) + 7)).unwrap();
    exact(&got, 12, ms(12) + 7);
    close(&got, &[]);
    let one = got.clone();

    set(&tab, &audio, &mut got, 36, Some(ms(36))).unwrap();
    exact(&got, 36, ms(36));
    exact(&got, 12, ms(12) + 7);
    same_outside(&got, &one, 13..48);
    close(&got, &[]);
    let two = got.clone();

    // Between the two: only bars 13 to 35 may differ.
    set(&tab, &audio, &mut got, 24, Some(ms(24) + 150)).unwrap();
    exact(&got, 24, ms(24) + 150);
    same_outside(&got, &two, 13..36);
    close(&got, &[22, 23, 24, 25, 26]);
    assert_eq!(got.end, two.end);
    // Moved.
    set(&tab, &audio, &mut got, 24, Some(ms(24))).unwrap();
    exact(&got, 24, ms(24));
    same_outside(&got, &two, 13..36);

    set(&tab, &audio, &mut got, 24, None).unwrap();
    assert_eq!(got, two);
    set(&tab, &audio, &mut got, 36, None).unwrap();
    assert_eq!(got, one);
    // A point that is not there.
    set(&tab, &audio, &mut got, 36, None).unwrap();
    assert_eq!(got, one);
    set(&tab, &audio, &mut got, 12, None).unwrap();
    assert_eq!(got, first);

    // The first and the last bar.
    set(&tab, &audio, &mut got, 0, Some(ms(0) + 3)).unwrap();
    exact(&got, 0, ms(0) + 3);
    close(&got, &[]);
    set(&tab, &audio, &mut got, 47, Some(ms(47))).unwrap();
    exact(&got, 47, ms(47));
    close(&got, &[]);
}

#[test]
fn points_in_the_wrong_order_are_refused() {
    let (events, tracks, times) = band(0);
    let audio = stems(&tracks);
    let tab = Tab::new(&events).unwrap();
    let mut got = matched(&tab, &audio);
    let ms = |q: usize| (times[q] * 1000.0).round() as i64;
    set(&tab, &audio, &mut got, 11, Some(ms(11))).unwrap();
    set(&tab, &audio, &mut got, 30, Some(ms(30))).unwrap();
    let before = got.clone();
    let at = ms(11) as u32;
    // Before the point before; less than a quarter of the four bars' length after it.
    for (bar, when) in [(16, ms(11) - 1), (16, ms(11)), (15, ms(11) + 1500)] {
        let error = set(&tab, &audio, &mut got, bar, Some(when)).unwrap_err();
        assert_eq!(
            error,
            PointError::TooNear {
                bar,
                other: 11,
                ms: at
            }
        );
        assert!(error.to_string().contains("bar 12 is set to 0:"), "{error}");
    }
    for when in [ms(30), ms(30) + 1, ms(30) - 100] {
        let error = set(&tab, &audio, &mut got, 16, Some(when)).unwrap_err();
        assert!(
            matches!(error, PointError::TooNear { other: 30, .. }),
            "{error}"
        );
    }
    for when in [-1, i64::MIN, i64::MAX, 3_600_000] {
        let error = set(&tab, &audio, &mut got, 40, Some(when)).unwrap_err();
        assert!(matches!(error, PointError::Outside { .. }), "{error}");
    }
    for bar in [48, usize::MAX] {
        let error = set(&tab, &audio, &mut got, bar, Some(1000));
        assert_eq!(error, Err(PointError::NoSuchBar));
    }
    assert_eq!(got, before);
}

/// Whatever the point, an answer: bars without a time, ends of the recording, tabs that are
/// longer than the recording or too short for a frame.
#[test]
fn odd_points_give_an_answer() {
    let (events, tracks, times) = band(0);
    let audio = stems(&tracks);
    let twice: Vec<usize> = (0..16).chain(8..48).collect();
    let tab = Tab::new(&arrange(&events, &twice)).unwrap();
    let first = matched(&tab, &audio);
    let end = (times[48] * 1000.0) as i64 + 1000;
    let missing = first.bars.iter().position(Option::is_none).unwrap();
    for bar in [0, 1, missing, 54, 55] {
        for when in [0, 1, 199, end / 2, end - 200, end - 1, end] {
            let mut got = first.clone();
            if set(&tab, &audio, &mut got, bar, Some(when)).is_err() {
                assert_eq!(got, first);
                continue;
            }
            assert_eq!(got.bars[bar], Some(when as f64 / 1000.0), "{bar} {when}");
            let timed: Vec<f64> = got.bars.iter().flatten().copied().collect();
            assert!(
                timed.windows(2).all(|w| w[1] >= w[0]),
                "{bar} {when}: {timed:?}"
            );
            assert!(got.end >= timed[timed.len() - 1], "{bar} {when}");
            // A second one beside it, and both away again.
            let other = if bar < 28 { bar + 20 } else { bar - 20 };
            let _ = set(&tab, &audio, &mut got, other, Some(end / 2));
            set(&tab, &audio, &mut got, other, None).unwrap();
            set(&tab, &audio, &mut got, bar, None).unwrap();
            assert_eq!(got, first);
        }
    }
    // A result read from a damaged file: no panic.
    let mut odd = first.clone();
    odd.fit.tempo = f64::NAN;
    odd.fit.key = i32::MIN;
    odd.end = f64::INFINITY;
    odd.points = [(0, u32::MAX), (30, 5), (999, 1)].into();
    for (bar, when) in [(10, Some(20_000)), (30, None), (0, None)] {
        let _ = set(&tab, &audio, &mut odd, bar, when);
    }
}

#[test]
fn ten_minutes_a_point_is_quick_and_can_be_cancelled() {
    let (events, times) = (song(0, 300), clock(0, 300));
    let audio = stems(&render(&events, &times, 0));
    let tab = Tab::new(&events).unwrap();
    let first = matched(&tab, &audio);
    let mut got = first.clone();
    let ms = |q: usize| (times[q] * 1000.0).round() as i64;
    let start = Instant::now();
    set(&tab, &audio, &mut got, 150, Some(ms(150))).unwrap();
    println!("ten minutes, first point: {:?}", start.elapsed());
    let start = Instant::now();
    set(&tab, &audio, &mut got, 160, Some(ms(160))).unwrap();
    println!("ten minutes, a point near it: {:?}", start.elapsed());
    let with = got.clone();
    set(&tab, &audio, &mut got, 160, None).unwrap();

    // Cancelled early, in the middle and late, with points left and without.
    for part in [0.0, 0.3, 0.98] {
        for (from, bar, when) in [(&with, 160, None), (&got, 150, None)] {
            let cancel = go();
            let set_at = Mutex::new(None);
            let report = |f: f64| {
                if f >= part && !cancel.swap(true, Ordering::Relaxed) {
                    *set_at.lock().unwrap() = Some(Instant::now());
                }
            };
            cancel.store(part == 0.0, Ordering::Relaxed);
            let start = Instant::now();
            let mut alignment = from.clone();
            let progress = Progress::new(&cancel, &report);
            let result = rematch(&tab, &audio, &mut alignment, bar, when, &progress);
            let late = set_at.lock().unwrap().unwrap_or(start).elapsed();
            if result.is_err() {
                assert_eq!(result, Err(PointError::Cancelled), "{part}");
                assert_eq!(&alignment, from);
                assert!(late < Duration::from_millis(200), "{part}: {late:?}");
            }
        }
    }
    let start = Instant::now();
    set(&tab, &audio, &mut got, 150, None).unwrap();
    println!(
        "ten minutes, the last point taken away: {:?}",
        start.elapsed()
    );
    assert_eq!(got, first);
}
