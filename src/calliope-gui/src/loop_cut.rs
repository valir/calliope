//! What a loop covers in its source: the rounding, first-beat floor and next-beat rule of the Player's loop Play,
//! as pure functions, so the Player and the loop export cannot drift apart. No IO.

use std::path::PathBuf;

use crate::metronome::{count_in_plan, CountIn};
use crate::player::LOOP_INCOMPLETE;
use crate::player_state::LoopRec;
use crate::tempo_map::{Boundary, TempoMap};

/// The sample rate of every export.
pub const EXPORT_RATE: u32 = 44_100;

const NO_AUDIO: &str = "This loop has no audio to export";

/// The range of a loop, in frames at the rate it was cut at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopCut {
    /// The first frame of the source that is used.
    pub from: u64,
    pub frames: u64,
    /// The range ends where the source does.
    pub to_end: bool,
    /// The Player's count-in that precedes the range, if any.
    pub count_in: Option<CountIn>,
}

/// One loop of an open track, ready to be exported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopTake {
    /// The track id.
    pub id: String,
    /// The loop's number as the Loops box shows it (from 1).
    pub number: usize,
    /// Key of the selected source.
    pub source: String,
    /// The source's file in the track folder (the folder included).
    pub file: PathBuf,
    pub cut: LoopCut,
}

/// The frame nearest to `ms`, within `0..=total`.
pub(crate) fn frame_of_ms(ms: f64, rate: u32, total: u64) -> u64 {
    ((ms * f64::from(rate) / 1000.0).round().max(0.0) as u64).min(total)
}

pub(crate) fn boundary_ms(tempo: &TempoMap, b: Boundary) -> f64 {
    match b {
        Boundary::Ms { ms } => ms,
        Boundary::Tick { tick } => tempo.ms_at(tick),
    }
}

/// Song frames from a start at `ms` to the next beat of the grid (0 on a beat or without a tempo).
pub(crate) fn beat_lead(tempo: &TempoMap, ms: f64, rate: u32, total: u64) -> u64 {
    let bpm = tempo.bpm_at(ms);
    if bpm <= 0.0 {
        return 0;
    }
    let half_frame = 500.0 / f64::from(rate.max(1));
    let beat = 60000.0 / bpm;
    match tempo.beats_in(ms - half_frame, ms + 2.0 * beat).first() {
        Some(&(g, _)) => frame_of_ms(g, rate, total).saturating_sub(frame_of_ms(ms, rate, total)),
        None => 0,
    }
}

/// What the loop Play plays at 100 %, in a source of `total` frames at `rate`. With a count-in the range starts at
/// the next beat; a loop without a beat inside it is kept whole.
pub(crate) fn loop_cut(
    tempo: &TempoMap,
    l: &LoopRec,
    rate: u32,
    total: u64,
) -> Result<LoopCut, String> {
    let end = l.end.ok_or(LOOP_INCOMPLETE)?;
    let start_ms = boundary_ms(tempo, l.start).max(tempo.play_start_ms());
    let start = frame_of_ms(start_ms, rate, total);
    let end = frame_of_ms(boundary_ms(tempo, end), rate, total);
    if end <= start {
        return Err(NO_AUDIO.into());
    }
    let bpm = tempo.bpm_at(start_ms);
    let count_in = (l.count_in && !tempo.is_empty() && bpm > 0.0).then(|| count_in_plan(bpm, rate));
    let mut from = start;
    if count_in.is_some() {
        let next_beat = start + beat_lead(tempo, start_ms, rate, total);
        if next_beat < end {
            from = next_beat;
        }
    }
    Ok(LoopCut {
        from,
        frames: end - from,
        to_end: end == total,
        count_in,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempo_map::{SectionMeta, Segment};

    fn segment(start_ms: f64, bpm: f64) -> Segment {
        Segment {
            start_ms,
            bpm,
            detected_ms: None,
            on_beat: false,
            found_ms: None,
            meta: SectionMeta::new_section(),
        }
    }

    fn map(segments: Vec<Segment>) -> TempoMap {
        TempoMap {
            segments,
            ..TempoMap::default()
        }
    }

    fn lp(start: Boundary, end: Option<Boundary>, count_in: bool) -> LoopRec {
        LoopRec {
            id: "loop-1".into(),
            start,
            end,
            repeat: true,
            count_in,
            training: None,
            extra: Default::default(),
        }
    }

    fn ticks(a: i64, b: i64, count_in: bool) -> LoopRec {
        let t = |tick| Boundary::Tick { tick };
        lp(t(a), Some(t(b)), count_in)
    }

    fn times(a: f64, b: f64, count_in: bool) -> LoopRec {
        let t = |ms| Boundary::Ms { ms };
        lp(t(a), Some(t(b)), count_in)
    }

    fn cut(tempo: &TempoMap, l: &LoopRec) -> LoopCut {
        loop_cut(tempo, l, EXPORT_RATE, 100 * u64::from(EXPORT_RATE)).unwrap()
    }

    #[test]
    fn whole_bars_with_and_without_count_in() {
        let m = map(vec![segment(0.0, 120.0)]);
        let off = cut(&m, &ticks(1024, 1536, false));
        assert_eq!(
            (off.from, off.frames, off.count_in),
            (1_411_200, 705_600, None)
        );
        let on = cut(&m, &ticks(1024, 1536, true));
        assert_eq!((on.from, on.frames), (off.from, off.frames));
        let plan = on.count_in.unwrap();
        assert_eq!(plan.start, 88200);
        assert_eq!(plan.clicks, [0, 22050, 44100, 55125, 66150, 77175]);
    }

    #[test]
    fn a_start_between_beats_moves_to_the_next_beat_only_with_count_in() {
        let m = map(vec![segment(0.0, 120.0)]);
        let off = cut(&m, &ticks(1028, 1536, false));
        let on = cut(&m, &ticks(1028, 1536, true));
        let lead = on.from - off.from;
        assert!(lead == 16537 || lead == 16538, "{lead}");
        let ms = boundary_ms(&m, Boundary::Tick { tick: 1028 });
        assert_eq!(lead, beat_lead(&m, ms, EXPORT_RATE, 100 * 44100));
        assert_eq!(off.from + off.frames, on.from + on.frames);
    }

    #[test]
    fn a_loop_without_a_beat_inside_is_kept_whole() {
        let m = map(vec![segment(0.0, 120.0)]);
        let on = cut(&m, &ticks(1028, 1032, true));
        let off = cut(&m, &ticks(1028, 1032, false));
        assert!(on.count_in.is_some());
        assert_eq!((on.from, on.frames), (off.from, off.frames));
        assert!(on.frames > 0);
    }

    #[test]
    fn time_mode_has_no_count_in() {
        let c = cut(&TempoMap::default(), &times(2500.0, 6000.0, true));
        assert_eq!((c.from, c.frames, c.count_in), (110_250, 154_350, None));
    }

    #[test]
    fn the_set_first_beat_is_the_floor() {
        let mut first = segment(1000.0, 120.0);
        first.found_ms = Some(1000.0);
        let m = map(vec![first]);
        let c = cut(&m, &times(500.0, 3000.0, false));
        assert_eq!((c.from, c.frames), (44100, 88200));
        assert_eq!(
            loop_cut(&m, &times(100.0, 900.0, false), EXPORT_RATE, 441_000).unwrap_err(),
            NO_AUDIO
        );
    }

    #[test]
    fn the_end_is_clamped_and_required() {
        let m = TempoMap::default();
        let c = loop_cut(&m, &times(1000.0, 9000.0, false), EXPORT_RATE, 88200).unwrap();
        assert_eq!((c.from, c.frames, c.to_end), (44100, 44100, true));
        let c = loop_cut(&m, &times(1000.0, 1999.0, false), EXPORT_RATE, 88200).unwrap();
        assert!(!c.to_end);
        let open = lp(Boundary::Ms { ms: 0.0 }, None, false);
        assert_eq!(
            loop_cut(&m, &open, EXPORT_RATE, 88200).unwrap_err(),
            LOOP_INCOMPLETE
        );
    }

    #[test]
    fn a_loop_in_a_second_section_counts_in_at_its_bpm() {
        let m = map(vec![segment(0.0, 120.0), segment(10000.0, 90.0)]);
        let c = cut(&m, &times(10000.0, 12000.0, true));
        assert_eq!(c.count_in, Some(count_in_plan(90.0, EXPORT_RATE)));
        assert_eq!((c.from, c.frames), (441_000, 88200));
    }
}
