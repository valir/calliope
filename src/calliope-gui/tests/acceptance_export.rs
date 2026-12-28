//! Rust-side acceptance tests of specs/gui-export.md (plan section 7), through the `do_*`
//! functions of `export_ipc`. Temporary directories only (a copy of `tests/fixtures/library-export`,
//! temp destinations), the scripted dialog, the local ffmpeg/ffprobe; no real drive, no audio device.
//! Every length is "the original + 4 beats at the first section's BPM" (owner answer 1).

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use calliope_gui::audio_out::ManualBackend;
use calliope_gui::export_ipc::{
    do_choose_rc5_folder, do_export_info, do_prepare_export, do_prepare_loop_export,
    do_set_slow_count_in, do_start_export, remember_memory, ExportInfo,
};
use calliope_gui::export_job::{
    ExportPhase, ExportPlan, ExportSnapshot, ExportState, Sink, TargetReq,
};
use calliope_gui::export_rules::NO_TEMPO_REASON;
use calliope_gui::ipc::RepoState;
use calliope_gui::loop_cut::LoopTake;
use calliope_gui::picker::{DialogKind, ScriptedPicker};
use calliope_gui::player::{LoopAction, OpenSpec, PlayerManager, SpeedAction};
use calliope_gui::player_source;
use calliope_gui::repository::{Repository, SaveTrackRequest};
use calliope_gui::settings::SettingsStore;
use calliope_gui::speed::Training;
use calliope_gui::tempo_store::FileTempoStore;
use calliope_gui::tools::Tools;

const BAND: &str = "The Example Band";

type Tree = BTreeMap<String, Option<Vec<u8>>>;

/// Every file (bytes) and folder under `dir`, by relative path.
fn tree(dir: &Path) -> Tree {
    fn walk(root: &Path, dir: &Path, out: &mut Tree) {
        for e in std::fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let rel = e.path().strip_prefix(root).unwrap().display().to_string();
            if e.file_type().unwrap().is_dir() {
                out.insert(rel, None);
                walk(root, &e.path(), out);
            } else {
                out.insert(rel, Some(std::fs::read(e.path()).unwrap()));
            }
        }
    }
    let mut out = Tree::new();
    walk(dir, dir, &mut out);
    out
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dest);
        } else {
            std::fs::copy(e.path(), dest).unwrap();
        }
    }
}

fn real_tools() -> Tools {
    Tools::discover(&std::env::var_os("PATH").unwrap_or_default())
}

fn id(n: u32) -> String {
    format!("0199c0a0-0000-7000-8000-000000000{n}")
}

struct Env {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    home: PathBuf,
    answers: PathBuf,
    settings_file: PathBuf,
    before: Tree,
    st: RepoState,
    picker: Arc<ScriptedPicker>,
    export: ExportState,
}

impl Env {
    fn new() -> Self {
        Self::with(ExportState::new(Box::new(real_tools)))
    }

    fn with(export: ExportState) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/library-export"),
            &repo,
        );
        let home = tmp.path().join("home");
        std::fs::create_dir(&home).unwrap();
        let answers = tmp.path().join("answers");
        std::fs::write(&answers, "").unwrap();
        let picker = Arc::new(ScriptedPicker::new(answers.clone()));
        let st = RepoState::new(repo.clone(), Box::new(picker.clone()));
        let settings_file = tmp.path().join("settings.json");
        let before = tree(&repo);
        Env {
            _tmp: tmp,
            repo,
            home,
            answers,
            settings_file,
            before,
            st,
            picker,
            export,
        }
    }

    /// The settings as the file holds them: a restart before every call.
    fn settings(&self) -> SettingsStore {
        SettingsStore::open(self.settings_file.clone())
    }

    fn repo_unchanged(&self) {
        assert!(tree(&self.repo) == self.before, "the repository changed");
    }

    /// Like `repo_unchanged`, but `track.json` may differ in its `exports` (a successful export
    /// records its info there); every other file is byte-identical and nothing is added or removed.
    fn repo_unchanged_except_exports(&self) {
        let now = tree(&self.repo);
        assert_eq!(
            now.keys().collect::<Vec<_>>(),
            self.before.keys().collect::<Vec<_>>(),
            "files were added or removed"
        );
        for (k, v) in &now {
            let was = &self.before[k];
            if k.ends_with("/track.json") {
                let strip = |b: &Option<Vec<u8>>| {
                    let mut j: serde_json::Value =
                        serde_json::from_slice(b.as_ref().unwrap()).unwrap();
                    j.as_object_mut().unwrap().remove("exports");
                    j
                };
                assert_eq!(strip(v), strip(was), "{k} changed beyond its exports");
            } else {
                assert!(v == was, "{k} changed");
            }
        }
    }

    /// A folder with a `ROLAND` folder in it, like an RC-5 drive.
    fn rc5(&self, name: &str) -> PathBuf {
        let b = self.home.join(name);
        std::fs::create_dir_all(b.join("ROLAND")).unwrap();
        b
    }

    fn folder(&self, name: &str) -> PathBuf {
        let b = self.home.join(name);
        std::fs::create_dir_all(&b).unwrap();
        b
    }

    fn info(&self, n: u32) -> ExportInfo {
        do_export_info(&self.st, &self.settings(), &FileTempoStore, &id(n)).unwrap()
    }

    fn slow(&self, n: u32, on: bool) -> ExportInfo {
        do_set_slow_count_in(&self.st, &self.settings(), &FileTempoStore, &id(n), on).unwrap()
    }

    /// Scripts the folder dialog of `target` to answer `base`.
    fn answer(&self, target: &TargetReq, base: &Path) {
        let kind = match target {
            TargetReq::Rc5 { .. } => "export-rc5",
            TargetReq::Rc500 { .. } => "export-rc500",
            TargetReq::Tascam => "export-tascam",
            _ => "export-audio",
        };
        self.script_answer(kind, base);
    }

    fn script_answer(&self, kind: &str, base: &Path) {
        let old = std::fs::read_to_string(&self.answers).unwrap();
        std::fs::write(&self.answers, format!("{old}{kind} {}\n", base.display())).unwrap();
    }

    fn prepare(&self, n: u32, target: TargetReq) -> Result<Option<ExportPlan>, String> {
        do_prepare_export(
            &self.st,
            &self.settings(),
            &self.export,
            &FileTempoStore,
            Some(self.home.clone()),
            &id(n),
            target,
        )
    }

    /// An RC-5 prepare that asks to reuse the folder `reuse` (what the frontend echoes).
    fn prepare_reuse(
        &self,
        n: u32,
        memory: &str,
        reuse: Option<&Path>,
    ) -> Result<Option<ExportPlan>, String> {
        self.prepare(
            n,
            TargetReq::Rc5 {
                memory: memory.into(),
                reuse: reuse.map(|p| p.to_string_lossy().into_owned()),
            },
        )
    }

    fn start(&self, token: &str, overwrite: bool) -> Result<ExportSnapshot, String> {
        let path = self.settings_file.clone();
        let sink: Sink = Arc::new(|_| {});
        do_start_export(
            &self.st,
            &self.export,
            &FileTempoStore,
            token,
            overwrite,
            sink,
            Box::new(move |k, n| remember_memory(&SettingsStore::open(path), k, n)),
        )
    }

    fn wait(&self) -> ExportSnapshot {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let s = self.export.snapshot().unwrap();
            if !matches!(s.phase, ExportPhase::Writing | ExportPhase::Finishing) {
                return s;
            }
            assert!(Instant::now() < end, "the export did not end: {s:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Dialog -> plan -> start (overwriting when the plan says the target exists) -> end.
    fn export(&self, n: u32, target: TargetReq, base: &Path) -> (ExportPlan, ExportSnapshot) {
        self.answer(&target, base);
        let plan = self.prepare(n, target).unwrap().expect("a plan");
        self.start(&plan.token, plan.exists).unwrap();
        let s = self.wait();
        (plan, s)
    }
}

fn rc5(m: &str) -> TargetReq {
    TargetReq::Rc5 {
        memory: m.into(),
        reuse: None,
    }
}

fn rc500(m: &str, t: u8) -> TargetReq {
    TargetReq::Rc500 {
        memory: m.into(),
        track: t,
        reuse: None,
    }
}

fn rc500_wav_path(base: &Path, n: u32, t: u8) -> PathBuf {
    base.join(format!("ROLAND/WAVE/{n:03}_{t}/{n:03}_{t}.WAV"))
}

fn wav_path(base: &Path, n: u32) -> PathBuf {
    base.join(format!("ROLAND/WAVE/{n:03}_1/{n:03}_1.WAV"))
}

/// Checks the 44-byte float32 stereo header exactly and returns (rate, left, right).
fn read_wav(p: &Path) -> (u32, Vec<f32>, Vec<f32>) {
    let b = std::fs::read(p).unwrap();
    let n = (b.len() - 44) as u32;
    assert_eq!(&b[0..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 36 + n);
    assert_eq!(&b[8..16], b"WAVEfmt ");
    assert_eq!(u32::from_le_bytes(b[16..20].try_into().unwrap()), 16);
    assert_eq!(
        u16::from_le_bytes(b[20..22].try_into().unwrap()),
        3,
        "IEEE float"
    );
    assert_eq!(
        u16::from_le_bytes(b[22..24].try_into().unwrap()),
        2,
        "stereo"
    );
    let rate = u32::from_le_bytes(b[24..28].try_into().unwrap());
    assert_eq!(u32::from_le_bytes(b[28..32].try_into().unwrap()), rate * 8);
    assert_eq!(u16::from_le_bytes(b[32..34].try_into().unwrap()), 8);
    assert_eq!(u16::from_le_bytes(b[34..36].try_into().unwrap()), 32);
    assert_eq!(&b[36..40], b"data");
    assert_eq!(
        u32::from_le_bytes(b[40..44].try_into().unwrap()),
        n,
        "no chunk after the samples"
    );
    let s: Vec<f32> = b[44..]
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let l = s.chunks_exact(2).map(|f| f[0]).collect();
    let r = s.chunks_exact(2).map(|f| f[1]).collect();
    (rate, l, r)
}

/// Any audio file decoded by ffmpeg to stereo f32 at 44.1 kHz: (left, right).
fn decode(p: &Path) -> (Vec<f32>, Vec<f32>) {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(p)
        .args([
            "-map",
            "0:a:0",
            "-f",
            "f32le",
            "-acodec",
            "pcm_f32le",
            "-ac",
            "2",
            "-ar",
            "44100",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s: Vec<f32> = out
        .stdout
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    (
        s.chunks_exact(2).map(|f| f[0]).collect(),
        s.chunks_exact(2).map(|f| f[1]).collect(),
    )
}

fn probe(p: &Path) -> serde_json::Value {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format_tags:stream_tags:stream=codec_name",
            "-of",
            "json",
        ])
        .arg(p)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

fn tag(v: &serde_json::Value, key: &str) -> Option<String> {
    [&v["format"]["tags"], &v["streams"][0]["tags"]]
        .iter()
        .find_map(|t| {
            t.as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.as_str().unwrap().to_string())
        })
}

fn goertzel(x: &[f32], hz: f32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * hz / 44100.0;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &v in x {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt() / x.len().max(1) as f32
}

fn assert_seconds(frames: usize, want: f64, tol: f64) {
    let s = frames as f64 / 44100.0;
    assert!((s - want).abs() <= tol, "{s} s, expected {want} s");
}

// ---- which tracks can be exported ----

#[test]
fn ac_stem_track_with_mix_is_exportable() {
    let e = Env::new();
    let i = e.info(401);
    assert!(i.available && i.reason.is_none());
    assert_eq!(i.source.as_deref(), Some("backings/backing.flac"));
    for (target, kind, base) in [
        (rc5("7"), "export-rc5", e.rc5("rc5")),
        (TargetReq::Mp3, "export-audio", e.folder("mp3")),
        (TargetReq::Ogg, "export-audio", e.folder("ogg")),
    ] {
        std::fs::write(&e.answers, format!("{kind} {}\n", base.display())).unwrap();
        assert!(e.prepare(401, target).unwrap().is_some(), "{kind}");
    }
    e.repo_unchanged();
}

#[test]
fn ac_stem_track_without_mix_is_not_exportable() {
    let e = Env::new();
    for (n, why) in [
        (402, "No mix saved yet: save one in the Editor"),
        (
            408,
            "The saved mix (backings/backing.flac) is missing: save it again in the Editor",
        ),
    ] {
        let i = e.info(n);
        assert!(!i.available);
        assert_eq!(i.reason.as_deref(), Some(why));
        for t in [rc5("7"), TargetReq::Mp3, TargetReq::Ogg] {
            assert_eq!(e.prepare(n, t).unwrap_err(), why);
        }
    }
    assert!(
        e.picker.starts().is_empty(),
        "no dialog for a track that cannot be exported"
    );
    e.repo_unchanged();
}

#[test]
fn ac_track_without_tempo_is_not_exportable() {
    let e = Env::new();
    let i = e.info(410);
    assert!(!i.available && i.count_in.is_none());
    assert_eq!(i.reason.as_deref(), Some(NO_TEMPO_REASON));
    let base = e.rc5("rc5");
    for t in [rc5("7"), TargetReq::Mp3, TargetReq::Ogg, TargetReq::Tascam] {
        assert_eq!(e.prepare(410, t).unwrap_err(), NO_TEMPO_REASON);
    }
    assert!(e.picker.starts().is_empty());
    assert!(!base.join("ROLAND/WAVE").exists());
    e.repo_unchanged();
}

#[test]
fn ac_plain_backing_is_exportable() {
    let e = Env::new();
    let i = e.info(403);
    assert!(i.available);
    assert_eq!(i.source.as_deref(), Some("backing.mp3"));
    let base = e.rc5("rc5");
    let (_, s) = e.export(403, rc5("3"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (rate, l, _) = read_wav(&wav_path(&base, 3));
    assert_eq!(rate, 44100);
    assert_seconds(l.len(), 8.0, 0.03);
    e.repo_unchanged_except_exports();
}

// ---- the RC-5 ----

#[test]
fn ac_rc5_memory_7() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let (plan, s) = e.export(401, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(plan.path, wav_path(&base, 7).display().to_string());
    let (rate, l, r) = read_wav(&wav_path(&base, 7));
    assert_eq!(rate, 44100);
    // 2.0 s of silence + 4 beats at 120 BPM (2.0 s) + the 4 s original.
    assert_eq!(l.len(), 176400 + 176400);
    let (ol, or) = decode(
        &e.repo
            .join("tracks")
            .join(id(401))
            .join("backings/backing.flac"),
    );
    assert_eq!(ol.len(), 176400);
    // The original is unchanged after the lead; the ticks are all inside the count-in.
    assert!(
        l[176400..] == ol[..] && r[176400..] == or[..],
        "the original differs"
    );
    assert!(l[..88200].iter().all(|&v| v == 0.0), "silence first");
    assert!(l[88200..176400].iter().any(|&v| v != 0.0), "no ticks");
    assert_eq!(
        std::fs::read_dir(wav_path(&base, 7).parent().unwrap())
            .unwrap()
            .count(),
        1
    );
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc5_without_roland() {
    let e = Env::new();
    let base = e.folder("plain");
    let before = tree(&base);
    e.answer(&rc5("7"), &base);
    let err = e.prepare(401, rc5("7")).unwrap_err();
    assert_eq!(
        err,
        format!(
            "No ROLAND folder in {}: is the RC-5 mounted?",
            base.display()
        )
    );
    assert!(tree(&base) == before && before.is_empty());
    assert_eq!(
        e.settings().get().rc5_dir,
        None,
        "a refused folder is not remembered"
    );
    e.repo_unchanged();
}

#[test]
fn ac_rc5_overwrite_confirmed() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let dir = wav_path(&base, 7).parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(wav_path(&base, 7), b"old").unwrap();
    std::fs::write(dir.join("notes.txt"), b"mine").unwrap();
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    assert!(plan.exists, "the confirmation can name {}", plan.path);
    // Without the confirmation nothing is replaced.
    assert!(e
        .start(&plan.token, false)
        .unwrap_err()
        .contains("already exists"));
    assert_eq!(std::fs::read(wav_path(&base, 7)).unwrap(), b"old");
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    e.start(&plan.token, true).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    let (_, l, _) = read_wav(&wav_path(&base, 7));
    assert_eq!(l.len(), 176400 + 176400);
    assert_eq!(std::fs::read(dir.join("notes.txt")).unwrap(), b"mine");
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_overwrite_declined() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let dir = wav_path(&base, 7).parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(wav_path(&base, 7), b"old").unwrap();
    let before = tree(&base);
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    assert!(plan.exists);
    // The user answers No: `start_export` is never called. Nothing changed.
    assert!(tree(&base) == before);
    assert!(e.export.snapshot().is_none());
    e.repo_unchanged();
}

#[test]
fn ac_rc5_mono_becomes_stereo() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let (_, s) = e.export(404, rc5("2"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (rate, l, r) = read_wav(&wav_path(&base, 2));
    assert_eq!(rate, 44100);
    assert!(l == r, "both channels carry the same signal");
    assert!(l.iter().any(|v| v.abs() > 0.1));
    assert_eq!(l.len(), 176400 + 176400);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc5_bad_memory_numbers() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let before = tree(&base);
    e.answer(&rc5("7"), &base);
    for bad in ["0", "100", "abc", "", "7.5", "-3"] {
        assert_eq!(
            e.prepare(401, rc5(bad)).unwrap_err(),
            "Enter a memory number from 1 to 99",
            "{bad:?}"
        );
    }
    assert!(e.picker.starts().is_empty(), "refused before any dialog");
    assert!(tree(&base) == before);
    e.repo_unchanged();
}

#[test]
fn ac_rc5_resamples_48k() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let (_, s) = e.export(405, rc5("5"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (rate, l, _) = read_wav(&wav_path(&base, 5));
    assert_eq!(rate, 44100);
    // 2.4 s of silence + 4 beats at 100 BPM (2.4 s) + the 4 s original.
    let want = 211680 + 176400;
    assert!(l.len().abs_diff(want) <= 1, "{} vs {want}", l.len());
    let tone = &l[211680 + 20000..211680 + 40000];
    assert!(goertzel(tone, 1000.0) > 5.0 * goertzel(tone, 440.0));
    e.repo_unchanged_except_exports();
}

// ---- MP3 and OGG ----

#[test]
fn ac_mp3_export() {
    let e = Env::new();
    let out = e.folder("out");
    let (plan, s) = e.export(401, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let file = out.join(format!("{BAND} - Stem Mix.mp3"));
    assert_eq!(plan.path, file.display().to_string());
    let v = probe(&file);
    assert_eq!(v["streams"][0]["codec_name"], "mp3");
    assert_eq!(tag(&v, "title").as_deref(), Some("Stem Mix"));
    assert_eq!(tag(&v, "artist").as_deref(), Some(BAND));
    assert_eq!(tag(&v, "album").as_deref(), Some("Export Tests"));
    assert_eq!(tag(&v, "track").as_deref(), Some("3"));
    assert_eq!(tag(&v, "date").as_deref(), Some("2021"));
    assert_seconds(decode(&file).0.len(), 8.0, 0.03);
    // A track with an odd name and no album.
    let (_, s) = e.export(409, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let odd = out.join("AC_DC_ - Live_ A_B_.mp3");
    assert!(odd.is_file());
    assert_eq!(tag(&probe(&odd), "track"), None);
    assert_eq!(
        std::fs::read_dir(&out).unwrap().count(),
        2,
        "no part file is left"
    );
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_ogg_export() {
    let e = Env::new();
    let out = e.folder("out");
    let (_, s) = e.export(401, TargetReq::Ogg, &out);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let file = out.join(format!("{BAND} - Stem Mix.ogg"));
    let v = probe(&file);
    assert_eq!(v["streams"][0]["codec_name"], "vorbis");
    assert_eq!(tag(&v, "title").as_deref(), Some("Stem Mix"));
    assert_eq!(tag(&v, "artist").as_deref(), Some(BAND));
    assert_eq!(tag(&v, "album").as_deref(), Some("Export Tests"));
    assert_seconds(decode(&file).0.len(), 8.0, 0.03);
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
    e.repo_unchanged_except_exports();
}

// ---- cancel and failure ----

#[test]
fn ac_cancel_leaves_nothing() {
    let e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let base = e.rc5("rc5");
    let before = tree(&base);
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    let snap = e.start(&plan.token, false).unwrap();
    assert_eq!(snap.phase, ExportPhase::Writing);
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        wav_path(&base, 7).parent().unwrap().exists(),
        "the export is under way"
    );
    assert!(e.export.cancel(&snap.job).is_some());
    let s = e.wait();
    assert_eq!(s.phase, ExportPhase::Cancelled);
    assert!(tree(&base) == before, "nothing is left in the destination");
    e.repo_unchanged();
}

#[test]
fn ac_unwritable_destination() {
    let e = Env::new();
    let root = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .any(|l| l.starts_with("Uid:") && l.split_whitespace().nth(1) == Some("0"));
    if root {
        eprintln!("skipped: running as root");
        return;
    }
    let out = e.folder("ro");
    std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o555)).unwrap();
    e.answer(&TargetReq::Mp3, &out);
    let plan = e.prepare(401, TargetReq::Mp3).unwrap().unwrap();
    let err = e.start(&plan.token, false).unwrap_err();
    std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        err.starts_with("Cannot write to ") && err.contains("Permission denied"),
        "{err}"
    );
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    e.repo_unchanged();
}

// ---- remembered folders and memory ----

#[test]
fn ac_remembered_after_restart() {
    let e = Env::new();
    let rc5_a = e.rc5("rc5-a");
    let out = e.folder("out");
    let (_, s) = e.export(401, rc5("7"), &rc5_a);
    assert_eq!(s.phase, ExportPhase::Done);
    let (_, s) = e.export(403, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Done);

    // "Restart": a store opened again from the same file, new dialog and state objects.
    let settings = e.settings();
    assert_eq!(settings.get().rc5_dir, Some(rc5_a.clone()));
    assert_eq!(settings.get().export_dir, Some(out.clone()));
    assert_eq!(settings.get().rc5_memory, Some(7));
    // The exported track shows its recorded memory, any other one the suggestion after it.
    let memory = |n| {
        do_export_info(&e.st, &settings, &FileTempoStore, &id(n))
            .unwrap()
            .memory
    };
    assert_eq!((memory(401), memory(403)), (7, 8));

    let answers = e.home.join("answers2");
    std::fs::write(
        &answers,
        format!(
            "export-rc5 {}\nexport-audio {}\n",
            rc5_a.display(),
            out.display()
        ),
    )
    .unwrap();
    let picker = Arc::new(ScriptedPicker::new(answers));
    let st = RepoState::new(e.repo.clone(), Box::new(picker.clone()));
    let export = ExportState::new(Box::new(real_tools));
    let prep = |n, t| {
        do_prepare_export(
            &st,
            &settings,
            &export,
            &FileTempoStore,
            Some(e.home.clone()),
            &id(n),
            t,
        )
        .unwrap()
        .unwrap()
    };
    prep(401, rc5("8"));
    prep(403, TargetReq::Ogg);
    assert_eq!(
        picker.starts(),
        [
            (DialogKind::ExportRc5, Some(rc5_a.clone())),
            (DialogKind::ExportAudio, Some(out.clone()))
        ]
    );

    // 99 stays 99 (for a track without a recorded memory).
    settings.set_rc5_memory(Some(99)).unwrap();
    assert_eq!(
        do_export_info(&e.st, &e.settings(), &FileTempoStore, &id(403))
            .unwrap()
            .memory,
        99
    );
    e.repo_unchanged_except_exports();
}

// ---- the count-in ----

#[test]
fn ac_count_in_before_the_first_beat() {
    // (track, file, first beat frame in the original, lead frames, original length in frames)
    for (n, first, lead) in [(406u32, 22050usize, 176400usize), (407, 132300, 211680)] {
        let e = Env::new();
        let wav_base = e.rc5("rc5");
        let out = e.folder("out");
        let (_, s) = e.export(n, rc5("7"), &wav_base);
        assert_eq!(s.phase, ExportPhase::Done, "{n} {s:?}");
        let (_, wl, wr) = read_wav(&wav_path(&wav_base, 7));
        let (_, s) = e.export(n, TargetReq::Mp3, &out);
        assert_eq!(s.phase, ExportPhase::Done, "{n} {s:?}");
        let mp3 = std::fs::read_dir(&out)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let (ml, _) = decode(&mp3);

        let original = e.repo.join("tracks").join(id(n));
        let src = if n == 406 {
            original.join("backings/backing.flac")
        } else {
            original.join("intro.flac")
        };
        let (ol, or) = decode(&src);
        // Length: the original + 4 beats of silence + 4 beats of count-in.
        assert_eq!(wl.len(), lead + ol.len(), "{n}");
        assert_seconds(ml.len(), (lead + ol.len()) as f64 / 44100.0, 0.03);
        // The ticks sit at silence + first + {0, 1, 2, 2.5, 3, 3.5} beats; the last tick is half a beat
        // before the first beat, which is at the end of the lead (4 beats of silence + 4 of count-in).
        let beat = lead / 8;
        let silence = 4 * beat;
        let ticks: Vec<usize> = [0.0, 1.0, 2.0, 2.5, 3.0, 3.5]
            .iter()
            .map(|o| silence + first + (o * beat as f64).round() as usize)
            .collect();
        assert_eq!(
            ticks[5],
            silence + first + (3.5 * beat as f64).round() as usize,
            "the last tick"
        );
        assert!(
            ticks[5] + 1400 < lead + first,
            "half a beat after the last tick, then the first beat (no silent beat)"
        );
        assert_eq!(
            silence + first + 4 * beat,
            lead + first,
            "the first beat is 4 beats after the start of the count-in"
        );
        // WAV: silence + exactly six ticks until the original starts; the original after the lead
        // is bit-exact except under a tick that overlaps it.
        for (k, v) in wl[..lead].iter().enumerate() {
            if !ticks.iter().any(|&t| k >= t && k < t + 1400) {
                assert_eq!(*v, 0.0, "{n}: frame {k} should be silent");
            }
        }
        for &t in &ticks {
            assert!(
                goertzel(&wl[t..t + 1300], 1500.0) > 0.05,
                "{n}: no tick at {t}"
            );
        }
        let untouched = |k: usize| !ticks.iter().any(|&t| k >= t && k < t + 1400);
        for k in (lead..wl.len()).step_by(7) {
            if untouched(k) {
                assert_eq!(wl[k], ol[k - lead], "{n}: frame {k}");
                assert_eq!(wr[k], or[k - lead], "{n}: frame {k}");
            }
        }
        // MP3: the same ticks in the lossy copy (only those in the digital silence are checked).
        for &t in ticks.iter().filter(|&&t| t + 3000 < lead.max(first)) {
            let quiet = &ml[t + 3000..t + 4300];
            assert!(
                goertzel(&ml[t + 50..t + 1350], 1500.0) > 10.0 * goertzel(quiet, 1500.0).max(1e-6),
                "{n}: mp3 tick at {t}"
            );
        }
        e.repo_unchanged_except_exports();
    }
}

// ==== QA additions: owner decisions and edge cases ====

fn write_tempo(e: &mut Env, n: u32, json: serde_json::Value) {
    let p = e.repo.join("tracks").join(id(n)).join("player.json");
    std::fs::write(p, serde_json::to_vec(&json).unwrap()).unwrap();
    e.before = tree(&e.repo);
}

fn tempo(bpb: u32, start_ms: u32, bpm: f64) -> serde_json::Value {
    serde_json::json!({"schema_version": 6, "tempo": {"beats_per_bar": bpb,
        "segments": [{"start_ms": start_ms, "bpm": bpm}]}})
}

/// Onset of the ticks: the first sample that differs from the expected (silence ++ original),
/// searched in `[from, to)`. `orig` is the interleaved-free left channel of the source.
fn tick_onset(out: &[f32], orig: &[f32], lead: usize, from: usize, to: usize) -> Option<usize> {
    (from..to.min(out.len())).find(|&k| out[k] != if k >= lead { orig[k - lead] } else { 0.0 })
}

fn probe_stream(p: &Path) -> serde_json::Value {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,sample_rate,channels:format=duration",
            "-of",
            "json",
        ])
        .arg(p)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

fn script(path: &Path, body: &str) {
    // Written under another name and renamed into place: opening a script that a process is
    // still running for writing fails with "Text file busy", a rename does not.
    let tmp = path.with_extension("tmp-script");
    std::fs::write(&tmp, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::rename(&tmp, path).unwrap();
}

fn real_ffmpeg() -> PathBuf {
    real_tools().ffmpeg.unwrap()
}

fn ticks_for(first: usize, beat: usize) -> Vec<usize> {
    [0.0, 1.0, 2.0, 2.5, 3.0, 3.5]
        .iter()
        .map(|o| first + (o * beat as f64).round() as usize)
        .collect()
}

#[test]
fn ac_count_in_odd_beat_length_rounds_once_and_ticks_are_exact() {
    let mut e = Env::new();
    write_tempo(&mut e, 401, tempo(4, 333, 120.7));
    let base = e.rc5("rc5");
    let (_, s) = e.export(401, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, l, _) = read_wav(&wav_path(&base, 7));
    let (ol, _) = decode(
        &e.repo
            .join("tracks")
            .join(id(401))
            .join("backings/backing.flac"),
    );
    let beat = (44100.0f64 * 60.0 / 120.7).round() as usize;
    let first = (333.0f64 * 44.1).round() as usize;
    assert_eq!(
        l.len(),
        8 * beat + 176400,
        "original + exactly 4 beats of silence and 4 of count-in, the beat rounded once"
    );
    for &t in &ticks_for(4 * beat + first, beat) {
        let o = tick_onset(&l, &ol, 8 * beat, t.saturating_sub(200), t + 400)
            .unwrap_or_else(|| panic!("no tick near {t}"));
        assert!(o >= t && o <= t + 3, "tick at {t} starts at {o}");
    }
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_count_in_ignores_speed_and_bar_length() {
    let mut e = Env::new();
    let mut t = tempo(3, 0, 120.0);
    t["speed"] = serde_json::json!(0.5);
    write_tempo(&mut e, 401, t);
    let base = e.rc5("rc5");
    let (_, s) = e.export(401, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, l, _) = read_wav(&wav_path(&base, 7));
    assert_eq!(
        l.len(),
        176400 + 176400,
        "always 4 beats of silence and 4 of count-in at the first section's BPM, speed 100 %"
    );
    let info = e.info(401);
    assert_eq!(info.count_in.unwrap().lead_ms, 2000.0);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_count_in_uses_the_first_section_only_and_the_map_as_it_is_at_start() {
    let mut e = Env::new();
    write_tempo(
        &mut e,
        401,
        serde_json::json!({"schema_version": 6, "tempo": {"beats_per_bar": 4,
        "segments": [{"start_ms": 0, "bpm": 120.0}, {"start_ms": 1000, "bpm": 60.0}]}}),
    );
    let base = e.rc5("rc5");
    let (_, s) = e.export(401, rc5("1"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(read_wav(&wav_path(&base, 1)).1.len(), 176400 + 176400);

    // The first beat moves between prepare and start: the ticks follow the new map.
    e.answer(&rc5("2"), &base);
    let plan = e.prepare(401, rc5("2")).unwrap().unwrap();
    write_tempo(&mut e, 401, tempo(4, 1000, 120.0));
    e.start(&plan.token, plan.exists).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    let (_, l, _) = read_wav(&wav_path(&base, 2));
    let (ol, _) = decode(
        &e.repo
            .join("tracks")
            .join(id(401))
            .join("backings/backing.flac"),
    );
    assert_eq!(l.len(), 176400 + 176400);
    for &t in &ticks_for(88200 + 44100, 22050) {
        let o = tick_onset(&l, &ol, 176400, t.saturating_sub(200), t + 400)
            .unwrap_or_else(|| panic!("no tick near {t}"));
        assert!(o >= t && o <= t + 3, "tick at {t} starts at {o}");
    }
    assert!(
        tick_onset(&l, &ol, 176400, 0, 88200 + 44100).is_none(),
        "nothing before the moved first tick"
    );

    // The map is emptied between prepare and start: refused, nothing written.
    e.answer(&rc5("3"), &base);
    let plan = e.prepare(401, rc5("3")).unwrap().unwrap();
    std::fs::remove_file(e.repo.join("tracks").join(id(401)).join("player.json")).unwrap();
    e.before = tree(&e.repo);
    assert!(e.start(&plan.token, false).is_err());
    assert!(!wav_path(&base, 3).exists() && !wav_path(&base, 3).parent().unwrap().exists());
    e.repo_unchanged();
}

#[test]
fn ac_rc5_memory_numbers_at_the_boundaries() {
    let e = Env::new();
    let base = e.rc5("rc5");
    for (m, folder) in [
        ("1", "001_1"),
        ("99", "099_1"),
        (" 7 ", "007_1"),
        ("007", "007_1"),
    ] {
        let (plan, s) = e.export(409, rc5(m), &base);
        assert_eq!(s.phase, ExportPhase::Done, "{m} {s:?}");
        let want = base.join(format!("ROLAND/WAVE/{folder}/{}.WAV", folder));
        assert_eq!(plan.path, want.display().to_string());
        assert!(want.is_file());
        read_wav(&want);
        // "007" after " 7 " asks for confirmation; e.export overwrites on exists.
    }
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc5_refusals_write_nothing() {
    let e = Env::new();
    let missing = e.home.join("not-there");
    let file = e.home.join("a-file");
    std::fs::write(&file, b"x").unwrap();
    let roland_file = e.folder("rf");
    std::fs::write(roland_file.join("ROLAND"), b"x").unwrap();
    let wave_file = e.rc5("wf");
    std::fs::create_dir_all(wave_file.join("ROLAND")).unwrap();
    std::fs::write(wave_file.join("ROLAND/WAVE"), b"x").unwrap();
    let target_dir = e.rc5("td");
    std::fs::create_dir_all(wav_path(&target_dir, 7)).unwrap();
    let roland_itself = e.rc5("drive").join("ROLAND");
    let cases = [
        &missing,
        &file,
        &roland_file,
        &wave_file,
        &target_dir,
        &roland_itself,
    ];
    let before: Vec<Tree> = cases
        .iter()
        .map(|b| if b.is_dir() { tree(b) } else { Tree::new() })
        .collect();
    for b in cases {
        e.answer(&rc5("7"), b);
        assert!(e.prepare(401, rc5("7")).is_err(), "{}", b.display());
    }
    assert!(!missing.exists());
    for (b, t) in cases.iter().zip(before) {
        if b.is_dir() {
            assert!(tree(b) == t, "{} changed", b.display());
        }
    }
    let err = {
        e.answer(&rc5("7"), &roland_itself);
        e.prepare(401, rc5("7")).unwrap_err()
    };
    assert!(err.contains("is the RC-5 mounted?"), "{err}");
    assert_eq!(
        e.settings().get().rc5_dir,
        None,
        "no refused folder is remembered"
    );
    e.repo_unchanged();
}

#[test]
fn ac_destination_inside_the_repository_is_refused() {
    let mut e = Env::new();
    let inside = e.repo.join("tracks");
    e.answer(&TargetReq::Mp3, &inside);
    assert!(e.prepare(401, TargetReq::Mp3).is_err());
    let rc = e.repo.join("drive");
    std::fs::create_dir_all(rc.join("ROLAND")).unwrap();
    e.before = tree(&e.repo);
    e.answer(&rc5("7"), &rc);
    assert!(e.prepare(401, rc5("7")).is_err());
    // The repository root itself, too.
    e.answer(&TargetReq::Ogg, &e.repo);
    assert!(e.prepare(401, TargetReq::Ogg).is_err());
    assert_eq!(e.settings().get().export_dir, None);
    e.repo_unchanged();
}

#[test]
fn ac_mp3_and_ogg_keep_the_source_rate_and_channels() {
    let e = Env::new();
    let out = e.folder("out");
    for (n, rate, ch, secs) in [(405u32, "48000", 2, 8.8), (404, "44100", 1, 8.0)] {
        for (t, ext, codec) in [
            (TargetReq::Mp3, "mp3", "mp3"),
            (TargetReq::Ogg, "ogg", "vorbis"),
        ] {
            let (plan, s) = e.export(n, t, &out);
            assert_eq!(s.phase, ExportPhase::Done, "{n} {ext} {s:?}");
            let v = probe_stream(Path::new(&plan.path));
            let st = &v["streams"][0];
            assert_eq!(st["codec_name"], codec);
            assert_eq!(st["sample_rate"], rate, "{n} {ext}");
            assert_eq!(st["channels"], ch, "{n} {ext}");
            assert_seconds(decode(Path::new(&plan.path)).0.len(), secs, 0.04);
        }
    }
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_encoder_settings_and_tags_reach_ffmpeg() {
    let e = Env::new();
    let log = e.home.join("argv.log");
    let fake = e.home.join("ffmpeg");
    script(
        &fake,
        &format!(
            "echo \"$*\" >> {}\nexec {} \"$@\"",
            log.display(),
            real_ffmpeg().display()
        ),
    );
    let f2 = fake.clone();
    let e = Env {
        export: ExportState::new(Box::new(move || Tools {
            ffmpeg: Some(f2.clone()),
            ..real_tools()
        })),
        ..e
    };
    let out = e.folder("out");
    for t in [TargetReq::Mp3, TargetReq::Ogg] {
        let (_, s) = e.export(401, t, &out);
        assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    }
    let log = std::fs::read_to_string(&log).unwrap();
    let enc = |name: &str| {
        log.lines()
            .find(|l| l.contains(name))
            .unwrap_or_else(|| panic!("no {name} in {log}"))
            .to_string()
    };
    let mp3 = enc("libmp3lame");
    assert!(mp3.contains("-q:a 2"), "MP3 VBR quality 2: {mp3}");
    assert!(mp3.contains("-metadata title=Stem Mix") && mp3.contains("artist=The Example Band"));
    assert!(
        mp3.contains("album=Export Tests") && mp3.contains("track=3") && mp3.contains("date=2021")
    );
    let ogg = enc("libvorbis");
    assert!(ogg.contains("-q:a 6"), "Ogg quality 6: {ogg}");
    assert!(ogg.contains("track=3") && ogg.contains("date=2021"));
    // The mp3 is VBR: it carries a Xing header.
    let b = std::fs::read(out.join(format!("{BAND} - Stem Mix.mp3"))).unwrap();
    assert!(
        b.windows(4).take(2000).any(|w| w == b"Xing"),
        "no VBR (Xing) header"
    );
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_file_names_with_invalid_characters_and_an_empty_band() {
    let mut e = Env::new();
    let p = e.repo.join("tracks").join(id(401)).join("track.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["band"] = "Led<Zep>|\\x".into();
    v["title"] = "a/b\\c*?\"d:e".into();
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let p2 = e.repo.join("tracks").join(id(403)).join("track.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p2).unwrap()).unwrap();
    v["band"] = "".into();
    v["title"] = "Solo".into();
    std::fs::write(&p2, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    e.before = tree(&e.repo);
    let out = e.folder("out");
    let (plan, s) = e.export(401, TargetReq::Ogg, &out);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let f = Path::new(&plan.path);
    assert_eq!(
        f.parent().unwrap(),
        out,
        "the file stays in the chosen folder"
    );
    let name = f.file_name().unwrap().to_str().unwrap();
    assert!(!name.chars().any(|c| "/\\<>:\"|?*".contains(c)), "{name}");
    assert!(name.ends_with(".ogg") && name.contains(" - "));
    assert_eq!(
        tag(&probe(f), "title").as_deref(),
        Some("a/b\\c*?\"d:e"),
        "tags keep the real text"
    );
    let (plan, s) = e.export(403, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(Path::new(&plan.path).file_name().unwrap(), "Solo.mp3");
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_mp3_overwrite_needs_confirmation_and_replaces() {
    let e = Env::new();
    let out = e.folder("out");
    let f = out.join(format!("{BAND} - Stem Mix.mp3"));
    std::fs::write(&f, b"old").unwrap();
    e.answer(&TargetReq::Mp3, &out);
    let plan = e.prepare(401, TargetReq::Mp3).unwrap().unwrap();
    assert!(plan.exists && plan.path == f.display().to_string());
    assert!(e
        .start(&plan.token, false)
        .unwrap_err()
        .contains("already exists"));
    assert_eq!(std::fs::read(&f).unwrap(), b"old");
    // The refused token is spent or still valid; either way a fresh plan then Yes replaces it.
    e.answer(&TargetReq::Mp3, &out);
    let plan = e.prepare(401, TargetReq::Mp3).unwrap().unwrap();
    e.start(&plan.token, true).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    assert_seconds(decode(&f).0.len(), 8.0, 0.03);
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
    // A used token cannot start a second export.
    assert!(e.start(&plan.token, true).is_err());
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_missing_tools_and_encoders_are_refused_before_the_dialog() {
    let e = Env::new();
    let out = e.folder("out");
    let base = e.rc5("rc5");
    // No ffmpeg at all.
    let none = Env {
        export: ExportState::new(Box::new(Tools::default)),
        ..e
    };
    for (t, d) in [
        (rc5("7"), &base),
        (TargetReq::Mp3, &out),
        (TargetReq::Ogg, &out),
    ] {
        none.answer(&t, d);
        let err = none.prepare(401, t).unwrap_err();
        assert!(err.contains("Install ffmpeg"), "{err}");
    }
    assert!(none.picker.starts().is_empty());
    // An ffmpeg without the encoders.
    let fake = none.home.join("ffmpeg");
    script(
        &fake,
        &format!(
            "case \"$*\" in *-encoders*) echo ' A..... aac AAC';; *) exec {} \"$@\";; esac",
            real_ffmpeg().display()
        ),
    );
    let f2 = fake.clone();
    let e = Env {
        export: ExportState::new(Box::new(move || Tools {
            ffmpeg: Some(f2.clone()),
            ..real_tools()
        })),
        ..none
    };
    let err = e.prepare(401, TargetReq::Mp3).unwrap_err();
    assert!(
        err.contains("MP3 encoder") && err.contains("libmp3lame"),
        "{err}"
    );
    let err = e.prepare(401, TargetReq::Ogg).unwrap_err();
    assert!(err.contains("libvorbis"), "{err}");
    assert!(
        e.picker.starts().is_empty(),
        "the user is not asked for a folder for nothing"
    );
    // The RC-5 export needs no encoder.
    let (_, s) = e.export(401, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_failing_encoder_fails_with_its_reason_and_leaves_nothing() {
    let e = Env::new();
    let fake = e.home.join("ffmpeg");
    script(&fake, &format!("case \"$*\" in *pipe:0*) head -c 200000 >/dev/null; echo 'disk is full' >&2; exit 1;; esac\nexec {} \"$@\"", real_ffmpeg().display()));
    let f2 = fake.clone();
    let e = Env {
        export: ExportState::new(Box::new(move || Tools {
            ffmpeg: Some(f2.clone()),
            ..real_tools()
        })),
        ..e
    };
    let out = e.folder("out");
    std::fs::write(out.join("keep.txt"), b"mine").unwrap();
    let before = tree(&out);
    let (_, s) = e.export(401, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Failed);
    assert!(s.message.unwrap_or_default().contains("disk is full"));
    assert!(tree(&out) == before, "no partial file");
    e.repo_unchanged();
}

#[test]
fn ac_cancelled_mp3_leaves_nothing_and_a_second_export_is_refused_meanwhile() {
    let e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let out = e.folder("out");
    std::fs::write(out.join("keep.txt"), b"mine").unwrap();
    let before = tree(&out);
    e.answer(&TargetReq::Mp3, &out);
    let plan = e.prepare(401, TargetReq::Mp3).unwrap().unwrap();
    let snap = e.start(&plan.token, false).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        tree(&out) != before,
        "a part file exists while the export runs"
    );
    e.answer(&TargetReq::Ogg, &out);
    assert_eq!(
        e.prepare(403, TargetReq::Ogg).unwrap_err(),
        "An export is running"
    );
    assert!(e.export.cancel(&snap.job).is_some());
    assert_eq!(e.wait().phase, ExportPhase::Cancelled);
    assert!(tree(&out) == before, "nothing is left but what was there");
    e.repo_unchanged();
}

#[test]
fn ac_long_intro_is_kept_and_a_stem_or_other_files_are_never_exported() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let (_, s) = e.export(407, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, l, _) = read_wav(&wav_path(&base, 7));
    let (lead, first) = (211680usize, 132300usize);
    assert_eq!(l.len(), lead + 264600);
    // The original's 3 s of silence and its tone are where the original put them.
    let tone = |a: usize| goertzel(&l[a..a + 20000], 440.0);
    assert!(tone(lead + first + 5000) > 20.0 * tone(lead + first - 30000).max(1e-6));
    assert!(
        tone(lead + first + 5000) > 0.02,
        "{}",
        tone(lead + first + 5000)
    );
    // 401 holds a guitar stem; the export is the backing (330/550 Hz), not the stem.
    let (_, s) = e.export(401, rc5("8"), &base);
    assert_eq!(s.phase, ExportPhase::Done);
    let (_, l, r) = read_wav(&wav_path(&base, 8));
    let w = 176400 + 5000..176400 + 25000;
    assert!(goertzel(&l[w.clone()], 330.0) > 5.0 * goertzel(&l[w.clone()], 550.0));
    assert!(goertzel(&r[w.clone()], 550.0) > 5.0 * goertzel(&r[w], 330.0));
    e.repo_unchanged_except_exports();
}

// ---- the export info (specs/gui-export-info.md) ----

fn exports_of(e: &Env, n: u32) -> calliope_gui::export_record::TrackExports {
    Repository::new(&e.repo)
        .load_record(&id(n))
        .unwrap()
        .exports
}

fn track_json(e: &Env, n: u32) -> std::path::PathBuf {
    e.repo.join("tracks").join(id(n)).join("track.json")
}

/// Writes `exports` into a track's `track.json` by hand and takes that as the new baseline.
fn write_exports(e: &mut Env, n: u32, exports: serde_json::Value) {
    let p = track_json(e, n);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["exports"] = exports;
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
    e.before = tree(&e.repo);
}

fn is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .any(|l| l.starts_with("Uid:") && l.split_whitespace().nth(1) == Some("0"))
}

const STALE: &str = "2020-01-01T00:00:00Z";

#[test]
fn ac_info_never_exported_has_none() {
    let e = Env::new();
    for n in [401, 403, 404, 405] {
        assert_eq!(exports_of(&e, n), Default::default(), "{n}");
        assert_eq!(e.info(n).last, Default::default());
    }
    assert_eq!(e.info(401).memory, 1);
}

#[test]
fn ac_info_rc5_recorded() {
    let e = Env::new();
    let base = e.rc5("rc5");
    let (_, s) = e.export(401, rc5("7"), &base);
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    let x = exports_of(&e, 401);
    let r = x.rc5.clone().unwrap();
    assert_eq!(r.memory, 7);
    assert!(
        r.at.len() == 20 && r.at.ends_with('Z'),
        "an RFC 3339 UTC time: {}",
        r.at
    );
    assert!(x.mp3.is_none() && x.ogg.is_none());
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_info_memory_from_record() {
    let e = Env::new();
    let base = e.rc5("rc5");
    e.export(401, rc5("7"), &base);
    // The exported track shows its own memory, another one the next after the last used.
    assert_eq!(e.info(401).memory, 7);
    assert_eq!(e.info(401).last.rc5.unwrap().memory, 7);
    assert_eq!(e.info(403).memory, 8);
}

#[test]
fn ac_info_rc5_reexport_same_memory() {
    let mut e = Env::new();
    write_exports(
        &mut e,
        401,
        serde_json::json!({"rc5": {"memory": 7, "at": STALE}}),
    );
    let base = e.rc5("rc5");
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    assert!(plan.exists || !wav_path(&base, 7).exists());
    assert!(plan.path.ends_with("ROLAND/WAVE/007_1/007_1.WAV"));
    e.start(&plan.token, plan.exists).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    // The same export again: the file exists now, the confirmation names it, Yes replaces it.
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    assert!(plan.exists && plan.path.ends_with("ROLAND/WAVE/007_1/007_1.WAV"));
    write_exports(
        &mut e,
        401,
        serde_json::json!({"rc5": {"memory": 7, "at": STALE}}),
    );
    e.start(&plan.token, true).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    let r = exports_of(&e, 401).rc5.unwrap();
    assert_eq!(r.memory, 7);
    assert_ne!(r.at, STALE, "the time was updated");
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_info_rc5_other_memory() {
    let mut e = Env::new();
    write_exports(
        &mut e,
        401,
        serde_json::json!({"rc5": {"memory": 7, "at": STALE}}),
    );
    let base = e.rc5("rc5");
    let (_, s) = e.export(401, rc5("12"), &base);
    assert_eq!(s.phase, ExportPhase::Done);
    let r = exports_of(&e, 401).rc5.unwrap();
    assert_eq!(r.memory, 12);
    assert_ne!(r.at, STALE);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_info_rc5_clears_previous_holder() {
    let mut e = Env::new();
    write_exports(
        &mut e,
        401,
        serde_json::json!({
            "rc5": {"memory": 7, "at": STALE},
            "mp3": {"path": "/music/a.mp3", "at": STALE},
            "ogg": {"path": "/music/a.ogg", "at": STALE}
        }),
    );
    let base = e.rc5("rc5");
    let (_, s) = e.export(403, rc5("7"), &base);
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    assert_eq!(exports_of(&e, 403).rc5.unwrap().memory, 7);
    let a = exports_of(&e, 401);
    assert!(a.rc5.is_none(), "A lost its RC-5 entry");
    assert_eq!(a.mp3.unwrap().path, "/music/a.mp3");
    assert_eq!(a.ogg.unwrap().path, "/music/a.ogg");
    // A's other fields are untouched, `modified` included.
    let j: serde_json::Value =
        serde_json::from_slice(&std::fs::read(track_json(&e, 401)).unwrap()).unwrap();
    assert_eq!(j["modified"], "2026-10-23T10:00:00Z");
    assert!(j["exports"].get("rc5").is_none());
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_info_file_paths() {
    let e = Env::new();
    let d = e.folder("music");
    let (_, s) = e.export(401, TargetReq::Mp3, &d);
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    let x = exports_of(&e, 401);
    assert_eq!(
        x.mp3.unwrap().path,
        d.join(format!("{BAND} - Stem Mix.mp3"))
            .display()
            .to_string()
    );
    assert!(x.ogg.is_none() && x.rc5.is_none());
    let d2 = e.folder("music2");
    e.export(401, TargetReq::Ogg, &d2);
    let x = exports_of(&e, 401);
    assert_eq!(
        x.ogg.clone().unwrap().path,
        d2.join(format!("{BAND} - Stem Mix.ogg"))
            .display()
            .to_string()
    );
    assert!(x
        .mp3
        .clone()
        .unwrap()
        .path
        .starts_with(&d.display().to_string()));
    assert_eq!(e.info(401).last, x);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_info_mp3_dialog_starts_in_recorded_folder() {
    let e = Env::new();
    let d = e.folder("music");
    let other = e.folder("other");
    e.export(401, TargetReq::Mp3, &d);
    e.export(403, TargetReq::Mp3, &other); // the remembered folder is `other` now
    let start_of = |n: u32, t: TargetReq, answer: &Path| {
        e.answer(&t, answer);
        e.prepare(n, t).unwrap().unwrap();
        e.picker.starts().last().unwrap().1.clone()
    };
    assert_eq!(start_of(401, TargetReq::Mp3, &other), Some(d.clone()));
    // OGG has no entry: it starts in the remembered folder (the last pick, `other`).
    assert_eq!(start_of(401, TargetReq::Ogg, &d), Some(other.clone()));
    // Both the recorded and the remembered folder are gone: home.
    let gone = e.folder("gone");
    e.export(404, TargetReq::Mp3, &gone);
    std::fs::remove_dir_all(&gone).unwrap();
    assert_eq!(start_of(404, TargetReq::Mp3, &other), Some(e.home.clone()));
}

#[test]
fn ac_info_nothing_recorded_on_cancel_refusal_failure() {
    let entry = serde_json::json!({
        "rc5": {"memory": 7, "at": STALE},
        "mp3": {"path": "/music/a.mp3", "at": STALE}
    });
    // Cancelled.
    let mut e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    write_exports(&mut e, 401, entry.clone());
    let base = e.rc5("rc5");
    e.answer(&rc5("9"), &base);
    let plan = e.prepare(401, rc5("9")).unwrap().unwrap();
    let snap = e.start(&plan.token, false).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    e.export.cancel(&snap.job);
    assert_eq!(e.wait().phase, ExportPhase::Cancelled);
    e.repo_unchanged();
    // Refused: no ROLAND folder, a bad memory.
    let e2 = Env::new();
    let plain = e2.folder("plain");
    e2.answer(&rc5("9"), &plain);
    assert!(e2.prepare(401, rc5("9")).is_err());
    assert!(e2.prepare(401, rc5("100")).is_err());
    e2.repo_unchanged();
    // Overwrite declined: the plan is made, `start` is never called.
    let mut e3 = Env::new();
    write_exports(&mut e3, 401, entry.clone());
    let b3 = e3.rc5("rc5");
    std::fs::create_dir_all(wav_path(&b3, 9).parent().unwrap()).unwrap();
    std::fs::write(wav_path(&b3, 9), b"old").unwrap();
    e3.answer(&rc5("9"), &b3);
    assert!(e3.prepare(401, rc5("9")).unwrap().unwrap().exists);
    e3.repo_unchanged();
    // Failed: the encoder dies.
    let e4 = Env::new();
    let fake = e4.home.join("ffmpeg");
    script(
        &fake,
        &format!(
            "case \"$*\" in *pipe:0*) head -c 200000 >/dev/null; echo 'disk is full' >&2; exit 1;; esac\nexec {} \"$@\"",
            real_ffmpeg().display()
        ),
    );
    let mut e4 = Env {
        export: ExportState::new(Box::new(move || Tools {
            ffmpeg: Some(fake.clone()),
            ..real_tools()
        })),
        ..e4
    };
    write_exports(&mut e4, 401, entry);
    let out = e4.folder("out");
    let (_, s) = e4.export(401, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Failed);
    e4.repo_unchanged();
}

#[test]
fn ac_info_kept_by_library_save() {
    let e = Env::new();
    let d = e.folder("music");
    let repo = Repository::new(&e.repo);
    let rev = repo.load_record(&id(401)).unwrap().revision;
    e.export(401, TargetReq::Mp3, &d);
    let rec = repo.load_record(&id(401)).unwrap();
    assert_eq!(rec.revision, rev, "an export doesn't change the revision");
    let before = rec.exports.clone();
    let edits = calliope_gui::track_meta::TrackEdits {
        band: rec.band.clone(),
        album: rec.album.clone(),
        title: rec.title.clone(),
        composers: rec.composers.clone(),
        year: Some(2024),
        source_url: None,
        copyright: None,
    };
    // A save made from the record loaded before the export still goes through.
    let saved = repo
        .save_track(
            SaveTrackRequest {
                id: id(401),
                revision: rev,
                edits,
                tablatures: vec![],
                position: None,
                album_position: None,
                group: vec![],
            },
            &|_| None,
        )
        .unwrap();
    assert_eq!(saved.track.year, Some(2024));
    assert_eq!(saved.track.exports, before);
    assert_eq!(exports_of(&e, 401), before);
}

#[test]
fn ac_info_not_saved_is_reported() {
    if is_root() {
        eprintln!("skipped: running as root");
        return;
    }
    let mut e = Env::new();
    write_exports(
        &mut e,
        403,
        serde_json::json!({"rc5": {"memory": 7, "at": STALE}}),
    );
    let base = e.rc5("rc5");
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    let dir = e.repo.join("tracks").join(id(401));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    e.start(&plan.token, false).unwrap();
    let s = e.wait();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert!(wav_path(&base, 7).is_file(), "the file is exported");
    let m = s.info_error.expect("the problem is reported");
    assert!(m.starts_with("The export info wasn't saved: "), "{m}");
    assert!(exports_of(&e, 401).rc5.is_none());
    // The other holder was still cleared.
    assert!(exports_of(&e, 403).rc5.is_none());
}

#[test]
fn ac_info_older_builds_keep_the_info() {
    use calliope_gui::track_meta::{apply_edits, parse, to_json_pretty, TrackEdits};
    let mut e = Env::new();
    write_exports(
        &mut e,
        401,
        serde_json::json!({"rc5": {"memory": 7, "at": STALE}, "future": [1, 2]}),
    );
    let bytes = std::fs::read(track_json(&e, 401)).unwrap();
    let mut m = parse(&bytes, &id(401)).unwrap();
    let edits = TrackEdits {
        band: m.band.clone(),
        album: m.album.clone(),
        title: "Renamed".into(),
        composers: m.composers.clone(),
        year: m.year,
        source_url: None,
        copyright: None,
    };
    apply_edits(&mut m, edits).unwrap();
    let back: serde_json::Value = serde_json::from_str(&to_json_pretty(&m)).unwrap();
    let orig: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(back["exports"], orig["exports"]);
    assert_eq!(back["title"], "Renamed");
}

// ---- QA additions: the cleared holder, failures with a holder, start folders, MP3 info error ----

#[test]
fn ac_info_cleared_holder_keeps_revision_fields_and_survives_a_stale_save() {
    let mut e = Env::new();
    write_exports(
        &mut e,
        401,
        serde_json::json!({
            "rc5": {"memory": 7, "at": STALE},
            "mp3": {"path": "/music/a.mp3", "at": STALE}
        }),
    );
    let repo = Repository::new(&e.repo);
    let a = repo.load_record(&id(401)).unwrap();
    let base = e.rc5("rc5");
    e.export(403, rc5("7"), &base);
    let now = repo.load_record(&id(401)).unwrap();
    assert!(now.exports.rc5.is_none());
    assert_eq!(now.exports.mp3, a.exports.mp3);
    assert_eq!(
        now.revision, a.revision,
        "no conflict for an edit open on A"
    );
    let j: serde_json::Value =
        serde_json::from_slice(&std::fs::read(track_json(&e, 401)).unwrap()).unwrap();
    assert_eq!(j["schema_version"], 2);
    assert_eq!(j["modified"], "2026-10-23T10:00:00Z");
    // A save from the stale draft goes through and A stays cleared.
    let edits = calliope_gui::track_meta::TrackEdits {
        band: a.band.clone(),
        album: a.album.clone(),
        title: "Edited".into(),
        composers: a.composers.clone(),
        year: a.year,
        source_url: None,
        copyright: None,
    };
    let saved = repo
        .save_track(
            SaveTrackRequest {
                id: id(401),
                revision: a.revision.clone(),
                edits,
                tablatures: vec![],
                position: None,
                album_position: None,
                group: vec![],
            },
            &|_| None,
        )
        .unwrap();
    assert_eq!(saved.track.title, "Edited");
    assert!(saved.track.exports.rc5.is_none());
    assert_eq!(saved.track.exports.mp3, a.exports.mp3);
}

#[test]
fn ac_info_cancel_and_failure_leave_the_other_holder_alone() {
    let hold = serde_json::json!({"rc5": {"memory": 9, "at": STALE}});
    let mut e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    write_exports(&mut e, 403, hold.clone());
    let base = e.rc5("rc5");
    e.answer(&rc5("9"), &base);
    let plan = e.prepare(401, rc5("9")).unwrap().unwrap();
    let snap = e.start(&plan.token, false).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    e.export.cancel(&snap.job);
    assert_eq!(e.wait().phase, ExportPhase::Cancelled);
    e.repo_unchanged();
    assert_eq!(exports_of(&e, 403).rc5.unwrap().memory, 9);
    // Declined overwrite.
    let mut e3 = Env::new();
    write_exports(&mut e3, 403, hold);
    let b3 = e3.rc5("rc5");
    std::fs::create_dir_all(wav_path(&b3, 9).parent().unwrap()).unwrap();
    std::fs::write(wav_path(&b3, 9), b"old").unwrap();
    e3.answer(&rc5("9"), &b3);
    assert!(e3.prepare(401, rc5("9")).unwrap().unwrap().exists);
    e3.repo_unchanged();
}

#[test]
fn ac_info_ogg_dialog_start_and_fallback_to_the_remembered_folder() {
    let e = Env::new();
    let d = e.folder("oggs");
    let other = e.folder("other");
    e.export(401, TargetReq::Ogg, &d);
    e.export(403, TargetReq::Mp3, &other); // remembered export folder: other
    let start_of = |n: u32, t: TargetReq, answer: &Path| {
        e.answer(&t, answer);
        e.prepare(n, t).unwrap().unwrap();
        e.picker.starts().last().unwrap().1.clone()
    };
    assert_eq!(start_of(401, TargetReq::Ogg, &other), Some(d.clone()));
    // The MP3 kind of 401 has no entry: not the OGG folder.
    assert_eq!(start_of(401, TargetReq::Mp3, &other), Some(other.clone()));
    // The recorded folder is gone but the remembered one exists.
    std::fs::remove_dir_all(&d).unwrap();
    assert_eq!(start_of(401, TargetReq::Ogg, &other), Some(other.clone()));
}

#[test]
fn ac_info_mp3_not_saved_is_reported_and_the_file_is_written() {
    if is_root() {
        eprintln!("skipped: running as root");
        return;
    }
    let e = Env::new();
    let d = e.folder("music");
    e.answer(&TargetReq::Mp3, &d);
    let plan = e.prepare(401, TargetReq::Mp3).unwrap().unwrap();
    let dir = e.repo.join("tracks").join(id(401));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    e.start(&plan.token, false).unwrap();
    let s = e.wait();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert!(d.join(format!("{BAND} - Stem Mix.mp3")).is_file());
    assert!(s
        .info_error
        .unwrap()
        .starts_with("The export info wasn't saved: "));
    assert!(exports_of(&e, 401).mp3.is_none());
    e.repo_unchanged_except_exports();
}

// ==== gui-first-beat: the export leaves out the audio before the first beat ====

const NOISY_FRAMES: usize = 229320; // 5.2 s at 44.1 kHz: 1.2 s of faint noise, then 440 Hz

/// Adds the noisy-intro track (id 411, a plain backing) with the given `player.json` and re-takes
/// the "before" snapshot.
fn add_noisy(e: &mut Env, player: serde_json::Value) {
    let n = 411;
    let dir = e.repo.join("tracks").join(id(n));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/first-beat/noisy-intro.flac"),
        dir.join("audio.flac"),
    )
    .unwrap();
    let t = serde_json::json!({
        "schema_version": 2, "id": id(n), "type": "backing", "band": BAND, "album": "First Beat",
        "title": "Noisy Intro", "composers": [], "year": null, "source_url": null, "copyright": null,
        "audio": "audio.flac", "original": null, "stems": [], "stem_model": null,
        "tablatures": [], "imported": "2026-10-07T10:00:00Z", "modified": "2026-10-07T10:00:00Z"
    });
    std::fs::write(dir.join("track.json"), t.to_string()).unwrap();
    std::fs::write(dir.join("player.json"), player.to_string()).unwrap();
    e.before = tree(&e.repo);
}

fn first_beat_tempo(start_ms: f64, found: Option<f64>, bpm: f64) -> serde_json::Value {
    let mut g = serde_json::json!({"start_ms": start_ms, "bpm": bpm});
    if let Some(f) = found {
        g["found_ms"] = f.into();
    }
    serde_json::json!({"schema_version": 7, "tempo": {"beats_per_bar": 4, "segments": [g]}})
}

fn noisy_original(e: &Env) -> (Vec<f32>, Vec<f32>) {
    let (l, r) = decode(&e.repo.join("tracks").join(id(411)).join("audio.flac"));
    assert_eq!(l.len(), NOISY_FRAMES);
    (l, r)
}

/// Checks `wl`/`wr` = 4 beats of silence, then 4 beats of count-in with the six ticks at
/// {0,1,2,2.5,3,3.5} beats, then the original from frame `first` on, bit for bit; the length is
/// exactly 8 beats + the rest.
fn assert_lead_then_audio(
    wl: &[f32],
    wr: &[f32],
    orig: &(Vec<f32>, Vec<f32>),
    first: usize,
    beat: usize,
) {
    let lead = 8 * beat;
    assert_eq!(wl.len(), lead + NOISY_FRAMES - first, "length");
    assert_eq!(wr.len(), wl.len());
    let ticks = ticks_for(4 * beat, beat);
    let in_tick = |k: usize| ticks.iter().any(|&t| k >= t && k < t + 1400);
    for (k, v) in wl[..lead].iter().enumerate() {
        if !in_tick(k) {
            assert_eq!(*v, 0.0, "lead frame {k} should be silent");
        }
    }
    for &t in &ticks {
        assert!(goertzel(&wl[t..t + 1300], 1500.0) > 0.05, "no tick at {t}");
    }
    // half a beat after the last tick is silent; the first beat comes right after it
    assert!(wl[ticks[5] + 1400..lead].iter().all(|&v| v == 0.0));
    // from the first beat on: the original, every frame, nothing of the noise before it
    for k in 0..NOISY_FRAMES - first {
        assert_eq!(wl[lead + k], orig.0[first + k], "left frame {k}");
        assert_eq!(wr[lead + k], orig.1[first + k], "right frame {k}");
    }
}

#[test]
fn ac_first_beat_rc5_is_the_lead_then_the_audio_from_the_first_beat() {
    let mut e = Env::new();
    add_noisy(&mut e, first_beat_tempo(1200.0, Some(1200.0), 120.0));
    let base = e.rc5("rc5");
    let (_, s) = e.export(411, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (rate, wl, wr) = read_wav(&wav_path(&base, 7));
    assert_eq!(rate, 44100);
    assert_lead_then_audio(&wl, &wr, &noisy_original(&e), 52920, 22050);
    // the faint noise (0.005) of the first 1.2 s is nowhere after the lead: the tone starts at once
    assert!(wl[176400..176400 + 2000].iter().any(|v| v.abs() > 0.1));
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_first_beat_mp3_and_ogg_have_the_same_length() {
    let mut e = Env::new();
    add_noisy(&mut e, first_beat_tempo(1200.0, Some(1200.0), 120.0));
    let want = (176400 + NOISY_FRAMES - 52920) as f64 / 44100.0;
    for (target, ext) in [(TargetReq::Mp3, "mp3"), (TargetReq::Ogg, "ogg")] {
        let out = e.folder(ext);
        let (_, s) = e.export(411, target, &out);
        assert_eq!(s.phase, ExportPhase::Done, "{ext}: {s:?}");
        let f = std::fs::read_dir(&out)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let (l, _) = decode(&f);
        assert_seconds(l.len(), want, 0.06);
        // the lead is quiet before the tone: nothing of the 1.2 s noise-then-tone intro
        let tone = |a: usize| goertzel(&l[a..a + 4000], 440.0);
        assert!(
            tone(176400 + 8000) > 20.0 * tone(176400 - 20000).max(1e-6),
            "{ext}"
        );
    }
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_first_beat_fractional_position_and_odd_tempo_are_sample_exact() {
    let mut e = Env::new();
    add_noisy(&mut e, first_beat_tempo(1234.6, Some(1200.0), 117.3));
    let base = e.rc5("rc5");
    let (_, s) = e.export(411, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, wl, wr) = read_wav(&wav_path(&base, 7));
    let beat = (44100.0f64 * 60.0 / 117.3).round() as usize;
    let first = (1234.6f64 * 44.1).round() as usize; // 54444.9 -> 54445 (nearest frame)
    assert_lead_then_audio(&wl, &wr, &noisy_original(&e), first, beat);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_first_beat_at_zero_keeps_the_whole_track() {
    let mut e = Env::new();
    add_noisy(&mut e, first_beat_tempo(0.0, Some(0.0), 120.0));
    let base = e.rc5("rc5");
    let (_, s) = e.export(411, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, wl, wr) = read_wav(&wav_path(&base, 7));
    assert_lead_then_audio(&wl, &wr, &noisy_original(&e), 0, 22050);
}

#[test]
fn ac_first_beat_with_several_sections_uses_the_first_sections_tempo_and_start_only() {
    let mut e = Env::new();
    let mut t = first_beat_tempo(1200.0, Some(1000.0), 120.0);
    t["tempo"]["segments"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"start_ms": 3000.0, "bpm": 90.0}));
    add_noisy(&mut e, t);
    let base = e.rc5("rc5");
    let (_, s) = e.export(411, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, wl, wr) = read_wav(&wav_path(&base, 7));
    assert_lead_then_audio(&wl, &wr, &noisy_original(&e), 52920, 22050);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_first_beat_track_saved_before_the_feature_exports_everything() {
    // schema 6, a first beat at 1.2 s that was never "found": the full original after the lead,
    // the ticks where they were (first + k beats) after the silence.
    let mut e = Env::new();
    let mut t = first_beat_tempo(1200.0, None, 120.0);
    t["schema_version"] = 6.into();
    add_noisy(&mut e, t);
    let base = e.rc5("rc5");
    let (_, s) = e.export(411, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, wl, _) = read_wav(&wav_path(&base, 7));
    let (ol, _) = noisy_original(&e);
    assert_eq!(wl.len(), 176400 + NOISY_FRAMES);
    for &t in &ticks_for(88200 + 52920, 22050) {
        let o = tick_onset(&wl, &ol, 176400, t.saturating_sub(200), t + 400)
            .unwrap_or_else(|| panic!("no tick near {t}"));
        assert!(o >= t && o <= t + 3, "tick at {t} starts at {o}");
    }
    assert_eq!(&wl[176400 + 100000..], &ol[100000..], "untouched audio");
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_first_beat_newer_schema_file_is_refused_not_trimmed_nor_written() {
    // A player.json from a newer version is read-only and its tempo is not used: the export is
    // refused like a track without a tempo (as before the feature) and nothing is written.
    let mut e = Env::new();
    let mut t = first_beat_tempo(1200.0, Some(1200.0), 120.0);
    t["schema_version"] = 8.into();
    add_noisy(&mut e, t);
    let base = e.rc5("rc5");
    e.answer(&rc5("7"), &base);
    let err = e.prepare(411, rc5("7")).unwrap_err();
    assert!(err.contains("tempo"), "{err}");
    assert!(!wav_path(&base, 7).exists());
    e.repo_unchanged();
}

// ---- quicker RC-5 exports (specs/gui-export-rc5-quick.md) ----

fn rc5_starts(e: &Env) -> Vec<Option<PathBuf>> {
    use calliope_gui::picker::DialogKind;
    e.picker
        .starts()
        .into_iter()
        .filter(|(k, _)| *k == DialogKind::ExportRc5)
        .map(|(_, d)| d)
        .collect()
}

#[test]
fn ac_quick_first_export_asks_at_the_remembered_folder() {
    let e = Env::new();
    let last = e.rc5("last");
    e.settings().set_rc5_dir(Some(last.clone())).unwrap();
    let b = e.rc5("b");
    e.answer(&rc5("5"), &b);
    let plan = e.prepare_reuse(401, "5", None).unwrap().unwrap();
    assert_eq!(rc5_starts(&e), [Some(last)]);
    assert_eq!(plan.base, b.to_string_lossy());
    e.repo_unchanged();
}

#[test]
fn ac_quick_next_export_skips_the_dialog() {
    let e = Env::new();
    let b = e.rc5("b");
    let (plan, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(e.export.rc5_quick(), Some(b.clone()));
    let dir_before = e.settings().get().rc5_dir;
    let starts = e.picker.starts().len();

    let plan2 = e
        .prepare_reuse(403, "2", Some(Path::new(&plan.base)))
        .unwrap()
        .unwrap();
    assert_eq!(e.picker.starts().len(), starts, "no dialog");
    assert_eq!(std::fs::read_to_string(&e.answers).unwrap(), "");
    assert_eq!(PathBuf::from(&plan2.path), wav_path(&b, 2));
    assert!(!plan2.exists);
    e.start(&plan2.token, false).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    assert!(wav_path(&b, 2).is_file());
    assert_eq!(e.picker.starts().len(), starts);
    // Only the remembered memory is saved; the folder is as the first export left it.
    assert_eq!(e.settings().get().rc5_dir, dir_before);
    assert_eq!(dir_before, Some(b));
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_quick_overwrite_still_asks_and_no_writes_nothing() {
    let e = Env::new();
    let b = e.rc5("b");
    let (_, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done);
    let drive = tree(&b);
    let repo_now = tree(&e.repo);
    let starts = e.picker.starts().len();

    let plan = e.prepare_reuse(403, "1", Some(&b)).unwrap().unwrap();
    assert_eq!(e.picker.starts().len(), starts, "no dialog");
    assert!(plan.exists, "the confirmation is still asked");
    assert_eq!(PathBuf::from(&plan.path), wav_path(&b, 1));
    // "No": the plan is never started.
    assert!(tree(&b) == drive, "the drive is byte-identical");
    assert!(tree(&e.repo) == repo_now, "the repository is untouched");
}

#[test]
fn ac_quick_rc5_gone_opens_the_dialog() {
    let e = Env::new();
    let b = e.rc5("b");
    let (plan, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done);
    assert_eq!(e.settings().get().rc5_dir, Some(b.clone()));

    // ROLAND removed: the dialog opens at the remembered folder; CANCEL gives no plan.
    std::fs::remove_dir_all(b.join("ROLAND")).unwrap();
    std::fs::write(&e.answers, "export-rc5 CANCEL\n").unwrap();
    let r = e.prepare_reuse(403, "2", Some(Path::new(&plan.base)));
    assert!(matches!(r, Ok(None)), "{r:?}");
    assert_eq!(rc5_starts(&e).len(), 2);
    assert_eq!(rc5_starts(&e)[1], Some(b.clone()));

    // The folder removed: the dialog opens again (rc5_dir is gone, so it falls back).
    std::fs::remove_dir_all(&b).unwrap();
    std::fs::write(&e.answers, "export-rc5 CANCEL\n").unwrap();
    let r = e.prepare_reuse(403, "2", Some(Path::new(&plan.base)));
    assert!(matches!(r, Ok(None)), "{r:?}");
    assert_eq!(rc5_starts(&e).len(), 3);
    assert_eq!(std::fs::read_to_string(&e.answers).unwrap(), "");
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_quick_change_folder_is_used() {
    let e = Env::new();
    let b = e.rc5("b");
    let c = e.rc5("c");
    let (_, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done);

    std::fs::write(&e.answers, format!("export-rc5 {}\n", c.display())).unwrap();
    let r = do_choose_rc5_folder(&e.st, &e.settings(), &e.export, Some(e.home.clone())).unwrap();
    assert_eq!(r, Some(c.to_string_lossy().into_owned()));
    assert_eq!(
        rc5_starts(&e).last().unwrap(),
        &Some(b.clone()),
        "starts in the quick folder"
    );
    assert_eq!(e.export.rc5_quick(), Some(c.clone()));
    assert_eq!(e.settings().get().rc5_dir, Some(c.clone()));

    let starts = e.picker.starts().len();
    let plan = e.prepare_reuse(403, "4", Some(&c)).unwrap().unwrap();
    assert_eq!(e.picker.starts().len(), starts, "no dialog");
    e.start(&plan.token, plan.exists).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    assert!(wav_path(&c, 4).is_file());
    assert!(!wav_path(&b, 4).exists());
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_quick_failed_or_cancelled_sets_nothing() {
    let e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let b = e.rc5("b");
    assert_eq!(e.export.rc5_quick(), None);

    // Cancelled while writing.
    e.answer(&rc5("7"), &b);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    let snap = e.start(&plan.token, false).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(e.export.cancel(&snap.job).is_some());
    assert_eq!(e.wait().phase, ExportPhase::Cancelled);
    assert_eq!(e.export.rc5_quick(), None);

    // ROLAND removed between the plan and the start: it does not start, or it fails.
    e.answer(&rc5("7"), &b);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    std::fs::remove_dir_all(b.join("ROLAND")).unwrap();
    if e.start(&plan.token, false).is_ok() {
        assert_eq!(e.wait().phase, ExportPhase::Failed);
    }
    assert_eq!(e.export.rc5_quick(), None);
    assert!(!b.join("ROLAND/WAVE").exists());
    e.repo_unchanged();
}

#[test]
fn ac_quick_mp3_always_asks() {
    use calliope_gui::picker::DialogKind;
    let e = Env::new();
    let out = e.folder("out");
    for n in [401, 403] {
        let (_, s) = e.export(n, TargetReq::Mp3, &out);
        assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    }
    let kinds: Vec<_> = e.picker.starts().into_iter().map(|(k, _)| k).collect();
    assert_eq!(kinds, [DialogKind::ExportAudio, DialogKind::ExportAudio]);
    assert_eq!(e.export.rc5_quick(), None);
    e.repo_unchanged_except_exports();
}

// ---- QA additions: edges of the quick RC-5 folder ----

/// The webview can send any `reuse`: unless Rust holds exactly that folder, a dialog opens and
/// nothing is ever written to the folder the webview named.
#[test]
fn ac_quick_reuse_not_held_by_rust_opens_the_dialog_and_writes_nothing() {
    let e = Env::new();
    let x = e.rc5("x");
    let drive = tree(&x);
    // Rust holds nothing yet.
    std::fs::write(&e.answers, "export-rc5 CANCEL\n").unwrap();
    let r = e.prepare_reuse(401, "1", Some(&x));
    assert!(matches!(r, Ok(None)), "{r:?}");
    assert_eq!(rc5_starts(&e).len(), 1);

    // Rust holds B; the webview names X, or B with a trailing slash.
    let b = e.rc5("b");
    let (_, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done);
    let n = rc5_starts(&e).len();
    for (i, other) in [
        x.to_string_lossy().into_owned(),
        format!("{}/", b.display()),
    ]
    .iter()
    .enumerate()
    {
        std::fs::write(&e.answers, "export-rc5 CANCEL\n").unwrap();
        let r = do_prepare_export(
            &e.st,
            &e.settings(),
            &e.export,
            &FileTempoStore,
            Some(e.home.clone()),
            &id(403),
            TargetReq::Rc5 {
                memory: "2".into(),
                reuse: Some(other.clone()),
            },
        );
        assert!(matches!(r, Ok(None)), "{other}: {r:?}");
        assert_eq!(rc5_starts(&e).len(), n + i + 1, "{other}: a dialog opened");
    }
    assert!(tree(&x) == drive, "the named folder was never written");
    assert!(!wav_path(&b, 2).exists());
}

/// A quick folder that is a symlink later pointed into the repository is refused (not written).
#[test]
fn ac_quick_symlink_retargeted_into_the_repository_is_refused() {
    let e = Env::new();
    let real = e.rc5("real");
    let link = e.home.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let (_, s) = e.export(401, rc5("1"), &link);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(e.export.rc5_quick(), Some(link.clone()));

    // Same path, now inside the repository.
    let inside = e.repo.join("drive");
    std::fs::create_dir_all(inside.join("ROLAND")).unwrap();
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&inside, &link).unwrap();
    let before_repo = tree(&e.repo);
    let starts = e.picker.starts().len();
    let r = e.prepare_reuse(403, "2", Some(&link));
    assert!(r.is_err(), "{r:?}");
    assert_eq!(e.picker.starts().len(), starts, "skipped, then refused");
    assert!(
        tree(&e.repo) == before_repo,
        "nothing written in the repository"
    );
}

/// The skip needs the folder to be still there at the click: a ROLAND *file* or a missing folder
/// opens the dialog; and a folder removed between the prepare and the start fails the job without
/// touching the quick folder, so the next click asks.
#[test]
fn ac_quick_roland_file_and_removal_between_prepare_and_start() {
    let e = Env::new();
    let b = e.rc5("b");
    let (_, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done);

    // Prepared by the skip, then the drive disappears.
    let plan = e.prepare_reuse(403, "2", Some(&b)).unwrap().unwrap();
    std::fs::remove_dir_all(&b).unwrap();
    if e.start(&plan.token, plan.exists).is_ok() {
        assert_eq!(e.wait().phase, ExportPhase::Failed);
    }
    assert!(!b.exists(), "nothing recreated on the unplugged drive");

    // A drive with a ROLAND file instead of a folder.
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(b.join("ROLAND"), "x").unwrap();
    std::fs::write(&e.answers, "export-rc5 CANCEL\n").unwrap();
    let n = rc5_starts(&e).len();
    let r = e.prepare_reuse(403, "2", Some(&b));
    assert!(matches!(r, Ok(None)), "{r:?}");
    assert_eq!(rc5_starts(&e).len(), n + 1);
    assert!(b.join("ROLAND").is_file());
}

/// A busy export refuses a reuse prepare and "Change..." alike, and changes nothing.
#[test]
fn ac_quick_busy_refuses_prepare_and_change() {
    let e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let b = e.rc5("b");
    let c = e.rc5("c");
    e.answer(&rc5("7"), &b);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    let snap = e.start(&plan.token, false).unwrap();
    let starts = e.picker.starts().len();
    std::fs::write(&e.answers, format!("export-rc5 {}\n", c.display())).unwrap();

    let r = e.prepare_reuse(403, "8", Some(&b));
    assert!(r.is_err(), "{r:?}");
    let r = do_choose_rc5_folder(&e.st, &e.settings(), &e.export, Some(e.home.clone()));
    assert!(r.is_err(), "{r:?}");
    assert_eq!(e.picker.starts().len(), starts, "no dialog while busy");
    assert_eq!(e.export.rc5_quick(), None);
    assert!(e.export.cancel(&snap.job).is_some());
    assert_eq!(e.wait().phase, ExportPhase::Cancelled);
    assert_eq!(e.settings().get().rc5_dir, Some(b));
    assert_eq!(e.export.rc5_quick(), None);
}

/// "Change..." cancelled or refused (no ROLAND, ROLAND a file, inside the repository) keeps the
/// previous folder, in memory and in the settings, and writes nothing.
#[test]
fn ac_quick_change_cancelled_or_refused_keeps_the_folder() {
    let e = Env::new();
    let b = e.rc5("b");
    let (_, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done);
    let drive = tree(&b);

    let plain = e.folder("plain");
    let rfile = e.folder("rfile");
    std::fs::write(rfile.join("ROLAND"), "x").unwrap();
    let inside = e.repo.join("drive");
    std::fs::create_dir_all(inside.join("ROLAND")).unwrap();
    let repo_now = tree(&e.repo);
    let gone = e.home.join("gone");

    std::fs::write(&e.answers, "export-rc5 CANCEL\n").unwrap();
    let r = do_choose_rc5_folder(&e.st, &e.settings(), &e.export, Some(e.home.clone()));
    assert!(matches!(r, Ok(None)), "{r:?}");
    for bad in [&plain, &rfile, &inside, &gone] {
        std::fs::write(&e.answers, format!("export-rc5 {}\n", bad.display())).unwrap();
        let r = do_choose_rc5_folder(&e.st, &e.settings(), &e.export, Some(e.home.clone()));
        assert!(r.is_err(), "{}: {r:?}", bad.display());
        assert_eq!(e.export.rc5_quick(), Some(b.clone()), "{}", bad.display());
        assert_eq!(
            e.settings().get().rc5_dir,
            Some(b.clone()),
            "{}",
            bad.display()
        );
    }
    assert!(tree(&b) == drive);
    assert!(tree(&e.repo) == repo_now);
    // Every dialog started in the quick folder.
    assert!(rc5_starts(&e)[1..]
        .iter()
        .all(|s| s.as_deref() == Some(b.as_path())));
    // And B still skips.
    let n = e.picker.starts().len();
    assert!(e.prepare_reuse(403, "2", Some(&b)).unwrap().is_some());
    assert_eq!(e.picker.starts().len(), n);
}

/// An MP3 export between two RC-5 exports changes neither the quick folder nor the RC-5 folder
/// setting, and the second RC-5 export still skips; MP3 itself asks every time.
#[test]
fn ac_quick_mp3_between_rc5_exports_keeps_the_skip() {
    let e = Env::new();
    let b = e.rc5("b");
    let out = e.folder("out");
    let (_, s) = e.export(401, rc5("1"), &b);
    assert_eq!(s.phase, ExportPhase::Done);
    let (_, s) = e.export(403, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(e.export.rc5_quick(), Some(b.clone()));
    assert_eq!(e.settings().get().rc5_dir, Some(b.clone()));
    let n = e.picker.starts().len();
    let plan = e.prepare_reuse(403, "2", Some(&b)).unwrap().unwrap();
    assert_eq!(e.picker.starts().len(), n, "no dialog for the RC-5");
    e.start(&plan.token, plan.exists).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    assert!(wav_path(&b, 2).is_file());
    // MP3 again still asks.
    let (_, s) = e.export(401, TargetReq::Mp3, &out);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(e.picker.starts().len(), n + 1);
}

// ==== gui-export-slow-count-in: the lead silence and the slow count-in ====

/// RC-5 export of track `n` with the switch `slow`; returns the WAV channels.
fn slow_wav(e: &Env, n: u32, slow: bool) -> (Vec<f32>, Vec<f32>) {
    e.slow(n, slow);
    let base = e.rc5(&format!("rc5-{n}-{slow}"));
    let (_, s) = e.export(n, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{n} {s:?}");
    let (_, l, r) = read_wav(&wav_path(&base, 7));
    (l, r)
}

fn original_401(e: &Env) -> (Vec<f32>, Vec<f32>) {
    decode(
        &e.repo
            .join("tracks")
            .join(id(401))
            .join("backings/backing.flac"),
    )
}

/// Silence up to `silence`, ticks at `silence + offsets`, silence between them, the original after `lead`.
fn check_401(e: &Env, slow: bool) {
    let (wl, wr) = slow_wav(e, 401, slow);
    let (ol, or) = original_401(e);
    let f = if slow { 2 } else { 1 };
    let silence = 88200 * f;
    let lead = 2 * silence;
    assert_eq!(wl.len(), lead + ol.len());
    assert!(wl[..silence].iter().all(|&v| v == 0.0), "silence");
    let ticks: Vec<usize> = [0, 22050, 44100, 55125, 66150, 77175]
        .iter()
        .map(|o| silence + o * f)
        .collect();
    for &t in &ticks {
        let o = tick_onset(&wl, &ol, lead, t.saturating_sub(200), t + 400)
            .unwrap_or_else(|| panic!("no tick near {t}"));
        assert!(o + 3 >= t && o <= t + 3, "tick at {t} starts at {o}");
    }
    let in_tick = |k: usize| ticks.iter().any(|&t| k + 3 >= t && k < t + 1400);
    for (k, v) in wl[..lead].iter().enumerate() {
        if !in_tick(k) {
            assert_eq!(*v, 0.0, "frame {k} should be silent");
        }
    }
    for k in 0..ol.len() {
        assert_eq!(wl[lead + k], ol[k], "left {k}");
        assert_eq!(wr[lead + k], or[k], "right {k}");
    }
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_slow_off_120_bpm_silence_ticks_first_beat() {
    check_401(&Env::new(), false);
}

#[test]
fn ac_slow_on_120_bpm_silence_ticks_first_beat() {
    check_401(&Env::new(), true);
}

#[test]
fn ac_slow_audio_from_the_first_beat_is_unchanged() {
    for slow in [false, true] {
        let mut e = Env::new();
        add_noisy(&mut e, first_beat_tempo(1200.0, Some(1200.0), 120.0));
        // (track, first frame of the first section, frames dropped, source file)
        let cases = [
            (401u32, 0usize, 0usize, "backings/backing.flac"),
            (406, 22050, 0, "backings/backing.flac"),
            (411, 52920, 52920, "audio.flac"),
        ];
        for (n, first, skip, file) in cases {
            let (wl, wr) = slow_wav(&e, n, slow);
            let (ol, or) = decode(&e.repo.join("tracks").join(id(n)).join(file));
            let lead = if slow { 352800 } else { 176400 };
            let first_beat = lead + first - skip;
            assert_eq!(wl.len(), lead + ol.len() - skip, "{n} slow={slow}");
            for k in 0..ol.len() - first {
                assert_eq!(
                    wl[first_beat + k],
                    ol[first + k],
                    "{n} slow={slow} left {k}"
                );
                assert_eq!(
                    wr[first_beat + k],
                    or[first + k],
                    "{n} slow={slow} right {k}"
                );
            }
        }
    }
}

#[test]
fn ac_slow_first_beat_set_still_drops_the_audio_before_it() {
    let mut e = Env::new();
    add_noisy(&mut e, first_beat_tempo(1200.0, Some(1200.0), 120.0));
    let (wl, _) = slow_wav(&e, 411, true);
    assert_eq!(wl.len(), 16 * 22050 + NOISY_FRAMES - 52920);
    // the noise (0.005) of the first 1.2 s is nowhere: the tone starts at the first beat
    assert!(wl[352800..352800 + 2000].iter().any(|v| v.abs() > 0.1));
    // and the original's own 1.2 s of noise precedes nothing: the file ends with the tone

    e.repo_unchanged_except_exports();
}

#[test]
fn ac_slow_per_track_survives_a_restart() {
    let e = Env::new();
    let repo = Repository::new(&e.repo);
    let rev = repo.load_record(&id(401)).unwrap().revision;
    assert!(e.slow(401, true).count_in.unwrap().slow);
    assert!(!e.slow(406, false).count_in.unwrap().slow);
    let st = RepoState::new(e.repo.clone(), Box::new(e.picker.clone()));
    let info = |n: u32| {
        do_export_info(&st, &e.settings(), &FileTempoStore, &id(n))
            .unwrap()
            .count_in
            .unwrap()
            .slow
    };
    assert!(info(401));
    assert!(!info(406));
    assert!(!info(407));
    let j = |n: u32| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(track_json(&e, n)).unwrap()).unwrap()
    };
    assert_eq!(j(401)["exports"]["slow_count_in"], serde_json::json!(true));
    assert!(j(406).get("exports").is_none());
    e.repo_unchanged_except_exports();
    assert_eq!(repo.load_record(&id(401)).unwrap().revision, rev);
}

#[test]
fn ac_slow_mp3_and_ogg_have_the_same_count_in_and_silence() {
    let e = Env::new();
    e.slow(401, true);
    let (ol, _) = original_401(&e);
    for (target, ext) in [(TargetReq::Mp3, "mp3"), (TargetReq::Ogg, "ogg")] {
        let out = e.folder(ext);
        let (_, s) = e.export(401, target, &out);
        assert_eq!(s.phase, ExportPhase::Done, "{ext}: {s:?}");
        let f = std::fs::read_dir(&out)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let (l, _) = decode(&f);
        assert_seconds(l.len(), 8.0 + ol.len() as f64 / 44100.0, 0.06);
        let peak = l[..4 * 44100 - 2000]
            .iter()
            .fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 0.01, "{ext}: the silence has a peak of {peak}");
        for t in [4.0, 5.0, 6.0, 6.5, 7.0, 7.5] {
            let a = (t * 44100.0) as usize + 50;
            assert!(
                goertzel(&l[a..a + 1300], 1500.0) > 0.02,
                "{ext}: no tick at {t} s"
            );
        }
        let a = 8 * 44100 + 8000;
        let g = goertzel(&l[a..a + 4000], 440.0);
        let want = goertzel(&ol[8000..12000], 440.0);
        assert!(
            want > 0.0 && g > 0.5 * want,
            "{ext}: no tone after 8 s ({g}, original {want})"
        );
    }
}

#[test]
fn ac_slow_info_texts_values() {
    let mut e = Env::new();
    write_tempo(&mut e, 401, tempo(4, 0, 180.0));
    let c = e.info(401).count_in.unwrap();
    assert!(!c.slow);
    assert!((c.lead_ms - 1333.3).abs() < 0.1 && (c.silence_ms - 1333.3).abs() < 0.1);
    let c = e.slow(401, true).count_in.unwrap();
    assert!(c.slow);
    assert_eq!(c.count_in_bpm, 90.0);
    assert!((c.lead_ms - 2666.7).abs() < 0.1 && (c.silence_ms - 2666.7).abs() < 0.1);
}

#[test]
fn ac_slow_toggle_writes_only_the_key_and_survives_a_library_save() {
    let e = Env::new();
    let repo = Repository::new(&e.repo);
    let rec = repo.load_record(&id(401)).unwrap();
    let rev = rec.revision.clone();
    e.slow(401, true);
    // only track.json of 401 differs, and only in `exports`
    e.repo_unchanged_except_exports();
    let now = tree(&e.repo);
    for (k, v) in &now {
        if !k.ends_with(&format!("{}/track.json", id(401))) {
            assert!(v == &e.before[k], "{k} changed");
        }
    }
    let edits = calliope_gui::track_meta::TrackEdits {
        band: rec.band.clone(),
        album: rec.album.clone(),
        title: rec.title.clone(),
        composers: rec.composers.clone(),
        year: Some(2024),
        source_url: None,
        copyright: None,
    };
    repo.save_track(
        SaveTrackRequest {
            id: id(401),
            revision: rev,
            edits,
            tablatures: vec![],
            position: None,
            album_position: None,
            group: vec![],
        },
        &|_| None,
    )
    .unwrap();
    assert!(repo.load_record(&id(401)).unwrap().slow_count_in);
    assert!(e.info(401).count_in.unwrap().slow);
}

// ==== QA: slow count-in edge cases (tempos, 48 kHz, stale values, switch during an export) ====

/// Exports `n` (RC-5, switch `slow`) and checks the whole layout against the formula:
/// `silence` zeros, the ticks at `silence + round(beats * f * beat)`, zeros between, the
/// original bit for bit from the lead on. `bpm` is the track's tempo.
fn check_layout(e: &Env, n: u32, file: &str, bpm: f64, slow: bool) {
    let (wl, _) = slow_wav(e, n, slow);
    let (ol, _) = decode(&e.repo.join("tracks").join(id(n)).join(file));
    let beat = (44100.0 * 60.0 / bpm).round();
    let f = if slow { 2.0 } else { 1.0 };
    let silence = (4.0 * f * beat) as usize;
    let lead = 2 * silence;
    // The 48 kHz source is resampled, so its length may differ by a frame.
    assert!(wl.len().abs_diff(lead + ol.len()) <= 1, "{n} {bpm} {slow}");
    assert!(
        wl[..silence].iter().all(|&v| v == 0.0),
        "{n} {bpm}: silence"
    );
    let ticks: Vec<usize> = [0.0, 1.0, 2.0, 2.5, 3.0, 3.5]
        .iter()
        .map(|b| silence + (b * f * beat).round() as usize)
        .collect();
    let resampled = file == "backing.flac" && n == 405;
    if !resampled {
        for &t in &ticks {
            let o = tick_onset(&wl, &ol, lead, t.saturating_sub(100), t + 400)
                .unwrap_or_else(|| panic!("{bpm}: no tick near {t}"));
            assert!(
                o + 3 >= t && o <= t + 3,
                "{bpm} slow={slow}: tick {t} at {o}"
            );
        }
        for k in lead..wl.len().min(lead + ol.len()) {
            assert_eq!(wl[k], ol[k - lead], "{bpm} slow={slow}: sample {k}");
        }
    }
    // Silence between the silence and the first tick, and right before the first beat, holds.
    assert!(wl[silence..ticks[0]].is_empty() || wl[silence..ticks[0]].iter().all(|&v| v == 0.0));
    let last = *ticks.last().unwrap() + 1400;
    assert!(
        last < lead,
        "{bpm}: the last tick must end before the first beat"
    );
}

#[test]
fn ac_slow_edge_tempos_odd_beats_fast_and_slow() {
    // 117.3 and 143.7 BPM give odd beat lengths (rounded half ticks); 300 is very fast;
    // 40 is slow.
    for bpm in [117.3, 143.7, 300.0, 40.0] {
        for slow in [false, true] {
            let mut e = Env::new();
            write_tempo(&mut e, 401, tempo(4, 0, bpm));
            check_layout(&e, 401, "backings/backing.flac", bpm, slow);
        }
    }
    // The BPMs above include at least one odd beat length.
    assert!([117.3f64, 143.7]
        .iter()
        .any(|b| (44100.0 * 60.0 / b).round() as u64 % 2 == 1));
}

#[test]
fn ac_slow_48k_source_has_the_slow_silence_and_the_original_after_it() {
    let e = Env::new();
    let (wl, _) = slow_wav(&e, 405, true);
    // 100 BPM: beat 26460 frames; silence 8 beats (4.8 s), count-in 8 beats.
    let beat = 26460usize;
    let lead = 16 * beat;
    assert!(wl.len().abs_diff(lead + 176400) <= 1, "{}", wl.len());
    assert!(wl[..8 * beat].iter().all(|&v| v == 0.0));
    assert!(
        wl[8 * beat..8 * beat + 400].iter().any(|v| v.abs() > 0.01),
        "first tick"
    );
    let tone = &wl[lead + 20000..lead + 40000];
    assert!(goertzel(tone, 1000.0) > 5.0 * goertzel(tone, 440.0));
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_slow_stale_or_hand_edited_values_mean_normal() {
    for bad in [
        serde_json::json!("true"),
        serde_json::json!(1),
        serde_json::json!(null),
        serde_json::json!([true]),
        serde_json::json!(false),
    ] {
        let e = Env::new();
        let p = track_json(&e, 401);
        let mut j: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        j["exports"] = serde_json::json!({ "slow_count_in": bad.clone() });
        std::fs::write(&p, serde_json::to_vec(&j).unwrap()).unwrap();
        assert!(!e.info(401).count_in.unwrap().slow, "{bad}");
        let (wl, _) = slow_wav_keep(&e, 401);
        assert_eq!(
            wl.len(),
            176400 + original_401(&e).0.len(),
            "{bad}: normal length"
        );
    }
    // `exports` itself is junk: reads as normal, and switching on repairs it.
    for junk in [
        serde_json::json!("x"),
        serde_json::json!([1, 2]),
        serde_json::json!(7),
    ] {
        let e = Env::new();
        let p = track_json(&e, 401);
        let mut j: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        j["exports"] = junk.clone();
        std::fs::write(&p, serde_json::to_vec(&j).unwrap()).unwrap();
        assert!(!e.info(401).count_in.unwrap().slow, "{junk}");
        assert!(e.slow(401, true).count_in.unwrap().slow, "{junk}");
        assert!(e.info(401).count_in.unwrap().slow, "{junk}");
    }
}

/// Like `slow_wav` but leaves the stored switch alone.
fn slow_wav_keep(e: &Env, n: u32) -> (Vec<f32>, Vec<f32>) {
    let base = e.rc5(&format!("keep-{n}"));
    let (_, s) = e.export(n, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, l, r) = read_wav(&wav_path(&base, 7));
    (l, r)
}

#[test]
fn ac_slow_switch_during_a_running_export_only_affects_the_next_one() {
    let e = Env::new();
    let base = e.rc5("during");
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    e.start(&plan.token, plan.exists).unwrap();
    // The switch is flipped right after the start (the running job fixed its count-in).
    let info = e.slow(401, true);
    assert!(info.count_in.unwrap().slow);
    assert_eq!(e.wait().phase, ExportPhase::Done);
    let (_, l, _) = read_wav(&wav_path(&base, 7));
    assert_eq!(
        l.len(),
        176400 + original_401(&e).0.len(),
        "the running export stays normal"
    );
    // The finished export's record did not drop the switch.
    assert!(e.info(401).count_in.unwrap().slow);
    let j: serde_json::Value =
        serde_json::from_slice(&std::fs::read(track_json(&e, 401)).unwrap()).unwrap();
    assert_eq!(j["exports"]["slow_count_in"], serde_json::json!(true));
    assert!(j["exports"].get("rc5").is_some());
    // The next export is slow.
    let base2 = e.rc5("after");
    let (_, s) = e.export(401, rc5("8"), &base2);
    assert_eq!(s.phase, ExportPhase::Done);
    let (_, l, _) = read_wav(&wav_path(&base2, 8));
    assert_eq!(l.len(), 352800 + original_401(&e).0.len());
}

#[test]
fn ac_slow_overwrite_question_then_switch_exports_with_the_current_switch() {
    let e = Env::new();
    let base = e.rc5("ow");
    let (_, s) = e.export(401, rc5("7"), &base);
    assert_eq!(s.phase, ExportPhase::Done);
    e.answer(&rc5("7"), &base);
    let plan = e.prepare(401, rc5("7")).unwrap().unwrap();
    assert!(plan.exists, "the overwrite question is open");
    e.slow(401, true);
    e.start(&plan.token, true).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    let (_, l, _) = read_wav(&wav_path(&base, 7));
    assert_eq!(l.len(), 352800 + original_401(&e).0.len());
}

#[test]
fn ac_slow_toggle_does_not_conflict_with_an_open_library_edit() {
    let e = Env::new();
    let repo = Repository::new(&e.repo);
    let rec = repo.load_record(&id(401)).unwrap();
    // The Library opened the edit here; the switch is toggled twice meanwhile.
    e.slow(401, true);
    e.slow(401, false);
    e.slow(401, true);
    let edits = calliope_gui::track_meta::TrackEdits {
        band: rec.band.clone(),
        album: rec.album.clone(),
        title: "Renamed".into(),
        composers: rec.composers.clone(),
        year: rec.year,
        source_url: None,
        copyright: None,
    };
    repo.save_track(
        SaveTrackRequest {
            id: id(401),
            revision: rec.revision.clone(),
            edits,
            tablatures: vec![],
            position: None,
            album_position: None,
            group: vec![],
        },
        &|_| None,
    )
    .expect("no revision conflict after toggling the switch");
    assert!(repo.load_record(&id(401)).unwrap().slow_count_in);
}

// ==== gui-export-rc500: export to the BOSS RC-500 ====

#[test]
fn ac_rc500_memory_7_track_1() {
    let e = Env::new();
    let (a, b) = (e.rc5("drive-a"), e.rc5("drive-b"));
    let (_, s) = e.export(401, rc5("7"), &a);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (plan, s) = e.export(401, rc500("7", 1), &b);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(s.target, calliope_gui::export_rules::ExportKind::Rc500);
    assert_eq!(plan.path, rc500_wav_path(&b, 7, 1).display().to_string());
    assert_eq!(plan.path, wav_path(&b, 7).display().to_string());
    let (rate, l, _) = read_wav(&rc500_wav_path(&b, 7, 1));
    assert_eq!((rate, l.len()), (44100, 176400 + 176400));
    assert_eq!(
        std::fs::read(rc500_wav_path(&b, 7, 1)).unwrap(),
        std::fs::read(wav_path(&a, 7)).unwrap(),
        "the same bytes as the RC-5 export"
    );
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc500_track_2_leaves_track_1_alone() {
    let e = Env::new();
    let b = e.rc5("b");
    let one = rc500_wav_path(&b, 7, 1);
    std::fs::create_dir_all(one.parent().unwrap()).unwrap();
    std::fs::write(&one, b"track one").unwrap();
    std::fs::create_dir_all(b.join("ROLAND/DATA")).unwrap();
    std::fs::write(b.join("ROLAND/DATA/MEMORY1.RC0"), b"dummy").unwrap();
    let (_, s) = e.export(401, rc500("7", 2), &b);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let two = rc500_wav_path(&b, 7, 2);
    assert_eq!(read_wav(&two).1.len(), 176400 + 176400);
    assert_eq!(std::fs::read(&one).unwrap(), b"track one");
    assert_eq!(
        std::fs::read(b.join("ROLAND/DATA/MEMORY1.RC0")).unwrap(),
        b"dummy"
    );
    // Track 1 over the existing 007_1 (confirmed) leaves track 2 alone.
    let two_bytes = std::fs::read(&two).unwrap();
    let (plan, s) = e.export(403, rc500("7", 1), &b);
    assert!(plan.exists);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(read_wav(&one).0, 44100);
    assert_eq!(std::fs::read(&two).unwrap(), two_bytes);
}

#[test]
fn ac_rc500_overwrite_needs_confirmation() {
    let e = Env::new();
    let b = e.rc5("b");
    let two = rc500_wav_path(&b, 7, 2);
    std::fs::create_dir_all(two.parent().unwrap()).unwrap();
    std::fs::write(&two, b"old").unwrap();
    e.answer(&rc500("7", 2), &b);
    let plan = e.prepare(401, rc500("7", 2)).unwrap().unwrap();
    assert!(plan.exists);
    assert!(
        plan.path.ends_with("ROLAND/WAVE/007_2/007_2.WAV"),
        "{}",
        plan.path
    );
    assert!(e
        .start(&plan.token, false)
        .unwrap_err()
        .contains("already exists"));
    assert_eq!(std::fs::read(&two).unwrap(), b"old");
    e.answer(&rc500("7", 2), &b);
    let plan = e.prepare(401, rc500("7", 2)).unwrap().unwrap();
    e.start(&plan.token, true).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    assert_eq!(read_wav(&two).1.len(), 176400 + 176400);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc500_without_roland() {
    let e = Env::new();
    let base = e.folder("plain");
    e.answer(&rc500("7", 1), &base);
    let err = e.prepare(401, rc500("7", 1)).unwrap_err();
    assert_eq!(
        err,
        format!(
            "No ROLAND folder in {}: is the RC-500 mounted?",
            base.display()
        )
    );
    assert!(tree(&base).is_empty());
    assert_eq!(e.settings().get().rc500_dir, None);
    // The RC-5 text is as it was.
    e.answer(&rc5("7"), &base);
    assert_eq!(
        e.prepare(401, rc5("7")).unwrap_err(),
        format!(
            "No ROLAND folder in {}: is the RC-5 mounted?",
            base.display()
        )
    );
    assert!(tree(&base).is_empty());
    e.repo_unchanged();
}

#[test]
fn ac_rc500_quick_is_its_own() {
    use calliope_gui::picker::DialogKind;
    let e = Env::new();
    let b = e.rc5("b");
    let (plan, s) = e.export(401, rc500("7", 1), &b);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(
        e.export
            .quick_dir(calliope_gui::export_rules::ExportKind::Rc500),
        Some(b.clone())
    );
    let starts = e.picker.starts().len();
    let plan2 = e
        .prepare(
            403,
            TargetReq::Rc500 {
                memory: "8".into(),
                track: 2,
                reuse: Some(plan.base.clone()),
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(e.picker.starts().len(), starts, "no dialog");
    assert_eq!(PathBuf::from(&plan2.path), rc500_wav_path(&b, 8, 2));
    e.start(&plan2.token, false).unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    assert!(rc500_wav_path(&b, 8, 2).is_file());
    // The RC-5 has no quick folder of its own yet: it asks.
    let r = e.rc5("r");
    e.answer(&rc5("1"), &r);
    e.prepare(401, rc5("1")).unwrap().unwrap();
    let starts = e.picker.starts();
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1].0, DialogKind::ExportRc5);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc500_and_rc5_folders_survive_a_restart() {
    use calliope_gui::picker::DialogKind;
    let e = Env::new();
    let (r, b) = (e.rc5("r"), e.rc5("b"));
    assert_eq!(e.export(401, rc5("7"), &r).1.phase, ExportPhase::Done);
    assert_eq!(e.export(403, rc500("3", 2), &b).1.phase, ExportPhase::Done);
    let settings = e.settings();
    assert_eq!(settings.get().rc5_dir, Some(r.clone()));
    assert_eq!(settings.get().rc500_dir, Some(b.clone()));
    assert_eq!(settings.get().rc500_memory, Some(3));

    let answers = e.home.join("answers2");
    std::fs::write(
        &answers,
        format!("export-rc5 {}\nexport-rc500 {}\n", r.display(), b.display()),
    )
    .unwrap();
    let picker = Arc::new(ScriptedPicker::new(answers));
    let st = RepoState::new(e.repo.clone(), Box::new(picker.clone()));
    let export = ExportState::new(Box::new(real_tools));
    let prep = |n, t| {
        do_prepare_export(
            &st,
            &settings,
            &export,
            &FileTempoStore,
            Some(e.home.clone()),
            &id(n),
            t,
        )
        .unwrap()
        .unwrap()
    };
    prep(401, rc5("8"));
    prep(403, rc500("4", 1));
    assert_eq!(
        picker.starts(),
        [
            (DialogKind::ExportRc5, Some(r)),
            (DialogKind::ExportRc500, Some(b))
        ]
    );
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc500_one_track_per_memory_and_track() {
    use calliope_gui::export_job::ExportEvent;
    let mut e = Env::new();
    write_exports(
        &mut e,
        403,
        serde_json::json!({"rc500": {"memory": 7, "track": 1, "at": STALE}}),
    );
    write_exports(
        &mut e,
        404,
        serde_json::json!({"rc5": {"memory": 7, "at": STALE}}),
    );
    let b = e.rc5("b");
    assert_eq!(e.export(401, rc500("7", 2), &b).1.phase, ExportPhase::Done);
    assert_eq!(exports_of(&e, 401).rc500.unwrap().track, 2);

    // B takes 7/2 from A; the sink shows A among the changed records.
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink: Sink = {
        let events = events.clone();
        Arc::new(move |ev| events.lock().unwrap().push(ev))
    };
    e.answer(&rc500("7", 2), &b);
    let plan = e.prepare(405, rc500("7", 2)).unwrap().unwrap();
    let path = e.settings_file.clone();
    do_start_export(
        &e.st,
        &e.export,
        &FileTempoStore,
        &plan.token,
        plan.exists,
        sink,
        Box::new(move |k, n| remember_memory(&SettingsStore::open(path), k, n)),
    )
    .unwrap();
    assert_eq!(e.wait().phase, ExportPhase::Done);
    assert!(exports_of(&e, 401).rc500.is_none(), "A lost 7/2");
    assert_eq!(exports_of(&e, 405).rc500.unwrap().track, 2);
    assert_eq!(exports_of(&e, 403).rc500.unwrap().track, 1, "C keeps 7/1");
    assert_eq!(
        exports_of(&e, 404).rc5.unwrap().memory,
        7,
        "D keeps its RC-5"
    );
    let evs = events.lock().unwrap();
    let held = evs.iter().any(|ev| match ev {
        ExportEvent::Done { records, .. } => records.iter().any(|r| r.id == id(401)),
        _ => false,
    });
    assert!(held, "done.records holds A: {evs:?}");
    drop(evs);

    // An RC-5 export to memory 7 leaves B's RC-500 record alone.
    let r = e.rc5("r");
    assert_eq!(e.export(406, rc5("7"), &r).1.phase, ExportPhase::Done);
    assert_eq!(exports_of(&e, 405).rc500.unwrap().track, 2);
    assert!(exports_of(&e, 404).rc5.is_none(), "RC-5 clearing as before");
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc500_info_follows_the_record() {
    let e = Env::new();
    let b = e.rc5("b");
    assert_eq!(e.export(401, rc500("7", 2), &b).1.phase, ExportPhase::Done);
    let i = e.info(401);
    assert_eq!((i.rc500_memory, i.rc500_track), (7, 2));
    let r = i.last.rc500.unwrap();
    assert_eq!((r.memory, r.track), (7, 2));
    assert!(r.at.ends_with('Z'), "{}", r.at);
    let i = e.info(403);
    assert_eq!((i.rc500_memory, i.rc500_track), (8, 1));
    assert!(i.last.rc500.is_none());
    e.settings().set_rc500_memory(Some(99)).unwrap();
    let i = e.info(403);
    assert_eq!((i.rc500_memory, i.rc500_track), (99, 1));
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc500_slow_count_in() {
    let e = Env::new();
    e.slow(401, true);
    let b = e.rc5("b");
    let (_, s) = e.export(401, rc500("7", 2), &b);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let (_, wl, _) = read_wav(&rc500_wav_path(&b, 7, 2));
    let (ol, _) = original_401(&e);
    let lead = 352800;
    assert_eq!(wl.len(), lead + ol.len());
    assert!(wl[..176400].iter().all(|&v| v == 0.0), "silence");
    for o in [0, 44100, 88200, 110250, 132300, 154350] {
        let t = 176400 + o;
        let k = tick_onset(&wl, &ol, lead, t - 200, t + 400)
            .unwrap_or_else(|| panic!("no tick near {t}"));
        assert!(k + 3 >= t && k <= t + 3, "tick at {t} starts at {k}");
    }
    assert!(wl[lead..] == ol[..], "the original from 352800");
}

#[test]
fn ac_rc500_bad_memory_and_track_refused_before_the_dialog() {
    let e = Env::new();
    let b = e.rc5("b");
    let before = tree(&b);
    e.answer(&rc500("7", 1), &b);
    for bad in ["0", "100", "abc"] {
        assert_eq!(
            e.prepare(401, rc500(bad, 1)).unwrap_err(),
            "Enter a memory number from 1 to 99",
            "{bad:?}"
        );
    }
    for t in [0u8, 3] {
        assert_eq!(
            e.prepare(401, rc500("7", t)).unwrap_err(),
            "Choose Track 1 or Track 2",
            "{t}"
        );
    }
    assert!(e.picker.starts().is_empty(), "refused before any dialog");
    assert!(tree(&b) == before);
    e.repo_unchanged();
}

// ==== QA additions (gui-export-rc500): edges ====

#[test]
fn ac_rc500_memory_boundaries_and_both_tracks_byte_identical_neighbours() {
    let e = Env::new();
    let b = e.rc5("b");
    for (m, t, f) in [
        ("1", 1u8, "001_1"),
        ("1", 2, "001_2"),
        ("99", 2, "099_2"),
        (" 7 ", 1, "007_1"),
    ] {
        let (plan, s) = e.export(409, rc500(m, t), &b);
        assert_eq!(s.phase, ExportPhase::Done, "{m} {t} {s:?}");
        let want = b.join(format!("ROLAND/WAVE/{f}/{f}.WAV"));
        assert_eq!(plan.path, want.display().to_string());
        read_wav(&want);
    }
    // Real exported track 1 stays byte-identical across a track 2 export, and the other way round.
    let one = std::fs::read(rc500_wav_path(&b, 7, 1)).unwrap();
    assert_eq!(e.export(401, rc500("7", 2), &b).1.phase, ExportPhase::Done);
    assert_eq!(std::fs::read(rc500_wav_path(&b, 7, 1)).unwrap(), one);
    let two = std::fs::read(rc500_wav_path(&b, 7, 2)).unwrap();
    assert_eq!(e.export(403, rc500("7", 1), &b).1.phase, ExportPhase::Done);
    assert_eq!(std::fs::read(rc500_wav_path(&b, 7, 2)).unwrap(), two);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_rc500_slot_folder_is_a_file_fails_and_writes_nothing_else() {
    let e = Env::new();
    let b = e.rc5("b");
    std::fs::create_dir_all(b.join("ROLAND/WAVE")).unwrap();
    std::fs::write(b.join("ROLAND/WAVE/007_2"), b"i am a file").unwrap();
    let before = tree(&b);
    e.answer(&rc500("7", 2), &b);
    let r = e.prepare(401, rc500("7", 2));
    let failed = match r {
        Err(_) => true,
        Ok(Some(plan)) => match e.start(&plan.token, plan.exists) {
            Err(_) => true,
            Ok(_) => e.wait().phase == ExportPhase::Failed,
        },
        Ok(None) => true,
    };
    assert!(failed, "an export under a file must not succeed");
    assert!(tree(&b) == before, "nothing changed on the drive");
    assert!(exports_of(&e, 401).rc500.is_none(), "nothing recorded");
    assert_eq!(
        e.settings().get().rc500_dir,
        None,
        "no quick/remembered folder set by a failure"
    );
    e.repo_unchanged();
}

#[test]
fn ac_rc500_roland_symlink_and_roland_file() {
    let e = Env::new();
    let b = e.folder("b");
    let real = e.folder("elsewhere");
    std::os::unix::fs::symlink(&real, b.join("ROLAND")).unwrap();
    let r = e.prepare(401, {
        e.answer(&rc500("7", 1), &b);
        rc500("7", 1)
    });
    // Either accepted like the RC-5 does, or refused; both RC kinds must agree.
    e.answer(&rc5("7"), &b);
    let r5 = e.prepare(401, rc5("7"));
    assert_eq!(
        r.is_ok(),
        r5.is_ok(),
        "RC-500 and RC-5 treat a ROLAND symlink alike: {r:?} / {r5:?}"
    );
    // A ROLAND file is refused with the RC-500 text.
    let c = e.folder("c");
    std::fs::write(c.join("ROLAND"), "x").unwrap();
    e.answer(&rc500("7", 1), &c);
    let err = e.prepare(401, rc500("7", 1)).unwrap_err();
    assert!(err.contains("RC-500"), "{err}");
}

#[test]
fn ac_rc500_and_rc5_quick_folders_are_independent_both_ways() {
    use calliope_gui::export_rules::ExportKind;
    use calliope_gui::picker::DialogKind;
    let e = Env::new();
    let (r, b) = (e.rc5("r"), e.rc5("b"));
    assert_eq!(e.export(401, rc5("1"), &r).1.phase, ExportPhase::Done);
    assert_eq!(e.export(403, rc500("1", 1), &b).1.phase, ExportPhase::Done);
    assert_eq!(e.export.quick_dir(ExportKind::Rc5), Some(r.clone()));
    assert_eq!(e.export.quick_dir(ExportKind::Rc500), Some(b.clone()));
    // Each skips with its own folder; reuse of the other kind's folder opens a dialog.
    let n = e.picker.starts().len();
    let p = e
        .prepare(
            401,
            TargetReq::Rc500 {
                memory: "2".into(),
                track: 1,
                reuse: Some(b.display().to_string()),
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(e.picker.starts().len(), n);
    assert_eq!(PathBuf::from(&p.path), rc500_wav_path(&b, 2, 1));
    e.start(&p.token, false).unwrap();
    e.wait();
    std::fs::write(&e.answers, "export-rc500 CANCEL\n").unwrap();
    let before = tree(&r);
    let q = e.prepare(
        401,
        TargetReq::Rc500 {
            memory: "3".into(),
            track: 1,
            reuse: Some(r.display().to_string()),
        },
    );
    assert!(
        matches!(q, Ok(None)),
        "RC-5 folder is not the RC-500 quick folder: {q:?}"
    );
    assert_eq!(e.picker.starts().last().unwrap().0, DialogKind::ExportRc500);
    assert!(tree(&r) == before);
}

#[test]
fn ac_rc500_stale_record_in_track_json_is_harmless() {
    let mut e = Env::new();
    for (n, rec) in [
        (
            401u32,
            serde_json::json!({"rc500": {"memory": 200, "track": 5, "at": STALE}}),
        ),
        (
            403,
            serde_json::json!({"rc500": {"memory": 7, "track": "two", "at": STALE}}),
        ),
        (404, serde_json::json!({"rc500": {"memory": 7}})),
    ] {
        write_exports(&mut e, n, rec);
    }
    for n in [401, 403, 404] {
        let i = e.info(n);
        assert!(i.last.rc500.is_none(), "{n}");
        assert!(
            (1..=99).contains(&i.rc500_memory) && (1..=2).contains(&i.rc500_track),
            "{n}"
        );
    }
    let b = e.rc5("b");
    assert_eq!(e.export(405, rc500("7", 2), &b).1.phase, ExportPhase::Done);
    assert_eq!(exports_of(&e, 405).rc500.unwrap().memory, 7);
}

// ==== a loop to the Tascam (specs/gui-loop-export-tascam.md) ====

/// Bar 2 at 120 BPM, in frames at 44.1 kHz: where it starts and how long it is.
const BAR2: (usize, usize) = (88200, 88200);

fn loop_json(id: &str, ticks: (u32, u32), count_in: bool) -> serde_json::Value {
    serde_json::json!({"id": id, "start": {"tick": ticks.0}, "end": {"tick": ticks.1},
        "repeat": true, "count_in": count_in})
}

/// `player.json` of track `n`: 4/4 at 120 BPM, these loops, `current` selected.
fn write_loops(e: &mut Env, n: u32, loops: &[serde_json::Value], current: &str) {
    let mut j = tempo(4, 0, 120.0);
    j["loops"] = serde_json::json!(loops);
    j["current_loop"] = current.into();
    write_tempo(e, n, j);
}

/// Track `n` with one loop on bar 2.
fn bar2_loop(e: &mut Env, n: u32, count_in: bool) {
    write_loops(e, n, &[loop_json("loop-1", (64, 128), count_in)], "loop-1");
}

fn set_text(e: &mut Env, n: u32, key: &str, value: impl Into<serde_json::Value>) {
    let p = track_json(e, n);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v[key] = value.into();
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    e.before = tree(&e.repo);
}

/// `frames` frames of the file's audio from `from`, as (left, right), as the Player plays it: a mono
/// FLAC has its own samples at full level in both channels (`decode`'s `-ac 2` takes 3 dB off).
fn slice_of(file: &Path, (from, frames): (usize, usize)) -> (Vec<f32>, Vec<f32>) {
    let mono_flac = file.extension().is_some_and(|x| x == "flac")
        && calliope_gui::stem_audio::probe(file).unwrap().channels == 1;
    let (l, r) = if mono_flac {
        let out = Command::new("ffmpeg")
            .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(file)
            .args(["-map", "0:a:0", "-f", "f32le", "-ar", "44100", "pipe:1"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let s: Vec<f32> = out
            .stdout
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        (s.clone(), s)
    } else {
        decode(file)
    };
    (
        l[from..from + frames].to_vec(),
        r[from..from + frames].to_vec(),
    )
}

/// The written file is a float32 stereo 44.1 kHz WAV of exactly `want`, sample for sample.
fn assert_wav_is(file: &Path, want: &(Vec<f32>, Vec<f32>)) {
    let (rate, l, r) = read_wav(file);
    assert_eq!(rate, 44100);
    assert_eq!(
        std::fs::metadata(file).unwrap().len(),
        44 + 8 * want.0.len() as u64
    );
    assert!(l == want.0, "{}: left differs", file.display());
    assert!(r == want.1, "{}: right differs", file.display());
}

impl Env {
    /// A folder with a `MUSIC` folder in it, like a Tascam drive.
    fn tascam(&self, name: &str) -> PathBuf {
        let b = self.home.join(name);
        std::fs::create_dir_all(b.join("MUSIC")).unwrap();
        b
    }

    fn track_dir(&self, n: u32) -> PathBuf {
        self.repo.join("tracks").join(id(n))
    }

    /// Track `n` opened in the Player, on a fake audio output.
    fn open_player(&self, n: u32) -> (PlayerManager, ManualBackend) {
        let rec = Repository::new(self.repo.clone())
            .load_record(&id(n))
            .unwrap();
        let backend = ManualBackend::new();
        let mut m = PlayerManager::new(Arc::new(backend.clone()), Arc::new(|_| {}));
        m.open(&OpenSpec {
            id: rec.id.clone(),
            title: rec.title.clone(),
            dir: self.track_dir(n),
            sources: player_source::sources(&rec),
            ffmpeg: Some(real_ffmpeg()),
        })
        .unwrap();
        (m, backend)
    }

    /// The current loop of track `n`, as the Player hands it over. The session is closed again, and
    /// what it wrote to `player.json` is the new baseline of the repository.
    fn take(&mut self, n: u32) -> LoopTake {
        let (mut m, _) = self.open_player(n);
        let take = m.loop_take(&id(n)).unwrap();
        m.close();
        self.before = tree(&self.repo);
        take
    }

    /// "To Tascam" on the current loop of track `n`; `Ok(None)` = the dialog was cancelled.
    fn prepare_loop(&mut self, n: u32) -> Result<Option<ExportPlan>, String> {
        let take = self.take(n);
        do_prepare_loop_export(
            &self.st,
            &self.settings(),
            &self.export,
            || Ok(take),
            Some(self.home.clone()),
            &id(n),
        )
    }

    /// Prepare -> start (overwriting when the plan says the target exists) -> done. The dialog is
    /// answered with `base` when it is not the remembered folder; a remembered folder that is still
    /// there wins over another `base`.
    fn export_loop(&mut self, n: u32, base: &Path) -> PathBuf {
        if self.settings().get().tascam_dir.as_deref() != Some(base) {
            self.script_answer("export-tascam", base);
        }
        let plan = self.prepare_loop(n).unwrap().expect("a plan");
        let file = self.finish(plan);
        assert_eq!(file.parent().unwrap(), base.join("MUSIC/practice"));
        file
    }

    /// Start (overwriting when the plan says the target exists) -> done; the written file.
    fn finish(&self, plan: ExportPlan) -> PathBuf {
        self.start(&plan.token, plan.exists).unwrap();
        let s = self.wait();
        assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
        PathBuf::from(plan.path)
    }

    /// As `export_loop`, for the whole track ("to Tascam" in the Export view).
    fn export_track(&self, n: u32, base: &Path) -> PathBuf {
        if self.settings().get().tascam_dir.as_deref() != Some(base) {
            self.answer(&TargetReq::Tascam, base);
        }
        let plan = self.prepare(n, TargetReq::Tascam).unwrap().expect("a plan");
        assert_eq!(plan.base, base.display().to_string());
        self.finish(plan)
    }

    /// Calliope started again on the same repository and settings file.
    fn restart(&mut self) {
        self.picker = Arc::new(ScriptedPicker::new(self.answers.clone()));
        self.st = RepoState::new(self.repo.clone(), Box::new(self.picker.clone()));
        self.export = ExportState::new(Box::new(real_tools));
    }
}

#[test]
fn ac_tascam_loop_without_count_in_is_exactly_the_sources_audio() {
    let mut e = Env::new();
    // A 50 s noise in place of the 4 s mix, so that bars 17 to 25 (32 s to 48 s) exist.
    let long = e.track_dir(401).join("backings/backing.flac");
    let made = Command::new(real_ffmpeg())
        .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg("anoisesrc=r=44100:d=50:a=0.5:seed=7")
        .args(["-ac", "2", "-sample_fmt", "s16"])
        .arg(&long)
        .status()
        .unwrap();
    assert!(made.success());
    let drive = e.tascam("drive");
    // (track, its source, the loop in ticks, the same range in frames)
    let cases = [
        (
            401,
            "backings/backing.flac",
            (1024, 1536),
            (1_411_200, 705_600),
        ),
        (403, "backing.mp3", (64, 128), BAR2),
        (404, "backing.flac", (64, 128), BAR2),
        (405, "backing.flac", (64, 128), BAR2), // 48 kHz
    ];
    for (n, source, ticks, range) in cases {
        write_loops(&mut e, n, &[loop_json("loop-1", ticks, false)], "loop-1");
        let file = e.export_loop(n, &drive);
        assert_wav_is(&file, &slice_of(&e.track_dir(n).join(source), range));
        e.repo_unchanged();
    }
    let names: Vec<String> = tree(&drive).into_keys().collect();
    assert_eq!(names.len(), 2 + cases.len(), "{names:?}");
    assert!(names.contains(&format!("MUSIC/practice/Stem Mix - {BAND} - loop 1.wav")));
    assert_eq!(
        e.picker.starts().len(),
        1,
        "one dialog for the four exports"
    );
}

#[test]
fn ac_tascam_count_in_is_the_players_and_the_audio_after_it_is_unchanged() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, true);
    let drive = e.tascam("drive");
    let file = e.export_loop(401, &drive);
    let (_, l, r) = read_wav(&file);
    let (ol, or) = slice_of(&e.track_dir(401).join("backings/backing.flac"), BAR2);
    let lead = 4 * 22050;
    assert_eq!(l.len(), lead + BAR2.1);
    assert!(
        l[lead..] == ol[..] && r[lead..] == or[..],
        "the loop differs"
    );
    let ticks = ticks_for(0, 22050);
    for (k, v) in l[..lead].iter().enumerate() {
        if !ticks.iter().any(|&t| k >= t && k < t + 1400) {
            assert_eq!(*v, 0.0, "frame {k} should be silent");
        }
    }
    for &t in &ticks {
        assert!(goertzel(&l[t..t + 1300], 1500.0) > 0.05, "no tick at {t}");
    }
    // What the Player sounds before the music when this loop is played.
    let (mut m, backend) = e.open_player(401);
    m.loop_action(&id(401), LoopAction::Play, Instant::now())
        .unwrap();
    let played = backend.pull(lead);
    assert_eq!(played.len(), 2 * lead);
    for (k, f) in played.chunks_exact(2).enumerate() {
        assert!(
            (f[0] - l[k]).abs() < 1e-4 && (f[1] - r[k]).abs() < 1e-4,
            "frame {k}: the Player plays {f:?}, the file has {} {}",
            l[k],
            r[k]
        );
    }
}

#[test]
fn ac_tascam_speed_and_training_do_not_change_the_file() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, true);
    let drive = e.tascam("drive");
    let file = e.export_loop(401, &drive);
    let plain = std::fs::read(file).unwrap();

    let training = Training {
        on: true,
        ..Training::default()
    };
    let (mut m, _) = e.open_player(401);
    m.speed(&id(401), SpeedAction::Set(70), Instant::now())
        .unwrap();
    m.loop_action(&id(401), LoopAction::Training(training), Instant::now())
        .unwrap();
    m.close();
    let (m, _) = e.open_player(401);
    let s = m.snapshot(&id(401)).unwrap();
    assert_eq!(s.speed_pct, 70);
    assert!(s.loops[0].training.on, "{:?}", s.loops);
    drop(m);

    // The same name on the same drive: the file of the first export is replaced.
    let file = e.export_loop(401, &drive);
    assert!(std::fs::read(file).unwrap() == plain, "the files differ");
}

#[test]
fn ac_tascam_exports_the_selected_source() {
    let mut e = Env::new();
    let mut j = tempo(4, 0, 120.0);
    j["loops"] = serde_json::json!([loop_json("loop-1", (64, 128), false)]);
    j["current_loop"] = "loop-1".into();
    j["source"] = "stem:guitar".into();
    write_tempo(&mut e, 401, j);
    let file = e.export_loop(401, &e.tascam("drive"));
    let stem = slice_of(&e.track_dir(401).join("stems/guitar.flac"), BAR2);
    let backing = slice_of(&e.track_dir(401).join("backings/backing.flac"), BAR2);
    assert!(
        stem != backing,
        "the fixture's stem and backing are the same"
    );
    assert_wav_is(&file, &stem);
    e.repo_unchanged();
}

#[test]
fn ac_tascam_folder_without_music_in_capitals_is_refused_and_untouched() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let lower = e.folder("lower");
    std::fs::create_dir(lower.join("music")).unwrap();
    let none = e.folder("none");
    std::fs::write(none.join("keep.txt"), b"mine").unwrap();
    for base in [lower, none] {
        let before = tree(&base);
        e.script_answer("export-tascam", &base);
        assert_eq!(
            e.prepare_loop(401).unwrap_err(),
            format!(
                "No MUSIC folder (all capitals) in {}: is the Tascam mounted?",
                base.display()
            )
        );
        assert!(tree(&base) == before, "{} changed", base.display());
        assert_eq!(e.settings().get().tascam_dir, None);
        assert!(e.export.snapshot().is_none());
        e.repo_unchanged();
    }
}

#[test]
fn ac_tascam_two_loops_give_two_files_without_another_dialog() {
    let mut e = Env::new();
    let loops = [
        loop_json("loop-1", (0, 64), false),
        loop_json("loop-2", (64, 128), false),
    ];
    let drive = e.tascam("drive");
    let source = e.track_dir(401).join("backings/backing.flac");

    write_loops(&mut e, 401, &loops, "loop-1");
    let first = e.export_loop(401, &drive);
    write_loops(&mut e, 401, &loops, "loop-2");
    let second = e.export_loop(401, &drive);
    assert_eq!(e.picker.starts().len(), 1);
    for (file, n, range) in [(&first, 1, (0, 88200)), (&second, 2, BAR2)] {
        assert_eq!(
            file.file_name().unwrap().to_str().unwrap(),
            format!("Stem Mix - {BAND} - loop {n}.wav")
        );
        assert_wav_is(file, &slice_of(&source, range));
    }

    // Also after a restart (`export_loop` scripts no answer for the remembered folder).
    e.restart();
    let plan = e.prepare_loop(401).unwrap().expect("no dialog needed");
    assert_eq!(plan.path, second.display().to_string());
    assert!(e.picker.starts().is_empty());

    // The drive is unplugged: the dialog opens again (here it is cancelled).
    std::fs::remove_dir_all(&drive).unwrap();
    assert_eq!(e.prepare_loop(401).unwrap(), None);
    let starts = e.picker.starts();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].0, DialogKind::ExportTascam);
    assert!(!drive.exists());
    e.repo_unchanged();
}

#[test]
fn ac_tascam_overwrite_needs_confirmation() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let drive = e.tascam("drive");
    let file = drive.join(format!("MUSIC/practice/Stem Mix - {BAND} - loop 1.wav"));
    std::fs::create_dir(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"old").unwrap();
    let before = tree(&drive);
    e.script_answer("export-tascam", &drive);
    let plan = e.prepare_loop(401).unwrap().unwrap();
    assert!(plan.exists);
    assert_eq!(
        plan.path,
        file.display().to_string(),
        "the question names it"
    );
    // "No": nothing is started; and a start without the confirmation is refused.
    assert!(tree(&drive) == before);
    assert!(e
        .start(&plan.token, false)
        .unwrap_err()
        .contains("already exists"));
    assert!(tree(&drive) == before);
    // "Yes".
    assert_eq!(e.export_loop(401, &drive), file);
    let source = e.track_dir(401).join("backings/backing.flac");
    assert_wav_is(&file, &slice_of(&source, BAR2));
    e.repo_unchanged();
}

#[test]
fn ac_tascam_title_with_forbidden_characters_gives_a_fat_name() {
    let mut e = Env::new();
    set_text(&mut e, 401, "title", "A/B: C?");
    bar2_loop(&mut e, 401, false);
    let file = e.export_loop(401, &e.tascam("drive"));
    assert_eq!(
        file.file_name().unwrap().to_str().unwrap(),
        format!("A_B_ C_ - {BAND} - loop 1.wav")
    );
    assert!(file.is_file());
    e.repo_unchanged();
}

#[test]
fn ac_tascam_cancel_leaves_the_drive_as_it_was() {
    let mut e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    bar2_loop(&mut e, 401, false);
    let empty = e.tascam("empty");
    let used = e.tascam("used");
    std::fs::create_dir(used.join("MUSIC/practice")).unwrap();
    std::fs::write(used.join("MUSIC/practice/keep.wav"), b"mine").unwrap();
    for drive in [empty, used] {
        let before = tree(&drive);
        e.script_answer("export-tascam", &drive);
        // The first drive is remembered and still there: forget it, so that the dialog opens.
        let _ = std::fs::remove_file(&e.settings_file);
        let plan = e.prepare_loop(401).unwrap().unwrap();
        assert!(plan.path.starts_with(drive.to_str().unwrap()), "{plan:?}");
        let snap = e.start(&plan.token, false).unwrap();
        assert_eq!(snap.phase, ExportPhase::Writing);
        std::thread::sleep(Duration::from_millis(200));
        assert!(tree(&drive) != before, "the export is under way");
        assert!(e.export.cancel(&snap.job).is_some());
        assert_eq!(e.wait().phase, ExportPhase::Cancelled);
        assert!(tree(&drive) == before, "{} changed", drive.display());
        e.repo_unchanged();
    }
}

// ==== a loop to the Tascam: QA additions ====

/// `frames` frames of noise at `rate` with `channels` channels, written over `file`.
fn noise(file: &Path, rate: u32, channels: u32, frames: u64) {
    let status = Command::new(real_ffmpeg())
        .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("anoisesrc=r={rate}:a=0.5:seed=11"))
        .arg("-af")
        .arg(format!("atrim=end_sample={frames}"))
        .args(["-ac", &channels.to_string(), "-sample_fmt", "s16"])
        .arg(file)
        .status()
        .unwrap();
    assert!(status.success());
}

/// `player.json` of track `n` without a tempo: one loop, in times.
fn time_loop(e: &mut Env, n: u32, start_ms: f64, end_ms: f64) {
    let j = serde_json::json!({"schema_version": 6, "current_loop": "loop-1",
        "loops": [{"id": "loop-1", "start": {"ms": start_ms}, "end": {"ms": end_ms},
            "repeat": true, "count_in": false}]});
    write_tempo(e, n, j);
}

#[test]
fn ac_tascam_a_loop_ending_at_or_near_the_end_of_the_track_is_written() {
    let mut e = Env::new();
    let drive = e.tascam("drive");
    // 144005 frames at 48 kHz: ffmpeg gives one frame less than the rounded length at 44.1 kHz.
    let cases = [
        (404, "backing.flac", Some((48_000, 144_005))),
        (404, "backing.flac", Some((22_050, 66_151))),
        (403, "backing.mp3", None),
    ];
    for (n, source, generated) in cases {
        if let Some((rate, frames)) = generated {
            noise(&e.track_dir(n).join(source), rate, 2, frames);
        }
        let (ol, or) = decode(&e.track_dir(n).join(source));
        // The track's length in export frames, as the Player counts it.
        let total = match generated {
            Some((rate, f)) => ((f * 44100 + u64::from(rate) / 2) / u64::from(rate)) as usize,
            None => ol.len(),
        };
        assert!(total - ol.len() <= 1, "{source}: {total} {}", ol.len());
        let from = 44_100;
        let ms = |frame: usize| frame as f64 * 1000.0 / 44100.0;
        // (the loop's end in ms, the frame it must end at)
        let ends = [
            (ms(total) + 5000.0, total),
            (ms(total), total),
            ((ms(total)).floor(), {
                (ms(total).floor() * 44.1).round() as usize
            }),
            (ms(total - 1), total - 1),
            (ms(total - 2), total - 2),
            (ms(total) - 5.0, total - 220),
        ];
        for (end_ms, end) in ends {
            time_loop(&mut e, n, 1000.0, end_ms);
            let file = e.export_loop(n, &drive);
            let (_, l, r) = read_wav(&file);
            // Only a resampler's rounding at the very end of the track may be missing.
            let want = end.min(ol.len()) - from;
            assert_eq!(
                l.len(),
                want,
                "{source} {generated:?}: loop ending at frame {end}"
            );
            assert!(l == ol[from..from + want] && r == or[from..from + want]);
        }
    }
}

/// The default loop of the Player's `+` near the end of the track ends with the track.
#[test]
fn ac_tascam_the_players_own_loop_at_the_end_of_the_track_is_written() {
    let mut e = Env::new();
    let drive = e.tascam("drive");
    for (rate, frames) in [(48_000, 144_005), (22_050, 66_151)] {
        noise(&e.track_dir(404).join("backing.flac"), rate, 2, frames);
        let _ = std::fs::remove_file(e.track_dir(404).join("player.json"));
        let (mut m, _) = e.open_player(404);
        m.seek(&id(404), 2500, Instant::now()).unwrap();
        m.loop_action(&id(404), LoopAction::Add, Instant::now())
            .unwrap();
        m.close();
        e.before = tree(&e.repo);
        let file = e.export_loop(404, &drive);
        let (_, l, _) = read_wav(&file);
        let total = (frames * 44100 + u64::from(rate) / 2) / u64::from(rate);
        let want = total as i64 - 110_250;
        assert!(
            (want - 50..=want).contains(&(l.len() as i64)),
            "{rate}: {} frames, about {want} wanted",
            l.len()
        );
    }
}

#[test]
fn ac_tascam_export_is_what_the_player_plays() {
    let mut e = Env::new();
    let drive = e.tascam("drive");
    // 404 becomes a mono 44.1 kHz FLAC; 401 is a stereo FLAC and 403 an MP3.
    noise(&e.track_dir(404).join("backing.flac"), 44_100, 1, 176_400);
    for n in [401, 403, 404] {
        for count_in in [false, true] {
            // A second section at 90 BPM from 2 s (tick 64); the loop is its first two beats.
            let j = serde_json::json!({"schema_version": 6,
                "tempo": {"beats_per_bar": 4, "segments": [
                    {"start_ms": 0, "bpm": 120, "metronome": false},
                    {"start_ms": 2000, "bpm": 90, "metronome": false}]},
                "loops": [loop_json("loop-1", (64, 96), count_in)],
                "current_loop": "loop-1"});
            write_tempo(&mut e, n, j);
            let file = e.export_loop(n, &drive);
            let (_, l, r) = read_wav(&file);
            // 2 s to 3.333 s is 58800 frames; the count-in is one bar (and more) at 90 BPM.
            let lead = l.len() - 58_800;
            assert_eq!(lead, if count_in { 4 * 29_400 } else { 0 }, "{n}");

            let (mut m, backend) = e.open_player(n);
            m.loop_action(&id(n), LoopAction::Play, Instant::now())
                .unwrap();
            let played = backend.pull(l.len());
            assert_eq!(played.len(), 2 * l.len());
            // The Player declicks where playback jumps (5 ms); the file has no fade, so the first
            // and last 10 ms of the loop are left to the comparison with the source elsewhere.
            let edge = |k: usize| k + 441 >= l.len() || (lead..lead + 441).contains(&k);
            let diff = played
                .chunks_exact(2)
                .enumerate()
                .filter(|(k, _)| !edge(*k))
                .filter(|(k, f)| (f[0] - l[*k]).abs() > 1e-4 || (f[1] - r[*k]).abs() > 1e-4)
                .map(|(k, f)| (k, f[0], f[1], l[k], r[k]))
                .collect::<Vec<_>>();
            assert!(
                diff.is_empty(),
                "{n} count_in={count_in}: {} frames differ, first {:?}, last {:?}",
                diff.len(),
                diff.first(),
                diff.last()
            );
            m.close();
            e.before = tree(&e.repo);
        }
    }
}

#[test]
fn ac_tascam_names_are_valid_on_fat() {
    let long = "Ä very long title ".repeat(20);
    let cases = [
        (
            "a\\b/c:d*e?f\"g<h>i|j\tk",
            BAND,
            format!("a_b_c_d_e_f_g_h_i_j_k - {BAND} - loop 1.wav"),
        ),
        (
            "Éte à Zürich",
            "Motörhead",
            "Éte à Zürich - Motörhead - loop 1.wav".to_string(),
        ),
        ("No Band.", "", "No Band - loop 1.wav".to_string()),
        (long.as_str(), long.as_str(), String::new()),
    ];
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let drive = e.tascam("drive");
    for (title, band, want) in cases {
        set_text(&mut e, 401, "title", title);
        set_text(&mut e, 401, "band", band);
        let file = e.export_loop(401, &drive);
        assert!(file.is_file());
        let name = file.file_name().unwrap().to_str().unwrap();
        if want.is_empty() {
            assert!(name.starts_with("Ä very long title"), "{name}");
            assert!(name.ends_with(" - loop 1.wav"), "{name}");
            assert!(name.encode_utf16().count() <= 200, "{name}");
        } else {
            assert_eq!(name, want);
        }
    }
}

#[test]
fn ac_tascam_loop_number_follows_a_loop_added_before_it() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let drive = e.tascam("drive");
    let first = e.export_loop(401, &drive);
    assert!(first.to_str().unwrap().ends_with("loop 1.wav"));
    let (mut m, _) = e.open_player(401);
    m.seek(&id(401), 0, Instant::now()).unwrap();
    m.loop_action(&id(401), LoopAction::Add, Instant::now())
        .unwrap();
    m.loop_action(&id(401), LoopAction::Select(1), Instant::now())
        .unwrap();
    m.close();
    e.before = tree(&e.repo);
    let moved = e.export_loop(401, &drive);
    assert!(moved.to_str().unwrap().ends_with("loop 2.wav"), "{moved:?}");
    assert!(std::fs::read(first).unwrap() == std::fs::read(moved).unwrap());
}

#[test]
fn ac_tascam_drive_that_cannot_take_the_file_is_left_as_it_was() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let music_file = e.folder("music-file");
    std::fs::write(music_file.join("MUSIC"), b"x").unwrap();
    let practice_file = e.tascam("practice-file");
    std::fs::write(practice_file.join("MUSIC/practice"), b"x").unwrap();
    for (base, what) in [
        (&music_file, "No MUSIC folder"),
        (&practice_file, "practice is not a folder"),
    ] {
        let before = tree(base);
        e.script_answer("export-tascam", base);
        let err = e.prepare_loop(401).unwrap_err();
        assert!(err.contains(what), "{err}");
        assert!(tree(base) == before);
        assert_eq!(e.settings().get().tascam_dir, None);
    }

    // Read-only: MUSIC (no `practice` yet), then `practice` itself.
    for ro in ["MUSIC", "MUSIC/practice"] {
        let base = e.tascam(&format!("ro-{}", ro.len()));
        let dir = base.join(ro);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let before = tree(&base);
        let _ = std::fs::remove_file(&e.settings_file);
        e.script_answer("export-tascam", &base);
        let plan = e.prepare_loop(401).unwrap().unwrap();
        let result = e.start(&plan.token, false);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let err = result.unwrap_err();
        assert!(err.starts_with("Cannot write to "), "{err}");
        assert!(tree(&base) == before, "{ro}");
    }

    // `PRACTICE` in another case is the same folder on FAT: it is used, not doubled.
    let base = e.tascam("upper");
    std::fs::create_dir(base.join("MUSIC/PRACTICE")).unwrap();
    let _ = std::fs::remove_file(&e.settings_file);
    e.script_answer("export-tascam", &base);
    let plan = e.prepare_loop(401).unwrap().unwrap();
    assert!(Path::new(&plan.path).starts_with(base.join("MUSIC/PRACTICE")));
    e.repo_unchanged();
}

// ==== a whole track to the Tascam (specs/gui-export-tascam.md) ====

/// Where the track 401 goes, relative to the drive.
const TRACK_401: &str = "MUSIC/backing/The Example Band/Export Tests/03 - Stem Mix.wav";

/// The files (not the folders) on a drive, by relative path.
fn files(drive: &Path) -> Vec<String> {
    tree(drive)
        .into_iter()
        .filter_map(|(k, v)| v.map(|_| k))
        .collect()
}

/// Exports track `n` to the RC-5 and to the Tascam and compares the two files byte for byte.
fn tascam_equals_rc5(e: &Env, n: u32, memory: u8, rc: &Path, drive: &Path) -> Vec<u8> {
    let (_, s) = e.export(n, self::rc5(&memory.to_string()), rc);
    assert_eq!(s.phase, ExportPhase::Done, "{n} {s:?}");
    let file = e.export_track(n, drive);
    let bytes = std::fs::read(&file).unwrap();
    assert!(
        bytes == std::fs::read(wav_path(rc, u32::from(memory))).unwrap(),
        "{n}: {} differs from the RC-5 file",
        file.display()
    );
    bytes
}

#[test]
fn ac_tascam_track_file_is_the_rc5_file_at_its_path() {
    let mut e = Env::new();
    add_noisy(&mut e, first_beat_tempo(1200.0, Some(1200.0), 120.0));
    let rc = e.rc5("rc5");
    let drive = e.tascam("drive");
    // FLAC mix, MP3, mono, 48 kHz, and a set first beat.
    for (memory, n) in [401, 403, 404, 405, 411].into_iter().enumerate() {
        tascam_equals_rc5(&e, n, memory as u8 + 1, &rc, &drive);
    }
    let album = format!("MUSIC/backing/{BAND}");
    assert_eq!(
        files(&drive),
        [
            TRACK_401.to_string(),
            format!("{album}/Export Tests/High Rate.wav"),
            format!("{album}/Export Tests/Mono Backing.wav"),
            format!("{album}/Export Tests/Plain MP3.wav"),
            format!("{album}/First Beat/Noisy Intro.wav"),
        ]
    );
    let recorded = exports_of(&e, 401);
    assert_eq!(
        recorded.rc5.map(|r| r.memory),
        Some(1),
        "the RC-5 entry stays"
    );
    assert_eq!(recorded.tascam.map(|t| t.path).as_deref(), Some(TRACK_401));
    // The audio before the set first beat is left out.
    let (_, l, r) = read_wav(&drive.join(format!("{album}/First Beat/Noisy Intro.wav")));
    assert_lead_then_audio(&l, &r, &noisy_original(&e), 52920, 22050);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_tascam_track_slow_count_in_is_the_rc5_one() {
    let mut e = Env::new();
    let rc = e.rc5("rc5");
    let drive = e.tascam("drive");
    let normal = tascam_equals_rc5(&e, 401, 1, &rc, &drive);
    e.slow(401, true);
    e.before = tree(&e.repo);
    let slow = tascam_equals_rc5(&e, 401, 1, &rc, &drive);
    assert!(slow.len() > normal.len(), "the slow switch applies");
    assert_eq!(files(&drive), [TRACK_401]);
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_tascam_track_without_number_album_or_band_and_names_valid_on_fat() {
    let mut e = Env::new();
    set_text(&mut e, 401, "album", ""); // it has the number 3
    set_text(&mut e, 404, "band", "");
    set_text(&mut e, 409, "album", "Who?: A/B"); // band "AC/DC*", title "Live: A/B?", number 5
    let drive = e.tascam("drive");
    for n in [401, 403, 404, 409] {
        e.export_track(n, &drive);
    }
    let want = [
        "MUSIC/backing/AC_DC_/Who__ A_B/05 - Live_ A_B_.wav".to_string(),
        format!("MUSIC/backing/{BAND}/Export Tests/Plain MP3.wav"),
        format!("MUSIC/backing/{BAND}/Stem Mix.wav"),
        "MUSIC/backing/Unknown band/Export Tests/Mono Backing.wav".to_string(),
    ];
    assert_eq!(files(&drive), want);
    for path in tree(&drive).into_keys() {
        assert!(
            path == "MUSIC" || path == "MUSIC/backing" || path.starts_with("MUSIC/backing/"),
            "{path}"
        );
        for part in path.split('/') {
            assert!(
                !part.contains(|c: char| c.is_control() || "\\:*?\"<>|".contains(c))
                    && !part.ends_with(['.', ' ']),
                "not valid on FAT: {path}"
            );
        }
    }
    // Nothing was written beside the drive.
    assert!(tree(&e.home).into_keys().all(|p| p.starts_with("drive")));
    e.repo_unchanged_except_exports();
}

#[test]
fn ac_tascam_track_drive_chosen_by_a_loop_is_used_after_a_restart() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let drive = e.tascam("drive");
    e.export_loop(401, &drive);
    assert_eq!(e.picker.starts().len(), 1);

    e.restart();
    assert_eq!(e.info(401).tascam_dir.as_deref(), drive.to_str());
    assert_eq!(e.export_track(401, &drive), drive.join(TRACK_401));
    assert!(e.picker.starts().is_empty(), "no dialog for the track");

    // The drive is gone: the dialog opens again, and the new drive is remembered.
    std::fs::remove_dir_all(&drive).unwrap();
    assert_eq!(e.info(401).tascam_dir, None);
    let other = e.tascam("other");
    e.export_track(401, &other);
    let starts = e.picker.starts();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].0, DialogKind::ExportTascam);
    assert_eq!(e.info(401).tascam_dir.as_deref(), other.to_str());
    assert!(!drive.exists());
}

#[test]
fn ac_tascam_track_drive_chosen_here_is_used_by_a_loop_after_a_restart() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let drive = e.tascam("drive");
    e.export_track(401, &drive);
    assert_eq!(e.picker.starts().len(), 1);

    e.restart();
    e.export_loop(401, &drive);
    assert!(e.picker.starts().is_empty(), "no dialog for the loop");

    // The drive is gone: the dialog opens (here it is cancelled) and nothing is created.
    std::fs::remove_dir_all(&drive).unwrap();
    assert_eq!(e.prepare(401, TargetReq::Tascam).unwrap(), None);
    let starts = e.picker.starts();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].0, DialogKind::ExportTascam);
    assert!(!drive.exists());
}

#[test]
fn ac_tascam_track_folder_without_music_in_capitals_is_refused_and_untouched() {
    let e = Env::new();
    let lower = e.folder("lower");
    std::fs::create_dir(lower.join("music")).unwrap();
    let none = e.folder("none");
    std::fs::write(none.join("keep.txt"), b"mine").unwrap();
    for base in [lower, none] {
        let before = tree(&base);
        e.answer(&TargetReq::Tascam, &base);
        assert_eq!(
            e.prepare(401, TargetReq::Tascam).unwrap_err(),
            format!(
                "No MUSIC folder (all capitals) in {}: is the Tascam mounted?",
                base.display()
            )
        );
        assert!(tree(&base) == before, "{} changed", base.display());
        assert_eq!(e.settings().get().tascam_dir, None);
        assert!(e.export.snapshot().is_none());
    }
    e.repo_unchanged();
}

#[test]
fn ac_tascam_track_overwrite_needs_confirmation() {
    let e = Env::new();
    let drive = e.tascam("drive");
    let file = drive.join(TRACK_401);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"old").unwrap();
    let before = tree(&drive);
    e.answer(&TargetReq::Tascam, &drive);
    let plan = e.prepare(401, TargetReq::Tascam).unwrap().unwrap();
    assert!(plan.exists);
    assert_eq!(
        plan.path,
        file.display().to_string(),
        "the question names it"
    );
    // "No": nothing is started; and a start without the confirmation is refused.
    assert!(tree(&drive) == before);
    assert!(e
        .start(&plan.token, false)
        .unwrap_err()
        .contains("already exists"));
    assert!(tree(&drive) == before);
    e.repo_unchanged();
    // "Yes".
    assert_eq!(e.export_track(401, &drive), file);
    read_wav(&file);
}

/// A drive with only `MUSIC`, and one where the band's folder is there already, with a file in it.
fn drives_without_and_with_band(e: &Env) -> [PathBuf; 2] {
    let empty = e.tascam("empty");
    let used = e.tascam("used");
    let band = used.join("MUSIC/backing").join(BAND);
    std::fs::create_dir_all(&band).unwrap();
    std::fs::write(band.join("keep.wav"), b"mine").unwrap();
    [empty, used]
}

#[test]
fn ac_tascam_track_cancel_leaves_the_drive_as_it_was() {
    let e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    for drive in drives_without_and_with_band(&e) {
        let before = tree(&drive);
        // The first drive is remembered and still there: forget it, so that the dialog opens.
        let _ = std::fs::remove_file(&e.settings_file);
        e.answer(&TargetReq::Tascam, &drive);
        let plan = e.prepare(401, TargetReq::Tascam).unwrap().unwrap();
        assert!(Path::new(&plan.path).starts_with(&drive), "{plan:?}");
        let snap = e.start(&plan.token, false).unwrap();
        assert_eq!(snap.phase, ExportPhase::Writing);
        std::thread::sleep(Duration::from_millis(200));
        assert!(tree(&drive) != before, "the export is under way");
        assert!(e.export.cancel(&snap.job).is_some());
        assert_eq!(e.wait().phase, ExportPhase::Cancelled);
        assert!(tree(&drive) == before, "{} changed", drive.display());
    }
    e.repo_unchanged();
}

#[test]
fn ac_tascam_track_failing_ffmpeg_leaves_the_drive_as_it_was() {
    let e = Env::new();
    let fake = e.home.join("ffmpeg");
    // The decoder writes some audio, then dies.
    script(&fake, &format!("case \"$*\" in *pipe:1*) head -c 200000 /dev/zero; echo 'bad audio' >&2; exit 1;; esac\nexec {} \"$@\"", real_ffmpeg().display()));
    let e = Env {
        export: ExportState::new(Box::new(move || Tools {
            ffmpeg: Some(fake.clone()),
            ..real_tools()
        })),
        ..e
    };
    for drive in drives_without_and_with_band(&e) {
        let before = tree(&drive);
        let _ = std::fs::remove_file(&e.settings_file);
        let (_, s) = e.export(401, TargetReq::Tascam, &drive);
        assert_eq!(s.phase, ExportPhase::Failed, "{s:?}");
        assert!(
            s.message.as_deref().unwrap_or("").contains("bad audio"),
            "{s:?}"
        );
        assert!(tree(&drive) == before, "{} changed", drive.display());
    }
    e.repo_unchanged();
}

#[test]
fn ac_tascam_track_read_only_music_is_left_as_it_was() {
    if is_root() {
        eprintln!("skipped: running as root");
        return;
    }
    let e = Env::new();
    let drive = e.tascam("drive");
    let music = drive.join("MUSIC");
    std::fs::set_permissions(&music, std::fs::Permissions::from_mode(0o555)).unwrap();
    let before = tree(&drive);
    e.answer(&TargetReq::Tascam, &drive);
    let plan = e.prepare(401, TargetReq::Tascam).unwrap().unwrap();
    let result = e.start(&plan.token, false);
    std::fs::set_permissions(&music, std::fs::Permissions::from_mode(0o755)).unwrap();
    let err = result.unwrap_err();
    assert!(err.starts_with("Cannot write to "), "{err}");
    assert!(tree(&drive) == before);
    e.repo_unchanged();
}

#[test]
fn ac_tascam_track_second_of_the_album_and_a_clash_of_names() {
    let mut e = Env::new();
    set_text(&mut e, 403, "position", 4);
    let drive = e.tascam("drive");
    let first = e.export_track(401, &drive);
    let bytes = std::fs::read(&first).unwrap();
    let second = e.export_track(403, &drive);
    assert_eq!(second.parent(), first.parent(), "the same folder");
    assert_eq!(second.file_name().unwrap(), "04 - Plain MP3.wav");
    assert!(std::fs::read(&first).unwrap() == bytes, "the first changed");
    assert_eq!(files(&drive).len(), 2);

    // Another track with the first one's band, album, number and title asks first.
    let p = track_json(&e, 403);
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["title"] = "Stem Mix".into();
    v["position"] = 3.into();
    std::fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let plan = e.prepare(403, TargetReq::Tascam).unwrap().unwrap();
    assert!(plan.exists);
    assert_eq!(plan.path, first.display().to_string());
    assert!(std::fs::read(&first).unwrap() == bytes);
}

#[test]
fn ac_tascam_track_is_recorded_and_a_loop_export_leaves_the_record_alone() {
    let mut e = Env::new();
    bar2_loop(&mut e, 401, false);
    let drive = e.tascam("drive");
    let repo = Repository::new(&e.repo);
    let revision = repo.load_record(&id(401)).unwrap().revision;

    // A loop export of a track that was never exported records nothing.
    e.export_loop(401, &drive);
    assert_eq!(exports_of(&e, 401), Default::default());

    e.before = tree(&e.repo);
    e.export_track(401, &drive);
    let recorded = exports_of(&e, 401);
    let tascam = recorded.tascam.clone().expect("a record");
    assert_eq!(tascam.path, TRACK_401, "relative to the drive");
    assert!(!tascam.at.is_empty());
    assert_eq!(e.info(401).last, recorded);
    assert_eq!(repo.load_record(&id(401)).unwrap().revision, revision);
    e.repo_unchanged_except_exports();
    let changed: Vec<String> = tree(&e.repo)
        .into_iter()
        .filter(|(k, v)| e.before[k] != *v)
        .map(|(k, _)| k)
        .collect();
    assert_eq!(changed, [format!("tracks/{}/track.json", id(401))]);

    // Another loop export: `track.json` stays byte for byte.
    let json = std::fs::read(track_json(&e, 401)).unwrap();
    e.export_loop(401, &drive);
    assert!(std::fs::read(track_json(&e, 401)).unwrap() == json);
}

#[test]
fn ac_tascam_track_hostile_names_and_numbers() {
    use serde_json::Value;
    let mut e = Env::new();
    let drive = e.tascam("drive");
    let fallback = id(401);
    let long_band = "B".repeat(200);
    let long_album = "é".repeat(100);
    let long_title = "\u{1F3B8}".repeat(40);
    let long_path = format!(
        "{}/{}/09 - {}",
        "B".repeat(75),
        "é".repeat(37),
        "\u{1F3B8}".repeat(18)
    );
    let id_path = format!("Unknown band/{fallback}");
    // (band, album, title, number, the path below MUSIC/backing without ".wav")
    let cases: Vec<(&str, &str, &str, Value, &str)> = vec![
        // Diacritics, composed and decomposed, are kept as they are. 0 is no number (1..9999).
        (
            "Mot\u{f6}rhead",
            "\u{dc}ber",
            "Se\u{f1}or",
            0.into(),
            "Mot\u{f6}rhead/\u{dc}ber/Se\u{f1}or",
        ),
        (
            "Moto\u{308}rhead",
            "U\u{308}ber",
            "Sen\u{303}or",
            10.into(),
            "Moto\u{308}rhead/U\u{308}ber/10 - Sen\u{303}or",
        ),
        (
            "\u{1F941} Band",
            "Live \u{1F525}",
            "\u{1F3B8} Solo",
            100.into(),
            "\u{1F941} Band/Live \u{1F525}/100 - \u{1F3B8} Solo",
        ),
        (&long_band, &long_album, &long_title, 9.into(), &long_path),
        ("???", "***", "|||", 1.into(), "___/___/01 - ___"),
        // Only dots and spaces: no band, no album (so no number), no title.
        (" . . ", "...", " .. ", 7.into(), &id_path),
        ("CON", "nul", "Lpt1.x", 2.into(), "CON_/nul_/02 - Lpt1_.x"),
        ("..", "..", "..\\..\\x", Value::Null, "Unknown band/_.._x"),
        ("", "", "Nothing", Value::Null, "Unknown band/Nothing"),
    ];
    let mut want = Vec::new();
    for (band, album, title, number, path) in cases {
        set_text(&mut e, 401, "band", band);
        set_text(&mut e, 401, "album", album);
        set_text(&mut e, 401, "title", title);
        set_text(&mut e, 401, "position", number);
        let want_file = format!("MUSIC/backing/{path}.wav");
        let file = e.export_track(401, &drive);
        assert_eq!(file, drive.join(&want_file), "{band:?} {album:?} {title:?}");
        read_wav(&file);
        assert_eq!(
            exports_of(&e, 401).tascam.map(|t| t.path),
            Some(want_file.clone())
        );
        want.push(want_file);
    }
    want.sort();
    let mut got = files(&drive);
    got.sort();
    assert_eq!(got, want, "nothing else, and no part file, is left");
    for path in tree(&drive).into_keys() {
        for part in path.split('/') {
            assert!(part.encode_utf16().count() <= 255 && part != ".." && !part.is_empty());
        }
    }
    assert!(tree(&e.home).into_keys().all(|p| p.starts_with("drive")));
}

#[test]
fn ac_tascam_track_existing_folders_in_another_case_and_files_in_the_way() {
    let e = Env::new();
    let drive = e.tascam("drive");
    let album = drive.join("MUSIC/BACKING/the example band/EXPORT TESTS");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::write(album.join("keep.wav"), b"mine").unwrap();
    assert_eq!(e.export_track(401, &drive), album.join("03 - Stem Mix.wav"));
    assert_eq!(std::fs::read(album.join("keep.wav")).unwrap(), b"mine");
    assert_eq!(files(&drive).len(), 2);
    assert_eq!(tree(&drive).len(), 6, "no second folder in another case");

    // A file where a folder is needed, or a folder where the file goes: refused, nothing changes.
    let band = format!("MUSIC/backing/{BAND}");
    for (name, path, is_dir) in [
        ("backing-is-a-file", "MUSIC/backing".to_string(), false),
        ("band-is-a-file", band.clone(), false),
        ("album-is-a-file", format!("{band}/Export Tests"), false),
        ("target-is-a-folder", TRACK_401.to_string(), true),
    ] {
        let drive = e.tascam(name);
        let p = drive.join(path);
        if is_dir {
            std::fs::create_dir_all(&p).unwrap();
        } else {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"mine").unwrap();
        }
        let before = tree(&drive);
        let _ = std::fs::remove_file(&e.settings_file);
        e.answer(&TargetReq::Tascam, &drive);
        let err = e.prepare(401, TargetReq::Tascam).unwrap_err();
        assert!(err.contains("folder"), "{name}: {err}");
        assert!(tree(&drive) == before, "{name} changed");
    }
}

#[test]
fn ac_tascam_track_music_as_a_file_and_the_repository_are_refused() {
    let mut e = Env::new();
    let file = e.folder("music-file");
    std::fs::write(file.join("MUSIC"), b"mine").unwrap();
    let inside = e.repo.join("drive");
    std::fs::create_dir_all(inside.join("MUSIC")).unwrap();
    std::fs::create_dir(e.repo.join("MUSIC")).unwrap();
    e.before = tree(&e.repo);
    let no_music = format!(
        "No MUSIC folder (all capitals) in {}: is the Tascam mounted?",
        file.display()
    );
    let in_repo = "Cannot export into the repository folder".to_string();
    for (base, why) in [
        (file.clone(), no_music),
        (e.repo.clone(), in_repo.clone()),
        (inside, in_repo),
    ] {
        e.answer(&TargetReq::Tascam, &base);
        assert_eq!(e.prepare(401, TargetReq::Tascam).unwrap_err(), why);
        assert_eq!(e.settings().get().tascam_dir, None);
    }
    assert_eq!(std::fs::read(file.join("MUSIC")).unwrap(), b"mine");
    e.repo_unchanged();
}

#[test]
fn ac_tascam_track_drive_removed_before_or_during_the_export() {
    let e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    // Removed between the plan and the start: `MUSIC` is not made again.
    let drive = e.tascam("drive");
    e.answer(&TargetReq::Tascam, &drive);
    let plan = e.prepare(401, TargetReq::Tascam).unwrap().unwrap();
    std::fs::remove_dir_all(&drive).unwrap();
    let err = e.start(&plan.token, false).unwrap_err();
    assert!(err.contains("not an existing folder"), "{err}");
    assert!(!drive.exists());
    // Removed while the file is written: the job fails and nothing comes back.
    let drive = e.tascam("other");
    let _ = std::fs::remove_file(&e.settings_file);
    e.answer(&TargetReq::Tascam, &drive);
    let plan = e.prepare(401, TargetReq::Tascam).unwrap().unwrap();
    e.start(&plan.token, false).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    std::fs::remove_dir_all(&drive).unwrap();
    let s = e.wait();
    assert_eq!(s.phase, ExportPhase::Failed, "{s:?}");
    assert!(!drive.exists());
    e.repo_unchanged();
}

#[test]
fn ac_tascam_track_cancel_while_replacing_keeps_the_old_file() {
    let e = Env::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let drive = e.tascam("drive");
    let file = drive.join(TRACK_401);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"old").unwrap();
    let before = tree(&drive);
    e.answer(&TargetReq::Tascam, &drive);
    let plan = e.prepare(401, TargetReq::Tascam).unwrap().unwrap();
    let snap = e.start(&plan.token, true).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert!(e.export.cancel(&snap.job).is_some());
    assert_eq!(e.wait().phase, ExportPhase::Cancelled);
    assert!(tree(&drive) == before);
    e.repo_unchanged();
}
