//! Tablature commands (gui-tablatures plan 2.5, 2.6): the bytes of a listed tab, the view state of
//! a track and adding a tab from the Player. The `do_*` functions hold the logic and take the
//! managed state, so tests can call them. A path never comes from the webview.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::ipc::{self, PickPurpose, RepoState};
use crate::picker::DialogKind;
use crate::repository::{Repository, TrackRecord};
use crate::tablature_state::{self, TabState, MAX_ZOOM, MIN_ZOOM};

/// The largest tab file that is read.
pub const MAX_TAB_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TabView {
    /// The stored file if the track still lists it, else the first listed one.
    pub active: Option<String>,
    pub zoom: u32,
    /// File name to the lane chosen for it.
    pub lanes: BTreeMap<String, u32>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LaneChange {
    pub name: String,
    pub lane: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TabChange {
    pub active: Option<String>,
    pub zoom: Option<u32>,
    pub lane: Option<LaneChange>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddedTab {
    pub root: String,
    pub track: TrackRecord,
    pub name: String,
}

fn check_listed(listed: &[String], name: &str) -> Result<(), String> {
    if listed.iter().any(|t| t == name) {
        Ok(())
    } else {
        Err(format!("unknown tablature \"{name}\""))
    }
}

fn view(state: &TabState, listed: &[String], note: Option<String>) -> TabView {
    TabView {
        active: state
            .active
            .as_ref()
            .filter(|a| listed.contains(a))
            .or_else(|| listed.first())
            .cloned(),
        zoom: state.zoom,
        lanes: listed
            .iter()
            .filter_map(|n| state.lane(n).map(|l| (n.clone(), l)))
            .collect(),
        note,
    }
}

pub fn do_read_tablature(st: &RepoState, id: &str, name: &str) -> Result<Vec<u8>, String> {
    let root = st.lock();
    let repo = Repository::new(root.clone());
    let record = repo.load_record(id)?;
    check_listed(&record.tablatures, name)?;
    let path = repo.tracks_dir().join(id).join(name);
    let missing = || {
        format!("{name} is missing from the track's folder. Update or remove it in the Library.")
    };
    let too_large = || format!("{name} is larger than 8 MB.");
    let cannot_read = |e| format!("cannot read {name}: {e}");
    let meta = fs::symlink_metadata(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            missing()
        } else {
            cannot_read(e)
        }
    })?;
    if !meta.is_file() {
        return Err(format!(
            "{name} is not a regular file. Update or remove it in the Library."
        ));
    }
    let mut bytes = Vec::new();
    // one byte more than allowed, so that a file that grows is refused too
    fs::File::open(&path)
        .and_then(|f| f.take(MAX_TAB_BYTES + 1).read_to_end(&mut bytes))
        .map_err(cannot_read)?;
    if bytes.len() as u64 > MAX_TAB_BYTES {
        return Err(too_large());
    }
    eprintln!(
        "calliope: tablature read id={id} name={name} bytes={}",
        bytes.len()
    );
    Ok(bytes)
}

pub fn do_get_tablature_view(st: &RepoState, id: &str) -> Result<TabView, String> {
    let root = st.lock();
    let repo = Repository::new(root.clone());
    let record = repo.load_record(id)?;
    let (state, note) = tablature_state::load(&repo.tracks_dir().join(id));
    Ok(view(&state, &record.tablatures, note))
}

/// Applies a change and writes `tablature.json`. With a file of a newer version nothing is
/// written; the answer still holds the change, with the note.
pub fn do_set_tablature_view(
    st: &RepoState,
    id: &str,
    change: TabChange,
) -> Result<TabView, String> {
    let root = st.lock();
    let repo = Repository::new(root.clone());
    let listed = repo.load_record(id)?.tablatures;
    let dir = repo.tracks_dir().join(id);
    let (mut state, note) = tablature_state::load(&dir);
    if let Some(name) = change.active {
        check_listed(&listed, &name)?;
        state.active = Some(name);
    }
    if let Some(zoom) = change.zoom {
        if !(MIN_ZOOM..=MAX_ZOOM).contains(&zoom) {
            return Err(format!("zoom must be {MIN_ZOOM} to {MAX_ZOOM}"));
        }
        state.zoom = zoom;
    }
    if let Some(c) = change.lane {
        check_listed(&listed, &c.name)?;
        state.set_lane(&c.name, c.lane);
    }
    state.retain_listed(&listed);
    if state.read_only {
        return Ok(view(&state, &listed, note));
    }
    tablature_state::save(&dir, &state)?;
    // an unreadable file has just been replaced: no note any more
    Ok(view(&state, &listed, None))
}

/// Asks for a file and copies it into the track. `None` = the dialog was cancelled.
pub fn do_add_tablature(
    st: &RepoState,
    id: &str,
    home: Option<PathBuf>,
) -> Result<Option<AddedTab>, String> {
    let Some(picked) = ipc::do_pick_tablature(st, PickPurpose::Add, home)? else {
        return Ok(None);
    };
    let src = st
        .registry
        .take(DialogKind::AddTablature, &picked.token)
        .ok_or("unknown or expired file pick")?;
    let root = st.lock();
    let track = Repository::new(root.clone()).add_tablature(id, &src)?;
    eprintln!("calliope: tablature added id={id} name={}", picked.name);
    Ok(Some(AddedTab {
        root: root.to_string_lossy().into_owned(),
        track,
        name: picked.name,
    }))
}

#[tauri::command]
pub async fn read_tablature(
    app: tauri::AppHandle,
    id: String,
    name: String,
) -> Result<tauri::ipc::Response, String> {
    ipc::blocking(move || do_read_tablature(&app.state::<RepoState>(), &id, &name))
        .await
        .map(tauri::ipc::Response::new)
}

#[tauri::command]
pub async fn get_tablature_view(app: tauri::AppHandle, id: String) -> Result<TabView, String> {
    ipc::blocking(move || do_get_tablature_view(&app.state::<RepoState>(), &id)).await
}

#[tauri::command]
pub async fn set_tablature_view(
    app: tauri::AppHandle,
    id: String,
    change: TabChange,
) -> Result<TabView, String> {
    ipc::blocking(move || do_set_tablature_view(&app.state::<RepoState>(), &id, change)).await
}

#[tauri::command]
pub async fn add_tablature(app: tauri::AppHandle, id: String) -> Result<Option<AddedTab>, String> {
    ipc::blocking(move || do_add_tablature(&app.state::<RepoState>(), &id, ipc::home(&app))).await
}
