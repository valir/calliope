//! Player GUI end-to-end tests. They need an X display and are run with:
//! `npm run test:gui` (or
//! `cargo test --features e2e-hooks --test gui_player_e2e -- --ignored --test-threads=1`).
//!
//! Every test works on a copy of `tests/fixtures/library-player` under `target/gui-e2e/<test>/`.
//! The audio goes to the capturing fake backend (a float32 WAV that the tests analyse); the
//! real sound device is never opened. Without the `e2e-hooks` feature the whole file is
//! compiled out (and `start_player` asserts it too).
//!
//! The window is floated at 1280x800 and the track tree is collapsed (Ctrl+L) after a track is
//! picked, which gives the control bar a fixed layout; the coordinates below were read from
//! screenshots of that layout.
#![cfg(feature = "e2e-hooks")]

mod common;

use common::*;
use serde_json::Value;
use std::time::{Duration, Instant};

fn ready() -> bool {
    have_display() && have("xdotool") && have("i3-msg")
}

// Positions in the floated 1280x800 window with the tree collapsed.
const BLANK: (i32, i32) = (356, 47); // the "Play:" label: a click there only removes the focus
const TRIGGER: (i32, i32) = (555, 47);
const ITEM_X: i32 = 500;
const ITEM_Y: [i32; 4] = [113, 167, 221, 275]; // Backing, Original mix, Vocals, Guitar
const BPM: (i32, i32) = (534, 287);
const PLAY: (i32, i32) = (585, 629);
const TO_START: (i32, i32) = (398, 629);
const FF: (i32, i32) = (672, 629);
const TIME: (i32, i32) = (777, 628);
// Speed group (the Playback pane's second line) and the Loops group's training button ("Train...").
const SPEED_MINUS: (i32, i32) = (451, 696);
const SPEED_BOX: (i32, i32) = (528, 696);
const SPEED_PLUS: (i32, i32) = (633, 696);
const SPEED_RESET: (i32, i32) = (713, 696);
const TRAIN_OPEN: (i32, i32) = (689, 530);
const TRAIN_OPEN_1024: (i32, i32) = (689, 159); // 1024x640, tree shown, the Player pane scrolled to its end
                                                // Loops group: the label, `+`, `>` and `<` (row 1), Play, Loop On and Count-In (row 2).
const LOOP_ADD: (i32, i32) = (504, 467);
const LOOP_NEXT: (i32, i32) = (697, 467);
const MARK_START: (i32, i32) = (770, 467);
const MARK_END: (i32, i32) = (1219, 467);
const LOOP_PLAY: (i32, i32) = (384, 530);
const LOOP_ON: (i32, i32) = (476, 530);
const LOOP_COUNT_IN: (i32, i32) = (585, 530);
// The Sections group (title row: BPM, name box, the Start offset field, Find start and Detect BPM; second
// row: eight buttons (+ - x2 /2 Prev |< >| Next), Click and Count In, the status), the waveform (section 0 | the change bar at 8500 ms | section 1) and its labels.
const SEC_NAME: (i32, i32) = (708, 287);
const SEC_ADD: (i32, i32) = (373, 341);
const SEC_REMOVE: (i32, i32) = (429, 341);
const SEC_DOUBLE: (i32, i32) = (485, 341);
const SEC_PREV: (i32, i32) = (598, 341);
const SEC_START: (i32, i32) = (654, 341);
const SEC_END: (i32, i32) = (710, 341);
const SEC_NEXT: (i32, i32) = (767, 341);
const SEC_CLICK: (i32, i32) = (836, 341);
const SEC_COUNT_IN: (i32, i32) = (933, 341);
const SEC_OFFSET: (i32, i32) = (881, 287);
const WAVE_BAR: (i32, i32) = (729, 198);
const WAVE_SECTION0: (i32, i32) = (450, 198);
const WAVE_SECTION1: (i32, i32) = (1000, 198);
const WAVE_LABEL0: (i32, i32) = (370, 232);
const REW: (i32, i32) = (489, 629);
const FIND_START: (i32, i32) = (1092, 287);
const SEC_DETECT: (i32, i32) = (1195, 287);
const SEC_HALVE: (i32, i32) = (542, 341);

fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

fn ms(m: u64) {
    std::thread::sleep(Duration::from_millis(m));
}

fn finish(app: &App) {
    app.no_csp_violation();
    app.assert_no_real_audio();
}

fn at(app: &App, wid: &str, p: (i32, i32)) {
    app.click(wid, p.0, p.1);
}

/// Types `text` into the field at `p` (replacing its content) and presses Enter.
fn enter(app: &App, wid: &str, p: (i32, i32), text: &str) {
    at(app, wid, p);
    app.key(wid, "ctrl+a");
    app.typ(wid, text);
    app.key(wid, "Return");
}

/// Picks a track through the search box (the tree is expanded for that), waits for the Player to
/// become active or inactive, and collapses the tree again. Returns that log line.
fn pick(app: &mut App, wid: &str, collapsed: &mut bool, query: &str, id: &str) -> String {
    if *collapsed {
        app.key(wid, "ctrl+l");
        app.wait_contains("player tree collapsed=false");
        *collapsed = false;
    }
    app.key(wid, "ctrl+f ctrl+a");
    app.typ(wid, query);
    settle();
    app.key(wid, "Down Down Down Return");
    app.wait_line(
        |l| l.trim_end().ends_with(&format!("select id={id}")),
        secs(10),
    );
    let l = app.wait_line(
        |l| l.contains("player active") || l.contains("player inactive"),
        secs(20),
    );
    app.key(wid, "ctrl+l");
    app.wait_contains("player tree collapsed=true");
    *collapsed = true;
    settle();
    l
}

fn choose_source(app: &App, wid: &str, index: usize) {
    at(app, wid, TRIGGER);
    ms(500);
    app.click(wid, ITEM_X, ITEM_Y[index]);
}

/// Waits (up to 4 s) until `player.json` of `id` satisfies `ok`; returns it.
fn wait_json(dirs: &Dirs, id: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + secs(4);
    loop {
        if let Ok(b) = std::fs::read(dirs.player_json(id)) {
            if let Ok(v) = serde_json::from_slice::<Value>(&b) {
                if ok(&v) {
                    return v;
                }
            }
        }
        assert!(
            Instant::now() < end,
            "player.json of {id} did not reach the expected state"
        );
        ms(100);
    }
}

/// A place in the capture: its length and how many streams were opened so far (a new stream
/// starts a new file).
fn mark(app: &App, cap: &std::path::Path) -> (usize, usize) {
    (capture_len(cap), app.count("audio backend=capture"))
}

/// What was captured since `m`.
fn since(app: &App, cap: &std::path::Path, m: (usize, usize)) -> Vec<f32> {
    capture_from(
        cap,
        if app.count("audio backend=capture") == m.1 {
            m.0
        } else {
            0
        },
    )
}

fn position_of(line: &str) -> i64 {
    field(line, "position").parse().unwrap()
}

fn transport(app: &mut App, playing: bool) -> String {
    app.wait_line(
        |l| l.contains(&format!("calliope: player transport playing={playing}")),
        secs(15),
    )
}

#[test]
#[ignore]
fn source_and_tree() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_source_and_tree");
    let (mut app, wid) = start_player(&dirs);
    assert!(
        app.count("player inactive id=none") >= 1,
        "nothing selected: inactive"
    );
    shot("player-inactive");

    // A track with stems only starts on its first stem at position 0.
    app.key(&wid, "ctrl+f ctrl+a");
    app.typ(&wid, "stems only");
    settle();
    app.key(&wid, "Down Down Down Return");
    let l = app.wait_line(|l| l.contains("player active"), secs(20));
    assert_eq!(field(&l, "source"), "stem:bass", "{l}");
    assert_eq!(field(&l, "position"), "0", "{l}");
    assert_eq!(field(&l, "id"), PL_STEMS, "{l}");

    app.key(&wid, "ctrl+l");
    app.wait_contains("player tree collapsed=true");
    settle();
    shot("player-tree-collapsed");
    app.key(&wid, "ctrl+l");
    app.wait_contains("player tree collapsed=false");

    // A track with a backing opens on it, with the backing, the original and two stems listed.
    app.key(&wid, "ctrl+f ctrl+a");
    app.typ(&wid, "practice song");
    settle();
    app.key(&wid, "Down Down Down Return");
    let l = app.wait_line(|l| l.contains("player active"), secs(20));
    assert_eq!(field(&l, "source"), "backing:backing", "{l}");
    assert_eq!(field(&l, "sources"), "4", "{l}");
    settle();
    shot("player-tree-shown");
    finish(&app);
}

#[test]
#[ignore]
fn play_and_change_source() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_play_source");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let cap = dirs.capture();

    // The backing (330 Hz) plays.
    let start = mark(&app, &cap);
    at(&app, &wid, PLAY);
    app.wait_contains("audio backend=capture");
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(2000);
    let heard = since(&app, &cap, start);
    let (p330, p660) = (
        tone_power(&heard, rate, 330.0),
        tone_power(&heard, rate, 660.0),
    );
    assert!(db(p330, p660) > 40.0, "backing: 330={p330} 660={p660}");
    shot("player-playing");

    // Choosing Guitar while playing stops the playback and keeps the position.
    app.skip_seen();
    choose_source(&app, &wid, 3);
    transport(&mut app, false);
    app.wait_contains("player source key=stem:guitar");
    let v = wait_json(&dirs, PL_PRACTICE, |v| v["source"] == "stem:guitar");
    let pos = v["position_ms"].as_i64().unwrap();
    assert!((1500..4000).contains(&pos), "saved position {pos}");

    // Playing again (Space, with the focus off the controls) plays the guitar (660 Hz).
    ms(800);
    at(&app, &wid, BLANK);
    ms(300);
    let start = mark(&app, &cap);
    app.skip_seen();
    app.key(&wid, "space");
    let l = app.wait_contains("player play position=");
    assert!((position_of(&l) - pos).abs() < 300, "{l} vs {pos}");
    ms(1500);
    let heard = since(&app, &cap, start);
    let (p330, p660) = (
        tone_power(&heard, rate, 330.0),
        tone_power(&heard, rate, 660.0),
    );
    assert!(db(p660, p330) > 40.0, "guitar: 330={p330} 660={p660}");

    // Pause: the position is stable.
    app.key(&wid, "space");
    let l = app.wait_contains("player pause position=");
    let paused = position_of(&l);
    assert!(paused > pos + 1000, "{paused} vs {pos}");
    let n = app.count("player transport");
    ms(1200);
    assert_eq!(
        app.count("player transport"),
        n,
        "the position moved while paused"
    );
    assert_eq!(
        app.count("player seek"),
        0,
        "playing or pausing caused a seek"
    );

    // Clicking the position slider seeks (its middle is about 10 s of the 20 s).
    app.click(&wid, 1053, 628); // the position slider
    let l = app.wait_contains("calliope-ui: player seek position=");
    assert!((8500..11500).contains(&position_of(&l)), "{l}");
    finish(&app);
}

#[test]
#[ignore]
fn tempo_metronome_count_in() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_tempo_metronome");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let cap = dirs.capture();

    // Position 1.0 s, then 120 BPM there: one tempo segment starting at 1000 ms.
    enter(&app, &wid, TIME, "0:01.0");
    app.wait_contains("player seek position=1000");
    enter(&app, &wid, BPM, "120");
    let l = app.wait_contains("calliope-ui: player bpm value=120");
    assert_eq!(position_of(&l), 1000, "{l}");
    let v = wait_json(&dirs, PL_PRACTICE, |v| {
        v["tempo"]["segments"]
            .as_array()
            .is_some_and(|s| s.len() == 1)
    });
    assert_eq!(
        v["tempo"]["segments"][0]["start_ms"].as_f64(),
        Some(1000.0),
        "{v}"
    );
    assert_eq!(
        v["tempo"]["segments"][0]["bpm"].as_f64(),
        Some(120.0),
        "{v}"
    );

    assert_eq!(
        v["tempo"]["segments"][0]["metronome"].as_bool(),
        Some(false),
        "a new section starts with Click off: {v}"
    );

    // Click off: two seconds of playing from 1.2 s (a beat is at 1.5 s) have no click. The tone's own
    // start shows as an onset in the first 50 ms.
    enter(&app, &wid, TIME, "0:01.2");
    app.wait_contains("player seek position=1200");
    let start = mark(&app, &cap);
    at(&app, &wid, PLAY);
    app.wait_contains("audio backend=capture");
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(2000);
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");
    let heard = since(&app, &cap, start);
    let on: Vec<f64> = click_onsets_ms(&heard, rate)
        .into_iter()
        .filter(|t| *t > 50.0)
        .collect();
    assert!(on.is_empty(), "clicks with Click off: {on:?}");

    // Click on: clicks every 500 ms.
    at(&app, &wid, SEC_CLICK);
    app.wait_contains("player section flags index=0 metronome=true count_in=false");
    enter(&app, &wid, TIME, "0:01.0");
    app.wait_line(|l| l.contains("player seek position=1000"), secs(10));
    let start = mark(&app, &cap);
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    ms(3000);
    shot("player-metronome");
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");
    let heard = since(&app, &cap, start);
    let on = click_onsets_ms(&heard, rate);
    assert!(on.len() >= 5, "click onsets: {on:?}");
    for w in on.windows(2) {
        assert!(
            (w[1] - w[0] - 500.0).abs() <= 5.0,
            "clicks are not 500 ms apart: {on:?}"
        );
    }

    // Count-in with the guitar: Click (on until now) off and Count In on in section 1, so the only clicks are
    // the six ticks (0, 500, 1000, 1250, 1500, 1750 ms), then the tone after 2000 ms.
    choose_source(&app, &wid, 3);
    app.wait_contains("player source key=stem:guitar");
    at(&app, &wid, SEC_CLICK);
    app.wait_contains("player section flags index=0 metronome=false count_in=false");
    at(&app, &wid, SEC_COUNT_IN);
    app.wait_contains("player section flags index=0 metronome=false count_in=true");
    enter(&app, &wid, TIME, "0:01.0");
    app.wait_line(|l| l.contains("player seek position=1000"), secs(10));
    let start = mark(&app, &cap);
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    ms(300);
    shot("player-count-in");
    ms(3200);
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");
    let heard = since(&app, &cap, start);
    let clicks = click_onsets_ms(&heard, rate);
    assert_eq!(clicks.len(), 6, "count-in clicks: {clicks:?}");
    for (w, gap) in clicks.windows(2).zip([500.0, 500.0, 250.0, 250.0, 250.0]) {
        assert!((w[1] - w[0] - gap).abs() <= 10.0, "{clicks:?}");
    }
    let tone = tone_start_ms(&heard, rate, 660.0).expect("the guitar starts");
    assert!(
        (tone - clicks[0] - 2000.0).abs() <= 10.0,
        "the tone starts at {tone} ms, the first click at {} ms",
        clicks[0]
    );
    finish(&app);
}

const SECTIONS_FIXTURE: &str = r#"{"schema_version":5,"tempo":{"beats_per_bar":4,"segments":[
    {"start_ms":500,"bpm":120},{"start_ms":8500,"bpm":93,"detected_ms":8500}]}}"#;

/// The backend's line for a moved change (the frontend logs its own after the answer).
fn moved(app: &mut App) -> String {
    app.wait_line(
        |l| l.contains("calliope: player section move") && l.contains("applied="),
        secs(10),
    )
}

/// The segment starts of a `player sections ...` line.
fn starts_of(line: &str) -> Vec<f64> {
    field(line, "starts")
        .split(',')
        .map(|s| s.parse().unwrap())
        .collect()
}

fn change_start(v: &Value, i: usize) -> f64 {
    v["tempo"]["segments"][i]["start_ms"].as_f64().unwrap()
}

/// Editing the sections of a detected tempo map in the Player: drag and key a change, retype a
/// BPM, double one while it plays (the clicks follow, nothing stops), add and remove, restart.
#[test]
#[ignore]
fn player_tempo_sections() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_tempo_sections");
    std::fs::write(dirs.player_json(PL_PRACTICE), SECTIONS_FIXTURE).unwrap();
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let cap = dirs.capture();

    // 1. The detected map is shown.
    assert_eq!(
        app.count("player sections segments=2 bpm=120,93 starts=500,8500"),
        1
    );
    shot("player-sections");

    // 2. Drag the change bar far right: it stops 4 beats (256 steps) from where it was detected.
    app.drag(&wid, WAVE_BAR.0, 1250, WAVE_BAR.1, || ());
    let l = moved(&mut app);
    assert_eq!(field(&l, "applied"), "256", "{l}");
    let v = wait_json(&dirs, PL_PRACTICE, |v| change_start(v, 1) == 10500.0);
    assert_eq!(v["schema_version"], 7, "{v}");
    assert_eq!(
        v["tempo"]["segments"][1]["detected_ms"].as_f64(),
        Some(8500.0),
        "{v}"
    );

    // 3. The waveform has the focus: Left moves it one step back.
    app.key(&wid, "Left");
    let l = moved(&mut app);
    assert_eq!(field(&l, "applied"), "255", "{l}");

    // 4. Click the first label, type 110; the overlay is shown before Enter.
    at(&app, &wid, WAVE_LABEL0);
    ms(300);
    app.key(&wid, "ctrl+a");
    app.typ(&wid, "110");
    ms(200);
    shot("player-section-bpm");
    app.key(&wid, "Return");
    app.wait_contains("player sections segments=2 bpm=110,93");

    // 5. Section 1 is the target; double it while its clicks play.
    at(&app, &wid, WAVE_SECTION1);
    enter(&app, &wid, TIME, "0:11.0");
    app.wait_contains("player seek position=11000");
    let start = mark(&app, &cap);
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("audio backend=capture");
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(1000);
    at(&app, &wid, SEC_DOUBLE);
    let l = app.wait_contains("player sections segments=2 bpm=110,186");
    let doubled = starts_of(&l);
    ms(1500);
    let between: Vec<String> = app
        .all_lines()
        .into_iter()
        .filter(|l| l.contains("player pause") || l.contains("player play"))
        .collect();
    assert_eq!(
        between.len(),
        1,
        "playback stopped or restarted: {between:?}"
    );
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");
    let heard = since(&app, &cap, start);
    let on = click_onsets_ms(&heard, rate);
    let gaps: Vec<f64> = on.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() >= 4, "click onsets: {on:?}");
    assert!((gaps[0] - 645.16).abs() <= 5.0, "before: {gaps:?}");
    assert!(
        (gaps[gaps.len() - 1] - 322.58).abs() <= 5.0,
        "after: {gaps:?}"
    );

    // 6. Add at 15.0 s with 140 BPM: the new change is on the 186-BPM fine grid (5.04 ms).
    enter(&app, &wid, TIME, "0:15.0");
    app.wait_contains("player seek position=15000");
    at(&app, &wid, SEC_ADD);
    ms(300);
    app.key(&wid, "ctrl+a");
    app.typ(&wid, "140");
    app.key(&wid, "Return");
    let l = app.wait_contains("player sections segments=3 bpm=110,186,140");
    let added = starts_of(&l);
    assert_eq!(&added[..2], &doubled[..], "{l}");
    assert!(
        (added[2] - 15000.0).abs() <= 60000.0 / 186.0 / 64.0 / 2.0 + 0.01,
        "{l}"
    );

    // 7. Remove the new section (it is selected).
    at(&app, &wid, SEC_REMOVE);
    let l = app.wait_contains("player sections segments=2 bpm=110,186");
    assert_eq!(starts_of(&l), doubled, "{l}");

    // 8. Restart: the same sections, schema 5.
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    let v = serde_json::from_slice::<Value>(&std::fs::read(dirs.player_json(PL_PRACTICE)).unwrap())
        .unwrap();
    assert_eq!(v["schema_version"], 7, "{v}");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let l = app
        .all_lines()
        .into_iter()
        .rev()
        .find(|l| l.contains("player sections segments="))
        .unwrap();
    assert!(l.contains("segments=2 bpm=110,186"), "{l}");
    assert_eq!(starts_of(&l), doubled, "{l}");
    finish(&app);
}

/// Per-section metronome settings, names and jumps: a count-in into section 1 replaces the last
/// clicks of section 0, a section without clicks is silent, End and Home jump, the name is typed
/// in the box, and everything is back after a restart.
#[test]
#[ignore]
fn player_section_metronome() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_section_metronome");
    std::fs::write(dirs.player_json(PL_PRACTICE), SECTIONS_FIXTURE).unwrap();
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let cap = dirs.capture();

    // 1. Every section clicks, no count-in, no names (a schema 5 file without flags).
    assert_eq!(app.count("player sections segments=2 bpm=120,93 starts=500,8500 metronome=1,1 count_in=0,0 named=0"), 1);
    shot("player-sections-p2");

    // 2. Count-in into section 1.
    at(&app, &wid, WAVE_SECTION1);
    at(&app, &wid, SEC_COUNT_IN);
    app.wait_contains("player section flags index=1 metronome=true count_in=true");

    // 3. Played from 5.6 s: the 120-BPM clicks from 5596.8 on (4.5 beats before the section) become the six
    //    count-in ticks at 93 BPM (4 beats, the section's first beat half a beat after the last tick).
    let play_from = |app: &mut App, wid: &str, play_ms: u64| -> Vec<f64> {
        enter(app, wid, TIME, "0:05.6");
        app.wait_line(|l| l.contains("player seek position=5600"), secs(10));
        let start = mark(app, &cap);
        app.skip_seen();
        at(app, wid, PLAY);
        app.wait_contains("player play");
        let rate = rate_of(app);
        ms(play_ms);
        at(app, wid, PLAY);
        app.wait_contains("player pause");
        click_onsets_ms(&since(app, &cap, start), rate)
    };
    let on = play_from(&mut app, &wid, 4500);
    // The first click is the first tick at 5919.4 ms; the rest are relative to it.
    let rel: Vec<f64> = on.iter().map(|t| t - on[0] + 5919.4).collect();
    const WANT3: [f64; 7] = [5919.4, 6564.5, 7209.7, 7532.3, 7854.8, 8177.4, 8500.0];
    let want = WANT3;
    assert!(rel.len() >= want.len(), "click onsets: {rel:?}");
    // The onsets are found to a few ms: the gaps within 5 ms, the places within 10 ms of the first.
    for (i, (got, want)) in rel.iter().zip(want).enumerate() {
        assert!(
            (got - want).abs() <= 10.0,
            "click onsets: {rel:?}, wanted {want:?}"
        );
        if i > 0 {
            assert!(
                (got - rel[i - 1] - (want - WANT3[i - 1])).abs() <= 5.0,
                "click onsets: {rel:?}"
            );
        }
    }

    // 4. Section 0 without clicks: only the count-in remains before 8500.
    at(&app, &wid, WAVE_SECTION0);
    at(&app, &wid, SEC_CLICK);
    app.wait_contains("player section flags index=0 metronome=false count_in=false");
    let on = play_from(&mut app, &wid, 4500);
    // No click before the count-in, which starts 319.4 ms after Play (plus the start-up of the stream).
    assert!(
        on[0] >= 250.0 && on[0] <= 450.0,
        "the first click is not the count-in: {on:?}"
    );
    let want = [0.0, 645.16, 1290.32, 1612.9, 1935.48, 2258.06, 2580.64];
    assert!(on.len() >= want.len(), "click onsets: {on:?}");
    for (got, want) in on.iter().zip(want) {
        assert!(
            (got - on[0] - want).abs() <= 10.0,
            "click onsets: {on:?}, wanted {want:?} after the first"
        );
    }

    // 5. Name section 1.
    at(&app, &wid, WAVE_SECTION1);
    enter(&app, &wid, SEC_NAME, "Verse");
    app.wait_contains("player section name index=1 length=5");
    shot("player-section-name");

    // 6. Start jumps to the section's first beat, End to its last frame (the track end here); with the
    // focus off the buttons, Home jumps back.
    at(&app, &wid, SEC_START);
    let l = app.wait_contains("player section jump index=1 edge=start");
    assert_eq!(position_of(&l), 8500, "{l}");
    at(&app, &wid, SEC_END);
    let l = app.wait_contains("player section jump index=1 edge=end");
    assert_eq!(position_of(&l), 19999, "{l}");
    at(&app, &wid, BLANK);
    app.skip_seen();
    app.key(&wid, "Home");
    let l = app.wait_contains("player section jump index=1 edge=start");
    assert_eq!(position_of(&l), 8500, "{l}");

    // 7. Saved as schema 5.
    ms(600);
    let v = wait_json(&dirs, PL_PRACTICE, |v| {
        v["tempo"]["segments"][1]["name"] == "Verse"
    });
    assert_eq!(v["schema_version"], 7, "{v}");
    assert_eq!(v["tempo"]["segments"][1]["count_in"], true, "{v}");
    assert_eq!(v["tempo"]["segments"][0]["metronome"], false, "{v}");

    // 8. Restart: flags, name and the selection through the playhead (section 1).
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let l = app
        .all_lines()
        .into_iter()
        .rev()
        .find(|l| l.contains("player sections segments="))
        .unwrap();
    assert!(l.contains("metronome=0,1 count_in=0,1 named=1"), "{l}");
    at(&app, &wid, WAVE_SECTION1);
    settle();
    shot("player-section-name-restored");
    finish(&app);
}

#[test]
#[ignore]
fn loops() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_loops");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    enter(&app, &wid, BPM, "120");
    app.wait_contains("calliope-ui: player bpm value=120");
    enter(&app, &wid, TIME, "0:02.0");
    app.wait_contains("player seek position=2000");

    // `+` makes a complete loop at once: with one section it ends at the track end (20 s; the
    // nearest beat of the 120-BPM grid before it).
    at(&app, &wid, LOOP_ADD);
    let l = app.wait_contains("player loop add");
    assert!(l.contains("complete=true"), "{l}");
    let end: f64 = field(&l, "end").parse().unwrap();
    assert!(end <= 20000.0 && end > 19900.0, "{l}");
    ms(300);
    shot("player-loop-added");

    // Playing on, `<` ends the loop at the position.
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    ms(2000);
    at(&app, &wid, MARK_END);
    let l = app.wait_contains("player loop mark-end");
    assert!(l.contains("complete=true"), "{l}");
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");
    settle();
    shot("player-loop-complete");

    // Loop On (the default): two passes.
    app.skip_seen();
    at(&app, &wid, LOOP_PLAY);
    for _ in 0..2 {
        let l = app.wait_line(|l| l.contains("calliope: player wrap"), secs(15));
        assert_eq!(field(&l, "loop"), "0", "{l}"); // the index of the only loop (0-based)
        assert_eq!(field(&l, "count_in"), "false", "{l}");
    }
    at(&app, &wid, LOOP_PLAY);
    transport(&mut app, false);
    app.wait_contains("player loop stop");

    // Loop On off: the loop plays once and stops at its end.
    at(&app, &wid, LOOP_ON);
    app.wait_contains("player loop flags");
    // The pause after `<` above may come after a pass or more has wrapped: count from here.
    let wraps = app.count("calliope: player wrap");
    app.skip_seen();
    at(&app, &wid, LOOP_PLAY);
    transport(&mut app, true);
    transport(&mut app, false);
    assert_eq!(
        app.count("calliope: player wrap"),
        wraps,
        "a loop that does not repeat must not wrap"
    );

    // Loop On again, with the loop count-in.
    at(&app, &wid, LOOP_ON);
    app.wait_contains("player loop flags");
    at(&app, &wid, LOOP_COUNT_IN);
    app.wait_contains("player loop flags");
    app.skip_seen();
    at(&app, &wid, LOOP_PLAY);
    let l = app.wait_line(|l| l.contains("calliope: player wrap"), secs(20));
    assert_eq!(field(&l, "count_in"), "true", "{l}");
    at(&app, &wid, LOOP_PLAY);
    app.wait_contains("player loop stop");

    // `>` after the loop's end drops the end; the loop is incomplete again.
    enter(&app, &wid, TIME, "0:06.0");
    app.wait_line(|l| l.contains("player seek position=6000"), secs(10));
    at(&app, &wid, MARK_START);
    let l = app.wait_contains("player loop mark-start");
    assert!(l.contains("complete=false"), "{l}");
    ms(300);
    shot("player-loop-incomplete");
    let plays = app.count("player loop play");
    at(&app, &wid, LOOP_PLAY);
    ms(700);
    assert_eq!(
        app.count("player loop play"),
        plays,
        "the loop Play must be disabled without an end"
    );
    finish(&app);
}

#[test]
#[ignore]
fn restart_restores() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_restart");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    choose_source(&app, &wid, 3);
    app.wait_contains("player source key=stem:guitar");
    enter(&app, &wid, BPM, "120");
    app.wait_contains("calliope-ui: player bpm value=120");
    at(&app, &wid, LOOP_ADD);
    app.wait_contains("player loop add");
    enter(&app, &wid, TIME, "0:02.0");
    app.wait_line(|l| l.contains("player seek position=2000"), secs(10));
    at(&app, &wid, MARK_END);
    app.wait_contains("player loop mark-end");
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    ms(1500);
    at(&app, &wid, PLAY);
    let l = app.wait_contains("player pause position=");
    let paused = position_of(&l);
    assert!(paused > 3000, "{l}");
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    let v = serde_json::from_slice::<Value>(&std::fs::read(dirs.player_json(PL_PRACTICE)).unwrap())
        .unwrap();
    assert_eq!(v["source"], "stem:guitar", "{v}");
    assert!(
        (v["position_ms"].as_i64().unwrap() - paused).abs() <= 2,
        "{v} vs {paused}"
    );

    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    let l = pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    assert_eq!(field(&l, "source"), "stem:guitar", "{l}");
    assert_eq!(field(&l, "mode"), "bpm", "{l}");
    assert_eq!(field(&l, "loops"), "1", "{l}");
    assert!((position_of(&l) - paused).abs() <= 2, "{l} vs {paused}"); // ms rounding of the saved position
    finish(&app);
}

#[test]
#[ignore]
fn other_sources_and_leaving() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_other_sources");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;

    // A plain MP3 backing track plays.
    pick(&mut app, &wid, &mut collapsed, "mp3 backing", PL_MP3);
    let l = app
        .all_lines()
        .into_iter()
        .find(|l| l.contains("calliope: player open") && l.contains("source=audio"))
        .expect("player open line");
    assert_eq!(field(&l, "rate"), "44100", "{l}");
    let cap = dirs.capture();
    let start = mark(&app, &cap);
    at(&app, &wid, PLAY);
    app.wait_contains("audio backend=capture");
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(1500);
    let heard = since(&app, &cap, start);
    let (p330, p660) = (
        tone_power(&heard, rate, 330.0),
        tone_power(&heard, rate, 660.0),
    );
    assert!(db(p330, p660) > 40.0, "mp3: 330={p330} 660={p660}");

    // Leaving the Player while it plays pauses it.
    app.skip_seen();
    app.key(&wid, "alt+1");
    app.wait_contains("player leave pause");
    transport(&mut app, false);
    app.key(&wid, "alt+5");
    app.wait_view("player");
    collapsed = false; // the view starts with the tree shown

    // The backing file is missing: the first stem is offered instead.
    let l = pick(
        &mut app,
        &wid,
        &mut collapsed,
        "missing backing",
        PL_MISSING_BACKING,
    );
    assert_eq!(field(&l, "sources"), "1", "{l}");
    assert_eq!(field(&l, "source"), "stem:vocals", "{l}");

    // No audio at all: inactive, with the message on screen.
    let l = pick(
        &mut app,
        &wid,
        &mut collapsed,
        "missing audio",
        PL_MISSING_AUDIO,
    );
    assert!(
        l.contains("player inactive") && l.contains(PL_MISSING_AUDIO),
        "{l}"
    );
    shot("player-missing-audio");
    finish(&app);
}

/// The waveform of "with tempo" (20 s; sections at 0.5 s and 10.5 s) in the floated window: its
/// left and right edge, the y of its middle and the y of its label row. The tree state decides
/// where it is; the values were read from the screenshots of the sweep.
fn wave_box(w: u32, h: u32, collapsed: bool) -> (i32, i32, i32, i32) {
    let left = if collapsed { 334 } else { 634 };
    // at 1024 px with the tree shown the title wraps onto its own row
    let down = if !collapsed && w < 1280 { 35 } else { 0 };
    // at 800 px with the tree collapsed the tablature placeholder is as tall as the pane allows
    // and the waveform sits just above the Sections group
    let tall = if collapsed && h >= 800 { 18 } else { 0 };
    (left, w as i32 - 19, 180 + down + tall, 216 + down + tall)
}

/// The "Train..." button when the Player pane is scrolled to its end (read from the `scrolled-end` screenshots).
fn train_pos(w: u32, h: u32, collapsed: bool) -> Option<(i32, i32)> {
    match (w, h, collapsed) {
        (1280, 800, true) => Some(TRAIN_OPEN),
        (1280, 800, false) => Some((985, 454)),
        (1024, 640, true) => Some((689, 294)),
        (1024, 640, false) => Some(TRAIN_OPEN_1024),
        _ => None,
    }
}

/// The last `player layout overflow=... width=... loops_beside=...` line (logged 300 ms after the pane's size changed).
fn last_layout(app: &App) -> String {
    app.all_lines()
        .into_iter()
        .rev()
        .find(|l| l.contains("player layout overflow="))
        .expect("a player layout line")
}

/// Sections and Loops are both as wide as Playback (one above the other) and nothing scrolls.
fn assert_full_width(l: &str) {
    assert_eq!(field(l, "overflow"), "0", "{l}");
    let p = field(l, "playback_w");
    assert_eq!(
        (field(l, "sections_w"), field(l, "loops_w")),
        (p.clone(), p),
        "{l}"
    );
}

/// "Section selected" (a click in section 1: its bar is drawn 4 px wide) and "overlay open" (its
/// label clicked) screenshots. Ends with section 0 selected and the overlay closed.
fn sections_states(
    app: &App,
    wid: &str,
    name: impl Fn(&str) -> String,
    w: u32,
    h: u32,
    collapsed: bool,
) {
    let (x0, x1, y, label_y) = wave_box(w, h, collapsed);
    let bar = x0 + (x1 - x0) * 10500 / 20000;
    app.click(wid, bar + 60, y);
    settle();
    shot(&name("section-selected"));
    app.click(wid, bar + 20, label_y);
    ms(400);
    shot(&name("overlay-open"));
    app.key(wid, "Escape");
    app.click(wid, x0 + 20, y);
    ms(200);
}

/// Screenshots for the visual review (`target/gui-shots/player-*.png`): dark and light, 1280x800
/// and 1024x640, tree shown and collapsed; inactive, active (complete and incomplete loops on the
/// waveform) and counting in. The shots are looked at by hand; the test only checks that the
/// window keeps the size, that nothing is logged as an error, and (1280x800, tree collapsed) the
/// layout target; the measured `player layout` lines go to `target/gui-shots/player-<theme>-layout.txt`.
///
/// The full sweep (about 46 screenshots) only runs with `CALLIOPE_GUI_SHOTS=1`; by default the test
/// runs the same flow (tree collapse, count-in) in dark at 1280x800 and takes one screenshot.
#[test]
#[ignore]
fn visual_review() {
    if !ready() {
        return;
    }
    let sweep = std::env::var_os("CALLIOPE_GUI_SHOTS").is_some_and(|v| !v.is_empty() && v != "0");
    let themes: &[&str] = if sweep { &["dark", "light"] } else { &["dark"] };
    let sizes: &[(u32, u32)] = if sweep {
        &[(1280, 800), (1024, 640)]
    } else {
        &[(1280, 800)]
    };
    for &theme in themes {
        let dirs = player_dirs(&format!("player_visual_{theme}"));
        // Section 1 of "with tempo" is named and has its count-in on, so selecting it shows the toggles on;
        // section 0 has Click and Count In on. The file is rewritten as schema 5 (no master metronome), so
        // the section flags are the ones written here.
        let file = dirs.player_json(PL_TEMPO);
        let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        v["tempo"]["segments"][1]["name"] = "Verse".into();
        v["tempo"]["segments"][1]["count_in"] = true.into();
        v["schema_version"] = 5.into();
        v.as_object_mut().unwrap().remove("metronome");
        for i in 0..2 {
            v["tempo"]["segments"][i]["metronome"] = true.into();
        }
        v["tempo"]["segments"][0]["count_in"] = true.into();
        std::fs::write(&file, serde_json::to_vec(&v).unwrap()).unwrap();
        std::fs::create_dir_all(dirs.app_config()).unwrap();
        std::fs::write(
            dirs.app_config().join("settings.json"),
            format!(r#"{{"theme":"{theme}"}}"#),
        )
        .unwrap();
        let (mut app, wid) = start_player(&dirs);
        let name =
            |size: &str, tree: &str, what: &str| format!("player-{theme}-{size}-{tree}-{what}");
        let mut layouts: Vec<String> = Vec::new();

        for &(w, h) in sizes {
            size(&wid, w, h);
            settle();
            if sweep {
                shot(&name(&format!("{w}x{h}"), "shown", "inactive"));
            }
        }
        size(&wid, 1280, 800);
        let mut collapsed = false;
        pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);

        for &(w, h) in sizes {
            size(&wid, w, h);
            let sz = format!("{w}x{h}");
            for tree in ["rail", "shown"] {
                if (tree == "shown") == collapsed {
                    app.key(&wid, "ctrl+l");
                    app.wait_line(|l| l.contains("player tree collapsed="), secs(5));
                    collapsed = !collapsed;
                }
                settle();
                ms(600);
                let l = last_layout(&app);
                println!("LAYOUT {theme} {sz} tree={tree}: {l}");
                layouts.push(format!(
                    "{theme} {sz} tree={tree}: {}",
                    l.split("player layout ").nth(1).unwrap_or(&l)
                ));
                if w == 1280 && tree == "rail" {
                    assert_full_width(&l);
                }
                if sweep || tree == "shown" {
                    shot(&name(&sz, tree, "active"));
                }
                if sweep {
                    sections_states(&app, &wid, |what| name(&sz, tree, what), w, h, collapsed);
                    // How far the pane scrolls: compare with the unscrolled shot above.
                    app.wheel(&wid, 900, 450, false, 15);
                    ms(400);
                    shot(&name(&sz, tree, "scrolled"));
                    app.wheel(&wid, 900, 450, true, 15);
                    ms(400);
                    // The Speed box refuses 20 (nothing may move), then the training popover, with the
                    // pane scrolled to its end where the button is out of sight otherwise.
                    if w == 1280 && tree == "rail" {
                        enter(&app, &wid, SPEED_BOX, "20");
                        app.wait_line(|l| l.contains("player speed refused text=20"), secs(5));
                        ms(300);
                        shot(&name(&sz, tree, "speed-invalid"));
                        at(&app, &wid, BLANK);
                        ms(200);
                    }
                    app.wheel(&wid, 900, 450, false, 40);
                    ms(400);
                    shot(&name(&sz, tree, "scrolled-end"));
                    if let Some(p) = train_pos(w, h, collapsed) {
                        app.skip_seen();
                        at(&app, &wid, p);
                        let l =
                            app.wait_line(|l| l.contains("player training-popover open"), secs(5));
                        println!("POPOVER {theme} {sz} tree={tree}: {}", popover_rect(&l));
                        ms(300);
                        shot(&name(&sz, tree, "training-popover"));
                        app.key(&wid, "Escape");
                        app.wait_line(|l| l.contains("player training-popover close"), secs(5));
                    }
                    app.wheel(&wid, 900, 450, true, 40);
                    ms(300);
                }
                // Count-in: the focus must be off the controls for Space; the footer takes it away in every size.
                at(&app, &wid, (600, h as i32 - 20));
                app.skip_seen();
                app.key(&wid, "space");
                app.wait_line(|l| l.contains("player play"), secs(10));
                ms(400);
                if sweep {
                    shot(&name(&sz, tree, "count-in"));
                }
                app.key(&wid, "space");
                app.wait_line(|l| l.contains("player pause"), secs(10));
            }
        }
        // Kept for the review (the test output is only shown on failure).
        let dir = repo().join("target/gui-shots");
        std::fs::write(
            dir.join(format!("player-{theme}-layout.txt")),
            layouts.join("\n") + "\n",
        )
        .unwrap();
        finish(&app);
        synced_review(theme, sweep);
    }
}

/// Phase 3: the compact layout (Sections above Loops, nothing to scroll at 1280x800 with the tree
/// folded), the Play count-in of the section under the playhead (and none elsewhere), the default
/// loop end of `+` and the schema 5 file.
#[test]
#[ignore]
fn player_phase3() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_phase3");
    // Section 1 does not click, section 2 counts in.
    std::fs::write(
        dirs.player_json(PL_PRACTICE),
        r#"{"schema_version":5,"tempo":{"beats_per_bar":4,"segments":[
            {"start_ms":500,"bpm":120,"metronome":false},
            {"start_ms":8500,"bpm":93,"detected_ms":8500,"count_in":true}]}}"#,
    )
    .unwrap();
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let cap = dirs.capture();

    // 1. Layout: Sections and Loops at full width, no scrolling.
    ms(800);
    let l = last_layout(&app);
    println!("LAYOUT 1280x800 tree folded: {l}");
    assert_full_width(&l);
    shot("player-p3-layout");

    // 2. Play inside section 2 (Count In on): the playhead moves to the next beat (10435.48 ms), six ticks at its
    //    tempo, then the tone exactly 4 beats after the first tick.
    enter(&app, &wid, TIME, "0:10.0");
    app.wait_line(|l| l.contains("player seek position=10000"), secs(10));
    let start = mark(&app, &cap);
    app.skip_seen();
    at(&app, &wid, BLANK);
    app.key(&wid, "space");
    app.wait_contains("audio backend=capture");
    app.wait_contains("player count-in clicks=6 beat_ms=645 section=1");
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(300);
    shot("player-p3-count-in");
    ms(3700);
    app.key(&wid, "space");
    app.wait_contains("player pause");
    let heard = since(&app, &cap, start);
    let clicks = click_onsets_ms(&heard, rate);
    assert!(clicks.len() >= 6, "count-in clicks: {clicks:?}");
    let beat = 645.16;
    for (w, gap) in clicks[..6]
        .windows(2)
        .zip([beat, beat, beat / 2.0, beat / 2.0, beat / 2.0])
    {
        assert!((w[1] - w[0] - gap).abs() <= 5.0, "{clicks:?}");
    }
    let tone = tone_start_ms(&heard, rate, 330.0).expect("the backing starts");
    assert!(
        (tone - clicks[0] - 4.0 * 645.16).abs() <= 10.0,
        "the tone starts at {tone} ms, the first click at {} ms",
        clicks[0]
    );

    // 3. Play inside section 1 (no Count In, no Click): no count-in, the tone at once, no click.
    let count_ins = app.count("player count-in");
    enter(&app, &wid, TIME, "0:02.0");
    app.wait_line(|l| l.contains("player seek position=2000"), secs(10));
    let start = mark(&app, &cap);
    app.skip_seen();
    at(&app, &wid, BLANK);
    app.key(&wid, "space");
    app.wait_contains("player play");
    ms(1500);
    app.key(&wid, "space");
    app.wait_contains("player pause");
    assert_eq!(
        app.count("player count-in"),
        count_ins,
        "a count-in in a section without Count In"
    );
    let heard = since(&app, &cap, start);
    let tone = tone_start_ms(&heard, rate, 330.0).expect("the backing starts");
    // The capture also holds the silence between the mark and the key press; a count-in would add about 3200 ms.
    assert!(tone <= 1000.0, "the tone starts after {tone} ms");
    // (the tone's own start shows up as an onset in the click band; nothing else may)
    let clicks: Vec<f64> = click_onsets_ms(&heard, rate)
        .into_iter()
        .filter(|c| (c - tone).abs() > 20.0)
        .collect();
    assert!(
        clicks.is_empty(),
        "section 1 does not click: {clicks:?} tone={tone}"
    );

    // 4. `+` ends the loop at the next section change, or at the track end in the last section.
    enter(&app, &wid, TIME, "0:03.0");
    app.wait_line(|l| l.contains("player seek position=3000"), secs(10));
    app.skip_seen();
    at(&app, &wid, LOOP_ADD);
    let l = app.wait_contains("player loop add");
    assert_eq!(field(&l, "complete"), "true", "{l}");
    let end: f64 = field(&l, "end").parse().unwrap();
    assert!((end - 8500.0).abs() <= 1.0, "{l}");
    enter(&app, &wid, TIME, "0:12.0");
    app.wait_line(|l| l.contains("player seek position=12000"), secs(10));
    app.skip_seen();
    at(&app, &wid, LOOP_ADD);
    let l = app.wait_contains("player loop add");
    assert_eq!(field(&l, "complete"), "true", "{l}");
    let end: f64 = field(&l, "end").parse().unwrap();
    assert!(
        end <= 20001.0 && end > 20000.0 - 2.0 * 60000.0 / 93.0 / 64.0,
        "{l}"
    );

    // 5. Saved as schema 5, without the master metronome; the first loop ends on the tick of 8500 ms.
    ms(600);
    let v = wait_json(&dirs, PL_PRACTICE, |v| {
        v["loops"].as_array().is_some_and(|a| a.len() == 2)
    });
    assert_eq!(v["schema_version"], 7, "{v}");
    assert!(v.get("metronome").is_none(), "{v}");
    let tick = v["loops"][0]["end"]["tick"].as_i64().expect("a tick end");
    assert_eq!(tick, 256, "{v}"); // (8500 - 500) ms at 120 BPM, 16 ticks per beat (31.25 ms)
    finish(&app);
}

/// The `rect=l,t,r,b viewport=WxH` of a `player training-popover open` line: inside the viewport.
fn popover_rect(l: &str) -> String {
    let r: Vec<i32> = field(l, "rect")
        .split(',')
        .map(|n| n.parse().unwrap())
        .collect();
    let (w, h) = field(l, "viewport")
        .split_once('x')
        .map(|(w, h)| (w.parse::<i32>().unwrap(), h.parse::<i32>().unwrap()))
        .unwrap();
    assert!(
        r[0] >= 0 && r[1] >= 0 && r[2] <= w && r[3] <= h,
        "the popover is not inside the window: {l}"
    );
    format!(
        "rect={} viewport={}",
        field(l, "rect"),
        field(l, "viewport")
    )
}

/// Speed and speed training: the Speed group (steps, typing, refusals, keys, Reset), the BPM
/// readout and the heard tempo, the training popover (keyboard, open/close rules, placement) and a run.
#[test]
#[ignore]
fn player_speed() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_speed");
    // With Tempo (120 BPM from 0.5 s, 90 BPM from 10.5 s) as schema 6, clicking, the 440 Hz vocals.
    std::fs::write(
        dirs.player_json(PL_TEMPO),
        r#"{"schema_version":6,"source":"stem:vocals","position_ms":0,"speed":1.0,"tempo":{"beats_per_bar":4,"segments":[
            {"start_ms":500,"bpm":120,"metronome":true},{"start_ms":10500,"bpm":90,"metronome":true}]},"loops":[]}"#,
    )
    .unwrap();
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    let cap = dirs.capture();

    // 1. Layout.
    ms(800);
    let l = last_layout(&app);
    println!("LAYOUT 1280x800 tree folded: {l}");
    assert_full_width(&l);
    shot("player-speed-layout");

    // 2. Three steps down: 95, 90, 85; play 3 s from 1.0 s: 2.55 s of song, the pitch unchanged.
    for pct in [95, 90, 85] {
        at(&app, &wid, SPEED_MINUS);
        app.wait_contains(&format!("player speed percent={pct} via=minus"));
    }
    enter(&app, &wid, TIME, "0:01.0");
    app.wait_line(|l| l.contains("player seek position=1000"), secs(10));
    let start = mark(&app, &cap);
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("audio backend=capture");
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(3000);
    at(&app, &wid, PLAY);
    let l = app.wait_contains("player pause position=");
    let advanced = position_of(&l) - 1000;
    assert!(
        (advanced - 2550).abs() <= 150,
        "the position advanced {advanced} ms: {l}"
    );
    let heard = since(&app, &cap, start);
    let at440 = tone_power(&heard, rate, 440.0);
    for off in [-3.0, 3.0] {
        assert!(
            db(at440, tone_power(&heard, rate, 440.0 + off)) > 6.0,
            "the tone is not at 440 Hz (offset {off})"
        );
    }
    assert!(
        db(at440, tone_power(&heard, rate, 440.0 * 0.85)) > 20.0,
        "the pitch followed the speed"
    );

    // 3. 50 %: 60 BPM heard, the clicks 1000 ms apart.
    enter(&app, &wid, SPEED_BOX, "50");
    app.wait_contains("player speed percent=50 via=typed");
    app.wait_contains("player readout bpm=60 BPM speed=50");
    enter(&app, &wid, TIME, "0:01.0");
    app.wait_line(|l| l.contains("player seek position=1000"), secs(10));
    let start = mark(&app, &cap);
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    ms(4500);
    shot("player-speed-50");
    at(&app, &wid, PLAY);
    app.wait_contains("player pause position=");
    let heard = since(&app, &cap, start);
    let on = click_onsets_ms(&heard, rate);
    assert!(on.len() >= 3, "click onsets: {on:?}");
    for w in on.windows(2) {
        assert!(
            (w[1] - w[0] - 1000.0).abs() <= 5.0,
            "clicks are not 1000 ms apart: {on:?}"
        );
    }

    // 4. 20 and 250 are refused; the speed stays 50.
    enter(&app, &wid, SPEED_BOX, "20");
    app.wait_contains("player speed refused text=20");
    ms(300);
    shot("player-speed-refused");
    enter(&app, &wid, SPEED_BOX, "250");
    app.wait_contains("player speed refused text=250");
    ms(1000);
    let v = wait_json(&dirs, PL_TEMPO, |v| v["speed"].as_f64().is_some());
    assert_eq!(v["speed"].as_f64(), Some(0.5), "{v}");

    // 5. `]` (the focus off the box) and Reset.
    at(&app, &wid, BLANK);
    app.key(&wid, "bracketright");
    app.wait_contains("player speed percent=55 via=key");
    at(&app, &wid, SPEED_RESET);
    app.wait_contains("player speed percent=100 via=reset");

    // 6. A loop of bar 2 (2.5 s to 4.5 s) and its training popover.
    enter(&app, &wid, TIME, "0:02.5");
    app.wait_line(|l| l.contains("player seek position=2500"), secs(10));
    at(&app, &wid, LOOP_ADD);
    app.wait_contains("player loop add");
    enter(&app, &wid, TIME, "0:04.5");
    app.wait_line(|l| l.contains("player seek position=4500"), secs(10));
    at(&app, &wid, MARK_END);
    let l = app.wait_contains("player loop mark-end");
    assert!(l.contains("complete=true"), "{l}");
    at(&app, &wid, TRAIN_OPEN);
    let l = app.wait_contains("player training-popover open");
    let rect = popover_rect(&l);
    println!("popover at 1280x800: {rect}");
    ms(300);
    shot("player-training-popover");
    app.key(&wid, "space");
    app.wait_contains("player training index=0 on=true start=70 end=100 step=5 repeats=2");
    for text in ["60", "70", "10", "1"] {
        app.key(&wid, "Tab ctrl+a");
        app.typ(&wid, text);
    }
    app.key(&wid, "Tab"); // commits the last field, the focus goes to Close
    app.wait_contains("player training index=0 on=true start=60 end=70 step=10 repeats=1");
    app.key(&wid, "Escape");
    app.wait_contains("player training-popover close via=escape");
    app.key(&wid, "space");
    app.wait_contains("player training-popover open"); // the focus is back on the button
    ms(300);
    at(&app, &wid, (750, 198)); // section 0, right of the popover, which covers WAVE_SECTION0
    app.wait_contains("player training-popover close via=outside");

    // 7. A run: 60 % once, then 70 % until stopped. Loop Play sits under the closed popover: let its
    // close animation finish first, or the click can land on the fading popover.
    ms(400);
    app.skip_seen();
    at(&app, &wid, LOOP_PLAY);
    app.wait_contains("calliope: player training loop=0 pass=1 speed=60 repeat=1/1");
    app.wait_contains("calliope: player training loop=0 pass=2 speed=70 repeat=1/end");
    ms(500);
    shot("player-training-run");
    at(&app, &wid, LOOP_PLAY);
    app.wait_contains("player training end loop=0 speed=100");

    // 8. 80 % and the training survive a restart; the popover shows the saved plan.
    enter(&app, &wid, SPEED_BOX, "80");
    app.wait_contains("player speed percent=80 via=typed");
    let v = wait_json(&dirs, PL_TEMPO, |v| v["speed"].as_f64() == Some(0.8));
    let t = &v["loops"][0]["training"];
    assert_eq!(
        (t["on"].as_bool(), t["start"].as_u64(), t["end"].as_u64()),
        (Some(true), Some(60), Some(70)),
        "{v}"
    );
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    let l = pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    assert_eq!(field(&l, "speed"), "80", "{l}");
    app.skip_seen();
    at(&app, &wid, TRAIN_OPEN);
    app.wait_contains("player training-popover open");
    ms(300);
    shot("player-training-restored");
    app.key(&wid, "Escape");
    app.wait_contains("player training-popover close via=escape");

    // 1024x640 with the track tree shown.
    size(&wid, 1024, 640);
    app.key(&wid, "ctrl+l");
    app.wait_contains("player tree collapsed=false");
    settle();
    ms(600);
    shot("player-training-1024-closed");
    // The pane scrolls to its end: the Loops pane is at the bottom. The pointer is in the pane's right margin: over a
    // field (the time, once it scrolls up to there) the wheel stops.
    app.wheel(&wid, 1012, 400, false, 40);
    ms(500);
    shot("player-training-1024-scrolled");
    let l = last_layout(&app);
    println!("LAYOUT 1024x640 tree shown: {l}");
    app.skip_seen();
    at(&app, &wid, TRAIN_OPEN_1024);
    let l = app.wait_contains("player training-popover open");
    println!("popover at 1024x640: {}", popover_rect(&l));
    ms(300);
    shot("player-training-popover-1024");
    finish(&app);
}

/// QA phase 3: the four size/tree cases of the layout. Whatever the size, no pane is wider than the Player
/// pane (nothing clipped sideways) and nothing scrolls sideways, Sections and Loops do not overlap when they are
/// side by side, and at 1280x800 with the tree folded they are as wide as Playback. Screenshots go to
/// `target/gui-shots/qa-p3-*.png` for a look.
#[test]
#[ignore]
fn qa_p3_layout_never_clips_sideways() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("qa_p3_layout");
    // Section 1 is named and every toggle is on, so the section column has its longest content.
    std::fs::write(
        dirs.player_json(PL_PRACTICE),
        r#"{"schema_version":5,"tempo":{"beats_per_bar":4,"segments":[
            {"start_ms":500,"bpm":120,"name":"A rather long section name that is cut","count_in":true},
            {"start_ms":8500,"bpm":93,"detected_ms":8500,"count_in":true}]},
            "loops":[{"id":"a","start":{"ms":9000},"end":{"ms":11000},"repeat":true,"count_in":true}]}"#,
    )
    .unwrap();
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let mut report = Vec::new();
    for (w, h) in [(1280u32, 800u32), (1024, 640)] {
        size(&wid, w, h);
        for tree in ["rail", "shown"] {
            if (tree == "shown") == collapsed {
                app.key(&wid, "ctrl+l");
                app.wait_line(|l| l.contains("player tree collapsed="), secs(5));
                collapsed = !collapsed;
            }
            settle();
            ms(700);
            let l = last_layout(&app);
            let num = |k: &str| -> i32 {
                field(&l, k)
                    .parse()
                    .unwrap_or_else(|_| panic!("{k} in {l}"))
            };
            let (width, sec, lp) = (num("width"), num("sections_w"), num("loops_w"));
            report.push(format!("{w}x{h} tree={tree}: {l}"));
            assert!(sec > 0 && lp > 0, "{l}");
            assert!(
                sec <= width && lp <= width,
                "a pane is wider than the Player pane: {l}"
            );
            if field(&l, "loops_beside") == "1" {
                assert!(sec + lp <= width, "side by side but overlapping: {l}");
            }
            assert_eq!(num("hscroll"), 0, "{l}");
            if w == 1280 && tree == "rail" {
                assert_full_width(&l);
            }
            shot(&format!("qa-p3-{w}x{h}-{tree}"));
        }
    }
    println!("{}", report.join("\n"));
    std::fs::write(
        repo().join("target/gui-shots/qa-p3-layout.txt"),
        report.join("\n") + "\n",
    )
    .unwrap();
    finish(&app);
}

/// A private X server with i3 that is larger than the display the other tests run on. While it lives,
/// `DISPLAY` points at it (the tests of a binary run one after the other); dropping it stops both and
/// restores the environment. Declare it before the `App` so that the app goes first.
struct BigDisplay {
    children: Vec<std::process::Child>,
    saved: [(&'static str, Option<std::ffi::OsString>); 2],
}

impl BigDisplay {
    fn start(dirs: &Dirs) -> BigDisplay {
        use std::process::{Command, Stdio};
        let n = (190..290)
            .find(|n| {
                !std::path::Path::new(&format!("/tmp/.X11-unix/X{n}")).exists()
                    && !std::path::Path::new(&format!("/tmp/.X{n}-lock")).exists()
            })
            .expect("a free display number");
        let display = format!(":{n}");
        let dir = dirs.base().join("big-display");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("xorg.conf"),
            r#"Section "Device"
  Identifier "d"
  Driver "dummy"
  VideoRam 256000
EndSection
Section "Monitor"
  Identifier "m"
  HorizSync 5-1000
  VertRefresh 5-200
  Modeline "2560x1600" 164.00 2560 2688 2952 3344 1600 1603 1609 1637 -hsync +vsync
EndSection
Section "Screen"
  Identifier "s"
  Device "d"
  Monitor "m"
  DefaultDepth 24
  SubSection "Display"
    Depth 24
    Modes "2560x1600"
    Virtual 2560 1600
  EndSubSection
EndSection
Section "ServerLayout"
  Identifier "l"
  Screen "s"
  Option "AutoAddDevices" "false"
  Option "AutoEnableDevices" "false"
EndSection
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("i3.conf"),
            "font pango:monospace 8\ndefault_border none\ndefault_floating_border none\n",
        )
        .unwrap();
        let mut server = if have("Xvfb") {
            let mut c = Command::new("Xvfb");
            c.args([&display, "-screen", "0", "2560x1600x24", "-nolisten", "tcp"]);
            c
        } else {
            let mut c = Command::new("/usr/lib/Xorg");
            c.arg(&display)
                .arg("-config")
                .arg(dir.join("xorg.conf"))
                .args(["-noreset", "-nolisten", "tcp", "-novtswitch", "-sharevts"])
                .arg("-logfile")
                .arg(dir.join("xorg.log"));
            c
        };
        let saved = ["DISPLAY", "I3SOCK"].map(|k| (k, std::env::var_os(k)));
        let mut big = BigDisplay {
            children: Vec::new(),
            saved,
        };
        let quiet = |c: &mut Command| {
            c.stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn")
        };
        big.children.push(quiet(&mut server));
        std::env::set_var("DISPLAY", &display);
        std::env::remove_var("I3SOCK");
        let wait = |tool: &str, arg: &str| {
            let end = Instant::now() + secs(20);
            while !Command::new(tool)
                .arg(arg)
                .output()
                .is_ok_and(|o| o.status.success())
            {
                assert!(Instant::now() < end, "{tool} {arg} on the big display");
                ms(200);
            }
        };
        wait("xdotool", "getdisplaygeometry");
        big.children
            .push(quiet(Command::new("i3").arg("-c").arg(dir.join("i3.conf"))));
        wait("i3-msg", "-tget_version");
        let size = Command::new("xdotool")
            .arg("getdisplaygeometry")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&size.stdout).trim(), "2560 1600");
        big
    }
}

impl Drop for BigDisplay {
    fn drop(&mut self) {
        for c in self.children.iter_mut().rev() {
            // SIGTERM, so that the X server removes its lock file.
            let _ = std::process::Command::new("kill")
                .arg(c.id().to_string())
                .status();
            let _ = c.wait();
        }
        for (k, v) in &self.saved {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}

/// Wide windows: from 1760 px of pane content (a window of 2111 px with the tree folded) Sections and
/// Loops sit side by side, each still on two rows; just below that they are one above the other.
/// Screenshots go to `target/gui-shots/player-wide-*.png` for a look.
#[test]
#[ignore]
fn wide_window_side_by_side() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_wide_window");
    std::fs::write(
        dirs.player_json(PL_PRACTICE),
        r#"{"schema_version":5,"tempo":{"beats_per_bar":4,"segments":[
            {"start_ms":500,"bpm":120,"name":"A rather long section name that is cut","count_in":true},
            {"start_ms":8500,"bpm":93,"detected_ms":8500,"count_in":true}]},
            "loops":[{"id":"a","start":{"ms":9000},"end":{"ms":11000},"repeat":true,"count_in":true}]}"#,
    )
    .unwrap();
    let _display = BigDisplay::start(&dirs);
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let moved = std::process::Command::new("xdotool")
        .args(["windowmove", &wid, "0", "0"])
        .status()
        .unwrap();
    assert!(moved.success());
    for (w, beside, name) in [
        (2560, "1", "player-wide-2560x1600"),
        (2112, "1", "player-wide-above-threshold"),
        (2108, "0", "player-wide-below-threshold"),
    ] {
        size(&wid, w, 1600);
        settle();
        ms(700);
        let l = last_layout(&app);
        println!("LAYOUT {w}x1600 tree folded: {l}");
        assert_eq!(field(&l, "loops_beside"), beside, "{l}");
        assert_eq!(field(&l, "overflow"), "0", "{l}");
        assert_eq!(field(&l, "hscroll"), "0", "{l}");
        shot(name);
    }
    finish(&app);
}

const NOISY: &str = "0199c0a0-0000-7000-8000-000000000501";

/// The Player fixture plus a plain backing track "Noisy Intro" (1.2 s of faint noise, then a 440 Hz tone)
/// whose `player.json` is a schema-6 file with 120 BPM at 0:00 and a count-in.
fn noisy_dirs(test: &str) -> Dirs {
    let dirs = player_dirs(test);
    let dir = dirs.track_dir(NOISY);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        root().join("tests/fixtures/first-beat/noisy-intro.flac"),
        dir.join("noisy-intro.flac"),
    )
    .unwrap();
    let t = serde_json::json!({
        "schema_version": 2, "type": "backing", "id": NOISY, "band": "Zed Noise", "album": "First Beat",
        "title": "Noisy Intro", "composers": [], "year": null, "source_url": null, "copyright": null,
        "audio": "noisy-intro.flac", "original": null, "stems": [], "stem_model": null,
        "tablatures": [], "backings": [], "imported": "2026-10-07T10:00:00Z", "modified": "2026-10-07T10:00:00Z"
    });
    std::fs::write(dir.join("track.json"), t.to_string()).unwrap();
    std::fs::write(
        dirs.player_json(NOISY),
        r#"{"schema_version":6,"tempo":{"beats_per_bar":4,"segments":[{"start_ms":0.0,"bpm":120.0,"count_in":true}]}}"#,
    )
    .unwrap();
    dirs
}

/// A track whose first beat is at 0:00 gets it found once, at open; the lead-in is dimmed and never
/// played; the first bar moves with keys and the mouse; Find start finds it again.
#[test]
#[ignore]
fn player_first_beat() {
    if !ready() {
        return;
    }
    let dirs = noisy_dirs("player_first_beat");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "noisy intro", NOISY);
    let cap = dirs.capture();

    // 1. Found at open.
    let l = app
        .all_lines()
        .into_iter()
        .find(|l| l.contains("calliope: player first-beat id="))
        .expect("the automatic first-beat line");
    assert_eq!(field(&l, "via"), "auto", "{l}");
    let start: f64 = field(&l, "start_ms").parse().unwrap();
    assert!((start - 1200.0).abs() <= 10.0, "{l}");
    let v = wait_json(&dirs, NOISY, |v| {
        v["tempo"]["segments"][0]["found_ms"].is_number()
    });
    let found = v["tempo"]["segments"][0]["found_ms"].as_f64().unwrap();
    assert!((found - 1200.0).abs() <= 10.0, "{v}");
    ms(1200);
    shot("player-first-beat");

    // 2. Home and Rew never go below the first beat.
    app.key(&wid, "Home");
    ms(300);
    app.skip_seen();
    at(&app, &wid, REW);
    app.wait_contains("player skip delta=-5000");
    ms(300);
    // no position the player reports (jump, transport, seek) is before the first beat
    let below: Vec<String> = app
        .all_lines()
        .into_iter()
        .filter(|l| l.contains("calliope: player") && !l.contains("player open"))
        .filter(|l| {
            ["position_ms", "position"].iter().any(|k| {
                l.contains(&format!(" {k}="))
                    && field(l, k).parse::<f64>().is_ok_and(|p| p < 1195.0)
            })
        })
        .collect();
    assert!(below.is_empty(), "below the first beat: {below:?}");

    // 3. Play from the start: count-in, then the tone; none of the noise is played.
    let m = mark(&app, &cap);
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(3800);
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");
    let heard = since(&app, &cap, m);
    let clicks = click_onsets_ms(&heard, rate);
    let tone = tone_start_ms(&heard, rate, 440.0).expect("the tone starts");
    let tone_clicks: Vec<f64> = clicks
        .iter()
        .cloned()
        .filter(|c| *c < tone - 50.0)
        .collect();
    assert_eq!(tone_clicks.len(), 6, "count-in clicks: {clicks:?}");
    for (w, gap) in tone_clicks
        .windows(2)
        .zip([500.0, 500.0, 250.0, 250.0, 250.0])
    {
        assert!((w[1] - w[0] - gap).abs() <= 3.0, "{clicks:?}");
    }
    assert!(
        (tone - clicks[0] - 2000.0).abs() <= 10.0,
        "tone at {tone}, clicks {clicks:?}"
    );
    let left: Vec<f32> = heard.chunks_exact(2).map(|c| c[0]).collect();
    for (i, x) in left.iter().enumerate() {
        let t = i as f64 * 1000.0 / rate;
        if t < tone - 20.0 && !clicks.iter().any(|c| t >= c - 5.0 && t < c + 80.0) {
            assert!(x.abs() < 0.0015, "noise {x} at {t} ms");
        }
    }

    // 4. Keys on the first bar: one step is 1/64 beat = 7.8125 ms; the found start stays.
    at(&app, &wid, WAVE_SECTION1);
    app.key(&wid, "Up");
    app.skip_seen();
    app.key(&wid, "Right");
    let l = moved(&mut app);
    assert_eq!(field(&l, "index"), "0", "{l}");
    assert_eq!(field(&l, "steps"), "1", "{l}");
    assert_eq!(field(&l, "applied"), "1", "{l}");
    let v = wait_json(&dirs, NOISY, |v| change_start(v, 0) > found + 7.0);
    assert!((change_start(&v, 0) - (found + 7.8125)).abs() < 0.01, "{v}");
    assert_eq!(
        v["tempo"]["segments"][0]["found_ms"].as_f64(),
        Some(found),
        "{v}"
    );

    // 5. Drag the first bar a little; the readout speaks of the found start while the button is held.
    let (x0, x1, y, _) = wave_box(1280, 800, true);
    let bar = x0 + ((x1 - x0) as f64 * (found + 7.8125) / 5200.0) as i32;
    app.drag_xy(&wid, (bar, y), (bar + 12, y), || {
        ms(200);
        shot("player-first-beat-drag");
    });
    moved(&mut app);

    // 6. Find start puts it back.
    app.skip_seen();
    at(&app, &wid, FIND_START);
    let l = app.wait_contains("calliope: player first-beat id=");
    assert_eq!(field(&l, "via"), "button", "{l}");
    let start: f64 = field(&l, "start_ms").parse().unwrap();
    assert!((start - 1200.0).abs() <= 10.0, "{l}");

    // 7. The button fits at 1280x800.
    let l = last_layout(&app);
    assert_full_width(&l);
    finish(&app);

    // 8. The light theme (the found start is saved, so the track opens with its bar in place).
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    std::fs::create_dir_all(dirs.app_config()).unwrap();
    std::fs::write(
        dirs.app_config().join("settings.json"),
        r#"{"theme":"light"}"#,
    )
    .unwrap();
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "noisy intro", NOISY);
    ms(1200);
    shot("player-first-beat-light");
    finish(&app);
}

/// `noisy_dirs` with a three-section `player.json` (schema 7): a found first start at 1200 ms, a detected
/// section at 3000 ms and a plain one at 4200 ms. Nobody clicks, so the tone is all that is heard.
fn tuning_dirs(test: &str) -> Dirs {
    let dirs = noisy_dirs(test);
    std::fs::write(
        dirs.player_json(NOISY),
        r#"{"schema_version":7,"tempo":{"beats_per_bar":4,"segments":[{"start_ms":1200.0,"bpm":120.0,"found_ms":1200.0,"count_in":false,"metronome":false},{"start_ms":3000.0,"bpm":120.0,"detected_ms":3000.0,"count_in":true,"metronome":false},{"start_ms":4200.0,"bpm":120.0,"metronome":false}]}}"#,
    )
    .unwrap();
    dirs
}

/// The layout assertion of the 1280x800 window with the tree folded.
fn assert_tuning_layout(app: &App) {
    assert_full_width(&last_layout(app));
}

/// The text of the frontend jump line for section `index` (waits for it).
fn jumped(app: &mut App, index: usize, via: &str) -> String {
    let l = app.wait_line(
        |l| {
            l.contains(&format!("player section jump index={index} edge=start"))
                && l.contains(&format!("via={via}"))
        },
        secs(10),
    );
    assert!(l.contains("calliope-ui:"), "{l}");
    l
}

/// Plays for a moment, jumps with `jump` while playing and pauses again: playback goes on through the
/// jump (no pause line between), nothing but the tone is heard (no count-in clicks, no gap).
fn jump_while_playing(
    app: &mut App,
    wid: &str,
    cap: &std::path::Path,
    jump: (i32, i32),
    what: &str,
) {
    let m = mark(app, cap);
    app.skip_seen();
    at(app, wid, PLAY);
    app.wait_contains("player play");
    let rate = rate_of(app);
    ms(300);
    at(app, wid, jump);
    app.wait_contains("calliope: player section jump");
    ms(1500);
    at(app, wid, PLAY);
    app.wait_contains("player pause");
    let lines = app.all_lines();
    let from = lines
        .iter()
        .rposition(|l| l.contains("calliope: player section jump"))
        .unwrap();
    let stops = lines[from..]
        .iter()
        .filter(|l| l.contains("calliope: player transport playing=false"))
        .count();
    assert_eq!(stops, 1, "{what}: playback stopped at the jump: {lines:?}");
    let heard = since(app, cap, m);
    let tone = tone_power(&heard, rate, 440.0);
    for hz in [1500.0, 2000.0] {
        let d = db(tone_power(&heard, rate, hz), tone);
        assert!(d < -30.0, "{what}: clicks were heard ({hz} Hz at {d} dB)");
    }
    // 100 ms pieces from the tone's start to the pause all hold the tone
    // (what was captured before the first press of Play is not counted)
    let t0 = tone_start_ms(&heard, rate, 440.0).expect("the tone starts");
    let first = (t0 * rate / 1000.0) as usize;
    let left: Vec<f32> = heard.chunks_exact(2).skip(first).map(|c| c[0]).collect();
    let piece = (rate * 0.1) as usize;
    let rms: Vec<f64> = left
        .chunks_exact(piece)
        .map(|c| (c.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / c.len() as f64).sqrt())
        .collect();
    assert!(rms.len() >= 10, "{what}: too little audio");
    let top = rms.iter().cloned().fold(0.0, f64::max);
    for (i, r) in rms[1..rms.len() - 1].iter().enumerate() {
        assert!(
            *r > top * 0.5,
            "{what}: a gap in the tone at piece {i}: {rms:?}"
        );
    }
}

/// The first bar's start is typed in the Sections pane (steps of 1/64 beat from the found start), clamped,
/// refused when it is not a number; Next / Prev go to the section starts and keep playing; the keys show the
/// readout for a moment.
#[test]
#[ignore]
fn player_first_beat_tuning() {
    if !ready() {
        return;
    }
    let dirs = tuning_dirs("player_first_beat_tuning");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "noisy intro", NOISY);
    let cap = dirs.capture();

    // 1. The layout.
    ms(600);
    assert_tuning_layout(&app);
    shot("player-tuning");

    // 2. Keyboard readout: it shows after a key and is gone 1.5 s later.
    let (x0, x1, y, _) = wave_box(1280, 800, true);
    app.click(&wid, x0 + (x1 - x0) * 2000 / 5200, y);
    app.skip_seen();
    app.key(&wid, "Right");
    let l = moved(&mut app);
    assert_eq!(field(&l, "index"), "0", "{l}");
    assert_eq!(field(&l, "steps"), "1", "{l}");
    assert_eq!(field(&l, "applied"), "1", "{l}");
    shot("player-tuning-key-readout");
    ms(2000);
    shot("player-tuning-key-readout-gone");

    // 3. A typed offset.
    app.skip_seen();
    enter(&app, &wid, SEC_OFFSET, "+10");
    app.wait_contains("calliope-ui: player section offset index=0 text=+10 steps=10");
    let l = moved(&mut app);
    assert_eq!(field(&l, "steps"), "10", "{l}");
    assert_eq!(field(&l, "applied"), "10", "{l}");
    let v = wait_json(&dirs, NOISY, |v| {
        (change_start(v, 0) - 1278.125).abs() < 0.01
    });
    assert_eq!(
        v["tempo"]["segments"][0]["found_ms"].as_f64(),
        Some(1200.0),
        "{v}"
    );

    // 4. Beyond the limit: the first bar stops at 0:00 and the field says how far it went.
    app.skip_seen();
    enter(&app, &wid, SEC_OFFSET, "-9999");
    moved(&mut app);
    wait_json(&dirs, NOISY, |v| change_start(v, 0).abs() < 0.01);
    ms(300);
    shot("player-tuning-clamped");
    enter(&app, &wid, SEC_OFFSET, "+10");
    wait_json(&dirs, NOISY, |v| {
        (change_start(v, 0) - 1278.125).abs() < 0.01
    });

    // 5. Text that is no number is refused and nothing moves.
    let before = std::fs::read(dirs.player_json(NOISY)).unwrap();
    app.skip_seen();
    enter(&app, &wid, SEC_OFFSET, "1.5");
    app.wait_contains("calliope-ui: player section offset refused text=1.5");
    ms(500);
    assert_eq!(
        std::fs::read(dirs.player_json(NOISY)).unwrap(),
        before,
        "player.json changed"
    );
    shot("player-tuning-invalid");
    app.key(&wid, "Escape");
    ms(200);

    // 6. Next: the start of section 2. Find start is disabled there and the field shows its offset.
    at(&app, &wid, BLANK);
    app.skip_seen();
    at(&app, &wid, SEC_NEXT);
    let l = jumped(&mut app, 1, "next");
    assert!((position_of(&l) - 3000).abs() <= 1, "{l}");
    ms(300);
    shot("player-tuning-section2");

    // 7. An offset in section 2 moves only its bar.
    app.skip_seen();
    enter(&app, &wid, SEC_OFFSET, "-8");
    let l = moved(&mut app);
    assert_eq!(field(&l, "index"), "1", "{l}");
    assert_eq!(field(&l, "steps"), "-8", "{l}");
    assert_eq!(field(&l, "applied"), "-8", "{l}");
    let v = wait_json(&dirs, NOISY, |v| (change_start(v, 1) - 2937.5).abs() < 0.01);
    assert!((change_start(&v, 0) - 1278.125).abs() < 0.01, "{v}");
    assert!((change_start(&v, 2) - 4200.0).abs() < 0.01, "{v}");

    // 8. Prev from the middle of section 2 goes to the first beat.
    enter(&app, &wid, TIME, "0:03.5");
    ms(300);
    app.skip_seen();
    at(&app, &wid, SEC_PREV);
    let l = jumped(&mut app, 0, "prev");
    assert!((position_of(&l) - 1278).abs() <= 1, "{l}");

    // 9. Next, Next: the last section, where Next is disabled.
    app.skip_seen();
    at(&app, &wid, SEC_NEXT);
    let l = jumped(&mut app, 1, "next");
    assert!((position_of(&l) - 2937).abs() <= 1, "{l}");
    at(&app, &wid, SEC_NEXT);
    let l = jumped(&mut app, 2, "next");
    assert!((position_of(&l) - 4200).abs() <= 1, "{l}");
    ms(300);
    shot("player-tuning-last");

    // 10. While playing, Next and |< keep the playback going (no count-in) and nothing but the tone is heard.
    app.skip_seen();
    at(&app, &wid, SEC_PREV);
    jumped(&mut app, 1, "prev");
    at(&app, &wid, SEC_PREV);
    jumped(&mut app, 0, "prev");
    ms(300);
    jump_while_playing(&mut app, &wid, &cap, SEC_NEXT, "Next");
    enter(&app, &wid, TIME, "0:03.5");
    ms(300);
    jump_while_playing(&mut app, &wid, &cap, SEC_START, "|<");

    // 11. The layout again.
    assert_tuning_layout(&app);
    finish(&app);
}

// ------------------------------------------------------------------ Detect BPM (gui-section-bpm-detect)

/// Track 304 ("With Tempo": backing 330 Hz, vocals 440 Hz, guitar 660 Hz, 22 050 Hz): a Click-on 100 BPM
/// section at 500 ms and a 120 BPM one at 17 800 ms, the backing selected.
fn detect_dirs(test: &str) -> Dirs {
    let dirs = player_dirs(test);
    std::fs::write(
        dirs.player_json(PL_TEMPO),
        r#"{"schema_version":7,"source":"backing:backing","tempo":{"beats_per_bar":4,"segments":[{"start_ms":500,"bpm":100,"found_ms":500,"metronome":true},{"start_ms":17800,"bpm":120,"detected_ms":17800,"metronome":false}]}}"#,
    )
    .unwrap();
    dirs
}

/// Enters `time` in the position field and waits for the seek.
fn go_to(app: &mut App, wid: &str, time: &str) {
    app.skip_seen();
    enter(app, wid, TIME, time);
    app.wait_contains("player seek position=");
}

/// Clicks the Detect BPM button and returns the backend's start line (or the refusal).
fn press_detect(app: &mut App, wid: &str) -> String {
    app.skip_seen();
    at(app, wid, SEC_DETECT);
    app.wait_line(
        |l| {
            l.contains("calliope: player detect refused")
                || (l.contains("calliope: player detect id=") && l.contains("from_ms="))
        },
        secs(10),
    )
}

/// The wait for the `player detected` line of the run, then the frontend's line for it.
fn detected(app: &mut App) -> String {
    let l = app.wait_line(|l| l.contains("calliope: player detected id="), secs(15));
    app.wait_line(
        |l| l.contains("calliope-ui: player detected index="),
        secs(10),
    );
    l
}

fn wait_phase_uploading(app: &mut App) {
    app.wait_line(
        |l| {
            l.contains("calliope: player detect id=")
                && ["phase=uploading", "phase=waiting", "phase=detecting"]
                    .iter()
                    .any(|p| l.contains(p))
        },
        secs(10),
    );
}

fn posts(dirs: &Dirs) -> usize {
    dirs.stems_log()
        .lines()
        .filter(|l| l.contains("method=POST") && l.contains("path=/v1/beats"))
        .count()
}

fn bpm0(v: &Value) -> Option<f64> {
    v["tempo"]["segments"][0]["bpm"].as_f64()
}

/// What the stub tracker was sent last: (seconds, 330 Hz power, 660 Hz power).
fn last_piece(dirs: &Dirs) -> (f64, f64, f64) {
    let pcm = decode(&dirs.base().join("stems-work/stub-tracker-last.flac"));
    let rate = 22050.0;
    (
        pcm.len() as f64 / 2.0 / rate,
        tone_power(&pcm, rate, 330.0),
        tone_power(&pcm, rate, 660.0),
    )
}

/// Detect BPM on the Start row: the piece, the source, the result and its texts, Cancel, the
/// result dropped by a removed section or another track, and a detection while playing with the Click on.
#[test]
#[ignore]
fn player_section_bpm_detect() {
    if !ready() {
        return;
    }
    let dirs = detect_dirs("player_section_bpm_detect");
    let (mut app, wid) = start_player_stems(&dirs, "bpm:93.4");
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    let cap = dirs.capture();

    // 1. The new button fits at 1280x800.
    ms(1000);
    assert_tuning_layout(&app);
    shot("player-detect");

    // 2. 7.2 s from the playhead, the backing; 93.4 BPM applied to section 0 only.
    go_to(&mut app, &wid, "0:10.5");
    let l = press_detect(&mut app, &wid);
    assert!(
        l.contains("index=0 source=backing:backing from_ms=10500 to_ms=17700"),
        "{l}"
    );
    let l = detected(&mut app);
    assert!(l.contains("new=93.4 hint=none applied=true"), "{l}");
    let v = wait_json(&dirs, PL_TEMPO, |v| bpm0(v) == Some(93.4));
    assert_eq!(
        v["tempo"]["segments"][0]["start_ms"].as_f64(),
        Some(500.0),
        "{v}"
    );
    assert_eq!(
        v["tempo"]["segments"][0]["found_ms"].as_f64(),
        Some(500.0),
        "{v}"
    );
    assert_eq!(
        v["tempo"]["segments"][1]["start_ms"].as_f64(),
        Some(17800.0),
        "{v}"
    );
    assert_eq!(
        v["tempo"]["segments"][1]["bpm"].as_f64(),
        Some(120.0),
        "{v}"
    );
    let (secs_sent, p330, p660) = last_piece(&dirs);
    assert!(
        (secs_sent - 7.2).abs() < 2.0 / 22050.0 + 0.001,
        "{secs_sent} s sent"
    );
    assert!(db(p330, p660) >= 20.0, "330={p330} 660={p660}");
    let parts: Vec<_> = std::fs::read_dir(dirs.track_dir(PL_TEMPO))
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(".calliope-beats-")
        })
        .collect();
    assert!(parts.is_empty(), "left over: {parts:?}");
    ms(300);
    shot("player-detect-done");

    // 3. Stops at the section's end.
    go_to(&mut app, &wid, "0:14.8");
    let l = press_detect(&mut app, &wid);
    assert!(l.contains("from_ms=14800 to_ms=17800"), "{l}");
    detected(&mut app);
    let (secs_sent, ..) = last_piece(&dirs);
    assert!((secs_sent - 3.0).abs() < 0.001, "{secs_sent} s sent");

    // 4. Less than a bar before the end: refused, the server not called, nothing saved.
    go_to(&mut app, &wid, "0:17.0");
    ms(700);
    let (before, saved) = (
        posts(&dirs),
        std::fs::read(dirs.player_json(PL_TEMPO)).unwrap(),
    );
    let l = press_detect(&mut app, &wid);
    assert!(
        l.contains("refused") && l.contains("reason=too-short"),
        "{l}"
    );
    app.wait_contains("calliope-ui: player detect error");
    ms(500);
    assert_eq!(posts(&dirs), before, "the server was called");
    assert_eq!(std::fs::read(dirs.player_json(PL_TEMPO)).unwrap(), saved);
    shot("player-detect-short");

    // 5. The selected source (Guitar), a result about twice the old one.
    set_tracker_mode(&dirs, "bpm:186.8");
    choose_source(&app, &wid, 2);
    app.wait_contains("player source key=stem:guitar");
    go_to(&mut app, &wid, "0:10.5");
    let l = press_detect(&mut app, &wid);
    assert!(l.contains("source=stem:guitar"), "{l}");
    let l = detected(&mut app);
    assert!(l.contains("new=186.8 hint=double applied=true"), "{l}");
    wait_json(&dirs, PL_TEMPO, |v| bpm0(v) == Some(186.8));
    let (_, p330, p660) = last_piece(&dirs);
    assert!(db(p660, p330) >= 20.0, "330={p330} 660={p660}");
    ms(300);
    shot("player-detect-double");
    at(&app, &wid, SEC_HALVE);
    wait_json(&dirs, PL_TEMPO, |v| bpm0(v) == Some(93.4));

    // 6. No steady beat: a message, the BPM stays.
    set_tracker_mode(&dirs, "irregular");
    press_detect(&mut app, &wid);
    let l = app.wait_line(|l| l.contains("calliope: player detect failed"), secs(15));
    assert!(l.contains("message=No steady beat"), "{l}");
    ms(1000);
    assert_eq!(bpm0(&wait_json(&dirs, PL_TEMPO, |_| true)), Some(93.4));
    shot("player-detect-failed");

    // 7. Cancel while it runs.
    set_tracker_mode(&dirs, "slow-bpm:150");
    press_detect(&mut app, &wid);
    wait_phase_uploading(&mut app);
    shot("player-detect-running");
    app.skip_seen();
    at(&app, &wid, SEC_DETECT);
    let l = app.wait_line(
        |l| l.contains("calliope: player detect cancelled"),
        secs(10),
    );
    assert!(l.contains("reason=button"), "{l}");
    ms(4000);
    assert_eq!(
        app.count("applied=true"),
        3,
        "only the three earlier results"
    );
    assert_eq!(bpm0(&wait_json(&dirs, PL_TEMPO, |_| true)), Some(93.4));
    shot("player-detect-cancelled");

    // 8. The section is removed during the run: the result is dropped.
    go_to(&mut app, &wid, "0:17.9");
    press_detect(&mut app, &wid);
    wait_phase_uploading(&mut app);
    app.skip_seen();
    at(&app, &wid, SEC_REMOVE);
    app.wait_contains("calliope: player section remove id=");
    let l = app.wait_line(|l| l.contains("calliope: player detected id="), secs(15));
    assert!(l.contains("applied=false reason=changed"), "{l}");
    let v = wait_json(&dirs, PL_TEMPO, |v| {
        v["tempo"]["segments"]
            .as_array()
            .is_some_and(|s| s.len() == 1)
    });
    assert_eq!(bpm0(&v), Some(93.4), "{v}");

    // 9. Playing with the Click on: the clicks follow the new BPM, the tone and the transport go on.
    set_tracker_mode(&dirs, "bpm:120");
    go_to(&mut app, &wid, "0:02.0");
    let m = mark(&app, &cap);
    let stops = app.count("calliope: player transport playing=false");
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(1500);
    press_detect(&mut app, &wid);
    let l = detected(&mut app);
    assert!(l.contains("new=120 ") && l.contains("applied=true"), "{l}");
    ms(2000);
    let end_stops = app.count("calliope: player transport playing=false");
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");
    assert_eq!(end_stops, stops, "playback stopped");
    let heard = since(&app, &cap, m);
    let on = click_onsets_ms(&heard, rate);
    let gaps: Vec<f64> = on.windows(2).map(|w| w[1] - w[0]).collect();
    let near = |g: f64, want: f64| (g - want).abs() <= 3.0;
    let old = gaps.iter().take_while(|g| near(**g, 642.0)).count();
    let new = gaps.iter().rev().take_while(|g| near(**g, 500.0)).count();
    assert!(old >= 1 && new >= 2, "click gaps {gaps:?} (onsets {on:?})");
    assert!(gaps.len() - old - new <= 1, "click gaps {gaps:?}");
    // the tone goes on through the edit
    let w = (rate / 100.0) as usize;
    let left: Vec<f32> = heard.chunks_exact(2).map(|c| c[0]).collect();
    // (the first 0.2 s and the pause at the end are left out)
    let rms: Vec<f32> = left[(rate / 5.0) as usize..left.len() - (rate / 5.0) as usize]
        .chunks_exact(w)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / w as f32).sqrt())
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2];
    let low: Vec<usize> = (0..rms.len()).filter(|&i| rms[i] < 0.5 * median).collect();
    assert!(
        low.is_empty(),
        "a gap in the tone: windows {low:?} of {} (median {median})",
        rms.len()
    );
    wait_json(&dirs, PL_TEMPO, |v| bpm0(v) == Some(120.0));

    // 10. Another track opened during a run: the result is dropped.
    set_tracker_mode(&dirs, "slow-bpm:150");
    go_to(&mut app, &wid, "0:10.5");
    press_detect(&mut app, &wid);
    wait_phase_uploading(&mut app);
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    assert_eq!(
        app.count("calliope: player detect cancelled"),
        2,
        "the run is cancelled by the other track"
    );
    assert_eq!(app.count("reason=closed"), 1);
    ms(4000);
    assert_eq!(app.count("applied=true"), 4, "the run was dropped");
    pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    let v = wait_json(&dirs, PL_TEMPO, |_| true);
    assert_eq!(bpm0(&v), Some(120.0), "{v}");

    // 11. Still fits.
    ms(1000);
    assert_tuning_layout(&app);
    finish(&app);
}

const TRANSPORT_FIXTURE: &str = r#"{"schema_version":7,"tempo":{"beats_per_bar":4,"segments":[{"start_ms":0,"bpm":120,"found_ms":0,"metronome":false},{"start_ms":15000,"bpm":100,"detected_ms":15000,"metronome":false}]}}"#;

/// The window x of `at_ms` on the 20 s waveform at 1280x800 with the tree folded.
fn wave_x(at_ms: i32) -> i32 {
    let (x0, x1, _, _) = wave_box(1280, 800, true);
    x0 + (x1 - x0) * at_ms / 20000
}

/// Waits for the frontend's line of a click on the waveform and returns (position, requested).
fn clicked(app: &mut App) -> (i64, i64) {
    let l = app.wait_contains("calliope-ui: player jump position=");
    (position_of(&l), field(&l, "requested").parse().unwrap())
}

/// Player transport: the layout, To start while playing, Rew / FF at the ends, a click on the
/// waveform (snapped to the beat, section selected, playing goes on), the bar and the label still
/// work, no tempo, and 1024x640.
#[test]
#[ignore]
fn player_transport() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_transport");
    std::fs::write(dirs.player_json(PL_TEMPO), TRANSPORT_FIXTURE).unwrap();
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    let cap = dirs.capture();
    let y = wave_box(1280, 800, true).2;

    // 1. Layout: nothing overflows at 1280x800 with the tree folded.
    ms(800);
    let l = last_layout(&app);
    let mut report = vec![format!("1280x800 tree=rail: {l}")];
    assert_eq!(field(&l, "overflow"), "0", "{l}");
    assert_eq!(field(&l, "hscroll"), "0", "{l}");
    shot("player-transport-1280");

    // 2. To start while playing: the jump is instant (no scrub gap) and the playback goes on.
    enter(&app, &wid, TIME, "0:12.0");
    app.wait_contains("player seek position=12000");
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    let rate = rate_of(&app);
    ms(500);
    let (stops, pauses) = (
        app.count("calliope: player transport playing=false"),
        app.count("player pause"),
    );
    let start = mark(&app, &cap);
    at(&app, &wid, TO_START);
    app.wait_contains("calliope-ui: player to-start position=0");
    ms(800);
    assert_eq!(app.count("player pause"), pauses, "To start paused");
    assert_eq!(
        app.count("calliope: player transport playing=false"),
        stops,
        "To start stopped the playback"
    );
    let heard = since(&app, &cap, start);
    let w = (rate / 100.0) as usize;
    let left: Vec<f32> = heard.chunks_exact(2).map(|c| c[0]).collect();
    let rms: Vec<f32> = left[(rate / 50.0) as usize..left.len() - (rate / 50.0) as usize]
        .chunks_exact(w)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / w as f32).sqrt())
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2];
    assert!(median > 0.01, "no sound after To start (median {median})");
    let low: Vec<usize> = (0..rms.len()).filter(|&i| rms[i] < 0.5 * median).collect();
    assert!(low.is_empty(), "a gap after To start: windows {low:?}");
    at(&app, &wid, PLAY);
    let l = app.wait_contains("player pause position=");
    assert!((300..3500).contains(&position_of(&l)), "{l}");

    // 3. Rew from 2 s stops at 0; FF from 17 s stops at the end (20 s).
    enter(&app, &wid, TIME, "0:02.0");
    app.wait_contains("player seek position=2000");
    at(&app, &wid, REW);
    app.wait_contains("player skip delta=-5000");
    wait_json(&dirs, PL_TEMPO, |v| v["position_ms"].as_i64() == Some(0));
    enter(&app, &wid, TIME, "0:17.0");
    app.wait_contains("player seek position=17000");
    at(&app, &wid, FF);
    app.wait_contains("player skip delta=5000");
    wait_json(&dirs, PL_TEMPO, |v| {
        v["position_ms"].as_i64() == Some(20000)
    });

    // 4. A click on the waveform: the nearest beat, the section under the click is the target.
    app.skip_seen();
    app.click(&wid, wave_x(10200), y);
    let (p, req) = clicked(&mut app);
    assert!((req - 10200).abs() <= 60 && p == 10000, "{p} {req}");
    at(&app, &wid, SEC_CLICK);
    app.wait_contains("player section flags index=0 metronome=true count_in=false");
    app.skip_seen();
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    ms(300);
    let pauses = app.count("player pause");
    app.click(&wid, wave_x(17300), y);
    let (p, req) = clicked(&mut app);
    assert!((req - 17300).abs() <= 60 && p == 17400, "{p} {req}");
    ms(400);
    assert_eq!(app.count("player pause"), pauses, "the click paused");
    app.skip_seen();
    at(&app, &wid, SEC_CLICK);
    app.wait_contains("player section flags index=1 metronome=true count_in=false");
    at(&app, &wid, PLAY);
    app.wait_contains("player pause position=");

    // 5. A bar drag and a label click are not seeks.
    let jumps = app.count("player jump");
    let seeks = app.count("player seek");
    app.drag(&wid, wave_x(15000), wave_x(15000) + 20, y, || ());
    moved(&mut app);
    at(&app, &wid, WAVE_LABEL0);
    ms(400);
    shot("player-transport-overlay");
    app.key(&wid, "Escape");
    ms(200);
    assert_eq!(
        app.count("player jump"),
        jumps,
        "a bar or label click jumped"
    );
    assert_eq!(app.count("player seek"), seeks);

    // 6. No tempo: the click goes to the clicked position.
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    app.skip_seen();
    app.click(&wid, wave_x(10200), y);
    let (p, req) = clicked(&mut app);
    assert!(
        (req - 10200).abs() <= 60 && (p - req).abs() <= 1,
        "{p} {req}"
    );

    // 7. 1024x640, tree folded and shown: nothing clipped sideways.
    size(&wid, 1024, 640);
    for tree in ["rail", "shown"] {
        if (tree == "shown") == collapsed {
            app.key(&wid, "ctrl+l");
            app.wait_line(|l| l.contains("player tree collapsed="), secs(5));
            collapsed = !collapsed;
        }
        settle();
        ms(700);
        let l = last_layout(&app);
        report.push(format!("1024x640 tree={tree}: {l}"));
        let num = |k: &str| field(&l, k).parse::<i32>().unwrap();
        assert!(num("playback_w") <= num("width"), "{l}");
        assert_eq!(num("hscroll"), 0, "{l}");
        shot(&format!("player-transport-1024-{tree}"));
    }
    std::fs::write(
        repo().join("target/gui-shots/player-transport-layout.txt"),
        report.join("\n") + "\n",
    )
    .unwrap();
    finish(&app);
}

/// The frames in the data chunk of a 32-bit float stereo WAV.
fn wav_frames(path: &std::path::Path) -> usize {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut at = 12;
    while at + 8 <= b.len() {
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        if &b[at..at + 4] == b"data" {
            return len / 8;
        }
        at += 8 + len + len % 2;
    }
    panic!("no data chunk in {}", path.display());
}

/// Resizes the window and returns the `player layout` line logged for the new size.
fn relayout(app: &mut App, wid: &str, w: u32, h: u32) -> String {
    size(wid, w, h + 20); // not smaller: 1024x640 is the smallest window
    app.skip_seen();
    size(wid, w, h);
    app.wait_contains("player layout overflow=")
}

/// The point `name=x,y` of a `player layout` line.
fn point(l: &str, name: &str) -> (i32, i32) {
    let v = field(l, name);
    let (x, y) = v.split_once(',').unwrap_or_else(|| panic!("{name} in {l}"));
    (x.parse().unwrap(), y.parse().unwrap())
}

/// "To Tascam": the current loop goes to `MUSIC/practice` of a drive that is picked once; the
/// overwrite question, the remembered drive and Cancel. The drives are temporary folders and the
/// folder dialog is the scripted one. Screenshots: `target/gui-shots/player-tascam-*.png`.
#[test]
#[ignore]
fn loop_export_tascam() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_tascam");
    let drive = dirs.base().join("T");
    let fresh = dirs.base().join("T2");
    for d in [&drive, &fresh] {
        std::fs::create_dir_all(d.join("MUSIC")).unwrap();
    }
    let answers = dirs.base().join("answers");
    std::fs::write(&answers, format!("export-tascam {}\n", drive.display())).unwrap();
    let answers = answers.display().to_string();
    let env = [("CALLIOPE_E2E_DIALOG_ANSWERS", answers.as_str())];
    let practice = drive.join("MUSIC/practice");
    let loop1 = practice.join("With Tempo - The Example Band - loop 1.wav");
    let loop2 = practice.join("With Tempo - The Example Band - loop 2.wav");

    // 1. Loop 1 while playing: one dialog, the loop's 4 s, and the playback goes on.
    let (mut app, wid) = start_player_with(&dirs, &env);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    ms(400);
    let l = last_layout(&app);
    let tascam = point(&l, "tascam");
    assert_eq!(tascam.1, LOOP_PLAY.1, "not on the playback row: {l}");
    at(&app, &wid, PLAY);
    app.wait_contains("player play");
    app.skip_seen();
    at(&app, &wid, tascam);
    let done = app.wait_contains("calliope: export done");
    assert!(done.contains(&loop1.display().to_string()), "{done}");
    assert_eq!(wav_frames(&loop1), 176_400);
    // The transport only logs changes: it said playing and has not said anything else since.
    let lines = app.all_lines();
    let last = lines
        .iter()
        .rfind(|l| l.contains("player transport"))
        .unwrap();
    assert!(last.contains("playing=true"), "{last}");
    assert_eq!(app.count("dialog start kind=export-tascam"), 1);
    at(&app, &wid, PLAY);
    app.wait_contains("player pause");

    // 2. Loop 2 counts in (4 beats at 90 BPM): no dialog.
    at(&app, &wid, LOOP_NEXT);
    wait_json(&dirs, PL_TEMPO, |v| v["current_loop"] == "loop-2");
    app.skip_seen();
    at(&app, &wid, tascam);
    app.wait_contains("dialog skipped kind=export-tascam");
    app.wait_contains("calliope: export done");
    assert_eq!(wav_frames(&loop2), 117_600 + 117_600);
    assert_eq!(app.count("dialog start kind=export-tascam"), 1);

    // 4. Layout with the result shown (before 3: pressing the button again clears it).
    ms(300);
    let l = relayout(&mut app, &wid, 1280, 800);
    println!("LAYOUT 1280x800 tree folded, result shown: {l}");
    assert_full_width(&l);
    assert_eq!(field(&l, "hscroll"), "0", "{l}");
    assert_eq!(point(&l, "tascam"), tascam, "{l}");
    shot("player-tascam-1280");
    for (tree, name) in [
        ("folded", "player-tascam-1024-folded"),
        ("shown", "player-tascam-1024"),
    ] {
        if tree == "shown" {
            app.key(&wid, "ctrl+l");
            app.wait_contains("player tree collapsed=false");
        }
        let l = relayout(&mut app, &wid, 1024, 640);
        println!("LAYOUT 1024x640 tree {tree}, result shown: {l}");
        assert_eq!(field(&l, "hscroll"), "0", "{l}");
        app.wheel(&wid, 800, 400, false, 40);
        ms(400);
        shot(name);
        app.wheel(&wid, 800, 400, true, 40);
        ms(300);
    }
    size(&wid, 1280, 800);
    app.key(&wid, "ctrl+l");
    app.wait_contains("player tree collapsed=true");
    settle();

    // 3. The same loop again: the question; Escape leaves the file as it was.
    let before = std::fs::read(&loop2).unwrap();
    app.skip_seen();
    at(&app, &wid, tascam);
    app.wait_contains("export prepare target=tascam-loop result=plan exists=true");
    ms(500);
    shot("player-tascam-question");
    app.key(&wid, "Escape");
    app.wait_contains("export confirm answer=no");
    ms(500);
    assert!(before == std::fs::read(&loop2).unwrap(), "the file changed");
    assert_eq!(app.count("export start job="), 2);
    finish(&app);
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));

    // 5. After a restart the drive is used without a dialog; without its MUSIC folder it is asked
    //    for again, and with no answer left nothing is written.
    let (mut app, wid) = start_player_with(&dirs, &env);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    app.skip_seen();
    at(&app, &wid, tascam);
    app.wait_contains("dialog skipped kind=export-tascam");
    app.wait_contains("export prepare target=tascam-loop result=plan exists=true");
    ms(500);
    app.key(&wid, "Tab Return");
    app.wait_contains("export confirm answer=yes");
    app.wait_contains("calliope: export done");
    assert_eq!(app.count("dialog start kind=export-tascam"), 0);
    std::fs::rename(drive.join("MUSIC"), drive.join("MUSIC-away")).unwrap();
    let before = snapshot(&drive);
    ms(500);
    app.skip_seen();
    at(&app, &wid, tascam);
    app.wait_contains("dialog start kind=export-tascam");
    app.wait_contains("export prepare target=tascam-loop result=cancelled");
    ms(500);
    assert!(before == snapshot(&drive), "the drive changed");
    assert!(!drive.join("MUSIC").exists());
    assert_eq!(app.count("export start job="), 1);
    finish(&app);
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));

    // 6. Cancel in the middle of a slowed export to a fresh drive leaves its MUSIC empty.
    std::fs::write(
        dirs.base().join("answers"),
        format!("export-tascam {}\n", fresh.display()),
    )
    .unwrap();
    let paced = [env[0], ("CALLIOPE_E2E_EXPORT_PACE", "1")];
    let (mut app, wid) = start_player_with(&dirs, &paced);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "with tempo", PL_TEMPO);
    app.skip_seen();
    at(&app, &wid, tascam);
    app.wait_contains("export start job=");
    ms(1000);
    at(&app, &wid, tascam); // it reads "Cancel" now
    app.wait_contains("calliope: export cancelled");
    assert_eq!(app.count("calliope: export done"), 0);
    let left: Vec<_> = std::fs::read_dir(fresh.join("MUSIC"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
    finish(&app);
}

// ------------------------------------------------------------------ Tablature (gui-tablatures)

/// The lines of `what` logged so far; the last one.
fn last_line(app: &App, what: &str) -> String {
    app.all_lines()
        .into_iter()
        .rev()
        .find(|l| l.contains(what))
        .unwrap_or_else(|| panic!("no line with {what}"))
}

/// The layout once the pane has settled (it is logged 300 ms after a change).
fn tab_layout(app: &App) -> String {
    ms(800);
    last_layout(app)
}

/// Clicks the control `name` of the last layout line.
fn press(app: &App, wid: &str, name: &str) {
    let l = tab_layout(app);
    at(app, wid, point(&l, name));
}

/// Waits for a `tab view` line that shows at least one row and satisfies `ok`.
fn tab_view(app: &mut App, ok: impl Fn(&str) -> bool) -> String {
    app.wait_line(
        |l| l.contains("tab view rows=") && field(l, "shown") != "0" && ok(l),
        secs(15),
    )
}

fn num(line: &str, name: &str) -> i64 {
    field(line, name)
        .parse()
        .unwrap_or_else(|_| panic!("{name} in {line}"))
}

/// Picks entry `steps` below the first one of the dropdown `name`.
fn choose_entry(app: &App, wid: &str, name: &str, steps: usize) {
    press(app, wid, name);
    ms(500);
    app.key(wid, "Home");
    for _ in 0..steps {
        app.key(wid, "Down");
    }
    app.key(wid, "Return");
    ms(300);
}

/// Waits until `tablature.json` of the track satisfies `ok`.
fn wait_tablature_json(dirs: &Dirs, ok: impl Fn(&Value) -> bool) -> Value {
    wait_file(&dirs.track_dir(PL_PRACTICE).join("tablature.json"), ok)
}

fn wait_settings(dirs: &Dirs, ok: impl Fn(&Value) -> bool) -> Value {
    wait_file(&dirs.app_config().join("settings.json"), ok)
}

fn wait_file(path: &std::path::Path, ok: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + secs(5);
    loop {
        if let Some(v) = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            if ok(&v) {
                return v;
            }
        }
        assert!(Instant::now() < end, "{}: not as expected", path.display());
        ms(100);
    }
}

/// `setxkbmap` on the test's own X server, never on another one.
fn keyboard_layout(layout: &str) {
    let display = std::env::var("DISPLAY").unwrap();
    let n: u32 = display.trim_start_matches(':').parse().unwrap();
    assert!(n >= 190, "not the private display: {display}");
    let s = std::process::Command::new("setxkbmap")
        .args(["-display", &display, layout])
        .status()
        .unwrap();
    assert!(s.success(), "setxkbmap {layout}");
    ms(500);
}

/// Presses `keys` and waits for the Player to take it as `key`, then for `effect`.
fn player_key(app: &mut App, wid: &str, keys: &str, key: &str, effect: &str) -> String {
    app.skip_seen();
    app.key(wid, keys);
    app.wait_line(|l| l.ends_with(&format!("player key={key}")), secs(10));
    if effect.is_empty() {
        return String::new();
    }
    app.wait_contains(effect)
}

fn set_theme(dirs: &Dirs, theme: &str) {
    let file = dirs.app_config().join("settings.json");
    let mut v: Value = std::fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    v["theme"] = theme.into();
    std::fs::create_dir_all(dirs.app_config()).unwrap();
    std::fs::write(file, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}

/// A screenshot with the pointer over the footer, so that no tooltip lies over the tab.
fn tab_shot(app: &App, wid: &str, name: &str) {
    app.wheel(wid, 600, size_of(wid).1 - 8, false, 0);
    ms(700);
    shot(name);
}

fn size_of(wid: &str) -> (i32, i32) {
    geometry(wid).1
}

/// Resizes the window, sets the tree and returns the measures of the state shown.
fn measure(app: &App, what: &str, report: &mut Vec<String>) -> String {
    let l = tab_layout(app);
    let v = last_line(app, "tab view rows=");
    assert_eq!(field(&l, "hscroll"), "0", "{what}: {l}");
    report.push(format!(
        "{what}: box_h={} overflow={} width={} rows={} shown={} bars={} zoom={}",
        field(&l, "box_h"),
        field(&l, "overflow"),
        field(&l, "width"),
        field(&v, "rows"),
        field(&v, "shown"),
        field(&v, "bars"),
        field(&v, "zoom"),
    ));
    l
}

/// The tablature box on the real screen: Browse and Add, files that cannot be shown, zoom, lane,
/// paging, the keys with everything hidden (also on a German keyboard), playback while the tab is
/// worked on, the choices after a restart and the layout in the sizes and themes. Screenshots go to
/// `target/gui-shots/tab-*.png` for a look, the measured heights to `tab-layout.txt`.
#[test]
#[ignore]
fn player_tablature() {
    if !ready() || !have("setxkbmap") {
        return;
    }
    let dirs = player_dirs("player_tablature");
    // Without clicks, so that only the tone is heard.
    std::fs::write(
        dirs.player_json(PL_PRACTICE),
        r#"{"schema_version":7,"tempo":{"beats_per_bar":4,"segments":[
            {"start_ms":0,"bpm":120,"found_ms":0,"metronome":false}]}}"#,
    )
    .unwrap();
    let media = dirs.base().join("media");
    std::fs::create_dir_all(&media).unwrap();
    let mut script = String::new();
    for f in ["band.gp", "solo.gp", "song.tg", "damaged.gp"] {
        std::fs::copy(
            root().join("tests/fixtures/tablature").join(f),
            media.join(f),
        )
        .unwrap();
        script += &format!("add-tablature {}\n", media.join(f).display());
    }
    let answers = dirs.base().join("answers");
    std::fs::write(&answers, script).unwrap();
    let answers = answers.display().to_string();
    let env = [("CALLIOPE_E2E_DIALOG_ANSWERS", answers.as_str())];
    set_theme(&dirs, "dark");
    // Its own X server: the keyboard layout is changed, also when the suite runs on a real display.
    let _display = BigDisplay::start(&dirs);
    let (mut app, wid) = start_player_with(&dirs, &env);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let cap = dirs.capture();
    let mut report = Vec::new();

    // 1. No tab; state A fits at 1280x800. Browse adds `band.gp`: the first guitar lane, and the
    //    panels are hidden since there is no room for a row.
    let l = tab_layout(&app);
    assert_eq!(field(&l, "overflow"), "0", "{l}");
    assert_eq!(field(&l, "hscroll"), "0", "{l}");
    report.push(format!("A without a tab: box_h={}", field(&l, "box_h")));
    tab_shot(&app, &wid, "tab-D-1280-dark");
    app.skip_seen();
    at(&app, &wid, point(&l, "browse"));
    app.wait_contains("tablature added id=0199c0a0-0000-7000-8000-000000000301 name=band.gp");
    let open = app.wait_contains("tab open name=band.gp");
    assert_eq!(
        (
            field(&open, "bars"),
            field(&open, "lanes"),
            field(&open, "lane")
        ),
        ("40".into(), "4".into(), "1".into()),
        "{open}"
    );
    app.wait_contains("player hidden=panels via=add");
    let v = tab_view(&mut app, |_| true);
    assert_eq!(field(&v, "top"), "0", "{v}");
    measure(&app, "B 1280x800 rail", &mut report);
    tab_shot(&app, &wid, "tab-B-1280-dark");

    // 2. A second file, then two that cannot be shown; the track plays with such a file.
    app.skip_seen();
    press(&app, &wid, "tab_add");
    let open = app.wait_contains("tab open name=solo.gp");
    assert_eq!(field(&open, "lanes"), "1", "{open}");
    let l = tab_layout(&app);
    assert_eq!(field(&l, "tab_lane"), "none", "{l}");
    for (name, reason) in [("song.tg", "unsupported"), ("damaged.gp", "damaged")] {
        app.skip_seen();
        press(&app, &wid, "tab_add");
        app.wait_contains(&format!("tab failed name={name} reason={reason}"));
        ms(500);
        tab_shot(&app, &wid, &format!("tab-message-{reason}"));
    }
    player_key(&mut app, &wid, "space", "Space", "player play");
    ms(500);
    player_key(&mut app, &wid, "space", "Space", "player pause");

    // 3. Back to `band.gp` (the first entry): zoom, lane, Page Down and the wheel.
    app.skip_seen();
    choose_entry(&app, &wid, "tab_select", 0);
    let first = tab_view(&mut app, |_| true);
    player_key(&mut app, &wid, "minus", "-", "");
    tab_view(&mut app, |l| field(l, "zoom") == "90");
    app.skip_seen();
    press(&app, &wid, "zoom_in");
    let v = tab_view(&mut app, |l| field(l, "zoom") == "100");
    assert_eq!(field(&v, "rows"), field(&first, "rows"), "{v}");
    app.skip_seen();
    choose_entry(&app, &wid, "tab_lane", 2);
    tab_view(&mut app, |_| true);
    wait_tablature_json(&dirs, |v| v["tabs"]["band.gp"]["lane"] == 2);
    let v = last_line(&app, "tab view rows=");
    let shown = num(&v, "shown");
    player_key(&mut app, &wid, "Next", "PageDown", "");
    let down = tab_view(&mut app, |_| true);
    assert_eq!(num(&down, "top"), shown, "Page Down: {down}");
    player_key(&mut app, &wid, "Prior", "PageUp", "");
    tab_view(&mut app, |l| field(l, "top") == "0");
    // One notch of the wheel is one row.
    let y = point(&tab_layout(&app), "tab_select").1 + 160;
    app.skip_seen();
    app.wheel(&wid, 700, y, false, 1);
    let l = tab_view(&mut app, |_| true);
    assert_eq!(field(&l, "top"), "1", "one notch down: {l}");
    app.skip_seen();
    app.wheel(&wid, 700, y, false, 2);
    tab_view(&mut app, |l| field(l, "top") == "3");
    app.skip_seen();
    app.wheel(&wid, 700, y, true, 3);
    tab_view(&mut app, |l| field(l, "top") == "0");

    // Hide all, then everything with the keys.
    app.skip_seen();
    press(&app, &wid, "hide_all");
    app.wait_contains("player hidden=all via=button");
    measure(&app, "C 1280x800 rail", &mut report);
    tab_shot(&app, &wid, "tab-C-1280-dark");
    player_key(&mut app, &wid, "space", "Space", "player play");
    ms(600);
    player_key(
        &mut app,
        &wid,
        "s",
        "s",
        "calliope-ui: player to-start position=0",
    );
    player_key(&mut app, &wid, "period", ".", "player skip delta=5000");
    player_key(&mut app, &wid, "n", "n", "player loop add");
    player_key(&mut app, &wid, "p", "p", "player loop play");
    ms(600);
    tab_shot(&app, &wid, "tab-C-1280-playing");
    player_key(&mut app, &wid, "p", "p", "player loop stop");
    player_key(&mut app, &wid, "l", "l", "player loop flags");
    player_key(&mut app, &wid, "c", "c", "player loop flags");
    player_key(&mut app, &wid, "t", "t", "player training index=0 on=true");
    player_key(
        &mut app,
        &wid,
        "m",
        "m",
        "player section flags index=0 metronome=true",
    );
    tab_shot(&app, &wid, "tab-C-1280-chips");
    player_key(
        &mut app,
        &wid,
        "bracketleft",
        "[",
        "player speed percent=95 via=key",
    );
    player_key(
        &mut app,
        &wid,
        "BackSpace",
        "Backspace",
        "player speed percent=100 via=reset",
    );
    player_key(&mut app, &wid, "h", "h", "player hidden=none via=key");
    player_key(&mut app, &wid, "h", "h", "player hidden=all via=key");
    player_key(&mut app, &wid, "shift+question", "?", "");
    ms(600);
    tab_shot(&app, &wid, "tab-shortcuts");
    // Under the open list no key acts; `?` closes it.
    let keys = app.count("player key=");
    app.key(&wid, "n");
    app.key(&wid, "question");
    ms(600);
    assert_eq!(app.count("player key="), keys, "a key acted under the list");
    player_key(&mut app, &wid, "n", "n", "player loop add");

    // A German keyboard: `[` is AltGr+8, `?` is Shift+ß.
    keyboard_layout("de");
    player_key(
        &mut app,
        &wid,
        "ISO_Level3_Shift+8",
        "[",
        "player speed percent=95 via=key",
    );
    player_key(&mut app, &wid, "shift+ssharp", "?", "");
    ms(500);
    app.key(&wid, "Escape");
    ms(500);
    keyboard_layout("us");
    player_key(
        &mut app,
        &wid,
        "BackSpace",
        "Backspace",
        "player speed percent=100 via=reset",
    );

    // 4. Playback goes on while a tab is opened, zoomed five times and its lane changed. The loops
    //    repeat and count in, so go back to a plain run from the start.
    player_key(&mut app, &wid, "t", "t", "player training");
    player_key(&mut app, &wid, "c", "c", "player loop flags");
    player_key(&mut app, &wid, "m", "m", "metronome=false");
    player_key(
        &mut app,
        &wid,
        "s",
        "s",
        "calliope-ui: player to-start position=0",
    );
    choose_entry(&app, &wid, "tab_select", 1);
    tab_view(&mut app, |_| true);
    let pauses = app.count("player pause");
    let start = mark(&app, &cap);
    let began = Instant::now();
    player_key(&mut app, &wid, "space", "Space", "player play");
    let rate = rate_of(&app);
    app.skip_seen();
    choose_entry(&app, &wid, "tab_select", 0);
    tab_view(&mut app, |_| true);
    for (i, zoom) in ["110", "120", "130", "120", "110"].iter().enumerate() {
        app.skip_seen();
        app.key(&wid, if i < 3 { "plus" } else { "minus" });
        tab_view(&mut app, |l| field(l, "zoom") == *zoom);
    }
    app.skip_seen();
    choose_entry(&app, &wid, "tab_lane", 1);
    tab_view(&mut app, |_| true);
    ms(500);
    let worked = began.elapsed();
    assert_eq!(app.count("player pause"), pauses, "playback paused");
    player_key(&mut app, &wid, "space", "Space", "player pause");
    wait_tablature_json(&dirs, |v| v["tabs"]["band.gp"]["lane"] == 1);
    wait_settings(&dirs, |v| v["tab_zoom"] == 110);
    let heard = since(&app, &cap, start);
    let t0 = tone_start_ms(&heard, rate, 330.0).expect("the backing starts");
    let w = (rate / 100.0) as usize;
    let left: Vec<f32> = heard
        .chunks_exact(2)
        .skip((t0 * rate / 1000.0) as usize)
        .map(|c| c[0])
        .collect();
    // (the first 0.1 s and the pause at the end are left out)
    let rms: Vec<f32> = left[w * 10..left.len() - w * 20]
        .chunks_exact(w)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / w as f32).sqrt())
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2];
    let low: Vec<usize> = (0..rms.len()).filter(|&i| rms[i] < 0.5 * median).collect();
    let audio = format!(
        "audio: {} windows of 10 ms, {:.1} s of work, median rms {median:.4}, lowest {:.4}, below half: {}",
        rms.len(),
        worked.as_secs_f64(),
        sorted[0],
        low.len()
    );
    println!("{audio}");
    report.push(audio);
    assert!(median > 0.01, "no tone");
    assert!(
        rms.len() as f64 >= worked.as_secs_f64() * 80.0,
        "the capture is shorter than the work"
    );
    assert!(low.is_empty(), "a gap in the tone: windows {low:?}");

    // 5. Restart, in the light theme: tab, lane, zoom and the hide state are back.
    app.key(&wid, "minus");
    wait_settings(&dirs, |v| v["tab_zoom"] == 100);
    app.key(&wid, "minus");
    wait_settings(&dirs, |v| v["tab_zoom"] == 90);
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    finish(&app);
    set_theme(&dirs, "light");
    let (mut app, wid) = start_player_with(&dirs, &env);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
    let open = app
        .all_lines()
        .into_iter()
        .find(|l| l.contains("tab open name="))
        .unwrap_or_else(|| app.wait_contains("tab open name="));
    assert_eq!(
        (field(&open, "name"), field(&open, "lane")),
        ("band.gp".into(), "1".into()),
        "{open}"
    );
    ms(800);
    let v = last_line(&app, "tab view rows=");
    assert_eq!(field(&v, "zoom"), "90", "{v}");
    let l = tab_layout(&app);
    assert_eq!(field(&l, "sections_w"), "0", "not hidden: {l}");
    assert_eq!(field(&l, "playback_w"), "0", "not hidden: {l}");
    assert_eq!(field(&l, "hide_panels"), "none", "not hide all: {l}");
    player_key(&mut app, &wid, "plus", "+", "");
    tab_view(&mut app, |l| field(l, "zoom") == "100");

    // 6. The states at both sizes, light; then dark again at 1024x640; the tree shown.
    for theme in ["light", "dark"] {
        if theme == "dark" {
            app.close_gracefully(&wid);
            app.wait_exit(secs(5));
            finish(&app);
            set_theme(&dirs, "dark");
            app = start_player_with(&dirs, &env).0;
        }
        let wid = app.wid();
        if theme == "dark" {
            let mut collapsed = false;
            pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);
        }
        for (w, h) in [(1280u32, 800u32), (1024, 640)] {
            size(&wid, w, h);
            for state in ["C", "A", "B"] {
                // `H` goes to "all" and back; the button to "panels".
                let l = tab_layout(&app);
                match state {
                    "C" => {
                        if field(&l, "playback_w") != "0" {
                            app.key(&wid, "h");
                        }
                    }
                    "A" => {
                        if field(&l, "playback_w") == "0" {
                            app.key(&wid, "h");
                        } else {
                            press(&app, &wid, "hide_panels");
                        }
                    }
                    _ => press(&app, &wid, "hide_panels"),
                }
                let what = format!("{state} {w}x{h} rail {theme}");
                let l = measure(&app, &what, &mut report);
                if state == "A" && w == 1280 {
                    assert_eq!(field(&l, "overflow"), "0", "{l}");
                }
                tab_shot(&app, &wid, &format!("tab-{state}-{w}-{theme}"));
            }
        }
    }
    let wid = app.wid();
    app.key(&wid, "ctrl+l");
    app.wait_contains("player tree collapsed=false");
    for (w, h) in [(1280u32, 800u32), (1024, 640)] {
        size(&wid, w, h);
        for state in ["B", "A", "C"] {
            let l = tab_layout(&app);
            match state {
                // The search box has the focus: the buttons, not the keys.
                "B" => {
                    if field(&l, "playback_w") == "0" {
                        press(&app, &wid, "hide_all");
                        press(&app, &wid, "hide_panels");
                    } else if field(&l, "sections_w") != "0" {
                        press(&app, &wid, "hide_panels");
                    }
                }
                "A" => press(&app, &wid, "hide_panels"),
                _ => press(&app, &wid, "hide_all"),
            }
            measure(&app, &format!("{state} {w}x{h} tree shown"), &mut report);
            tab_shot(&app, &wid, &format!("tab-{state}-{w}-tree"));
        }
    }
    println!("{}", report.join("\n"));
    std::fs::write(
        repo().join("target/gui-shots/tab-layout.txt"),
        report.join("\n") + "\n",
    )
    .unwrap();
    finish(&app);
}

/// Every format the spec promises, opened in the real webview under its content security policy:
/// Guitar Pro 3, 4, 5.10 and 6, and MusicXML plain, UTF-16 and compressed. One has a long name
/// with diacritics, and a refused Add shows its message above the tab. The fixtures are our own
/// (make-fixtures.mjs). Screenshots: `target/gui-shots/tab-format-*.png`.
#[test]
#[ignore]
fn player_tablature_formats() {
    if !ready() {
        return;
    }
    let dirs = player_dirs("player_tablature_formats");
    let media = dirs.base().join("media");
    std::fs::create_dir_all(&media).unwrap();
    let long =
        "Ștefan's strofă & refren - the second version of the whole song, as played live (final).mxl";
    let files = [
        ("formats.gp3", "formats.gp3"),
        ("formats.gp4", "formats.gp4"),
        ("formats-510.gp5", "formats-510.gp5"),
        ("formats.gpx", "formats.gpx"),
        ("formats.musicxml", "formats.musicxml"),
        ("formats.xml", "formats.xml"),
        ("formats.mxl", long),
    ];
    let mut script = String::new();
    for (from, to) in files {
        std::fs::copy(
            root().join("tests/fixtures/tablature").join(from),
            media.join(to),
        )
        .unwrap();
        script += &format!("add-tablature {}\n", media.join(to).display());
    }
    script += &format!("add-tablature {}\n", media.join("formats.gp3").display());
    let answers = dirs.base().join("answers");
    std::fs::write(&answers, script).unwrap();
    let answers = answers.display().to_string();
    let env = [("CALLIOPE_E2E_DIALOG_ANSWERS", answers.as_str())];
    set_theme(&dirs, "dark");
    let (mut app, wid) = start_player_with(&dirs, &env);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "practice song", PL_PRACTICE);

    for (i, (_, name)) in files.iter().enumerate() {
        app.skip_seen();
        press(&app, &wid, if i == 0 { "browse" } else { "tab_add" });
        let open = app.wait_contains(&format!("tab open name={name} bars="));
        assert!(open.contains(" bars=5 lanes=2 lane=0 "), "{open}");
        let v = tab_view(&mut app, |_| true);
        assert_eq!(field(&v, "bars"), "1-5", "{name}: {v}");
        tab_shot(&app, &wid, &format!("tab-format-{i}"));
    }
    // The same name again: refused, and said in the header without moving the tab.
    let before = tab_layout(&app);
    app.skip_seen();
    press(&app, &wid, "tab_add");
    app.wait_contains("error add_tablature: \"formats.gp3\" is already in this track");
    tab_shot(&app, &wid, "tab-format-refused");
    let after = tab_layout(&app);
    assert_eq!(
        (field(&before, "box_h"), field(&before, "tab_select")),
        (field(&after, "box_h"), field(&after, "tab_select")),
        "the tab moved"
    );
    finish(&app);
}

// ---- tablature that follows the recording (gui-tablature-sync task 14) ----

/// The bars of `sync.gp` as played.
const SYNC_BARS: usize = 32;
/// The long track repeats the band this often: a sync that takes long enough to be cancelled.
const LONG_REPEATS: usize = 8;

fn write_flac(path: &std::path::Path, channels: usize, samples: &[f32]) {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let data: Vec<i32> = samples
        .iter()
        .flat_map(|&s| {
            std::iter::repeat_n((s * 12_000.0).clamp(-32_768.0, 32_767.0) as i32, channels)
        })
        .collect();
    let config = flacenc::config::Encoder::default().into_verified().unwrap();
    let rate = calliope_tabsync::synth::RATE as usize;
    let source = flacenc::source::MemSource::from_samples(&data, channels, 16, rate);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size).unwrap();
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).unwrap();
    std::fs::write(path, sink.as_slice()).unwrap();
}

/// Where the bars of the generated band are, in seconds (then the end of the last one).
fn band_clock() -> Vec<f64> {
    calliope_tabsync::synth::clock(0, SYNC_BARS as u32)
}

/// The Player fixture with two tracks that have `sync.gp` and stems of the generated band playing
/// it: "Sync Song" (its backing: a quiet tone and a click on every bar line) and "Long Song" (the
/// band `LONG_REPEATS` times over, its backing only the tone).
fn sync_dirs(test: &str) -> Dirs {
    use calliope_tabsync::synth::{render, RATE};
    use calliope_tabsync::{Group, TabEvents};
    let dirs = player_dirs(test);
    let events: TabEvents =
        serde_json::from_str(include_str!("fixtures/tablature/sync-events.json")).unwrap();
    let times = band_clock();
    let parts = render(&events, &times, 0);
    let rate = f64::from(RATE);
    let tone = |frames: usize| -> Vec<f32> {
        (0..frames)
            .map(|i| (0.4 * (std::f64::consts::TAU * 330.0 * i as f64 / rate).sin()) as f32)
            .collect()
    };
    let template: Value =
        serde_json::from_slice(&std::fs::read(dirs.track_json(PL_PRACTICE)).unwrap()).unwrap();
    for (id, title, repeats) in [
        (PL_PRACTICE, "Sync Song", 1),
        (PL_STEMS, "Long Song", LONG_REPEATS),
    ] {
        let dir = dirs.track_dir(id);
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["stems", "backings"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let mut stems = Vec::new();
        for (group, samples) in &parts {
            let name = match group {
                Group::Guitar => "guitar",
                Group::Bass => "bass",
                Group::Drums => "drums",
                Group::Rest => "other",
            };
            write_flac(
                &dir.join(format!("stems/{name}.flac")),
                1,
                &samples.repeat(repeats),
            );
            stems.push(serde_json::json!({"name": name, "file": format!("stems/{name}.flac")}));
        }
        let mut backing = tone(parts[0].1.len() * repeats);
        if repeats == 1 {
            for t in &times[..SYNC_BARS] {
                let start = (t * rate).round() as usize;
                for i in 0..(0.02 * rate) as usize {
                    backing[start + i] +=
                        (2.0 * (std::f64::consts::TAU * 2000.0 * i as f64 / rate).sin()) as f32;
                }
            }
        }
        write_flac(&dir.join("backings/backing.flac"), 2, &backing);
        let mut track = template.clone();
        track["id"] = id.into();
        track["title"] = title.into();
        track["original"] = Value::Null;
        track["stems"] = stems.into();
        track["tablatures"] = serde_json::json!(["sync.gp", "band.gp"]);
        track["backings"][0]["mix"] = serde_json::json!({"stems": []});
        std::fs::write(
            dirs.track_json(id),
            serde_json::to_vec_pretty(&track).unwrap(),
        )
        .unwrap();
        for f in ["sync.gp", "band.gp"] {
            std::fs::copy(root().join("tests/fixtures/tablature").join(f), dir.join(f)).unwrap();
        }
        // The first beat is at 0, without clicks; one loop of three bars with a count-in.
        std::fs::write(
            dirs.player_json(id),
            r#"{"schema_version":7,"tempo":{"beats_per_bar":4,"segments":[
                {"start_ms":0,"bpm":120,"found_ms":0,"metronome":false}]},
                "loops":[{"id":"loop-1","start":{"tick":256},"end":{"tick":448},"repeat":false,"count_in":true}],
                "current_loop":"loop-1"}"#,
        )
        .unwrap();
    }
    dirs
}

fn stored_sync(dirs: &Dirs, id: &str) -> Value {
    let path = dirs.track_dir(id).join("tablature.json");
    serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()["tabs"]["sync.gp"]
        ["sync"]
        .clone()
}

/// Rewrites the stored sync of the first track, as a hand edit would.
fn edit_sync(dirs: &Dirs, edit: impl FnOnce(&mut Value)) {
    let path = dirs.track_dir(PL_PRACTICE).join("tablature.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut v["tabs"]["sync.gp"]["sync"]);
    std::fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
}

/// Presses the Sync button and waits for the job of `sync.gp` to end well.
fn sync_by_button(app: &mut App, wid: &str) -> String {
    app.skip_seen();
    press(app, wid, "tab_sync");
    app.wait_contains("calliope: tabsync start ");
    let done = app.wait_line(|l| l.contains("calliope: tabsync done "), secs(90));
    app.wait_contains("tab sync view bars=32 ");
    done
}

/// The capture while something plays: maps the time a log line arrived to a place in the capture.
struct Recording {
    mark: (usize, usize),
    began: Instant,
    samples: Vec<(Instant, usize)>,
}

struct Heard {
    /// Frames of the capture at which a click of the recording starts.
    clicks: Vec<f64>,
    /// The `tab cursor` lines: the capture's frame when each arrived, its bar, and when.
    lines: Vec<(f64, usize, Instant)>,
    rate: f64,
    audio: Vec<f32>,
    /// When the recording began and the capture's frame at that time.
    began: Instant,
    offset: f64,
}

fn frames_of(bytes: usize) -> usize {
    bytes.saturating_sub(44) / 8
}

impl Recording {
    fn start(app: &App, dirs: &Dirs) -> Recording {
        Recording {
            mark: mark(app, &dirs.capture()),
            began: Instant::now(),
            samples: Vec::new(),
        }
    }

    fn run(&mut self, dirs: &Dirs, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.samples
                .push((Instant::now(), capture_len(&dirs.capture())));
            ms(5);
        }
    }

    fn end(self, app: &App, dirs: &Dirs) -> Heard {
        let rate = rate_of(app);
        let at = |t: Instant| t.duration_since(self.began).as_secs_f64() * rate;
        // The capture is written as it plays; its buffer only ever makes the file lag behind.
        let offset = self
            .samples
            .iter()
            .map(|&(t, len)| frames_of(len) as f64 - at(t))
            .fold(f64::MIN, f64::max);
        ms(100);
        let audio = since(app, &dirs.capture(), self.mark);
        let base = frames_of(self.mark.0) as f64;
        let clicks = click_onsets_ms(&audio, rate)
            .iter()
            .map(|t| base + t * rate / 1000.0)
            .collect();
        let lines = app
            .timed_lines()
            .into_iter()
            .filter(|(t, l)| *t >= self.began && l.contains("tab cursor bar="))
            .map(|(t, l)| (offset + at(t), num(&l, "bar") as usize, t))
            .collect();
        Heard {
            clicks,
            lines,
            rate,
            audio,
            began: self.began,
            offset,
        }
    }
}

impl Heard {
    /// The distance in ms of each line from the click nearest to it, the line minus the click.
    fn off(&self, skip: impl Fn(usize) -> bool) -> Vec<f64> {
        self.lines
            .iter()
            .enumerate()
            .filter(|(i, _)| !skip(*i))
            .map(|(_, (frame, _, _))| {
                self.clicks
                    .iter()
                    .map(|c| (frame - c) * 1000.0 / self.rate)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                    .expect("clicks in the capture")
            })
            .collect()
    }

    /// The capture's frame at `t`.
    fn frame_at(&self, t: Instant) -> f64 {
        self.offset + t.duration_since(self.began).as_secs_f64() * self.rate
    }

    fn bars(&self) -> Vec<usize> {
        self.lines.iter().map(|l| l.1).collect()
    }
}

fn spread(what: &str, off: &[f64]) -> String {
    let mean = off.iter().sum::<f64>() / off.len() as f64;
    let min = off.iter().cloned().fold(f64::MAX, f64::min);
    let max = off.iter().cloned().fold(f64::MIN, f64::max);
    format!(
        "cursor line against the capture, {what}: {} bars, mean {mean:.0} ms, from {min:.0} to {max:.0} ms",
        off.len()
    )
}

/// No 10 ms window of the tone is quieter than half of the usual one.
fn assert_no_gap(audio: &[f32], rate: f64, work: Duration) -> String {
    let w = (rate / 100.0) as usize;
    let t0 = tone_start_ms(audio, rate, 330.0).expect("the backing starts");
    let left: Vec<f32> = audio
        .chunks_exact(2)
        .skip((t0 * rate / 1000.0) as usize)
        .map(|c| c[0])
        .collect();
    // The first 0.1 s and the end of the capture are left out.
    let rms: Vec<f32> = left[w * 10..left.len() - w * 20]
        .chunks_exact(w)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / w as f32).sqrt())
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2];
    let low: Vec<usize> = (0..rms.len()).filter(|&i| rms[i] < 0.5 * median).collect();
    assert!(median > 0.01, "no tone");
    assert!(
        rms.len() as f64 >= work.as_secs_f64() * 80.0,
        "the capture is shorter than the work"
    );
    assert!(low.is_empty(), "a gap in the tone: windows {low:?}");
    format!(
        "while syncing: {} windows of 10 ms over {:.1} s of sync, median rms {median:.4}, lowest {:.4}, below half: 0",
        rms.len(),
        work.as_secs_f64(),
        sorted[0]
    )
}

/// CPU seconds used so far by the app and by the processes it started (the web view).
fn cpu_seconds(root: u32) -> (f64, f64) {
    let stats: Vec<(u32, u32, f64)> = std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
            let f: Vec<&str> = stat.rsplit_once(") ")?.1.split(' ').collect();
            let ticks: f64 = f[11].parse::<f64>().ok()? + f[12].parse::<f64>().ok()?;
            // 100 ticks a second on every Linux this runs on.
            Some((pid, f[1].parse().ok()?, ticks / 100.0))
        })
        .collect();
    let mut tree = vec![root];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        tree.extend(stats.iter().filter(|s| s.1 == parent).map(|s| s.0));
        i += 1;
    }
    let of = |pid: u32| stats.iter().find(|s| s.0 == pid).map_or(0.0, |s| s.2);
    (of(root), tree[1..].iter().map(|&p| of(p)).sum())
}

/// Plays from the start for 8 s and gives the CPU load of app and web view.
fn cpu_while_playing(app: &mut App, wid: &str) -> (f64, f64) {
    player_key(app, wid, "s", "s", "player to-start position=0");
    player_key(app, wid, "space", "Space", "player play");
    ms(1000);
    let before = cpu_seconds(app.pid());
    let began = Instant::now();
    ms(8000);
    let after = cpu_seconds(app.pid());
    let secs = began.elapsed().as_secs_f64();
    player_key(app, wid, "space", "Space", "player pause");
    (
        (after.0 - before.0) / secs * 100.0,
        (after.1 - before.1) / secs * 100.0,
    )
}

/// Shift and a click at `p`.
fn shift_click(app: &App, wid: &str, p: (i32, i32)) {
    let xdotool = |args: &[&str]| {
        let s = std::process::Command::new("xdotool")
            .args(args)
            .status()
            .unwrap();
        assert!(s.success(), "xdotool {args:?}");
    };
    xdotool(&["keydown", "shift"]);
    at(app, wid, p);
    xdotool(&["keyup", "shift"]);
}

/// Rows shown and overflow in every size, with the tree folded and shown, in the three hide
/// states, as the report of gui-tablatures has them for its tab (`band.gp`). Starts and ends at 1280x800, tree folded, everything hidden.
fn sync_layouts(app: &mut App, wid: &str, report: &mut Vec<String>) {
    // Sizes, tree shown, and in the order visited: the state, the rows and the overflow expected
    // (A = panels shown, B = hide panels, C = hide all).
    type Case = (u32, u32, bool, [(&'static str, i64, i64); 3]);
    let cases: [Case; 4] = [
        (1280, 800, false, [("C", 4, 0), ("A", 0, 0), ("B", 2, 0)]),
        (1024, 640, false, [("C", 3, 0), ("A", 0, 379), ("B", 1, 65)]),
        (1280, 800, true, [("B", 2, 0), ("A", 0, 250), ("C", 4, 0)]),
        (1024, 640, true, [("B", 1, 263), ("A", 0, 934), ("C", 2, 0)]),
    ];
    let mut folded = true;
    for (w, h, shown_tree, states) in cases {
        if shown_tree == folded {
            app.key(wid, "ctrl+l");
            app.wait_contains(&format!("player tree collapsed={}", !shown_tree));
            folded = !shown_tree;
        }
        size(wid, w, h);
        for (state, rows, overflow) in states {
            for _ in 0..3 {
                let l = tab_layout(app);
                // `playback_w` is 0 with everything hidden, `sections_w` with the panels hidden.
                let now = if field(&l, "playback_w") == "0" {
                    "C"
                } else if field(&l, "sections_w") == "0" {
                    "B"
                } else {
                    "A"
                };
                if now == state {
                    break;
                }
                press(
                    app,
                    wid,
                    if state == "C" || now == "C" {
                        "hide_all"
                    } else {
                        "hide_panels"
                    },
                );
            }
            let tree = if shown_tree { "tree shown" } else { "rail" };
            let what = format!("{state} {w}x{h} {tree}");
            let l = measure(app, &what, report);
            let v = last_line(app, "tab view rows=");
            assert_eq!(
                (num(&v, "shown"), num(&l, "overflow")),
                (rows, overflow),
                "{what}: {v} {l}"
            );
        }
    }
    app.key(wid, "ctrl+l");
    app.wait_contains("player tree collapsed=true");
    size(wid, 1280, 800);
    if field(&tab_layout(app), "playback_w") != "0" {
        press(app, wid, "hide_all");
    }
}

/// The tab that follows the recording, in the real app with a capture of what is played: sync by
/// button, the cursor against the capture at 100 % and 50 %, a jump, a loop with count-in, a click
/// on a bar, `D`, `U` and Shift + click, wheel and `F`, the layout table, cancel, playback while
/// syncing, closing while syncing and the sync after a restart. The measured numbers go to
/// `target/gui-shots/tabsync.txt`.
#[test]
#[ignore]
fn player_tab_sync() {
    if !ready() {
        return;
    }
    let dirs = sync_dirs("player_tab_sync");
    set_theme(&dirs, "dark");
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "sync song", PL_PRACTICE);
    let mut report = Vec::new();

    // 1. Without a sync: everything hidden, the CPU used while playing; then the button.
    player_key(&mut app, &wid, "h", "h", "player hidden=all via=key");
    tab_view(&mut app, |_| true);
    let plain = cpu_while_playing(&mut app, &wid);
    assert_eq!(app.count("tab cursor "), 0, "a cursor without a sync");
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    let done = sync_by_button(&mut app, &wid);
    report.push(format!("sync of the 66 s track: {} ms", field(&done, "ms")));
    let stored = stored_sync(&dirs, PL_PRACTICE);
    let bars: Vec<i64> = stored["bars"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_i64().expect("a bar without a time"))
        .collect();
    assert_eq!(bars.len(), SYNC_BARS);
    let worst = bars
        .iter()
        .zip(band_clock())
        .map(|(&b, t)| (b - (t * 1000.0).round() as i64).abs())
        .max()
        .unwrap();
    assert!(worst <= 50, "a bar {worst} ms off");
    report.push(format!(
        "synced bar times against the band's: worst {worst} ms"
    ));
    let synced = cpu_while_playing(&mut app, &wid);
    report.push(format!(
        "CPU while playing, everything hidden: without a sync app {:.1} % + web view {:.1} %, with the cursor app {:.1} % + web view {:.1} %",
        plain.0, plain.1, synced.0, synced.1
    ));

    // 2. The cursor against the capture, at 100 % and at 50 %.
    for (percent, time) in [(100, 14), (50, 14)] {
        if percent == 50 {
            app.skip_seen();
            for _ in 0..10 {
                app.key(&wid, "bracketleft");
                ms(100);
            }
            app.wait_contains("player speed percent=50 via=key");
        }
        player_key(&mut app, &wid, "s", "s", "player to-start position=0");
        ms(300);
        let mut recording = Recording::start(&app, &dirs);
        player_key(&mut app, &wid, "space", "Space", "player play");
        recording.run(&dirs, secs(time));
        player_key(&mut app, &wid, "space", "Space", "player pause");
        let heard = recording.end(&app, &dirs);
        let got = heard.bars();
        assert_eq!(got, (0..got.len()).collect::<Vec<_>>(), "{percent} %");
        assert!(got.len() >= if percent == 100 { 6 } else { 3 }, "{got:?}");
        // Bar by bar against the click of that very bar (the first click is that of bar 0).
        let off: Vec<f64> = heard
            .lines
            .iter()
            .map(|&(frame, bar, _)| (frame - heard.clicks[bar]) * 1000.0 / heard.rate)
            .collect();
        report.push(spread(&format!("{percent} %"), &off));
        assert!(off.iter().all(|o| o.abs() <= 150.0), "{off:?}");
    }
    player_key(
        &mut app,
        &wid,
        "BackSpace",
        "Backspace",
        "player speed percent=100",
    );

    // 3. A jump forward while playing.
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    let mut recording = Recording::start(&app, &dirs);
    player_key(&mut app, &wid, "space", "Space", "player play");
    recording.run(&dirs, secs(3));
    let jumped_at = Instant::now();
    app.key(&wid, "period");
    recording.run(&dirs, secs(6));
    player_key(&mut app, &wid, "space", "Space", "player pause");
    let heard = recording.end(&app, &dirs);
    let first = heard
        .lines
        .iter()
        .position(|l| l.2 > jumped_at)
        .expect("a bar after the jump");
    assert!(
        heard.lines[first].1 >= heard.lines[first - 1].1 + 2,
        "no jump: {:?}",
        heard.bars()
    );
    // The bar jumped into is entered in its middle.
    let off = heard.off(|i| i == first);
    report.push(spread("around a jump", &off));
    assert!(off.iter().all(|o| o.abs() <= 150.0), "{off:?}");

    // 4. The loop (8 s to 14 s) with its count-in: the cursor waits, then goes round.
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    ms(300);
    let at_loop = (0..SYNC_BARS).rev().find(|&i| bars[i] <= 8000).unwrap();
    let last_in_loop = (0..SYNC_BARS).rev().find(|&i| bars[i] < 14000).unwrap();
    // Loop On, only for this part: it would hold the plain runs in the loop too.
    player_key(&mut app, &wid, "l", "l", "player loop flags");
    let mut recording = Recording::start(&app, &dirs);
    let pressed = Instant::now();
    player_key(&mut app, &wid, "p", "p", "player loop play");
    recording.run(&dirs, secs(18));
    player_key(&mut app, &wid, "p", "p", "player loop stop");
    player_key(&mut app, &wid, "l", "l", "player loop flags");
    let heard = recording.end(&app, &dirs);
    let got = heard.bars();
    assert_eq!(got[0], at_loop, "{got:?}");
    assert!(
        got.iter().all(|&b| (at_loop..=last_in_loop).contains(&b)),
        "out of the loop: {got:?}"
    );
    // Four beats of 500 ms: no other bar before they are over.
    let moved = heard
        .lines
        .iter()
        .find(|l| l.1 != at_loop)
        .expect("the cursor leaves the loop's first bar");
    assert!(
        moved.2.duration_since(pressed) > Duration::from_millis(1900),
        "the cursor moved in the count-in: {got:?}"
    );
    let wraps: Vec<usize> = (1..got.len()).filter(|&i| got[i] < got[i - 1]).collect();
    assert!(!wraps.is_empty(), "no second round: {got:?}");
    // The loop starts in the middle of its first bar: entering that one is a jump, not a bar line.
    let off = heard.off(|i| got[i] == at_loop);
    report.push(spread("in the loop", &off));
    assert!(off.iter().all(|o| o.abs() <= 150.0), "{off:?}");

    // 5. A click on a bar of the first row plays from it; `D` sets a point there, `U` undoes it.
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    let sel = point(&tab_layout(&app), "tab_select");
    app.skip_seen();
    at(&app, &wid, (sel.0 + 330, sel.1 + 90));
    let click = app.wait_contains("tab click bar=");
    let bar = num(&click, "bar") as usize;
    assert!((1..8).contains(&bar), "{click}");
    assert_eq!(
        (num(&click, "pass"), num(&click, "ms")),
        (1, bars[bar]),
        "{click}"
    );
    ms(300);
    let line = last_line(&app, "tab cursor bar=");
    assert_eq!(num(&line, "bar") as usize, bar, "{line}");
    app.skip_seen();
    app.key(&wid, "d");
    let point_line = app.wait_contains("calliope: tabsync point ");
    assert_eq!(num(&point_line, "bar") as usize, bar, "{point_line}");
    assert!(num(&point_line, "moved_ms").abs() <= 100, "{point_line}");
    app.wait_line(
        |l| l.contains("tab sync view ") && field(l, "points") == "1",
        secs(30),
    );
    app.key(&wid, "u");
    app.wait_line(
        |l| l.contains("tab sync view ") && field(l, "points") == "0",
        secs(30),
    );
    // Once more, to find it after the restart.
    app.key(&wid, "d");
    app.wait_line(
        |l| l.contains("tab sync view ") && field(l, "points") == "1",
        secs(30),
    );

    // 6. The wheel stops the following while it plays; `F` follows again.
    player_key(&mut app, &wid, "space", "Space", "player play");
    ms(500);
    app.skip_seen();
    app.wheel(&wid, 700, sel.1 + 160, false, 2);
    app.wait_contains("tab follow=off via=wheel");
    let away = tab_view(&mut app, |l| field(l, "top") != "0");
    ms(500);
    tab_shot(&app, &wid, "tabsync-not-following");
    player_key(&mut app, &wid, "f", "f", "tab follow=on via=key");
    let back = tab_view(&mut app, |_| true);
    assert_ne!(field(&back, "top"), field(&away, "top"), "{back}");
    player_key(&mut app, &wid, "space", "Space", "player pause");

    // 7. Rows shown with the button there, in every size.
    app.skip_seen();
    choose_entry(&app, &wid, "tab_select", 1);
    app.wait_contains("tab open name=band.gp");
    sync_layouts(&mut app, &wid, &mut report);
    app.skip_seen();
    choose_entry(&app, &wid, "tab_select", 0);
    app.wait_contains("tab open name=sync.gp");

    // 8. The long track: the sound goes on while it is synced.
    player_key(&mut app, &wid, "h", "h", "player hidden=none via=key");
    pick(&mut app, &wid, &mut collapsed, "long song", PL_STEMS);
    // With the panels shown there is no room for a row: only the tab has to be read.
    ms(1500);
    let mut recording = Recording::start(&app, &dirs);
    player_key(&mut app, &wid, "space", "Space", "player play");
    ms(1000);
    app.skip_seen();
    let began = Instant::now();
    press(&app, &wid, "tab_sync");
    app.wait_contains("calliope: tabsync start ");
    let end = app.wait_line(
        |l| l.contains("calliope: tabsync done ") || l.contains("calliope: tabsync failed "),
        secs(150),
    );
    let work = began.elapsed();
    recording.run(&dirs, Duration::from_millis(500));
    player_key(&mut app, &wid, "space", "Space", "player pause");
    let heard = recording.end(&app, &dirs);
    report.push(format!(
        "sync of the {LONG_REPEATS} times longer track ended after {:.1} s: {}",
        work.as_secs_f64(),
        end.split("calliope: ").nth(1).unwrap_or(&end)
    ));
    report.push(assert_no_gap(&heard.audio, heard.rate, work));
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    finish(&app);

    // 9. After a restart the first track is synced and has its point. A bar that lost its time
    //    (edited by hand here) gets one again with Shift + click.
    let _ = std::fs::remove_file(dirs.track_dir(PL_STEMS).join("tablature.json"));
    edit_sync(&dirs, |sync| sync["bars"][0] = Value::Null);
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "sync song", PL_PRACTICE);
    let view = app
        .all_lines()
        .into_iter()
        .find(|l| l.contains("tab sync view "))
        .unwrap_or_else(|| app.wait_contains("tab sync view "));
    assert_eq!(
        (field(&view, "bars"), field(&view, "points")),
        ("32".into(), "1".into()),
        "{view}"
    );
    player_key(&mut app, &wid, "h", "h", "player hidden=all via=key");
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    let sel = point(&tab_layout(&app), "tab_select");
    app.skip_seen();
    shift_click(&app, &wid, (sel.0, sel.1 + 90));
    app.wait_contains("calliope: tabsync point bar=0 ms=0 ");
    app.wait_line(
        |l| l.contains("tab sync view ") && field(l, "points") == "2",
        secs(30),
    );
    assert_eq!(stored_sync(&dirs, PL_PRACTICE)["bars"][0], 0);

    // 10. Cancel, then close the window while syncing.
    player_key(&mut app, &wid, "h", "h", "player hidden=none via=key");
    pick(&mut app, &wid, &mut collapsed, "long song", PL_STEMS);
    app.skip_seen();
    press(&app, &wid, "tab_sync");
    app.wait_contains("calliope: tabsync start ");
    let asked = Instant::now();
    press(&app, &wid, "tab_sync");
    app.wait_contains("calliope: tabsync cancelled");
    report.push(format!(
        "cancel: {} ms from the click (with the 0.8 s the test waits for the layout)",
        asked.elapsed().as_millis()
    ));
    assert!(
        !dirs.track_dir(PL_STEMS).join("tablature.json").exists()
            || stored_sync(&dirs, PL_STEMS).is_null(),
        "a cancelled sync was saved"
    );
    app.skip_seen();
    press(&app, &wid, "tab_sync");
    app.wait_contains("calliope: tabsync start ");
    ms(300);
    let done = app.count("calliope: tabsync done ");
    let closing = Instant::now();
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    let exit = closing.elapsed();
    report.push(format!("exit while syncing: {} ms", exit.as_millis()));
    assert!(exit < secs(3), "exit took {exit:?}");
    assert_eq!(
        app.count("calliope: tabsync done "),
        done,
        "it was not running"
    );
    finish(&app);

    println!("{}", report.join("\n"));
    std::fs::create_dir_all(repo().join("target/gui-shots")).unwrap();
    std::fs::write(
        repo().join("target/gui-shots/tabsync.txt"),
        report.join("\n") + "\n",
    )
    .unwrap();
}

/// The synced tab for a look (`target/gui-shots/tabsync-*.png`): the button's states, cursor,
/// tint, red notes, the mark of a point, alphaTab's logo and the panel.
fn synced_review(theme: &str, sweep: bool) {
    let dirs = sync_dirs(&format!("player_tabsync_visual_{theme}"));
    set_theme(&dirs, theme);
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "sync song", PL_PRACTICE);
    press(&app, &wid, "hide_all");
    tab_view(&mut app, |_| true);
    let shot_name = |what: &str| format!("tabsync-{theme}-{what}");
    tab_shot(&app, &wid, &shot_name("before"));
    sync_by_button(&mut app, &wid);
    ms(300);
    tab_shot(&app, &wid, &shot_name("result"));
    app.close_gracefully(&wid);
    app.wait_exit(secs(5));
    finish(&app);

    // Red: bar 2 in every lane, and two chords of the shown lane in bar 3; a point at bar 5.
    let events: Value =
        serde_json::from_str(include_str!("fixtures/tablature/sync-events.json")).unwrap();
    let chords: Vec<Value> = events["notes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n[3] == 0 && (7680..11520).contains(&n[0].as_i64().unwrap()))
        .map(|n| serde_json::json!([0, n[0]]))
        .take(6)
        .collect();
    edit_sync(&dirs, |sync| {
        sync["doubtful"] = serde_json::json!({"1": "time"});
        sync["unheard"] = chords.into();
        let at = sync["bars"][5].clone();
        sync["points"] = serde_json::json!({"5": at});
    });
    let (mut app, wid) = start_player(&dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "sync song", PL_PRACTICE);
    let sizes: &[(u32, u32)] = if sweep {
        &[(1280, 800), (1024, 640)]
    } else {
        &[(1280, 800)]
    };
    for &(w, h) in sizes {
        size(&wid, w, h);
        let sz = format!("{w}x{h}");
        // Paused inside bar 3, everything hidden.
        if field(&tab_layout(&app), "playback_w") != "0" {
            press(&app, &wid, "hide_all");
        }
        player_key(&mut app, &wid, "s", "s", "player to-start position=0");
        player_key(&mut app, &wid, "period", ".", "player skip delta=5000");
        ms(400);
        tab_shot(&app, &wid, &shot_name(&format!("{sz}-cursor")));
        press(&app, &wid, "tab_sync");
        ms(600);
        shot(&shot_name(&format!("{sz}-panel")));
        app.key(&wid, "Escape");
        ms(300);
        player_key(&mut app, &wid, "space", "Space", "player play");
        ms(600);
        app.wheel(
            &wid,
            700,
            point(&tab_layout(&app), "tab_select").1 + 160,
            false,
            1,
        );
        ms(300);
        tab_shot(&app, &wid, &shot_name(&format!("{sz}-follow")));
        player_key(&mut app, &wid, "space", "Space", "player pause");
        player_key(&mut app, &wid, "f", "f", "tab follow=on via=key");
        // With the tree: the narrow top row with the icon button.
        app.key(&wid, "ctrl+l");
        app.wait_contains("player tree collapsed=false");
        ms(300);
        tab_shot(&app, &wid, &shot_name(&format!("{sz}-tree")));
        app.key(&wid, "ctrl+l");
        app.wait_contains("player tree collapsed=true");
    }
    // The progress on the button, on the long track; also as the icon button.
    size(&wid, 1280, 800);
    press(&app, &wid, "hide_all");
    pick(&mut app, &wid, &mut collapsed, "long song", PL_STEMS);
    press(&app, &wid, "hide_all");
    for tree in [false, true] {
        if tree {
            app.key(&wid, "ctrl+l");
            app.wait_contains("player tree collapsed=false");
        }
        // Cancelled at once, so nothing is stored and the button says "Sync tab" again. The sync is short:
        // no waiting for the layout between the click and the shot.
        let button = point(&tab_layout(&app), "tab_sync");
        app.skip_seen();
        at(&app, &wid, button);
        app.wait_contains("calliope: tabsync start ");
        app.wheel(&wid, 600, 792, false, 0);
        shot(&shot_name(if tree { "progress-tree" } else { "progress" }));
        at(&app, &wid, button);
        app.wait_contains("calliope: tabsync cancelled");
    }
    finish(&app);
}

// ------------------------------------------------------------------ Bookmarks (gui-player-bookmarks)

/// The triangles once they have settled, from the last `player bookmarks` line: each number with the
/// window x of the middle of its top, and the tops' y.
fn bookmark_marks(app: &App) -> (Vec<(u64, i32)>, i32) {
    ms(800);
    let l = last_line(app, "player bookmarks marks=");
    let mut marks: Vec<(u64, i32)> = field(&l, "marks")
        .split(',')
        .filter_map(|m| m.split_once(':'))
        .map(|(n, x)| (n.parse().unwrap(), x.parse().unwrap()))
        .collect();
    marks.sort();
    (marks, field(&l, "y").parse().unwrap())
}

fn mark_x(marks: &[(u64, i32)], n: u64) -> i32 {
    marks
        .iter()
        .find(|m| m.0 == n)
        .unwrap_or_else(|| panic!("no mark {n} in {marks:?}"))
        .1
}

/// (n, ms) of the bookmarks of a `player.json`.
fn stored_marks(v: &Value) -> Vec<(u64, f64)> {
    v["bookmarks"].as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .map(|b| (b["n"].as_u64().unwrap(), b["ms"].as_f64().unwrap()))
            .collect()
    })
}

/// Changes `player.json` of the first track while the app is closed.
fn edit_player(dirs: &Dirs, edit: impl FnOnce(&mut Value)) {
    let file = dirs.player_json(PL_PRACTICE);
    let mut v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    edit(&mut v);
    std::fs::write(file, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}

fn seed_bookmarks(v: &mut Value, marks: &[(u64, u64)]) {
    v["bookmarks"] = marks
        .iter()
        .map(|&(n, ms)| serde_json::json!({"n": n, "ms": ms}))
        .collect();
}

fn open_synced(dirs: &Dirs) -> (App, String) {
    // A new run writes the capture anew; a recording must not see the last run's length.
    let _ = std::fs::remove_file(dirs.capture());
    let (mut app, wid) = start_player(dirs);
    let mut collapsed = false;
    pick(&mut app, &wid, &mut collapsed, "sync song", PL_PRACTICE);
    (app, wid)
}

fn quit(mut app: App, wid: &str) {
    app.close_gracefully(wid);
    app.wait_exit(secs(5));
    finish(&app);
}

fn right_click(wid: &str, p: (i32, i32)) {
    let s = std::process::Command::new("xdotool")
        .args([
            "windowactivate",
            "--sync",
            wid,
            "mousemove",
            "--window",
            wid,
        ])
        .args([&p.0.to_string(), &p.1.to_string(), "click", "3"])
        .status()
        .unwrap();
    assert!(s.success(), "xdotool right click");
    ms(500);
}

/// Holds `keys` down, long enough for the X server to repeat the last one.
fn hold(wid: &str, keys: &str, time: Duration) {
    let xdotool = |action: &str| {
        let s = std::process::Command::new("xdotool")
            .args(["windowactivate", "--sync", wid, action, keys])
            .status()
            .unwrap();
        assert!(s.success(), "xdotool {action} {keys}");
    };
    xdotool("keydown");
    std::thread::sleep(time);
    xdotool("keyup");
}

/// The `calliope: player bookmark set` line of one press of `Ctrl`+digit.
fn set_key(app: &mut App, wid: &str, n: u64) -> String {
    player_key(
        app,
        wid,
        &format!("ctrl+{n}"),
        &format!("Ctrl+{n}"),
        "calliope: player bookmark set ",
    )
}

fn float_field(line: &str, name: &str) -> f64 {
    field(line, name)
        .parse()
        .unwrap_or_else(|_| panic!("{name} in {line}"))
}

/// Plays from the start and presses `Ctrl`+1, `Ctrl`+2, ... at about `ats` ms. For each press: the
/// capture's place when the Player took the key, and Rust's `from` and `ms`.
fn timed_sets(app: &mut App, wid: &str, dirs: &Dirs, ats: &[u64]) -> Vec<(f64, f64, f64)> {
    player_key(app, wid, "s", "s", "player to-start position=0");
    ms(300);
    let mut recording = Recording::start(app, dirs);
    player_key(app, wid, "space", "Space", "player play");
    let play = Instant::now();
    for (i, &at_ms) in ats.iter().enumerate() {
        let when = play + Duration::from_millis(at_ms);
        recording.run(dirs, when.saturating_duration_since(Instant::now()));
        app.key(wid, &format!("ctrl+{}", i + 1));
    }
    recording.run(dirs, Duration::from_millis(700));
    player_key(app, wid, "space", "Space", "player pause");
    let heard = recording.end(app, dirs);
    // The recording clicks on every bar line; its first bar starts after a lead-in.
    let start = heard.clicks[0] - band_clock()[0] * heard.rate;
    (1..=ats.len())
        .map(|n| {
            let timed = app.timed_lines();
            let find = |what: &str| {
                timed
                    .iter()
                    .find(|(t, l)| *t >= heard.began && l.contains(what))
                    .unwrap_or_else(|| panic!("no line with {what}"))
            };
            let key = find(&format!("player key=Ctrl+{n}")).0;
            let set = &find(&format!(" n={n} ms=")).1;
            (
                (heard.frame_at(key) - start) * 1000.0 / heard.rate,
                float_field(set, "from"),
                float_field(set, "ms"),
            )
        })
        .collect()
}

/// Bookmarks in the real app with a capture of what is played: the keys while playing (with and
/// without a tempo), move and delete, a restart, the mouse, `Ctrl`+0, a French keyboard, no gap in
/// the sound, and pictures (`target/gui-shots/bookmarks-*.png`) to be looked at. The measured
/// numbers go to `target/gui-shots/bookmarks.txt`.
#[test]
#[ignore]
fn player_bookmarks() {
    if !ready() || !have("setxkbmap") {
        return;
    }
    let dirs = sync_dirs("player_bookmarks");
    set_theme(&dirs, "dark");
    let original = std::fs::read(dirs.player_json(PL_PRACTICE)).unwrap();
    // Its own X server: the keyboard layout is changed.
    let _display = BigDisplay::start(&dirs);
    let mut report = Vec::new();
    let ats = [4040, 6040, 7540, 9040, 11040];

    // 1. A `player.json` from before this feature: no note, no triangle. Then the keys while playing.
    let (mut app, wid) = open_synced(&dirs);
    assert_eq!(app.count("player bookmarks marks="), 0);
    assert_eq!(app.count("player state error"), 0);
    shot("bookmarks-old-file");
    let sets = timed_sets(&mut app, &wid, &dirs, &ats);
    for &(place, from, at) in &sets {
        let beat = (place / 500.0).round() * 500.0;
        assert!(
            (place - beat).abs() < 200.0,
            "pressed too near a tie: {place}"
        );
        assert!(
            (at - beat).abs() < 0.01,
            "heard at {place}, from {from}, set {at}"
        );
    }
    let off: Vec<String> = sets.iter().map(|s| format!("{:.0}", s.1 - s.0)).collect();
    report.push(format!(
        "100 %, with a tempo: what Ctrl+digit read minus the capture's place at the key press, ms: {}; all on the nearest beat",
        off.join(", ")
    ));

    // `4` while playing: it goes on from that beat, seen by when the next bar's click comes.
    let target = sets[3].2;
    let bar = band_clock()
        .iter()
        .map(|t| t * 1000.0)
        .find(|&t| t > target + 100.0)
        .unwrap();
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    ms(300);
    let mut recording = Recording::start(&app, &dirs);
    player_key(&mut app, &wid, "space", "Space", "player play");
    recording.run(&dirs, secs(2));
    app.skip_seen();
    let pressed = Instant::now();
    app.key(&wid, "4");
    recording.run(&dirs, secs(3));
    let (jumped, line) = app
        .timed_lines()
        .into_iter()
        .find(|(t, l)| *t >= pressed && l.contains("player bookmark jump n=4 "))
        .expect("a jump");
    assert!(
        line.ends_with(&format!("n=4 ms={target:.0} via=key")),
        "{line}"
    );
    assert!(
        !app.timed_lines()
            .iter()
            .any(|(t, l)| *t >= pressed && l.contains("player transport playing=false")),
        "the jump stopped the playback"
    );
    player_key(&mut app, &wid, "space", "Space", "player pause");
    let heard = recording.end(&app, &dirs);
    let jumped = heard.frame_at(jumped);
    let next = heard
        .clicks
        .iter()
        .find(|&&c| c > jumped)
        .expect("a click after the jump");
    let late = (next - jumped) * 1000.0 / heard.rate - (bar - target);
    assert!(
        late.abs() <= 150.0,
        "the bar line after the jump is {late} ms off"
    );
    report.push(format!(
        "jump while playing: the next bar line came {late:.0} ms after its expected time"
    ));
    // Paused it stays paused, exactly there.
    player_key(&mut app, &wid, "4", "4", "player bookmark jump n=4 ");
    let l = player_key(&mut app, &wid, "space", "Space", "player play position=");
    assert!((position_of(&l) as f64 - target).abs() <= 1.0, "{l}");
    player_key(&mut app, &wid, "space", "Space", "player pause");
    quit(app, &wid);

    // The same track without a tempo: within 50 ms of where the key was pressed.
    std::fs::write(dirs.player_json(PL_PRACTICE), &original).unwrap();
    edit_player(&dirs, |v| {
        v.as_object_mut().unwrap().remove("tempo");
        v.as_object_mut().unwrap().remove("loops");
        v.as_object_mut().unwrap().remove("current_loop");
    });
    let (mut app, wid) = open_synced(&dirs);
    let sets = timed_sets(&mut app, &wid, &dirs, &ats);
    let off: Vec<String> = sets.iter().map(|s| format!("{:.0}", s.2 - s.0)).collect();
    report.push(format!(
        "100 %, without a tempo: bookmark minus the capture's place at the key press, ms: {}",
        off.join(", ")
    ));
    println!("{}", report.join("\n"));
    for &(place, from, at) in &sets {
        assert!((at - from).abs() < 0.01, "{at} {from}");
        assert!((at - place).abs() <= 50.0, "heard at {place}, set {at}");
    }
    player_key(&mut app, &wid, "3", "3", "player bookmark jump n=3 ");
    let l = player_key(&mut app, &wid, "space", "Space", "player play position=");
    assert!((position_of(&l) as f64 - sets[2].2).abs() <= 1.0, "{l}");
    player_key(&mut app, &wid, "space", "Space", "player pause");
    quit(app, &wid);

    // 2. Move and delete.
    std::fs::write(dirs.player_json(PL_PRACTICE), &original).unwrap();
    let (mut app, wid) = open_synced(&dirs);
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    player_key(&mut app, &wid, "period", ".", "player skip delta=5000");
    let l = set_key(&mut app, &wid, 3);
    assert!(l.contains("n=3 ms=5000.000 "), "{l}");
    let first = mark_x(&bookmark_marks(&app).0, 3);
    player_key(&mut app, &wid, "period", ".", "player skip delta=5000");
    let l = set_key(&mut app, &wid, 3);
    assert!(
        l.contains("n=3 ms=10000.000 ") && l.ends_with("changed=true"),
        "{l}"
    );
    assert!(mark_x(&bookmark_marks(&app).0, 3) > first + 50);
    let l = set_key(&mut app, &wid, 3);
    assert!(l.ends_with("changed=false"), "{l}");
    wait_json(&dirs, PL_PRACTICE, |v| stored_marks(v) == [(3, 10000.0)]);
    player_key(
        &mut app,
        &wid,
        "ctrl+shift+3",
        "Ctrl+Shift+3",
        "calliope: player bookmark delete ",
    );
    assert_eq!(bookmark_marks(&app).0, []);
    wait_json(&dirs, PL_PRACTICE, |v| v.get("bookmarks").is_none());
    let deletes = app.count("calliope: player bookmark delete ");
    let jumps = app.count("player bookmark jump ");
    player_key(&mut app, &wid, "ctrl+shift+3", "Ctrl+Shift+3", "");
    player_key(&mut app, &wid, "3", "3", "");
    ms(500);
    assert_eq!(app.count("calliope: player bookmark delete "), deletes);
    assert_eq!(app.count("player bookmark jump "), jumps);

    // 3. After a restart they are at the same places.
    set_key(&mut app, &wid, 2);
    player_key(&mut app, &wid, "period", ".", "player skip delta=5000");
    set_key(&mut app, &wid, 1);
    let before = bookmark_marks(&app);
    quit(app, &wid);
    let saved = stored_marks(&wait_json(&dirs, PL_PRACTICE, |_| true));
    assert_eq!(saved, [(1, 15000.0), (2, 10000.0)]);
    let (app, wid) = open_synced(&dirs);
    assert_eq!(bookmark_marks(&app), before);
    assert_eq!(app.count("player state error"), 0);
    quit(app, &wid);
    assert_eq!(
        stored_marks(&wait_json(&dirs, PL_PRACTICE, |_| true)),
        saved
    );

    // A held key acts once, though the X server repeats it, as a held zoom key shows.
    let settings = dirs.app_config().join("settings.json");
    let zoom_before = std::fs::read(&settings).unwrap();
    let (mut app, wid) = open_synced(&dirs);
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    for keys in ["ctrl+5", "5", "minus"] {
        hold(&wid, keys, secs(2));
    }
    ms(500);
    let repeats = app.count("player key=-");
    assert!(repeats > 3, "no auto-repeat: {repeats}");
    for once in [
        "player key=Ctrl+5",
        "calliope: player bookmark set ",
        "player key=5",
        "player bookmark jump n=5 ",
    ] {
        assert_eq!(app.count(once), 1, "{once}");
    }
    quit(app, &wid);
    std::fs::write(&settings, zoom_before).unwrap();

    // 4. The mouse. 1 and 2 are one beat apart.
    edit_player(&dirs, |v| {
        seed_bookmarks(v, &[(1, 20000), (2, 20500), (5, 40000), (6, 10000)])
    });
    let (mut app, wid) = open_synced(&dirs);
    let (marks, y) = bookmark_marks(&app);
    let x = |n| mark_x(&marks, n);
    assert!(x(2) - x(1) >= 24, "the two tops overlap: {marks:?}");
    for (n, at_ms) in [(1, 20000), (2, 20500)] {
        app.skip_seen();
        at(&app, &wid, (x(n), y));
        app.wait_contains(&format!("player bookmark jump n={n} ms={at_ms} via=mouse"));
    }
    let px_per_ms = f64::from(x(5) - x(6)) / 30000.0;
    let jumps = app.count("player bookmark jump ");
    app.skip_seen();
    app.drag(&wid, x(5), x(5) + 150, y, || {});
    let l = app.wait_contains("calliope: player bookmark set ");
    let dropped = float_field(&l, "ms");
    let expected = 40000.0 + 150.0 / px_per_ms;
    assert!(
        (dropped - expected).abs() <= 500.0 && dropped % 500.0 == 0.0,
        "{l}: expected about {expected}"
    );
    app.wait_contains("player bookmark set n=5 ");
    ms(500);
    assert_eq!(app.count("player bookmark jump "), jumps, "a drag jumped");
    let moved = mark_x(&bookmark_marks(&app).0, 5);
    assert!((moved - (x(5) + 150)).abs() <= 8, "{moved}");
    // The popover's one button, under the triangle.
    let button = |n| (x(n), y + 42);
    right_click(&wid, (x(1), y));
    shot("bookmarks-popover-1");
    right_click(&wid, (x(2), y));
    shot("bookmarks-popover-moved-to-2");
    app.skip_seen();
    at(&app, &wid, button(2));
    app.wait_contains("player bookmark delete n=2 via=mouse");
    assert_eq!(app.count("calliope: player bookmark delete "), 1);
    right_click(&wid, (x(1), y));
    app.key(&wid, "Escape");
    ms(400);
    player_key(&mut app, &wid, "1", "1", "player bookmark jump n=1 ");
    assert_eq!(app.count("calliope: player bookmark delete "), 1);

    // 5. `Ctrl`+0 and `0` are bookmark keys, not the web view's zoom.
    let layout = tab_layout(&app);
    let six = mark_x(&bookmark_marks(&app).0, 6);
    set_key(&mut app, &wid, 0);
    player_key(&mut app, &wid, "0", "0", "player bookmark jump n=0 ");
    let after = tab_layout(&app);
    for name in ["width", "box_h", "tab_select", "hide_all"] {
        assert_eq!(field(&after, name), field(&layout, name), "{name}: {after}");
    }
    assert_eq!(mark_x(&bookmark_marks(&app).0, 6), six);

    // 6. A French keyboard: key code 12 is the 3 key, `"` without Shift.
    keyboard_layout("fr");
    let l = player_key(
        &mut app,
        &wid,
        "ctrl+12",
        "Ctrl+3",
        "calliope: player bookmark set ",
    );
    assert!(l.contains(" n=3 "), "{l}");
    player_key(&mut app, &wid, "12", "3", "player bookmark jump n=3 ");
    player_key(
        &mut app,
        &wid,
        "ctrl+shift+12",
        "Ctrl+Shift+3",
        "player bookmark delete n=3 via=key",
    );
    keyboard_layout("us");

    // 7. Setting, moving and deleting while it plays leaves no gap in the sound.
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    ms(300);
    let start = mark(&app, &dirs.capture());
    player_key(&mut app, &wid, "space", "Space", "player play");
    ms(1000);
    let changed = app.count("changed=true");
    let began = Instant::now();
    for i in 0..7 {
        let n = 7 + i % 3;
        for keys in ["ctrl+", "ctrl+", "ctrl+shift+"] {
            app.key(&wid, &format!("{keys}{n}"));
            // More than a beat, so that the second one moves it.
            ms(550);
        }
    }
    let work = began.elapsed();
    ms(700);
    player_key(&mut app, &wid, "space", "Space", "player pause");
    assert_eq!(app.count("changed=true") - changed, 21);
    let audio = since(&app, &dirs.capture(), start);
    report.push(
        assert_no_gap(&audio, rate_of(&app), work)
            .replace(
                "while syncing",
                "while setting, moving and deleting (21 times)",
            )
            .replace("of sync", "of it"),
    );
    quit(app, &wid);

    // 8. Pictures. The sync first, so that the tab has numbers.
    let (mut app, wid) = open_synced(&dirs);
    player_key(&mut app, &wid, "h", "h", "player hidden=all via=key");
    tab_view(&mut app, |_| true);
    sync_by_button(&mut app, &wid);
    player_key(&mut app, &wid, "h", "h", "player hidden=none via=key");
    quit(app, &wid);
    for theme in ["dark", "light"] {
        bookmark_pictures(&dirs, theme, &original);
    }

    println!("{}", report.join("\n"));
    std::fs::write(
        repo().join("target/gui-shots/bookmarks.txt"),
        report.join("\n") + "\n",
    )
    .unwrap();
}

/// The pictures of one theme: the waveform with its triangles, a drag, the popover, the synced tab
/// with everything hidden at three zooms, the header's texts, the `?` list and ten on one spot.
fn bookmark_pictures(dirs: &Dirs, theme: &str, original: &[u8]) {
    let name = |what: &str| format!("bookmarks-{theme}-{what}");
    set_theme(dirs, theme);
    std::fs::write(dirs.player_json(PL_PRACTICE), original).unwrap();
    edit_player(dirs, |v| {
        let segments = v["tempo"]["segments"].as_array_mut().unwrap();
        segments.push(serde_json::json!(
            {"start_ms": 32000, "bpm": 100, "detected_ms": 32000, "metronome": false}
        ));
        // 8 and 8.5 s: neighbouring beats on the loop's start; 14 s its end; 32 s a section's start;
        // 3.5 and 4.5 s: two in one bar of the tab.
        seed_bookmarks(
            v,
            &[
                (9, 0),
                (1, 3500),
                (7, 4500),
                (2, 8000),
                (3, 8500),
                (4, 14000),
                (8, 20000),
                (5, 32000),
                (6, 65500),
            ],
        );
    });
    let (mut app, wid) = open_synced(dirs);
    let (marks, y) = bookmark_marks(&app);
    assert_eq!(marks.len(), 9, "{marks:?}");
    tab_shot(&app, &wid, &name("waveform"));

    // A drag beyond each edge, ended with Escape: nothing changes.
    let sets = app.count("calliope: player bookmark set ");
    let x = mark_x(&marks, 8);
    for (to, what) in [(300, "drag-left"), (1279, "drag-right")] {
        app.drag(&wid, x, to, y, || {
            ms(400);
            shot(&name(what));
            // Not `app.key`: `--clearmodifiers` would let go of the mouse button first.
            let escape = std::process::Command::new("xdotool")
                .args(["key", "Escape"])
                .status()
                .unwrap();
            assert!(escape.success());
            ms(200);
        });
    }
    ms(400);
    assert_eq!(app.count("calliope: player bookmark set "), sets);
    assert_eq!(bookmark_marks(&app).0, marks);
    right_click(&wid, (mark_x(&marks, 3), y));
    shot(&name("popover"));
    app.key(&wid, "Escape");
    ms(300);

    // Everything hidden: the numbers on the tab, paused in the bar with two of them.
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    player_key(&mut app, &wid, "period", ".", "player skip delta=5000");
    player_key(&mut app, &wid, "h", "h", "player hidden=all via=key");
    tab_view(&mut app, |l| field(l, "zoom") == "100");
    tab_shot(&app, &wid, &name("tab-100"));
    for (key, times, zoom) in [
        ("minus", 5, "50"),
        ("plus", 15, "200"),
        ("minus", 10, "100"),
    ] {
        app.skip_seen();
        for _ in 0..times {
            app.key(&wid, key);
            ms(100);
        }
        tab_view(&mut app, |l| field(l, "zoom") == zoom);
        if zoom != "100" {
            tab_shot(&app, &wid, &name(&format!("tab-{zoom}")));
        }
    }
    // Without a waveform the header says what happened.
    set_key(&mut app, &wid, 5);
    ms(300);
    tab_shot(&app, &wid, &name("note-moved"));
    player_key(
        &mut app,
        &wid,
        "ctrl+shift+5",
        "Ctrl+Shift+5",
        "player bookmark delete n=5 ",
    );
    ms(300);
    tab_shot(&app, &wid, &name("note-deleted"));
    player_key(&mut app, &wid, "h", "h", "player hidden=none via=key");

    size(&wid, 1024, 640);
    player_key(&mut app, &wid, "question", "?", "");
    ms(600);
    shot(&name("keys-1024x640"));
    app.key(&wid, "Escape");
    ms(300);
    size(&wid, 1280, 800);

    // Ten on one spot, set by their keys.
    player_key(&mut app, &wid, "s", "s", "player to-start position=0");
    for _ in 0..4 {
        player_key(&mut app, &wid, "period", ".", "player skip delta=5000");
    }
    for n in [1, 2, 3, 4, 5, 6, 7, 8, 9, 0] {
        set_key(&mut app, &wid, n);
    }
    let (marks, _) = bookmark_marks(&app);
    let mut xs: Vec<i32> = marks.iter().map(|m| m.1).collect();
    xs.sort();
    assert_eq!(xs.len(), 10);
    assert!(xs.windows(2).all(|w| w[1] - w[0] >= 24), "{xs:?}");
    tab_shot(&app, &wid, &name("ten"));
    player_key(&mut app, &wid, "h", "h", "player hidden=all via=key");
    tab_view(&mut app, |_| true);
    tab_shot(&app, &wid, &name("ten-tab"));
    player_key(&mut app, &wid, "h", "h", "player hidden=none via=key");
    quit(app, &wid);
}
