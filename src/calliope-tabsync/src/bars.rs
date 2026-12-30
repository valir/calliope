//! From the fine path to the time of every bar line; long bars; the drum stem for tabs that
//! say little.

use crate::fine::{interp, Piece};
use crate::stft::FPS;

/// A bar that lasts this many times its normal length holds a part that is not in the tab.
const LONG: f64 = 3.5;
/// Beats of the path on each side of a bar line that give its time.
const BEATS: f64 = 2.0;

/// A bar line on the tab's own time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Line {
    pub(crate) time: f64,
    /// Coarse tab row it is in.
    pub(crate) row: usize,
    /// Seconds per beat there.
    pub(crate) beat: f64,
}

/// `lines`: the start of every bar, then the end of the last one.
/// Returns the time of every bar (`None`: not in the recording) and where the last one that has
/// a time ends; 0 when none has one. The times never fall and lie in `0..=length`.
pub(crate) fn bar_times(
    lines: &[Line],
    pieces: &[Piece],
    length: f64,
    go: &dyn Fn() -> bool,
) -> Option<(Vec<Option<f64>>, f64)> {
    let count = lines.len() - 1;
    let mut times: Vec<Option<f64>> = vec![None; count];
    let mut piece_of = vec![0usize; count];
    for (k, piece) in pieces.iter().enumerate() {
        let (first, last) = piece.rows;
        let from = lines[..count].partition_point(|l| l.row < first);
        let to = lines[..count].partition_point(|l| l.row <= last);
        for q in from..to {
            if q % 64 == 0 && !go() {
                return None;
            }
            times[q] = Some(line_time(lines[q], piece));
            piece_of[q] = k;
        }
    }
    let mut before = 0.0f64;
    for t in times.iter_mut().flatten() {
        *t = t.clamp(0.0, length).max(before);
        before = *t;
    }
    let end = match times.iter().rposition(Option::is_some) {
        Some(q) => line_time(lines[q + 1], &pieces[piece_of[q]])
            .clamp(0.0, length)
            .max(before),
        None => 0.0,
    };
    Some((times, end))
}

/// A straight line through the path two beats before and after the bar line, by least squares and
/// then three times with less weight for points far from it: its value at the bar line.
pub(crate) fn line_time(line: Line, piece: &Piece) -> f64 {
    // Both ends count: without the allowance the rounding of the beat would decide about a point
    // that is exactly two beats away.
    let reach = BEATS * line.beat + 1e-9;
    let from = piece.tab.partition_point(|&t| t < line.time - reach);
    let to = piece.tab.partition_point(|&t| t <= line.time + reach);
    let plain = || interp(line.time, &piece.tab, &piece.audio);
    if to - from < 5 {
        return plain();
    }
    let x = || piece.tab[from..to].iter().map(|t| t - line.time);
    let y = &piece.audio[from..to];
    let mut fit: Option<(f64, f64)> = None;
    for _ in 0..4 {
        // As numpy.polyfit's `w`: it multiplies the residuals, so their squares get w^2.
        let weight = |x: f64, y: f64| match fit {
            None => 1.0,
            Some((slope, at)) => (y - (slope * x + at)).abs().max(0.02).recip().powi(2),
        };
        let (mut s, mut sx, mut sy) = (0.0, 0.0, 0.0);
        for (x, &y) in x().zip(y) {
            let w = weight(x, y);
            s += w;
            sx += w * x;
            sy += w * y;
        }
        let (mx, my) = (sx / s, sy / s);
        let (mut xx, mut xy) = (0.0, 0.0);
        for (x, &y) in x().zip(y) {
            let w = weight(x, y);
            xx += w * (x - mx) * (x - mx);
            xy += w * (x - mx) * (y - my);
        }
        // All points at one tab time: no line.
        if xx <= s * 1e-12 {
            return plain();
        }
        let slope = xy / xx;
        fit = Some((slope, my - slope * mx));
    }
    fit.map_or_else(plain, |f| f.1)
}

/// Median of the values; 1 for none.
pub(crate) fn median_or_one(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 1.0;
    }
    v.sort_by(f64::total_cmp);
    (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0
}

/// Audio length / tab length of every bar whose two lines have a time.
fn paces(times: &[Option<f64>], end: f64, lines: &[Line]) -> Vec<Option<f64>> {
    let last = times.iter().rposition(Option::is_some);
    (0..times.len())
        .map(|q| {
            let next = if Some(q) == last {
                Some(end)
            } else {
                times.get(q + 1).copied().flatten()
            };
            Some((next? - times[q]?) / (lines[q + 1].time - lines[q].time))
        })
        .collect()
}

/// The median audio length / tab length of a bar; 1 when none can be told.
pub(crate) fn median_pace(times: &[Option<f64>], end: f64, lines: &[Line]) -> f64 {
    let median = median_or_one(paces(times, end, lines).into_iter().flatten().collect());
    if median.is_finite() && median > 0.0 {
        median
    } else {
        1.0
    }
}

/// Bars that last [`LONG`] times their normal length (tab length x median pace) or more: the bar,
/// and where it ends when it has the normal length. The rest is not in the tab.
pub(crate) fn holes(times: &[Option<f64>], end: f64, lines: &[Line]) -> Vec<(usize, f64)> {
    let paces = paces(times, end, lines);
    let median = median_or_one(paces.iter().flatten().copied().collect());
    paces
        .iter()
        .enumerate()
        .filter_map(|(q, pace)| {
            let long = median > 0.0 && pace.is_some_and(|p| p >= LONG * median);
            let normal = (lines[q + 1].time - lines[q].time) * median;
            Some((q, times[q]? + normal)).filter(|_| long)
        })
        .collect()
}

/// Moves each bar by up to 120 ms so that the eighths of the five bars around it meet the strokes
/// of the drum stem (`drums`: its onsets per frame), when that is clearly better.
pub(crate) fn drum_fit(times: &mut [Option<f64>], drums: &[[f32; 3]]) {
    const LAGS: i64 = 6;
    const NEAR: usize = 2;
    let fps = f64::from(FPS);
    let strength: Vec<[f64; 13]> = (0..times.len())
        .map(|q| {
            let mut sum = [0.0; 13];
            let (Some(a), Some(Some(b))) = (times[q], times.get(q + 1).copied()) else {
                return sum;
            };
            for eighth in 0..8 {
                let at = a + (b - a) * f64::from(eighth) / 8.0;
                let j = (at * fps).round_ties_even() as i64;
                let weight = if eighth % 2 == 0 { 1.0 } else { 0.5 };
                for (s, lag) in sum.iter_mut().zip(-LAGS..=LAGS) {
                    let hit = usize::try_from(j + lag).ok().and_then(|t| drums.get(t));
                    if let Some(row) = hit {
                        *s += f64::from(row[0].max(row[1]).max(row[2])) * weight;
                    }
                }
            }
            sum
        })
        .collect();
    let mut before = 0.0f64;
    for (q, time) in times.iter_mut().enumerate() {
        let Some(t) = time else { continue };
        let mut sum = [0.0f64; 13];
        for row in &strength[q.saturating_sub(NEAR)..(q + NEAR + 1).min(strength.len())] {
            for (s, v) in sum.iter_mut().zip(row) {
                *s += v;
            }
        }
        // The first of the largest.
        let best = (1..13).fold(0, |b, l| if sum[l] > sum[b] { l } else { b });
        if sum[best] > 0.0 && sum[best] > 1.25 * sum[LAGS as usize] {
            let mut part = 0.0;
            if best > 0 && best < 12 {
                let (a, b, c) = (sum[best - 1], sum[best], sum[best + 1]);
                let bend = a - 2.0 * b + c;
                if bend != 0.0 {
                    part = 0.5 * (a - c) / bend;
                }
            }
            *t += (best as f64 - LAGS as f64 + part) / fps;
        }
        *t = t.max(before);
        before = *t;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bars of 2 s from 0 on, `n + 1` lines.
    fn lines(n: usize) -> Vec<Line> {
        (0..=n)
            .map(|i| Line {
                time: 2.0 * i as f64,
                row: 10 * i,
                beat: 0.5,
            })
            .collect()
    }

    /// The path `audio = f(tab)` over the coarse rows `first..=last`.
    fn piece(first: usize, last: usize, f: impl Fn(f64) -> f64) -> Piece {
        let tab: Vec<f64> = (first * 10..(last + 1) * 10)
            .map(|i| i as f64 / 50.0)
            .collect();
        Piece {
            rows: (first, last),
            audio: tab.iter().map(|&t| f(t)).collect(),
            tab,
        }
    }

    #[test]
    fn a_line_through_the_path_that_ignores_strays() {
        let mut p = piece(0, 39, |t| 1.5 * t + 3.0);
        for k in (0..400).step_by(17) {
            p.audio[k] += 0.4;
        }
        let (times, end) = bar_times(&lines(4), &[p], 100.0, &|| true).unwrap();
        for (q, t) in times.iter().enumerate() {
            let want = 1.5 * 2.0 * q as f64 + 3.0;
            assert!((t.unwrap() - want).abs() < 0.002, "bar {q}: {t:?}");
        }
        assert!((end - 15.0).abs() < 0.002, "{end}");
    }

    #[test]
    fn bars_outside_the_pieces_have_no_time() {
        // Bars 2 and 3 are not in the recording; the audio goes on where bar 1 ended.
        let pieces = [piece(0, 19, |t| t + 1.0), piece(40, 59, |t| t - 3.0)];
        let (times, end) = bar_times(&lines(6), &pieces, 100.0, &|| true).unwrap();
        let got: Vec<Option<i64>> = times.iter().map(|t| t.map(|t| t.round() as i64)).collect();
        assert_eq!(got, [Some(1), Some(3), None, None, Some(5), Some(7)]);
        assert_eq!(end.round(), 9.0);
        assert!(holes(&times, end, &lines(6)).is_empty());
        assert!(bar_times(&lines(6), &pieces, 100.0, &|| false).is_none());
        let (none, end) = bar_times(&lines(3), &[], 100.0, &|| true).unwrap();
        assert_eq!((none, end), (vec![None; 3], 0.0));
    }

    #[test]
    fn a_bar_of_three_and_a_half_lengths_has_a_hole() {
        let times: Vec<Option<f64>> = [0.0, 2.0, 4.0, 11.0, 13.0].map(Some).to_vec();
        assert_eq!(holes(&times, 15.0, &lines(5)), [(2, 6.0)]);
        let times: Vec<Option<f64>> = [0.0, 2.0, 4.0, 10.9, 12.9].map(Some).to_vec();
        assert!(holes(&times, 14.9, &lines(5)).is_empty());
        // The last bar, up to the end.
        let times: Vec<Option<f64>> = [0.0, 2.0, 4.0].map(Some).to_vec();
        assert_eq!(holes(&times, 11.0, &lines(3)), [(2, 6.0)]);
    }

    #[test]
    fn bars_move_to_the_drum_strokes() {
        // Strokes on every quarter, 80 ms later than the bars say.
        let mut drums = vec![[0.0f32; 3]; 1000];
        for quarter in 0..36 {
            drums[quarter * 25 + 4] = [1.0, 0.0, 0.0];
        }
        let mut times: Vec<Option<f64>> = (0..8).map(|i| Some(2.0 * i as f64)).collect();
        drum_fit(&mut times, &drums);
        for (q, t) in times.iter().enumerate() {
            assert!(
                (t.unwrap() - (2.0 * q as f64 + 0.08)).abs() < 0.011,
                "{q} {t:?}"
            );
        }
        // Nothing to move to.
        let mut times = vec![Some(1.0), None, Some(5.0)];
        drum_fit(&mut times, &drums[..1]);
        assert_eq!(times, [Some(1.0), None, Some(5.0)]);
    }
}
