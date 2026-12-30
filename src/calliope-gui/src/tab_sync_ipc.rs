//! Tab sync commands (gui-tablature-sync plan 2.13). The `do_*` functions hold the checks and take
//! the managed state, so tests can call them. Everything from the webview is untrusted: the events
//! go through `Tab::new`, the track id and the tab's name through the repository.

use std::path::PathBuf;

use calliope_tabsync::{PointError, Tab, TabEvents};
use serde::Serialize;
use tauri::Manager;

use crate::ipc::{self, RepoState};
use crate::repository::{Repository, TrackRecord};
use crate::tab_sync_job::{
    Action, Running, Sink, Sources, SyncEvent, TabSyncState, Task, NOT_SYNCED_MESSAGE,
};
use crate::tab_sync_store::{self, Status, SyncEntry, SyncView};
use crate::tablature_state::{self, TabState};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SyncState {
    /// The stored sync, when it still counts. Its bars must also be as many as the tab has.
    pub view: Option<SyncView>,
    /// Why a stored sync is not shown.
    pub note: Option<String>,
    /// The job that is running, for whatever track.
    pub running: Option<Running>,
}

/// A track with a listed tab.
struct Found {
    root: PathBuf,
    dir: PathBuf,
    record: TrackRecord,
}

/// The track of a listed tab and its tablature state with the note, read under the lock.
fn listed_tab(
    st: &RepoState,
    id: &str,
    name: &str,
) -> Result<(Found, TabState, Option<String>), String> {
    let root = st.lock();
    let repo = Repository::new(root.clone());
    let record = repo.load_record(id)?;
    if !record.tablatures.iter().any(|t| t == name) {
        return Err(format!("unknown tablature \"{name}\""));
    }
    let dir = repo.tracks_dir().join(id);
    let (state, note) = tablature_state::load(&dir);
    let found = Found {
        root: root.clone(),
        dir,
        record,
    };
    Ok((found, state, note))
}

pub fn do_get_tab_sync(
    st: &RepoState,
    sync: &TabSyncState,
    id: &str,
    name: &str,
) -> Result<SyncState, String> {
    let (found, state, _) = listed_tab(st, id, name)?;
    // Not under the lock: the check may read whole audio files.
    let (view, note) = match state.sync(name) {
        SyncEntry::None => (None, None),
        SyncEntry::Newer => (None, Some(tab_sync_store::NOTE_NEWER_SYNC)),
        SyncEntry::Stored(s) => match tab_sync_store::status(&found.dir, name, &s) {
            Status::Current => (Some(s.view), None),
            Status::TabChanged => (None, None),
            Status::RecordingChanged => (None, Some(tab_sync_store::NOTE_RECORDING_CHANGED)),
        },
    };
    Ok(SyncState {
        view,
        note: note.map(str::to_string),
        running: sync.running(),
    })
}

/// The checks before a job starts that need no file to be read through.
fn task(
    st: &RepoState,
    id: &str,
    name: &str,
    events: &TabEvents,
    action: Action,
) -> Result<Task, String> {
    let tab = Tab::new(events)?;
    let (found, state, note) = listed_tab(st, id, name)?;
    if let (true, Some(note)) = (state.read_only, note) {
        return Err(note);
    }
    let entry = state.sync(name);
    if entry == SyncEntry::Newer {
        return Err(tab_sync_store::NOTE_NEWER_SYNC.into());
    }
    if let Action::Point { bar, .. } = action {
        match entry {
            SyncEntry::Stored(s) if s.view.bars.len() == tab.bars().len() => {}
            _ => return Err(NOT_SYNCED_MESSAGE.into()),
        }
        if bar as usize >= tab.bars().len() {
            return Err(PointError::NoSuchBar.to_string());
        }
    }
    Ok(Task {
        sources: Sources::of(&found.record)?,
        root: found.root,
        dir: found.dir,
        id: id.to_string(),
        name: name.to_string(),
        tab,
        action,
    })
}

/// Starts matching the tab with the recording; the result comes over `sink`. `keep`: points set by
/// hand stay.
pub fn do_start_tab_sync(
    st: &RepoState,
    sync: &TabSyncState,
    id: &str,
    name: &str,
    events: &TabEvents,
    keep: bool,
    sink: Sink,
) -> Result<(), String> {
    sync.start(task(st, id, name, events, Action::Sync { keep })?, sink)
}

/// Sets the start of a played bar (from 0), or removes its point; runs as the same job.
#[allow(clippy::too_many_arguments)] // the command's arguments
pub fn do_set_tab_point(
    st: &RepoState,
    sync: &TabSyncState,
    id: &str,
    name: &str,
    events: &TabEvents,
    bar: u32,
    ms: Option<u32>,
    sink: Sink,
) -> Result<(), String> {
    sync.start(task(st, id, name, events, Action::Point { bar, ms })?, sink)
}

fn channel_sink(channel: tauri::ipc::Channel<SyncEvent>) -> Sink {
    std::sync::Arc::new(move |event| {
        // A webview that is gone needs no message.
        let _ = channel.send(event);
    })
}

#[tauri::command]
pub async fn get_tab_sync(
    app: tauri::AppHandle,
    id: String,
    name: String,
) -> Result<SyncState, String> {
    ipc::blocking(move || {
        do_get_tab_sync(
            &app.state::<RepoState>(),
            &app.state::<TabSyncState>(),
            &id,
            &name,
        )
    })
    .await
}

#[tauri::command]
pub async fn start_tab_sync(
    app: tauri::AppHandle,
    id: String,
    name: String,
    events: TabEvents,
    keep: bool,
    progress: tauri::ipc::Channel<SyncEvent>,
) -> Result<(), String> {
    ipc::blocking(move || {
        do_start_tab_sync(
            &app.state::<RepoState>(),
            &app.state::<TabSyncState>(),
            &id,
            &name,
            &events,
            keep,
            channel_sink(progress),
        )
    })
    .await
}

#[tauri::command]
pub async fn cancel_tab_sync(app: tauri::AppHandle) -> Result<(), String> {
    app.state::<TabSyncState>().cancel();
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn set_tab_point(
    app: tauri::AppHandle,
    id: String,
    name: String,
    events: TabEvents,
    bar: u32,
    ms: Option<u32>,
    progress: tauri::ipc::Channel<SyncEvent>,
) -> Result<(), String> {
    ipc::blocking(move || {
        do_set_tab_point(
            &app.state::<RepoState>(),
            &app.state::<TabSyncState>(),
            &id,
            &name,
            &events,
            bar,
            ms,
            channel_sink(progress),
        )
    })
    .await
}
