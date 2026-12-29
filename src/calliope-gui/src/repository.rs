//! The on-disk track repository: layout, scan, save transaction, delete and export.
//! Pure file logic, no Tauri. See plan sections 2.2 to 2.4.
//!
//! Data safety rules: nothing a user put in the repository is ever deleted or overwritten.
//! Removed and replaced files go to `trash/`; the only things removed are Calliope's own
//! temp/part files and its own freshly created copies when a transaction is rolled back.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::export_record::{self, ExportEntry, TrackExports, EXPORTS_KEY};
use crate::fsutil;
use crate::track_meta::{
    self, BackingVariant, LoudnessRecord, StemEntry, TrackEdits, TrackMeta, TrackType,
};

pub const MARKER: &str = "calliope-repository.json";
pub const REPO_SCHEMA: u64 = 1;
const TRACK_FILE: &str = "track.json";
use crate::player_state::PLAYER_FILE; // next to `track.json`; copied by Export when present
use crate::tablature_state::TABLATURE_FILE; // the same

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoStatus {
    /// Marker present.
    Ok,
    /// Exists and is empty.
    Empty,
    /// Exists, not empty, no (readable) marker.
    Other,
    Missing,
    /// Marker written by a newer Calliope.
    Newer,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrackRecord {
    pub id: String,
    #[serde(rename = "type")]
    pub track_type: TrackType,
    pub band: String,
    pub album: String,
    /// The album's place among the band's albums; `None` = not ordered.
    pub album_position: Option<u32>,
    pub title: String,
    /// The track's place in its album; `None` = not ordered.
    pub position: Option<u32>,
    pub composers: Vec<String>,
    pub year: Option<i64>,
    pub source_url: Option<String>,
    pub copyright: Option<String>,
    pub audio: Option<String>,
    pub original: Option<String>,
    pub stems: Vec<StemEntry>,
    pub stem_model: Option<String>,
    pub tablatures: Vec<String>,
    pub backings: Vec<BackingVariant>,
    pub imported: String,
    pub modified: String,
    pub revision: String,
    /// The last export to each destination (read leniently from `exports`).
    pub exports: TrackExports,
    /// The export's slow count-in, from `exports.slow_count_in`.
    pub slow_count_in: bool,
    /// Files listed in the metadata that are not on disk.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub dir: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Library {
    pub root: String,
    pub tracks: Vec<TrackRecord>,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TabEntry {
    Keep { name: String },
    Add { token: String },
    Replace { name: String, token: String },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SaveTrackRequest {
    pub id: String,
    pub revision: String,
    pub edits: TrackEdits,
    pub tablatures: Vec<TabEntry>,
    /// Absent = unchanged, `null` = clear, a number = set the track's position in its album.
    #[serde(default, deserialize_with = "double_option")]
    pub position: Option<Option<u32>>,
    /// Absent = unchanged, `null` = clear, a number = set the album's position among the band's albums.
    #[serde(default, deserialize_with = "double_option")]
    pub album_position: Option<Option<u32>>,
    /// Other tracks changed together with this one (a rename of a band or album). Ignored by
    /// `Repository::save_track`; the IPC layer runs it (plan 2.5).
    #[serde(default)]
    pub group: Vec<TrackPatch>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SaveResult {
    pub track: TrackRecord,
    pub warnings: Vec<String>,
    /// Records of the other tracks written with the main one (IPC `group`).
    pub updated: Vec<TrackRecord>,
    pub failed: Vec<BatchFailure>,
}

/// One track's change in a batch. `None` = unchanged (positions: `Some(None)` clears).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TrackPatch {
    pub id: String,
    pub revision: String,
    #[serde(default)]
    pub band: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub position: Option<Option<u32>>,
    #[serde(default, deserialize_with = "double_option")]
    pub album_position: Option<Option<u32>>,
}

/// Absent key = `None` (via `default`), JSON `null` = `Some(None)`, a number = `Some(Some(n))`.
fn double_option<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<u32>>, D::Error> {
    <Option<u32> as Deserialize>::deserialize(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TrackRef {
    pub id: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BatchFailure {
    pub id: String,
    pub title: String,
    pub message: String,
}

/// What `clear_rc5_holders` did: the records of the cleared tracks and the failures.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ClearOutcome {
    pub cleared: Vec<TrackRecord>,
    pub failed: Vec<BatchFailure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct UpdateResult {
    pub tracks: Vec<TrackRecord>,
    pub failed: Vec<BatchFailure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct DeleteResult {
    pub deleted: Vec<String>,
    pub failed: Vec<BatchFailure>,
}

/// Most tracks one batch may touch.
pub const MAX_BATCH: usize = 5000;

struct PreparedItem {
    id: String,
    dir: PathBuf,
    meta: TrackMeta,
    changed: bool,
}

/// Result of phase 1 of a batch (nothing written yet); see `Repository::commit_patches`.
pub struct PreparedPatches {
    items: Vec<PreparedItem>,
}

/// A track to create from scratch (tests, the fixture builder, the future import feature).
#[derive(Debug, Clone)]
#[allow(dead_code)] // for tests and the future import feature
pub struct NewTrack {
    /// `None` generates a UUIDv7.
    pub id: Option<String>,
    pub edits: TrackEdits,
    /// File name of the audio inside the track folder.
    pub audio_name: String,
    /// `(file name in the track folder, source path)`.
    pub tablatures: Vec<(String, PathBuf)>,
}

#[allow(dead_code)] // used by the save job (task 9)
/// What the editor's save job hands to `Repository::save_backing`.
pub struct BackingSave<'a> {
    pub id: &'a str,
    /// The session's target variant id (`None` = the default `backing`).
    pub variant: Option<&'a str>,
    /// The stems of the editor session; must equal the track's current list.
    pub stems: &'a [StemEntry],
    /// The rendered FLAC, inside the track folder.
    pub part: &'a Path,
    pub mix: serde_json::Value,
    pub sample_rate: u32,
    pub bits: u32,
    /// Measured loudness of the rendered file, stored on the variant.
    pub loudness: Option<LoudnessRecord>,
}

/// What the normalize job hands to `Repository::replace_backing_audio`: a finished part file
/// that replaces the audio of an existing variant.
pub struct BackingReplace<'a> {
    pub id: &'a str,
    pub variant: &'a str,
    /// The variant's `backings/<x>.flac`; must still be the variant's file.
    pub file: &'a str,
    /// The rendered FLAC, inside the track folder.
    pub part: &'a Path,
    /// The file's stamp when the job read it; the file must not have changed since.
    pub before: fsutil::FileStamp,
    pub loudness: LoudnessRecord,
}

const VARIANT_CONFLICT: &str =
    "conflict: the backing variant changed on disk; select the track again";
const FILE_CONFLICT: &str =
    "conflict: the backing file changed on disk while normalizing; nothing was changed";

/// Hard-links `src` to `dest` (fails with `AlreadyExists` if `dest` exists). Where links are
/// unsupported, copies without clobbering instead.
#[allow(dead_code)] // used by the save job (task 9)
fn link_no_clobber(src: &Path, dest: &Path) -> io::Result<()> {
    match fs::hard_link(src, dest) {
        Ok(()) => {
            if let Some(p) = dest.parent() {
                fsutil::sync_dir(p);
            }
            Ok(())
        }
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::PermissionDenied
            ) =>
        {
            fsutil::copy_no_clobber(src, dest)
        }
        Err(e) => Err(e),
    }
}

#[derive(Debug, Clone)]
pub struct Repository {
    pub root: PathBuf,
}

fn io_err(what: &str, e: io::Error) -> String {
    format!("{what}: {e}")
}

fn stamp_now() -> String {
    track_meta::now_rfc3339().replace(['-', ':'], "")
}

fn read_marker(root: &Path) -> Option<Result<u64, ()>> {
    let bytes = match fs::read(root.join(MARKER)) {
        Ok(b) => b,
        Err(_) => return None,
    };
    let v: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => return Some(Err(())),
    };
    Some(v.get("schema_version").and_then(|n| n.as_u64()).ok_or(()))
}

pub fn status(root: &Path) -> RepoStatus {
    if !root.is_dir() {
        return RepoStatus::Missing;
    }
    match read_marker(root) {
        Some(Ok(n)) if n > REPO_SCHEMA => return RepoStatus::Newer,
        Some(Ok(_)) => return RepoStatus::Ok,
        _ => {}
    }
    match fs::read_dir(root) {
        Ok(mut it) => {
            if it.next().is_none() {
                RepoStatus::Empty
            } else {
                RepoStatus::Other
            }
        }
        Err(_) => RepoStatus::Other,
    }
}

/// Is `path` (canonicalised, or its nearest existing ancestor) inside the repository root?
pub(crate) fn inside_root(root: &Path, path: &Path) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    let mut p = path.to_path_buf();
    loop {
        if let Ok(c) = p.canonicalize() {
            return c.starts_with(&root);
        }
        if !p.pop() {
            return false;
        }
    }
}

fn valid_id(id: &str) -> Result<(), String> {
    if track_meta::is_valid_id(id) {
        Ok(())
    } else {
        Err(format!("invalid track id \"{id}\""))
    }
}

fn is_dot_or_tmp(name: &str) -> bool {
    name.starts_with('.') || name.ends_with(".tmp")
}

struct Loaded {
    meta: TrackMeta,
    revision: String,
}

/// Every file a track lists, relative to its folder: audio, original, stems, tablatures.
fn track_files(m: &TrackMeta) -> Vec<String> {
    let mut v: Vec<String> = m.audio.iter().cloned().collect();
    v.extend(m.original.iter().cloned());
    v.extend(m.stems.iter().map(|s| s.file.clone()));
    v.extend(m.tablatures.iter().cloned());
    v.extend(m.backings.iter().map(|b| b.file.clone()));
    v
}

impl Repository {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn tracks_dir(&self) -> PathBuf {
        self.root.join("tracks")
    }

    /// Adds the marker and `tracks/` only. Never changes anything else.
    pub fn ensure_layout(&self) -> Result<(), String> {
        if let Some(Ok(n)) = read_marker(&self.root) {
            if n > REPO_SCHEMA {
                return Err("the repository was written by a newer Calliope".into());
            }
        }
        fs::create_dir_all(self.tracks_dir())
            .map_err(|e| io_err("cannot create tracks folder", e))?;
        let marker = self.root.join(MARKER);
        if !marker.exists() {
            fsutil::write_atomic(
                &marker,
                format!("{{\n  \"schema_version\": {REPO_SCHEMA}\n}}\n").as_bytes(),
            )
            .map_err(|e| io_err("cannot write repository marker", e))?;
        }
        Ok(())
    }

    /// `<root>/tracks/<id>`, for a valid id naming a real folder (not a symlink).
    fn track_dir(&self, id: &str) -> Result<PathBuf, String> {
        valid_id(id)?;
        let dir = self.tracks_dir().join(id);
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() => Ok(dir),
            Ok(_) => Err(format!("\"{id}\" is not a track folder")),
            Err(_) => Err(format!("track \"{id}\" not found")),
        }
    }

    fn load(&self, id: &str) -> Result<(PathBuf, Loaded), String> {
        let dir = self.track_dir(id)?;
        let bytes =
            fs::read(dir.join(TRACK_FILE)).map_err(|e| io_err("cannot read track.json", e))?;
        let meta = track_meta::parse(&bytes, id).map_err(|e| format!("track \"{id}\": {e}"))?;
        Ok((
            dir,
            Loaded {
                meta,
                revision: track_meta::revision(&bytes),
            },
        ))
    }

    fn record(dir: &Path, l: Loaded) -> TrackRecord {
        let m = l.meta;
        let exports = export_record::read(m.extra.get(EXPORTS_KEY));
        let slow_count_in = export_record::slow_count_in(m.extra.get(EXPORTS_KEY));
        let missing = track_files(&m)
            .into_iter()
            .filter(|n| !dir.join(n).is_file())
            .collect();
        TrackRecord {
            id: m.id,
            track_type: m.track_type,
            band: m.band,
            album: m.album,
            album_position: m.album_position,
            title: m.title,
            position: m.position,
            composers: m.composers,
            year: m.year,
            source_url: m.source_url,
            copyright: m.copyright,
            audio: m.audio,
            original: m.original,
            stems: m.stems,
            stem_model: m.stem_model,
            tablatures: m.tablatures,
            backings: m.backings,
            imported: m.imported,
            modified: m.modified,
            revision: l.revision,
            exports,
            slow_count_in,
            missing,
        }
    }

    pub fn load_record(&self, id: &str) -> Result<TrackRecord, String> {
        let (dir, l) = self.load(id)?;
        Ok(Self::record(&dir, l))
    }

    /// Reads `track.json` as a raw JSON object, only for a track `track_meta::parse` accepts
    /// (problem tracks and tracks from a newer build are never rewritten).
    fn raw_meta(
        &self,
        id: &str,
    ) -> Result<(PathBuf, serde_json::Map<String, serde_json::Value>), String> {
        let dir = self.track_dir(id)?;
        let bytes =
            fs::read(dir.join(TRACK_FILE)).map_err(|e| io_err("cannot read track.json", e))?;
        track_meta::parse(&bytes, id).map_err(|e| format!("track \"{id}\": {e}"))?;
        match serde_json::from_slice(&bytes) {
            Ok(serde_json::Value::Object(o)) => Ok((dir, o)),
            _ => Err(format!("track \"{id}\": track.json is not a JSON object")),
        }
    }

    fn write_raw(
        dir: &Path,
        obj: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), String> {
        let mut text =
            serde_json::to_string_pretty(&serde_json::Value::Object(obj)).expect("JSON serialises");
        text.push('\n');
        fsutil::write_atomic(&dir.join(TRACK_FILE), text.as_bytes())
            .map_err(|e| io_err("cannot write track.json", e))
    }

    /// Writes `exports.<kind>` of the track and nothing else (not even `modified`), working on
    /// the raw JSON so that every other byte of meaning stays. The caller holds the repository lock.
    pub fn record_export(
        &self,
        id: &str,
        entry: &ExportEntry,
        at: &str,
    ) -> Result<TrackRecord, String> {
        let (dir, mut obj) = self.raw_meta(id)?;
        export_record::set(&mut obj, entry, at);
        Self::write_raw(&dir, obj)?;
        match entry {
            ExportEntry::Rc5 { memory } => {
                eprintln!("calliope: export recorded id={id} target=rc5 memory={memory} at={at}")
            }
            ExportEntry::Rc500 { memory, track } => {
                eprintln!(
                    "calliope: export recorded id={id} target=rc500 memory={memory} track={track} at={at}"
                )
            }
            ExportEntry::Tascam { path } => {
                eprintln!("calliope: export recorded id={id} target=tascam path={path} at={at}")
            }
            ExportEntry::Mp3 { path } => {
                eprintln!("calliope: export recorded id={id} target=mp3 path={path} at={at}")
            }
            ExportEntry::Ogg { path } => {
                eprintln!("calliope: export recorded id={id} target=ogg path={path} at={at}")
            }
        }
        self.load_record(id)
    }

    /// Sets the track's slow count-in switch (`exports.slow_count_in`) and nothing else (not even
    /// `modified`); writes only when it changes. The caller holds the repository lock.
    pub fn set_slow_count_in(&self, id: &str, on: bool) -> Result<TrackRecord, String> {
        let (dir, mut obj) = self.raw_meta(id)?;
        let changed = export_record::set_slow_count_in(&mut obj, on);
        if changed {
            Self::write_raw(&dir, obj)?;
        }
        eprintln!("calliope: export count-in id={id} slow={on} changed={changed}");
        self.load_record(id)
    }

    /// Removes the RC-5 entry of every track but `except` that names `memory` (one track per
    /// memory). Problem tracks are skipped; a write failure is reported and the others go on.
    pub fn clear_rc5_holders(&self, memory: u8, except: &str) -> ClearOutcome {
        self.clear_holders(
            except,
            |obj| export_record::rc5_memory(obj) == Some(memory),
            export_record::clear_rc5,
            &format!("memory={memory}"),
        )
    }

    /// Removes the RC-500 entry of every track but `except` that names `memory` and `track`
    /// (one track per memory and track). Other tracks of the memory and RC-5 entries stay.
    pub fn clear_rc500_holders(&self, memory: u8, track: u8, except: &str) -> ClearOutcome {
        self.clear_holders(
            except,
            |obj| export_record::rc500_slot(obj) == Some((memory, track)),
            export_record::clear_rc500,
            &format!("target=rc500 memory={memory} track={track}"),
        )
    }

    /// The folder walk shared by the `clear_*_holders`; `what` is the log text after the id.
    fn clear_holders(
        &self,
        except: &str,
        holds: impl Fn(&serde_json::Map<String, serde_json::Value>) -> bool,
        clear: impl Fn(&mut serde_json::Map<String, serde_json::Value>) -> bool,
        what: &str,
    ) -> ClearOutcome {
        let mut out = ClearOutcome::default();
        let mut names: Vec<String> = fs::read_dir(self.tracks_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for id in names {
            if is_dot_or_tmp(&id) || id == except || !track_meta::is_valid_id(&id) {
                continue;
            }
            let Ok(dir) = self.track_dir(&id) else {
                continue;
            };
            let Ok(bytes) = fs::read(dir.join(TRACK_FILE)) else {
                continue;
            };
            let Ok(serde_json::Value::Object(mut obj)) = serde_json::from_slice(&bytes) else {
                continue;
            };
            if !holds(&obj) {
                continue;
            }
            if let Err(m) = track_meta::parse(&bytes, &id) {
                eprintln!("calliope: export clear skipped id={id} reason={m}");
                continue;
            }
            clear(&mut obj);
            match Self::write_raw(&dir, obj) {
                Ok(()) => {
                    eprintln!("calliope: export cleared id={id} {what}");
                    if let Ok(r) = self.load_record(&id) {
                        out.cleared.push(r);
                    }
                }
                Err(message) => {
                    eprintln!("calliope: export clear failed id={id} {what} message={message}");
                    let title = track_meta::parse(&bytes, &id)
                        .map(|m| m.title)
                        .unwrap_or_default();
                    out.failed.push(BatchFailure { id, title, message });
                }
            }
        }
        out
    }

    /// Reads every track folder. Unreadable ones become problems; the scan never fails and
    /// never writes.
    pub fn scan(&self) -> Library {
        let mut tracks = Vec::new();
        let mut problems = Vec::new();
        let mut names: Vec<(String, bool)> = Vec::new();
        if let Ok(rd) = fs::read_dir(self.tracks_dir()) {
            for e in rd.flatten() {
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                names.push((e.file_name().to_string_lossy().into_owned(), is_dir));
            }
        }
        names.sort();
        for (name, is_dir) in names {
            if !is_dir || is_dot_or_tmp(&name) {
                continue;
            }
            let problem = |message: String| Problem {
                dir: name.clone(),
                message,
            };
            if !track_meta::is_valid_id(&name) {
                problems.push(problem("folder name is not a valid track id".into()));
                continue;
            }
            match self.load_record(&name) {
                Ok(r) => tracks.push(r),
                Err(m) => problems.push(problem(m)),
            }
        }
        Library {
            root: self.root.to_string_lossy().into_owned(),
            tracks,
            problems,
        }
    }

    /// Creates a new track folder (the id must not exist yet). On failure only what this call
    /// created is removed.
    #[allow(dead_code)] // for tests and the future import feature
    pub fn create_track(&self, new: NewTrack, audio_src: &Path) -> Result<TrackRecord, String> {
        let id = new.id.unwrap_or_else(track_meta::new_id);
        valid_id(&id)?;
        let now = track_meta::now_rfc3339();
        let e = new.edits;
        let meta = TrackMeta {
            schema_version: track_meta::CURRENT_SCHEMA,
            id: id.clone(),
            track_type: track_meta::TrackType::Backing,
            band: e.band.trim().to_string(),
            album: e.album.trim().to_string(),
            album_position: None,
            title: e.title.trim().to_string(),
            position: None,
            composers: e.composers.iter().map(|c| c.trim().to_string()).collect(),
            year: e.year,
            source_url: e
                .source_url
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            copyright: e
                .copyright
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            audio: Some(new.audio_name.clone()),
            original: None,
            stems: Vec::new(),
            stem_model: None,
            tablatures: new.tablatures.iter().map(|(n, _)| n.clone()).collect(),
            backings: Vec::new(),
            imported: now.clone(),
            modified: now,
            extra: Default::default(),
        };
        track_meta::validate_for_write(&meta)?;
        let mut files: Vec<(&str, &Path)> = vec![(new.audio_name.as_str(), audio_src)];
        files.extend(
            new.tablatures
                .iter()
                .map(|(n, p)| (n.as_str(), p.as_path())),
        );
        for (_, src) in &files {
            if !src.is_file() {
                return Err(format!("{} is not a file", src.display()));
            }
        }
        fs::create_dir_all(self.tracks_dir())
            .map_err(|e| io_err("cannot create tracks folder", e))?;
        let dir = self.tracks_dir().join(&id);
        fs::create_dir(&dir)
            .map_err(|e| io_err(&format!("cannot create track folder \"{id}\""), e))?;
        let mut created: Vec<PathBuf> = Vec::new();
        let result = (|| {
            for (name, src) in &files {
                let dest = dir.join(name);
                fsutil::copy_no_clobber(src, &dest)
                    .map_err(|e| io_err(&format!("cannot copy {name}"), e))?;
                created.push(dest);
            }
            fsutil::write_atomic(
                &dir.join(TRACK_FILE),
                track_meta::to_json_pretty(&meta).as_bytes(),
            )
            .map_err(|e| io_err("cannot write track.json", e))
        })();
        if let Err(e) = result {
            for f in created {
                let _ = fs::remove_file(f);
            }
            let _ = fs::remove_dir(&dir);
            return Err(e);
        }
        self.load_record(&id)
    }

    /// Copies `src` into the track and appends its name to the tablatures, in one step
    /// (gui-tablatures plan 2.6; no revision: nothing else of the track changes, except
    /// `modified`). The caller holds the repository lock.
    pub fn add_tablature(&self, id: &str, src: &Path) -> Result<TrackRecord, String> {
        let (dir, loaded) = self.load(id)?;
        let mut meta = loaded.meta;
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("the picked file has no usable name")?
            .to_string();
        fsutil::validate_file_name(&name).map_err(|e| format!("picked file: {e}"))?;
        if !src.is_file() {
            return Err(format!("{} is not a file", src.display()));
        }
        let lower = name.to_lowercase();
        if meta.tablatures.iter().any(|t| t.to_lowercase() == lower) {
            return Err(format!(
                "\"{name}\" is already in this track. Update it in the Library."
            ));
        }
        if track_files(&meta).iter().any(|f| f.to_lowercase() == lower) {
            return Err(format!(
                "tablature name \"{name}\" clashes with another file of the track"
            ));
        }
        meta.tablatures.push(name.clone());
        track_meta::validate_for_read(&meta)?;
        meta.modified = track_meta::now_rfc3339();

        let dest = dir.join(&name);
        fsutil::copy_no_clobber(src, &dest)
            .map_err(|e| io_err(&format!("cannot copy \"{name}\" into the track"), e))?;
        let json = track_meta::to_json_pretty(&meta);
        if let Err(e) = fsutil::write_atomic(&dir.join(TRACK_FILE), json.as_bytes()) {
            let _ = fs::remove_file(&dest); // our own copy
            return Err(io_err("cannot write track.json (nothing was changed)", e));
        }
        self.load_record(id)
    }

    /// The save transaction (plan 2.4). `lookup` resolves a pick token to the picked file.
    pub fn save_track(
        &self,
        req: SaveTrackRequest,
        lookup: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> Result<SaveResult, String> {
        // 1. resolve, re-read, compare the revision
        let (dir, loaded) = self.load(&req.id)?;
        if loaded.revision != req.revision {
            return Err("conflict: track.json changed on disk since it was loaded".into());
        }
        let old = loaded.meta;

        // 2. validate edits, tab entries and sources
        let mut meta = old.clone();
        track_meta::apply_edits(&mut meta, req.edits)?;
        track_meta::apply_patch(&mut meta, None, None, req.position, req.album_position)?;

        struct Plan {
            name: String,
            src: Option<PathBuf>,
            /// old name replaced by this entry
            replaces: Option<String>,
        }
        let mut plan: Vec<Plan> = Vec::new();
        let mut used_old: Vec<String> = Vec::new();
        let mut take_old = |name: &str| -> Result<(), String> {
            if !old.tablatures.iter().any(|t| t == name) {
                return Err(format!("unknown tablature \"{name}\""));
            }
            if used_old.iter().any(|u| u == name) {
                return Err(format!("tablature \"{name}\" is listed twice"));
            }
            used_old.push(name.to_string());
            Ok(())
        };
        let resolve = |token: &str| -> Result<(String, PathBuf), String> {
            let path =
                lookup(token).ok_or_else(|| format!("unknown or expired file pick \"{token}\""))?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("the picked file has no usable name")?
                .to_string();
            fsutil::validate_file_name(&name).map_err(|e| format!("picked file: {e}"))?;
            if !path.is_file() {
                return Err(format!("{} is not a file", path.display()));
            }
            Ok((name, path))
        };
        for entry in &req.tablatures {
            match entry {
                TabEntry::Keep { name } => {
                    take_old(name)?;
                    plan.push(Plan {
                        name: name.clone(),
                        src: None,
                        replaces: None,
                    });
                }
                TabEntry::Add { token } => {
                    let (name, path) = resolve(token)?;
                    plan.push(Plan {
                        name,
                        src: Some(path),
                        replaces: None,
                    });
                }
                TabEntry::Replace {
                    name: old_name,
                    token,
                } => {
                    take_old(old_name)?;
                    let (name, path) = resolve(token)?;
                    plan.push(Plan {
                        name,
                        src: Some(path),
                        replaces: Some(old_name.clone()),
                    });
                }
            }
        }
        let mut seen: Vec<String> = old
            .audio
            .iter()
            .chain(old.original.iter())
            .chain(old.stems.iter().map(|s| &s.file))
            .chain(old.backings.iter().map(|b| &b.file))
            .map(|a| a.to_lowercase())
            .collect();
        for p in &plan {
            fsutil::validate_file_name(&p.name)?;
            let lower = p.name.to_lowercase();
            if seen.contains(&lower) {
                return Err(format!(
                    "tablature name \"{}\" clashes with another file of the track",
                    p.name
                ));
            }
            seen.push(lower);
        }
        meta.tablatures = plan.iter().map(|p| p.name.clone()).collect();
        track_meta::validate_for_read(&meta)?;
        meta.modified = track_meta::now_rfc3339();

        // 3. copy new files in
        let mut created: Vec<PathBuf> = Vec::new();
        // (part file, final path) for same-name replaces
        let mut parts: Vec<(PathBuf, PathBuf)> = Vec::new();
        let rollback = |created: &[PathBuf], parts: &[(PathBuf, PathBuf)]| {
            for f in created {
                let _ = fs::remove_file(f);
            }
            for (part, _) in parts {
                let _ = fs::remove_file(part);
            }
        };
        for p in &plan {
            let Some(src) = &p.src else { continue };
            let dest = dir.join(&p.name);
            let same_name = p.replaces.as_deref() == Some(p.name.as_str());
            let r = if same_name {
                let part = fsutil::part_path(&dest).map_err(|e| io_err("cannot stage file", e));
                match part {
                    Ok(part) => {
                        fsutil::copy_to_part(src, &part).map(|()| parts.push((part, dest.clone())))
                    }
                    Err(e) => {
                        rollback(&created, &parts);
                        return Err(e);
                    }
                }
            } else {
                fsutil::copy_no_clobber(src, &dest).map(|()| created.push(dest.clone()))
            };
            if let Err(e) = r {
                rollback(&created, &parts);
                return Err(io_err(
                    &format!("cannot copy \"{}\" into the track", p.name),
                    e,
                ));
            }
        }

        // 4. write track.json atomically
        let json = track_meta::to_json_pretty(&meta);
        if let Err(e) = fsutil::write_atomic(&dir.join(TRACK_FILE), json.as_bytes()) {
            rollback(&created, &parts);
            return Err(io_err("cannot write track.json (nothing was changed)", e));
        }

        // 5. old files to the trash; failures are warnings
        let mut warnings = Vec::new();
        let mut trash = fsutil::FileTrash::new(&self.root, &stamp_now(), &req.id, "tablatures");
        let mut to_trash: Vec<&String> = old
            .tablatures
            .iter()
            .filter(|t| !used_old.contains(t))
            .collect();
        to_trash.extend(plan.iter().filter_map(|p| p.replaces.as_ref()));
        for name in to_trash {
            let path = dir.join(name);
            let same_name_part = parts.iter().any(|(_, dest)| *dest == path);
            if path.symlink_metadata().is_err() {
                continue;
            }
            match trash.move_in(&path) {
                Ok(_) => {}
                Err(e) => {
                    warnings.push(format!("could not move \"{name}\" to the trash: {e}"));
                    if same_name_part {
                        if let Some((part, _)) = parts.iter().find(|(_, d)| *d == path) {
                            warnings.push(format!(
                                "the new version of \"{name}\" was left as {}",
                                part.display()
                            ));
                        }
                        parts.retain(|(_, d)| *d != path);
                    }
                }
            }
        }
        for (part, dest) in &parts {
            if let Err(e) = fs::rename(part, dest) {
                warnings.push(format!(
                    "could not move the new version into place ({e}); it was left as {}",
                    part.display()
                ));
            }
        }
        for w in &warnings {
            eprintln!("calliope: repository warning: {w}");
        }

        // 6. re-scan the record
        let track = self.load_record(&req.id)?;
        Ok(SaveResult {
            track,
            warnings,
            updated: Vec::new(),
            failed: Vec::new(),
        })
    }

    /// The backing save transaction (plan 2.6). `save.part` is the finished render, a file of
    /// ours inside the track folder; it is removed on success only (the caller removes it on
    /// failure). The track must still be a stem track with the same stems as the session.
    #[allow(dead_code)] // used by the save job (task 9)
    pub fn save_backing(&self, save: BackingSave) -> Result<SaveResult, String> {
        const DEFAULT_ID: &str = "backing";
        let (dir, loaded) = self.load(save.id)?;
        let old = loaded.meta;
        if old.track_type != TrackType::Stem || old.stems != save.stems {
            return Err(
                "conflict: the stems of this track changed on disk; select it again".into(),
            );
        }
        let part_ok = fs::symlink_metadata(save.part)
            .map(|m| m.is_file())
            .unwrap_or(false);
        if !part_ok || save.part.parent() != Some(dir.as_path()) {
            return Err("the rendered backing file is missing".into());
        }
        if let Some(v) = save.variant {
            if !track_meta::is_valid_stem_name(v) {
                return Err(format!("invalid backing id \"{v}\""));
            }
        }
        let backings_dir = dir.join("backings");
        match fs::symlink_metadata(&backings_dir) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => {
                return Err(
                    "backings is not a real folder (a symlink or file); nothing was changed".into(),
                )
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_err("cannot read the backings folder", e)),
        }

        // target variant: replace the existing one, or create with a free id and file name
        let existing = save
            .variant
            .and_then(|v| old.backings.iter().position(|b| b.id == v));
        let now = track_meta::now_rfc3339();
        let mut meta = old.clone();
        let (index, rel_file) = match existing {
            Some(i) => (i, old.backings[i].file.clone()),
            None => {
                let base = save.variant.unwrap_or(DEFAULT_ID);
                let base_name = if base == DEFAULT_ID {
                    "Backing".to_string()
                } else {
                    base.to_string()
                };
                let taken = |id: &str, file: &str| {
                    old.backings
                        .iter()
                        .any(|b| b.id == id || b.file.eq_ignore_ascii_case(file))
                        || track_files(&old)
                            .iter()
                            .any(|f| f.to_lowercase() == file.to_lowercase())
                        || dir.join(file).symlink_metadata().is_ok()
                };
                let (mut id, mut name) = (base.to_string(), base_name.clone());
                let mut n = 1u32;
                while taken(&id, &format!("backings/{id}.flac")) {
                    n += 1;
                    id = format!("{base}-{n}");
                    name = format!("{base_name} {n}");
                    if n > 999 {
                        return Err("no free backing name".into());
                    }
                }
                meta.backings.push(track_meta::BackingVariant {
                    id: id.clone(),
                    name,
                    file: format!("backings/{id}.flac"),
                    created: now.clone(),
                    modified: now.clone(),
                    sample_rate: save.sample_rate,
                    bits: save.bits,
                    mix: save.mix.clone(),
                    loudness: save.loudness.clone(),
                });
                (meta.backings.len() - 1, format!("backings/{id}.flac"))
            }
        };
        {
            let b = &mut meta.backings[index];
            b.modified = now.clone();
            b.sample_rate = save.sample_rate;
            b.bits = save.bits;
            b.mix = save.mix.clone();
            b.loudness = save.loudness.clone();
        }
        meta.modified = now;
        track_meta::validate_for_read(&meta)?;

        if !backings_dir.exists() {
            fs::create_dir(&backings_dir)
                .map_err(|e| io_err("cannot create the backings folder", e))?;
        }
        let dest = dir.join(&rel_file);
        let mut warnings = Vec::new();

        // replace: old file to the trash first, then link (no clobber)
        let mut trashed: Option<PathBuf> = None;
        if existing.is_some() && dest.symlink_metadata().is_ok() {
            let mut trash = fsutil::FileTrash::new(&self.root, &stamp_now(), save.id, "backing");
            let moved = trash.move_in(&dest).map_err(|e| {
                io_err(
                    &format!("could not move \"{rel_file}\" to the trash (nothing was changed)"),
                    e,
                )
            })?;
            trashed = Some(moved);
        }
        let restore = |trashed: &Option<PathBuf>| {
            if let Some(t) = trashed {
                if dest.symlink_metadata().is_err() {
                    let _ = fs::rename(t, &dest);
                }
            }
        };
        if let Err(e) = link_no_clobber(save.part, &dest) {
            restore(&trashed);
            return Err(io_err(&format!("cannot put \"{rel_file}\" in place"), e));
        }
        if let Err(e) = fsutil::write_atomic(
            &dir.join(TRACK_FILE),
            track_meta::to_json_pretty(&meta).as_bytes(),
        ) {
            // the linked file is ours (just created); undo
            let _ = fs::remove_file(&dest);
            restore(&trashed);
            return Err(io_err("cannot write track.json (nothing was changed)", e));
        }
        if let Err(e) = fs::remove_file(save.part) {
            warnings.push(format!(
                "could not remove the temporary file {}: {e}",
                save.part.display()
            ));
        }
        for w in &warnings {
            eprintln!("calliope: repository warning: {w}");
        }
        let track = self.load_record(save.id)?;
        Ok(SaveResult {
            track,
            warnings,
            updated: Vec::new(),
            failed: Vec::new(),
        })
    }

    /// Checks 1-3 of the normalize commits: the track loads, the variant still has `file`, and
    /// the file is still the one that was read. Returns the track folder and its metadata.
    fn check_backing_file(
        &self,
        id: &str,
        variant: &str,
        file: &str,
        before: fsutil::FileStamp,
    ) -> Result<(PathBuf, TrackMeta, usize), String> {
        let (dir, loaded) = self.load(id)?;
        let meta = loaded.meta;
        let index = meta
            .backings
            .iter()
            .position(|b| b.id == variant && b.file == file)
            .ok_or_else(|| VARIANT_CONFLICT.to_string())?;
        match fsutil::FileStamp::of(&dir.join(file)) {
            Ok(now) if now == before => Ok((dir, meta, index)),
            _ => Err(FILE_CONFLICT.into()),
        }
    }

    /// Replaces the audio of an existing backing variant with `r.part` (plan 2.7): the old file
    /// goes to the trash as a hard link and the part is renamed over the name, so the name
    /// always holds a whole file. The part file is left for the caller to remove on failure.
    pub fn replace_backing_audio(&self, r: BackingReplace) -> Result<SaveResult, String> {
        let (dir, mut meta, index) = self.check_backing_file(r.id, r.variant, r.file, r.before)?;
        let part_ok = fs::symlink_metadata(r.part)
            .map(|m| m.is_file())
            .unwrap_or(false);
        if !part_ok || r.part.parent() != Some(dir.as_path()) {
            return Err("the rendered backing file is missing".into());
        }
        let dest = dir.join(r.file);
        let mut trash = fsutil::FileTrash::new(&self.root, &stamp_now(), r.id, "backing");
        let trashed = trash.link_in(&dest).map_err(|e| {
            io_err(
                "could not keep the old file in the trash (nothing was changed)",
                e,
            )
        })?;
        if let Err(e) = fs::rename(r.part, &dest) {
            let _ = fs::remove_file(&trashed);
            trash.remove_if_empty();
            return Err(io_err(
                "cannot put the normalized file in place (nothing was changed)",
                e,
            ));
        }
        if let Some(p) = dest.parent() {
            fsutil::sync_dir(p);
        }
        let now = track_meta::now_rfc3339();
        {
            let b = &mut meta.backings[index];
            b.loudness = Some(r.loudness);
            b.modified = now.clone();
        }
        meta.modified = now;
        let written = track_meta::validate_for_read(&meta).and_then(|()| {
            fsutil::write_atomic(
                &dir.join(TRACK_FILE),
                track_meta::to_json_pretty(&meta).as_bytes(),
            )
            .map_err(|e| io_err("cannot write track.json (nothing was changed)", e))
        });
        if let Err(e) = written {
            // put the old inode back under the name (atomic), then drop the empty trash folder
            let _ = fs::rename(&trashed, &dest);
            fsutil::sync_dir(&dir);
            trash.remove_if_empty();
            return Err(e);
        }
        let track = self.load_record(r.id)?;
        Ok(SaveResult {
            track,
            warnings: Vec::new(),
            updated: Vec::new(),
            failed: Vec::new(),
        })
    }

    /// Stores a loudness record on a variant whose audio did not change (`modified` stays).
    pub fn record_backing_loudness(
        &self,
        id: &str,
        variant: &str,
        file: &str,
        before: fsutil::FileStamp,
        rec: LoudnessRecord,
    ) -> Result<TrackRecord, String> {
        let (dir, mut meta, index) = self.check_backing_file(id, variant, file, before)?;
        meta.backings[index].loudness = Some(rec);
        track_meta::validate_for_read(&meta)?;
        fsutil::write_atomic(
            &dir.join(TRACK_FILE),
            track_meta::to_json_pretty(&meta).as_bytes(),
        )
        .map_err(|e| io_err("cannot write track.json (nothing was changed)", e))?;
        self.load_record(id)
    }

    /// Moves the whole track folder to `trash/`.
    pub fn delete_track(&self, id: &str, revision: &str) -> Result<(), String> {
        let (dir, loaded) = self.load(id)?;
        if loaded.revision != revision {
            return Err("conflict: track.json changed on disk since it was loaded".into());
        }
        let dest = fsutil::move_track_to_trash(&self.root, &dir, &stamp_now(), id)
            .map_err(|e| io_err("cannot move the track to the trash", e))?;
        eprintln!(
            "calliope: track deleted id={id} trash={}",
            trash_name(&dest)
        );
        Ok(())
    }

    /// Phase 1 of a batch change: checks every patch and applies it to a copy. Writes nothing.
    /// The whole batch is refused on the first problem.
    pub fn prepare_patches(&self, patches: &[TrackPatch]) -> Result<PreparedPatches, String> {
        if patches.len() > MAX_BATCH {
            return Err("too many tracks in one change".into());
        }
        let mut items: Vec<PreparedItem> = Vec::with_capacity(patches.len());
        for p in patches {
            if items.iter().any(|i| i.id == p.id) {
                return Err(format!("track \"{}\" is listed twice", p.id));
            }
            let (dir, loaded) = self.load(&p.id)?;
            if loaded.revision != p.revision {
                return Err(conflict_text(&loaded.meta.title));
            }
            let mut meta = loaded.meta.clone();
            track_meta::apply_patch(
                &mut meta,
                p.band.as_deref(),
                p.album.as_deref(),
                p.position,
                p.album_position,
            )
            .map_err(|e| format!("\"{}\": {e}", loaded.meta.title))?;
            let changed = meta != loaded.meta;
            items.push(PreparedItem {
                id: p.id.clone(),
                dir,
                meta,
                changed,
            });
        }
        Ok(PreparedPatches { items })
    }

    /// Phase 2: writes the changed tracks (`modified` = now). A write error becomes a failure and
    /// the others go on. Returns the re-read record of every track that is on disk as intended.
    pub fn commit_patches(&self, prepared: PreparedPatches) -> UpdateResult {
        let now = track_meta::now_rfc3339();
        let mut out = UpdateResult::default();
        let (mut written, mut unchanged) = (0usize, 0usize);
        for mut item in prepared.items {
            if item.changed {
                item.meta.modified = now.clone();
                let json = track_meta::to_json_pretty(&item.meta);
                if let Err(e) = fsutil::write_atomic(&item.dir.join(TRACK_FILE), json.as_bytes()) {
                    let message = io_err("cannot write track.json", e);
                    eprintln!(
                        "calliope: track update failed id={} message={message}",
                        item.id
                    );
                    out.failed.push(BatchFailure {
                        id: item.id,
                        title: item.meta.title,
                        message,
                    });
                    continue;
                }
                written += 1;
            } else {
                unchanged += 1;
            }
            match self.load_record(&item.id) {
                Ok(r) => out.tracks.push(r),
                Err(message) => {
                    eprintln!(
                        "calliope: track update failed id={} message={message}",
                        item.id
                    );
                    out.failed.push(BatchFailure {
                        id: item.id,
                        title: item.meta.title,
                        message,
                    });
                }
            }
        }
        eprintln!(
            "calliope: tracks updated written={written} unchanged={unchanged} failed={}",
            out.failed.len()
        );
        out
    }

    /// Both phases of a batch change.
    pub fn update_tracks(&self, patches: &[TrackPatch]) -> Result<UpdateResult, String> {
        Ok(self.commit_patches(self.prepare_patches(patches)?))
    }

    /// Moves every listed track to the trash, whatever happens to the others.
    pub fn delete_tracks(&self, items: &[TrackRef]) -> DeleteResult {
        let mut out = DeleteResult::default();
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for it in items {
            if !seen.insert(it.id.as_str()) {
                continue; // listed twice: handled once
            }
            let mut title = String::new();
            let result = (|| {
                let (dir, loaded) = self.load(&it.id)?;
                title = loaded.meta.title.clone();
                if loaded.revision != it.revision {
                    return Err(conflict_text(&title));
                }
                fsutil::move_track_to_trash(&self.root, &dir, &stamp_now(), &it.id)
                    .map_err(|e| io_err("cannot move the track to the trash", e))
            })();
            match result {
                Ok(dest) => {
                    eprintln!(
                        "calliope: track deleted id={} trash={}",
                        it.id,
                        trash_name(&dest)
                    );
                    out.deleted.push(it.id.clone());
                }
                Err(message) => {
                    eprintln!(
                        "calliope: track delete failed id={} message={message}",
                        it.id
                    );
                    out.failed.push(BatchFailure {
                        id: it.id.clone(),
                        title,
                        message,
                    });
                }
            }
        }
        eprintln!(
            "calliope: tracks deleted deleted={} failed={}",
            out.deleted.len(),
            out.failed.len()
        );
        out
    }

    /// Copies the track into a new `"Band - Album - Title"` folder under `dest_parent`.
    pub fn export_track(&self, id: &str, dest_parent: &Path) -> Result<PathBuf, String> {
        let (dir, loaded) = self.load(id)?;
        let m = loaded.meta;
        if !dest_parent.is_dir() {
            return Err(format!("{} is not a folder", dest_parent.display()));
        }
        if inside_root(&self.root, dest_parent) {
            return Err("cannot export into the repository folder".into());
        }
        let mut names = vec![TRACK_FILE.to_string()];
        names.extend(track_files(&m));
        for optional in [PLAYER_FILE, TABLATURE_FILE] {
            if dir.join(optional).is_file() {
                names.push(optional.to_string());
            }
        }
        let missing: Vec<&String> = names.iter().filter(|n| !dir.join(n).is_file()).collect();
        if !missing.is_empty() {
            return Err(format!(
                "cannot export: missing file(s) {}",
                missing
                    .iter()
                    .map(|n| format!("\"{n}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let parts: Vec<String> = [&m.band, &m.album, &m.title]
            .iter()
            .map(|s| sanitize_component(s))
            .filter(|s| !s.is_empty())
            .collect();
        let mut folder = cut_bytes(&parts.join(" - "), MAX_FOLDER_BYTES)
            .trim()
            .to_string();
        if folder.is_empty() {
            folder = id.to_string();
        }
        let dest = fsutil::create_unique_dir(dest_parent, &folder)
            .map_err(|e| io_err("cannot create the export folder", e))?;
        let mut created: Vec<PathBuf> = Vec::new();
        let mut made_dirs: Vec<PathBuf> = Vec::new();
        for n in &names {
            let target = dest.join(n);
            let sub = ["stems", "backings"]
                .into_iter()
                .find(|d| n.starts_with(&format!("{d}/")));
            let r = match sub {
                Some(d) if !made_dirs.contains(&dest.join(d)) => {
                    fs::create_dir(dest.join(d)).map(|()| made_dirs.push(dest.join(d)))
                }
                _ => Ok(()),
            }
            .and_then(|()| fsutil::copy_no_clobber(&dir.join(n), &target));
            if let Err(e) = r {
                for f in created {
                    let _ = fs::remove_file(f);
                }
                for d in &made_dirs {
                    let _ = fs::remove_dir(d);
                }
                let _ = fs::remove_dir(&dest);
                return Err(io_err(&format!("cannot export \"{n}\""), e));
            }
            created.push(target);
        }
        Ok(dest)
    }

    /// Copies one tablature to `dest` (the caller's save dialog confirmed an overwrite).
    pub fn export_tablature(&self, id: &str, name: &str, dest: &Path) -> Result<(), String> {
        let (dir, loaded) = self.load(id)?;
        if !loaded.meta.tablatures.iter().any(|t| t == name) {
            return Err(format!("unknown tablature \"{name}\""));
        }
        let src = dir.join(name);
        if !src.is_file() {
            return Err(format!("tablature \"{name}\" is missing on disk"));
        }
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if inside_root(&self.root, parent) {
            return Err("cannot export into the repository folder".into());
        }
        if dest.is_dir() {
            return Err(format!("{} is a folder", dest.display()));
        }
        fsutil::copy_replace(&src, dest).map_err(|e| io_err("cannot export the tablature", e))
    }
}

fn conflict_text(title: &str) -> String {
    format!("conflict: \"{title}\" changed on disk since it was loaded")
}

fn trash_name(dest: &Path) -> String {
    dest.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Makes one part of an export folder name safe on every platform.
pub(crate) fn sanitize_component(s: &str) -> String {
    let replaced: String = s
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let t = cut_bytes(replaced.trim().trim_start_matches('.'), MAX_PART_BYTES);
    t.trim().trim_end_matches('.').trim().to_string()
}

/// Per-part byte budget of an export folder name (three parts and two separators stay well
/// under the 255-byte file name limit, leaving room for a " (n)" suffix).
const MAX_PART_BYTES: usize = 75;
const MAX_FOLDER_BYTES: usize = 240;

/// The longest prefix of `s` of at most `max` bytes, cut on a UTF-8 character boundary.
pub(crate) fn cut_bytes(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = max;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

// ---- staged track creation (stem import, plan section 2.5) ----

/// Marker inside `tracks/.staging-<id>`: "this folder is Calliope's own".
pub const STAGING_MARKER: &str = ".calliope-staging";
const STAGING_PREFIX: &str = ".staging-";
/// File name the kept original mix gets inside the track.
pub const ORIGINAL_NAME: &str = "original.flac";

/// A real folder (never a symlink), judged without following links.
fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

fn is_real_file(p: &Path) -> bool {
    fs::symlink_metadata(p)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

/// A new track being assembled in `tracks/.staging-<id>/`. It becomes visible in `tracks/`
/// only through the single rename in [`Staging::commit`]; until then scans skip it (dot name).
#[derive(Debug)]
#[allow(dead_code)] // used by the import job (a later task) and the tests
pub struct Staging {
    tracks: PathBuf,
    id: String,
    dir: PathBuf,
    /// Where `original.flac` came from, so that `abandon` can put it back.
    adopted_from: Option<PathBuf>,
}

#[allow(dead_code)] // used by the import job (a later task) and the tests
impl Repository {
    /// Creates `tracks/.staging-<id>/` (with the marker and an empty `stems/`). Fails if the id
    /// is invalid, `tracks/<id>` exists, or the staging folder already exists (never reused).
    /// The caller holds the `RepoState` mutex.
    pub fn begin_staged_track(&self, id: &str) -> Result<Staging, String> {
        valid_id(id)?;
        let tracks = self.tracks_dir();
        if tracks.symlink_metadata().is_ok() && !is_real_dir(&tracks) {
            return Err("the tracks folder is not a real folder".into());
        }
        fs::create_dir_all(&tracks).map_err(|e| io_err("cannot create tracks folder", e))?;
        if tracks.join(id).symlink_metadata().is_ok() {
            return Err(format!("track \"{id}\" already exists"));
        }
        let dir = tracks.join(format!("{STAGING_PREFIX}{id}"));
        fs::create_dir(&dir).map_err(|e| io_err("cannot create the staging folder", e))?;
        // from here on the folder is ours
        let r = fsutil::write_atomic(&dir.join(STAGING_MARKER), b"Calliope staging folder\n")
            .and_then(|()| fs::create_dir(dir.join("stems")));
        if let Err(e) = r {
            let _ = fs::remove_file(dir.join(STAGING_MARKER));
            let _ = fs::remove_dir(dir.join("stems"));
            let _ = fs::remove_dir(&dir);
            return Err(io_err("cannot prepare the staging folder", e));
        }
        Ok(Staging {
            tracks,
            id: id.to_string(),
            dir,
            adopted_from: None,
        })
    }

    /// Removes leftover `tracks/.staging-*` folders, except the one for `keep_id`. Only real
    /// folders that contain the marker are removed; anything else stays. Returns how many.
    pub fn clean_stale_staging(&self, keep_id: Option<&str>) -> usize {
        let tracks = self.tracks_dir();
        let Ok(rd) = fs::read_dir(&tracks) else {
            return 0;
        };
        let mut removed = 0;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_prefix(STAGING_PREFIX) else {
                continue;
            };
            if !track_meta::is_valid_id(id) || keep_id == Some(id) {
                continue;
            }
            if remove_staging_dir(&tracks.join(&name)) {
                removed += 1;
            }
        }
        removed
    }
}

/// Removes `dir` if it is a real folder holding the staging marker. True if removed.
fn remove_staging_dir(dir: &Path) -> bool {
    if !is_real_dir(dir) || !is_real_file(&dir.join(STAGING_MARKER)) {
        return false;
    }
    // remove_dir_all does not follow symlinks it meets inside
    fs::remove_dir_all(dir).is_ok()
}

#[allow(dead_code)] // used by the import job (a later task) and the tests
impl Staging {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn stem_file(&self, name: &str, suffix: &str) -> Result<PathBuf, String> {
        if !track_meta::is_valid_stem_name(name) {
            return Err(format!("invalid stem name \"{name}\""));
        }
        Ok(self.dir.join("stems").join(format!("{name}.flac{suffix}")))
    }

    /// `stems/<name>.flac.part`: where a stem is downloaded to (the name is validated).
    pub fn stem_part_path(&self, name: &str) -> Result<PathBuf, String> {
        self.stem_file(name, ".part")
    }

    /// Deletes `stems/<name>.flac.part` (a stem that is not kept). Only a real file is removed:
    /// a symlink, a folder or a missing file is an error and nothing is touched.
    pub fn discard_stem_part(&self, name: &str) -> Result<(), String> {
        let part = self.stem_file(name, ".part")?;
        if !is_real_file(&part) {
            return Err(format!("stem \"{name}\" has no part file to discard"));
        }
        fs::remove_file(&part).map_err(|e| io_err(&format!("cannot discard stem \"{name}\""), e))
    }

    /// Renames `stems/<name>.flac.part` to `stems/<name>.flac` (never replacing a file).
    pub fn finish_stem(&self, name: &str) -> Result<PathBuf, String> {
        let part = self.stem_file(name, ".part")?;
        let done = self.stem_file(name, "")?;
        if done.symlink_metadata().is_ok() {
            return Err(format!("stem \"{name}\" already exists"));
        }
        fs::rename(&part, &done)
            .map_err(|e| io_err(&format!("cannot finish stem \"{name}\""), e))?;
        Ok(done)
    }

    /// Moves the job's `audio.flac` into the staging folder as `original.flac` (a rename on
    /// the same file system; nothing is copied or left behind). `abandon` moves it back.
    pub fn adopt_original(&mut self, src: &Path) -> Result<(), String> {
        if self.adopted_from.is_some() {
            return Err("the original was already adopted".into());
        }
        if !is_real_file(src) {
            return Err(format!("{} is not a file", src.display()));
        }
        let dest = self.dir.join(ORIGINAL_NAME);
        if dest.symlink_metadata().is_ok() {
            return Err("original.flac already exists in the staging folder".into());
        }
        fs::rename(src, &dest).map_err(|e| io_err("cannot move the original into the track", e))?;
        self.adopted_from = Some(src.to_path_buf());
        Ok(())
    }

    /// Finishes the track: validates `meta` strictly (its id must be this one), checks that
    /// every listed file is there, writes `track.json` atomically, removes the marker and
    /// renames the folder to `tracks/<id>` (refused if that exists). On any error the staging
    /// folder stays (marker restored) so the caller can `abandon` it. The caller holds the
    /// `RepoState` mutex.
    pub fn commit(&self, meta: &TrackMeta) -> Result<TrackRecord, String> {
        if meta.id != self.id {
            return Err("track.json id does not match the staging folder".into());
        }
        track_meta::validate_for_write(meta)?;
        for name in track_files(meta) {
            if !is_real_file(&self.dir.join(&name)) {
                return Err(format!("{name} is missing from the new track"));
            }
        }
        let final_dir = self.tracks.join(&self.id);
        if final_dir.symlink_metadata().is_ok() {
            return Err(format!("track \"{}\" already exists", self.id));
        }
        fsutil::write_atomic(
            &self.dir.join(TRACK_FILE),
            track_meta::to_json_pretty(meta).as_bytes(),
        )
        .map_err(|e| io_err("cannot write track.json", e))?;
        let marker = self.dir.join(STAGING_MARKER);
        fs::remove_file(&marker).map_err(|e| io_err("cannot finish the staging folder", e))?;
        if let Err(e) = fs::rename(&self.dir, &final_dir) {
            let _ = fsutil::write_atomic(&marker, b"Calliope staging folder\n");
            let _ = fs::remove_file(self.dir.join(TRACK_FILE));
            return Err(io_err("cannot create the track folder", e));
        }
        let repo = Repository {
            root: self
                .tracks
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        };
        repo.load_record(&self.id)
    }

    /// Throws the staging folder away. An adopted original is moved back first; if that fails
    /// (or its place was taken) nothing is removed and an error says where the file is.
    pub fn abandon(self) -> Result<(), String> {
        if !is_real_dir(&self.dir) || !is_real_file(&self.dir.join(STAGING_MARKER)) {
            return Err("the staging folder is not Calliope's own; left alone".into());
        }
        if let Some(src) = &self.adopted_from {
            let held = self.dir.join(ORIGINAL_NAME);
            if is_real_file(&held) {
                if src.symlink_metadata().is_ok() {
                    return Err(format!(
                        "cannot move the original back: {} exists; it stays in {}",
                        src.display(),
                        self.dir.display()
                    ));
                }
                fs::rename(&held, src).map_err(|e| {
                    io_err(
                        &format!(
                            "cannot move the original back; it stays in {}",
                            self.dir.display()
                        ),
                        e,
                    )
                })?;
            }
        }
        if remove_staging_dir(&self.dir) {
            Ok(())
        } else {
            Err("cannot remove the staging folder".into())
        }
    }
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
