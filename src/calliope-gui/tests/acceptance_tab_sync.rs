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
        Some(SyncEvent::Done { view, .. }) => view.clone(),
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

// --- QA: odd recordings, odd tabs, a damaged store, changes while it runs ----------------------

const PANIC: &str = "The sync failed unexpectedly.";

/// A mono 16 bit WAV of `samples` at `rate`.
fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    for v in [16u32, 0x0001_0001, rate, rate * 2, 0x0010_0002] {
        out.extend(v.to_le_bytes());
    }
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// What the job ends with: a sync or a text for the user, never a crash.
fn ends(all: &[SyncEvent], what: &str) -> Result<SyncView, String> {
    match all.last() {
        Some(SyncEvent::Done { view, .. }) => Ok(view.clone()),
        Some(SyncEvent::Failed { message }) => {
            assert_ne!(message, PANIC, "{what}");
            assert!(!message.is_empty(), "{what}");
            Err(message.clone())
        }
        other => panic!("{what}: {other:?}"),
    }
}

fn audio_only(bytes: &[u8]) -> Arc<Env> {
    let env = Env::with(json!({
        "schema_version": 2, "id": ID, "type": "backing", "title": "Title",
        "audio": "audio.wav", "tablatures": [TAB]
    }));
    fs::write(env.dir().join("audio.wav"), bytes).unwrap();
    env
}

fn stem_track(stems: &[(&str, Vec<u8>)]) -> Arc<Env> {
    let listed: Vec<Value> = stems
        .iter()
        .map(|(n, _)| json!({"name": n, "file": format!("stems/{n}.flac")}))
        .collect();
    let env = Env::with(json!({
        "schema_version": 2, "id": ID, "type": "stem", "title": "Title",
        "stems": listed, "tablatures": [TAB]
    }));
    for (n, bytes) in stems {
        fs::write(env.dir().join(format!("stems/{n}.flac")), bytes).unwrap();
    }
    env
}

#[test]
fn silence_very_short_and_too_long_recordings_save_nothing() {
    for (what, samples) in [
        ("empty", vec![]),
        ("one sample", vec![100i16]),
        ("a tenth of a second", vec![1000i16; 800]),
        ("silence", vec![0i16; 8000 * 60]),
    ] {
        let env = audio_only(&wav(8000, &samples));
        let got = ends(&start(&env, &env.sync, false), what);
        assert!(got.is_err(), "{what}: {got:?}");
        assert_eq!(env.saved(), None, "{what}");
        assert_eq!(env.sync.running(), None, "{what}");
    }
    let env = audio_only(&wav(8000, &vec![0i16; 8000 * (20 * 60 + 1)]));
    assert_eq!(
        ends(&start(&env, &env.sync, false), "20 minutes"),
        Err("The recording is longer than 20 minutes.".to_string())
    );
    assert_eq!(env.saved(), None);

    let quiet = flac(&vec![0.0; RATE as usize * 10]);
    let env = stem_track(&[("guitar", quiet.clone()), ("drums", quiet)]);
    let got = ends(&start(&env, &env.sync, false), "silent stems");
    assert!(got.is_err(), "{got:?}");
    assert_eq!(env.saved(), None);
}

#[test]
fn a_track_with_only_some_stems() {
    let of = |name: &str| {
        let bytes = &played().stems.iter().find(|s| s.0 == name).unwrap().1;
        (
            if name == "guitar" { "guitar" } else { "bass" },
            bytes.clone(),
        )
    };
    for name in ["guitar", "bass"] {
        let env = stem_track(&[of(name)]);
        match ends(&start(&env, &env.sync, false), name) {
            // Accepted: then it must be right, and say that there is little to go by.
            Ok(view) => {
                assert!(view.weak, "{name}");
                let off = view
                    .bars
                    .iter()
                    .zip(times(0))
                    .filter(|(got, want)| got.is_none_or(|g| (i64::from(g) - want).abs() > 100))
                    .count();
                assert!(off <= BARS as usize / 4, "{name}: {off} bars off");
            }
            Err(message) => assert!(env.saved().is_none(), "{name}: {message}"),
        }
    }
    // The tab has no voice: a stem of one cannot be compared with anything.
    let env = stem_track(&[("vocals", played().stems[0].1.clone())]);
    assert_eq!(
        ends(&start(&env, &env.sync, false), "vocals only"),
        Err("Nothing in this tab can be compared with the recording.".to_string())
    );
}

#[test]
fn odd_tabs_end_with_a_message_or_a_sync() {
    let env = Env::stems();
    let base = events();
    let end = base.bars.last().unwrap()[1];

    let mut one_bar = base.clone();
    one_bar.bars.truncate(1);
    one_bar.notes.retain(|n| n[0] < one_bar.bars[0][1]);
    let mut tiny_bars = base.clone();
    tiny_bars.bars = (0..5000).map(|i| [i, i + 1, i]).collect();
    tiny_bars.notes = (0..5000).map(|i| [i, 1, 40, 0]).collect();
    let mut no_notes = base.clone();
    no_notes.notes.clear();
    let mut four_times = base.clone();
    for i in 1..4u32 {
        four_times.bars.extend(
            base.bars
                .iter()
                .map(|b| [b[0] + i * end, b[1] + i * end, b[2]]),
        );
        four_times.notes.extend(
            base.notes
                .iter()
                .map(|n| [n[0] + i * end, n[1], n[2], n[3]]),
        );
    }
    let mut fast = base.clone();
    fast.tempo = vec![(0, 1000.0)];
    let mut slow = base.clone();
    slow.tempo = vec![(0, 10.0)];
    slow.bars.truncate(8);
    slow.notes.retain(|n| n[0] < slow.bars[7][1]);
    let mut huge_drawn = base.clone();
    for b in &mut huge_drawn.bars {
        b[2] = u32::MAX;
    }

    for (what, tab) in [
        ("one bar", one_bar),
        ("tiny bars", tiny_bars),
        ("no notes", no_notes),
        ("four times as long as the song", four_times),
        ("1000 BPM", fast),
        ("10 BPM", slow),
        ("huge bar numbers", huge_drawn),
    ] {
        fs::write(env.dir().join("tablature.json"), r#"{"schema_version":1}"#).unwrap();
        let all = run(
            |sink| do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &tab, false, sink),
            |_| {},
        );
        let got = ends(&all, what);
        eprintln!(
            "{what}: {:?}",
            got.as_ref()
                .map(|v| (v.bars.len(), v.bars.iter().flatten().count()))
        );
        if let Ok(view) = got {
            assert_eq!(view.bars.len(), tab.bars.len(), "{what}");
            assert_eq!(env.get(&env.sync).view, Some(view), "{what}");
        }
    }
}

#[test]
fn a_damaged_or_hostile_stored_sync_never_breaks_the_commands() {
    let env = Env::stems();
    done(&start(&env, &env.sync, false));
    let good: Value = serde_json::from_slice(&env.saved().unwrap()).unwrap();
    let max = 1_800_000u64;
    let hostile = [
        json!(null),
        json!(-1),
        json!(0),
        json!(1e308),
        json!(u64::MAX),
        json!("NaN"),
        json!([]),
        json!({}),
        json!([max, 0]),
        json!(vec![Value::Null; 32]),
        json!(vec![0; 32]),
        json!(vec![max; 32]),
        json!({"0": 0}),
        json!({"31": max}),
        json!({"0": max, "1": 0}),
        json!({"4294967295": 1}),
        json!({"0": "missing"}),
        json!([[4294967295u64, 4294967295u64]]),
        json!(12),
        json!(-12),
        json!(10.0),
        json!(0.1),
    ];
    let keys: Vec<String> = good["tabs"][TAB]["sync"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let (mut shown, mut dropped) = (0, 0);
    let mut used: Vec<(String, Value)> = Vec::new();
    for key in &keys {
        for value in &hostile {
            let mut file = good.clone();
            file["tabs"][TAB]["sync"][key] = value.clone();
            fs::write(env.dir().join("tablature.json"), file.to_string()).unwrap();
            match env.get(&env.sync).view {
                Some(view) => {
                    shown += 1;
                    assert!(view.bars.len() <= 5000, "{key}={value}");
                    used.push((key.clone(), value.clone()));
                }
                None => dropped += 1,
            }
        }
    }
    assert!(shown > 0 && dropped > 0);
    // Every one that is taken for a sync is then corrected by hand.
    for (key, value) in used {
        let mut file = good.clone();
        file["tabs"][TAB]["sync"][&key] = value.clone();
        fs::write(env.dir().join("tablature.json"), file.to_string()).unwrap();
        let what = format!("{key}={value}");
        let sync = new_state(&env.repo);
        let tried = run_if_started(|sink| {
            do_set_tab_point(&env.repo, &sync, ID, TAB, &events(), 16, Some(30_000), sink)
        });
        if let Some(all) = tried {
            let _ = ends(&all, &what);
        }
    }
    // Text that is no JSON, and a tab entry that is no object.
    for text in [
        "",
        "{",
        "[]",
        r#"{"schema_version":1,"tabs":{"song.gp":7}}"#,
    ] {
        fs::write(env.dir().join("tablature.json"), text).unwrap();
        assert_eq!(env.get(&env.sync).view, None, "{text}");
        done(&start(&env, &env.sync, true));
    }
}

/// As `run`; `None` when the job was refused at once.
fn run_if_started(start: impl FnOnce(Sink) -> Result<(), String>) -> Option<Vec<SyncEvent>> {
    let (send, receive) = mpsc::channel();
    let send = Mutex::new(send);
    start(Arc::new(move |event| {
        let _ = send.lock().unwrap().send(event);
    }))
    .ok()?;
    let mut all = Vec::new();
    loop {
        let event = receive
            .recv_timeout(Duration::from_secs(120))
            .expect("the job did not end");
        let last = !matches!(event, SyncEvent::Progress { .. });
        all.push(event);
        if last {
            return Some(all);
        }
    }
}

#[test]
fn a_cancelled_point_and_library_changes_while_a_job_runs() {
    let env = Env::stems();
    done(&start(&env, &env.sync, false));
    let before = env.saved();

    let state = Arc::new(new_state(&env.repo));
    let cancel = state.clone();
    let all = run(
        |sink| {
            do_set_tab_point(
                &env.repo,
                &state,
                ID,
                TAB,
                &events(),
                10,
                Some(20_000),
                sink,
            )
        },
        move |_| cancel.cancel(),
    );
    assert_eq!(all.last(), Some(&SyncEvent::Cancelled));
    assert_eq!(env.saved(), before);

    // A new title and another lane while it runs, and a key of another version: saved, and all kept.
    let during = env.clone();
    let all = run(
        |sink| do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &events(), false, sink),
        move |f| {
            if f == 0.0 {
                let path = during.dir().join("track.json");
                let text = fs::read_to_string(&path).unwrap();
                fs::write(&path, text.replace("\"Title\"", "\"Renamed\"")).unwrap();
                fs::write(
                    during.dir().join("tablature.json"),
                    r#"{"schema_version":1,"zoom":150,"tabs":{"song.gp":{"lane":3}}}"#,
                )
                .unwrap();
            }
        },
    );
    done(&all);
    let file: Value = serde_json::from_slice(&env.saved().unwrap()).unwrap();
    assert_eq!(file["zoom"], 150);
    assert_eq!(file["tabs"][TAB]["lane"], 3);
    assert!(file["tabs"][TAB]["sync"].is_object());

    // The tab is taken off the track while a point is set, or during a sync.
    fs::write(env.dir().join("tablature.json"), before.unwrap()).unwrap();
    let kept = env.saved();
    let listed = fs::read_to_string(env.dir().join("track.json")).unwrap();
    for point_job in [true, false] {
        let during = env.clone();
        let remove = move |f: f64| {
            if f >= 0.45 {
                let path = during.dir().join("track.json");
                let mut track: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                track["tablatures"] = json!([]);
                fs::write(path, track.to_string()).unwrap();
            }
        };
        let all = run(
            |sink| match point_job {
                true => do_set_tab_point(
                    &env.repo,
                    &env.sync,
                    ID,
                    TAB,
                    &events(),
                    10,
                    Some(20_000),
                    sink,
                ),
                false => do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &events(), false, sink),
            },
            remove,
        );
        assert_eq!(failed(&all), CHANGED_MESSAGE, "point={point_job}");
        assert_eq!(env.saved(), kept);
        fs::write(env.dir().join("track.json"), &listed).unwrap();
    }
}

#[test]
fn two_tabs_of_one_track_keep_their_own_sync() {
    let env = Env::stems();
    let mut track: Value =
        serde_json::from_slice(&fs::read(env.dir().join("track.json")).unwrap()).unwrap();
    track["tablatures"] = json!([TAB, "other.gp"]);
    fs::write(env.dir().join("track.json"), track.to_string()).unwrap();
    fs::write(env.dir().join("other.gp"), b"our other tab").unwrap();
    let other = |sync: &TabSyncState| {
        do_get_tab_sync(&env.repo, sync, ID, "other.gp")
            .unwrap()
            .view
    };

    let first = done(&start(&env, &env.sync, false));
    assert_eq!(other(&env.sync), None);
    done(&run(
        |sink| do_start_tab_sync(&env.repo, &env.sync, ID, "other.gp", &events(), false, sink),
        |_| {},
    ));
    let at = times(0)[10] as u32 + 200;
    done(&run(
        |sink| {
            do_set_tab_point(
                &env.repo,
                &env.sync,
                ID,
                "other.gp",
                &events(),
                10,
                Some(at),
                sink,
            )
        },
        |_| {},
    ));
    assert_eq!(env.view(), first);
    assert_eq!(other(&env.sync).unwrap().points.get(&10), Some(&at));

    // One file is replaced: only its sync goes.
    fs::write(env.dir().join("other.gp"), b"a newer file").unwrap();
    assert_eq!(other(&env.sync), None);
    assert_eq!(env.view(), first);
}

// --- points kept or dropped after a change of the recording ------------------------------------

fn dropped(all: &[SyncEvent]) -> u32 {
    match all.last() {
        Some(SyncEvent::Done { dropped, .. }) => *dropped,
        other => panic!("not done: {other:?}"),
    }
}

/// The band with every sample a little quieter and `extra` samples of silence after it: the
/// same recording extracted again.
fn put_again(env: &Env, extra: usize) {
    for (group, samples) in render(&events(), &clock(0, BARS), 0) {
        let name = match group {
            Group::Guitar => "guitar",
            Group::Bass => "bass",
            Group::Drums => "drums",
            Group::Rest => "other",
        };
        let mut samples: Vec<f32> = samples.iter().map(|s| s * 0.9).collect();
        samples.resize(samples.len() + extra, 0.0);
        fs::write(env.dir().join(format!("stems/{name}.flac")), flac(&samples)).unwrap();
    }
}

/// A synced stem track with points on bars 10 and 20.
fn with_two_points() -> (Arc<Env>, SyncView) {
    let env = Env::stems();
    done(&start(&env, &env.sync, false));
    done(&point(&env, &env.sync, 10, Some(times(0)[10] as u32 + 100)));
    let view = done(&point(&env, &env.sync, 20, Some(times(0)[20] as u32 - 80)));
    (env, view)
}

#[test]
fn points_are_taken_over_from_the_same_recording_extracted_again() {
    let (env, before) = with_two_points();
    put_again(&env, 0);
    assert_eq!(
        env.get(&env.sync).note.as_deref(),
        Some(NOTE_RECORDING_CHANGED)
    );
    let all = start(&env, &env.sync, true);
    assert_eq!(done(&all).points, before.points);
    assert_eq!(done(&all).bars[10], before.bars[10]);
    assert_eq!(dropped(&all), 0);
    assert_eq!(serde_json::to_value(all.last()).unwrap()["dropped"], 0);
    assert_eq!(env.view(), done(&all));
}

#[test]
fn points_of_a_recording_of_another_length_are_counted_as_dropped() {
    for (keep, want) in [(true, 2), (false, 0)] {
        let (env, _) = with_two_points();
        put_again(&env, 1);
        let all = start(&env, &env.sync, keep);
        assert!(done(&all).points.is_empty(), "keep={keep}");
        assert_eq!(dropped(&all), want, "keep={keep}");
    }
}

#[test]
fn a_taken_over_point_that_is_refused_is_left_out() {
    let (env, before) = with_two_points();
    let mut file: Value = serde_json::from_slice(&env.saved().unwrap()).unwrap();
    // Bar 11 a millisecond after bar 10: no room for a bar between them.
    let first = before.points[&10];
    file["tabs"][TAB]["sync"]["points"] =
        json!({"10": first, "11": first + 1, "20": before.points[&20]});
    fs::write(env.dir().join("tablature.json"), file.to_string()).unwrap();
    put_again(&env, 0);
    let all = start(&env, &env.sync, true);
    assert_eq!(done(&all).points, before.points);
    assert_eq!(dropped(&all), 1);
}

#[test]
fn points_of_the_full_audio_are_not_taken_over_to_stems() {
    let env = Env::with(json!({
        "schema_version": 2, "id": ID, "type": "backing", "title": "Title",
        "audio": "audio.flac", "tablatures": [TAB]
    }));
    let parts = render(&events(), &clock(0, BARS), 0);
    let mut sum = vec![0.0f32; parts[0].1.len()];
    for (_, samples) in &parts {
        for (a, b) in sum.iter_mut().zip(samples) {
            *a += b * 0.5;
        }
    }
    fs::write(env.dir().join("audio.flac"), flac(&sum)).unwrap();
    done(&start(&env, &env.sync, false));
    done(&point(&env, &env.sync, 10, Some(times(0)[10] as u32 + 100)));
    // The stems arrive and the audio is written again with the same length.
    let stems: Vec<Value> = played()
        .stems
        .iter()
        .map(|(n, _)| json!({"name": n, "file": format!("stems/{n}.flac")}))
        .collect();
    let track = json!({
        "schema_version": 2, "id": ID, "type": "stem", "title": "Title",
        "stems": stems, "audio": "audio.flac", "tablatures": [TAB]
    });
    fs::write(env.dir().join("track.json"), track.to_string()).unwrap();
    env.put(played());
    sum[0] += 0.5;
    fs::write(env.dir().join("audio.flac"), flac(&sum)).unwrap();
    let all = start(&env, &env.sync, true);
    assert!(done(&all).points.is_empty());
    assert_eq!(dropped(&all), 1);
}

#[test]
fn a_cancelled_or_refused_sync_after_a_changed_recording_loses_no_point() {
    let (env, before) = with_two_points();
    put_again(&env, 0);
    let saved = env.saved();

    // Refused: the tab does not fit.
    let other = song(3, BARS);
    let all = run(
        |sink| do_start_tab_sync(&env.repo, &env.sync, ID, TAB, &other, true, sink),
        |_| {},
    );
    failed(&all);
    assert_eq!(env.saved(), saved);

    // Cancelled while matching, with either answer about the points.
    let phase: At = |f| f > 0.45;
    for keep in [true, false] {
        let state = Arc::new(new_state(&env.repo));
        let cancel = state.clone();
        let all = run(
            |sink| do_start_tab_sync(&env.repo, &state, ID, TAB, &events(), keep, sink),
            move |f| {
                if phase(f) {
                    cancel.cancel();
                }
            },
        );
        assert_eq!(all.last(), Some(&SyncEvent::Cancelled), "keep={keep}");
        assert_eq!(env.saved(), saved, "keep={keep}");
    }

    // The points are still there for the next one.
    let all = start(&env, &env.sync, true);
    assert_eq!((done(&all).points, dropped(&all)), (before.points, 0));
}
