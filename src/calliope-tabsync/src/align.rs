//! The whole matching: which tempo, which key, whether the tab fits at all, and the time of
//! every bar.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::bars::{self, Line};
use crate::coarse::{coarse, Coarse, Costs, END};
use crate::events::{Tab, TICKS_PER_QUARTER};
use crate::features::{tab_features, AudioFeatures, Features, COARSE_STEP};
use crate::fine::{fine, interp};
use crate::judge::{self, Doubt};
use crate::stft::FPS;

/// Tempo factors tried.
const STARTS: [f64; 5] = [1.0, 1.3, 0.77, 1.7, 0.6];
/// Runs per start: the factor, and twice corrected by the pace found.
const TRIES: usize = 3;
/// Keys tried: semitones added to the tab.
const SHIFTS: std::ops::RangeInclusive<i32> = -6..=5;
/// A run that leaves out more of the tab than half does not count.
const COVERAGE: f64 = 0.5;
/// Worker threads for the tempo and key runs, the caller's one of them.
const THREADS: usize = 2;
/// Parts of the progress: all tempo runs, the other keys, the path of the winning key, the fine
/// pass with the bar times, and the red notes.
const UNITS: f64 = (STARTS.len() * TRIES) as f64 + 11.0 + 1.0 + 3.0 + 1.5;
/// Tempo factors beyond these are not taken.
pub(crate) const TEMPO: (f64, f64) = (0.4, 2.5);

/// How the matching is watched and stopped.
pub struct Progress<'a> {
    cancel: &'a AtomicBool,
    report: &'a (dyn Fn(f64) + Sync),
}

impl<'a> Progress<'a> {
    /// `report` gets fractions from 0 to 1 that only rise, from the matching's own threads.
    pub fn new(cancel: &'a AtomicBool, report: &'a (dyn Fn(f64) + Sync)) -> Progress<'a> {
        Progress { cancel, report }
    }
}

/// How well the tab fits the recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// Semitones the tab is written above the recording, -5 to 6.
    pub key: i32,
    /// The tab is played at its file tempo times this.
    pub tempo: f64,
    /// How much better the key is than the others are in the middle.
    pub margin: f64,
    /// Cost per matched frame: low is good.
    pub q: f64,
    /// Share of the tab that was matched.
    pub coverage: f64,
}

impl Fit {
    /// Whether the tab is taken to belong to the recording (plan 2.5).
    fn accepted(&self, full_audio: bool) -> bool {
        let (margin, q) = if full_audio {
            (0.075, 0.49)
        } else {
            (0.115, 0.45)
        };
        self.margin >= margin && self.q <= q && self.coverage >= COVERAGE
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alignment {
    /// Start of every played bar in seconds of the recording; `None`: not in the recording.
    /// The times never fall.
    pub bars: Vec<Option<f64>>,
    /// Where the last bar that has a time ends.
    pub end: f64,
    /// Bars followed by a part of the recording that is not in the tab: the bar, and where it
    /// ends (before the next one starts).
    pub holes: Vec<(usize, f64)>,
    pub fit: Fit,
    /// Fewer than two pitched groups and no drums could be compared: worth checking by ear.
    pub weak: bool,
    /// Played bars whose notes are all red, in every lane, and the rule that says so.
    pub doubtful: BTreeMap<usize, Doubt>,
    /// Chords that are not heard, red in their lane only: lane and tick of
    /// [`TabEvents`](crate::TabEvents), sorted.
    pub unheard: Vec<(u32, u32)>,
    /// Points set by hand with [`rematch`](crate::rematch): played bar, and where it starts in ms.
    pub points: BTreeMap<usize, u32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Refusal {
    Cancelled,
    /// No group of the tab has a counterpart in the recording, or one of them is too short.
    NothingToCompare,
    DoesNotFit(Fit),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::Cancelled => "Cancelled.",
            Refusal::NothingToCompare => "Nothing in this tab can be compared with the recording.",
            Refusal::DoesNotFit(_) => "This tab does not fit the recording. Nothing was saved.",
        })
    }
}

impl std::error::Error for Refusal {}

/// Progress in [`UNITS`], shared by the threads.
pub(crate) struct Meter<'a> {
    progress: &'a Progress<'a>,
    /// Units done, and the last fraction reported.
    done: Mutex<(f64, f64)>,
}

impl<'a> Meter<'a> {
    pub(crate) fn new(progress: &'a Progress<'a>) -> Meter<'a> {
        Meter {
            progress,
            done: Mutex::new((0.0, 0.0)),
        }
    }

    pub(crate) fn cancel(&self) -> &'a AtomicBool {
        self.progress.cancel
    }

    pub(crate) fn finish(&self) -> bool {
        self.add(UNITS)
    }

    /// Adds the units; false when cancelled.
    pub(crate) fn add(&self, units: f64) -> bool {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        done.0 += units;
        let fraction = (done.0 / UNITS).min(1.0);
        if fraction > done.1 {
            done.1 = fraction;
            (self.progress.report)(fraction);
        }
        !self.progress.cancel.load(Ordering::Relaxed)
    }
}

/// `count` jobs on [`THREADS`] threads; the results in the order of the jobs.
fn parallel<T: Send>(
    count: usize,
    job: impl Fn(usize) -> Result<T, Refusal> + Sync,
) -> Result<Vec<T>, Refusal> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut out = Vec::new();
        loop {
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= count {
                return out;
            }
            out.push((k, job(k)));
        }
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..THREADS).map(|_| s.spawn(work)).collect();
        let mut all = work();
        for other in others {
            match other.join() {
                Ok(part) => all.extend(part),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        all
    });
    all.sort_by_key(|r| r.0);
    all.into_iter().map(|r| r.1).collect()
}

/// What every run shares.
pub(crate) struct Matching<'a> {
    pub(crate) tab: &'a Tab,
    /// The recording's coarse frames.
    pub(crate) audio: Features,
    pub(crate) meter: Meter<'a>,
}

/// A coarse run at one tempo and key.
pub(crate) struct Run {
    tempo: f64,
    pub(crate) coarse: Coarse,
    /// Audio length / tab length per bar, in the middle.
    pace: f64,
}

impl Matching<'_> {
    pub(crate) fn features(&self, tempo: f64, shift: i32) -> Result<Features, Refusal> {
        tab_features(self.tab, tempo, shift, self.meter.progress.cancel)
            .map_err(|_| Refusal::Cancelled)
    }

    /// The start of every bar on the tab's time.
    fn starts(&self, tempo: f64) -> Vec<f64> {
        self.tab
            .bars()
            .iter()
            .map(|b| self.tab.seconds(b[0]) / tempo)
            .collect()
    }

    /// `None` when the tab is too short at this tempo to make a frame. `units`: its share of
    /// the progress.
    pub(crate) fn run(
        &self,
        tempo: f64,
        shift: i32,
        trace: bool,
        units: f64,
    ) -> Result<Option<Run>, Refusal> {
        let x = self.features(tempo, shift)?.packed(COARSE_STEP);
        let (n, m) = (x.frames, self.audio.frames);
        if n == 0 {
            return match self.meter.add(units) {
                true => Ok(None),
                false => Err(Refusal::Cancelled),
            };
        }
        let starts = self.starts(tempo);
        let rows: Vec<usize> = starts.iter().map(|&t| row_of(t, n)).collect();
        let mut bar = vec![false; n];
        for &r in &rows {
            bar[r] = true;
        }
        let costs = Costs::new(&x, &self.audio, 0.5);
        let mut done = 0;
        let coarse = coarse(&costs, n, m, &bar, [END; 2], trace, &mut |more| {
            done += more;
            self.meter.add(units * more as f64 / n as f64)
        })
        .ok_or(Refusal::Cancelled)?;
        if !self.meter.add(units * (n - done) as f64 / n as f64) {
            return Err(Refusal::Cancelled);
        }
        let pace = pace(&coarse, &starts, &rows);
        Ok(Some(Run {
            tempo,
            coarse,
            pace,
        }))
    }

    /// The run of a start tempo, corrected by the pace found.
    fn search(&self, start: f64) -> Result<Option<Run>, Refusal> {
        let mut used = 1;
        let mut run = self.run(start, 0, true, 1.0)?;
        while used < TRIES {
            let Some(r) = &run else { break };
            if (r.pace - 1.0).abs() < 0.03 {
                break;
            }
            let tempo = (r.tempo / r.pace).clamp(TEMPO.0, TEMPO.1);
            run = self.run(tempo, 0, true, 1.0)?;
            used += 1;
        }
        if !self.meter.add((TRIES - used) as f64) {
            return Err(Refusal::Cancelled);
        }
        Ok(run)
    }
}

/// The bar lines on the tab's own time at `tempo`: the start of every bar, then the end of the
/// last one. `frames`: the tab's fine frames at that tempo.
pub(crate) fn lines(tab: &Tab, tempo: f64, frames: usize) -> Vec<Line> {
    let rows = (frames / COARSE_STEP).max(1);
    tab.bars()
        .iter()
        // Each bar's start with its tempo, then the end of the last one with the tempo there.
        .map(|b| (b[0], b[0]))
        .chain(tab.bars().last().map(|b| (b[1], b[1] - 1)))
        .map(|(tick, beat_at)| {
            let time = tab.seconds(tick) / tempo;
            let per_tick = tab.seconds(beat_at + 1) - tab.seconds(beat_at);
            Line {
                time,
                row: row_of(time, rows),
                beat: per_tick * f64::from(TICKS_PER_QUARTER) / tempo,
            }
        })
        .collect()
}

/// Whether the drum stem is to help placing the bars: a tab without drums that says little.
pub(crate) fn drums_help(x: &Features, y: &Features, audio: &AudioFeatures) -> bool {
    let pitched = (0..3)
        .filter(|&g| x.pitched[g].is_some() && y.pitched[g].is_some())
        .count();
    x.drums.is_none() && pitched < 2 && !audio.is_full_audio()
}

/// Where the bars are.
pub(crate) struct Placed {
    pub(crate) bars: Vec<Option<f64>>,
    pub(crate) end: f64,
}

/// The fine pass along the coarse `path` and the bar times from it. `x`, `y`: the fine frames of
/// tab (at `tempo`) and audio.
pub(crate) fn place(
    matching: &Matching,
    audio: &AudioFeatures,
    (x, y): (&Features, &Features),
    tempo: f64,
    coarse: &Coarse,
) -> Result<Placed, Refusal> {
    let rows: usize = coarse.path.windows(2).filter(|w| w[0].i != w[1].i).count() + 1;
    let mut done = 0;
    let (n, m) = (x.frames, y.frames);
    let free = [false; 2];
    let pieces = fine(x, y, &coarse.path, 0..n, 0..m, free, &mut |more| {
        done += more;
        let all = (rows * COARSE_STEP) as f64;
        matching.meter.add(2.0 * more as f64 / all)
    })
    .ok_or(Refusal::Cancelled)?;

    let lines = lines(matching.tab, tempo, x.frames);
    let length = y.frames as f64 / f64::from(FPS);
    let cancel = matching.meter.cancel();
    let (mut times, mut end) =
        bars::bar_times(&lines, &pieces, length, &|| !cancel.load(Ordering::Relaxed))
            .ok_or(Refusal::Cancelled)?;

    if drums_help(x, y, audio) {
        if let Some(d) = &y.drums {
            bars::drum_fit(&mut times, d);
            let last = times.iter().rev().find_map(|&t| t).unwrap_or(0.0);
            end = end.max(last);
        }
    }
    Ok(Placed { bars: times, end })
}

/// The coarse row of a time on the tab.
fn row_of(time: f64, rows: usize) -> usize {
    let per_second = f64::from(FPS) / COARSE_STEP as f64;
    ((time * per_second).round_ties_even() as usize).min(rows - 1)
}

/// The median of (audio length / tab length) over the bars the path goes through.
fn pace(coarse: &Coarse, starts: &[f64], rows: &[usize]) -> f64 {
    // Per tab row of the path its first audio column.
    let (mut at, mut column) = (Vec::new(), Vec::new());
    for p in &coarse.path {
        if at.last() != Some(&f64::from(p.i)) {
            at.push(f64::from(p.i));
            column.push(f64::from(p.j));
        }
    }
    if at.is_empty() {
        return 1.0;
    }
    let per_second = f64::from(FPS) / COARSE_STEP as f64;
    let times: Vec<Option<f64>> = starts
        .iter()
        .zip(rows)
        .map(|(&t, &r)| {
            at.binary_search_by(|v| v.total_cmp(&(r as f64)))
                .is_ok()
                .then(|| interp(t * per_second, &at, &column) / per_second)
        })
        .collect();
    let paces = times
        .windows(2)
        .zip(starts.windows(2))
        .filter_map(|(t, s)| Some((t[1]? - t[0]?) / (s[1] - s[0])))
        .collect();
    bars::median_or_one(paces)
}

/// Lower is better; runs that leave out most of the tab are last.
fn score(run: &Option<Run>) -> f64 {
    match run {
        Some(r) if r.coarse.coverage >= COVERAGE => r.coarse.q,
        _ => 9.0,
    }
}

/// Finds the time of every played bar of `tab` in the recording behind `audio` (after
/// [`AudioFeatures::finish`]). Uses two threads; the same input gives the same result.
///
/// Each of the two threads keeps one byte per pair of coarse frames (5 per second) of tab and
/// audio, and two per played bar and audio frame: 11 MB for ten minutes of both. The tab's frames
/// are counted at the tempo tried: at factor 0.6 it has 1.7 times as many.
pub fn align(tab: &Tab, audio: &AudioFeatures, progress: &Progress) -> Result<Alignment, Refusal> {
    let recording = audio.features();
    let matching = Matching {
        tab,
        audio: recording.packed(COARSE_STEP),
        meter: Meter::new(progress),
    };
    if !matching.meter.add(0.0) {
        return Err(Refusal::Cancelled);
    }

    // The groups both sides have. A tab has the same ones at every tempo and key.
    let x = matching.features(1.0, 0)?;
    let pitched = (0..3)
        .filter(|&g| x.pitched[g].is_some() && recording.pitched[g].is_some())
        .count();
    let tab_has_drums = x.drums.is_some();
    let drums = tab_has_drums && recording.drums.is_some();
    drop(x);
    if pitched == 0 || matching.audio.frames == 0 {
        return Err(Refusal::NothingToCompare);
    }

    // The tempo. The first start is kept unless another one is clearly better.
    let mut runs = parallel(STARTS.len(), |k| matching.search(STARTS[k]))?;
    let mut best = 0;
    for k in 1..runs.len() {
        if score(&runs[k]) < score(&runs[best]) {
            best = k;
        }
    }
    if runs[0].is_some() && score(&runs[0]) < score(&runs[best]) + 0.02 {
        best = 0;
    }
    if runs[best].is_none() {
        best = runs.iter().position(Option::is_some).unwrap_or(0);
    }
    let Some(mut chosen) = runs.swap_remove(best) else {
        return Err(Refusal::NothingToCompare);
    };
    drop(runs);

    // The key: the lowest cost of all, not the best per matched frame (a path that leaves out
    // most of the tab can look very good).
    let others: Vec<i32> = SHIFTS.filter(|&s| s != 0).collect();
    let scores = parallel(others.len(), |k| {
        let run = matching.run(chosen.tempo, others[k], false, 1.0)?;
        Ok(run.map_or(f64::INFINITY, |r| r.coarse.v))
    })?;
    let mut costs: Vec<(i32, f64)> = others.iter().copied().zip(scores).collect();
    costs.insert(
        SHIFTS.clone().position(|s| s == 0).unwrap_or(0),
        (0, chosen.coarse.v),
    );
    let winner = costs
        .iter()
        .fold(costs[0], |a, &b| if b.1 < a.1 { b } else { a });
    let rest = costs.iter().filter(|c| c.0 != winner.0).map(|c| c.1);
    let margin = bars::median_or_one(rest.collect()) - winner.1;
    let shift = winner.0;
    if shift != 0 {
        chosen = matching
            .run(chosen.tempo, shift, true, 1.0)?
            .ok_or(Refusal::NothingToCompare)?;
    } else if !matching.meter.add(1.0) {
        return Err(Refusal::Cancelled);
    }

    let fit = Fit {
        key: -shift,
        tempo: chosen.tempo,
        margin,
        q: chosen.coarse.q,
        coverage: chosen.coarse.coverage,
    };
    if !fit.accepted(audio.is_full_audio()) {
        return Err(Refusal::DoesNotFit(fit));
    }

    let tempo = chosen.tempo;
    let x = matching.features(tempo, shift)?.packed(1);
    let y = recording.packed(1);
    let Placed { bars: times, end } = place(&matching, audio, (&x, &y), tempo, &chosen.coarse)?;
    let lines = lines(tab, tempo, x.frames);
    let mut out = Alignment {
        holes: bars::holes(&times, end, &lines),
        bars: times,
        end,
        fit,
        weak: pitched < 2 && !drums,
        doubtful: BTreeMap::new(),
        unheard: Vec::new(),
        points: BTreeMap::new(),
    };
    judge::mark(tab, audio, (&x, &y), &mut out, progress.cancel).ok_or(Refusal::Cancelled)?;
    if !matching.meter.finish() {
        return Err(Refusal::Cancelled);
    }
    Ok(out)
}
