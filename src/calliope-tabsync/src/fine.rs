//! The fine pass at 50 frames per second: one piece of the coarse path between two jumps at a
//! time, in a band of a second on both sides of it.

use crate::coarse::{Costs, Step, CANCEL_ROWS};
use crate::features::{Features, COARSE_STEP};
use crate::stft::FPS;

const PEN: f64 = 0.25;
/// Per audio frame left out at the ends of a piece.
const EDGE: f64 = 0.3;
/// Fine frames of the band on each side of the coarse path.
const BAND: f64 = 50.0;

/// One piece of the path between two jumps.
pub(crate) struct Piece {
    /// First and last coarse tab row.
    pub(crate) rows: (usize, usize),
    /// Time on the tab and in the recording of every point, in seconds; neither ever falls.
    pub(crate) tab: Vec<f64>,
    pub(crate) audio: Vec<f64>,
}

/// `np.interp`: linear between the points, the end values outside. `xs` rises.
pub(crate) fn interp(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
    let i = xs.partition_point(|&v| v <= x);
    if i == 0 {
        ys[0]
    } else if i == xs.len() {
        ys[i - 1]
    } else {
        ys[i - 1] + (x - xs[i - 1]) * (ys[i] - ys[i - 1]) / (xs[i] - xs[i - 1])
    }
}

/// The band of audio frames `lo..hi` of every fine row of the piece with the coarse points
/// `path`, within `from..to` (at least 2 frames).
fn band(path: &[Step], rows: std::ops::Range<usize>, from: usize, to: usize) -> Vec<[usize; 2]> {
    // Per coarse row its first and its last column.
    let (mut at, mut first, mut last) = (Vec::new(), Vec::new(), Vec::new());
    for p in path {
        if at.last() != Some(&f64::from(p.i)) {
            at.push(f64::from(p.i));
            first.push(f64::from(p.j));
            last.push(f64::from(p.j));
        } else if let Some(l) = last.last_mut() {
            *l = f64::from(p.j);
        }
    }
    let step = COARSE_STEP as f64;
    // As numpy's clip: the upper limit wins.
    let clip = |v: f64, low: usize, high: usize| v.max(low as f64).min(high as f64) as usize;
    let mut out: Vec<[usize; 2]> = rows
        .map(|row| {
            let i = row as f64 / step;
            [
                clip(interp(i, &at, &first) * step - BAND, from, to - 2),
                clip(interp(i, &at, &last) * step + BAND, from + 2, to),
            ]
        })
        .collect();
    join(&mut out);
    out
}

/// Makes the band's limits rise and each row reachable from the one above.
fn join(out: &mut [[usize; 2]]) {
    let mut least = usize::MAX;
    for r in out.iter_mut().rev() {
        least = least.min(r[0]);
        r[0] = least;
    }
    let mut most = 0;
    let mut before = usize::MAX;
    for r in out {
        most = most.max(r[1]);
        // Each row can be reached from the one above, whatever the coarse path did.
        r[0] = r[0].min(before);
        r[1] = most.max(r[0] + 2);
        before = r[1];
    }
}

/// The fine path of one stretch without jumps: the tab frames `rows` against the audio frames
/// `audio` (both at least 2), around the coarse `path` (counted from the first frame of each).
/// `held`: the path starts, or ends, at that end of the audio.
pub(crate) fn held(
    costs: &Costs,
    path: &[Step],
    rows: std::ops::Range<usize>,
    audio: std::ops::Range<usize>,
    held: [bool; 2],
    tick: &mut dyn FnMut(usize) -> bool,
) -> Option<Piece> {
    let (from, to) = (audio.start, audio.end);
    let (r0, r1) = (rows.start, rows.end);
    let mut band = band(path, rows, from, to);
    if let (true, Some(first)) = (held[0], band.first_mut()) {
        *first = [from, from + 2];
    }
    if let (true, Some(last)) = (held[1], band.last_mut()) {
        *last = [to - 2, to];
    }
    join(&mut band);
    for r in &mut band {
        *r = [r[0] - from, r[1] - from];
    }
    let points = warp(costs, r0, from, to - from, &band, tick)?;
    let fps = f64::from(FPS);
    Some(Piece {
        rows: (r0 / COARSE_STEP, (r1 - 1) / COARSE_STEP),
        tab: points.iter().map(|p| (p.0 + r0) as f64 / fps).collect(),
        audio: points.iter().map(|p| (p.1 + from) as f64 / fps).collect(),
    })
}

/// Banded warping of the tab frames `rows` against the audio frames from `offset` on (`band`
/// counts from there): the path as (row in `rows`, column from `offset`).
fn warp(
    costs: &Costs,
    first_row: usize,
    offset: usize,
    columns: usize,
    band: &[[usize; 2]],
    tick: &mut dyn FnMut(usize) -> bool,
) -> Option<Vec<(usize, usize)>> {
    let n = band.len();
    // Where each row's step codes start.
    let mut start = Vec::with_capacity(n);
    let mut cells = 0;
    let mut width = 0;
    for &[lo, hi] in band {
        start.push(cells);
        cells += hi - lo;
        width = width.max(hi - lo);
    }
    let mut steps = vec![0u8; cells];
    let mut above = vec![f32::INFINITY; width];
    let mut row = vec![f32::INFINITY; width];

    for (i, &[lo, hi]) in band.iter().enumerate() {
        if i % CANCEL_ROWS == 0 && !tick(if i == 0 { 0 } else { CANCEL_ROWS }) {
            return None;
        }
        for j in lo..hi {
            let c = costs.at(first_row + i, offset + j);
            let (mut b, mut step) = (f64::INFINITY, 0u8);
            if i == 0 {
                b = EDGE * j as f64;
                step = 3;
            } else {
                let [plo, phi] = band[i - 1];
                if j > plo && j - 1 < phi {
                    b = f64::from(above[j - 1 - plo]);
                }
                if (plo..phi).contains(&j) && f64::from(above[j - plo]) + PEN < b {
                    b = f64::from(above[j - plo]) + PEN;
                    step = 1;
                }
            }
            if j > lo && f64::from(row[j - 1 - lo]) + PEN < b {
                b = f64::from(row[j - 1 - lo]) + PEN;
                step = 2;
            }
            let c = if step == 2 { c * 0.5 } else { c };
            row[j - lo] = (b + c) as f32;
            steps[start[i] + j - lo] = step;
        }
        std::mem::swap(&mut above, &mut row);
    }

    let [lo, hi] = band[n - 1];
    let (mut best, mut j) = (f64::INFINITY, lo);
    for k in lo..hi {
        let v = f64::from(above[k - lo]) + EDGE * (columns as f64 - 1.0 - k as f64);
        if v < best {
            best = v;
            j = k;
        }
    }
    let mut i = n - 1;
    let mut path = Vec::new();
    loop {
        path.push((i, j));
        let step = steps[start[i] + j - band[i][0]];
        if step == 3 {
            break;
        }
        if step != 2 {
            i -= 1;
        }
        if step != 1 {
            j -= 1;
        }
    }
    path.reverse();
    Some(path)
}

/// The fine path of every piece of the coarse `path`. `x`, `y`: the features of tab and audio at
/// 50 frames per second; the coarse ones had a tenth of these, rounded down.
pub(crate) fn fine(
    x: &Features,
    y: &Features,
    path: &[Step],
    tick: &mut dyn FnMut(usize) -> bool,
) -> Option<Vec<Piece>> {
    let costs = Costs::new(x, y, 2.0);
    let (n, m) = (x.frames, y.frames);
    let fps = f64::from(FPS);
    let mut cuts = vec![0];
    cuts.extend((1..path.len()).filter(|&t| path[t].jumped()));
    cuts.push(path.len());

    let mut pieces: Vec<Piece> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let part = &path[a..b];
        let (head, tail) = (part[0], part[part.len() - 1]);
        let r0 = head.i as usize * COARSE_STEP;
        let r1 = n.min((tail.i as usize + 1) * COARSE_STEP);
        let mut from = match a {
            0 => 0,
            _ => (head.j as usize * COARSE_STEP).saturating_sub(25),
        };
        let to = match b == path.len() {
            true => m,
            false => m.min(tail.j as usize * COARSE_STEP + 35),
        };
        // Not before the end of the piece before.
        if let Some(&end) = pieces.last().and_then(|p| p.audio.last()) {
            from = from.max((end * fps) as usize + 1);
        }
        let from = from.min(to.saturating_sub(2));
        let band: Vec<[usize; 2]> = band(part, r0..r1, from, to)
            .into_iter()
            .map(|[lo, hi]| [lo - from, hi - from])
            .collect();
        let points = warp(&costs, r0, from, to - from, &band, tick)?;
        pieces.push(Piece {
            rows: (head.i as usize, tail.i as usize),
            tab: points.iter().map(|p| (p.0 + r0) as f64 / fps).collect(),
            audio: points.iter().map(|p| (p.1 + from) as f64 / fps).collect(),
        });
    }
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_as_numpy() {
        let (xs, ys) = ([1.0, 2.0, 4.0], [10.0, 20.0, 0.0]);
        for (x, want) in [
            (0.0, 10.0),
            (1.0, 10.0),
            (1.5, 15.0),
            (3.0, 10.0),
            (9.0, 0.0),
        ] {
            assert_eq!(interp(x, &xs, &ys), want, "{x}");
        }
        assert_eq!(interp(5.0, &[1.0], &[7.0]), 7.0);
    }
}
