//! The tablature view's choices for one track, stored as `tablature.json` next to `track.json`
//! (gui-tablatures plan 2.6). Pure logic and file IO, no Tauri. Reading is lenient (bad parts are
//! dropped, unknown fields are kept, also inside a tab's entry) and a newer schema is read-only.
//! Writing never creates the track folder. A tab's entry also holds its `sync` (gui-tablature-sync
//! plan 2.12, `tab_sync_store.rs`), carried through as it is unless it is set or the tab changed.

use crate::fsutil;
use crate::tab_sync_store::{self, StoredSync, SyncEntry};
use serde_json::{Map, Value};
use std::io::Read;
use std::path::Path;

pub(crate) const TABLATURE_FILE: &str = "tablature.json";
pub(crate) const SCHEMA: u32 = 1;
pub(crate) const MIN_ZOOM: u32 = 50;
pub(crate) const MAX_ZOOM: u32 = 200;
pub(crate) const DEFAULT_ZOOM: u32 = 100;
/// A larger file is neither read nor overwritten.
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
const SYNC_KEY: &str = "sync";

pub(crate) const NOTE_UNREADABLE: &str =
    "Tablature choices in tablature.json could not be read; they will be replaced when you change something";
pub(crate) const NOTE_TOO_LARGE: &str =
    "tablature.json is too large to be read; the tablature choices will not be saved";
pub(crate) const NOTE_NEWER: &str =
    "tablature.json was written by a newer version; the tablature choices will not be saved";

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TabState {
    pub active: Option<String>,
    pub zoom: u32,
    /// File name to its entry, always a JSON object.
    tabs: Map<String, Value>,
    /// Unknown top-level keys.
    extra: Map<String, Value>,
    /// A newer schema or a file that is too large was read: the state is never written.
    pub read_only: bool,
}

impl Default for TabState {
    fn default() -> Self {
        TabState {
            active: None,
            zoom: DEFAULT_ZOOM,
            tabs: Map::new(),
            extra: Map::new(),
            read_only: false,
        }
    }
}

fn lane_of(entry: &Value) -> Option<u32> {
    entry
        .get("lane")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

impl TabState {
    pub fn lane(&self, name: &str) -> Option<u32> {
        self.tabs.get(name).and_then(lane_of)
    }

    /// Sets the lane of a tab, keeping the other keys of its entry.
    pub fn set_lane(&mut self, name: &str, lane: u32) {
        let entry = self
            .tabs
            .entry(name)
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(o) = entry {
            o.insert("lane".into(), lane.into());
        }
    }

    /// The stored sync of a tab. Whether it still counts is `tab_sync_store::status`.
    #[allow(dead_code)] // used by the sync job (gui-tablature-sync task 8) and the tests
    pub fn sync(&self, name: &str) -> SyncEntry {
        self.tabs
            .get(name)
            .and_then(|e| e.get(SYNC_KEY))
            .map_or(SyncEntry::None, tab_sync_store::parse)
    }

    /// Stores or removes the sync of a tab, keeping the other keys of its entry. Refuses a sync
    /// that breaks a rule, and to touch one of a newer version.
    #[allow(dead_code)] // as above
    pub fn set_sync(&mut self, name: &str, sync: Option<&StoredSync>) -> Result<(), String> {
        if self.sync(name) == SyncEntry::Newer {
            return Err(tab_sync_store::NOTE_NEWER_SYNC.into());
        }
        let Some(sync) = sync else {
            if let Some(Value::Object(o)) = self.tabs.get_mut(name) {
                o.remove(SYNC_KEY);
            }
            return Ok(());
        };
        sync.check()?;
        let value = serde_json::to_value(sync).map_err(|e| e.to_string())?;
        let entry = self
            .tabs
            .entry(name)
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(o) = entry {
            o.insert(SYNC_KEY.into(), value);
        }
        Ok(())
    }

    /// Drops what names a file that the track no longer lists.
    pub fn retain_listed(&mut self, listed: &[String]) {
        let has = |n: &str| listed.iter().any(|l| l == n);
        self.tabs.retain(|name, _| has(name));
        self.active = self.active.take().filter(|a| has(a));
    }
}

fn from_object(o: &Map<String, Value>) -> TabState {
    let mut st = TabState {
        active: o.get("active").and_then(Value::as_str).map(str::to_string),
        zoom: o
            .get("zoom")
            .and_then(Value::as_u64)
            .and_then(|z| u32::try_from(z).ok())
            .filter(|z| (MIN_ZOOM..=MAX_ZOOM).contains(z))
            .unwrap_or(DEFAULT_ZOOM),
        ..TabState::default()
    };
    if let Some(tabs) = o.get("tabs").and_then(Value::as_object) {
        for (name, entry) in tabs {
            if !entry.is_object() {
                continue;
            }
            let mut entry = entry.clone();
            if lane_of(&entry).is_none() {
                if let Value::Object(e) = &mut entry {
                    e.remove("lane");
                }
            }
            st.tabs.insert(name.clone(), entry);
        }
    }
    st.extra = o.clone();
    for k in ["schema_version", "active", "zoom", "tabs"] {
        st.extra.remove(k);
    }
    st
}

/// Reads `<dir>/tablature.json`. Returns the state and an optional note for the user. A missing
/// file gives defaults and no note.
pub(crate) fn load(dir: &Path) -> (TabState, Option<String>) {
    let unreadable = || (TabState::default(), Some(NOTE_UNREADABLE.to_string()));
    let read_only = |note: &str| {
        let st = TabState {
            read_only: true,
            ..TabState::default()
        };
        (st, Some(note.to_string()))
    };
    let mut bytes = Vec::new();
    match std::fs::File::open(dir.join(TABLATURE_FILE))
        .and_then(|f| f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
    {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (TabState::default(), None),
        Err(_) => return unreadable(),
    }
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return read_only(NOTE_TOO_LARGE);
    }
    let Ok(Value::Object(o)) = serde_json::from_slice::<Value>(&bytes) else {
        return unreadable();
    };
    match o.get("schema_version").and_then(Value::as_u64) {
        Some(n) if n > u64::from(SCHEMA) => read_only(NOTE_NEWER),
        Some(_) => (from_object(&o), None),
        None => unreadable(),
    }
}

/// Writes `<dir>/tablature.json` atomically. Refuses a read-only state and never creates `dir`.
/// A sync whose tab has other bytes now is left out (each synced tab is read for this).
pub(crate) fn save(dir: &Path, state: &TabState) -> Result<(), String> {
    if state.read_only {
        return Err("tablature.json was written by a newer version and is not overwritten".into());
    }
    if !dir.is_dir() {
        return Err(format!("the track folder {} does not exist", dir.display()));
    }
    let mut o = state.extra.clone();
    o.insert("schema_version".into(), SCHEMA.into());
    if let Some(a) = &state.active {
        o.insert("active".into(), a.clone().into());
    }
    o.insert("zoom".into(), state.zoom.into());
    let mut tabs = state.tabs.clone();
    for (name, entry) in &mut tabs {
        let stale = matches!(
            entry.get(SYNC_KEY).map(tab_sync_store::parse),
            Some(SyncEntry::Stored(s)) if tab_sync_store::tab_differs(dir, name, &s)
        );
        if let (true, Value::Object(e)) = (stale, entry) {
            e.remove(SYNC_KEY);
        }
    }
    o.insert("tabs".into(), Value::Object(tabs));
    let mut text = serde_json::to_string_pretty(&Value::Object(o)).map_err(|e| e.to_string())?;
    text.push('\n');
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{TABLATURE_FILE} would be too large"));
    }
    fsutil::write_atomic(&dir.join(TABLATURE_FILE), text.as_bytes())
        .map_err(|e| format!("cannot write {TABLATURE_FILE}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn dir_with(text: &str) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(TABLATURE_FILE), text).unwrap();
        d
    }

    fn written(d: &Path) -> Value {
        serde_json::from_slice(&fs::read(d.join(TABLATURE_FILE)).unwrap()).unwrap()
    }

    #[test]
    fn no_file_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), (TabState::default(), None));
        assert_eq!(TabState::default().zoom, 100);
    }

    #[test]
    fn round_trip() {
        let d = tempfile::tempdir().unwrap();
        let mut st = TabState {
            active: Some("a.gp5".into()),
            zoom: 90,
            ..TabState::default()
        };
        st.set_lane("a.gp5", 2);
        save(d.path(), &st).unwrap();
        assert_eq!(load(d.path()), (st, None));
        assert_eq!(
            written(d.path()),
            json!({"schema_version": 1, "active": "a.gp5", "zoom": 90, "tabs": {"a.gp5": {"lane": 2}}})
        );
    }

    #[test]
    fn broken_files_give_defaults_and_a_note() {
        for text in ["", "{", "[1]", "null", "{}", r#"{"schema_version":"1"}"#] {
            let d = dir_with(text);
            let (st, note) = load(d.path());
            assert_eq!(st, TabState::default(), "{text}");
            assert_eq!(note.as_deref(), Some(NOTE_UNREADABLE), "{text}");
        }
    }

    #[test]
    fn wrong_types_are_dropped() {
        let d = dir_with(
            r#"{"schema_version":1,"active":5,"zoom":"90","tabs":{"a.gp5":{"lane":-1},"b.gp5":7,"c.gp5":{"lane":"2"},"d.gp5":{"lane":4294967296},"e.gp5":{"lane":3}}}"#,
        );
        let (st, note) = load(d.path());
        assert_eq!(note, None);
        assert_eq!((st.active.as_deref(), st.zoom), (None, 100));
        for name in ["a.gp5", "b.gp5", "c.gp5", "d.gp5"] {
            assert_eq!(st.lane(name), None, "{name}");
        }
        assert_eq!(st.lane("e.gp5"), Some(3));
        let d = dir_with(r#"{"schema_version":1,"tabs":[]}"#);
        assert_eq!(load(d.path()).0, TabState::default());
    }

    #[test]
    fn zoom_limits() {
        for (zoom, want) in [(49, 100), (50, 50), (200, 200), (201, 100)] {
            let d = dir_with(&format!(r#"{{"schema_version":1,"zoom":{zoom}}}"#));
            assert_eq!(load(d.path()).0.zoom, want, "{zoom}");
        }
    }

    #[test]
    fn unknown_keys_are_kept_at_both_levels() {
        let d = dir_with(
            r#"{"schema_version":1,"later":[1],"tabs":{"a.gp5":{"lane":1,"points":{"x":2}}}}"#,
        );
        let mut st = load(d.path()).0;
        st.set_lane("a.gp5", 3);
        st.zoom = 120;
        save(d.path(), &st).unwrap();
        assert_eq!(
            written(d.path()),
            json!({"schema_version": 1, "later": [1], "zoom": 120,
                   "tabs": {"a.gp5": {"lane": 3, "points": {"x": 2}}}})
        );
    }

    #[test]
    fn newer_schema_is_not_overwritten() {
        let text = r#"{"schema_version":2,"zoom":60}"#;
        let d = dir_with(text);
        let (st, note) = load(d.path());
        assert!(st.read_only);
        assert_eq!(st.zoom, 100);
        assert_eq!(note.as_deref(), Some(NOTE_NEWER));
        assert!(save(d.path(), &st).is_err());
        assert_eq!(
            fs::read_to_string(d.path().join(TABLATURE_FILE)).unwrap(),
            text
        );
    }

    #[test]
    fn entries_of_unlisted_files_are_dropped() {
        let mut st = TabState {
            active: Some("gone.gp5".into()),
            ..TabState::default()
        };
        st.set_lane("gone.gp5", 1);
        st.set_lane("a.gp5", 2);
        st.retain_listed(&["a.gp5".to_string()]);
        assert_eq!(st.active, None);
        assert_eq!(st.lane("gone.gp5"), None);
        assert_eq!(st.lane("a.gp5"), Some(2));
    }

    #[test]
    fn a_too_large_file_is_not_overwritten() {
        let text = format!(
            r#"{{"schema_version":1,"later":"{}"}}"#,
            "x".repeat(MAX_FILE_BYTES as usize)
        );
        let d = dir_with(&text);
        let (st, note) = load(d.path());
        assert!(st.read_only);
        assert_eq!(note.as_deref(), Some(NOTE_TOO_LARGE));
        assert!(save(d.path(), &st).is_err());
    }

    #[test]
    fn save_does_not_create_the_folder() {
        let d = tempfile::tempdir().unwrap();
        let gone = d.path().join("gone");
        assert!(save(&gone, &TabState::default()).is_err());
        assert!(!gone.exists());
    }
}
