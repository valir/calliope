//! Points set by hand (plan 2.8): "this bar starts here". The bars between the points before and
//! after are matched again, as [`align`](crate::align) matches (with jumps over bars and over
//! parts of the recording) but with those ends held; nothing else moves.
//!
//! The bar times are a function of tab, audio, tempo, key and points: taking a point away gives
//! what there was without it, and without any point the result of [`align`](crate::align).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::Ordering;

use crate::align::{drums_help, lines, place, Alignment, Matching, Meter, Placed, Progress};
use crate::bars::{self, Line};
use crate::coarse::{coarse, Costs, END};
use crate::events::Tab;
use crate::features::{AudioFeatures, Features, Pitched, COARSE_STEP};
use crate::fine;
use crate::judge::{self, tempo_shift};
use crate::stft::FPS;

/// Cost per frame left out at an end that a point holds.
const HELD: f64 = 20.0;
/// Fine frames a stretch needs on both sides to be matched.
const MIN_FRAMES: usize = 10;
/// Between two points there is at least this share of the normal length of their bars.
const SHORTEST: f64 = 0.25;

/// Why a point was not taken. Nothing has changed then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointError {
    Cancelled,
    /// No such played bar, or a result of another tab.
    NoSuchBar,
    /// Before the start or after the end of the recording, whose length is given.
    Outside {
        bar: usize,
        length_ms: u32,
    },
    /// Not far enough after, or before, the point of the bar `other`.
    TooNear {
        bar: usize,
        other: usize,
        ms: u32,
    },
}

/// `m:ss.s`.
fn clock(ms: u32) -> String {
    let tenths = (u64::from(ms) + 50) / 100;
    format!("{}:{:02}.{}", tenths / 600, tenths % 600 / 10, tenths % 10)
}

impl fmt::Display for PointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            PointError::Cancelled => f.write_str("Cancelled."),
            PointError::NoSuchBar => f.write_str("The tab has no such bar."),
            PointError::Outside { bar, length_ms } => write!(
                f,
                "Bar {} cannot start here: the recording goes from 0:00.0 to {}.",
                bar + 1,
                clock(length_ms)
            ),
            PointError::TooNear { bar, other, ms } => write!(
                f,
                "Bar {} cannot start here: bar {} is set to {}.",
                bar + 1,
                other + 1,
                clock(ms)
            ),
        }
    }
}

impl std::error::Error for PointError {}

/// A point: played bar, and its time in ms.
type Point = (usize, u32);

fn seconds(ms: u32) -> f64 {
    f64::from(ms) / 1000.0
}

/// The frames `range` of the features.
fn part(f: &Features, range: std::ops::Range<usize>) -> Features {
    let of = |p: &Pitched| Pitched {
        chroma: p.chroma[range.clone()].to_vec(),
        active: p.active[range.clone()].to_vec(),
        onsets: p.onsets[range.clone()].to_vec(),
    };
    Features {
        frames: range.len(),
        pitched: std::array::from_fn(|g| f.pitched[g].as_ref().map(of)),
        drums: f.drums.as_ref().map(|d| d[range.clone()].to_vec()),
    }
}

/// What the stretches are matched from: coarse and fine frames of tab and audio, the bar lines.
struct Stretches<'a> {
    x: &'a Features,
    y: &'a Features,
    coarse_x: Features,
    coarse_y: &'a Features,
    lines: &'a [Line],
    drums_help: bool,
}

impl Stretches<'_> {
    /// The fine path from point `from` to point `to` (the tab's ends without them), in one
    /// piece between each two jumps; `None` inside when there is too little of tab or audio to
    /// match.
    fn path(
        &self,
        from: Option<Point>,
        to: Option<Point>,
        go: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<fine::Piece>>, PointError> {
        let fps = f64::from(FPS);
        let (n, m) = (self.x.frames, self.y.frames);
        let row = |p: Point| ((self.lines[p.0].time * fps).round_ties_even() as usize).min(n);
        let column = |p: Point| ((seconds(p.1) * fps).round_ties_even() as usize).min(m);
        // As the fine pass of `align`, which ends with the last whole coarse frame: frames past
        // the tab's end would bend the last bar line.
        let tail = self.coarse_x.frames * COARSE_STEP;
        let (r0, r1) = (from.map_or(0, row), to.map_or(tail.min(n), row));
        let (j0, j1) = (from.map_or(0, column), to.map_or(m, column));
        if r1.saturating_sub(r0) < MIN_FRAMES || j1.saturating_sub(j0) < MIN_FRAMES {
            return Ok(None);
        }
        // The coarse frames that hold them.
        let cover = |a: usize, b: usize, all: usize| {
            let first = a / COARSE_STEP;
            first..b.div_ceil(COARSE_STEP).max(first + 2).min(all)
        };
        let mut rows = cover(r0, r1, self.coarse_x.frames);
        let mut columns = cover(j0, j1, self.coarse_y.frames);
        // With the row and column of the point at the end: the bars before it can be left out
        // only by a jump to its bar.
        if let Some(p) = to {
            rows.end = rows
                .end
                .max(self.lines[p.0].row + 1)
                .min(self.coarse_x.frames);
            columns.end = columns
                .end
                .max(j1 / COARSE_STEP + 1)
                .min(self.coarse_y.frames);
        }
        if rows.is_empty() || columns.is_empty() {
            return Ok(None);
        }
        let (xs, ys) = (
            part(&self.coarse_x, rows.clone()),
            part(self.coarse_y, columns.clone()),
        );
        let costs = Costs::new(&xs, &ys, 0.5);
        let held = |p: Option<Point>| if p.is_some() { HELD } else { END };
        let mut bar = vec![false; xs.frames];
        let first = from.map_or(0, |p| p.0);
        let last = to.map_or(self.lines.len() - 1, |p| p.0 + 1);
        for line in &self.lines[first..last] {
            if let Some(b) = line
                .row
                .checked_sub(rows.start)
                .and_then(|i| bar.get_mut(i))
            {
                *b = true;
            }
        }
        let found = coarse(
            &costs,
            xs.frames,
            ys.frames,
            &bar,
            [held(from), held(to)],
            true,
            &mut |_| go(),
        )
        .ok_or(PointError::Cancelled)?;
        let path: Vec<_> = found
            .path
            .iter()
            .map(|s| s.moved(rows.start, columns.start))
            .collect();
        let ends = [from.is_some(), to.is_some()];
        fine::fine(self.x, self.y, &path, r0..r1, j0..j1, ends, &mut |_| go())
            .map(Some)
            .ok_or(PointError::Cancelled)
    }

    /// New times for the bars from point `from` (or the first bar) up to the one before point `to`
    /// (or the last bar); `end` too when the stretch reaches the tab's end.
    fn match_again(
        &self,
        from: Option<Point>,
        to: Option<Point>,
        bars: &mut [Option<f64>],
        end: &mut f64,
        go: &dyn Fn() -> bool,
    ) -> Result<(), PointError> {
        let count = bars.len();
        let first = from.map_or(0, |p| p.0);
        let last = to.map_or(count, |p| p.0);
        let length = self.y.frames as f64 / f64::from(FPS);
        let low = from.map_or(0.0, |p| seconds(p.1));
        let high = to.map_or(length, |p| seconds(p.1)).max(low);
        // The times of all bars in the pieces, and where the last of them ends.
        let found = match self.path(from, to, go)? {
            Some(pieces) => Some(
                bars::bar_times(self.lines, &pieces, length, &|| go())
                    .ok_or(PointError::Cancelled)?,
            ),
            None => None,
        };
        // The point's own bar keeps its time.
        let free = first + usize::from(from.is_some());
        for (q, bar) in bars.iter_mut().enumerate().take(last).skip(free) {
            *bar = match (&found, from, to) {
                (Some((times, _)), ..) => times[q],
                // Too little to match: evenly between the points.
                (None, Some(a), Some(b)) => {
                    let t = |q: usize| self.lines[q].time;
                    let part = (t(q) - t(a.0)) / (t(b.0) - t(a.0));
                    Some(low + part * (high - low))
                }
                (None, ..) => None,
            };
        }
        if let Some(p) = from {
            bars[p.0] = Some(seconds(p.1));
        }
        let mut before = low;
        for t in bars[first..last].iter_mut().flatten() {
            *t = t.min(high).max(before);
            before = *t;
        }
        if let (true, Some(drums)) = (self.drums_help, &self.y.drums) {
            // With the bar after, so that the last one has a length.
            let mut moved = bars[first..(last + 1).min(count)].to_vec();
            bars::drum_fit(&mut moved, drums);
            let mut before = low;
            for q in free..last {
                if let Some(t) = moved[q - first] {
                    before = t.min(high).max(before);
                    bars[q] = Some(before);
                }
            }
        }
        if to.is_none() {
            let start = bars.iter().rev().find_map(|&t| t).unwrap_or(0.0);
            *end = match &found {
                Some((_, end)) => *end,
                // Only the point's own bar has a time: it gets its normal length.
                None => start + self.lines[first + 1].time - self.lines[first].time,
            }
            .min(length)
            .max(start);
        }
        Ok(())
    }
}

/// Whether bar `bar` may start at `ms` beside the other points.
fn allowed(
    bar: usize,
    ms: i64,
    others: &BTreeMap<usize, u32>,
    length_ms: u32,
    (lines, pace): (&[Line], f64),
) -> Result<u32, PointError> {
    let ms = u32::try_from(ms)
        .ok()
        .filter(|&ms| ms <= length_ms)
        .ok_or(PointError::Outside { bar, length_ms })?;
    let shortest = |a: usize, b: usize| SHORTEST * 1000.0 * (lines[b].time - lines[a].time) * pace;
    if let Some((&other, &at)) = others.range(..bar).next_back() {
        if ms <= at || f64::from(ms - at) < shortest(other, bar) {
            return Err(PointError::TooNear { bar, other, ms: at });
        }
    }
    if let Some((&other, &at)) = others.range(bar + 1..).next() {
        if at <= ms || f64::from(at - ms) < shortest(bar, other) {
            return Err(PointError::TooNear { bar, other, ms: at });
        }
    }
    Ok(ms)
}

/// Sets (`Some`), moves or takes away (`None`) the point of the played bar `bar` (from 0): the
/// bar starts exactly `ms` after the start of the recording. The bars between the neighbouring
/// points are matched again, and [`Alignment::holes`], [`Alignment::doubtful`] and
/// [`Alignment::unheard`] made anew. Without any point left the result is that of
/// [`align`](crate::align) at the same tempo and key.
///
/// `alignment` must be of this tab and recording; of it [`Alignment::bars`], `end`, `points`,
/// `weak`, `fit.tempo` and `fit.key` are read, so one that was stored can be given (`margin`,
/// `q` and `coverage` are only carried along). After an error it is unchanged.
pub fn rematch(
    tab: &Tab,
    audio: &AudioFeatures,
    alignment: &mut Alignment,
    bar: usize,
    ms: Option<i64>,
    progress: &Progress,
) -> Result<(), PointError> {
    let count = tab.bars().len();
    if bar >= count || alignment.bars.len() != count {
        return Err(PointError::NoSuchBar);
    }
    let meter = Meter::new(progress);
    let cancel = meter.cancel();
    let go = || !cancel.load(Ordering::Relaxed);
    let (tempo, shift) = tempo_shift(alignment);
    let recording = audio.features();
    let matching = Matching {
        tab,
        audio: recording.packed(COARSE_STEP),
        meter,
    };
    let x = matching
        .features(tempo, shift)
        .map_err(|_| PointError::Cancelled)?;
    let coarse_x = x.packed(COARSE_STEP);
    let x = x.packed(1);
    let y = recording.packed(1);
    let lines = lines(tab, tempo, x.frames);

    let mut out = alignment.clone();
    out.points.retain(|&q, _| q < count);
    match ms {
        Some(ms) => {
            let length_ms = (y.frames as u64 * 1000 / u64::from(FPS)).min(u64::from(u32::MAX));
            let pace = bars::median_pace(&out.bars, out.end, &lines);
            let ms = allowed(bar, ms, &out.points, length_ms as u32, (&lines, pace))?;
            out.points.insert(bar, ms);
        }
        None => {
            if out.points.remove(&bar).is_none() {
                return Ok(());
            }
        }
    }

    if out.points.is_empty() {
        let run = matching
            .run(tempo, shift, true, 1.0)
            .map_err(|_| PointError::Cancelled)?
            .ok_or(PointError::Cancelled)?;
        let Placed { bars, end } = place(&matching, audio, (&x, &y), tempo, &run.coarse)
            .map_err(|_| PointError::Cancelled)?;
        (out.bars, out.end) = (bars, end);
    } else {
        let stretches = Stretches {
            x: &x,
            y: &y,
            coarse_x,
            coarse_y: &matching.audio,
            lines: &lines,
            drums_help: drums_help(&x, &y, audio),
        };
        // Before any stretch is matched: the drum stem looks at the bar after the stretch too.
        for (&q, &at) in &out.points {
            out.bars[q] = Some(seconds(at));
        }
        let point = |p: (&usize, &u32)| (*p.0, *p.1);
        let before = out.points.range(..bar).next_back().map(point);
        let after = out.points.range(bar + 1..).next().map(point);
        let parts = match out.points.get(&bar) {
            Some(&at) => vec![(before, Some((bar, at))), (Some((bar, at)), after)],
            None => vec![(before, after)],
        };
        for (from, to) in parts {
            // Nothing lies before a point on the first bar.
            if to.is_some_and(|p| p.0 == 0) {
                continue;
            }
            stretches.match_again(from, to, &mut out.bars, &mut out.end, &go)?;
        }
    }
    out.holes = bars::holes(&out.bars, out.end, &lines);
    judge::mark(tab, audio, (&x, &y), &mut out, cancel).ok_or(PointError::Cancelled)?;
    if !matching.meter.finish() {
        return Err(PointError::Cancelled);
    }
    *alignment = out;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_why_in_a_sentence() {
        let too_near = PointError::TooNear {
            bar: 16,
            other: 11,
            ms: 42_310,
        };
        assert_eq!(
            too_near.to_string(),
            "Bar 17 cannot start here: bar 12 is set to 0:42.3."
        );
        assert_eq!(clock(0), "0:00.0");
        assert_eq!(clock(59_999), "1:00.0");
        assert_eq!(clock(u32::MAX), "71582:47.3");
    }
}
