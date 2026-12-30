//! The matching on the generated band, whose bar times are known.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use calliope_tabsync::synth::{arrange, clock, render, song, RATE};
use calliope_tabsync::{
    align, Alignment, AudioFeatures, Group, Lane, Progress, Refusal, Tab, TabEvents,
};

const GROUPS: [Group; 4] = [Group::Guitar, Group::Bass, Group::Rest, Group::Drums];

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

fn run(events: &TabEvents, audio: &AudioFeatures) -> Result<Alignment, Refusal> {
    let (cancel, report) = (go(), |_| {});
    let tab = Tab::new(events).unwrap();
    align(&tab, audio, &Progress::new(&cancel, &report))
}

/// Every bar has a time within 50 ms of `truth` and 90 % within 20 ms.
fn assert_close<'a>(name: &str, got: impl IntoIterator<Item = &'a Option<f64>>, truth: &[f64]) {
    let off: Vec<f64> = got
        .into_iter()
        .zip(truth)
        .map(|(t, want)| (t.unwrap_or(f64::INFINITY) - want).abs())
        .collect();
    assert_eq!(off.len(), truth.len(), "{name}");
    let worst = off.iter().copied().fold(0.0, f64::max);
    let near = off.iter().filter(|&&d| d <= 0.02).count();
    println!(
        "{name}: worst {:.1} ms, {near} of {} within 20 ms",
        worst * 1e3,
        off.len()
    );
    assert!(worst <= 0.05, "{name}: {off:?}");
    assert!(near * 10 >= off.len() * 9, "{name}: {off:?}");
}

/// The bars of a whole matched song: all close, no holes, the end right.
fn assert_song(name: &str, got: &Alignment, times: &[f64]) {
    let count = times.len() - 1;
    assert_close(name, &got.bars, &times[..count]);
    assert!(
        (got.end - times[count]).abs() <= 0.05,
        "{name}: {}",
        got.end
    );
    assert_eq!(got.holes, [], "{name}");
}

fn guitar_only(mut events: TabEvents) -> TabEvents {
    events.notes.retain(|n| n[3] == 0);
    events
}

#[test]
fn bars_of_four_songs_with_stems_full_audio_and_one_guitar() {
    for seed in 0..4 {
        let (events, times) = (song(seed, 48), clock(seed, 48));
        let tracks = render(&events, &times, 0);
        let with_stems = stems(&tracks);

        let got = run(&events, &with_stems).unwrap();
        assert_song(&format!("seed {seed}, stems"), &got, &times);
        assert_eq!(got.fit.key, 0);
        assert!((got.fit.tempo - 1.0).abs() < 0.1 && !got.weak);

        let got = run(&events, &full_audio(&tracks)).unwrap();
        assert_song(&format!("seed {seed}, full audio"), &got, &times);
        assert_eq!(got.fit.key, 0);

        // No drums in the tab: the drum stem helps.
        let got = run(&guitar_only(events), &with_stems).unwrap();
        assert_song(&format!("seed {seed}, guitar only"), &got, &times);
        assert!(got.weak);
    }
}

#[test]
fn a_recording_a_semitone_lower() {
    for seed in 0..4 {
        let (events, times) = (song(seed, 48), clock(seed, 48));
        let got = run(&events, &stems(&render(&events, &times, -1))).unwrap();
        assert_eq!(got.fit.key, 1);
        assert_song(&format!("seed {seed}, semitone lower"), &got, &times);
    }
}

#[test]
fn a_file_tempo_far_from_the_recording() {
    for seed in 0..4 {
        let (events, times) = (song(seed, 48), clock(seed, 48));
        let audio = stems(&render(&events, &times, 0));
        for factor in [0.6, 1.7] {
            let mut tab = events.clone();
            tab.tempo = vec![(0, 120.0 * factor)];
            let got = run(&tab, &audio).unwrap();
            assert_song(&format!("seed {seed}, tempo x {factor}"), &got, &times);
            assert!(
                (got.fit.tempo * factor - 1.0).abs() < 0.1,
                "{}",
                got.fit.tempo
            );
        }
    }
}

#[test]
fn bars_cut_from_the_tab_leave_a_hole() {
    for seed in 0..4 {
        let (events, times) = (song(seed, 48), clock(seed, 48));
        let audio = stems(&render(&events, &times, 0));
        let order: Vec<usize> = (0..16).chain(24..48).collect();
        let got = run(&arrange(&events, &order), &audio).unwrap();
        let truth: Vec<f64> = order.iter().map(|&i| times[i]).collect();
        assert_close(&format!("seed {seed}, cut"), &got.bars, &truth);
        let [(bar, end)] = got.holes[..] else {
            panic!("seed {seed}: {:?}", got.holes);
        };
        assert_eq!(bar, 15);
        let length = got.bars[16].unwrap() - end;
        assert!(
            (length - (times[24] - times[16])).abs() <= 1.0,
            "seed {seed}: {length}"
        );
    }
}

#[test]
fn bars_written_twice_have_no_time() {
    for seed in 0..4 {
        let (events, times) = (song(seed, 48), clock(seed, 48));
        let audio = stems(&render(&events, &times, 0));
        let order: Vec<usize> = (0..16).chain(8..48).collect();
        let got = run(&arrange(&events, &order), &audio).unwrap();
        assert_eq!(got.bars.iter().filter(|b| b.is_none()).count(), 8);
        // Either copy may be the one without times: the others are the 48 bars in order.
        let timed = got.bars.iter().filter(|b| b.is_some());
        assert_close(&format!("seed {seed}, twice"), timed, &times[..48]);
    }
}

/// `song` repeats after 32 bars: a match one repeat off would be far from the clock, whose
/// tempo is never the same there.
#[test]
fn parts_that_come_again_are_not_matched_one_repeat_off() {
    for seed in 0..2 {
        let (events, times) = (song(seed, 64), clock(seed, 64));
        let got = run(&events, &stems(&render(&events, &times, 0))).unwrap();
        assert_song(&format!("seed {seed}, 64 bars"), &got, &times);

        // Eight bars played twice in a row, in tab and recording.
        let order: Vec<usize> = (0..24).chain(16..48).collect();
        let (events, times) = (arrange(&song(seed, 48), &order), clock(seed, 56));
        let got = run(&events, &stems(&render(&events, &times, 0))).unwrap();
        assert_song(&format!("seed {seed}, doubled in both"), &got, &times);
    }
}

#[test]
fn another_song_is_refused() {
    let (events, times) = (song(1, 48), clock(1, 48));
    let tracks = render(&events, &times, 0);
    for audio in [stems(&tracks), full_audio(&tracks)] {
        let got = run(&song(0, 48), &audio);
        let Err(Refusal::DoesNotFit(fit)) = got else {
            panic!("{got:?}");
        };
        println!("wrong tab: {fit:?}");
    }
}

#[test]
fn the_same_every_time_and_progress_only_rises() {
    let (events, times) = (song(3, 48), clock(3, 48));
    let audio = stems(&render(&events, &times, -1));
    let tab = Tab::new(&events).unwrap();
    let mut results = Vec::new();
    for _ in 0..2 {
        let cancel = go();
        let seen = Mutex::new(Vec::new());
        let report = |f: f64| seen.lock().unwrap().push(f);
        results.push(align(&tab, &audio, &Progress::new(&cancel, &report)));
        let seen = seen.into_inner().unwrap();
        assert!(seen.len() > 20);
        assert!(seen.windows(2).all(|w| w[1] > w[0]), "{seen:?}");
        assert!(seen[0] > 0.0 && seen[seen.len() - 1] == 1.0);
    }
    assert_eq!(results[0], results[1]);
}

#[test]
fn ten_minutes_and_cancel() {
    let (events, times) = (song(0, 300), clock(0, 300));
    let audio = stems(&render(&events, &times, 0));
    let tab = Tab::new(&events).unwrap();
    let start = Instant::now();
    let got = run(&events, &audio).unwrap();
    let took = start.elapsed();
    println!("ten minutes: {took:?}");
    assert!(took < Duration::from_secs(60));
    assert_song("ten minutes", &got, &times);

    // Cancelled early, in the middle and late.
    for part in [0.0, 0.3, 0.7, 0.98] {
        let cancel = go();
        let set = Mutex::new(None);
        let report = |f: f64| {
            if f >= part && !cancel.swap(true, Ordering::Relaxed) {
                *set.lock().unwrap() = Some(Instant::now());
            }
        };
        let got = align(&tab, &audio, &Progress::new(&cancel, &report));
        assert_eq!(got, Err(Refusal::Cancelled), "{part}");
        let late = set.lock().unwrap().unwrap().elapsed();
        assert!(late < Duration::from_millis(200), "{part}: {late:?}");
    }
    let cancel = AtomicBool::new(true);
    let report = |_| {};
    let got = align(&tab, &audio, &Progress::new(&cancel, &report));
    assert_eq!(got, Err(Refusal::Cancelled));
}

/// Tabs and recordings at the ends of what is accepted: an answer, whatever it is.
#[test]
fn odd_tabs_and_recordings_give_an_answer() {
    let (events, times) = (song(0, 8), clock(0, 8));
    let tracks = render(&events, &times, 0);
    let audio = stems(&tracks);
    let with = |bars: Vec<[u32; 3]>, notes: Vec<[u32; 4]>| TabEvents {
        bars,
        tempo: vec![(0, 120.0)],
        lanes: events.lanes.clone(),
        notes,
    };
    let many = |count: u32, ticks: u32| {
        (0..count)
            .map(|i| [i * ticks, (i + 1) * ticks, i])
            .collect::<Vec<_>>()
    };
    let every = |count: u32, step: u32| {
        (0..count)
            .map(|i| [i * step, step, 40 + i % 12, 0])
            .collect::<Vec<_>>()
    };
    let cases = [
        // One bar.
        with(many(1, 3840), every(16, 240)),
        // Nothing lasts a frame.
        with(many(1, 9), every(9, 1)),
        with(many(400, 1), every(400, 1)),
        // 5,000 bars of a few ticks.
        with(many(5000, 7), every(5000, 7)),
        // 30 minutes against 18 s.
        with(many(900, 3840), every(20_000, 172)),
        // No pitched notes, or none at all.
        with(
            many(8, 3840),
            events.notes.iter().copied().filter(|n| n[3] == 2).collect(),
        ),
        with(many(8, 3840), Vec::new()),
    ];
    for (k, tab) in cases.iter().enumerate() {
        let got = run(tab, &audio);
        println!("case {k}: {:?}", got.as_ref().map(|a| a.fit));
    }
    // Only drums: nothing to compare.
    assert_eq!(run(&cases[5], &audio), Err(Refusal::NothingToCompare));
    assert_eq!(run(&cases[6], &audio), Err(Refusal::NothingToCompare));

    // No audio, one sample, and less than a coarse frame of it.
    for length in [0, 1, 1000, 3000] {
        let short: Vec<(Group, Vec<f32>)> = tracks
            .iter()
            .map(|(g, s)| (*g, s[22_050..22_050 + length].to_vec()))
            .collect();
        for tab in [&events, &cases[3], &cases[4]] {
            let got = run(tab, &stems(&short));
            assert!(got.is_err(), "{length}: {got:?}");
        }
    }
    // A bass tab against a recording without a bass stem.
    let mut bass = events.clone();
    bass.lanes = vec![Lane {
        index: 1,
        program: 33,
        drums: false,
    }];
    bass.notes.retain(|n| n[3] == 1);
    let no_bass: Vec<(Group, Vec<f32>)> = tracks
        .iter()
        .filter(|t| t.0 != Group::Bass)
        .cloned()
        .collect();
    assert_eq!(run(&bass, &stems(&no_bass)), Err(Refusal::NothingToCompare));
}
