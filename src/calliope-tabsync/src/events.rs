//! The tab as it comes from the webview (untrusted), the checks on it, and its own time.

use serde::{Deserialize, Serialize};

/// Resolution of every tick in [`TabEvents`].
pub const TICKS_PER_QUARTER: u32 = 960;

const MAX_BARS: usize = 5_000;
const MAX_NOTES: usize = 100_000;
const MAX_TEMPO_CHANGES: usize = 10_000;
const MAX_LANES: usize = 64;
const MIN_BPM: f64 = 10.0;
const MAX_BPM: f64 = 1000.0;
const MAX_SECONDS: f64 = 30.0 * 60.0;
/// Used when the tab names no tempo at all.
const DEFAULT_BPM: f64 = 120.0;

/// The tab played out, with repeats and endings. Untrusted until [`Tab::new`] has accepted it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TabEvents {
    /// Start tick, end tick, index of the drawn bar; in played order.
    pub bars: Vec<[u32; 3]>,
    /// Tick, BPM.
    pub tempo: Vec<(u32, f64)>,
    pub lanes: Vec<Lane>,
    /// Tick, length in ticks, MIDI key, lane (the `index` of one of `lanes`).
    pub notes: Vec<[u32; 4]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lane {
    pub index: u32,
    /// MIDI program.
    pub program: u8,
    pub drums: bool,
}

/// What a lane is compared with: one stem each, `Rest` with vocals + other + piano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Guitar,
    Bass,
    Drums,
    Rest,
}

impl Group {
    pub fn of(lane: &Lane) -> Group {
        match lane.program {
            _ if lane.drums => Group::Drums,
            24..=31 => Group::Guitar,
            32..=39 => Group::Bass,
            _ => Group::Rest,
        }
    }
}

/// Whether the events are within the limits. The text says what is wrong.
pub fn check(e: &TabEvents) -> Result<(), String> {
    Tab::new(e).map(|_| ())
}

/// Events that passed the checks: what all matching functions take.
#[derive(Debug, Clone)]
pub struct Tab {
    bars: Vec<[u32; 3]>,
    lanes: Vec<Lane>,
    notes: Vec<[u32; 4]>,
    /// Stretches of one tempo from tick 0 on: first tick, its time from tick 0, seconds per tick.
    tempo: Vec<(u32, f64, f64)>,
    /// Time of the first bar's start from tick 0.
    origin: f64,
}

impl Tab {
    /// Checks the events and takes them over. A note that rings past the last bar is cut there.
    pub fn new(e: &TabEvents) -> Result<Tab, String> {
        // The counts come first: nothing below is allocated or walked before they hold.
        if e.bars.is_empty() {
            return Err("The tab has no bars.".into());
        }
        if e.bars.len() > MAX_BARS {
            return Err(format!("The tab has more than {MAX_BARS} played bars."));
        }
        if e.notes.len() > MAX_NOTES {
            return Err(format!("The tab has more than {MAX_NOTES} notes."));
        }
        if e.tempo.len() > MAX_TEMPO_CHANGES {
            return Err(format!(
                "The tab has more than {MAX_TEMPO_CHANGES} tempo changes."
            ));
        }
        if e.lanes.len() > MAX_LANES {
            return Err(format!("The tab has more than {MAX_LANES} lanes."));
        }
        for (i, &[start, end, _]) in e.bars.iter().enumerate() {
            if end <= start {
                return Err(format!("Bar {} of the tab has no length.", i + 1));
            }
            if i > 0 && start != e.bars[i - 1][1] {
                return Err(format!(
                    "Bar {} of the tab does not start where the bar before ends.",
                    i + 1
                ));
            }
        }
        // `contains` is false for NaN and the infinities.
        if !e
            .tempo
            .iter()
            .all(|(_, bpm)| (MIN_BPM..=MAX_BPM).contains(bpm))
        {
            return Err(format!(
                "The tab has a tempo outside {MIN_BPM} to {MAX_BPM} BPM."
            ));
        }
        for (i, lane) in e.lanes.iter().enumerate() {
            if lane.program > 127 {
                return Err("The tab has an instrument number over 127.".into());
            }
            if e.lanes[..i].iter().any(|l| l.index == lane.index) {
                return Err("The tab has two lanes with the same number.".into());
            }
        }
        let first = e.bars[0][0];
        let last = e.bars[e.bars.len() - 1][1];
        for &[tick, length, key, lane] in &e.notes {
            if key > 127 {
                return Err("The tab has a note with a key over 127.".into());
            }
            if !e.lanes.iter().any(|l| l.index == lane) {
                return Err("The tab has a note in an unknown lane.".into());
            }
            if tick < first || tick >= last || tick.checked_add(length).is_none() {
                return Err("The tab has a note outside its bars.".into());
            }
        }

        let mut changes = e.tempo.clone();
        // Stable: of two changes at one tick the later one holds.
        changes.sort_by_key(|c| c.0);
        let per_tick = |bpm: f64| 60.0 / (bpm * f64::from(TICKS_PER_QUARTER));
        let start_bpm = changes.first().map_or(DEFAULT_BPM, |c| c.1);
        let mut tempo = vec![(0, 0.0, per_tick(start_bpm))];
        for (tick, bpm) in changes {
            let (from, at, spt) = tempo[tempo.len() - 1];
            tempo.push((tick, at + f64::from(tick - from) * spt, per_tick(bpm)));
        }
        let mut tab = Tab {
            bars: e.bars.clone(),
            lanes: e.lanes.clone(),
            notes: e.notes.clone(),
            tempo,
            origin: 0.0,
        };
        tab.origin = tab.seconds(first);
        if tab.duration() > MAX_SECONDS {
            return Err("The tab is longer than 30 minutes.".into());
        }
        for note in &mut tab.notes {
            note[1] = note[1].min(last - note[0]);
        }
        Ok(tab)
    }

    /// Start tick, end tick, index of the drawn bar; in played order, without gaps.
    pub fn bars(&self) -> &[[u32; 3]] {
        &self.bars
    }

    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    /// Tick, length, MIDI key, lane; in the order given.
    pub fn notes(&self) -> &[[u32; 4]] {
        &self.notes
    }

    /// Time of a tick at the file's tempo, in seconds from the start of the first bar.
    pub fn seconds(&self, tick: u32) -> f64 {
        let i = self.tempo.partition_point(|s| s.0 <= tick);
        // The first stretch starts at tick 0, so `i` is at least 1.
        let (from, at, spt) = self.tempo[i - 1];
        at + f64::from(tick - from) * spt - self.origin
    }

    /// Length of the whole tab at the file's tempo, in seconds.
    pub fn duration(&self) -> f64 {
        self.seconds(self.bars[self.bars.len() - 1][1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAR: u32 = 4 * TICKS_PER_QUARTER;

    fn lane(index: u32, program: u8, drums: bool) -> Lane {
        Lane {
            index,
            program,
            drums,
        }
    }

    fn two_bars() -> TabEvents {
        TabEvents {
            bars: vec![[0, BAR, 0], [BAR, 2 * BAR, 1]],
            tempo: vec![(0, 120.0)],
            lanes: vec![lane(0, 29, false)],
            notes: vec![[0, 480, 40, 0]],
        }
    }

    fn refused(change: impl FnOnce(&mut TabEvents), text: &str) {
        let mut e = two_bars();
        change(&mut e);
        let got = check(&e).expect_err("accepted");
        assert!(got.contains(text), "{got:?} does not say {text:?}");
        assert_eq!(Tab::new(&e).unwrap_err(), got);
    }

    fn many_bars(n: u32) -> Vec<[u32; 3]> {
        (0..n).map(|i| [i * 100, (i + 1) * 100, i]).collect()
    }

    #[test]
    fn accepts_a_plain_tab_and_the_limits_themselves() {
        assert_eq!(check(&two_bars()), Ok(()));
        let e = TabEvents {
            bars: many_bars(MAX_BARS as u32),
            tempo: vec![(0, 1000.0); MAX_TEMPO_CHANGES],
            lanes: (0..MAX_LANES as u32).map(|i| lane(i, 127, false)).collect(),
            notes: vec![[0, 1, 127, 63]; MAX_NOTES],
        };
        assert_eq!(check(&e), Ok(()));
    }

    #[test]
    fn refuses_counts() {
        refused(|e| e.bars.clear(), "no bars");
        refused(
            |e| e.bars = many_bars(MAX_BARS as u32 + 1),
            "5000 played bars",
        );
        refused(
            |e| e.notes = vec![[0, 1, 40, 0]; MAX_NOTES + 1],
            "100000 notes",
        );
        refused(
            |e| e.tempo = vec![(0, 120.0); MAX_TEMPO_CHANGES + 1],
            "10000 tempo changes",
        );
        refused(
            |e| e.lanes = (0..65).map(|i| lane(i, 0, false)).collect(),
            "64 lanes",
        );
    }

    #[test]
    fn refuses_bars_with_gaps_or_without_length() {
        refused(|e| e.bars[1][0] = BAR + 1, "does not start where");
        refused(|e| e.bars[1][0] = BAR - 1, "does not start where");
        refused(|e| e.bars[1][1] = BAR, "no length");
        refused(|e| e.bars[0] = [BAR, 0, 0], "no length");
    }

    #[test]
    fn refuses_bad_tempo() {
        for bpm in [
            9.9,
            1000.1,
            0.0,
            -120.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            refused(|e| e.tempo.push((BAR, bpm)), "tempo outside");
        }
    }

    #[test]
    fn refuses_bad_notes_and_lanes() {
        refused(|e| e.notes[0][2] = 128, "key over 127");
        refused(|e| e.notes[0][2] = u32::MAX, "key over 127");
        refused(|e| e.lanes[0].program = 128, "instrument number over 127");
        refused(|e| e.notes[0][3] = 1, "unknown lane");
        refused(|e| e.lanes.clear(), "unknown lane");
        refused(|e| e.lanes.push(lane(0, 33, false)), "same number");
        refused(|e| e.notes[0][0] = 2 * BAR, "outside its bars");
        refused(|e| e.notes[0][0] = u32::MAX, "outside its bars");
        refused(
            |e| e.notes[0] = [1, u32::MAX, 40, 0],
            "outside its bars", // u32 overflow of tick + length
        );
        refused(
            |e| {
                e.bars = vec![[BAR, 2 * BAR, 0]];
                e.notes[0][0] = BAR - 1;
            },
            "outside its bars",
        );
    }

    #[test]
    fn refuses_more_than_30_minutes() {
        // At 120 BPM a tick is 1/1920 s.
        let limit = 30 * 60 * 1920;
        let mut e = two_bars();
        e.bars = vec![[0, limit, 0]];
        assert_eq!(check(&e), Ok(()));
        refused(|e| e.bars = vec![[0, limit + 2, 0]], "30 minutes");
        refused(|e| e.bars = vec![[0, u32::MAX, 0]], "30 minutes");
        // Within the tick range, but slow enough to last too long.
        refused(
            |e| {
                e.tempo = vec![(0, 10.0)];
                e.bars = vec![[0, 400 * BAR, 0]];
            },
            "30 minutes",
        );
    }

    #[test]
    fn a_note_past_the_last_bar_is_cut() {
        let mut e = two_bars();
        e.notes[0] = [2 * BAR - 10, 1_000, 40, 0];
        assert_eq!(Tab::new(&e).unwrap().notes()[0], [2 * BAR - 10, 10, 40, 0]);
    }

    #[test]
    fn ticks_become_seconds() {
        let mut e = two_bars();
        // Out of order on purpose; the later of two changes at one tick holds.
        e.tempo = vec![(BAR, 100.0), (0, 120.0), (BAR, 60.0)];
        let tab = Tab::new(&e).unwrap();
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
        close(tab.seconds(0), 0.0);
        close(tab.seconds(960), 0.5);
        close(tab.seconds(BAR), 2.0);
        close(tab.seconds(BAR + 960), 3.0);
        close(tab.duration(), 6.0);
    }

    #[test]
    fn time_starts_at_the_first_bar() {
        let mut e = two_bars();
        e.bars = vec![[BAR, 2 * BAR, 0]];
        e.notes[0][0] = BAR;
        e.tempo = vec![(BAR + 960, 60.0)];
        let tab = Tab::new(&e).unwrap();
        // Before the first change its tempo holds.
        assert_eq!(tab.seconds(BAR), 0.0);
        assert!((tab.duration() - 4.0).abs() < 1e-9);
        e.tempo.clear();
        assert!((Tab::new(&e).unwrap().duration() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn lanes_fall_into_groups() {
        for (program, group) in [
            (23, Group::Rest),
            (24, Group::Guitar),
            (31, Group::Guitar),
            (32, Group::Bass),
            (39, Group::Bass),
            (40, Group::Rest),
        ] {
            assert_eq!(Group::of(&lane(0, program, false)), group, "{program}");
        }
        assert_eq!(Group::of(&lane(0, 30, true)), Group::Drums);
    }

    #[test]
    fn reads_the_webview_json() {
        let text = r#"{"bars":[[0,3840,0]],"tempo":[[0,120]],
            "lanes":[{"index":0,"program":29,"drums":false}],"notes":[[0,480,40,0]]}"#;
        let e: TabEvents = serde_json::from_str(text).unwrap();
        assert_eq!(e.bars, [[0, 3840, 0]]);
        assert_eq!(e.tempo, [(0, 120.0)]);
        assert_eq!(e.notes, [[0, 480, 40, 0]]);
        assert_eq!(check(&e), Ok(()));
    }
}
