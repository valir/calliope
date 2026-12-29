//! The tablature view's choices for one track, stored as `tablature.json` next to `track.json`
//! (gui-tablatures plan 2.6). Pure logic and file IO, no Tauri. Reading is lenient (bad parts are
//! dropped, unknown fields are kept, also inside a tab's entry) and a newer schema is read-only.
//! Writing never creates the track folder.

use crate::fsutil;
use serde_json::{Map, Value};
use std::path::Path;

pub(crate) const TABLATURE_FILE: &str = "tablature.json";
pub(crate) const SCHEMA: u32 = 1;
pub(crate) const MIN_ZOOM: u32 = 50;
pub(crate) const MAX_ZOOM: u32 = 200;
pub(crate) const DEFAULT_ZOOM: u32 = 100;

pub(crate) const NOTE_UNREADABLE: &str =
    "Tablature choices in tablature.json could not be read; they will be replaced when you change something";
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
    /// A newer schema was read: the state is never written.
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
    let bytes = match std::fs::read(dir.join(TABLATURE_FILE)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (TabState::default(), None),
        Err(_) => return unreadable(),
    };
    let Ok(Value::Object(o)) = serde_json::from_slice::<Value>(&bytes) else {
        return unreadable();
    };
    match o.get("schema_version").and_then(Value::as_u64) {
        Some(n) if n > u64::from(SCHEMA) => {
            let st = TabState {
                read_only: true,
                ..TabState::default()
            };
            (st, Some(NOTE_NEWER.to_string()))
        }
        Some(_) => (from_object(&o), None),
        None => unreadable(),
    }
}

/// Writes `<dir>/tablature.json` atomically. Refuses a read-only state and never creates `dir`.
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
    o.insert("tabs".into(), Value::Object(state.tabs.clone()));
    let mut text = serde_json::to_string_pretty(&Value::Object(o)).map_err(|e| e.to_string())?;
    text.push('\n');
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
    fn save_does_not_create_the_folder() {
        let d = tempfile::tempdir().unwrap();
        let gone = d.path().join("gone");
        assert!(save(&gone, &TabState::default()).is_err());
        assert!(!gone.exists());
    }
}
