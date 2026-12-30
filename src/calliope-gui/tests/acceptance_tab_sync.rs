//! Acceptance tests for the tab sync job and its commands (gui-tablature-sync task 8). The audio
//! is the generated band of `calliope-tabsync`, playing `sync-events.json` (our own music) with a
//! tempo that wanders, in temporary repositories. Nothing waits on a clock: what has to happen
//! while a job runs is done from its own progress messages.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use calliope_gui::ipc::{RepoState, SHUTDOWN_WAIT};
use calliope_gui::picker::ScriptedPicker;
use calliope_gui::tab_sync_ipc::{do_get_tab_sync, do_set_tab_point, do_start_tab_sync, SyncState};
use calliope_gui::tab_sync_job::{
    Sink, SyncEvent, TabSyncState, BUSY_MESSAGE, CHANGED_MESSAGE, NOT_SYNCED_MESSAGE,
    NO_AUDIO_MESSAGE,
};
use calliope_gui::tab_sync_store::{SyncView, NOTE_NEWER_SYNC, NOTE_RECORDING_CHANGED};
use calliope_tabsync::synth::{clock, render, song, RATE};
use calliope_tabsync::{Group, TabEvents};
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use serde_json::{json, Value};

const ID: &str = "11111111-1111-4111-8111-111111111111";
const TAB: &str = "song.gp";
const BARS: u32 = 32;

fn events() -> TabEvents {
    serde_json::from_str(include_str!("fixtures/tablature/sync-events.json")).unwrap()
}

/// Where the bars are in the generated recording `seed`, in ms.
fn times(seed: u64) -> Vec<i64> {
    clock(seed, BARS)
        .iter()
        .map(|t| (t * 1000.0).round() as i64)
        .collect()
}

fn flac(samples: &[f32]) -> Vec<u8> {
    let samples: Vec<i32> = samples
        .iter()
        .map(|&s| (s * 12_000.0).clamp(-32_768.0, 32_767.0) as i32)
        .collect();
    let config = flacenc::config::Encoder::default().into_verified().unwrap();
    let source = flacenc::source::MemSource::from_samples(&samples, 1, 16, RATE as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size).unwrap();
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).unwrap();
    sink.as_slice().to_vec()
}

struct Band {
    /// Stem name and its FLAC file.
    stems: Vec<(&'static str, Vec<u8>)>,
    /// All of them added up, as a WAV file.
    mix: Vec<u8>,
}

/// The tab played with the tempo of `seed`.
fn band(seed: u64) -> Band {
    let parts = render(&events(), &clock(seed, BARS), 0);
    let mut sum = vec![0.0f32; parts[0].1.len()];
    let stems = parts
        .iter()
        .map(|(group, samples)| {
            for (a, b) in sum.iter_mut().zip(samples) {
                *a += b;
            }
            let name = match group {
                Group::Guitar => "guitar",
                Group::Bass => "bass",
                Group::Drums => "drums",
                Group::Rest => "other",
            };
            (name, flac(samples))
        })
        .collect();
    let data: Vec<u8> = sum
        .iter()
        .flat_map(|&s| ((s * 8_000.0).clamp(-32_768.0, 32_767.0) as i16).to_le_bytes())
        .collect();
    let mut mix = b"RIFF".to_vec();
    mix.extend((36 + data.len() as u32).to_le_bytes());
    mix.extend(b"WAVEfmt ");
    for v in [16u32, 0x0001_0001, RATE, RATE * 2, 0x0010_0002] {
        mix.extend(v.to_le_bytes());
    }
    mix.extend(b"data");
    mix.extend((data.len() as u32).to_le_bytes());
    mix.extend(data);
    Band { stems, mix }
}

/// Rendered once for all tests.
fn played() -> &'static Band {
    static BAND: OnceLock<Band> = OnceLock::new();
    BAND.get_or_init(|| band(0))
}

struct Env {
    tmp: tempfile::TempDir,
    repo: RepoState,
    sync: TabSyncState,
}

impl Env {
    fn with(track: Value) -> Arc<Env> {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("repo/tracks").join(ID);
        fs::create_dir_all(dir.join("stems")).unwrap();
        fs::write(dir.join("track.json"), track.to_string()).unwrap();
        fs::write(dir.join(TAB), b"our own tab").unwrap();
        let script = tmp.path().join("answers");
        fs::write(&script, "").unwrap();
        let repo = RepoState::new(
            tmp.path().join("repo"),
            Box::new(ScriptedPicker::new(script)),
        );
        let sync = new_state(&repo);
        Arc::new(Env { tmp, repo, sync })
    }

    /// A stem track with the generated band.
    fn stems() -> Arc<Env> {
        let stems: Vec<Value> = played()
            .stems
            .iter()
            .map(|(n, _)| json!({"name": n, "file": format!("stems/{n}.flac")}))
            .collect();
        let env = Env::with(json!({
            "schema_version": 2, "id": ID, "type": "stem", "title": "Title",
            "stems": stems, "tablatures": [TAB]
        }));
        env.put(played());
        env
    }

    fn put(&self, band: &Band) {
        for (name, bytes) in &band.stems {
            fs::write(self.dir().join(format!("stems/{name}.flac")), bytes).unwrap();
        }
    }

    fn dir(&self) -> PathBuf {
        self.tmp.path().join("repo/tracks").join(ID)
    }

    /// The bytes of `tablature.json`.
    fn saved(&self) -> Option<Vec<u8>> {
        fs::read(self.dir().join("tablature.json")).ok()
    }

    fn get(&self, sync: &TabSyncState) -> SyncState {
        do_get_tab_sync(&self.repo, sync, ID, TAB).unwrap()
    }

    fn view(&self) -> SyncView {
        self.get(&self.sync).view.expect("no sync")
    }
}

fn new_state(repo: &RepoState) -> TabSyncState {
    let tools = calliope_gui::tools::Tools::discover(&std::env::var_os("PATH").unwrap_or_default());
    TabSyncState::new(repo.repo_lock(), tools.ffmpeg).with_throttle(Duration::ZERO)
}

/// Starts a job and gives its messages; `during` sees each progress on the job's thread.
fn run(
    start: impl FnOnce(Sink) -> Result<(), String>,
    during: impl Fn(f64) + Send + Sync + 'static,
) -> Vec<SyncEvent> {
    let (send, receive) = mpsc::channel();
    let send = Mutex::new(send);
    start(Arc::new(move |event| {
        if let SyncEvent::Progress { fraction } = event {
            during(fraction);
        }
        let _ = send.lock().unwrap().send(event);
    }))
    .unwrap();
    let mut all = Vec::new();
    loop {
        let event = receive
            .recv_timeout(Duration::from_secs(120))
            .expect("the job did not end");
        let last = !matches!(event, SyncEvent::Progress { .. });
        all.push(event);
        if last {
            return all;
        }
    }
}

fn start(env: &Env, sync: &TabSyncState, keep: bool) -> Vec<SyncEvent> {
    run(
        |sink| do_start_tab_sync(&env.repo, sync, ID, TAB, &events(), keep, sink),
        |_| {},
    )
}

fn point(env: &Env, sync: &TabSyncState, bar: u32, ms: Option<u32>) -> Vec<SyncEvent> {
    run(
        |sink| do_set_tab_point(&env.repo, sync, ID, TAB, &events(), bar, ms, sink),
        |_| {},
    )
}

fn done(all: &[SyncEvent]) -> SyncView {
    match all.last() {
        Some(SyncEvent::Done { view }) => view.clone(),
        other => panic!("not done: {other:?}"),
    }
}

fn failed(all: &[SyncEvent]) -> String {
    match all.last() {
        Some(SyncEvent::Failed { message }) => message.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

fn fractions(all: &[SyncEvent]) -> Vec<f64> {
    all.iter()
        .filter_map(|e| match e {
            SyncEvent::Progress { fraction } => Some(*fraction),
            _ => None,
        })
        .collect()
}

fn close(view: &SyncView, seed: u64) {
    assert_eq!(view.bars.len(), BARS as usize);
    for (q, (got, want)) in view.bars.iter().zip(times(seed)).enumerate() {
        let got = i64::from(got.unwrap_or_else(|| panic!("bar {q} has no time")));
        assert!((got - want).abs() <= 50, "bar {q}: {got} ms, not {want} ms");
    }
}

#[test]
fn syncs_saves_and_reads_again() {
    let env = Env::stems();
    fs::write(
        env.dir().join("tablature.json"),
        r#"{"schema_version":1,"tabs":{"song.gp":{"lane":2}}}"#,
    )
    .unwrap();
    assert_eq!(env.get(&env.sync).view, None);

    let all = start(&env, &env.sync, false);
    let view = done(&all);
    close(&view, 0);
    assert_eq!((view.key, view.points.len()), (0, 0));
    let f = fractions(&all);
    assert_eq!(f[0], 0.0);
    assert!(f.windows(2).all(|w| w[0] <= w[1]), "{f:?}");
    assert!(f.iter().any(|&x| x > 0.0 && x < 0.45), "reading: {f:?}");
    assert!(f.iter().any(|&x| x > 0.45 && x < 0.95), "matching: {f:?}");
    assert_eq!(f.last(), Some(&0.95));

    let state = env.get(&new_state(&env.repo));
    assert_eq!((state.view, state.note), (Some(view.clone()), None));
    assert_eq!(state.running, None);
    let file: Value = serde_json::from_slice(&env.saved().unwrap()).unwrap();
    assert_eq!(file["tabs"][TAB]["lane"], 2);
    assert_eq!(
        file["tabs"][TAB]["sync"]["audio"].as_array().unwrap().len(),
        3
    );
    // what the webview gets
    let sent = serde_json::to_value(all.last().unwrap()).unwrap();
    assert_eq!(sent["phase"], "done");
    assert_eq!(sent["view"]["bars"].as_array().unwrap().len(), 32);

    // The features are kept: nothing is read a second time.
    let again = start(&env, &env.sync, false);
    assert_eq!(done(&again), view);
    let f = fractions(&again);
    assert!(!f.iter().any(|&x| x > 0.0 && x < 0.45), "{f:?}");

    // They are not used for another recording: the same band at another tempo.
    env.put(&band(1));
    let state = env.get(&env.sync);
    assert_eq!(state.view, None);
    assert_eq!(state.note.as_deref(), Some(NOTE_RECORDING_CHANGED));
    close(&done(&start(&env, &env.sync, false)), 1);
}

#[test]
fn a_tab_that_does_not_fit_saves_nothing() {
    let env = Env::stems();
    let other = song(3, BARS);
    let all = run(
        |sink| do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &other, false, sink),
        |_| {},
    );
    assert_eq!(
        failed(&all),
        "This tab does not fit the recording. Nothing was saved."
    );
    assert_eq!(env.saved(), None);
    assert_eq!(env.get(&env.sync).running, None);
}

/// Whether a progress belongs to a phase.
type At = fn(f64) -> bool;

#[test]
fn cancel_in_every_phase_leaves_the_file_and_frees_the_slot() {
    let env = Env::stems();
    done(&start(&env, &env.sync, false));
    let before = env.saved();
    let phases: [(&str, At); 4] = [
        ("start", |f| f == 0.0),
        ("reading", |f| f > 0.0 && f < 0.45),
        ("matching", |f| f > 0.45 && f < 0.95),
        ("checking", |f| f >= 0.95),
    ];
    for (phase, at) in phases {
        // A new state: it has nothing cached, so there is a reading to cancel.
        let state = Arc::new(new_state(&env.repo));
        let cancel = state.clone();
        let all = run(
            |sink| do_start_tab_sync(&env.repo, &state, ID, TAB, &events(), false, sink),
            move |f| {
                if at(f) {
                    cancel.cancel();
                }
            },
        );
        assert_eq!(all.last(), Some(&SyncEvent::Cancelled), "{phase}: {all:?}");
        assert_eq!(state.running(), None, "{phase}");
        assert_eq!(env.saved(), before, "{phase}");
    }
    env.sync.cancel(); // without a job
    done(&start(&env, &env.sync, false));
}

#[test]
fn one_job_at_a_time_and_a_changed_track_saves_nothing() {
    let env = Env::stems();
    let during = env.clone();
    let all = run(
        |sink| do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &events(), false, sink),
        move |f| {
            if f == 0.0 {
                let second = do_start_tab_sync(
                    &during.repo,
                    &during.sync,
                    ID,
                    TAB,
                    &events(),
                    false,
                    Arc::new(|_| panic!("a refused job has no messages")),
                );
                assert_eq!(second.unwrap_err(), BUSY_MESSAGE);
                let running = during.get(&during.sync).running.expect("running");
                assert_eq!((running.id.as_str(), running.name.as_str()), (ID, TAB));
                fs::write(during.dir().join(TAB), b"another tab").unwrap();
            }
        },
    );
    assert_eq!(failed(&all), CHANGED_MESSAGE);
    assert_eq!(env.saved(), None);

    // A stem is replaced, then the whole track deleted, while the matching runs.
    for delete in [false, true] {
        let during = env.clone();
        let all = run(
            |sink| do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &events(), false, sink),
            move |f| {
                if f >= 0.45 && during.dir().exists() {
                    if delete {
                        fs::remove_dir_all(during.dir()).unwrap();
                    } else {
                        fs::write(during.dir().join("stems/bass.flac"), &played().stems[0].1)
                            .unwrap();
                    }
                }
            },
        );
        assert_eq!(failed(&all), CHANGED_MESSAGE, "delete={delete}");
        assert_eq!(env.saved(), None);
        assert_eq!(env.dir().exists(), !delete);
    }
}

#[test]
fn a_track_with_only_its_audio() {
    let env = Env::with(json!({
        "schema_version": 2, "id": ID, "type": "backing", "title": "Title",
        "audio": "audio.wav", "tablatures": [TAB]
    }));
    fs::write(env.dir().join("audio.wav"), &played().mix).unwrap();
    let view = done(&start(&env, &env.sync, false));
    close(&view, 0);
    let file: Value = serde_json::from_slice(&env.saved().unwrap()).unwrap();
    assert_eq!(file["tabs"][TAB]["sync"]["audio"][0]["file"], "audio.wav");

    let mut changed = played().mix.clone();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(env.dir().join("audio.wav"), changed).unwrap();
    assert_eq!(
        env.get(&env.sync).note.as_deref(),
        Some(NOTE_RECORDING_CHANGED)
    );
    assert_eq!(
        failed(&point(&env, &env.sync, 0, Some(1000))),
        NOTE_RECORDING_CHANGED
    );

    fs::remove_file(env.dir().join("audio.wav")).unwrap();
    let refused = do_start_tab_sync(
        &env.repo,
        &env.sync,
        ID,
        TAB,
        &events(),
        false,
        Arc::new(|_| {}),
    );
    assert_eq!(refused.unwrap_err(), NO_AUDIO_MESSAGE);
}

#[test]
fn points_are_set_moved_removed_and_kept() {
    let env = Env::stems();
    let synced = done(&start(&env, &env.sync, false));
    let want = |q: usize, off: i64| Some((times(0)[q] + off) as u32);

    let view = done(&point(&env, &env.sync, 10, want(10, 300)));
    assert_eq!(view.bars[10], want(10, 300));
    assert_eq!(view.points.get(&10).copied(), want(10, 300));
    assert_eq!(env.view(), view);

    // Moved, by a state that has to read the audio again.
    let empty = new_state(&env.repo);
    let all = point(&env, &empty, 10, want(10, 100));
    assert!(fractions(&all).iter().any(|&f| f > 0.0 && f < 0.45));
    let view = done(&all);
    assert_eq!(view.bars[10], want(10, 100));
    assert_eq!(view.points.len(), 1);

    let view = done(&point(&env, &env.sync, 20, want(20, -80)));
    assert_eq!(view.bars[10], want(10, 100));
    assert_eq!(view.bars[20], want(20, -80));

    // Refused: nothing changes. The bars are named as written (played bar 22 is bar 14).
    let before = env.saved();
    let message = failed(&point(&env, &env.sync, 21, want(5, 0)));
    assert!(
        message.starts_with("Bar 14 cannot start here: bar 12 is set to "),
        "{message}"
    );
    let message = failed(&point(&env, &env.sync, 31, Some(1_000_000)));
    assert!(
        message.starts_with("Bar 24 cannot start here: the recording goes "),
        "{message}"
    );
    assert_eq!(env.saved(), before);

    let kept = done(&start(&env, &env.sync, true));
    assert_eq!(kept.points, view.points);
    assert_eq!(kept.bars[10], want(10, 100));
    assert_eq!(kept.bars[20], want(20, -80));

    let view = done(&point(&env, &env.sync, 20, None));
    assert_eq!(view.points.len(), 1);
    // no point there: nothing to remove
    assert_eq!(done(&point(&env, &env.sync, 25, None)), view);
    let view = done(&point(&env, &new_state(&env.repo), 10, None));
    assert!(view.points.is_empty());
    close(&view, 0);

    done(&point(&env, &env.sync, 10, want(10, 300)));
    let view = done(&start(&env, &env.sync, false));
    assert_eq!(view, synced);
}

#[test]
fn bad_input_is_refused_at_once() {
    let env = Env::stems();
    let try_start = |id: &str, name: &str, events: &TabEvents| {
        do_start_tab_sync(
            &env.repo,
            &env.sync,
            id,
            name,
            events,
            false,
            Arc::new(|_| panic!("a refused job has no messages")),
        )
        .unwrap_err()
    };
    let try_point = |events: &TabEvents, bar: u32| {
        do_set_tab_point(
            &env.repo,
            &env.sync,
            ID,
            TAB,
            events,
            bar,
            Some(1000),
            Arc::new(|_| panic!("a refused job has no messages")),
        )
        .unwrap_err()
    };
    assert_eq!(
        try_start(ID, TAB, &TabEvents::default()),
        "The tab has no bars."
    );
    let mut bad = events();
    bad.notes[0][3] = 99;
    assert_eq!(
        try_start(ID, TAB, &bad),
        "The tab has a note in an unknown lane."
    );
    assert_eq!(try_point(&bad, 0), "The tab has a note in an unknown lane.");
    for name in ["other.gp", "../track.json", "stems/bass.flac", ""] {
        assert!(try_start(ID, name, &events()).starts_with("unknown tablature"));
        assert!(do_get_tab_sync(&env.repo, &env.sync, ID, name).is_err());
    }
    for id in ["..", "../x", "22222222-2222-4222-8222-222222222222"] {
        try_start(id, TAB, &events());
        assert!(do_get_tab_sync(&env.repo, &env.sync, id, TAB).is_err());
    }
    assert_eq!(try_point(&events(), 0), NOT_SYNCED_MESSAGE);

    let write = |text: &str| fs::write(env.dir().join("tablature.json"), text).unwrap();
    let newer = r#"{"schema_version":1,"tabs":{"song.gp":{"sync":{"version":2}}}}"#;
    write(newer);
    assert_eq!(env.get(&env.sync).note.as_deref(), Some(NOTE_NEWER_SYNC));
    assert_eq!(try_start(ID, TAB, &events()), NOTE_NEWER_SYNC);
    assert_eq!(try_point(&events(), 0), NOTE_NEWER_SYNC);
    write(r#"{"schema_version":2}"#);
    assert!(try_start(ID, TAB, &events()).contains("newer version"));
    fs::remove_file(env.dir().join("tablature.json")).unwrap();

    done(&start(&env, &env.sync, false));
    assert_eq!(try_point(&events(), BARS), "The tab has no such bar.");
    let mut shorter = events();
    shorter.bars.pop();
    shorter
        .notes
        .retain(|n| n[0] < shorter.bars.last().unwrap()[1]);
    assert_eq!(try_point(&shorter, 0), NOT_SYNCED_MESSAGE);
}

#[test]
fn shutdown_stops_the_job() {
    let env = Env::stems();
    let (send, receive) = mpsc::channel();
    let send = Mutex::new(send);
    let sink: Sink = Arc::new(move |event| {
        let _ = send.lock().unwrap().send(event);
    });
    do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &events(), false, sink).unwrap();
    let began = Instant::now();
    assert!(env.sync.shutdown(SHUTDOWN_WAIT));
    assert!(began.elapsed() < SHUTDOWN_WAIT);
    assert_eq!(env.sync.running(), None);
    assert_eq!(receive.try_iter().last(), Some(SyncEvent::Cancelled));
    assert_eq!(env.saved(), None);
    assert!(env.sync.shutdown(SHUTDOWN_WAIT)); // again, without a job
}
