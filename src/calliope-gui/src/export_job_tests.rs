use super::*;
use crate::export_rules::export_source;
use crate::loop_cut::LoopCut;
use crate::metronome::Click;
use crate::repository::Repository;
use crate::tempo_map::{SectionMeta, Segment};
use crate::tempo_store::{FileTempoStore, TempoStore};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::atomic::AtomicUsize;

type Events = Arc<Mutex<Vec<ExportEvent>>>;

fn map(start_ms: f64, bpm: f64) -> TempoMap {
    TempoMap {
        beats_per_bar: 4,
        segments: vec![Segment {
            start_ms,
            bpm,
            detected_ms: None,
            on_beat: false,
            meta: SectionMeta::default(),
            found_ms: None,
        }],
    }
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

/// Every file (bytes) and folder under `dir`, by relative path.
fn snapshot(dir: &Path) -> BTreeMap<String, Option<Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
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
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn real_tools() -> Tools {
    Tools::discover(&std::env::var_os("PATH").unwrap_or_default())
}

struct Rig {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    dest: PathBuf,
    before: BTreeMap<String, Option<Vec<u8>>>,
    state: ExportState,
    finished: Arc<Mutex<Vec<Finished>>>,
}

impl Rig {
    fn new() -> Self {
        Self::with(ExportState::new(Box::new(real_tools)))
    }

    fn with(state: ExportState) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/library-export"),
            &repo,
        );
        let dest = tmp.path().join("dest");
        std::fs::create_dir(&dest).unwrap();
        let before = snapshot(&repo);
        Rig {
            _tmp: tmp,
            repo,
            dest,
            before,
            state,
            finished: Arc::default(),
        }
    }

    fn id(n: u32) -> String {
        format!("0199c0a0-0000-7000-8000-000000000{n}")
    }

    /// A base with a `ROLAND` folder in a fresh sub folder.
    fn rc5(&self, name: &str) -> PathBuf {
        let b = self.dest.join(name);
        std::fs::create_dir_all(b.join("ROLAND")).unwrap();
        b
    }

    fn plan(
        &self,
        n: u32,
        kind: ExportKind,
        memory: Option<u8>,
        chosen: &Path,
    ) -> Result<ExportPlan, String> {
        self.plan_track(n, kind, memory, None, chosen)
    }

    fn plan_track(
        &self,
        n: u32,
        kind: ExportKind,
        memory: Option<u8>,
        rc500_track: Option<u8>,
        chosen: &Path,
    ) -> Result<ExportPlan, String> {
        let r = Repository::new(&self.repo);
        let t = r.load_record(&Self::id(n)).unwrap();
        let dir = r.tracks_dir().join(&t.id);
        let src = dir.join(export_source(&t).unwrap().file);
        let tempo = FileTempoStore.load(&t.id, &dir).unwrap();
        self.state.plan(PlanInput {
            track: &t,
            track_dir: dir.clone(),
            source: src,
            kind,
            memory,
            rc500_track,
            chosen,
            repo_root: &self.repo,
            tempo: &tempo,
        })
    }

    fn tempo(&self, n: u32) -> TempoMap {
        let dir = Repository::new(&self.repo).tracks_dir().join(Self::id(n));
        FileTempoStore.load("t", &dir).unwrap()
    }

    fn start(
        &self,
        token: &str,
        overwrite: bool,
        tempo: &TempoMap,
    ) -> (Result<ExportSnapshot, String>, Events, Arc<AtomicUsize>) {
        self.start_with(token, overwrite, tempo, false)
    }

    fn start_with(
        &self,
        token: &str,
        overwrite: bool,
        tempo: &TempoMap,
        slow: bool,
    ) -> (Result<ExportSnapshot, String>, Events, Arc<AtomicUsize>) {
        let events: Events = Arc::default();
        let e2 = events.clone();
        let done = Arc::new(AtomicUsize::new(0));
        let d2 = done.clone();
        let fin = self.finished.clone();
        let r = self.state.start(
            token,
            overwrite,
            tempo,
            slow,
            Arc::new(move |ev| e2.lock().unwrap().push(ev)),
            Box::new(move |f| {
                d2.fetch_add(1, Ordering::SeqCst);
                fin.lock().unwrap().push(f.clone());
                Recorded {
                    root: "the-root".into(),
                    records: Vec::new(),
                    info_error: Some("info trouble".into()),
                }
            }),
        );
        (r, events, done)
    }

    fn run(
        &self,
        n: u32,
        kind: ExportKind,
        memory: Option<u8>,
        base: &Path,
    ) -> (ExportSnapshot, Events, Arc<AtomicUsize>) {
        let plan = self.plan(n, kind, memory, base).unwrap();
        let (r, ev, done) = self.start(&plan.token, plan.exists, &self.tempo(n));
        r.unwrap();
        (wait_terminal(&self.state), ev, done)
    }

    fn assert_repo_untouched(&self) {
        assert!(
            snapshot(&self.repo) == self.before,
            "the repository changed"
        );
    }
}

fn wait_terminal(state: &ExportState) -> ExportSnapshot {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let s = state.snapshot().unwrap();
        if !matches!(s.phase, ExportPhase::Writing | ExportPhase::Finishing) {
            return s;
        }
        assert!(Instant::now() < end, "export did not finish: {s:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_event(ev: &Events) {
    let end = Instant::now() + Duration::from_secs(20);
    while ev.lock().unwrap().is_empty() {
        assert!(Instant::now() < end, "no event");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn parts(dir: &Path) -> Vec<String> {
    snapshot(dir)
        .into_keys()
        .filter(|k| k.ends_with(".part"))
        .collect()
}

fn wav_samples(p: &Path) -> (Vec<u8>, Vec<f32>) {
    let b = std::fs::read(p).unwrap();
    let s = b[44..]
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    (b[..44].to_vec(), s)
}

fn is_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("Uid:"))
                .map(|l| l.split_whitespace().nth(1) == Some("0"))
        })
        .unwrap_or(false)
}

fn tags_of(p: &Path) -> BTreeMap<String, String> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format_tags:stream_tags",
            "-of",
            "json",
        ])
        .arg(p)
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut m = BTreeMap::new();
    for t in [&v["format"]["tags"], &v["streams"][0]["tags"]] {
        for (k, val) in t.as_object().cloned().unwrap_or_default() {
            m.insert(k.to_lowercase(), val.as_str().unwrap().to_string());
        }
    }
    m
}

#[test]
fn rc5_writes_the_memory_file() {
    let rig = Rig::new();
    let base = rig.rc5("rc5");
    assert_eq!(rig.state.rc5_quick(), None);
    let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
    assert_eq!(plan.base, base.to_string_lossy());
    assert_eq!(rig.state.rc5_quick(), None, "a plan sets nothing");
    let (s, ev, done) = rig.run(401, ExportKind::Rc5, Some(7), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(rig.state.rc5_quick(), Some(base.clone()));
    let target = base.join("ROLAND/WAVE/007_1/007_1.WAV");
    assert_eq!(s.path, target.display().to_string());
    let (head, samples) = wav_samples(&target);
    assert_eq!(&head[..4], b"RIFF");
    assert_eq!(&head[8..16], b"WAVEfmt ");
    assert_eq!(u16::from_le_bytes([head[20], head[21]]), 3);
    assert_eq!(u16::from_le_bytes([head[22], head[23]]), 2);
    assert_eq!(u32::from_le_bytes(head[24..28].try_into().unwrap()), 44100);
    assert_eq!(&head[36..40], b"data");
    assert_eq!(samples.len() as u64, (176400 + 176400) * 2);
    assert_eq!(std::fs::metadata(&target).unwrap().len(), 44 + 352800 * 8);
    assert!(base.join("ROLAND/WAVE").is_dir() && base.join("ROLAND/WAVE/007_1").is_dir());
    assert!(parts(&base).is_empty());
    assert_eq!(done.load(Ordering::SeqCst), 1);
    let ev = ev.lock().unwrap();
    assert!(
        matches!(ev.first(), Some(ExportEvent::Writing { .. })),
        "{ev:?}"
    );
    assert!(ev.contains(&ExportEvent::Finishing), "{ev:?}");
    // The hook got the target, kind and memory; what it returned is in the event and snapshot.
    assert_eq!(
        *rig.finished.lock().unwrap(),
        vec![Finished {
            id: Rig::id(401),
            kind: ExportKind::Rc5,
            memory: Some(7),
            track: None,
            path: target.clone(),
            base: base.clone()
        }]
    );
    assert!(
        matches!(ev.last(), Some(ExportEvent::Done { root, records, info_error, .. })
            if root == "the-root" && records.is_empty() && info_error.as_deref() == Some("info trouble")),
        "{ev:?}"
    );
    assert_eq!(s.info_error.as_deref(), Some("info trouble"));
    assert_eq!(s.progress, 1.0);
    rig.assert_repo_untouched();
}

#[test]
fn set_first_beat_export_is_shorter_and_progress_reaches_one() {
    let rig = Rig::new();
    let base = rig.rc5("rc5");
    let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
    let mut tempo = rig.tempo(401);
    tempo.segments[0].start_ms = 500.0;
    tempo.segments[0].found_ms = Some(500.0);
    let (r, _ev, _done) = rig.start(&plan.token, plan.exists, &tempo);
    r.unwrap();
    let s = wait_terminal(&rig.state);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(s.progress, 1.0);
    let (_, samples) = wav_samples(&base.join("ROLAND/WAVE/007_1/007_1.WAV"));
    assert_eq!(samples.len() as u64, (176400 + 176400 - 22050) * 2);
}

#[test]
fn rc5_refusals_write_nothing() {
    let rig = Rig::new();
    let check = |base: &Path, want: String| {
        let before = snapshot(base);
        let e = rig.plan(401, ExportKind::Rc5, Some(7), base).unwrap_err();
        assert_eq!(e, want);
        assert!(snapshot(base) == before);
    };
    let plain = rig.dest.join("plain");
    std::fs::create_dir(&plain).unwrap();
    check(
        &plain,
        format!(
            "No ROLAND folder in {}: is the RC-5 mounted?",
            plain.display()
        ),
    );
    let gone = rig.dest.join("gone");
    assert_eq!(
        rig.plan(401, ExportKind::Rc5, Some(7), &gone).unwrap_err(),
        format!("{} is not an existing folder", gone.display())
    );
    assert!(!gone.exists());
    let wave_file = rig.rc5("wavefile");
    std::fs::write(wave_file.join("ROLAND/WAVE"), b"x").unwrap();
    check(
        &wave_file,
        format!(
            "{} is not a folder",
            wave_file.join("ROLAND/WAVE").display()
        ),
    );
    let folder = rig.rc5("folder");
    std::fs::create_dir_all(folder.join("ROLAND/WAVE/007_1/007_1.WAV")).unwrap();
    check(
        &folder,
        format!(
            "{} is a folder",
            folder.join("ROLAND/WAVE/007_1/007_1.WAV").display()
        ),
    );
    let inside = rig.repo.join("inside");
    std::fs::create_dir_all(inside.join("ROLAND")).unwrap();
    check(&inside, "Cannot export into the repository folder".into());
    std::fs::remove_dir_all(&inside).unwrap();
    rig.assert_repo_untouched();
}

#[test]
fn overwrite_rules() {
    let rig = Rig::new();
    let base = rig.rc5("rc5");
    let dir = base.join("ROLAND/WAVE/007_1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("007_1.WAV"), b"old").unwrap();
    std::fs::write(dir.join("notes.txt"), b"keep me").unwrap();
    let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
    assert!(plan.exists);
    let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
    assert!(r.unwrap_err().ends_with("007_1.WAV already exists"));
    assert_eq!(std::fs::read(dir.join("007_1.WAV")).unwrap(), b"old");
    assert!(parts(&base).is_empty());
    let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
    let (r, _, _) = rig.start(&plan.token, true, &rig.tempo(401));
    r.unwrap();
    assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Done);
    assert_eq!(
        std::fs::metadata(dir.join("007_1.WAV")).unwrap().len(),
        44 + 352800 * 8
    );
    assert_eq!(std::fs::read(dir.join("notes.txt")).unwrap(), b"keep me");
    assert!(parts(&base).is_empty());
    rig.assert_repo_untouched();
}

#[test]
fn mp3_and_ogg_names_and_tags() {
    let rig = Rig::new();
    let (s, _, _) = rig.run(401, ExportKind::Mp3, None, &rig.dest);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let mp3 = rig.dest.join("The Example Band - Stem Mix.mp3");
    assert!(mp3.is_file());
    let t = tags_of(&mp3);
    assert_eq!(t["title"], "Stem Mix");
    assert_eq!(t["track"], "3");
    assert_eq!(t["date"], "2021");
    assert_eq!(rig.state.rc5_quick(), None, "MP3 sets no quick folder");
    let (s, _, _) = rig.run(409, ExportKind::Ogg, None, &rig.dest);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let ogg = rig.dest.join("AC_DC_ - Live_ A_B_.ogg");
    assert!(ogg.is_file());
    let t = tags_of(&ogg);
    assert_eq!(t["title"], "Live: A/B?");
    assert_eq!(t["artist"], "AC/DC*");
    assert!(
        !t.contains_key("track") && !t.contains_key("tracknumber"),
        "{t:?}"
    );
    assert!(parts(&rig.dest).is_empty());
    rig.assert_repo_untouched();
}

#[test]
fn cancel_leaves_nothing() {
    let rig = Rig {
        state: ExportState::new(Box::new(real_tools)).with_pace(5.0),
        ..Rig::new()
    };
    // No WAVE yet: both folders are ours and go again.
    let base = rig.rc5("fresh");
    let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
    let (r, ev, done) = rig.start(&plan.token, false, &rig.tempo(401));
    let job = r.unwrap().job;
    wait_event(&ev);
    assert!(base.join("ROLAND/WAVE/007_1").is_dir());
    assert_eq!(rig.state.cancel(&job).unwrap().job, job);
    let s = wait_terminal(&rig.state);
    assert_eq!(s.phase, ExportPhase::Cancelled);
    assert!(!base.join("ROLAND/WAVE").exists());
    assert!(base.join("ROLAND").is_dir());
    assert_eq!(rig.state.rc5_quick(), None, "a cancelled job sets nothing");
    assert!(ev.lock().unwrap().contains(&ExportEvent::Cancelled));
    assert_eq!(done.load(Ordering::SeqCst), 0);
    assert!(rig.finished.lock().unwrap().is_empty());
    // An existing WAVE stays.
    let base = rig.rc5("kept");
    std::fs::create_dir_all(base.join("ROLAND/WAVE")).unwrap();
    let plan = rig.plan(401, ExportKind::Rc5, Some(8), &base).unwrap();
    let (r, ev, _) = rig.start(&plan.token, false, &rig.tempo(401));
    let job = r.unwrap().job;
    wait_event(&ev);
    rig.state.cancel(&job);
    assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Cancelled);
    assert!(base.join("ROLAND/WAVE").is_dir());
    assert!(!base.join("ROLAND/WAVE/008_1").exists());
    assert!(parts(&base).is_empty());
    // RC-500 track 2: only its own folder goes, WAVE and track 1 stay.
    let base = rig.rc5("kept500");
    std::fs::create_dir_all(base.join("ROLAND/WAVE/008_1")).unwrap();
    std::fs::write(base.join("ROLAND/WAVE/008_1/008_1.WAV"), b"one").unwrap();
    let plan = rig
        .plan_track(401, ExportKind::Rc500, Some(8), Some(2), &base)
        .unwrap();
    let (r, ev, _) = rig.start(&plan.token, false, &rig.tempo(401));
    let job = r.unwrap().job;
    wait_event(&ev);
    assert!(base.join("ROLAND/WAVE/008_2").is_dir());
    rig.state.cancel(&job);
    assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Cancelled);
    assert!(!base.join("ROLAND/WAVE/008_2").exists());
    assert_eq!(
        std::fs::read(base.join("ROLAND/WAVE/008_1/008_1.WAV")).unwrap(),
        b"one"
    );
    assert!(parts(&base).is_empty() && parts(&base.join("ROLAND/WAVE/008_1")).is_empty());
    assert_eq!(rig.state.quick_dir(ExportKind::Rc500), None);
    // Cancelling a finished or unknown job changes nothing.
    assert!(rig.state.cancel("nope").is_none());
    assert_eq!(
        rig.state.cancel(&job).unwrap().phase,
        ExportPhase::Cancelled
    );
    rig.assert_repo_untouched();
}

#[test]
fn failure_leaves_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new();
    if !is_root() {
        let base = rig.rc5("ro");
        let roland = base.join("ROLAND");
        std::fs::set_permissions(&roland, std::fs::Permissions::from_mode(0o555)).unwrap();
        let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
        let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
        std::fs::set_permissions(&roland, std::fs::Permissions::from_mode(0o755)).unwrap();
        let e = r.unwrap_err();
        assert!(
            e.starts_with("Cannot write to ") && e.contains("Permission denied"),
            "{e}"
        );
        assert!(!roland.join("WAVE").exists());
        // RC-500: WAVE exists but cannot take the new folder.
        let base = rig.rc5("ro500");
        let wave = base.join("ROLAND/WAVE");
        std::fs::create_dir_all(&wave).unwrap();
        std::fs::set_permissions(&wave, std::fs::Permissions::from_mode(0o555)).unwrap();
        let plan = rig
            .plan_track(401, ExportKind::Rc500, Some(7), Some(2), &base)
            .unwrap();
        let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
        std::fs::set_permissions(&wave, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(r.unwrap_err().contains("Permission denied"));
        assert!(snapshot(&wave).is_empty());
        // An MP3 folder that cannot be written.
        let ro = rig.dest.join("ro-mp3");
        std::fs::create_dir(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        let plan = rig.plan(401, ExportKind::Mp3, None, &ro).unwrap();
        let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(r.unwrap_err().contains("Permission denied"));
        assert!(snapshot(&ro).is_empty());
    }
    // An encoder that dies half way.
    let fake = rig.dest.join("ffmpeg-fake");
    let real = real_tools().ffmpeg.unwrap();
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\ncase \"$*\" in *pipe:0*) head -c 200000 >/dev/null; echo 'disk is full' >&2; exit 1;; esac\nexec {} \"$@\"\n",
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let fake2 = fake.clone();
    let state = ExportState::new(Box::new(move || Tools {
        ffmpeg: Some(fake2.clone()),
        ..real_tools()
    }));
    let rig2 = Rig {
        state,
        ..Rig::new()
    };
    let out = rig2.dest.join("out");
    std::fs::create_dir(&out).unwrap();
    let (s, ev, done) = rig2.run(401, ExportKind::Mp3, None, &out);
    assert_eq!(s.phase, ExportPhase::Failed);
    assert_eq!(s.message.as_deref(), Some("Cannot encode: disk is full"));
    assert!(
        matches!(ev.lock().unwrap().last(), Some(ExportEvent::Failed { message }) if message.contains("disk is full"))
    );
    assert_eq!(done.load(Ordering::SeqCst), 0);
    assert!(snapshot(&out).is_empty());
    // A failed job and a refused start leave an earlier quick folder as it was.
    let kept = rig2.rc5("kept");
    rig2.state.set_rc5_quick(kept.clone());
    assert_eq!(rig2.state.rc5_quick(), Some(kept.clone()));
    let gone = rig2.rc5("gone");
    let plan = rig2.plan(401, ExportKind::Rc5, Some(7), &gone).unwrap();
    std::fs::remove_dir(gone.join("ROLAND")).unwrap();
    let (r, _, _) = rig2.start(&plan.token, false, &rig2.tempo(401));
    assert!(r.unwrap_err().contains("No ROLAND folder"));
    assert_eq!(rig2.state.rc5_quick(), Some(kept));
    rig.assert_repo_untouched();
    rig2.assert_repo_untouched();
}

#[test]
fn rc500_writes_its_track_folder() {
    let rig = Rig::new();
    let a = rig.rc5("a");
    let b = rig.rc5("b");
    // Track 1 is the RC-5's file, byte for byte.
    let (s, _, _) = rig.run(401, ExportKind::Rc5, Some(7), &a);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    let plan = rig
        .plan_track(401, ExportKind::Rc500, Some(7), Some(1), &b)
        .unwrap();
    assert_eq!(
        plan.path,
        b.join("ROLAND/WAVE/007_1/007_1.WAV").display().to_string()
    );
    let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
    r.unwrap();
    assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Done);
    assert_eq!(
        std::fs::read(a.join("ROLAND/WAVE/007_1/007_1.WAV")).unwrap(),
        std::fs::read(b.join("ROLAND/WAVE/007_1/007_1.WAV")).unwrap()
    );
    assert_eq!(rig.state.quick_dir(ExportKind::Rc500), Some(b.clone()));
    assert_eq!(rig.state.quick_dir(ExportKind::Rc5), Some(a.clone()));
    // Track 2 touches nothing else.
    std::fs::create_dir_all(b.join("ROLAND/DATA")).unwrap();
    std::fs::write(b.join("ROLAND/DATA/x"), b"data").unwrap();
    let before = snapshot(&b);
    let plan = rig
        .plan_track(401, ExportKind::Rc500, Some(7), Some(2), &b)
        .unwrap();
    assert!(!plan.exists);
    let planned = rig.state.planned(&plan.token).unwrap();
    assert_eq!(
        (planned.kind, planned.memory, planned.track),
        (ExportKind::Rc500, Some(7), Some(2))
    );
    let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
    r.unwrap();
    assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Done);
    let after = snapshot(&b);
    let new: Vec<_> = after.keys().filter(|k| !before.contains_key(*k)).collect();
    assert_eq!(new, ["ROLAND/WAVE/007_2", "ROLAND/WAVE/007_2/007_2.WAV"]);
    assert!(
        before.iter().all(|(k, v)| after[k] == *v),
        "old files changed"
    );
    assert_eq!(
        rig.finished
            .lock()
            .unwrap()
            .last()
            .map(|f| (f.kind, f.memory, f.track)),
        Some((ExportKind::Rc500, Some(7), Some(2)))
    );
    // The two quick folders are separate, in both directions.
    let fresh = Rig::new();
    let c = fresh.rc5("c");
    fresh.run(401, ExportKind::Rc500, Some(1), &c);
    assert_eq!(fresh.state.quick_dir(ExportKind::Rc500), Some(c.clone()));
    assert_eq!(fresh.state.quick_dir(ExportKind::Rc5), None);
    // An existing target needs `overwrite`.
    let t = b.join("ROLAND/WAVE/007_2/007_2.WAV");
    let bytes = std::fs::read(&t).unwrap();
    let plan = rig
        .plan_track(401, ExportKind::Rc500, Some(7), Some(2), &b)
        .unwrap();
    assert!(plan.exists);
    let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
    assert!(r.unwrap_err().ends_with("already exists"));
    assert_eq!(std::fs::read(&t).unwrap(), bytes);
    rig.assert_repo_untouched();
    fresh.assert_repo_untouched();
}

#[test]
fn rc5_quick_does_not_set_rc500() {
    let rig = Rig::new();
    let a = rig.rc5("a");
    rig.run(401, ExportKind::Rc5, Some(7), &a);
    assert_eq!(rig.state.quick_dir(ExportKind::Rc500), None);
    rig.state.set_quick_dir(ExportKind::Rc500, a.clone());
    assert_eq!(rig.state.quick_dir(ExportKind::Rc500), Some(a));
    assert_eq!(rig.state.quick_dir(ExportKind::Mp3), None);
}

#[test]
fn check_rc5_base_reasons() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join("ROLAND")).unwrap();
    let reason = |b: &Path| check_rc5_base(b, &repo).unwrap_err().0;
    assert_eq!(reason(&tmp.path().join("missing")), "not-folder");
    let file = tmp.path().join("file");
    std::fs::write(&file, b"x").unwrap();
    assert_eq!(reason(&file), "not-folder");
    let bare = tmp.path().join("bare");
    std::fs::create_dir(&bare).unwrap();
    let (r, m) = check_rc5_base(&bare, &repo).unwrap_err();
    assert_eq!(r, "no-roland");
    assert_eq!(
        m,
        format!(
            "No ROLAND folder in {}: is the RC-5 mounted?",
            bare.display()
        )
    );
    assert_eq!(reason(&repo), "inside-repo");
    let (r, m) = check_looper_base(ExportKind::Rc500, &bare, &repo).unwrap_err();
    assert_eq!(r, "no-roland");
    assert_eq!(
        m,
        format!(
            "No ROLAND folder in {}: is the RC-500 mounted?",
            bare.display()
        )
    );
    for kind in [ExportKind::Rc5, ExportKind::Rc500] {
        assert_eq!(
            check_looper_base(kind, &tmp.path().join("missing"), &repo)
                .unwrap_err()
                .0,
            "not-folder"
        );
        assert_eq!(
            check_looper_base(kind, &repo, &repo).unwrap_err().0,
            "inside-repo"
        );
    }
    let ok = tmp.path().join("ok");
    std::fs::create_dir_all(ok.join("ROLAND")).unwrap();
    assert!(check_rc5_base(&ok, &repo).is_ok());
    assert!(check_looper_base(ExportKind::Rc500, &ok, &repo).is_ok());
}

#[test]
fn one_at_a_time_and_stale_tokens() {
    let rig = Rig {
        state: ExportState::new(Box::new(real_tools)).with_pace(5.0),
        ..Rig::new()
    };
    let a = rig.rc5("a");
    let b = rig.rc5("b");
    assert_eq!(
        rig.start("x99", false, &rig.tempo(401)).0.unwrap_err(),
        STALE_MESSAGE
    );
    let plan = rig.plan(401, ExportKind::Rc5, Some(1), &a).unwrap();
    let (r, ev, _) = rig.start(&plan.token, false, &rig.tempo(401));
    let job = r.unwrap().job;
    wait_event(&ev);
    assert_eq!(
        rig.plan(401, ExportKind::Rc5, Some(2), &b).unwrap_err(),
        BUSY_MESSAGE
    );
    // The token is used up.
    assert_eq!(
        rig.start(&plan.token, false, &rig.tempo(401))
            .0
            .unwrap_err(),
        STALE_MESSAGE
    );
    rig.state.cancel(&job);
    wait_terminal(&rig.state);
    // A newer plan replaces an older one.
    let p1 = rig.plan(401, ExportKind::Rc5, Some(1), &a).unwrap();
    let p2 = rig.plan(401, ExportKind::Rc5, Some(2), &a).unwrap();
    assert_eq!(
        rig.start(&p1.token, false, &rig.tempo(401)).0.unwrap_err(),
        STALE_MESSAGE
    );
    let _ = p2;
    rig.assert_repo_untouched();
}

#[test]
fn no_tempo_is_refused_and_the_map_at_start_is_used() {
    let rig = Rig::new();
    let base = rig.rc5("rc5");
    assert_eq!(
        rig.plan(410, ExportKind::Rc5, Some(7), &base).unwrap_err(),
        NO_TEMPO_REASON
    );
    assert!(snapshot(&base).len() == 1);
    let plan = rig.plan(406, ExportKind::Rc5, Some(7), &base).unwrap();
    let before = snapshot(&base);
    let (r, _, _) = rig.start(&plan.token, false, &TempoMap::default());
    assert_eq!(r.unwrap_err(), NO_TEMPO_REASON);
    assert!(snapshot(&base) == before);
    // The first beat moved since the plan: 500 ms -> 1500 ms.
    let plan = rig.plan(406, ExportKind::Rc5, Some(7), &base).unwrap();
    let (r, _, _) = rig.start(&plan.token, false, &map(1500.0, 120.0));
    r.unwrap();
    assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Done);
    let (_, s) = wav_samples(&base.join("ROLAND/WAVE/007_1/007_1.WAV"));
    let click = Click::new(44100).samples().to_vec();
    let left: Vec<f32> = s.chunks_exact(2).map(|f| f[0]).collect();
    // 88200 frames of silence, then the ticks from 88200 + 66150 (1500 ms), not 88200 + 22050.
    assert_eq!(&left[154350..154350 + click.len()], &click[..]);
    assert!(left[..110250 + click.len()].iter().all(|&v| v == 0.0));
    assert_eq!(s.len(), 352800 * 2);
    rig.assert_repo_untouched();
}

#[test]
fn slow_count_in_job_writes_double_silence_and_spacing() {
    let rig = Rig::new();
    let base = rig.rc5("rc5");
    let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
    let (r, _, _) = rig.start_with(&plan.token, false, &rig.tempo(401), true);
    r.unwrap();
    assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Done);
    let (_, s) = wav_samples(&base.join("ROLAND/WAVE/007_1/007_1.WAV"));
    // 401 is 120 BPM, 4 s long: 4 s of silence + 4 s of count-in + the original.
    assert_eq!(s.len(), (352800 + 176400) * 2);
    let click = Click::new(44100).samples().to_vec();
    let left: Vec<f32> = s.chunks_exact(2).map(|f| f[0]).collect();
    assert!(left[..176400].iter().all(|&v| v == 0.0), "silence first");
    for t in [0, 44100, 88200, 110250, 132300, 154350] {
        let t = 176400 + t;
        assert_eq!(&left[t..t + click.len()], &click[..], "tick at {t}");
    }
    assert!(left[176400 + 44100 + click.len()..176400 + 88200]
        .iter()
        .all(|&v| v == 0.0));
    rig.assert_repo_untouched();
}

#[test]
fn shutdown_mid_export() {
    let rig = Rig {
        state: ExportState::new(Box::new(real_tools)).with_pace(5.0),
        ..Rig::new()
    };
    assert!(
        rig.state.shutdown(Duration::from_millis(10)),
        "nothing running"
    );
    let base = rig.rc5("rc5");
    let plan = rig.plan(401, ExportKind::Rc5, Some(7), &base).unwrap();
    let (r, ev, _) = rig.start(&plan.token, false, &rig.tempo(401));
    r.unwrap();
    wait_event(&ev);
    assert!(rig.state.shutdown(Duration::from_secs(2)));
    assert!(parts(&base).is_empty());
    assert!(!base.join("ROLAND/WAVE").exists());
    assert_eq!(rig.state.snapshot().unwrap().phase, ExportPhase::Cancelled);
    rig.assert_repo_untouched();
}

#[test]
fn require_checks_tools_and_encoders() {
    let none = ExportState::new(Box::new(Tools::default));
    assert_eq!(none.require(ExportKind::Rc5).unwrap_err(), TOOLS_MESSAGE);
    let rig = Rig::new();
    assert!(rig.state.require(ExportKind::Mp3).is_ok());
    assert!(rig.state.require(ExportKind::Ogg).is_ok());
    // A fake ffmpeg without encoders.
    use std::os::unix::fs::PermissionsExt;
    let fake = rig.dest.join("ffmpeg");
    std::fs::write(&fake, "#!/bin/sh\necho ' A..... aac AAC'\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let f2 = fake.clone();
    let st = ExportState::new(Box::new(move || Tools {
        ffmpeg: Some(f2.clone()),
        ..real_tools()
    }));
    assert!(st.require(ExportKind::Rc5).is_ok());
    assert_eq!(
        st.require(ExportKind::Mp3).unwrap_err(),
        "Your ffmpeg has no MP3 encoder (libmp3lame): install an ffmpeg build that includes it"
    );
    assert!(st
        .require(ExportKind::Ogg)
        .unwrap_err()
        .contains("Ogg Vorbis encoder (libvorbis)"));
}

// ---- the Tascam (gui-loop-export-tascam) ----

const LOOP_NAME: &str = "Stem Mix - The Example Band - loop 2.wav";

impl Rig {
    /// A drive with a `MUSIC` folder and a recording of its own.
    fn tascam(&self, name: &str) -> PathBuf {
        let b = self.dest.join(name);
        std::fs::create_dir_all(b.join("MUSIC")).unwrap();
        std::fs::write(b.join("MUSIC/TASCAM_0001.wav"), b"recorded").unwrap();
        b
    }

    /// Loop 2 of track 401 (its mix, 4 s long), from 0.25 s on.
    fn take(&self, frames: u64, count_in: bool) -> LoopTake {
        let r = Repository::new(&self.repo);
        let t = r.load_record(&Self::id(401)).unwrap();
        let file = r
            .tracks_dir()
            .join(&t.id)
            .join(export_source(&t).unwrap().file);
        LoopTake {
            id: t.id,
            number: 2,
            source: "mix".into(),
            file,
            cut: LoopCut {
                from: 11025,
                frames,
                to_end: false,
                count_in: count_in.then(|| crate::metronome::count_in_plan(120.0, 44100)),
            },
        }
    }

    fn plan_loop(&self, take: LoopTake, chosen: &Path) -> Result<ExportPlan, String> {
        let r = Repository::new(&self.repo);
        let t = r.load_record(&take.id).unwrap();
        self.state.plan_loop(LoopPlanInput {
            track_dir: r.tracks_dir().join(&t.id),
            track: &t,
            take,
            chosen,
            repo_root: &self.repo,
        })
    }

    /// As the command does it: no tempo map, no slow count-in.
    fn start_loop(
        &self,
        token: &str,
        overwrite: bool,
    ) -> (Result<ExportSnapshot, String>, Events, Arc<AtomicUsize>) {
        self.start(token, overwrite, &TempoMap::default())
    }

    fn run_loop(&self, take: LoopTake, base: &Path) -> ExportSnapshot {
        let plan = self.plan_loop(take, base).unwrap();
        self.start_loop(&plan.token, plan.exists).0.unwrap();
        wait_terminal(&self.state)
    }
}

#[test]
fn tascam_writes_the_loop_file() {
    let rig = Rig::new();
    let base = rig.tascam("drive");
    let before = snapshot(&base);
    let target = base.join("MUSIC/practice").join(LOOP_NAME);
    let plan = rig.plan_loop(rig.take(88200, false), &base).unwrap();
    assert_eq!(plan.path, target.display().to_string());
    assert_eq!(plan.base, base.to_string_lossy());
    assert!(!plan.exists);
    assert!(snapshot(&base) == before, "a plan creates nothing");
    let (r, _, done) = rig.start_loop(&plan.token, false);
    assert_eq!(r.unwrap().target, ExportKind::TascamLoop);
    let s = wait_terminal(&rig.state);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    assert_eq!(done.load(Ordering::SeqCst), 1);
    assert_eq!(
        *rig.finished.lock().unwrap(),
        vec![Finished {
            id: Rig::id(401),
            kind: ExportKind::TascamLoop,
            memory: None,
            track: None,
            path: target.clone(),
            base: base.clone()
        }]
    );
    let (head, plain) = wav_samples(&target);
    assert_eq!(u16::from_le_bytes([head[20], head[21]]), 3);
    assert_eq!(u32::from_le_bytes(head[24..28].try_into().unwrap()), 44100);
    assert_eq!(plain.len(), 88200 * 2);
    let mut after = snapshot(&base);
    assert!(after.remove("MUSIC/practice").is_some());
    assert!(after
        .remove(&format!("MUSIC/practice/{LOOP_NAME}"))
        .is_some());
    assert!(after == before, "other files changed");
    assert_eq!(rig.state.quick_dir(ExportKind::Rc5), None);
    assert_eq!(rig.state.quick_dir(ExportKind::Rc500), None);

    // The target exists now: only `overwrite` replaces it, here with a count-in in front.
    let bytes = std::fs::read(&target).unwrap();
    let plan = rig.plan_loop(rig.take(88200, true), &base).unwrap();
    assert!(plan.exists);
    let (r, _, _) = rig.start_loop(&plan.token, false);
    assert!(r.unwrap_err().ends_with("already exists"));
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    assert_eq!(
        rig.run_loop(rig.take(88200, true), &base).phase,
        ExportPhase::Done
    );
    let (_, counted) = wav_samples(&target);
    assert_eq!(counted.len(), (88200 + 88200) * 2);
    assert_eq!(&counted[88200 * 2..], &plain[..]);
    assert!(parts(&base).is_empty());
    rig.assert_repo_untouched();
}

const TRACK_PATH: &str = "MUSIC/backing/The Example Band/Export Tests/03 - Stem Mix.wav";

#[test]
fn tascam_writes_the_track_file() {
    let rig = Rig::new();
    let rows = [
        (401, TRACK_PATH),
        // Mono, and without a number.
        (
            404,
            "MUSIC/backing/The Example Band/Export Tests/Mono Backing.wav",
        ),
    ];
    for (n, path) in rows {
        for slow in [false, true] {
            let base = rig.tascam(&format!("track-{n}-{slow}"));
            let target = base.join(path);
            let before = snapshot(&base);
            let quick = (
                rig.state.quick_dir(ExportKind::Rc5),
                rig.state.quick_dir(ExportKind::Rc500),
            );
            let export = |overwrite: bool| {
                let plan = rig.plan(n, ExportKind::Tascam, None, &base).unwrap();
                assert_eq!(plan.path, target.display().to_string());
                assert_eq!(plan.base, base.to_string_lossy());
                let started = rig
                    .start_with(&plan.token, overwrite, &rig.tempo(n), slow)
                    .0;
                (plan.exists, started)
            };
            let (exists, started) = export(false);
            assert!(!exists);
            assert_eq!(started.unwrap().target, ExportKind::Tascam);
            let s = wait_terminal(&rig.state);
            assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
            assert_eq!(
                rig.finished.lock().unwrap().pop(),
                Some(Finished {
                    id: Rig::id(n),
                    kind: ExportKind::Tascam,
                    memory: None,
                    track: None,
                    path: target.clone(),
                    base: base.clone()
                })
            );
            assert_eq!(
                (
                    rig.state.quick_dir(ExportKind::Rc5),
                    rig.state.quick_dir(ExportKind::Rc500),
                ),
                quick,
                "no quick folder is set"
            );
            assert_eq!(rig.state.quick_dir(ExportKind::Tascam), None);
            assert!(parts(&base).is_empty());
            let mut after = snapshot(&base);
            for made in Path::new(path).ancestors() {
                let made = made.to_str().unwrap();
                if made != "MUSIC" && !made.is_empty() {
                    assert!(after.remove(made).is_some(), "{made}");
                }
            }
            assert!(after == before, "other files changed");

            // The same bytes as the RC-5 export of the track.
            let rc5 = rig.rc5(&format!("rc5-{n}-{slow}"));
            let plan = rig.plan(n, ExportKind::Rc5, Some(1), &rc5).unwrap();
            rig.start_with(&plan.token, false, &rig.tempo(n), slow)
                .0
                .unwrap();
            assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Done);
            let bytes = std::fs::read(&target).unwrap();
            assert!(
                bytes == std::fs::read(rc5.join("ROLAND/WAVE/001_1/001_1.WAV")).unwrap(),
                "track {n} slow {slow}"
            );

            // The file exists now: refused without `overwrite`, and nothing changes.
            let done = snapshot(&base);
            let (exists, started) = export(false);
            assert!(exists);
            assert!(started.unwrap_err().ends_with("already exists"));
            assert!(snapshot(&base) == done);
            export(true).1.unwrap();
            assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Done);
            assert!(snapshot(&base) == done);
            rig.finished.lock().unwrap().clear();
        }
    }
    rig.assert_repo_untouched();
}

#[test]
fn tascam_cancel_and_failure_leave_the_drive_as_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let paced = Rig {
        state: ExportState::new(Box::new(real_tools)).with_pace(5.0),
        ..Rig::new()
    };
    let fake = paced.dest.join("ffmpeg-fake");
    std::fs::write(&fake, "#!/bin/sh\necho 'bad data' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let failing = Rig {
        state: ExportState::new(Box::new(move || Tools {
            ffmpeg: Some(fake.clone()),
            ..real_tools()
        })),
        ..Rig::new()
    };
    // Without `practice` (the job makes it) and with another case of it (used and kept).
    for (name, existing) in [("fresh", None), ("kept", Some("MUSIC/PRACTICE"))] {
        for (rig, cancel) in [(&paced, true), (&failing, false)] {
            let base = rig.tascam(&format!("{name}-{cancel}"));
            if let Some(dir) = existing {
                std::fs::create_dir(base.join(dir)).unwrap();
                std::fs::write(base.join(dir).join("old.wav"), b"old").unwrap();
            }
            let before = snapshot(&base);
            let folder = base.join(existing.unwrap_or("MUSIC/practice"));
            let plan = rig.plan_loop(rig.take(88200, false), &base).unwrap();
            assert_eq!(plan.path, folder.join(LOOP_NAME).display().to_string());
            let (r, ev, done) = rig.start_loop(&plan.token, false);
            let job = r.unwrap().job;
            if cancel {
                wait_event(&ev);
                assert_eq!(parts(&folder).len(), 1);
                rig.state.cancel(&job);
                assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Cancelled);
            } else {
                let s = wait_terminal(&rig.state);
                assert_eq!(s.phase, ExportPhase::Failed);
                assert!(s.message.unwrap().ends_with(": bad data"));
            }
            assert_eq!(done.load(Ordering::SeqCst), 0);
            assert!(snapshot(&base) == before, "{name} cancel={cancel}");
        }
    }

    // The track kind: three folders to make, or the band's one there already, or content that
    // somebody else puts into a new folder while the job runs.
    let band = "MUSIC/backing/The Example Band";
    let cases = [
        ("new", true),
        ("new", false),
        ("band", true),
        ("band", false),
        ("other", true),
    ];
    for (name, cancel) in cases {
        let rig = if cancel { &paced } else { &failing };
        let base = rig.tascam(&format!("track-{name}-{cancel}"));
        if name == "band" {
            std::fs::create_dir_all(base.join(band)).unwrap();
        }
        let mut before = snapshot(&base);
        let plan = rig.plan(401, ExportKind::Tascam, None, &base).unwrap();
        assert_eq!(plan.path, base.join(TRACK_PATH).display().to_string());
        let (r, ev, done) = rig.start(&plan.token, false, &rig.tempo(401));
        let job = r.unwrap().job;
        if cancel {
            wait_event(&ev);
            let album = base.join(TRACK_PATH).parent().unwrap().to_path_buf();
            assert_eq!(parts(&album).len(), 1);
            if name == "other" {
                std::fs::write(base.join(band).join("note.txt"), b"mine").unwrap();
                before.insert("MUSIC/backing".into(), None);
                before.insert(band.into(), None);
                before.insert(format!("{band}/note.txt"), Some(b"mine".to_vec()));
            }
            rig.state.cancel(&job);
            assert_eq!(wait_terminal(&rig.state).phase, ExportPhase::Cancelled);
        } else {
            let s = wait_terminal(&rig.state);
            assert_eq!(s.phase, ExportPhase::Failed);
            assert!(s.message.unwrap().ends_with(": bad data"));
        }
        assert_eq!(done.load(Ordering::SeqCst), 0);
        assert!(snapshot(&base) == before, "{name} cancel={cancel}");
    }

    // A source that ends before the loop does; up to 100 ms short is accepted when the loop ends
    // with the track, and nowhere else.
    let rig = Rig::new();
    let base = rig.tascam("short");
    let before = snapshot(&base);
    let past_end = 176_400 - 11_025 + 4410;
    let to_end = |frames| {
        let mut t = rig.take(frames, false);
        t.cut.to_end = true;
        t
    };
    let s = rig.run_loop(rig.take(past_end - 4410 + 1, false), &base);
    assert_eq!(s.phase, ExportPhase::Failed, "one frame short: {s:?}");
    assert!(snapshot(&base) == before);
    let s = rig.run_loop(to_end(past_end + 1), &base);
    assert_eq!(s.phase, ExportPhase::Failed);
    let file = rig.take(1, false).file;
    assert_eq!(
        s.message,
        Some(format!(
            "{} ended before the end of the loop",
            file.file_name().unwrap().to_string_lossy()
        ))
    );
    assert!(snapshot(&base) == before);
    let s = rig.run_loop(to_end(past_end), &base);
    assert_eq!(s.phase, ExportPhase::Done, "{s:?}");
    rig.assert_repo_untouched();
}

#[test]
fn check_tascam_base_reasons_and_refused_plans() {
    let rig = Rig::new();
    let reason = |b: &Path| check_tascam_base(b, &rig.repo).unwrap_err().0;
    assert_eq!(reason(&rig.dest.join("missing")), "not-folder");
    let bare = rig.dest.join("bare");
    std::fs::create_dir_all(bare.join("music")).unwrap();
    assert_eq!(
        check_tascam_base(&bare, &rig.repo).unwrap_err(),
        (
            "no-music",
            format!(
                "No MUSIC folder (all capitals) in {}: is the Tascam mounted?",
                bare.display()
            )
        )
    );
    let ok = rig.tascam("ok");
    assert!(check_tascam_base(&ok, &rig.repo).is_ok());

    let inside = rig.repo.join("inside");
    std::fs::create_dir_all(inside.join("MUSIC")).unwrap();
    assert_eq!(reason(&inside), "inside-repo");
    std::fs::remove_dir_all(&inside).unwrap();
    // Outside `dest`: the snapshots below do not follow links.
    let linked = rig._tmp.path().join("linked");
    std::fs::create_dir_all(linked.join("MUSIC")).unwrap();
    std::os::unix::fs::symlink(&rig.repo, linked.join("MUSIC/practice")).unwrap();
    assert_eq!(reason(&linked), "inside-repo");

    let a_file = rig.tascam("a-file");
    std::fs::write(a_file.join("MUSIC/practice"), b"x").unwrap();
    let a_folder = rig.tascam("a-folder");
    std::fs::create_dir_all(a_folder.join("MUSIC/practice").join(LOOP_NAME)).unwrap();
    for (base, end) in [
        (&bare, "is the Tascam mounted?"),
        (&linked, "Cannot export into the repository folder"),
        (&a_file, "practice is not a folder"),
        (&a_folder, "loop 2.wav is a folder"),
    ] {
        let before = snapshot(&rig.dest);
        let e = rig.plan_loop(rig.take(88200, false), base).unwrap_err();
        assert!(e.ends_with(end), "{e}");
        assert!(snapshot(&rig.dest) == before);
    }

    // The same for a whole track, further down.
    let a_file = rig.tascam("backing-a-file");
    std::fs::write(a_file.join("MUSIC/backing"), b"x").unwrap();
    let a_folder = rig.tascam("target-a-folder");
    std::fs::create_dir_all(a_folder.join(TRACK_PATH)).unwrap();
    let linked = rig._tmp.path().join("linked-band");
    std::fs::create_dir_all(linked.join("MUSIC/backing")).unwrap();
    std::os::unix::fs::symlink(&rig.repo, linked.join("MUSIC/backing/The Example Band")).unwrap();
    for (base, end) in [
        (&bare, "is the Tascam mounted?"),
        (&linked, "Cannot export into the repository folder"),
        (&a_file, "backing is not a folder"),
        (&a_folder, "03 - Stem Mix.wav is a folder"),
    ] {
        let before = snapshot(&rig.dest);
        let e = rig.plan(401, ExportKind::Tascam, None, base).unwrap_err();
        assert!(e.ends_with(end), "{e}");
        assert!(snapshot(&rig.dest) == before);
    }
    rig.assert_repo_untouched();
}

#[test]
fn tascam_shares_the_one_slot_and_is_checked_again_at_start() {
    let rig = Rig {
        state: ExportState::new(Box::new(real_tools)).with_pace(5.0),
        ..Rig::new()
    };
    let rc5 = rig.rc5("rc5");
    let base = rig.tascam("drive");
    // An RC-5 job blocks the loop, and the other way round.
    let old = rig.plan_loop(rig.take(88200, false), &base).unwrap();
    rig.plan(401, ExportKind::Rc5, Some(1), &rc5).unwrap();
    assert_eq!(
        rig.start_loop(&old.token, false).0.unwrap_err(),
        STALE_MESSAGE
    );
    // The refused start dropped the pending plan.
    let plan = rig.plan(401, ExportKind::Rc5, Some(1), &rc5).unwrap();
    let (r, _, _) = rig.start(&plan.token, false, &rig.tempo(401));
    let job = r.unwrap().job;
    assert_eq!(
        rig.plan_loop(rig.take(88200, false), &base).unwrap_err(),
        BUSY_MESSAGE
    );
    rig.state.cancel(&job);
    wait_terminal(&rig.state);
    let plan = rig.plan_loop(rig.take(88200, false), &base).unwrap();
    let (r, _, _) = rig.start_loop(&plan.token, false);
    let job = r.unwrap().job;
    assert_eq!(
        rig.plan(401, ExportKind::Rc5, Some(1), &rc5).unwrap_err(),
        BUSY_MESSAGE
    );
    rig.state.cancel(&job);
    wait_terminal(&rig.state);

    // The drive lost `MUSIC` between plan and start: it is not made again.
    let plan = rig.plan_loop(rig.take(88200, false), &base).unwrap();
    std::fs::remove_dir_all(base.join("MUSIC")).unwrap();
    let (r, _, _) = rig.start_loop(&plan.token, false);
    assert!(r.unwrap_err().starts_with("No MUSIC folder"));
    assert!(snapshot(&base).is_empty());
    rig.assert_repo_untouched();
}
