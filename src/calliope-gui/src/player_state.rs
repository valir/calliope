//! Player settings of one track, stored as `player.json` next to `track.json`. Pure logic and
//! file IO, no Tauri. Reading is lenient (bad parts are dropped, unknown fields are kept) and a
//! newer schema is read-only. Schema 7 adds `found_ms` on the first tempo segment (the set first beat). Writing never creates the track folder.

use crate::fsutil;
use crate::speed::{self, Training};
use crate::tempo_map::{self, Boundary, SectionMeta, Segment, TempoMap, MAX_BPM, MIN_BPM};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

pub(crate) const PLAYER_FILE: &str = "player.json";
pub(crate) const SCHEMA: u32 = 7;
pub(crate) const MAX_LOOPS: usize = 99;
pub(crate) const MIN_SPEED: f64 = 0.25;
pub(crate) const MAX_SPEED: f64 = 2.0;
const MAX_BEATS_PER_BAR: u64 = 32;

pub(crate) const NOTE_UNREADABLE: &str =
    "Player settings in player.json could not be read; they will be replaced when you change something";
pub(crate) const NOTE_NEWER: &str =
    "player.json was written by a newer version; the player settings will not be saved";
pub(crate) const END_BEFORE_START: &str = "The end must be after the start";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct LoopRec {
    pub id: String,
    pub start: Boundary,
    pub end: Option<Boundary>,
    pub repeat: bool,
    pub count_in: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub training: Option<Training>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl LoopRec {
    pub fn is_complete(&self) -> bool {
        self.end.is_some()
    }
}

/// A bookmark: the digit of its key and a time in the recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Bookmark {
    pub n: u8,
    pub ms: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PlayerState {
    pub schema_version: u32,
    pub source: Option<String>,
    pub position_ms: u64,
    pub tempo: TempoMap,
    pub speed: f64,
    pub loops: Vec<LoopRec>,
    pub current_loop: Option<String>,
    /// Sorted by `n`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<Bookmark>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// A newer schema was read: the state is never written.
    #[serde(skip)]
    pub read_only: bool,
}

impl Default for PlayerState {
    fn default() -> Self {
        PlayerState {
            schema_version: SCHEMA,
            source: None,
            position_ms: 0,
            tempo: TempoMap::default(),
            speed: 1.0,
            loops: Vec::new(),
            current_loop: None,
            bookmarks: Vec::new(),
            extra: Map::new(),
            read_only: false,
        }
    }
}

/// Which loop boundary a mark sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Start,
    End,
}

// ---- reading and writing ----

fn parse_boundary(v: &Value) -> Option<Boundary> {
    match serde_json::from_value::<Boundary>(v.clone()).ok()? {
        Boundary::Ms { ms } if !ms.is_finite() => None,
        b => Some(b),
    }
}

fn parse_loop(v: &Value) -> Option<LoopRec> {
    let o = v.as_object()?;
    let id = o.get("id")?.as_str().filter(|s| !s.is_empty())?.to_string();
    let start = parse_boundary(o.get("start")?)?;
    let end = o.get("end").and_then(parse_boundary);
    let flag = |k: &str, d: bool| o.get(k).and_then(Value::as_bool).unwrap_or(d);
    let mut extra = o.clone();
    for k in ["id", "start", "end", "repeat", "count_in", "training"] {
        extra.remove(k);
    }
    // A damaged or out-of-range training object drops the whole setting.
    let training = o
        .get("training")
        .and_then(|t| serde_json::from_value::<Training>(t.clone()).ok())
        .filter(|t| t.validate().is_ok());
    Some(LoopRec {
        id,
        start,
        end,
        repeat: flag("repeat", true),
        count_in: flag("count_in", false),
        training,
        extra,
    })
}

fn parse_bookmark(v: &Value) -> Option<Bookmark> {
    let o = v.as_object()?;
    let n = o.get("n")?.as_u64().filter(|n| *n <= 9)? as u8;
    let ms = o
        .get("ms")?
        .as_f64()
        .filter(|m| (0.0..=MAX_SEGMENT_MS).contains(m))?;
    let mut extra = o.clone();
    extra.remove("n");
    extra.remove("ms");
    Some(Bookmark { n, ms, extra })
}

/// Largest accepted tempo-segment start (about 11 days); anything beyond is a damaged file.
const MAX_SEGMENT_MS: f64 = 1.0e9;

fn parse_tempo(v: Option<&Value>) -> TempoMap {
    let mut map = TempoMap::default();
    let Some(o) = v.and_then(Value::as_object) else {
        return map;
    };
    if let Some(n) = o
        .get("beats_per_bar")
        .and_then(Value::as_u64)
        .filter(|n| (1..=MAX_BEATS_PER_BAR).contains(n))
    {
        map.beats_per_bar = n as u32;
    }
    if let Some(a) = o.get("segments").and_then(Value::as_array) {
        for s in a {
            let start_ms = s
                .get("start_ms")
                .and_then(Value::as_f64)
                .filter(|m| m.abs() <= MAX_SEGMENT_MS);
            let bpm = s
                .get("bpm")
                .and_then(Value::as_f64)
                .filter(|b| (MIN_BPM..=MAX_BPM).contains(b));
            let detected_ms = s
                .get("detected_ms")
                .and_then(Value::as_f64)
                .filter(|m| m.is_finite() && m.abs() <= MAX_SEGMENT_MS);
            let found_ms = s
                .get("found_ms")
                .and_then(Value::as_f64)
                .filter(|m| m.is_finite() && (0.0..=MAX_SEGMENT_MS).contains(m));
            if let (Some(start_ms), Some(bpm)) = (start_ms, bpm) {
                let on_beat = s.get("on_beat") == Some(&Value::Bool(true));
                let name = s
                    .get("name")
                    .and_then(Value::as_str)
                    .map_or_else(String::new, clean_name);
                let meta = SectionMeta {
                    name,
                    metronome: s.get("metronome") != Some(&Value::Bool(false)),
                    count_in: s.get("count_in") == Some(&Value::Bool(true)),
                };
                map.segments.push(Segment {
                    start_ms,
                    bpm,
                    detected_ms,
                    on_beat,
                    meta,
                    found_ms,
                });
            }
        }
        map.segments
            .sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
        map.segments.dedup_by(|b, a| a.start_ms == b.start_ms);
        if let Some(first) = map.segments.first_mut() {
            first.detected_ms = None;
            first.on_beat = false;
        }
        // found_ms only means something on the first segment
        for s in map.segments.iter_mut().skip(1) {
            s.found_ms = None;
        }
    }
    map
}

/// Schema 1-4 had a master metronome (plan 18.3). A missing object or key counts as Off. Master Off
/// silences every section (Click and Count In off); then the master's Count In becomes section 1's.
fn migrate_master(tempo: &mut TempoMap, master: Option<&Value>) {
    let flag = |k: &str| {
        master
            .and_then(|m| m.get(k))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    if !flag("on") {
        for s in &mut tempo.segments {
            s.meta.metronome = false;
            s.meta.count_in = false;
        }
    }
    if flag("count_in") {
        if let Some(first) = tempo.segments.first_mut() {
            first.meta.count_in = true;
        }
    }
}

/// A stored section name: control characters removed, trimmed, cut to `MAX_SECTION_NAME` characters.
fn clean_name(s: &str) -> String {
    let no_ctl: String = s.chars().filter(|c| !c.is_control()).collect();
    no_ctl
        .trim()
        .chars()
        .take(tempo_map::MAX_SECTION_NAME)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Builds a state from a parsed value, dropping bad parts. Never fails.
fn from_value(v: &Value) -> PlayerState {
    let mut st = PlayerState::default();
    let Some(o) = v.as_object() else { return st };
    st.source = o.get("source").and_then(Value::as_str).map(str::to_string);
    st.position_ms = o
        .get("position_ms")
        .and_then(Value::as_f64)
        .filter(|p| p.is_finite())
        .map_or(0, |p| p.round().max(0.0) as u64);
    st.tempo = parse_tempo(o.get("tempo"));
    st.speed = o
        .get("speed")
        .and_then(Value::as_f64)
        .filter(|s| s.is_finite())
        .map_or(1.0, |s| {
            f64::from(speed::pct_of_factor(s.clamp(MIN_SPEED, MAX_SPEED))) / 100.0
        });
    if o.get("schema_version")
        .and_then(Value::as_u64)
        .is_some_and(|n| n <= 4)
    {
        migrate_master(&mut st.tempo, o.get("metronome"));
    }
    if let Some(a) = o.get("loops").and_then(Value::as_array) {
        for l in a.iter().filter_map(parse_loop) {
            if st.loops.len() < MAX_LOOPS && !st.loops.iter().any(|x| x.id == l.id) {
                st.loops.push(l);
            }
        }
    }
    st.current_loop = o
        .get("current_loop")
        .and_then(Value::as_str)
        .filter(|id| st.loops.iter().any(|l| l.id == *id))
        .map(str::to_string);
    if let Some(a) = o.get("bookmarks").and_then(Value::as_array) {
        st.bookmarks = a.iter().filter_map(parse_bookmark).collect();
        // stable: of two with the same digit the first stays
        st.bookmarks.sort_by_key(|b| b.n);
        st.bookmarks.dedup_by_key(|b| b.n);
    }
    st.extra = o.clone();
    for k in [
        "schema_version",
        "source",
        "position_ms",
        "tempo",
        "speed",
        "metronome",
        "loops",
        "current_loop",
        "bookmarks",
    ] {
        st.extra.remove(k);
    }
    st.sort_loops();
    // Loops without a (valid) current one: the first loop becomes current.
    if st.current_loop.is_none() {
        st.current_loop = st.loops.first().map(|l| l.id.clone());
    }
    st
}

/// Reads `<dir>/player.json`. Returns the state, an optional inline note and whether the state may
/// be written. A missing file gives defaults and no note.
pub(crate) fn load(dir: &Path) -> (PlayerState, Option<String>, bool) {
    let bytes = match std::fs::read(dir.join(PLAYER_FILE)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (PlayerState::default(), None, true)
        }
        Err(_) => return (PlayerState::default(), Some(NOTE_UNREADABLE.into()), true),
    };
    let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
        return (PlayerState::default(), Some(NOTE_UNREADABLE.into()), true);
    };
    if !v.is_object() {
        return (PlayerState::default(), Some(NOTE_UNREADABLE.into()), true);
    }
    match v.get("schema_version").and_then(Value::as_u64) {
        Some(n) if n > u64::from(SCHEMA) => {
            let st = PlayerState {
                read_only: true,
                ..PlayerState::default()
            };
            return (st, Some(NOTE_NEWER.into()), false);
        }
        Some(_) => {}
        None => return (PlayerState::default(), Some(NOTE_UNREADABLE.into()), true),
    }
    (from_value(&v), None, true)
}

/// Writes `<dir>/player.json` atomically. Refuses a read-only state and never creates `dir`.
pub(crate) fn save(dir: &Path, state: &PlayerState) -> Result<(), String> {
    if state.read_only {
        return Err("player.json was written by a newer version and is not overwritten".into());
    }
    if !dir.is_dir() {
        return Err(format!("the track folder {} does not exist", dir.display()));
    }
    let mut s = state.clone();
    s.schema_version = SCHEMA;
    let mut text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
    text.push('\n');
    fsutil::write_atomic(&dir.join(PLAYER_FILE), text.as_bytes())
        .map_err(|e| format!("cannot write {PLAYER_FILE}: {e}"))
}

/// The default source rule (plan 2.2): the saved key if it still exists, else the first
/// `backing:*`, else `audio`, else the first `stem:*`. `original` is never chosen automatically.
pub fn choose_source<S: AsRef<str>>(saved: Option<&str>, keys: &[S]) -> Option<String> {
    let has = |k: &str| keys.iter().any(|x| x.as_ref() == k);
    if let Some(s) = saved.filter(|s| has(s)) {
        return Some(s.to_string());
    }
    let first = |prefix: &str| {
        keys.iter()
            .map(AsRef::as_ref)
            .find(|k| k.starts_with(prefix))
    };
    first("backing:")
        .or_else(|| keys.iter().map(AsRef::as_ref).find(|k| *k == "audio"))
        .or_else(|| first("stem:"))
        .map(str::to_string)
}

// ---- loops ----

impl PlayerState {
    fn boundary_at(&self, position_ms: f64) -> Boundary {
        if self.tempo.is_empty() {
            Boundary::Ms { ms: position_ms }
        } else {
            Boundary::Tick {
                tick: self.tempo.tick_near(position_ms),
            }
        }
    }

    /// Position of a boundary in ms, for ordering.
    fn ms_of(&self, b: Boundary) -> f64 {
        match b {
            Boundary::Ms { ms } => ms,
            Boundary::Tick { tick } => self.tempo.ms_at(tick),
        }
    }

    fn before(&self, a: Boundary, b: Boundary) -> bool {
        match (a, b) {
            (Boundary::Tick { tick: x }, Boundary::Tick { tick: y }) => x < y,
            _ => self.ms_of(a) < self.ms_of(b),
        }
    }

    fn sort_loops(&mut self) {
        let keys: Vec<(String, f64)> = self
            .loops
            .iter()
            .map(|l| (l.id.clone(), self.ms_of(l.start)))
            .collect();
        self.loops.sort_by(|a, b| {
            let ka = keys.iter().find(|k| k.0 == a.id).map_or(0.0, |k| k.1);
            let kb = keys.iter().find(|k| k.0 == b.id).map_or(0.0, |k| k.1);
            ka.total_cmp(&kb)
        });
    }

    pub fn current(&self) -> Option<&LoopRec> {
        let id = self.current_loop.as_deref()?;
        self.loops.iter().find(|l| l.id == id)
    }

    fn current_mut(&mut self) -> Result<&mut LoopRec, String> {
        let id = self
            .current_loop
            .clone()
            .ok_or("There is no loop selected")?;
        self.loops
            .iter_mut()
            .find(|l| l.id == id)
            .ok_or_else(|| "There is no loop selected".to_string())
    }

    /// The end of a new loop starting at `start` (plan 18.5): the start of the next tempo section,
    /// or the track end; None when that is not after the start.
    fn default_end(&self, start: Boundary, track_end_ms: f64) -> Option<Boundary> {
        let end = match start {
            Boundary::Ms { .. } => Boundary::Ms { ms: track_end_ms },
            Boundary::Tick { tick } => match self.tempo.next_section_tick(tick) {
                Some(next) if self.tempo.ms_at(next) <= track_end_ms => {
                    Boundary::Tick { tick: next }
                }
                _ => {
                    let mut t = self.tempo.tick_near(track_end_ms);
                    if self.tempo.ms_at(t) > track_end_ms {
                        t -= 1;
                    }
                    Boundary::Tick { tick: t }
                }
            },
        };
        self.before(start, end).then_some(end)
    }

    /// Adds a loop starting at the position, ending at the next tempo section or the track end
    /// (no end if that is not after the start); it becomes current. Returns its id.
    pub fn add(&mut self, position_ms: f64, track_end_ms: f64) -> Result<String, String> {
        if self.loops.len() >= MAX_LOOPS {
            return Err(format!("At most {MAX_LOOPS} loops"));
        }
        let n = self
            .loops
            .iter()
            .filter_map(|l| {
                l.id.strip_prefix("loop-")
                    .and_then(|n| n.parse::<u64>().ok())
            })
            .max()
            .unwrap_or(0)
            + 1;
        let id = format!("loop-{n}");
        let start = self.boundary_at(position_ms);
        let end = self.default_end(start, track_end_ms);
        self.loops.push(LoopRec {
            id: id.clone(),
            start,
            end,
            repeat: true,
            count_in: false,
            training: None,
            extra: Map::new(),
        });
        self.sort_loops();
        self.current_loop = Some(id.clone());
        Ok(id)
    }

    /// Removes the current loop; the next one (or the previous, if it was last) becomes current.
    pub fn remove(&mut self) -> Result<(), String> {
        let id = self
            .current_loop
            .clone()
            .ok_or("There is no loop selected")?;
        let i = self
            .loops
            .iter()
            .position(|l| l.id == id)
            .ok_or("There is no loop selected")?;
        self.loops.remove(i);
        self.current_loop = self
            .loops
            .get(i.min(self.loops.len().saturating_sub(1)))
            .map(|l| l.id.clone());
        Ok(())
    }

    pub fn select(&mut self, id: &str) -> Result<(), String> {
        if !self.loops.iter().any(|l| l.id == id) {
            return Err(format!("There is no loop {id}"));
        }
        self.current_loop = Some(id.to_string());
        Ok(())
    }

    /// `<` and `>` of the loop section (plan 2.4). On refusal nothing changes.
    pub fn mark(&mut self, which: Mark, position_ms: f64) -> Result<(), String> {
        let b = self.boundary_at(position_ms);
        let start = self.current_mut()?.start;
        match which {
            Mark::End => {
                if !self.before(start, b) {
                    return Err(END_BEFORE_START.into());
                }
                self.current_mut()?.end = Some(b);
            }
            Mark::Start => {
                let end = self.current_mut()?.end;
                let l = self.current_mut()?;
                l.start = b;
                if end.is_some_and(|e| !self_before(b, e, &self.tempo)) {
                    self.current_mut()?.end = None;
                }
                self.sort_loops();
            }
        }
        Ok(())
    }

    /// Typed boundary value (deliberate: an invalid case is refused and changes nothing).
    pub fn set(&mut self, which: Mark, value: Boundary) -> Result<(), String> {
        let ok_mode = match value {
            Boundary::Tick { .. } => !self.tempo.is_empty(),
            Boundary::Ms { ms } => self.tempo.is_empty() && ms.is_finite(),
        };
        if !ok_mode {
            return Err("The value does not fit the current mode".into());
        }
        let (start, end) = {
            let l = self.current_mut()?;
            (l.start, l.end)
        };
        match which {
            Mark::Start => {
                if end.is_some_and(|e| !self.before(value, e)) {
                    return Err("The start must be before the end".into());
                }
                self.current_mut()?.start = value;
                self.sort_loops();
            }
            Mark::End => {
                if !self.before(start, value) {
                    return Err(END_BEFORE_START.into());
                }
                self.current_mut()?.end = Some(value);
            }
        }
        Ok(())
    }

    /// Sets `repeat` and/or `count_in` of the current loop; refused on an incomplete loop.
    pub fn flags(&mut self, repeat: Option<bool>, count_in: Option<bool>) -> Result<(), String> {
        let l = self.current_mut()?;
        if !l.is_complete() {
            return Err("Set the loop end first".into());
        }
        if let Some(r) = repeat {
            l.repeat = r;
        }
        if let Some(c) = count_in {
            l.count_in = c;
        }
        if repeat == Some(false) {
            if let Some(t) = l.training.as_mut() {
                t.on = false;
            }
        }
        Ok(())
    }

    /// Stores the training settings of the current loop; `on` also switches Loop On on.
    pub fn set_training(&mut self, t: Training) -> Result<(), String> {
        let l = self.current_mut()?;
        if !l.is_complete() {
            return Err("Set the loop end first".into());
        }
        t.validate()?;
        l.training = Some(t);
        if t.on {
            l.repeat = true;
        }
        Ok(())
    }

    /// The track speed in percent (25..=200).
    pub fn speed_pct(&self) -> u32 {
        speed::pct_of_factor(self.speed)
    }

    /// Sets the track speed; the caller has checked the range.
    pub fn set_speed_pct(&mut self, pct: u32) {
        self.speed = f64::from(pct) / 100.0;
    }

    /// Replaces the tempo map and re-expresses every loop boundary, keeping its time.
    pub fn apply_tempo_change(&mut self, new_map: TempoMap) {
        let old = std::mem::replace(&mut self.tempo, new_map);
        for l in &mut self.loops {
            l.start = tempo_map::resnap(l.start, &old, &self.tempo);
            l.end = l.end.map(|e| tempo_map::resnap(e, &old, &self.tempo));
        }
        self.sort_loops();
    }
}

// ---- bookmarks ----

#[allow(dead_code)] // the session calls these from the next task on
impl PlayerState {
    /// Where the bookmark stored at `ms` is shown and jumped to in a recording of `end_ms`: the
    /// nearest beat, or `ms` without a tempo. None after the end.
    pub fn bookmark_place(&self, ms: f64, end_ms: f64) -> Option<f64> {
        if ms >= end_ms {
            None
        } else if self.tempo.is_empty() {
            Some(ms)
        } else {
            self.tempo
                .nearest_beat_ms(ms.max(self.tempo.play_start_ms()), end_ms)
        }
    }

    /// Sets or moves bookmark `n` to the place of `ms`; false = it is there already.
    pub fn set_bookmark(&mut self, n: u8, ms: f64, end_ms: f64) -> Result<bool, String> {
        if n > 9 {
            return Err("There are ten bookmarks, 0 to 9".into());
        }
        if !ms.is_finite() {
            return Err("bad position".into());
        }
        let ms = ms.clamp(0.0, (end_ms - 1.0).max(0.0));
        let ms = self.bookmark_place(ms, end_ms).unwrap_or(ms);
        match self.bookmarks.binary_search_by_key(&n, |b| b.n) {
            Ok(i) => {
                // a jump lands on a whole frame, so equality would be too strict
                if self
                    .bookmark_place(self.bookmarks[i].ms, end_ms)
                    .is_some_and(|old| (old - ms).abs() < 1.0)
                {
                    return Ok(false);
                }
                self.bookmarks[i].ms = ms;
            }
            Err(i) => {
                let extra = Map::new();
                self.bookmarks.insert(i, Bookmark { n, ms, extra });
            }
        }
        Ok(true)
    }

    /// False = there was no bookmark `n`.
    pub fn delete_bookmark(&mut self, n: u8) -> bool {
        let len = self.bookmarks.len();
        self.bookmarks.retain(|b| b.n != n);
        self.bookmarks.len() != len
    }
}

fn self_before(a: Boundary, b: Boundary, tempo: &TempoMap) -> bool {
    match (a, b) {
        (Boundary::Tick { tick: x }, Boundary::Tick { tick: y }) => x < y,
        (a, b) => ms_in(a, tempo) < ms_in(b, tempo),
    }
}

fn ms_in(b: Boundary, tempo: &TempoMap) -> f64 {
    match b {
        Boundary::Ms { ms } => ms,
        Boundary::Tick { tick } => tempo.ms_at(tick),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WITH_TEMPO: &str = include_str!(
        "../tests/fixtures/library-player/tracks/0199c0a0-0000-7000-8000-000000000304/player.json"
    );

    fn dir_with(text: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(PLAYER_FILE), text).unwrap();
        d
    }

    fn bpm_state() -> PlayerState {
        let tempo = TempoMap {
            beats_per_bar: 4,
            segments: vec![Segment {
                start_ms: 500.0,
                bpm: 120.0,
                detected_ms: None,
                on_beat: false,
                meta: SectionMeta::default(),
                found_ms: None,
            }],
        };
        PlayerState {
            tempo,
            ..PlayerState::default()
        }
    }

    #[test]
    fn round_trip_with_tempo() {
        let mut v: Value = serde_json::from_str(WITH_TEMPO).unwrap();
        v["future"] = json!({"a": 1});
        v["loops"][0]["note"] = json!("x");
        let d = dir_with(&v.to_string());
        let (st, note, writable) = load(d.path());
        assert!(note.is_none() && writable);
        assert_eq!(st.position_ms, 4000);
        assert_eq!(st.loops.len(), 3);
        assert_eq!(st.loops[2].id, "loop-3");
        assert_eq!(st.loops[2].end, None);
        assert_eq!(st.current_loop.as_deref(), Some("loop-1"));
        save(d.path(), &st).unwrap();
        let back: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        // the v1 fixture reads with the same map and loops and is written back as schema 7
        assert_eq!(back["schema_version"], 7);
        v["schema_version"] = json!(7);
        // the master (Off) is migrated into the sections and not written back
        v.as_object_mut().unwrap().remove("metronome");
        for seg in v["tempo"]["segments"].as_array_mut().unwrap() {
            seg["metronome"] = json!(false);
        }
        assert_eq!(back, v);
        assert!(back["loops"][2]["end"].is_null());
        assert_eq!(back["position_ms"], 4000);
    }

    #[test]
    fn detected_ms_round_trips_and_bad_values_are_dropped() {
        let d = dir_with(
            &json!({"schema_version": 2, "tempo": {"segments": [
                {"start_ms": 0.0, "bpm": 120.0, "detected_ms": 5.0},
                {"start_ms": 6500.0, "bpm": 90.0, "detected_ms": 6500.0},
                {"start_ms": 9000.0, "bpm": 100.0, "detected_ms": 1e12},
                {"start_ms": 12000.0, "bpm": 110.0, "detected_ms": "x"}]}})
            .to_string(),
        );
        let (st, note, _) = load(d.path());
        assert!(note.is_none());
        let det: Vec<_> = st.tempo.segments.iter().map(|s| s.detected_ms).collect();
        assert_eq!(det, [None, Some(6500.0), None, None]);
        assert_eq!(st.tempo.segments.len(), 4);
        save(d.path(), &st).unwrap();
        let (back, _, _) = load(d.path());
        assert_eq!(back.tempo, st.tempo);
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["tempo"]["segments"][1]["detected_ms"], 6500.0);
        assert!(v["tempo"]["segments"][0].get("detected_ms").is_none());
    }

    #[test]
    fn on_beat_round_trips_and_v2_files_are_upgraded() {
        // a v2 file with a detected change loads unchanged and is written as 5
        let d = dir_with(
            &json!({"schema_version": 2, "metronome": {"on": true, "count_in": false}, "tempo": {"segments": [
                {"start_ms": 0.0, "bpm": 120.0}, {"start_ms": 6500.0, "bpm": 90.0, "detected_ms": 6400.0}]}})
            .to_string(),
        );
        let (st, note, w) = load(d.path());
        assert!(note.is_none() && w);
        assert_eq!(
            st.tempo.segments[1],
            Segment {
                start_ms: 6500.0,
                bpm: 90.0,
                detected_ms: Some(6400.0),
                on_beat: false,
                meta: SectionMeta::default(),
                found_ms: None,
            }
        );
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["schema_version"], 7);
        assert_eq!(v["tempo"]["segments"][1]["detected_ms"], 6400.0);
        assert!(v["tempo"]["segments"][1].get("on_beat").is_none());

        // on_beat: true round-trips; on the first segment it is dropped; non-true values are ignored
        let d = dir_with(
            &json!({"schema_version": 3, "tempo": {"segments": [
                {"start_ms": 0.0, "bpm": 120.0, "on_beat": true},
                {"start_ms": 4000.0, "bpm": 90.0, "on_beat": true},
                {"start_ms": 8000.0, "bpm": 100.0, "on_beat": "yes"},
                {"start_ms": 12000.0, "bpm": 110.0, "on_beat": 1}]}})
            .to_string(),
        );
        let (st, _, _) = load(d.path());
        let flags: Vec<_> = st.tempo.segments.iter().map(|s| s.on_beat).collect();
        assert_eq!(flags, [false, true, false, false]);
        assert_eq!(st.tempo.segments.len(), 4);
        save(d.path(), &st).unwrap();
        let (back, _, _) = load(d.path());
        assert_eq!(back.tempo, st.tempo);
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["tempo"]["segments"][1]["on_beat"], true);
        assert!(v["tempo"]["segments"][0].get("on_beat").is_none());
    }

    #[test]
    fn section_meta_reads_defaults_round_trips_and_ignores_bad_values() {
        // a v3 file reads with every section clicking, no count-in, no name; written as 5, same segments
        let d = dir_with(
            &json!({"schema_version": 3, "metronome": {"on": true, "count_in": false}, "tempo": {"segments": [
                {"start_ms": 0.0, "bpm": 120.0},
                {"start_ms": 6500.0, "bpm": 90.0, "detected_ms": 6400.0, "on_beat": true}]}})
            .to_string(),
        );
        let (st, note, _) = load(d.path());
        assert!(note.is_none());
        assert!(st
            .tempo
            .segments
            .iter()
            .all(|s| s.meta == SectionMeta::default()));
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["schema_version"], 7);
        assert_eq!(
            v["tempo"]["segments"],
            json!([{"start_ms": 0.0, "bpm": 120.0}, {"start_ms": 6500.0, "bpm": 90.0, "detected_ms": 6400.0, "on_beat": true}])
        );

        // a v4 segment with all three keys round-trips; count_in on the first segment is kept
        let d = dir_with(
            &json!({"schema_version": 4, "metronome": {"on": true, "count_in": false}, "tempo": {"segments": [
                {"start_ms": 0.0, "bpm": 120.0, "name": "Intro", "metronome": false, "count_in": true},
                {"start_ms": 8500.0, "bpm": 93.0, "name": "Verse", "metronome": false, "count_in": true}]}})
            .to_string(),
        );
        let (st, _, _) = load(d.path());
        let m: Vec<_> = st
            .tempo
            .segments
            .iter()
            .map(|s| (s.meta.name.as_str(), s.meta.metronome, s.meta.count_in))
            .collect();
        assert_eq!(m, [("Intro", false, true), ("Verse", false, true)]);
        save(d.path(), &st).unwrap();
        let (back, _, _) = load(d.path());
        assert_eq!(back.tempo, st.tempo);
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["tempo"]["segments"][1]["name"], "Verse");
        assert_eq!(v["tempo"]["segments"][1]["metronome"], false);
        assert_eq!(v["tempo"]["segments"][1]["count_in"], true);
        assert_eq!(v["tempo"]["segments"][0]["count_in"], true);

        // bad values are ignored and the segment is kept
        let d = dir_with(
            &json!({"schema_version": 4, "metronome": {"on": true, "count_in": false}, "tempo": {"segments": [
                {"start_ms": 0.0, "bpm": 120.0},
                {"start_ms": 4000.0, "bpm": 90.0, "name": 5, "metronome": "no", "count_in": 1}]}})
            .to_string(),
        );
        let (st, _, _) = load(d.path());
        assert_eq!(st.tempo.segments.len(), 2);
        assert_eq!(st.tempo.segments[1].meta, SectionMeta::default());

        // a name with a tab and 50 characters is read cleaned and cut to 40
        let long = format!(" \tab{}", "x".repeat(50));
        let d = dir_with(
            &json!({"schema_version": 4, "tempo": {"segments": [
                {"start_ms": 0.0, "bpm": 120.0, "name": long}]}})
            .to_string(),
        );
        let (st, _, _) = load(d.path());
        let name = &st.tempo.segments[0].meta.name;
        assert_eq!(name.chars().count(), 40);
        assert!(name.starts_with("abx") && !name.contains('\t'));
    }

    #[test]
    fn lenient_read() {
        let d = dir_with("{ not json");
        let (st, note, w) = load(d.path());
        assert_eq!(st, PlayerState::default());
        assert!(note.unwrap().contains("could not be read") && w);

        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), (PlayerState::default(), None, true));

        let d = dir_with(
            &json!({"schema_version": 1, "metronome": {"on": true, "count_in": false}, "speed": 9.0, "position_ms": -5,
              "tempo": {"beats_per_bar": 3, "segments": [{"start_ms": 0.0, "bpm": 500.0}, {"start_ms": 10.0, "bpm": 100.0}]},
              "loops": [
                {"id": "a", "start": {"tick": 5}, "end": {"tick": "x"}},
                {"id": "b", "start": "bad", "end": {"tick": 9}},
                {"start": {"tick": 1}},
                {"id": "c", "start": {"tick": 1}, "end": {"tick": 9}}],
              "current_loop": "zzz"})
            .to_string(),
        );
        let (st, note, _) = load(d.path());
        assert!(note.is_none());
        assert_eq!(st.speed, MAX_SPEED);
        assert_eq!(st.position_ms, 0);
        assert_eq!(
            st.tempo.segments,
            vec![Segment {
                start_ms: 10.0,
                bpm: 100.0,
                detected_ms: None,
                on_beat: false,
                meta: SectionMeta::default(),
                found_ms: None,
            }]
        );
        assert_eq!(st.tempo.beats_per_bar, 3);
        let ids: Vec<_> = st.loops.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["c", "a"]);
        assert_eq!(st.loops[1].end, None);
        assert_eq!(st.current_loop.as_deref(), Some("c")); // stale id: the first loop

        // the speed range is 25..=200 %; a non-number is 100 %
        for (raw, want) in [
            (json!(9.0), 2.0),
            (json!(-1), 0.25),
            (json!("fast"), 1.0),
            (json!(0.73), 0.73),
        ] {
            assert_eq!(
                migrated(json!({"schema_version": 6, "speed": raw})).speed,
                want,
                "{raw}"
            );
        }
        // a schema-5 file keeps its speed as a percentage
        let st = migrated(json!({"schema_version": 5, "speed": 1.0}));
        assert_eq!(st.speed_pct(), 100);
        let st = migrated(json!({"schema_version": 5, "speed": 0.73}));
        assert_eq!(st.speed_pct(), 73);
        // damaged or out-of-range training settings are dropped with the loop kept
        for t in [
            json!({"start": 10}),
            json!(3),
            json!({"on": true, "start": 10, "end": 100, "step": 5, "repeats": 0}),
        ] {
            let st = migrated(json!({"schema_version": 6, "loops": [
                {"id": "a", "start": {"tick": 1}, "end": {"tick": 9}, "training": t}]}));
            assert_eq!(st.loops.len(), 1);
            assert_eq!(st.loops[0].training, None);
            assert!(!st.loops[0].extra.contains_key("training"));
        }
    }

    fn training() -> Training {
        Training {
            on: true,
            start: 60,
            end: 80,
            step: 10,
            repeats: 2,
        }
    }

    #[test]
    fn speed_and_training_round_trip() {
        let d = dir_with("{}");
        let mut st = bpm_state();
        st.add(1000.0, 10000.0).unwrap();
        st.add(5000.0, 10000.0).unwrap();
        st.set_speed_pct(85);
        assert_eq!(st.speed, 0.85);
        st.set_training(training()).unwrap();
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["schema_version"], 7);
        assert_eq!(v["speed"], 0.85);
        let with: Vec<_> = v["loops"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l.get("training").is_some())
            .collect();
        assert_eq!(with.len(), 1, "a loop without training writes no key");
        assert_eq!(
            with[0]["training"],
            json!({"on": true, "start": 60, "end": 80, "step": 10, "repeats": 2})
        );
        let (back, _, _) = load(d.path());
        assert_eq!(back, st);
        assert_eq!(back.speed_pct(), 85);
    }

    #[test]
    fn set_training_rules_and_loop_on() {
        let mut st = bpm_state();
        st.add(1000.0, 10000.0).unwrap();
        st.loops[0].end = None;
        let before = st.clone();
        assert_eq!(
            st.set_training(training()).unwrap_err(),
            "Set the loop end first"
        );
        assert_eq!(st, before);

        let mut st = bpm_state();
        st.add(1000.0, 10000.0).unwrap();
        let before = st.clone();
        assert!(st
            .set_training(Training {
                repeats: 0,
                ..training()
            })
            .is_err());
        assert_eq!(st, before);

        // on switches Loop On on; Loop On off switches training off
        st.flags(Some(false), None).unwrap();
        st.set_training(training()).unwrap();
        assert!(st.loops[0].repeat);
        st.flags(Some(false), None).unwrap();
        assert!(!st.loops[0].repeat);
        assert_eq!(
            st.loops[0].training,
            Some(Training {
                on: false,
                ..training()
            })
        );
        // off settings do not touch Loop On
        st.set_training(Training {
            on: false,
            ..training()
        })
        .unwrap();
        assert!(!st.loops[0].repeat);
    }

    #[test]
    fn click_flags_read_and_write_the_same_as_before() {
        // missing key = on, false = off, true = on; written as no key / false / no key
        let d = dir_with(
            &json!({"schema_version": 7, "tempo": {"segments": [
                {"start_ms": 500.0, "bpm": 120.0},
                {"start_ms": 4000.0, "bpm": 90.0, "metronome": false},
                {"start_ms": 8000.0, "bpm": 100.0, "metronome": true}]}})
            .to_string(),
        );
        let (st, _, _) = load(d.path());
        let on: Vec<bool> = st.tempo.segments.iter().map(|g| g.meta.metronome).collect();
        assert_eq!(on, [true, false, true]);
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["schema_version"], 7);
        let g = &v["tempo"]["segments"];
        assert!(g[0].get("metronome").is_none());
        assert_eq!(g[1]["metronome"], false);
        assert!(g[2].get("metronome").is_none());
        assert!(!v["tempo"]["segments"]
            .to_string()
            .contains(r#""metronome":true"#));
        let (back, _, _) = load(d.path());
        assert_eq!(back.tempo, st.tempo);
    }

    #[test]
    fn found_ms_round_trips_on_the_first_segment_only() {
        let d = dir_with(
            &json!({"schema_version": 7, "tempo": {"segments": [
                {"start_ms": 1200.0, "bpm": 120.0, "found_ms": 1200.0},
                {"start_ms": 4000.0, "bpm": 90.0, "found_ms": 4000.0}]}})
            .to_string(),
        );
        let (st, _, _) = load(d.path());
        assert_eq!(st.tempo.segments[0].found_ms, Some(1200.0));
        assert_eq!(st.tempo.segments[1].found_ms, None);
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["schema_version"], 7);
        assert_eq!(v["tempo"]["segments"][0]["found_ms"], 1200.0);
        assert!(v["tempo"]["segments"][1].get("found_ms").is_none());
        // a found_ms on a segment that sorts first counts; invalid values are dropped
        for bad in [
            json!(-1.0),
            json!("NaN"),
            json!(true),
            json!(null),
            json!(1e15),
        ] {
            let d = dir_with(
                &json!({"schema_version": 7, "tempo": {"segments": [
                    {"start_ms": 500.0, "bpm": 120.0, "found_ms": bad}]}})
                .to_string(),
            );
            assert_eq!(load(d.path()).0.tempo.segments[0].found_ms, None, "{bad}");
        }
        // a schema-6 file has none and is written as 7
        let d = dir_with(
            &json!({"schema_version": 6, "tempo": {"segments": [
                {"start_ms": 500.0, "bpm": 120.0}]}})
            .to_string(),
        );
        let (st, _, w) = load(d.path());
        assert!(w && st.tempo.segments[0].found_ms.is_none() && !st.tempo.first_beat_set());
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["schema_version"], 7);
        assert!(v["tempo"]["segments"][0].get("found_ms").is_none());
    }

    #[test]
    fn newer_schema_is_read_only_and_folders_are_not_created() {
        let text = r#"{"schema_version": 8, "source": "audio"}"#;
        let d = dir_with(text);
        let (st, note, w) = load(d.path());
        assert!(!w && note.is_some() && st.read_only);
        assert!(save(d.path(), &st).is_err());
        assert_eq!(
            std::fs::read_to_string(d.path().join(PLAYER_FILE)).unwrap(),
            text
        );

        let gone = tempfile::tempdir().unwrap().path().join("deleted");
        assert!(save(&gone, &PlayerState::default()).is_err());
        assert!(!gone.exists());
    }

    #[test]
    fn loop_rules_bpm_mode() {
        let mut s = bpm_state();
        s.add(3000.0, 10000.0).unwrap();
        assert_eq!(s.loops[0].start, Boundary::Tick { tick: 80 });
        assert_eq!(s.loops[0].end, Some(Boundary::Tick { tick: 304 })); // the track end
        s.mark(Mark::End, 9000.0).unwrap();
        assert_eq!(s.loops[0].end, Some(Boundary::Tick { tick: 272 }));

        let before = s.clone();
        assert_eq!(
            s.mark(Mark::End, 2000.0).unwrap_err(),
            "The end must be after the start"
        );
        assert_eq!(s, before);

        s.mark(Mark::Start, 4000.0).unwrap();
        assert_eq!(s.loops[0].start, Boundary::Tick { tick: 112 });
        assert_eq!(s.loops[0].end, Some(Boundary::Tick { tick: 272 }));
        s.mark(Mark::Start, 3000.0).unwrap();
        assert_eq!(s.loops[0].start, Boundary::Tick { tick: 80 });
        assert_eq!(s.loops[0].end, Some(Boundary::Tick { tick: 272 }));

        s.mark(Mark::Start, 10000.0).unwrap();
        assert_eq!(s.loops[0].start, Boundary::Tick { tick: 304 });
        assert_eq!(s.loops[0].end, None);
        assert!(s.flags(Some(false), None).is_err());

        s.mark(Mark::Start, 3000.0).unwrap();
        s.mark(Mark::End, 9000.0).unwrap();
        let before = s.clone();
        assert!(s.set(Mark::Start, Boundary::Tick { tick: 272 }).is_err());
        assert!(s.set(Mark::Start, Boundary::Tick { tick: 300 }).is_err());
        assert!(s.set(Mark::End, Boundary::Tick { tick: 80 }).is_err());
        assert!(s.set(Mark::End, Boundary::Ms { ms: 5.0 }).is_err());
        assert_eq!(s, before);
        s.set(Mark::End, Boundary::Tick { tick: 400 }).unwrap();
        s.flags(Some(false), Some(true)).unwrap();
        assert!(!s.loops[0].repeat && s.loops[0].count_in);
    }

    #[test]
    fn timestamp_mode_and_tempo_change() {
        let mut s = PlayerState::default();
        s.add(1000.0, 4000.0).unwrap();
        assert_eq!(s.loops[0].end, Some(Boundary::Ms { ms: 4000.0 }));
        s.mark(Mark::End, 2500.0).unwrap();
        assert_eq!(s.loops[0].end, Some(Boundary::Ms { ms: 2500.0 }));
        let mut m = TempoMap::default();
        m.set_bpm_at(500.0, 120.0).unwrap();
        s.apply_tempo_change(m);
        assert_eq!(s.loops[0].start, Boundary::Tick { tick: 16 });
        assert_eq!(s.loops[0].end, Some(Boundary::Tick { tick: 64 }));
        s.apply_tempo_change(TempoMap::default());
        assert_eq!(s.loops[0].start, Boundary::Ms { ms: 1000.0 });
        assert_eq!(s.loops[0].end, Some(Boundary::Ms { ms: 2500.0 }));
    }

    #[test]
    fn order_and_current_survive() {
        let mut s = bpm_state();
        let a = s.add(8000.0, 1e6).unwrap();
        let b = s.add(2000.0, 1e6).unwrap();
        let c = s.add(5000.0, 1e6).unwrap();
        let ids: Vec<_> = s.loops.iter().map(|l| l.id.clone()).collect();
        assert_eq!(ids, [b.clone(), c.clone(), a.clone()]);
        assert_eq!(s.current_loop.as_deref(), Some(c.as_str()));
        s.mark(Mark::Start, 20000.0).unwrap();
        let ids: Vec<_> = s.loops.iter().map(|l| l.id.clone()).collect();
        assert_eq!(ids, [b.clone(), a.clone(), c.clone()]);
        assert_eq!(s.current().unwrap().id, c);
        s.remove().unwrap();
        assert_eq!(s.current_loop.as_deref(), Some(a.as_str()));
        s.select(&b).unwrap();
        s.remove().unwrap();
        assert_eq!(s.current_loop.as_deref(), Some(a.as_str()));
        s.remove().unwrap();
        assert_eq!(s.current_loop, None);
        assert!(s.remove().is_err());
    }

    fn migrated(v: Value) -> PlayerState {
        let d = dir_with(&v.to_string());
        load(d.path()).0
    }

    fn flags_of(st: &PlayerState) -> Vec<(bool, bool)> {
        st.tempo
            .segments
            .iter()
            .map(|s| (s.meta.metronome, s.meta.count_in))
            .collect()
    }

    fn v4(master: Value) -> Value {
        let mut v = json!({"schema_version": 4, "tempo": {"segments": [
            {"start_ms": 0.0, "bpm": 120.0, "metronome": true, "count_in": false},
            {"start_ms": 8500.0, "bpm": 93.0, "metronome": true, "count_in": true}]}});
        if !master.is_null() {
            v["metronome"] = master;
        }
        v
    }

    #[test]
    fn schema_4_master_is_migrated_into_the_sections() {
        // master Off: everything silent
        let st = migrated(v4(json!({"on": false, "count_in": false})));
        assert_eq!(flags_of(&st), [(false, false), (false, false)]);
        // master On: the flags are kept
        let st = migrated(v4(json!({"on": true, "count_in": false})));
        assert_eq!(flags_of(&st), [(true, false), (true, true)]);
        // master Count In: section 1 counts in, with the master On or Off
        let st = migrated(v4(json!({"on": true, "count_in": true})));
        assert_eq!(flags_of(&st), [(true, true), (true, true)]);
        let st = migrated(v4(json!({"on": false, "count_in": true})));
        assert_eq!(flags_of(&st), [(false, true), (false, false)]);
        // no master object counts as Off
        let st = migrated(v4(Value::Null));
        assert_eq!(flags_of(&st), [(false, false), (false, false)]);
        let st = migrated(v4(json!({"count_in": false})));
        assert_eq!(flags_of(&st), [(false, false), (false, false)]);
    }

    #[test]
    fn schema_6_is_written_without_a_master_and_keeps_section_1_count_in() {
        let d = dir_with(&v4(json!({"on": true, "count_in": true})).to_string());
        let (st, _, _) = load(d.path());
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert_eq!(v["schema_version"], 7);
        assert!(v.get("metronome").is_none());
        assert_eq!(v["tempo"]["segments"][0]["count_in"], true);
        let (back, _, _) = load(d.path());
        assert_eq!(back.tempo, st.tempo);

        // a v5 file with a stray top-level master is not migrated and the key is dropped
        let mut stray = v4(json!({"on": false, "count_in": true}));
        stray["schema_version"] = json!(5);
        let d = dir_with(&stray.to_string());
        let (st, _, _) = load(d.path());
        assert_eq!(flags_of(&st), [(true, false), (true, true)]);
        save(d.path(), &st).unwrap();
        let v: Value =
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap();
        assert!(v.get("metronome").is_none());
    }

    fn detected_state() -> PlayerState {
        let st = migrated(json!({"schema_version": 5, "tempo": {"segments": [
            {"start_ms": 0.0, "bpm": 120.0},
            {"start_ms": 8500.0, "bpm": 93.0, "detected_ms": 8500.0}]}}));
        assert_eq!(st.tempo.segments.len(), 2);
        st
    }

    #[test]
    fn add_ends_at_the_next_section_or_the_track_end() {
        let mut s = detected_state();
        s.add(2000.0, 20000.0).unwrap();
        let Some(Boundary::Tick { tick }) = s.loops[0].end else {
            panic!("tick end")
        };
        assert_eq!(s.tempo.ms_at(tick), 8500.0);
        // the last section: the track end, never past it
        s.add(12000.0, 20000.0).unwrap();
        let Some(Boundary::Tick { tick }) = s.loops[1].end else {
            panic!("tick end")
        };
        let ms = s.tempo.ms_at(tick);
        assert!(
            ms <= 20000.0 && 20000.0 - ms < 2.0 * tempo_map::tick_ms(93.0),
            "{ms}"
        );
        // a next section past the track end: the track end
        let mut s = detected_state();
        s.add(2000.0, 6000.0).unwrap();
        let Some(Boundary::Tick { tick }) = s.loops[0].end else {
            panic!("tick end")
        };
        assert!(s.tempo.ms_at(tick) <= 6000.0);
        // at the track end: no end
        let mut s = detected_state();
        s.add(20000.0, 20000.0).unwrap();
        assert_eq!(s.loops[0].end, None);
        // timestamp mode
        let mut s = PlayerState::default();
        s.add(1000.0, 5000.0).unwrap();
        assert_eq!(s.loops[0].end, Some(Boundary::Ms { ms: 5000.0 }));
        assert!(s.loops[0].repeat && !s.loops[0].count_in);
        s.add(5000.0, 5000.0).unwrap();
        assert_eq!(s.loops[1].end, None);
    }

    #[test]
    fn max_loops() {
        let mut s = PlayerState::default();
        for i in 0..MAX_LOOPS {
            s.add(i as f64, 1e6).unwrap();
        }
        assert!(s.add(1e6, 1e6).is_err());
        assert_eq!(s.loops.len(), MAX_LOOPS);
    }

    #[test]
    fn source_choice() {
        let k = [
            "original",
            "stem:guitar",
            "backing:backing",
            "audio",
            "stem:vocals",
        ];
        assert_eq!(choose_source(None, &k).as_deref(), Some("backing:backing"));
        assert_eq!(
            choose_source(Some("stem:vocals"), &k).as_deref(),
            Some("stem:vocals")
        );
        assert_eq!(
            choose_source(Some("stem:gone"), &k).as_deref(),
            Some("backing:backing")
        );
        assert_eq!(
            choose_source(None, &["original", "audio", "stem:a"]).as_deref(),
            Some("audio")
        );
        assert_eq!(
            choose_source(None, &["original", "stem:a", "stem:b"]).as_deref(),
            Some("stem:a")
        );
        assert_eq!(choose_source(None, &["original"]), None);
    }

    fn marks(s: &PlayerState) -> Vec<(u8, f64)> {
        s.bookmarks.iter().map(|b| (b.n, b.ms)).collect()
    }

    #[test]
    fn bookmarks_round_trip() {
        let d = dir_with(
            &json!({"schema_version": 7, "bookmarks":
                [{"n": 3, "ms": 61500.0, "label": "riff"}, {"n": 0, "ms": 92000.0}]})
            .to_string(),
        );
        let (mut st, note, writable) = load(d.path());
        assert!(note.is_none() && writable && st.extra.is_empty());
        assert_eq!(marks(&st), [(0, 92000.0), (3, 61500.0)]);
        let read = || -> Value {
            serde_json::from_slice(&std::fs::read(d.path().join(PLAYER_FILE)).unwrap()).unwrap()
        };
        save(d.path(), &st).unwrap();
        assert_eq!(
            read()["bookmarks"],
            json!([{"n": 0, "ms": 92000.0}, {"n": 3, "ms": 61500.0, "label": "riff"}])
        );
        // moving keeps the unknown key
        assert!(st.set_bookmark(3, 1000.0, 100000.0).unwrap());
        assert_eq!(st.bookmarks[1].extra["label"], "riff");
        assert!(st.delete_bookmark(0) && st.delete_bookmark(3));
        assert!(!st.delete_bookmark(3));
        save(d.path(), &st).unwrap();
        assert!(read().get("bookmarks").is_none());
    }

    #[test]
    fn bad_bookmarks_are_dropped_without_a_note() {
        let load_with = |b: Value| {
            let d = dir_with(&json!({"schema_version": 7, "bookmarks": b}).to_string());
            let (st, note, writable) = load(d.path());
            assert!(note.is_none() && writable && st.extra.is_empty());
            marks(&st)
        };
        let got = load_with(json!([
            {"n": 10, "ms": 1.0}, {"n": -1, "ms": 1.0}, {"n": 3.5, "ms": 1.0}, {"n": "3", "ms": 1.0},
            {"ms": 1.0}, {"n": 1, "ms": -1}, {"n": 1, "ms": 1e12}, {"n": 1, "ms": "x"}, {"n": 1},
            7, null, {"n": 2, "ms": 5.0}, {"n": 2, "ms": 6.0}
        ]));
        assert_eq!(got, [(2, 5.0)]);
        assert!(load_with(json!({"n": 1, "ms": 1.0})).is_empty());
    }

    #[test]
    fn set_bookmark_goes_to_the_beat() {
        let place = |s: &mut PlayerState, ms: f64| {
            s.set_bookmark(1, ms, 20000.0).unwrap();
            s.bookmarks[0].ms
        };
        // two sections: 120 BPM from 0, 93 BPM from 8500
        let mut s = detected_state();
        assert_eq!(place(&mut s, 2100.0), 2000.0);
        assert_eq!(place(&mut s, 2250.0), 2000.0); // a tie takes the earlier beat
        let beat = 60000.0 / 93.0;
        assert!((place(&mut s, 8500.0 + 2.1 * beat) - (8500.0 + 2.0 * beat)).abs() < 0.01);
        assert!(20000.0 - place(&mut s, 20000.0) <= beat);
        let last = s.bookmarks[0].ms;
        assert!(!s.set_bookmark(1, 99999.0, 20000.0).unwrap());
        assert!(!s.set_bookmark(1, last + 0.4, 20000.0).unwrap());
        assert_eq!(s.bookmarks[0].ms, last);

        // the grid reaches back to 0 unless the first beat was set
        let mut s = bpm_state();
        assert_eq!(place(&mut s, 40.0), 0.0);
        s.tempo.segments[0].found_ms = Some(500.0);
        // the one stored at 0 is there already, and stays as it is
        assert!(!s.set_bookmark(1, 40.0, 20000.0).unwrap());
        assert!(s.set_bookmark(2, 40.0, 20000.0).unwrap());
        assert_eq!(marks(&s), [(1, 0.0), (2, 500.0)]);

        let mut s = PlayerState::default();
        assert_eq!(place(&mut s, 1234.5), 1234.5);
        assert!(!s.set_bookmark(1, 1235.0, 20000.0).unwrap());
        assert_eq!(place(&mut s, 20000.0), 19999.0);
        assert_eq!(place(&mut s, -5.0), 0.0);

        assert!(s.set_bookmark(10, 1.0, 20000.0).is_err());
        assert!(s.set_bookmark(2, f64::NAN, 20000.0).is_err());
        assert_eq!(marks(&s), [(1, 0.0)]);
    }

    #[test]
    fn bookmark_place_follows_the_tempo() {
        let mut s = bpm_state();
        s.set_bookmark(1, 2000.0, 20000.0).unwrap();
        let place = |s: &PlayerState| s.bookmark_place(s.bookmarks[0].ms, 20000.0);
        assert_eq!(place(&s), Some(2000.0));
        let fast = s.tempo.clone();
        let mut slow = fast.clone();
        slow.segments[0].bpm = 60.0;
        s.apply_tempo_change(slow);
        assert_eq!(place(&s), Some(1500.0));
        s.apply_tempo_change(fast);
        assert_eq!(place(&s), Some(2000.0));
        assert_eq!(s.bookmark_place(s.bookmarks[0].ms, 2000.0), None);
        s.apply_tempo_change(TempoMap::default());
        assert_eq!(place(&s), Some(2000.0));
    }
}
