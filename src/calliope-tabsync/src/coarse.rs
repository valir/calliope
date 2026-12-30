//! The cost of a tab frame against an audio frame, and the coarse pass over all of tab x audio at
//! 5 frames per second, with jumps over bars that are not in the recording and over parts of the
//! recording that are not in the tab.

use crate::features::{Features, Pitched};

/// Weight of each group of [`crate::features::PITCHED`].
const WEIGHTS: [f64; 3] = [1.0, 0.8, 0.5];
/// Per frame: a step on one side only, a frame left out at an end, and each jump.
const PEN: f64 = 0.15;
pub(crate) const END: f64 = 0.3;
const JUMP: f64 = 6.0;
/// Rows between two looks at the cancel flag.
pub(crate) const CANCEL_ROWS: usize = 64;

/// Step codes.
const DIAGONAL: u8 = 0;
const TAB_ONLY: u8 = 1;
const AUDIO_ONLY: u8 = 2;
const START: u8 = 3;
const SKIP_TAB: u8 = 4;
const SKIP_AUDIO: u8 = 5;

/// The drum hits of tab and recording.
type Hits<'a> = (&'a [[f32; 3]], &'a [[f32; 3]]);

struct Compared<'a> {
    weight: f64,
    x: &'a Pitched,
    y: &'a Pitched,
}

/// What [`at`](Costs::at) compares: the tab's frames (`x`) with the recording's (`y`).
pub(crate) struct Costs<'a> {
    groups: Vec<Compared<'a>>,
    drums: Option<Hits<'a>>,
    /// Weight of onsets and of drums.
    detail: f64,
}

impl<'a> Costs<'a> {
    /// Groups present on both sides are compared. `detail`: 0.5 coarse, 2 fine.
    pub(crate) fn new(x: &'a Features, y: &'a Features, detail: f64) -> Costs<'a> {
        let groups = (0..3)
            .filter_map(|g| {
                Some(Compared {
                    weight: WEIGHTS[g],
                    x: x.pitched[g].as_ref()?,
                    y: y.pitched[g].as_ref()?,
                })
            })
            .collect();
        let drums = match (&x.drums, &y.drums) {
            (Some(x), Some(y)) => Some((x.as_slice(), y.as_slice())),
            _ => None,
        };
        Costs {
            groups,
            drums,
            detail,
        }
    }

    /// Cost of tab frame `i` against audio frame `j`.
    pub(crate) fn at(&self, i: usize, j: usize) -> f64 {
        // Thresholds are compared in f64: 3 of 10 frames (0.3 as f32) count as more than 0.3.
        let (mut s, mut t) = (0.0f64, 0.0f64);
        for g in &self.groups {
            let w = g.weight;
            let a = f64::from(g.x.active[i]) > 0.3;
            let b = f64::from(g.y.active[j]) > 0.3;
            if a && b {
                let mut dot = 0.0f64;
                for (x, y) in g.x.chroma[i].iter().zip(&g.y.chroma[j]) {
                    dot += f64::from(x * y);
                }
                s += w * (1.0 - dot);
                t += w;
            } else if a {
                // The tab plays, the recording is silent.
                s += w * 0.9;
                t += w;
            } else if b {
                // The recording plays, the tab says nothing: weak evidence.
                s += w * 0.35;
                t += w * 0.5;
            } else {
                s += w * 0.05;
                t += w * 0.5;
            }
            let (mut d, mut p) = (0.0f64, 0.0f64);
            for (x, y) in g.x.onsets[i].iter().zip(&g.y.onsets[j]) {
                d += f64::from((x - y).abs() * x);
                p += f64::from(*x);
            }
            if p > 0.1 {
                s += self.detail * w * d / p;
                t += self.detail * w;
            }
        }
        if let Some((x, y)) = self.drums {
            let (mut d, mut p) = (0.0f64, 0.0f64);
            for (x, y) in x[i].iter().zip(&y[j]) {
                d += f64::from((x - y).abs());
                p += f64::from(x.max(*y));
            }
            if p > 0.2 {
                s += self.detail * d / p;
                t += self.detail;
            }
        }
        s / t.max(1e-6)
    }
}

/// A point of the path: tab frame, audio frame, and the step that led there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Step {
    pub(crate) i: u32,
    pub(crate) j: u32,
    step: u8,
}

impl Step {
    /// The same point, counted from `rows` and `columns` earlier.
    pub(crate) fn moved(self, rows: usize, columns: usize) -> Step {
        Step {
            i: self.i + rows as u32,
            j: self.j + columns as u32,
            step: self.step,
        }
    }

    /// Whether the path jumped to get here.
    pub(crate) fn jumped(&self) -> bool {
        self.step == SKIP_TAB || self.step == SKIP_AUDIO
    }
}

pub(crate) struct Coarse {
    /// End cost / tab rows.
    pub(crate) v: f64,
    /// (end cost - all `END` and `JUMP` parts) / matched rows. Infinite without a path.
    pub(crate) q: f64,
    /// Matched rows / rows.
    pub(crate) coverage: f64,
    /// Empty when only the score was asked for.
    pub(crate) path: Vec<Step>,
}

/// Entries kept while a path is traced: step codes (1 byte each) and origins (2 bytes each).
fn kept(n: usize, m: usize, bar_rows: usize) -> (usize, usize) {
    (n * m, bar_rows * m)
}

/// The coarse pass over `n` tab frames and `m` audio frames, both at least 1 and below 65,536.
/// `bar[i]`: a bar starts in row i; with none set there are no jumps. `ends`: the cost per frame
/// left out at the start and at the end ([`END`], or more to hold an end). With `trace` the path is found too; else only `v` is, and
/// two rows of costs are all that is kept.
///
/// `tick` is called with a number of rows done since the last call; false from it cancels.
pub(crate) fn coarse(
    costs: &Costs,
    n: usize,
    m: usize,
    bar: &[bool],
    ends: [f64; 2],
    trace: bool,
    tick: &mut dyn FnMut(usize) -> bool,
) -> Option<Coarse> {
    assert!(n >= 1 && m >= 1 && bar.len() == n);
    // Rows and columns fit the 2 bytes of an origin.
    assert!(n <= usize::from(u16::MAX) && m <= usize::from(u16::MAX));

    let bar_rows = bar.iter().filter(|&&b| b).count();
    let (cells, jumps) = if trace { kept(n, m, bar_rows) } else { (0, 0) };
    let mut steps = vec![0u8; cells];
    // Where a jump into a bar row came from: a row (tab skip) or a column (audio skip).
    let mut origins: Vec<u16> = Vec::new();
    let mut origin_at = vec![usize::MAX; n];
    origins.reserve_exact(jumps);

    let mut above = vec![f32::INFINITY; m];
    let mut row = vec![f32::INFINITY; m];
    // Per column the best end of a bar above, minus END * its row; and that row.
    let mut best_end = vec![f32::INFINITY; m];
    let mut best_row = vec![0u16; m];
    let (mut end_cost, mut end_i, mut end_j) = (f64::INFINITY, n - 1, 0);

    for i in 0..n {
        if i % CANCEL_ROWS == 0 && !tick(if i == 0 { 0 } else { CANCEL_ROWS }) {
            return None;
        }
        let starts = bar[i];
        if i > 0 && starts {
            for j in 0..m {
                let v = f64::from(above[j]) - END * (i - 1) as f64;
                if v < f64::from(best_end[j]) {
                    best_end[j] = v as f32;
                    best_row[j] = (i - 1) as u16;
                }
            }
        }
        let origin = if trace && starts {
            origin_at[i] = origins.len();
            origins.resize(origins.len() + m, 0);
            origin_at[i]
        } else {
            0
        };
        // Best end in the row above, for skipping audio, and its column.
        let (mut skip, mut skip_j) = (f64::INFINITY, 0usize);
        for j in 0..m {
            let c = costs.at(i, j);
            let (mut b, mut step, mut from) = (f64::INFINITY, DIAGONAL, 0usize);
            // Equal costs: the first of these wins.
            if i == 0 || starts {
                b = ends[0] * (i + j) as f64;
                step = START;
            }
            if i > 0 {
                if j > 0 && f64::from(above[j - 1]) < b {
                    b = f64::from(above[j - 1]);
                    step = DIAGONAL;
                }
                if f64::from(above[j]) + PEN < b {
                    b = f64::from(above[j]) + PEN;
                    step = TAB_ONLY;
                }
            }
            if j > 0 && f64::from(row[j - 1]) + PEN < b {
                b = f64::from(row[j - 1]) + PEN;
                step = AUDIO_ONLY;
            }
            if i > 0 && starts {
                if j > 0 {
                    let v = f64::from(best_end[j - 1]) + END * (i - 1) as f64 + JUMP;
                    let source = usize::from(best_row[j - 1]);
                    if source < i - 1 && v < b {
                        b = v;
                        step = SKIP_TAB;
                        from = source;
                    }
                    let v = skip + JUMP + END * j as f64;
                    if v < b {
                        b = v;
                        step = SKIP_AUDIO;
                        from = skip_j;
                    }
                }
                let v = f64::from(above[j]) - END * (j + 1) as f64;
                if v < skip {
                    skip = v;
                    skip_j = j;
                }
            }
            let c = if step == AUDIO_ONLY { c * 0.5 } else { c };
            row[j] = (b + c) as f32;
            if trace {
                steps[i * m + j] = step;
                if starts {
                    origins[origin + j] = from as u16;
                }
            }
        }
        if i == n - 1 || bar[i + 1] {
            for (j, &d) in row.iter().enumerate() {
                let v = f64::from(d) + ends[1] * (n - 1 - i) as f64 + ends[1] * (m - 1 - j) as f64;
                if v < end_cost {
                    end_cost = v;
                    end_i = i;
                    end_j = j;
                }
            }
        }
        std::mem::swap(&mut above, &mut row);
    }

    let v = end_cost / n as f64;
    if !trace {
        return Some(Coarse {
            v,
            q: f64::INFINITY,
            coverage: 0.0,
            path: Vec::new(),
        });
    }

    let mut path = Vec::new();
    let (mut i, mut j) = (end_i, end_j);
    loop {
        let step = steps[i * m + j];
        path.push(Step {
            i: i as u32,
            j: j as u32,
            step,
        });
        match step {
            START => break,
            DIAGONAL => {
                i -= 1;
                j -= 1;
            }
            TAB_ONLY => i -= 1,
            AUDIO_ONLY => j -= 1,
            SKIP_TAB => {
                i = usize::from(origins[origin_at[i] + j]);
                j -= 1;
            }
            _ => {
                j = usize::from(origins[origin_at[i] + j]);
                i -= 1;
            }
        }
    }
    path.reverse();

    let (first, last) = (path[0], path[path.len() - 1]);
    let left_out = first.i as usize + first.j as usize + n - 1 - last.i as usize + m - 1;
    let mut skipped = END * (left_out - last.j as usize) as f64;
    let mut rows = 1;
    for w in path.windows(2) {
        let (from, to) = (w[0], w[1]);
        if to.i != from.i {
            rows += 1;
        }
        match to.step {
            SKIP_TAB => skipped += JUMP + END * f64::from(to.i - from.i - 1),
            // The column before can be the one just left: nothing is skipped then (-1).
            SKIP_AUDIO => skipped += JUMP + END * (f64::from(to.j) - f64::from(from.j) - 1.0),
            _ => {}
        }
    }
    Some(Coarse {
        v,
        q: (end_cost - skipped) / f64::from(rows),
        coverage: f64::from(rows) / n as f64,
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One group, one pitch class per frame (12: silence), an onset at every change.
    fn features(classes: &[usize]) -> Features {
        let mut p = Pitched::default();
        for (t, &class) in classes.iter().enumerate() {
            let mut chroma = [0.0; 12];
            let mut onsets = [0.0; 12];
            if class < 12 {
                chroma[class] = 1.0;
                if t == 0 || classes[t - 1] != class {
                    onsets[class] = 1.0;
                }
            }
            p.chroma.push(chroma);
            p.active.push(f32::from(u8::from(class < 12)));
            p.onsets.push(onsets);
        }
        Features {
            frames: classes.len(),
            pitched: [Some(p), None, None],
            drums: None,
        }
    }

    /// Bars of 4 frames with pitch classes of their own.
    fn bars(which: &[usize]) -> Vec<usize> {
        // Mixed well: no two bars alike, and none a shifted other one.
        let mix = |v: u64| {
            let v = (v + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            ((v ^ (v >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 40) as usize % 12
        };
        which
            .iter()
            .flat_map(|&b| (0..4).map(move |k| mix((b * 4 + k) as u64)))
            .collect()
    }

    fn run(x: &[usize], y: &[usize]) -> Coarse {
        let (x, y) = (features(x), features(y));
        let bar: Vec<bool> = (0..x.frames).map(|i| i % 4 == 0).collect();
        let costs = Costs::new(&x, &y, 0.5);
        let traced = coarse(
            &costs,
            x.frames,
            y.frames,
            &bar,
            [END; 2],
            true,
            &mut |_| true,
        )
        .unwrap();
        let score = coarse(
            &costs,
            x.frames,
            y.frames,
            &bar,
            [END; 2],
            false,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(traced.v, score.v);
        assert!(score.path.is_empty());
        traced
    }

    fn jumps(c: &Coarse) -> Vec<(u8, u32, u32)> {
        c.path
            .iter()
            .filter(|s| s.jumped())
            .map(|s| (s.step, s.i, s.j))
            .collect()
    }

    #[test]
    fn the_same_on_both_sides_is_a_diagonal() {
        let x = bars(&[0, 1, 2, 3, 4, 5]);
        let c = run(&x, &x);
        assert_eq!(c.path.len(), x.len());
        assert!(c.path.iter().all(|s| s.i == s.j && !s.jumped()));
        assert!(c.v.abs() < 1e-6 && c.q.abs() < 1e-6, "{} {}", c.v, c.q);
        assert_eq!(c.coverage, 1.0);
    }

    #[test]
    fn jumps_over_bars_and_over_audio() {
        // Twenty bars; eight of them that the other side does not have.
        let all: Vec<usize> = (0..20).collect();
        let without: Vec<usize> = all
            .iter()
            .copied()
            .filter(|b| !(4..12).contains(b))
            .collect();
        let c = run(&bars(&all), &bars(&without));
        // Tab rows 16..48 are not in the recording.
        assert_eq!(jumps(&c), [(SKIP_TAB, 48, 16)]);
        assert!((c.coverage - 0.6).abs() < 1e-9);
        assert!(c.q.abs() < 1e-6, "{}", c.q);

        let c = run(&bars(&without), &bars(&all));
        // Audio frames 16..48 are not in the tab.
        assert_eq!(jumps(&c), [(SKIP_AUDIO, 16, 48)]);
        assert_eq!(c.coverage, 1.0);
        assert!(c.q.abs() < 1e-6, "{}", c.q);
    }

    #[test]
    fn ten_minutes_keep_what_the_plan_says() {
        // 5 frames per second, a bar every 2 s.
        let (steps, origins) = kept(3000, 3000, 300);
        assert_eq!(steps, 9_000_000);
        assert!(origins * std::mem::size_of::<u16>() < 10_000_000);
    }

    #[test]
    fn one_frame_on_each_side_and_cancel() {
        let c = run(&[3], &[3]);
        assert_eq!((c.path.len(), c.coverage), (1, 1.0));
        let c = run(&[3], &bars(&[0, 1]));
        assert_eq!(c.path.len(), 1);
        let x = features(&vec![0; 200]);
        let costs = Costs::new(&x, &x, 0.5);
        let mut calls = Vec::new();
        let got = coarse(
            &costs,
            200,
            200,
            &[false; 200],
            [END; 2],
            true,
            &mut |rows| {
                calls.push(rows);
                calls.len() < 3
            },
        );
        assert!(got.is_none());
        assert_eq!(calls, [0, 64, 64]);
    }
}
