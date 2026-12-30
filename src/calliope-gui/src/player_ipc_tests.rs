//! Player IPC layer tests: copies of `tests/fixtures/library-player`, `ManualBackend`s (never a
//! real device) and the real command bodies.

use super::*;
use crate::audio_out::ManualBackend;
use crate::picker::ScriptedPicker;
use crate::player_state;
use std::path::Path;

const PRACTICE: &str = "0199c0a0-0000-7000-8000-000000000301";
const STEMS_ONLY: &str = "0199c0a0-0000-7000-8000-000000000302";
const MISSING_AUDIO: &str = "0199c0a0-0000-7000-8000-000000000306";

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

struct Env {
    dir: tempfile::TempDir,
    repo: RepoState,
    host: PlayerHost,
    editor: EditorState,
    player_audio: ManualBackend,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    copy_tree(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/library-player"),
        &root,
    );
    let repo = RepoState::new(
        root,
        Box::new(ScriptedPicker::new(dir.path().join("answers"))),
    );
    let player_audio = ManualBackend::new();
    let editor_audio = ManualBackend::new();
    let host = PlayerHost::new(Arc::new(player_audio.clone()), None);
    let editor = EditorState::new(Arc::new(editor_audio.clone()));
    Env {
        dir,
        repo,
        host,
        editor,
        player_audio,
    }
}

fn open(e: &Env, id: &str) -> Result<PlayerSnapshot, String> {
    do_open_player(&e.host, &e.repo, id, Arc::new(|_| {}))
}

fn state_path(e: &Env, id: &str) -> PathBuf {
    e.dir.path().join("lib/tracks").join(id).join("player.json")
}

#[test]
fn commands_need_the_open_session() {
    let e = env();
    let err = e
        .host
        .with(|m| m.pause("nope", Instant::now()))
        .unwrap_err();
    assert_eq!(err, "no player session for nope");
    open(&e, PRACTICE).unwrap();
    let err = do_player_play(&e.host, &e.editor, STEMS_ONLY).unwrap_err();
    assert_eq!(
        err,
        "no player session for 0199c0a0-0000-7000-8000-000000000302"
    );
}

#[test]
fn open_play_seek_pause_leave() {
    let e = env();
    let snap = open(&e, PRACTICE).unwrap();
    assert_eq!(snap.id, PRACTICE);
    assert!(!snap.sources.is_empty());
    let t = do_player_play(&e.host, &e.editor, PRACTICE).unwrap();
    assert!(t.playing);
    assert!(e.player_audio.is_open());
    let t = e
        .host
        .with(|m| m.seek(PRACTICE, 500, Instant::now()))
        .unwrap();
    assert!(t.position_ms <= 800);
    let t = e.host.with(|m| m.pause(PRACTICE, Instant::now())).unwrap();
    assert!(!t.playing);
    let t = e
        .host
        .with(|m| m.skip(PRACTICE, 1000, Instant::now()))
        .unwrap();
    assert!(t.position_ms >= 1000);
    let t = e.host.with(|m| m.leave(PRACTICE, Instant::now())).unwrap();
    assert!(!t.playing);
    assert!(!e.player_audio.is_open());
    assert!(state_path(&e, PRACTICE).exists());
}

#[test]
fn track_without_audio_cannot_open() {
    let e = env();
    let err = open(&e, MISSING_AUDIO).unwrap_err();
    assert!(err.contains("has no audio to play"), "{err}");
    assert!(e.host.with(|m| m.current()).is_none());
}

#[test]
fn select_source_keeps_the_session() {
    let e = env();
    let snap = open(&e, PRACTICE).unwrap();
    let other = snap
        .sources
        .iter()
        .find(|s| s.key != snap.source)
        .unwrap()
        .key
        .clone();
    let after = do_player_select_source(&e.host, PRACTICE, &other).unwrap();
    assert_eq!(after.source, other);
    let same = do_player_select_source(&e.host, PRACTICE, &other).unwrap();
    assert_eq!(same.source, other);
    assert!(do_player_select_source(&e.host, PRACTICE, "stem:nothing").is_err());
}

#[test]
fn tempo_flags_and_loop_commands() {
    let e = env();
    open(&e, PRACTICE).unwrap();
    let snap = do_player_tempo(&e.host, PRACTICE, TempoAction::SpeedStep { steps: -1 }).unwrap();
    assert_eq!((snap.speed_pct, snap.transport.bpm), (95, 0.0));
    let snap = do_player_tempo(&e.host, PRACTICE, TempoAction::SetBpm { bpm: 120.0 }).unwrap();
    assert_eq!(snap.transport.bpm, 120.0);
    let a = TempoAction::ScaleSection {
        index: 0,
        at: snap.tempo.segments[0].start_ms,
        factor: Factor::Double,
    };
    assert_eq!(
        do_player_tempo(&e.host, PRACTICE, a)
            .unwrap()
            .tempo
            .segments[0]
            .bpm,
        240.0
    );
    let a = TempoAction::RemoveChange { index: 1, at: 0.0 };
    assert_eq!(
        do_player_tempo(&e.host, PRACTICE, a).unwrap_err(),
        "The tempo sections changed; try again"
    );
    let snap = do_player_tempo(&e.host, PRACTICE, TempoAction::SpeedReset).unwrap();
    assert_eq!(snap.speed_pct, 100);
    let snap = do_player_tempo(&e.host, PRACTICE, TempoAction::SpeedSet { percent: 80 }).unwrap();
    assert_eq!(snap.speed_pct, 80);
    assert!(do_player_tempo(&e.host, PRACTICE, TempoAction::SpeedSet { percent: 250 }).is_err());
    let start = snap.tempo.segments[0].start_ms;
    let a = TempoAction::SectionFlags {
        index: 0,
        at: start,
        metronome: false,
        count_in: true,
    };
    let snap = do_player_tempo(&e.host, PRACTICE, a).unwrap();
    assert!(!snap.tempo.segments[0].meta.metronome && snap.tempo.segments[0].meta.count_in);
    let snap = do_player_loop(&e.host, &e.editor, PRACTICE, LoopCmd::Add).unwrap();
    assert_eq!(snap.loops.len(), 1);
    assert!(snap.loops[0].end_ms.is_some(), "Add gives the default end");
    let snap = do_player_loop(
        &e.host,
        &e.editor,
        PRACTICE,
        LoopCmd::Set {
            edge: Edge::Start,
            value: Boundary::Tick { tick: 16 },
        },
    )
    .unwrap();
    assert_eq!(snap.loops[0].start, Boundary::Tick { tick: 16 });
}

#[test]
fn action_json_matches_the_typescript_types() {
    let t: TempoAction = serde_json::from_str(r#"{"kind":"set-bpm","bpm":92.5}"#).unwrap();
    assert_eq!(t, TempoAction::SetBpm { bpm: 92.5 });
    let t: TempoAction = serde_json::from_str(r#"{"kind":"speed-step","steps":-2}"#).unwrap();
    assert_eq!(t, TempoAction::SpeedStep { steps: -2 });
    assert_eq!(
        serde_json::from_str::<TempoAction>(r#"{"kind":"speed-reset"}"#).unwrap(),
        TempoAction::SpeedReset
    );
    let t: TempoAction = serde_json::from_str(r#"{"kind":"speed-set","percent":73}"#).unwrap();
    assert_eq!(t, TempoAction::SpeedSet { percent: 73 });
    let sec = |j: &str| serde_json::from_str::<TempoAction>(j);
    assert_eq!(
        sec(r#"{"kind":"section-bpm","index":1,"at":8500.0,"bpm":93.5}"#).unwrap(),
        TempoAction::SectionBpm {
            index: 1,
            at: 8500.0,
            bpm: 93.5
        }
    );
    assert_eq!(
        sec(r#"{"kind":"scale-section","index":2,"at":9.5,"factor":"halve"}"#).unwrap(),
        TempoAction::ScaleSection {
            index: 2,
            at: 9.5,
            factor: Factor::Halve
        }
    );
    assert!(sec(r#"{"kind":"scale-section","index":2,"at":9.5,"factor":"triple"}"#).is_err());
    assert_eq!(
        sec(r#"{"kind":"add-change","position":4000.0,"bpm":100}"#).unwrap(),
        TempoAction::AddChange {
            position: 4000.0,
            bpm: 100.0
        }
    );
    assert_eq!(
        sec(r#"{"kind":"remove-change","index":1,"at":8500.0}"#).unwrap(),
        TempoAction::RemoveChange {
            index: 1,
            at: 8500.0
        }
    );
    assert_eq!(
        sec(r#"{"kind":"move-change","index":1,"at":8500.0,"steps":-3}"#).unwrap(),
        TempoAction::MoveChange {
            index: 1,
            at: 8500.0,
            steps: -3
        }
    );
    assert_eq!(
        sec(r#"{"kind":"section-flags","index":1,"at":8500.0,"metronome":false,"count_in":true}"#)
            .unwrap(),
        TempoAction::SectionFlags {
            index: 1,
            at: 8500.0,
            metronome: false,
            count_in: true
        }
    );
    assert_eq!(
        sec(r#"{"kind":"section-name","index":1,"at":8500.0,"name":"Verse"}"#).unwrap(),
        TempoAction::SectionName {
            index: 1,
            at: 8500.0,
            name: "Verse".into()
        }
    );
    assert_eq!(
        sec(r#"{"kind":"jump-section","index":0,"at":500.0,"edge":"end"}"#).unwrap(),
        TempoAction::JumpSection {
            index: 0,
            at: 500.0,
            edge: Edge::End
        }
    );
    assert!(sec(r#"{"kind":"jump-section","index":0,"at":500.0,"edge":"middle"}"#).is_err());
    let cases = [
        (r#"{"kind":"add"}"#, LoopCmd::Add),
        (r#"{"kind":"remove"}"#, LoopCmd::Remove),
        (
            r#"{"kind":"select","delta":-1}"#,
            LoopCmd::Select { delta: -1 },
        ),
        (
            r#"{"kind":"mark","edge":"end"}"#,
            LoopCmd::Mark { edge: Edge::End },
        ),
        (
            r#"{"kind":"set","edge":"start","value":{"tick":32}}"#,
            LoopCmd::Set {
                edge: Edge::Start,
                value: Boundary::Tick { tick: 32 },
            },
        ),
        (
            r#"{"kind":"set","edge":"end","value":{"ms":1500.5}}"#,
            LoopCmd::Set {
                edge: Edge::End,
                value: Boundary::Ms { ms: 1500.5 },
            },
        ),
        (
            r#"{"kind":"flags","repeat":true,"count_in":false}"#,
            LoopCmd::Flags {
                repeat: true,
                count_in: false,
            },
        ),
        (
            r#"{"kind":"training","on":true,"start":60,"end":80,"step":10,"repeats":2}"#,
            LoopCmd::Training {
                on: true,
                start: 60,
                end: 80,
                step: 10,
                repeats: 2,
            },
        ),
        (r#"{"kind":"play"}"#, LoopCmd::Play),
        (r#"{"kind":"stop"}"#, LoopCmd::Stop),
    ];
    for (json, want) in cases {
        assert_eq!(
            serde_json::from_str::<LoopCmd>(json).unwrap(),
            want,
            "{json}"
        );
    }
    assert!(serde_json::from_str::<LoopCmd>(r#"{"kind":"mark","edge":"middle"}"#).is_err());
}

#[test]
fn player_play_stops_the_editor_and_editor_play_pauses_the_player() {
    let e = env();
    let host = Arc::new(PlayerHost::new(Arc::new(e.player_audio.clone()), None));
    let h = host.clone();
    e.editor
        .set_before_play(Arc::new(move || h.pause_current()));
    // Editor first.
    let ed = crate::ipc::do_open_editor(
        &e.editor,
        &e.repo,
        &crate::tempo_store::FileTempoStore,
        PRACTICE,
        Arc::new(|_| {}),
    )
    .unwrap();
    assert_eq!(ed.id, PRACTICE);
    do_open_player(&host, &e.repo, PRACTICE, Arc::new(|_| {})).unwrap();
    crate::ipc::do_editor_play(&e.editor, PRACTICE).unwrap();
    assert!(e.editor.with(|m| m.current()).unwrap().transport.playing);
    // Player Play stops the Editor.
    let t = do_player_play(&host, &e.editor, PRACTICE).unwrap();
    assert!(t.playing);
    let es = e.editor.with(|m| m.current()).unwrap();
    assert!(!es.transport.playing);
    assert_eq!(es.transport.position_ms, 0);
    // Editor Play pauses the Player.
    crate::ipc::do_editor_play(&e.editor, PRACTICE).unwrap();
    assert!(!host.with(|m| m.current()).unwrap().transport.playing);
    assert!(e.editor.with(|m| m.current()).unwrap().transport.playing);
}

#[test]
fn shutdown_pauses_closes_and_saves_the_position() {
    let e = env();
    open(&e, PRACTICE).unwrap();
    do_player_play(&e.host, &e.editor, PRACTICE).unwrap();
    e.host
        .with(|m| m.seek(PRACTICE, 1200, Instant::now()))
        .unwrap();
    e.host.shutdown(Duration::from_secs(2));
    assert!(e.host.with(|m| m.current()).is_none());
    assert!(!e.player_audio.is_open());
    let (st, _, _) = player_state::load(state_path(&e, PRACTICE).parent().unwrap());
    assert!(st.position_ms >= 1000, "{}", st.position_ms);
}

#[test]
fn tick_runs_without_a_session_and_with_one() {
    let e = env();
    e.host.tick(Instant::now());
    open(&e, PRACTICE).unwrap();
    e.host.tick(Instant::now());
}

#[test]
fn tempo_store_flushes_on_load_and_releases_on_replace() {
    use crate::tempo_map::{SectionMeta, Segment, TempoMap};
    use crate::tempo_store::TempoStore;
    let e = env();
    let host = Arc::new(PlayerHost::new(Arc::new(e.player_audio.clone()), None));
    let store = PlayerTempoStore::new(host.clone());
    let sink: crate::player::EventSink = Arc::new(|_| {});
    do_open_player(&host, &e.repo, PRACTICE, sink).unwrap();
    let dir = state_path(&e, PRACTICE).parent().unwrap().to_path_buf();
    host.with(|m| m.seek(PRACTICE, 3000, Instant::now()))
        .unwrap();
    assert!(!state_path(&e, PRACTICE).exists());
    store.load(PRACTICE, &dir).unwrap();
    assert!(
        state_path(&e, PRACTICE).exists(),
        "load flushed the dirty session"
    );
    assert!(host.with(|m| m.is_open(PRACTICE)), "and left it open");

    host.with(|m| m.seek(PRACTICE, 5000, Instant::now()))
        .unwrap();
    let map = TempoMap {
        beats_per_bar: 4,
        segments: vec![Segment {
            start_ms: 0.0,
            bpm: 90.0,
            detected_ms: None,
            on_beat: false,
            meta: SectionMeta::default(),
            found_ms: None,
        }],
    };
    store.replace(PRACTICE, &dir, &|_| Ok(map.clone())).unwrap();
    assert!(!host.with(|m| m.is_open(PRACTICE)));
    let st = player_state::load(&dir).0;
    assert_eq!(st.position_ms, 5000);
    assert_eq!(st.tempo, map);
}

/// QA: M1 at the IPC boundary. A start that went out in the JSON snapshot comes back in a JSON
/// `TempoAction` and must be accepted by every section action, at non-dyadic positions.
#[test]
fn qa_json_roundtrip_starts_are_accepted_by_every_section_action() {
    let e = env();
    open(&e, PRACTICE).unwrap();
    do_player_tempo(&e.host, PRACTICE, TempoAction::SetBpm { bpm: 93.0 }).unwrap();
    let act = |j: String| serde_json::from_str::<TempoAction>(&j).unwrap();
    for n in 0..12 {
        let pos = 1777.3 + n as f64 * 1234.567 + 60000.0 / 93.0 * 0.123;
        let s = do_player_tempo(
            &e.host,
            PRACTICE,
            TempoAction::AddChange {
                position: pos,
                bpm: 100.0,
            },
        )
        .unwrap();
        // what the front end sees: the snapshot as JSON text
        let text = serde_json::to_string(&s).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let segs = v["tempo"]["segments"].as_array().unwrap();
        let index = segs
            .iter()
            .position(|g| (g["start_ms"].as_f64().unwrap() - pos).abs() < 40.0)
            .unwrap();
        assert!(index >= 1);
        // the raw number text, as the browser would echo it back
        let raw = segs[index]["start_ms"].to_string();
        let a = |kind: &str, extra: &str| {
            act(format!(
                r#"{{"kind":"{kind}","index":{index},"at":{raw}{extra}}}"#
            ))
        };
        let ok = |t: TempoAction, what: &str| {
            do_player_tempo(&e.host, PRACTICE, t)
                .unwrap_or_else(|er| panic!("{what} at {raw} (n={n}): {er}"))
        };
        ok(a("section-bpm", r#","bpm":110"#), "section-bpm");
        ok(a("scale-section", r#","factor":"double""#), "scale-section");
        ok(
            a("scale-section", r#","factor":"halve""#),
            "scale-section halve",
        );
        ok(a("move-change", r#","steps":1"#), "move-change");
        // the move changed the start; re-read it from JSON again, then remove
        let v: serde_json::Value =
            serde_json::to_value(e.host.with(|m| m.snapshot(PRACTICE)).unwrap()).unwrap();
        let segs = v["tempo"]["segments"].as_array().unwrap();
        let moved = segs
            .iter()
            .position(|g| {
                g["start_ms"].as_f64().unwrap() > pos + 1.0 && g["bpm"].as_f64() != Some(93.0)
            })
            .unwrap_or(index);
        let raw2 = segs[moved]["start_ms"].to_string();
        let t = act(format!(
            r#"{{"kind":"remove-change","index":{moved},"at":{raw2}}}"#
        ));
        let after = ok(t, "remove-change");
        assert_eq!(after.tempo.segments.len(), segs.len() - 1);
    }
}

// ---- the first beat (gui-first-beat) ----

const NOISY: &str = "0199c0a0-0000-7000-8000-0000000005f1";

/// Seeds a plain backing track (`audio` = the noisy-intro fixture, plus the stem `x` when asked) with the given
/// `player.json` (none: no file).
fn seed_noisy(e: &Env, player: Option<serde_json::Value>, with_stem: bool) {
    let dir = e.dir.path().join("lib/tracks").join(NOISY);
    std::fs::create_dir_all(&dir).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::copy(
        fixtures.join("first-beat/noisy-intro.flac"),
        dir.join("audio.flac"),
    )
    .unwrap();
    let mut stems = serde_json::json!([]);
    if with_stem {
        std::fs::create_dir_all(dir.join("stems")).unwrap();
        std::fs::copy(
            fixtures.join(
                "library-player/tracks/0199c0a0-0000-7000-8000-000000000301/stems/guitar.flac",
            ),
            dir.join("stems/x.flac"),
        )
        .unwrap();
        stems = serde_json::json!([{"name": "x", "file": "stems/x.flac"}]);
    }
    let track = serde_json::json!({
        "schema_version": 2, "id": NOISY, "type": "backing", "band": "B", "album": "A",
        "title": "Noisy", "composers": [], "year": null, "source_url": null, "copyright": null,
        "audio": "audio.flac", "original": null, "stems": stems, "stem_model": null,
        "tablatures": [], "imported": "2026-10-07T10:00:00Z", "modified": "2026-10-07T10:00:00Z"
    });
    std::fs::write(dir.join("track.json"), track.to_string()).unwrap();
    if let Some(p) = player {
        std::fs::write(dir.join("player.json"), p.to_string()).unwrap();
    }
}

fn player_json(start: f64, found: Option<f64>, source: &str, schema: u32) -> serde_json::Value {
    let mut first = serde_json::json!({"start_ms": start, "bpm": 120.0});
    if let Some(f) = found {
        first["found_ms"] = f.into();
    }
    serde_json::json!({
        "schema_version": schema, "source": source, "position_ms": 0,
        "tempo": {"beats_per_bar": 4, "segments": [first]},
        "speed": 1.0, "loops": [], "current_loop": null,
    })
}

fn first_of(s: &PlayerSnapshot) -> (f64, Option<f64>) {
    let g = &s.tempo.segments[0];
    (g.start_ms, g.found_ms)
}

#[test]
fn open_finds_the_start_once_and_find_start_repeats_it() {
    let e = env();
    seed_noisy(&e, Some(player_json(0.0, None, "audio", 7)), false);
    let snap = open(&e, NOISY).unwrap();
    let (start, found) = first_of(&snap);
    assert!((start - 1200.0).abs() < 10.0, "{start}");
    assert_eq!(found, Some(start));
    do_close_player(&e.host);
    let saved = player_state::load(state_path(&e, NOISY).parent().unwrap()).0;
    assert_eq!(saved.tempo.segments[0].found_ms, Some(start));

    // moved by hand: a second open does not run again
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(state_path(&e, NOISY)).unwrap()).unwrap();
    v["tempo"]["segments"][0]["start_ms"] = 1300.0.into();
    std::fs::write(state_path(&e, NOISY), v.to_string()).unwrap();
    let snap = open(&e, NOISY).unwrap();
    assert_eq!(first_of(&snap).0, 1300.0);

    // the button moves it back, even though it is set
    let snap = do_player_tempo(&e.host, NOISY, TempoAction::FindStart).unwrap();
    assert!((first_of(&snap).0 - 1200.0).abs() < 10.0);
}

#[test]
fn open_leaves_an_owner_set_start_and_find_start_moves_it() {
    let e = env();
    seed_noisy(&e, Some(player_json(500.0, None, "audio", 7)), false);
    let snap = open(&e, NOISY).unwrap();
    assert_eq!(first_of(&snap), (500.0, None));
    let snap = do_player_tempo(&e.host, NOISY, TempoAction::FindStart).unwrap();
    assert!((first_of(&snap).0 - 1200.0).abs() < 10.0);
}

#[test]
fn find_start_after_moving_the_first_bar_resets_the_offset() {
    let e = env();
    seed_noisy(&e, Some(player_json(0.0, None, "audio", 7)), false);
    let snap = open(&e, NOISY).unwrap();
    let found = first_of(&snap).0;
    let moved = do_player_tempo(
        &e.host,
        NOISY,
        TempoAction::MoveChange {
            index: 0,
            at: found,
            steps: 64,
        },
    )
    .unwrap();
    assert!(first_of(&moved).0 > found + 400.0);
    assert_eq!(first_of(&moved).1, Some(found));
    let back = do_player_tempo(&e.host, NOISY, TempoAction::FindStart).unwrap();
    assert!((first_of(&back).0 - 1200.0).abs() < 10.0);
    assert_eq!(first_of(&back).1, Some(first_of(&back).0));
}

#[test]
fn no_tempo_runs_nothing_and_find_start_asks_for_a_bpm() {
    let e = env();
    open(&e, PRACTICE).unwrap();
    let snap = e.host.with(|m| m.snapshot(PRACTICE)).unwrap();
    assert!(snap.tempo.segments.is_empty());
    let err = do_player_tempo(&e.host, PRACTICE, TempoAction::FindStart).unwrap_err();
    assert_eq!(err, "Type a BPM first");
}

#[test]
fn music_from_zero_is_placed_at_zero_and_remembered() {
    let e = env();
    let dir = state_path(&e, PRACTICE).parent().unwrap().to_path_buf();
    std::fs::write(
        dir.join("player.json"),
        player_json(0.0, None, "backing:backing", 7).to_string(),
    )
    .unwrap();
    let snap = open(&e, PRACTICE).unwrap();
    assert_eq!(first_of(&snap), (0.0, Some(0.0)));
    assert_eq!(snap.transport.position_ms, 0);
}

#[test]
fn the_backing_is_analysed_while_a_stem_is_loaded() {
    let e = env();
    seed_noisy(&e, Some(player_json(0.0, None, "stem:x", 7)), true);
    let snap = open(&e, NOISY).unwrap();
    assert_eq!(snap.source, "stem:x");
    // the stem has music from 0; the backing's intro puts the start at ~1200
    assert!(
        (first_of(&snap).0 - 1200.0).abs() < 10.0,
        "{:?}",
        first_of(&snap)
    );
    let again = do_player_tempo(&e.host, NOISY, TempoAction::FindStart).unwrap();
    assert!((first_of(&again).0 - 1200.0).abs() < 10.0);
}

#[test]
fn a_newer_player_json_runs_nothing() {
    let e = env();
    seed_noisy(&e, Some(player_json(0.0, None, "audio", 8)), false);
    let snap = open(&e, NOISY).unwrap();
    // read-only default state: the newer file's tempo is not read, nothing is placed
    assert!(snap.tempo.segments.is_empty());
}

#[test]
fn no_room_for_the_first_beat_does_not_fail_the_open() {
    let e = env();
    // the second section starts less than one beat after 0
    let mut p = player_json(0.0, None, "audio", 7);
    p["tempo"]["segments"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"start_ms": 300.0, "bpm": 120.0}));
    seed_noisy(&e, Some(p), false);
    let snap = open(&e, NOISY).unwrap();
    assert_eq!(first_of(&snap), (0.0, None));
}

// ------------------------------------------------------------------ Detect BPM

use crate::player_source::Pcm;
use crate::section_bpm::ResultKind;
use crate::test_server::TestServer;

const WITH_TEMPO: &str = "0199c0a0-0000-7000-8000-000000000304";
const POLL: Duration = Duration::from_millis(50);

type Seen = Arc<Mutex<Vec<PlayerEvent>>>;

/// Track 304 with a 100 BPM section at 500 and a 120 BPM one at 17 800, opened with an event
/// collector.
fn detect_env() -> (Env, Seen) {
    let e = env();
    let p = state_path(&e, WITH_TEMPO);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["tempo"]["segments"] = serde_json::json!([
        {"start_ms": 500, "bpm": 100, "found_ms": 500},
        {"start_ms": 17800, "bpm": 120, "detected_ms": 17800}
    ]);
    std::fs::write(&p, v.to_string()).unwrap();
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let s = seen.clone();
    do_open_player(
        &e.host,
        &e.repo,
        WITH_TEMPO,
        Arc::new(move |ev| s.lock().unwrap().push(ev)),
    )
    .unwrap();
    (e, seen)
}

fn decode_source(e: &Env, file: &str) -> Pcm {
    let f = e.dir.path().join("lib/tracks").join(WITH_TEMPO).join(file);
    player_source::decode(&f, None, &AtomicBool::new(false), &mut |_, _| {}).unwrap()
}

/// Ticks the host every 20 ms until a `bpm-detected` event (at most 10 s).
fn wait_detected(e: &Env, seen: &Seen) -> crate::section_bpm::BpmResult {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        e.host.tick(Instant::now());
        for ev in seen.lock().unwrap().iter() {
            if let PlayerEvent::BpmDetected { result, .. } = ev {
                return result.clone();
            }
        }
        assert!(Instant::now() < end, "no bpm-detected event");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn detect_at(e: &Env, url: &str, ms: u64) -> Result<PlayerSnapshot, String> {
    e.host
        .with(|m| m.seek(WITH_TEMPO, ms, Instant::now()))
        .unwrap();
    do_player_detect_bpm(&e.host, url.into(), POLL, WITH_TEMPO, 0, 500.0)
}

/// The piece the stub tracker saw: its samples and the source slice must be equal.
fn assert_sent_is(server: &TestServer, pcm: &Pcm, from_ms: f64, frames: i64) {
    let bytes = std::fs::read(server.outer.path().join("work/stub-tracker-last.flac")).unwrap();
    let mut r = claxon::FlacReader::new(&bytes[..]).unwrap();
    let got: Vec<i32> = r.samples().map(|s| s.unwrap()).collect();
    let ch = pcm.channels as usize;
    let from = (from_ms * f64::from(pcm.rate) / 1000.0).round() as usize;
    let n = got.len() / ch;
    assert!((n as i64 - frames).abs() <= 1, "{n} frames, want {frames}");
    let want: Vec<i32> = pcm.samples[from * ch..(from + n) * ch]
        .iter()
        .map(|&s| i32::from(s))
        .collect();
    assert_eq!(got, want, "the sent audio is the slice of the source");
}

#[test]
fn detect_bpm_sends_the_playhead_piece_of_the_selected_source_and_applies_it() {
    let server = TestServer::start_beats("bpm:93.4", &[]);
    let (e, seen) = detect_env();
    let backing = decode_source(&e, "backings/backing.flac");
    do_player_select_source(&e.host, WITH_TEMPO, "backing:backing").unwrap();

    // playhead 10 500: 3 bars of 2.4 s, the backing
    let snap = detect_at(&e, &server.url, 10500).unwrap();
    assert!(snap.bpm_detect.is_some());
    let r = wait_detected(&e, &seen);
    assert_eq!((r.outcome, r.new_bpm), (ResultKind::Applied, Some(93.4)));
    assert_sent_is(&server, &backing, 10500.0, 158_760);
    let snap = e.host.with(|m| m.snapshot(WITH_TEMPO)).unwrap();
    let bpms: Vec<f64> = snap.tempo.segments.iter().map(|g| g.bpm).collect();
    assert_eq!(bpms, vec![93.4, 120.0]);
    assert!(snap.bpm_detect.is_none());
    do_close_player(&e.host);
    let (st, _, _) = player_state::load(state_path(&e, WITH_TEMPO).parent().unwrap());
    let starts: Vec<(f64, f64)> = st
        .tempo
        .segments
        .iter()
        .map(|g| (g.start_ms, g.bpm))
        .collect();
    assert_eq!(starts, vec![(500.0, 93.4), (17800.0, 120.0)]);
}

#[test]
fn detect_bpm_uses_the_selected_source_and_stops_at_the_section_end() {
    let server = TestServer::start_beats("bpm:100", &[]);
    let (e, seen) = detect_env();
    let guitar = decode_source(&e, "stems/guitar.flac");
    do_player_select_source(&e.host, WITH_TEMPO, "stem:guitar").unwrap();
    // 3 s to the next section: shorter than 3 bars, longer than 1
    detect_at(&e, &server.url, 14800).unwrap();
    wait_detected(&e, &seen);
    assert_sent_is(&server, &guitar, 14800.0, 66_150);

    // 800 ms before the end of the section: less than a bar, no server call
    let posts = |s: &TestServer| {
        s.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.contains("POST /v1/beats"))
            .count()
    };
    let before = posts(&server);
    let err = detect_at(&e, &server.url, 17000).unwrap_err();
    assert!(err.starts_with("Less than 1 bar"), "{err}");
    assert_eq!(posts(&server), before);
    assert!(e
        .host
        .with(|m| m.snapshot(WITH_TEMPO))
        .unwrap()
        .bpm_detect
        .is_none());
}

#[test]
fn detect_bpm_cancel_and_shutdown_stop_the_run_and_delete_the_server_job() {
    let server = TestServer::start_beats("slow-bpm:120", &["--beat-timeout-ms", "20000"]);
    let jobs = server.outer.path().join("work/jobs");
    let count = || std::fs::read_dir(&jobs).map(|d| d.count()).unwrap_or(0);
    let wait = |want_some: bool| {
        let end = Instant::now() + Duration::from_secs(10);
        while (count() > 0) != want_some {
            assert!(Instant::now() < end, "jobs on the server: {}", count());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let (e, seen) = detect_env();
    detect_at(&e, &server.url, 2000).unwrap();
    wait(true);
    let snap = do_player_cancel_detect(&e.host, WITH_TEMPO).unwrap();
    assert!(snap.bpm_detect.is_none());
    wait(false);

    detect_at(&e, &server.url, 2000).unwrap();
    wait(true);
    e.host.shutdown(Duration::from_secs(2));
    wait(false);
    e.host.tick(Instant::now());
    assert!(
        !seen
            .lock()
            .unwrap()
            .iter()
            .any(|ev| matches!(ev, PlayerEvent::BpmDetected { .. })),
        "a cancelled run reports nothing"
    );
}

#[test]
fn bookmark_json_matches_the_typescript_types() {
    let act = |j: &str| serde_json::from_str::<BookmarkEdit>(j);
    let set = |ms| BookmarkEdit::Set { n: 3, ms };
    assert_eq!(act(r#"{"kind":"set","n":3,"ms":null}"#).unwrap(), set(None));
    assert_eq!(
        act(r#"{"kind":"set","n":3,"ms":1500.5}"#).unwrap(),
        set(Some(1500.5))
    );
    assert_eq!(
        act(r#"{"kind":"delete","n":0}"#).unwrap(),
        BookmarkEdit::Delete { n: 0 }
    );
    assert!(act(r#"{"kind":"jump","n":3}"#).is_err());

    let e = env();
    open(&e, PRACTICE).unwrap();
    let run = |j: &str| {
        e.host
            .with(|m| m.bookmark(PRACTICE, act(j).unwrap(), Instant::now()))
    };
    let err = run(r#"{"kind":"set","n":10,"ms":1}"#).unwrap_err();
    assert_eq!(err, "There are ten bookmarks, 0 to 9");
    let snap = run(r#"{"kind":"set","n":3,"ms":1500.5}"#).unwrap();
    assert_eq!(
        serde_json::to_value(&snap).unwrap()["bookmarks"],
        serde_json::json!([{"n": 3, "ms": 1500.5}])
    );
}
