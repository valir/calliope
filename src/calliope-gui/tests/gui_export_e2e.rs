//! Export GUI end-to-end tests. They need an X display and are run with:
//! `npm run test:gui` (or
//! `cargo test --features e2e-hooks --test gui_export_e2e -- --ignored --test-threads=1`).
//!
//! Every test works on a copy of `tests/fixtures/library-export` under `target/gui-e2e/<test>/`
//! with scripted folder dialogs; destinations are temp folders below the same directory.

mod common;

use common::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn ready() -> bool {
    have_display() && have("xdotool") && have("i3-msg") && have("ffmpeg") && have("ffprobe")
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn answers(dirs: &Dirs, lines: &[String]) -> PathBuf {
    let p = dirs.base().join("answers");
    std::fs::write(&p, lines.join("\n") + "\n").unwrap();
    p
}

/// A fresh RC-5 drive: `<test>/<name>/ROLAND`.
fn rc5(dirs: &Dirs, name: &str) -> PathBuf {
    let p = dirs.base().join(name);
    std::fs::create_dir_all(p.join("ROLAND")).unwrap();
    p
}

fn wav(base: &Path, n: u8) -> PathBuf {
    base.join(format!("ROLAND/WAVE/{n:03}_1/{n:03}_1.WAV"))
}

/// Starts the app on the export fixture (capture audio: never the real device), floating at
/// 1280x800, with the Export view open (Alt+6).
fn start(dirs: &Dirs, ans: &Path, extra: &[(&str, &str)]) -> (App, String) {
    let audio = format!("capture:{}", dirs.capture().display());
    let extra: Vec<(&str, PathBuf)> = extra.iter().map(|(k, v)| (*k, PathBuf::from(v))).collect();
    let mut env: Vec<(&str, &Path)> = vec![
        ("CALLIOPE_E2E_DIALOG_ANSWERS", ans),
        ("CALLIOPE_E2E_AUDIO", Path::new(&audio)),
    ];
    for (k, v) in &extra {
        env.push((k, v));
    }
    let (mut app, wid, _) = App::start_lib(dirs, &env);
    app.key(&wid, "alt+6");
    app.wait_view("export");
    app.wait_contains("export layout");
    (app, wid)
}

/// Selects a track by its title through the search box.
fn pick(app: &mut App, wid: &str, query: &str, id: &str) {
    app.select_by_search(wid, query, id);
}

fn target_line(app: &mut App, id: &str, kind: &str) -> String {
    let want = format!("export target id={id} kind={kind}");
    app.wait_line(|l| l.contains(&want), secs(10))
}

// Buttons at 1280x800 (window coordinates).
const BTN_RC5: (i32, i32) = (739, 290);
// The five exports form a two-column grid at 1280x800 (RC-5, RC-500 / Tascam, MP3 and OGG); the numbers
// are the centres from the pane's `export geometry` log line (guarded in `export_view_buttons`).
const BTN_MP3: (i32, i32) = (1026, 472);
const BTN_OGG: (i32, i32) = (1174, 472);
const BTN_TASCAM: (i32, i32) = (739, 472);
// Only there with a Tascam drive in use.
const TASCAM_CHANGE: (i32, i32) = (885, 472);
const MEMORY_BOX: (i32, i32) = (761, 340);
// The slow count-in switch, in the row under the count-in line.
const SLOW_SWITCH: (i32, i32) = (655, 202);
// The RC-500 block: the button, its Memory box and the two Track radios.
const BTN_RC500: (i32, i32) = (1045, 290);
const RC500_MEMORY_BOX: (i32, i32) = (1067, 340);
const RC500_TRACK1: (i32, i32) = (1158, 277);
const RC500_TRACK2: (i32, i32) = (1158, 304);

/// The newest `export geometry` line (centres in window pixels) as name -> (x, y).
fn geometry(app: &App) -> std::collections::BTreeMap<String, (i32, i32)> {
    let l = lines_with(app, "export geometry")
        .pop()
        .expect("export geometry line");
    l.split_whitespace()
        .filter_map(|w| {
            let (k, v) = w.split_once('=')?;
            let (x, y) = v.split_once(',')?;
            Some((k.to_string(), (x.parse().ok()?, y.parse().ok()?)))
        })
        .collect()
}

fn rc500_wav(base: &Path, n: u8, t: u8) -> PathBuf {
    base.join(format!("ROLAND/WAVE/{n:03}_{t}/{n:03}_{t}.WAV"))
}

fn press(app: &App, wid: &str, at: (i32, i32)) {
    app.click(wid, at.0, at.1);
}

fn set_memory(app: &App, wid: &str, text: &str) {
    press(app, wid, MEMORY_BOX);
    app.key(wid, "ctrl+a");
    app.typ(wid, text);
    settle();
}

/// Waits (without consuming lines) until a log line contains `what`.
fn wait_has(app: &App, what: &str, timeout: Duration) -> String {
    let end = std::time::Instant::now() + timeout;
    loop {
        if let Some(l) = lines_with(app, what).pop() {
            return l;
        }
        assert!(
            std::time::Instant::now() < end,
            "timeout waiting for {what:?}; got: {:?}",
            app.all_lines()
        );
        sleep_ms(50);
    }
}

fn track_json(dirs: &Dirs, id: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dirs.track_json(id)).unwrap()).unwrap()
}

fn lines_with(app: &App, what: &str) -> Vec<String> {
    app.all_lines()
        .into_iter()
        .filter(|l| l.contains(what))
        .collect()
}

fn wait_done(app: &mut App) -> String {
    app.wait_line(|l| l.contains("export done path="), secs(30))
}

/// The settings.json the app wrote.
fn settings(dirs: &Dirs) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dirs.app_config().join("settings.json")).unwrap())
        .unwrap()
}

/// Checks the RC-5 WAV header (44 bytes, float32 stereo) and returns (rate, left, right).
fn read_wav(path: &Path) -> (u32, Vec<f32>, Vec<f32>) {
    let b = std::fs::read(path).unwrap();
    assert_eq!(&b[0..4], b"RIFF");
    assert_eq!(&b[8..16], b"WAVEfmt ");
    assert_eq!(u16::from_le_bytes([b[20], b[21]]), 3, "float format");
    assert_eq!(u16::from_le_bytes([b[22], b[23]]), 2, "stereo");
    assert_eq!(&b[36..40], b"data");
    let rate = u32::from_le_bytes([b[24], b[25], b[26], b[27]]);
    let f = |c: &[u8]| f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for fr in b[44..].chunks_exact(8) {
        l.push(f(&fr[0..4]));
        r.push(f(&fr[4..8]));
    }
    (rate, l, r)
}

fn tags(path: &Path) -> serde_json::Map<String, serde_json::Value> {
    let o = out(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "format_tags:stream_tags",
            "-of",
            "json",
            &path.display().to_string(),
        ],
    );
    let v: serde_json::Value = serde_json::from_str(&o).unwrap();
    // MP3 keeps the tags on the format, Ogg on its stream.
    let mut m = serde_json::Map::new();
    for t in [&v["format"]["tags"], &v["streams"][0]["tags"]] {
        for (k, val) in t.as_object().into_iter().flatten() {
            m.insert(k.to_lowercase(), val.clone());
        }
    }
    assert!(m.contains_key("title"), "no tags in {o}");
    m
}

fn layout_overflow(app: &App) -> i64 {
    let l = lines_with(app, "export layout overflow=")
        .pop()
        .expect("export layout line");
    field(&l, "overflow").parse().unwrap()
}

/// The newest `export layout` line as (overflow, width, hscroll).
fn layout_values(app: &App) -> (i64, i64, i64) {
    let l = lines_with(app, "export layout overflow=")
        .pop()
        .expect("export layout line");
    let n = |name: &str| {
        field(&l, name)
            .parse()
            .unwrap_or_else(|_| panic!("{name} in {l}"))
    };
    (n("overflow"), n("width"), n("hscroll"))
}

/// Resizes the window and returns the layout measured after the resize.
fn layout_at(app: &App, wid: &str, w: u32, h: u32) -> (i64, i64, i64) {
    let before = lines_with(app, "export layout overflow=").len();
    size(wid, w, h);
    let end = std::time::Instant::now() + secs(10);
    while lines_with(app, "export layout overflow=").len() == before {
        assert!(
            std::time::Instant::now() < end,
            "no layout line after resize"
        );
        sleep_ms(50);
    }
    settle();
    layout_values(app)
}

/// Waits (in order) for the frontend's `export quick dir=<dir>` line.
fn wait_quick(app: &mut App, dir: &str) {
    let want = format!("calliope-ui: export quick dir={dir}");
    app.wait_line(|l| l.trim_end() == want, secs(10));
}

#[test]
#[ignore]
fn export_view_buttons() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_view_buttons");
    let before = snapshot(&dirs.repo());
    let ans = answers(&dirs, &[]);
    let (mut app, wid) = start(&dirs, &ans, &[]);
    settle();
    shot("export-idle");

    pick(&mut app, &wid, "stem mix", EX_STEM);
    let l = target_line(&mut app, EX_STEM, "track");
    assert!(l.contains("available=true"), "{l}");
    settle();
    shot("export-dark-1280");
    assert!(
        layout_overflow(&app) <= 14,
        "layout overflow {}",
        layout_overflow(&app)
    );
    // The click constants still match the layout.
    let g = geometry(&app);
    for (name, want) in [
        ("rc5", BTN_RC5),
        ("memory", MEMORY_BOX),
        ("rc500", BTN_RC500),
        ("rc500_memory", RC500_MEMORY_BOX),
        ("track1", RC500_TRACK1),
        ("track2", RC500_TRACK2),
        ("mp3", BTN_MP3),
        ("ogg", BTN_OGG),
        ("tascam", BTN_TASCAM),
        ("slow", SLOW_SWITCH),
    ] {
        let got = g[name];
        assert!(
            (got.0 - want.0).abs() <= 4 && (got.1 - want.1).abs() <= 4,
            "{name}: constant {want:?} but measured {got:?} (all: {g:?})"
        );
    }

    pick(&mut app, &wid, "no mix", EX_NOMIX);
    let l = target_line(&mut app, EX_NOMIX, "track");
    assert!(l.contains("available=false"), "{l}");
    settle();
    shot("export-no-mix");

    // The band row: a group, nothing to export.
    app.key(&wid, "ctrl+f");
    app.typ(&wid, "example");
    settle();
    app.key(&wid, "Down Home");
    let l = app.wait_line(|l| l.contains("export target id=none kind=group"), secs(10));
    assert!(l.contains("available=false"), "{l}");
    settle();
    shot("export-group");

    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    let l = target_line(&mut app, EX_PLAIN, "track");
    assert!(l.contains("available=true"), "{l}");

    pick(&mut app, &wid, "no tempo", EX_NOTEMPO);
    let l = target_line(&mut app, EX_NOTEMPO, "track");
    assert!(l.contains("available=false"), "{l}");
    settle();
    shot("export-no-tempo");
    assert!(
        layout_overflow(&app) <= 14,
        "layout overflow {}",
        layout_overflow(&app)
    );

    // Light theme at 1024x640 (Settings: Tab, Right), back to the Export view.
    pick(&mut app, &wid, "stem mix", EX_STEM);
    app.key(&wid, "alt+7");
    app.wait_view("settings");
    app.key(&wid, "Tab");
    app.key(&wid, "Right");
    app.wait_line(|l| l.trim_end().ends_with("theme=light"), secs(10));
    app.key(&wid, "alt+6");
    app.wait_view("export");
    size(&wid, 1024, 640);
    settle();
    shot("export-light-1024");
    app.key(&wid, "ctrl+f");
    app.typ(&wid, "x");
    settle();
    shot("export-light-1024-tree");

    assert_eq!(
        snapshot(&dirs.repo()),
        before,
        "the repository must not change"
    );
    assert!(
        lines_with(&app, "dialog kind=").is_empty(),
        "no dialog was needed"
    );
    app.assert_no_real_audio();
    app.no_csp_violation();
}

#[test]
#[ignore]
fn export_rc5_flow() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_rc5_flow");
    let before = snapshot_except_exports(&dirs.repo());
    let base = rc5(&dirs, "rc5");
    let target = wav(&base, 7);
    let ans = answers(&dirs, &[format!("export-rc5 {}", base.display())]);
    {
        let (mut app, wid) = start(&dirs, &ans, &[]);
        pick(&mut app, &wid, "mono backing", EX_MONO);
        target_line(&mut app, EX_MONO, "track");
        set_memory(&app, &wid, "7");
        press(&app, &wid, BTN_RC5);
        let l = app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
        assert!(
            l.contains("from=home") || l.contains("from=none") || !l.contains("from=last"),
            "{l}"
        );
        wait_done(&mut app);
        settle();
        shot("export-done");
        assert_eq!(settings(&dirs)["rc5_memory"], 7);
        assert_eq!(settings(&dirs)["rc5_dir"], base.display().to_string());
        // A mono original becomes stereo with equal channels; 4 s + 4 beats of 120 BPM.
        let (rate, l, r) = read_wav(&target);
        assert_eq!(rate, 44100);
        assert_eq!(l, r, "equal channels");
        // 4 s original after 2 s of silence and a 4-beat count-in at 120 BPM.
        assert_eq!(l.len(), 44100 * 4 + 176400);
        assert!(l.iter().any(|v| v.abs() > 0.05), "the audio is there");
        assert!(!target.with_extension("WAV.part").exists());
        wait_has(
            &app,
            &format!("calliope: export recorded id={EX_MONO} target=rc5 memory=7"),
            secs(10),
        );
        assert_eq!(track_json(&dirs, EX_MONO)["exports"]["rc5"]["memory"], 7);
        app.assert_no_real_audio();
    }

    // Between the runs: a stale time, to see the re-export refresh it.
    let stale = "2020-01-01T00:00:00Z";
    let mut j = track_json(&dirs, EX_MONO);
    j["exports"]["rc5"]["at"] = stale.into();
    std::fs::write(
        dirs.track_json(EX_MONO),
        serde_json::to_vec_pretty(&j).unwrap(),
    )
    .unwrap();

    // After a restart: the dialog starts in the remembered drive and the box follows the track's
    // recorded memory (7), nothing is typed.
    let ans = answers(
        &dirs,
        &[
            format!("export-rc5 {}", base.display()),
            format!("export-rc5 {}", base.display()),
        ],
    );
    let (mut app, wid) = start(&dirs, &ans, &[]);
    pick(&mut app, &wid, "mono backing", EX_MONO);
    target_line(&mut app, EX_MONO, "track");
    wait_has(
        &app,
        &format!("export last id={EX_MONO} memory=7 rc5=7"),
        secs(10),
    );
    settle();
    shot("export-restart-memory-7");
    press(&app, &wid, BTN_RC5);
    let l = app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    assert!(l.contains("from=last"), "{l}");
    app.wait_line(
        |l| l.contains("export prepare target=rc5 result=plan exists=true"),
        secs(10),
    );
    settle();
    shot("export-confirm-overwrite");
    let old = std::fs::read(&target).unwrap();
    // No is focused: Return answers No.
    app.key(&wid, "Return");
    let l = app.wait_line(|l| l.contains("export confirm answer="), secs(10));
    assert!(
        l.contains("answer=no") && l.contains(&target.display().to_string()),
        "{l}"
    );
    settle();
    assert_eq!(
        std::fs::read(&target).unwrap(),
        old,
        "No leaves the file alone"
    );
    assert_eq!(app.count("export phase=writing"), 0, "nothing started");
    // No is not a success: the visit has no quick folder yet, so the next press asks again.
    assert_eq!(app.count("calliope-ui: export quick dir="), 0);

    // Yes replaces it (the old content is swapped for a marker first, to see the replacement).
    std::fs::write(&target, b"old content").unwrap();
    press(&app, &wid, BTN_RC5);
    app.wait_line(
        |l| l.contains("export prepare target=rc5 result=plan exists=true"),
        secs(10),
    );
    app.key(&wid, "Tab Return");
    let l = app.wait_line(|l| l.contains("export confirm answer="), secs(10));
    assert!(l.contains("answer=yes"), "{l}");
    wait_done(&mut app);
    wait_quick(&mut app, &base.display().to_string());
    let (_, l, r) = read_wav(&target);
    assert_eq!(l, r);
    assert_eq!(settings(&dirs)["rc5_memory"], 7);
    wait_has(&app, "calliope: export recorded", secs(10));
    let j = track_json(&dirs, EX_MONO);
    assert_eq!(j["exports"]["rc5"]["memory"], 7);
    assert!(
        j["exports"]["rc5"]["at"].as_str().unwrap() > stale,
        "the time is refreshed: {j}"
    );

    // One track per memory: 7 for another track takes it over. The folder dialog is skipped now
    // (one RC-5 export has succeeded in this visit); the overwrite question is still asked:
    // No leaves the file alone, then Yes.
    assert_eq!(app.count("dialog start kind=export-rc5"), 2);
    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    target_line(&mut app, EX_PLAIN, "track");
    set_memory(&app, &wid, "7");
    let before_no = std::fs::read(&target).unwrap();
    let writing = app.count("export phase=writing");
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog skipped kind=export-rc5"), secs(10));
    app.wait_line(
        |l| l.contains("export prepare target=rc5 result=plan exists=true"),
        secs(10),
    );
    app.key(&wid, "Return");
    let l = app.wait_line(|l| l.contains("export confirm answer="), secs(10));
    assert!(
        l.contains("answer=no") && l.contains("007_1/007_1.WAV"),
        "{l}"
    );
    settle();
    assert_eq!(std::fs::read(&target).unwrap(), before_no, "No keeps it");
    assert_eq!(
        app.count("export phase=writing"),
        writing,
        "nothing started"
    );
    // Pressing again is skipped again; Yes.
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog skipped kind=export-rc5"), secs(10));
    app.wait_line(
        |l| l.contains("export prepare target=rc5 result=plan exists=true"),
        secs(10),
    );
    app.key(&wid, "Tab Return");
    let l = app.wait_line(|l| l.contains("export confirm answer="), secs(10));
    assert!(l.contains("answer=yes"), "{l}");
    wait_has(
        &app,
        &format!("calliope: export cleared id={EX_MONO} memory=7"),
        secs(30),
    );
    wait_has(
        &app,
        &format!("calliope: export recorded id={EX_PLAIN} target=rc5 memory=7"),
        secs(30),
    );
    settle();
    assert!(track_json(&dirs, EX_MONO)["exports"].get("rc5").is_none());
    assert_eq!(track_json(&dirs, EX_PLAIN)["exports"]["rc5"]["memory"], 7);
    assert_eq!(
        app.count("dialog start kind=export-rc5"),
        2,
        "no more dialogs"
    );
    assert_eq!(app.count("dialog skipped kind=export-rc5"), 2);
    assert_eq!(app.count("e2e dialog script mismatch"), 0);
    assert_eq!(
        snapshot_except_exports(&dirs.repo()),
        before,
        "the repository must not change"
    );
    app.assert_no_real_audio();
    app.no_csp_violation();
}

fn set_rc500(app: &App, wid: &str, memory: &str, track: u8) {
    press(app, wid, RC500_MEMORY_BOX);
    app.key(wid, "ctrl+a");
    app.typ(wid, memory);
    press(
        app,
        wid,
        if track == 2 {
            RC500_TRACK2
        } else {
            RC500_TRACK1
        },
    );
    settle();
}

/// Answers an overwrite question with Yes if the plan says the file exists.
fn yes_if_exists(app: &mut App, wid: &str) {
    let l = app.wait_line(|l| l.contains("export prepare target="), secs(10));
    if l.contains("exists=true") {
        app.key(wid, "Tab Return");
    }
}

#[test]
#[ignore]
fn export_rc500_flow() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_rc500_flow");
    let snap = |d: &Dirs| {
        let mut m = snapshot_except_exports(&d.repo());
        m.retain(|k, _| !k.ends_with("player.json"));
        m
    };
    let before = snap(&dirs);
    let b = rc5(&dirs, "B");
    let r = rc5(&dirs, "R");
    let (bs, rs) = (b.display().to_string(), r.display().to_string());
    // A track on the RC-500 that must stay untouched.
    let other = rc500_wav(&b, 7, 1);
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, b"RIFF known bytes").unwrap();
    let ans = answers(
        &dirs,
        &[
            format!("export-rc500 {bs}"),
            format!("export-rc5 {rs}"),
            format!("export-rc500 {bs}"),
        ],
    );
    let (mut app, wid) = start(&dirs, &ans, &[]);

    // 1. Mono original to memory 7, Track 2: the first export asks, then recorded.
    pick(&mut app, &wid, "mono backing", EX_MONO);
    target_line(&mut app, EX_MONO, "track");
    set_rc500(&app, &wid, "7", 2);
    press(&app, &wid, BTN_RC500);
    app.wait_line(|l| l.contains("dialog start kind=export-rc500"), secs(10));
    wait_done(&mut app);
    let t72 = rc500_wav(&b, 7, 2);
    let (rate, l, rr) = read_wav(&t72);
    assert_eq!(rate, 44100);
    assert_eq!(l, rr, "equal channels");
    assert_eq!(std::fs::read(&other).unwrap(), b"RIFF known bytes");
    wait_has(
        &app,
        &format!("calliope: export recorded id={EX_MONO} target=rc500 memory=7 track=2"),
        secs(10),
    );
    wait_has(
        &app,
        &format!("calliope-ui: export quick kind=rc500 dir={bs}"),
        secs(10),
    );
    let after1 = std::fs::read(&t72).unwrap();

    // 2. Another track, memory 8 Track 1: no dialog now.
    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    target_line(&mut app, EX_PLAIN, "track");
    set_rc500(&app, &wid, "8", 1);
    press(&app, &wid, BTN_RC500);
    app.wait_line(
        |l| l.contains(&format!("dialog skipped kind=export-rc500 dir={bs}")),
        secs(10),
    );
    wait_done(&mut app);
    assert!(rc500_wav(&b, 8, 1).is_file());
    assert_eq!(app.count("dialog start kind=export-rc500"), 1);

    // 3. The RC-5 still asks (its own folder).
    set_memory(&app, &wid, "3");
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    wait_done(&mut app);
    assert!(wav(&r, 3).is_file());

    // 4. Both "To:" rows, both "Last:" lines and a result line: the layout.
    settle();
    shot("export-rc500-1280");
    let (o1024, w1024, h1024) = layout_at(&app, &wid, 1024, 640);
    shot("export-rc500-1024");
    let (o1280, w1280, h1280) = layout_at(&app, &wid, 1280, 800);
    let _ = std::fs::write(
        repo().join("target/gui-shots/export-rc500-layout.txt"),
        format!(
            "1280x800 overflow={o1280} width={w1280} hscroll={h1280}\n\
             1024x640 overflow={o1024} width={w1024} hscroll={h1024}\n"
        ),
    );
    assert!(o1280 == 0, "overflow {o1280} at 1280x800");
    assert!(h1280 <= 0, "horizontal overflow {h1280} at 1280x800");
    assert!(h1024 <= 0, "horizontal overflow {h1024} at 1024x640");

    // 5. Back on the first track: its recorded memory and track are shown; the Library lists it.
    pick(&mut app, &wid, "mono backing", EX_MONO);
    wait_has(
        &app,
        &format!("export last-rc500 id={EX_MONO} memory=7 track=2 recorded=7/2"),
        secs(10),
    );
    settle();
    shot("export-rc500-recall");
    app.key(&wid, "alt+1");
    app.wait_view("library");
    let l = wait_has(&app, &format!("track exports id={EX_MONO} rows="), secs(10));
    assert!(l.contains("rc500"), "{l}");
    settle();
    shot("library-rc500-row");
    app.key(&wid, "alt+6");
    app.wait_view("export");

    // 6. Overwrite declined: the file stays as it was. Leaving the view ended the quick folder,
    // so this press asks for the folder again (starting in the remembered one).
    set_rc500(&app, &wid, "7", 2);
    press(&app, &wid, BTN_RC500);
    let l = app.wait_line(|l| l.contains("dialog start kind=export-rc500"), secs(10));
    assert!(l.contains("from=last"), "{l}");
    app.wait_line(
        |l| l.contains("export prepare target=rc500 result=plan exists=true"),
        secs(10),
    );
    app.key(&wid, "Return");
    let l = app.wait_line(|l| l.contains("export confirm answer="), secs(10));
    assert!(l.contains("answer=no"), "{l}");
    settle();
    assert_eq!(std::fs::read(&t72).unwrap(), after1, "No keeps the file");
    assert_eq!(app.count("dialog start kind=export-rc500"), 2);
    assert_eq!(app.count("e2e dialog script mismatch"), 0);
    drop(app);

    // 7. After a restart both dialogs start in their remembered drives.
    let ans = answers(
        &dirs,
        &[format!("export-rc500 {bs}"), format!("export-rc5 {rs}")],
    );
    let (mut app, wid) = start(&dirs, &ans, &[]);
    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    target_line(&mut app, EX_PLAIN, "track");
    press(&app, &wid, BTN_RC500);
    let l = app.wait_line(|l| l.contains("dialog start kind=export-rc500"), secs(10));
    assert!(
        l.contains("from=last") && l.contains(&format!("dir={bs}")),
        "{l}"
    );
    yes_if_exists(&mut app, &wid);
    wait_done(&mut app);
    // Let the pane finish its after-export refresh before the next press.
    wait_has(
        &app,
        &format!("calliope-ui: export quick kind=rc500 dir={bs}"),
        secs(10),
    );
    settle();
    press(&app, &wid, BTN_RC5);
    let l = app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    assert!(
        l.contains("from=last") && l.contains(&format!("dir={rs}")),
        "{l}"
    );
    yes_if_exists(&mut app, &wid);
    wait_done(&mut app);

    // 8. Nothing else happened.
    assert_eq!(app.count("e2e dialog script mismatch"), 0);
    assert_eq!(snap(&dirs), before, "the repository must not change");
    app.assert_no_real_audio();
    app.no_csp_violation();
}

#[test]
#[ignore]
fn export_rc5_quick() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_rc5_quick");
    // The Player view (step 6) saves its own state in player.json; that is not the export's.
    let snap = |d: &Dirs| {
        let mut m = snapshot_except_exports(&d.repo());
        m.retain(|k, _| !k.ends_with("player.json"));
        m
    };
    let before = snap(&dirs);
    let b = rc5(&dirs, "B");
    let c = rc5(&dirs, "C");
    let (bs, cs) = (b.display().to_string(), c.display().to_string());
    let ans = answers(
        &dirs,
        &[
            format!("export-rc5 {bs}"),
            "export-rc5 CANCEL".to_string(),
            format!("export-rc5 {bs}"),
            format!("export-rc5 {cs}"),
            format!("export-rc5 {bs}"),
        ],
    );
    let (mut app, wid) = start(&dirs, &ans, &[]);

    // 1. The first export asks; then the folder is the visit's quick folder.
    pick(&mut app, &wid, "mono backing", EX_MONO);
    target_line(&mut app, EX_MONO, "track");
    set_memory(&app, &wid, "3");
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    wait_done(&mut app);
    wait_quick(&mut app, &bs);
    assert!(wav(&b, 3).is_file());
    settle();
    shot("export-rc5-quick-1280");
    let (o1024, w1024, h1024) = layout_at(&app, &wid, 1024, 640);
    shot("export-rc5-quick-1024");
    let (o1280, w1280, h1280) = layout_at(&app, &wid, 1280, 800);
    let _ = std::fs::write(
        repo().join("target/gui-shots/export-rc5-quick-layout.txt"),
        format!(
            "1280x800 overflow={o1280} width={w1280} hscroll={h1280}\n\
             1024x640 overflow={o1024} width={w1024} hscroll={h1024}\n"
        ),
    );
    assert!(o1280 == 0, "overflow {o1280} at 1280x800");
    assert!(h1280 <= 0, "horizontal overflow {h1280} at 1280x800");
    assert!(h1024 <= 0, "horizontal overflow {h1024} at 1024x640");

    // 2. The next export goes to the same drive without a dialog.
    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    target_line(&mut app, EX_PLAIN, "track");
    set_memory(&app, &wid, "4");
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog skipped kind=export-rc5"), secs(10));
    wait_done(&mut app);
    assert!(wav(&b, 4).is_file());
    assert_eq!(app.count("dialog start kind=export-rc5"), 1);

    // 3. The drive lost its ROLAND: the dialog opens (cancelled), and the skip is over.
    std::fs::remove_dir_all(b.join("ROLAND")).unwrap();
    press(&app, &wid, BTN_RC5);
    app.wait_line(
        |l| l.contains("export quick unavailable reason=no-roland"),
        secs(10),
    );
    app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    wait_quick(&mut app, "none");
    std::fs::create_dir_all(b.join("ROLAND")).unwrap();

    // 4. Asks again, then succeeds.
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    wait_done(&mut app);
    wait_quick(&mut app, &bs);

    // 5. Change... (Memory box, Tab, Return) picks C; the next export goes there directly.
    press(&app, &wid, MEMORY_BOX);
    app.key(&wid, "Tab Return");
    let l = app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    assert!(l.contains("from=quick"), "{l}");
    wait_quick(&mut app, &cs);
    settle();
    shot("export-rc5-quick-changed");
    press(&app, &wid, BTN_RC5);
    let l = app.wait_line(|l| l.contains("dialog skipped kind=export-rc5"), secs(10));
    assert!(l.contains(&format!("dir={cs}")), "{l}");
    wait_done(&mut app);
    assert!(wav(&c, 4).is_file());

    // 6. Leaving the view and coming back ends the skip.
    app.key(&wid, "alt+5");
    app.wait_view("player");
    app.key(&wid, "alt+6");
    // The reset and the view line come in either order.
    let mut seen = (false, false);
    while seen != (true, true) {
        let l = app.wait_line(
            |l| l.trim_end() == "calliope-ui: export quick dir=none" || l.contains("view=export"),
            secs(10),
        );
        if l.contains("view=export") {
            seen.0 = true;
        } else {
            seen.1 = true;
        }
    }
    set_memory(&app, &wid, "5");
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    wait_done(&mut app);
    assert!(wav(&b, 5).is_file());

    // 7. Every answer was used, nothing else happened.
    assert_eq!(app.count("dialog start kind=export-rc5"), 5);
    assert_eq!(app.count("dialog skipped kind=export-rc5"), 2);
    assert_eq!(app.count("e2e dialog script mismatch"), 0);
    assert_eq!(snap(&dirs), before, "the repository must not change");
    app.assert_no_real_audio();
    app.no_csp_violation();
}

#[test]
#[ignore]
fn export_slow_count_in() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_slow_count_in");
    let snap = |d: &Dirs| {
        let mut m = snapshot_except_exports(&d.repo());
        m.retain(|k, _| !k.ends_with("player.json"));
        m
    };
    let before = snap(&dirs);
    let b = rc5(&dirs, "B");
    let bs = b.display().to_string();
    let ans = answers(
        &dirs,
        &[format!("export-rc5 {bs}"), format!("export-rc5 {bs}")],
    );
    let count_in = |id: &str, slow: bool| format!("export count-in id={id} slow={slow} text=");
    let plain_off = format!(
        "{}Count-in: 4 beats at 120 BPM, after 2.0 s of silence (adds 4.0 s)",
        count_in(EX_PLAIN, false)
    );
    let plain_on = format!(
        "{}Count-in: 4 beats at 60 BPM (half of 120), after 4.0 s of silence (adds 8.0 s)",
        count_in(EX_PLAIN, true)
    );
    let target = wav(&b, 5);
    {
        let (mut app, wid) = start(&dirs, &ans, &[]);
        // 1. The switch is off by default.
        pick(&mut app, &wid, "plain mp3", EX_PLAIN);
        app.wait_line(|l| l.trim_end().ends_with(&plain_off), secs(10));

        // 2. Switching it on is saved and changes the text.
        press(&app, &wid, SLOW_SWITCH);
        app.wait_line(
            |l| l.contains(&format!("export slow id={EX_PLAIN} on=true result=saved")),
            secs(10),
        );
        app.wait_line(|l| l.trim_end().ends_with(&plain_on), secs(10));
        assert_eq!(
            track_json(&dirs, EX_PLAIN)["exports"]["slow_count_in"],
            true
        );

        // 3. Layout with the longer text.
        settle();
        shot("export-slow-1280");
        let (o1280, w1280, h1280) = layout_values(&app);
        let (o1024, w1024, h1024) = layout_at(&app, &wid, 1024, 640);
        shot("export-slow-1024");
        let _ = layout_at(&app, &wid, 1280, 800);
        let _ = std::fs::write(
            repo().join("target/gui-shots/export-slow-layout.txt"),
            format!(
                "1280x800 overflow={o1280} width={w1280} hscroll={h1280}\n\
                 1024x640 overflow={o1024} width={w1024} hscroll={h1024}\n"
            ),
        );
        assert!(o1280 == 0, "overflow {o1280} at 1280x800");
        assert!(h1280 <= 0, "horizontal overflow {h1280} at 1280x800");
        assert!(h1024 <= 0, "horizontal overflow {h1024} at 1024x640");

        // 4. Slow export: 4 s of silence, 4 beats at 60 BPM, then the original.
        set_memory(&app, &wid, "5");
        press(&app, &wid, BTN_RC5);
        app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
        wait_done(&mut app);
        let l = wait_has(&app, "calliope: export start", secs(10));
        assert!(
            l.contains("slow=true")
                && l.contains("silence_frames=176400")
                && l.contains("lead_frames=352800"),
            "{l}"
        );
        let (_, w, _) = read_wav(&target);
        let original = w.len() - 352800;
        assert!(
            (original as i64 - 44100 * 4).abs() < 5000,
            "the original is about 4 s, got {original}"
        );
        assert!(w[..176400].iter().all(|&v| v == 0.0), "silence");
        assert!(
            w[176400..176400 + 400].iter().any(|&v| v != 0.0),
            "the first tick is at 176400"
        );

        // 5. The switch is per track.
        pick(&mut app, &wid, "mono backing", EX_MONO);
        app.wait_line(|l| l.contains(&count_in(EX_MONO, false)), secs(10));
        pick(&mut app, &wid, "plain mp3", EX_PLAIN);
        app.wait_line(|l| l.trim_end().ends_with(&plain_on), secs(10));
        wait_has(&app, "export last id=", secs(10));
        app.assert_no_real_audio();
    }

    // 6. After a restart both tracks have their own value.
    let (mut app, wid) = start(&dirs, &ans, &[]);
    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    app.wait_line(|l| l.trim_end().ends_with(&plain_on), secs(10));
    pick(&mut app, &wid, "mono backing", EX_MONO);
    app.wait_line(|l| l.contains(&count_in(EX_MONO, false)), secs(10));
    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    app.wait_line(|l| l.trim_end().ends_with(&plain_on), secs(10));

    // 7. Off again: the key is gone and the export is short again (after the overwrite question).
    press(&app, &wid, SLOW_SWITCH);
    app.wait_line(
        |l| l.contains(&format!("export slow id={EX_PLAIN} on=false result=saved")),
        secs(10),
    );
    app.wait_line(|l| l.trim_end().ends_with(&plain_off), secs(10));
    assert!(
        track_json(&dirs, EX_PLAIN)["exports"]
            .get("slow_count_in")
            .is_none(),
        "{}",
        track_json(&dirs, EX_PLAIN)
    );
    settle();
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    app.wait_line(
        |l| l.contains("export prepare target=rc5 result=plan exists=true"),
        secs(10),
    );
    app.key(&wid, "Tab Return");
    let l = app.wait_line(|l| l.contains("export confirm answer="), secs(10));
    assert!(l.contains("answer=yes"), "{l}");
    wait_done(&mut app);
    let (_, w, _) = read_wav(&target);
    assert!(
        (w.len() as i64 - 176400 - 44100 * 4).abs() < 5000,
        "176400 + original, got {}",
        w.len()
    );
    assert!(w.len() < 352800 + 44100 * 4 - 100_000, "shorter than slow");

    // 8. Everything was used, nothing else changed.
    assert_eq!(app.count("dialog start kind=export-rc5"), 1);
    assert_eq!(app.count("e2e dialog script mismatch"), 0);
    assert_eq!(snap(&dirs), before, "the repository must not change");
    app.assert_no_real_audio();
    app.no_csp_violation();
}

#[test]
#[ignore]
fn export_rc5_refusals() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_rc5_refusals");
    let plain = dirs.base().join("plain-drive");
    std::fs::create_dir_all(&plain).unwrap();
    let ans = answers(&dirs, &[format!("export-rc5 {}", plain.display())]);
    let (mut app, wid) = start(&dirs, &ans, &[]);
    pick(&mut app, &wid, "stem mix", EX_STEM);
    target_line(&mut app, EX_STEM, "track");

    set_memory(&app, &wid, "abc");
    press(&app, &wid, BTN_RC5);
    app.wait_line(
        |l| l.contains("export prepare target=rc5 result=refused"),
        secs(10),
    );
    settle();
    shot("export-refused-memory");
    assert!(
        lines_with(&app, "dialog start").is_empty(),
        "a bad memory opens no dialog"
    );
    assert!(lines_with(&app, "dialog kind=").is_empty());

    set_memory(&app, &wid, "5");
    press(&app, &wid, BTN_RC5);
    app.wait_line(|l| l.contains("dialog start kind=export-rc5"), secs(10));
    app.wait_line(
        |l| l.contains("export prepare target=rc5 result=refused"),
        secs(10),
    );
    settle();
    shot("export-refused-no-roland");
    assert_eq!(
        std::fs::read_dir(&plain).unwrap().count(),
        0,
        "nothing created on the drive"
    );
    if dirs.app_config().join("settings.json").exists() {
        assert!(
            settings(&dirs).get("rc5_dir").is_none_or(|v| v.is_null()),
            "a refused drive is not remembered"
        );
    }
    assert_eq!(app.count("export phase="), 0);
    app.no_csp_violation();
}

#[test]
#[ignore]
fn export_mp3_and_ogg() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_mp3_and_ogg");
    let before = snapshot_except_exports(&dirs.repo());
    let dest = dirs.base().join("music");
    std::fs::create_dir_all(&dest).unwrap();
    let ans = answers(
        &dirs,
        &[
            format!("export-audio {}", dest.display()),
            format!("export-audio {}", dest.display()),
            "export-audio CANCEL".to_string(),
        ],
    );
    let (mut app, wid) = start(&dirs, &ans, &[]);
    pick(&mut app, &wid, "stem mix", EX_STEM);
    target_line(&mut app, EX_STEM, "track");

    press(&app, &wid, BTN_MP3);
    let l = app.wait_line(|l| l.contains("dialog start kind=export-audio"), secs(10));
    assert!(!l.contains("from=last"), "{l}");
    wait_done(&mut app);
    settle();
    shot("export-mp3-done");
    let mp3 = dest.join("The Example Band - Stem Mix.mp3");
    assert!(mp3.is_file());
    let t = tags(&mp3);
    assert_eq!(t["title"], "Stem Mix");
    assert_eq!(t["artist"], "The Example Band");
    assert_eq!(t["album"], "Export Tests");
    assert_eq!(t["track"], "3");
    assert!(t["date"].as_str().unwrap().starts_with("2021"), "{t:?}");
    let dur: f64 = out(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
            &mp3.display().to_string(),
        ],
    )
    .parse()
    .unwrap();
    assert!(
        (dur - 8.0).abs() < 0.2,
        "4 s + 2 s silence + 2 s count-in, got {dur}"
    );

    press(&app, &wid, BTN_OGG);
    let l = app.wait_line(|l| l.contains("dialog start kind=export-audio"), secs(10));
    assert!(l.contains("from=last"), "{l}");
    app.wait_line(|l| l.contains("export done path="), secs(30));
    settle();
    shot("export-ogg-done");
    let ogg = dest.join("The Example Band - Stem Mix.ogg");
    assert!(ogg.is_file());
    let t = tags(&ogg);
    assert_eq!(t["title"], "Stem Mix");
    assert_eq!(t["artist"], "The Example Band");
    assert_eq!(t["album"], "Export Tests");
    assert_eq!(t["track"], "3");
    assert_eq!(settings(&dirs)["export_dir"], dest.display().to_string());
    wait_has(&app, "calliope: export recorded", secs(10));
    let j = track_json(&dirs, EX_STEM);
    assert_eq!(j["exports"]["mp3"]["path"], mp3.display().to_string());
    assert_eq!(j["exports"]["ogg"]["path"], ogg.display().to_string());
    wait_has(&app, &format!("export last id={EX_STEM}"), secs(10));
    settle();
    shot("export-last-lines");
    assert!(
        layout_overflow(&app) <= 14,
        "layout overflow {}",
        layout_overflow(&app)
    );
    size(&wid, 1024, 640);
    settle();
    shot("export-last-lines-1024");
    size(&wid, 1280, 800);

    // The dialog starts where the last file went.
    press(&app, &wid, BTN_MP3);
    let l = app.wait_line(|l| l.contains("dialog start kind=export-audio"), secs(10));
    assert!(
        l.contains("from=recorded") && l.contains(&format!("dir={}", dest.display())),
        "{l}"
    );
    sleep_ms(500);

    // The Library shows the rows.
    app.key(&wid, "alt+1");
    app.wait_view("library");
    wait_has(
        &app,
        &format!("track exports id={EX_STEM} rows=mp3,ogg"),
        secs(10),
    );
    settle();
    // Scroll the fields to the bottom to see the rows.
    let _ = std::process::Command::new("xdotool")
        .args(["mousemove", "--window", &wid, "940", "300"])
        .status();
    for _ in 0..8 {
        let _ = std::process::Command::new("xdotool")
            .args(["click", "5"])
            .status();
    }
    settle();
    shot("library-export-rows");
    assert!(
        settings(&dirs)
            .get("rc5_memory")
            .is_none_or(|v| v.is_null()),
        "only RC-5 exports set the memory"
    );
    let mut names: Vec<_> = std::fs::read_dir(&dest)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "The Example Band - Stem Mix.mp3",
            "The Example Band - Stem Mix.ogg"
        ]
    );
    assert_eq!(
        snapshot_except_exports(&dirs.repo()),
        before,
        "the repository must not change"
    );
    app.assert_no_real_audio();
    app.no_csp_violation();
}

#[test]
#[ignore]
fn export_info_keeps_library_edit() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_info_keeps_library_edit");
    let dest = dirs.base().join("music");
    std::fs::create_dir_all(&dest).unwrap();
    let ans = answers(&dirs, &[format!("export-audio {}", dest.display())]);
    let (mut app, wid) = start(&dirs, &ans, &[]);
    app.key(&wid, "alt+1");
    app.wait_view("library");
    pick(&mut app, &wid, "plain mp3", EX_PLAIN);
    app.key(&wid, "ctrl+e");
    app.wait_contains(&format!("mode=edit id={EX_PLAIN}"));
    // Band, Album, Title: the title is changed (no rename confirmation).
    app.key(&wid, "Tab Tab Tab ctrl+a");
    app.typ(&wid, "Plain Edited");
    settle();

    app.key(&wid, "alt+6");
    app.wait_view("export");
    press(&app, &wid, BTN_MP3);
    app.wait_line(|l| l.contains("dialog start kind=export-audio"), secs(10));
    wait_done(&mut app);
    wait_has(&app, "calliope: export recorded", secs(10));
    settle();

    app.key(&wid, "alt+1");
    app.wait_view("library");
    settle();
    app.key(&wid, "ctrl+s");
    app.wait_contains(&format!("saved id={EX_PLAIN}"));
    settle();
    assert_eq!(app.count("conflict"), 0, "no conflict");
    let j = track_json(&dirs, EX_PLAIN);
    assert_eq!(j["title"], "Plain Edited");
    assert!(j["exports"]["mp3"]["path"].is_string(), "{j}");
    wait_has(
        &app,
        &format!("track exports id={EX_PLAIN} rows=mp3"),
        secs(10),
    );
    app.no_csp_violation();
}

/// Makes a folder writable again when dropped, so the next run can delete it.
struct Restore(PathBuf);
impl Drop for Restore {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
    }
}

#[test]
#[ignore]
fn export_cancel_and_failure() {
    if !ready() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let dirs = export_dirs("export_cancel_and_failure");
    let before = snapshot(&dirs.repo());
    let dest = dirs.base().join("music");
    let ro = dirs.base().join("readonly");
    std::fs::create_dir_all(&dest).unwrap();
    std::fs::create_dir_all(&ro).unwrap();
    let _restore = Restore(ro.clone());
    let ans = answers(
        &dirs,
        &[
            format!("export-audio {}", dest.display()),
            format!("export-audio {}", ro.display()),
        ],
    );
    // The export takes as long as the audio (8.4 s): time to look at it and cancel.
    let (mut app, wid) = start(&dirs, &ans, &[("CALLIOPE_E2E_EXPORT_PACE", "1")]);
    pick(&mut app, &wid, "long intro", EX_LONG);
    target_line(&mut app, EX_LONG, "track");
    press(&app, &wid, BTN_MP3);
    app.wait_line(|l| l.contains("export phase=writing"), secs(15));
    sleep_ms(1500);
    shot("export-running");
    // The focus moved to Cancel when the export started.
    app.key(&wid, "Return");
    app.wait_line(|l| l.contains("export phase=cancelled"), secs(10));
    settle();
    shot("export-cancelled");
    assert_eq!(
        std::fs::read_dir(&dest).unwrap().count(),
        0,
        "nothing left in the destination"
    );
    assert_eq!(app.count("export done path="), 0);

    // A read-only destination: the failure is shown with the system's reason.
    if out("id", &["-u"]) == "0" {
        println!("skipping the read-only part: running as root");
    } else {
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        press(&app, &wid, BTN_MP3);
        let l = app.wait_line(
            |l| l.contains("export failed message=") || l.contains("result=refused"),
            secs(30),
        );
        assert!(
            l.contains("Permission denied") || l.contains("ermission"),
            "{l}"
        );
        settle();
        shot("export-failed");
        assert_eq!(std::fs::read_dir(&ro).unwrap().count(), 0);
    }
    assert_eq!(
        snapshot(&dirs.repo()),
        before,
        "the repository must not change"
    );
    app.assert_no_real_audio();
    app.no_csp_violation();
}

/// Scrolls the content at (940, 300) all the way down.
fn scroll_to_end(wid: &str) {
    let _ = std::process::Command::new("xdotool")
        .args(["mousemove", "--window", wid, "940", "300"])
        .status();
    for _ in 0..8 {
        let _ = std::process::Command::new("xdotool")
            .args(["click", "5"])
            .status();
    }
    settle();
}

/// A drive in a temp folder, so that its path is about as long as a real mount point.
fn drive(prefix: &str, root: &str) -> tempfile::TempDir {
    let d = tempfile::Builder::new().prefix(prefix).tempdir().unwrap();
    std::fs::create_dir(d.path().join(root)).unwrap();
    d
}

#[test]
#[ignore]
fn export_tascam_flow() {
    if !ready() {
        return;
    }
    let dirs = export_dirs("export_tascam_flow");
    // The fullest pane: every destination exported before, and a first beat, which makes the
    // count-in text take two lines.
    let at = "2026-12-28T12:00:00Z";
    let mut j = track_json(&dirs, EX_STEM);
    let music = "/home/player/Music/The Example Band - Stem Mix";
    j["exports"] = serde_json::json!({
        "rc5": {"memory": 3, "at": at},
        "rc500": {"memory": 8, "track": 1, "at": at},
        "mp3": {"path": format!("{music}.mp3"), "at": at},
        "ogg": {"path": format!("{music}.ogg"), "at": at},
    });
    std::fs::write(
        dirs.track_json(EX_STEM),
        serde_json::to_vec_pretty(&j).unwrap(),
    )
    .unwrap();
    std::fs::write(
        dirs.track_dir(EX_STEM).join("player.json"),
        serde_json::json!({"schema_version": 7, "tempo": {"beats_per_bar": 4,
            "segments": [{"start_ms": 2300.0, "found_ms": 2300.0, "bpm": 120.0}]}})
        .to_string(),
    )
    .unwrap();
    let snap = |d: &Dirs| {
        let mut m = snapshot_except_exports(&d.repo());
        m.retain(|k, _| !k.ends_with("player.json"));
        m
    };
    let before = snap(&dirs);

    let rc5_drive = drive("calliope-RC5-", "ROLAND");
    let rc500_drive = drive("calliope-RC500-", "ROLAND");
    let tascam = drive("calliope-DR05-", "MUSIC");
    let ts = tascam.path().display().to_string();
    let ans = answers(
        &dirs,
        &[
            format!("export-rc5 {}", rc5_drive.path().display()),
            format!("export-rc500 {}", rc500_drive.path().display()),
            format!("export-tascam {ts}"),
        ],
    );
    let (mut app, wid) = start(&dirs, &ans, &[]);
    pick(&mut app, &wid, "stem mix", EX_STEM);
    target_line(&mut app, EX_STEM, "track");
    wait_has(
        &app,
        &format!("export last-rc500 id={EX_STEM} memory=8 track=1"),
        secs(10),
    );
    settle();

    // The two-line count-in moves everything below it: the click points come from the log line.
    let click = geometry(&app);

    // The RC exports first, for their "To:" lines and "Change..." buttons.
    press(&app, &wid, click["rc5"]);
    wait_done(&mut app);
    wait_has(&app, "calliope-ui: export quick dir=/", secs(10));
    settle();
    press(&app, &wid, click["rc500"]);
    wait_done(&mut app);
    wait_has(&app, "calliope-ui: export quick kind=rc500 dir=/", secs(10));
    settle();

    // 1. To the Tascam: one dialog, the file at its place, the same bytes as on the RC-5.
    assert_eq!(geometry(&app).get("tascam_change"), None, "no drive yet");
    press(&app, &wid, click["tascam"]);
    app.wait_line(|l| l.contains("dialog start kind=export-tascam"), secs(10));
    wait_done(&mut app);
    wait_has(
        &app,
        &format!("calliope-ui: export drive dir={ts}"),
        secs(10),
    );
    let target = tascam
        .path()
        .join("MUSIC/backing/The Example Band/Export Tests/03 - Stem Mix.wav");
    let written = std::fs::read(&target).unwrap();
    assert!(
        written == std::fs::read(wav(rc5_drive.path(), 3)).unwrap(),
        "the RC-5 audio"
    );
    wait_has(
        &app,
        &format!("calliope: export recorded id={EX_STEM} target=tascam path=MUSIC/backing/"),
        secs(10),
    );
    // Let the pane reload the info, for the "Last:" line.
    settle();
    settle();

    // 2. The layout with every line shown.
    let g = geometry(&app);
    let (button, change) = (g["tascam"], g["tascam_change"]);
    assert!(
        (change.0 - TASCAM_CHANGE.0).abs() <= 4 && (change.1 - button.1).abs() <= 4,
        "Change... beside the button: constant x of {TASCAM_CHANGE:?}, measured {change:?} and {button:?}"
    );
    let lines = |app: &App| {
        ["export layout overflow=", "export geometry"]
            .map(|w| lines_with(app, w).pop().unwrap())
            .join("\n")
    };
    let (o1280, _, h1280) = layout_values(&app);
    let l1280 = lines(&app);
    shot("export-tascam-1280");
    let (_, _, h1024) = layout_at(&app, &wid, 1024, 640);
    let l1024 = lines(&app);
    shot("export-tascam-1024");
    scroll_to_end(&wid);
    shot("export-tascam-1024-end");
    let _ = std::fs::write(
        repo().join("target/gui-shots/export-tascam-layout.txt"),
        format!("1280x800\n{l1280}\n1024x640\n{l1024}\n"),
    );
    assert!(o1280 == 0, "overflow {o1280} at 1280x800");
    assert!(h1280 <= 0, "horizontal overflow {h1280} at 1280x800");
    assert!(h1024 <= 0, "horizontal overflow {h1024} at 1024x640");
    layout_at(&app, &wid, 1280, 800);

    // 3. Again: no dialog, the overwrite question; Escape keeps the file.
    let writing = app.count("export phase=writing");
    press(&app, &wid, geometry(&app)["tascam"]);
    app.wait_line(
        |l| l.contains(&format!("dialog skipped kind=export-tascam dir={ts}")),
        secs(10),
    );
    app.wait_line(
        |l| l.contains("export prepare target=tascam result=plan exists=true"),
        secs(10),
    );
    settle();
    shot("export-tascam-confirm");
    app.key(&wid, "Escape");
    let l = app.wait_line(|l| l.contains("export confirm answer="), secs(10));
    assert!(l.contains("answer=no"), "{l}");
    settle();
    assert!(
        std::fs::read(&target).unwrap() == written,
        "Escape keeps it"
    );
    assert_eq!(
        app.count("export phase=writing"),
        writing,
        "nothing started"
    );

    // 4. The Library lists all five.
    app.key(&wid, "alt+1");
    app.wait_view("library");
    wait_has(
        &app,
        &format!("track exports id={EX_STEM} rows=rc5,rc500,tascam,mp3,ogg"),
        secs(10),
    );
    settle();
    scroll_to_end(&wid);
    shot("library-tascam-row");

    assert_eq!(app.count("dialog start kind=export-tascam"), 1);
    assert_eq!(app.count("e2e dialog script mismatch"), 0);
    assert_eq!(snap(&dirs), before, "the repository must not change");
    app.assert_no_real_audio();
    app.no_csp_violation();
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
