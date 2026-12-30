//! The `sync` entry of a tab in `tablature.json` (gui-tablature-sync plan 2.12): its types, the
//! lenient and bounded read, and the identity of the tab and of the audio files it was made from.
//! No Tauri. The entry itself is read and set through `TabState` (`tablature_state.rs`).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::Path;

use claxon::{FlacReader, FlacReaderOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fsutil;
use crate::tablature_ipc::MAX_TAB_BYTES;
use crate::track_meta::md5_hex;

/// Version of the stored shape. A higher one is left alone.
pub const SYNC_VERSION: u64 = 1;
/// Which matching method made the times.
pub const METHOD: u32 = 1;

pub const NOTE_RECORDING_CHANGED: &str = "The recording has changed. Sync again.";
pub const NOTE_NEWER_SYNC: &str = "This sync was made by a newer version.";

/// The latest time that is accepted.
pub const MAX_MS: u32 = 30 * 60 * 1000;
// The counts are those of the events (plan 2.3).
const MAX_BARS: usize = 5_000;
const MAX_UNHEARD: usize = 100_000;
const MAX_AUDIO_FILES: usize = 16;
/// The largest audio file without an MD5 in a FLAC header that is read for its identity.
const MAX_HASHED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The content of the tab file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabId {
    pub size: u64,
    pub fnv: String,
}

/// One audio file the sync was made from. `file` is relative to the track folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AudioId {
    /// A FLAC file with an MD5 in its header: only the header is read.
    Flac {
        file: String,
        id: String,
        frames: u64,
    },
    /// Anything else: the whole file is read.
    Bytes {
        file: String,
        size: u64,
        fnv: String,
    },
}

impl AudioId {
    pub fn file(&self) -> &str {
        match self {
            AudioId::Flac { file, .. } | AudioId::Bytes { file, .. } => file,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Doubt {
    Hole,
    Missing,
    Time,
}

/// What the webview gets. Bars are in played order, times in ms of the recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncView {
    /// Start of every played bar; `None`: not in the recording.
    pub bars: Vec<Option<u32>>,
    /// Where the last bar that has a time ends.
    pub end: u32,
    /// Bar to where it ends, for bars followed by a part that is not in the tab.
    pub holes: BTreeMap<u32, u32>,
    /// Points set by hand: bar to its start.
    pub points: BTreeMap<u32, u32>,
    /// Semitones the tab is written above the recording.
    pub key: i32,
    pub tempo: f64,
    pub margin: f64,
    pub q: f64,
    pub weak: bool,
    /// Bars that are red as a whole.
    pub doubtful: BTreeMap<u32, Doubt>,
    /// Chords that are not heard: lane, tick.
    pub unheard: Vec<[u32; 2]>,
}

/// The `sync` object as stored.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoredSync {
    pub version: u64,
    pub method: u32,
    pub tab: TabId,
    pub audio: Vec<AudioId>,
    #[serde(flatten)]
    pub view: SyncView,
}

/// What a tab's entry holds.
#[derive(Debug, Clone, PartialEq)]
pub enum SyncEntry {
    /// No sync, or one that breaks a rule.
    None,
    /// Written by a newer version: not used and not overwritten.
    Newer,
    Stored(Box<StoredSync>),
}

/// Whether a stored sync still counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Current,
    TabChanged,
    RecordingChanged,
}

impl StoredSync {
    pub fn new(tab: TabId, audio: Vec<AudioId>, view: SyncView) -> StoredSync {
        StoredSync {
            version: SYNC_VERSION,
            method: METHOD,
            tab,
            audio,
            view,
        }
    }

    /// The rules of the stored data: counts, names, finite and ordered times.
    pub fn check(&self) -> Result<(), String> {
        let v = &self.view;
        let rule = |ok: bool, what: &str| {
            if ok {
                Ok(())
            } else {
                Err(format!("invalid sync: {what}"))
            }
        };
        rule(self.version == SYNC_VERSION, "version")?;
        rule(
            (1..=MAX_AUDIO_FILES).contains(&self.audio.len())
                && self.audio.iter().all(|a| is_audio_path(a.file())),
            "audio files",
        )?;
        rule((1..=MAX_BARS).contains(&v.bars.len()), "number of bars")?;
        rule(v.end <= MAX_MS, "end")?;
        let mut last = None;
        for &t in v.bars.iter().flatten() {
            rule(last.is_none_or(|l| l <= t) && t <= v.end, "order of bars")?;
            last = Some(t);
        }
        rule(last.is_some(), "no bar has a time")?;
        for (&bar, &ms) in &v.holes {
            let i = bar as usize;
            let start = v.bars.get(i).copied().flatten();
            // The map is by bar and the times never fall, so each scan stops at the next bar
            // with a time.
            let next = v.bars.iter().skip(i + 1).find_map(|&t| t).unwrap_or(v.end);
            rule(start.is_some_and(|s| s <= ms && ms <= next), "holes")?;
        }
        let mut last = None;
        for (&bar, &ms) in &v.points {
            rule(
                (bar as usize) < v.bars.len() && ms <= MAX_MS && last.is_none_or(|l| l < ms),
                "points",
            )?;
            last = Some(ms);
        }
        rule(
            v.doubtful.keys().all(|&b| (b as usize) < v.bars.len()),
            "doubtful bars",
        )?;
        rule(v.unheard.len() <= MAX_UNHEARD, "unheard chords")?;
        rule((-12..=12).contains(&v.key), "key")?;
        rule((0.1..=10.0).contains(&v.tempo), "tempo")?;
        rule(v.margin.is_finite() && v.q.is_finite(), "fit")
    }
}

/// Reads the value of a `sync` key. Never fails: what breaks a rule counts as none.
pub fn parse(value: &Value) -> SyncEntry {
    match value.get("version").and_then(Value::as_u64) {
        Some(n) if n > SYNC_VERSION => return SyncEntry::Newer,
        Some(SYNC_VERSION) => {}
        _ => return SyncEntry::None,
    }
    let read = || {
        let stored = StoredSync {
            version: SYNC_VERSION,
            method: u32::deserialize(value.get("method")?).ok()?,
            tab: TabId::deserialize(value.get("tab")?).ok()?,
            audio: Vec::deserialize(value.get("audio")?).ok()?,
            // Not flattened here: serde would lose the number keys of the maps.
            view: SyncView::deserialize(value).ok()?,
        };
        stored.check().ok()?;
        Some(stored)
    };
    read().map_or(SyncEntry::None, |s| SyncEntry::Stored(Box::new(s)))
}

fn is_plain(name: &str) -> bool {
    fsutil::validate_file_name(name).is_ok() && !name.contains(['/', '\\'])
}

/// A plain name, or a plain name in `stems/`.
fn is_audio_path(path: &str) -> bool {
    is_plain(path.strip_prefix("stems/").unwrap_or(path))
}

/// Opens a regular file (no symlink, no pipe) and tells its size.
fn open_regular(path: &Path) -> io::Result<(File, u64)> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    Ok((File::open(path)?, meta.len()))
}

/// Size and FNV-1a, without holding the file in memory. Refuses more than `max` bytes.
fn hash(file: impl Read, max: u64) -> io::Result<(u64, String)> {
    let mut file = file.take(max + 1);
    let mut h: u64 = 0xcbf29ce484222325;
    let mut size = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        size += n as u64;
        for &b in &buf[..n] {
            h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
    }
    if size > max {
        return Err(io::Error::other("the file is too large"));
    }
    Ok((size, format!("{h:016x}")))
}

/// The identity of a tab's bytes, for a caller that has them.
pub fn tab_id(bytes: &[u8]) -> TabId {
    TabId {
        size: bytes.len() as u64,
        fnv: fsutil::fnv1a64_hex(bytes),
    }
}

/// The identity of the tab file `name` in the track folder `dir`.
pub fn read_tab_id(dir: &Path, name: &str) -> io::Result<TabId> {
    if !is_plain(name) {
        return Err(io::Error::other("not a file name"));
    }
    let (file, _) = open_regular(&dir.join(name))?;
    let (size, fnv) = hash(file, MAX_TAB_BYTES)?;
    Ok(TabId { size, fnv })
}

/// The MD5 and frame count of a FLAC header; only STREAMINFO is read. `None`: not a FLAC file,
/// or one without an MD5.
fn flac_header(file: impl Read) -> Option<(String, u64)> {
    let options = FlacReaderOptions {
        metadata_only: true,
        read_vorbis_comment: false,
    };
    let reader = FlacReader::new_ext(BufReader::with_capacity(4096, file), options).ok()?;
    let info = reader.streaminfo();
    (info.md5sum != [0; 16]).then(|| (md5_hex(info.md5sum), info.samples.unwrap_or(0)))
}

/// The identity of the audio file `file` (relative to the track folder `dir`).
pub fn audio_id(dir: &Path, file: &str) -> Result<AudioId, String> {
    let cannot = |e: io::Error| format!("cannot read {file}: {e}");
    if !is_audio_path(file) {
        return Err(format!("\"{file}\" is not a file of the track"));
    }
    let path = dir.join(file);
    let (handle, _) = open_regular(&path).map_err(cannot)?;
    let file_name = file.to_string();
    if let Some((id, frames)) = flac_header(handle) {
        return Ok(AudioId::Flac {
            file: file_name,
            id,
            frames,
        });
    }
    let (handle, _) = open_regular(&path).map_err(cannot)?;
    let (size, fnv) = hash(handle, MAX_HASHED_BYTES).map_err(cannot)?;
    Ok(AudioId::Bytes {
        file: file_name,
        size,
        fnv,
    })
}

/// Whether the tab and the audio files are still the ones the sync was made from. What cannot be
/// read counts as changed.
pub fn status(dir: &Path, tab_name: &str, sync: &StoredSync) -> Status {
    if read_tab_id(dir, tab_name).ok().as_ref() != Some(&sync.tab) {
        return Status::TabChanged;
    }
    let same = |a: &AudioId| audio_id(dir, a.file()).ok().as_ref() == Some(a);
    if sync.audio.iter().all(same) {
        Status::Current
    } else {
        Status::RecordingChanged
    }
}

/// Whether the tab file is known to differ from the one the sync was made from. False when that
/// cannot be told (a missing or unreadable file), so that nothing is removed by mistake.
pub(crate) fn tab_differs(dir: &Path, name: &str, sync: &StoredSync) -> bool {
    if !is_plain(name) {
        return false;
    }
    // the size alone often tells, without reading
    match fs::symlink_metadata(dir.join(name)) {
        Ok(m) if m.is_file() && m.len() != sync.tab.size => true,
        _ => read_tab_id(dir, name).is_ok_and(|id| id != sync.tab),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tablature_state::{self, TabState, TABLATURE_FILE};
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    use serde_json::json;
    use std::path::PathBuf;

    const TAB: &str = "song.gp";
    const GUITAR: &str = "stems/guitar.flac";

    fn flac(seed: i32) -> Vec<u8> {
        let samples: Vec<i32> = (0..4096).map(|i| (i * seed) % 1000).collect();
        let config = flacenc::config::Encoder::default().into_verified().unwrap();
        let source = flacenc::source::MemSource::from_samples(&samples, 1, 16, 44_100);
        let stream = flacenc::encode_with_fixed_block_size(&config, source, 4096).unwrap();
        let mut sink = flacenc::bitsink::ByteSink::new();
        stream.write(&mut sink).unwrap();
        sink.as_slice().to_vec()
    }

    fn track() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().to_path_buf();
        fs::create_dir(p.join("stems")).unwrap();
        fs::write(p.join(TAB), b"the tab").unwrap();
        fs::write(p.join(GUITAR), flac(3)).unwrap();
        fs::write(p.join("audio.wav"), b"not a flac file").unwrap();
        fs::write(p.join("backing.flac"), flac(7)).unwrap();
        (d, p)
    }

    fn sample(dir: &Path) -> StoredSync {
        let view = SyncView {
            bars: vec![Some(360), Some(1645), None, Some(3000)],
            end: 90_000,
            holes: BTreeMap::from([(1, 2900)]),
            points: BTreeMap::from([(1, 1645), (3, 3000)]),
            key: -1,
            tempo: 1.0,
            margin: 0.197,
            q: 0.388,
            weak: false,
            doubtful: BTreeMap::from([(1, Doubt::Hole), (2, Doubt::Missing), (3, Doubt::Time)]),
            unheard: vec![[2, 46_080]],
        };
        let audio = vec![
            audio_id(dir, GUITAR).unwrap(),
            audio_id(dir, "audio.wav").unwrap(),
        ];
        StoredSync::new(read_tab_id(dir, TAB).unwrap(), audio, view)
    }

    /// A track whose tab is synced, with a lane and a zoom.
    fn synced() -> (tempfile::TempDir, PathBuf, StoredSync) {
        let (d, p) = track();
        let sync = sample(&p);
        let mut st = TabState::default();
        st.active = Some(TAB.into());
        st.zoom = 90;
        st.set_lane(TAB, 2);
        st.set_sync(TAB, Some(&sync)).unwrap();
        tablature_state::save(&p, &st).unwrap();
        (d, p, sync)
    }

    fn written(dir: &Path) -> Value {
        serde_json::from_slice(&fs::read(dir.join(TABLATURE_FILE)).unwrap()).unwrap()
    }

    fn entry(dir: &Path) -> SyncEntry {
        tablature_state::load(dir).0.sync(TAB)
    }

    #[test]
    fn round_trip_in_the_shape_of_the_plan() {
        let (_d, p, sync) = synced();
        assert_eq!(entry(&p), SyncEntry::Stored(Box::new(sync.clone())));
        assert_eq!(status(&p, TAB, &sync), Status::Current);
        let v = written(&p)["tabs"][TAB]["sync"].clone();
        assert_eq!(v["version"], 1);
        assert_eq!(v["method"], 1);
        assert_eq!(v["tab"], json!({"size": 7, "fnv": sync.tab.fnv}));
        assert_eq!(v["audio"][0]["file"], GUITAR);
        assert_eq!(v["audio"][0]["frames"], 4096);
        assert_eq!(v["audio"][0]["id"].as_str().unwrap().len(), 32);
        assert_eq!(v["audio"][1]["size"], 15);
        assert_eq!(v["bars"], json!([360, 1645, null, 3000]));
        assert_eq!(v["holes"], json!({"1": 2900}));
        assert_eq!(v["points"], json!({"1": 1645, "3": 3000}));
        assert_eq!(
            v["doubtful"],
            json!({"1": "hole", "2": "missing", "3": "time"})
        );
        assert_eq!(v["unheard"], json!([[2, 46080]]));
    }

    #[test]
    fn each_broken_field_gives_none_and_keeps_lane_and_zoom() {
        let (_d, p, _) = synced();
        let good = written(&p);
        let broken: &[(&str, Value)] = &[
            ("version", json!(0)),
            ("version", json!("1")),
            ("method", json!(-1)),
            ("tab", json!({"size": 7})),
            ("audio", json!([])),
            ("audio", json!([{"file": GUITAR}])),
            (
                "audio",
                json!([{"file": "../x.flac", "id": "0", "frames": 1}]),
            ),
            (
                "audio",
                json!([{"file": "/dev/zero", "size": 1, "fnv": "0"}]),
            ),
            (
                "audio",
                json!([{"file": "stems/../../x", "size": 1, "fnv": "0"}]),
            ),
            ("bars", json!([])),
            ("bars", json!([null, null, null, null])),
            ("bars", json!([360, 359, null, 3000])),
            ("bars", json!([-1, 1645, null, 3000])),
            ("bars", json!([360.5, 1645, null, 3000])),
            ("bars", json!(vec![1; MAX_BARS + 1])),
            ("end", json!(2999)),
            ("end", json!(MAX_MS + 1)),
            ("holes", json!({"2": 2000})),
            ("holes", json!({"9": 2000})),
            ("holes", json!({"1": 3001})),
            ("holes", json!({"1": 1644})),
            ("holes", json!({"x": 2000})),
            ("points", json!({"4": 3000})),
            ("points", json!({"1": 3000, "3": 3000})),
            ("points", json!({"1": MAX_MS + 1})),
            ("key", json!(13)),
            ("tempo", json!(0)),
            ("tempo", json!(null)),
            ("margin", json!("high")),
            ("q", json!(null)),
            ("weak", json!(0)),
            ("doubtful", json!({"4": "time"})),
            ("doubtful", json!({"1": "red"})),
            ("unheard", json!(vec![[0, 0]; MAX_UNHEARD + 1])),
            ("unheard", json!([[2]])),
        ];
        let mut cases: Vec<Value> = broken
            .iter()
            .map(|(key, bad)| {
                let mut sync = good["tabs"][TAB]["sync"].clone();
                sync[*key] = bad.clone();
                sync
            })
            .collect();
        for key in good["tabs"][TAB]["sync"].as_object().unwrap().keys() {
            let mut sync = good["tabs"][TAB]["sync"].clone();
            sync.as_object_mut().unwrap().remove(key);
            cases.push(sync);
        }
        cases.extend([json!(null), json!(5), json!("sync"), json!([1]), json!({})]);
        for sync in cases {
            let mut file = good.clone();
            file["tabs"][TAB]["sync"] = sync.clone();
            fs::write(p.join(TABLATURE_FILE), file.to_string()).unwrap();
            let (st, note) = tablature_state::load(&p);
            let text: String = sync.to_string().chars().take(300).collect();
            assert_eq!(st.sync(TAB), SyncEntry::None, "{text}");
            assert_eq!(note, None, "{text}");
            assert_eq!((st.lane(TAB), st.zoom), (Some(2), 90), "{text}");
            assert_eq!(st.active.as_deref(), Some(TAB), "{text}");
        }
    }

    #[test]
    fn numbers_that_are_not_finite_are_not_stored() {
        let (_d, p) = track();
        for bad in [f64::NAN, f64::INFINITY] {
            for field in 0..3 {
                let mut sync = sample(&p);
                *[
                    &mut sync.view.tempo,
                    &mut sync.view.margin,
                    &mut sync.view.q,
                ][field] = bad;
                let mut st = TabState::default();
                assert!(st.set_sync(TAB, Some(&sync)).is_err(), "{field} {bad}");
                assert_eq!(st, TabState::default());
            }
        }
    }

    #[test]
    fn changed_tab_bytes_do_not_count_and_go_at_the_next_write() {
        for new in [&b"THE TAB"[..], b"another tab"] {
            let (_d, p, sync) = synced();
            fs::write(p.join(TAB), new).unwrap();
            assert_eq!(status(&p, TAB, &sync), Status::TabChanged);
            let st = tablature_state::load(&p).0;
            tablature_state::save(&p, &st).unwrap();
            assert_eq!(
                written(&p)["tabs"][TAB],
                json!({"lane": 2}),
                "the sync goes"
            );
        }
        // the same bytes written again keep it
        let (_d, p, sync) = synced();
        fs::write(p.join(TAB), b"the tab").unwrap();
        assert_eq!(status(&p, TAB, &sync), Status::Current);
        // a tab that cannot be read does not remove it
        fs::remove_file(p.join(TAB)).unwrap();
        assert_eq!(status(&p, TAB, &sync), Status::TabChanged);
        tablature_state::save(&p, &tablature_state::load(&p).0).unwrap();
        assert_eq!(entry(&p), SyncEntry::Stored(Box::new(sync)));
    }

    #[test]
    fn changed_or_missing_audio_does_not_count_a_backing_does() {
        let (_d, p, sync) = synced();
        fs::write(p.join("backing.flac"), flac(11)).unwrap();
        fs::remove_file(p.join("backing.flac")).unwrap();
        assert_eq!(status(&p, TAB, &sync), Status::Current);
        fs::write(p.join(GUITAR), flac(5)).unwrap();
        assert_eq!(status(&p, TAB, &sync), Status::RecordingChanged);
        fs::remove_file(p.join(GUITAR)).unwrap();
        assert_eq!(status(&p, TAB, &sync), Status::RecordingChanged);
        fs::write(p.join(GUITAR), flac(3)).unwrap();
        assert_eq!(status(&p, TAB, &sync), Status::Current);
        fs::write(p.join("audio.wav"), b"not a FLAC file").unwrap();
        assert_eq!(status(&p, TAB, &sync), Status::RecordingChanged);
        // the recording's change does not remove the sync from the file
        tablature_state::save(&p, &tablature_state::load(&p).0).unwrap();
        assert_eq!(entry(&p), SyncEntry::Stored(Box::new(sync)));
    }

    #[test]
    fn a_flac_file_is_known_by_its_header_alone() {
        let (_d, p) = track();
        let before = audio_id(&p, GUITAR).unwrap();
        let bytes = flac(3);
        // "fLaC", a block header and STREAMINFO
        fs::write(p.join(GUITAR), &bytes[..42]).unwrap();
        assert_eq!(audio_id(&p, GUITAR).unwrap(), before);
        // without an MD5 the whole file counts
        let mut none = bytes.clone();
        none[26..42].fill(0);
        fs::write(p.join(GUITAR), &none).unwrap();
        let AudioId::Bytes { size, fnv, .. } = audio_id(&p, GUITAR).unwrap() else {
            panic!("no MD5, so the bytes")
        };
        assert_eq!((size, fnv), (none.len() as u64, tab_id(&none).fnv));
    }

    #[test]
    fn only_regular_files_of_the_track_are_read() {
        let (_d, p) = track();
        for name in [
            "",
            "..",
            "../song.gp",
            "/dev/zero",
            "stems/",
            "a/b",
            "stems",
        ] {
            assert!(audio_id(&p, name).is_err(), "{name}");
            assert!(read_tab_id(&p, name).is_err(), "{name}");
        }
        std::os::unix::fs::symlink("/dev/zero", p.join("zero")).unwrap();
        assert!(audio_id(&p, "zero").is_err());
        assert!(read_tab_id(&p, "zero").is_err());
    }

    #[test]
    fn a_newer_sync_is_not_overwritten() {
        let (_d, p, sync) = synced();
        let mut file = written(&p);
        file["tabs"][TAB]["sync"] = json!({"version": 2, "shape": "unknown"});
        fs::write(p.join(TABLATURE_FILE), file.to_string()).unwrap();
        // the tab has changed too: still kept
        fs::write(p.join(TAB), b"another tab").unwrap();
        let (mut st, note) = tablature_state::load(&p);
        assert_eq!(note, None);
        assert_eq!(st.sync(TAB), SyncEntry::Newer);
        assert!(st.set_sync(TAB, Some(&sync)).is_err());
        assert!(st.set_sync(TAB, None).is_err());
        st.zoom = 150;
        st.set_lane(TAB, 1);
        tablature_state::save(&p, &st).unwrap();
        assert_eq!(
            written(&p)["tabs"][TAB],
            json!({"lane": 1, "sync": {"version": 2, "shape": "unknown"}})
        );
    }

    #[test]
    fn lane_and_zoom_keep_the_sync_byte_for_byte() {
        let (_d, p, sync) = synced();
        let before = fs::read_to_string(p.join(TABLATURE_FILE)).unwrap();
        let mut st = tablature_state::load(&p).0;
        st.set_lane(TAB, 3);
        st.zoom = 120;
        tablature_state::save(&p, &st).unwrap();
        let after = fs::read_to_string(p.join(TABLATURE_FILE)).unwrap();
        let expected = before
            .replace("\"lane\": 2,", "\"lane\": 3,")
            .replace("\"zoom\": 90", "\"zoom\": 120");
        assert_ne!(before, after);
        assert_eq!(after, expected);
        assert_eq!(entry(&p), SyncEntry::Stored(Box::new(sync)));
    }

    #[test]
    fn removing_and_unlisting_drop_the_sync() {
        let (_d, p, sync) = synced();
        let mut st = tablature_state::load(&p).0;
        st.set_sync(TAB, None).unwrap();
        assert_eq!(st.sync(TAB), SyncEntry::None);
        assert_eq!(st.lane(TAB), Some(2));
        st.set_sync(TAB, Some(&sync)).unwrap();
        st.retain_listed(&["other.gp".to_string()]);
        assert_eq!(st.sync(TAB), SyncEntry::None);
        tablature_state::save(&p, &st).unwrap();
        assert_eq!(written(&p)["tabs"], json!({}));
    }
}
