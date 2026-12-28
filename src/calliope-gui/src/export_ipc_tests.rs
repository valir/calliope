use super::*;
use crate::export_job::{ExportPhase, ExportSnapshot};
use crate::loop_cut::LoopCut;
use crate::metronome::Click;
use crate::picker::ScriptedPicker;
use crate::tempo_store::FileTempoStore;
use crate::tools::Tools;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Rig {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    home: PathBuf,
    st: RepoState,
    picker: Arc<ScriptedPicker>,
    answers: PathBuf,
    settings: SettingsStore,
    export: ExportState,
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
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

impl Rig {
    fn new() -> Self {
        Self::with(ExportState::new(Box::new(real_tools)))
    }

    fn with(export: ExportState) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        copy_dir(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/library-export"),
            &repo,
        );
        let home = tmp.path().join("home");
        std::fs::create_dir(&home).unwrap();
        let answers = tmp.path().join("answers");
        std::fs::write(&answers, "").unwrap();
        let picker = Arc::new(ScriptedPicker::new(answers.clone()));
        let st = RepoState::new(repo.clone(), Box::new(picker.clone()));
        let settings = SettingsStore::open(tmp.path().join("settings.json"));
        Rig {
            _tmp: tmp,
            repo,
            home,
            st,
            picker,
            answers,
            settings,
            export,
        }
    }

    fn id(n: u32) -> String {
        format!("0199c0a0-0000-7000-8000-000000000{n}")
    }

    fn answer(&self, lines: &[String]) {
        std::fs::write(
            &self.answers,
            lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
        )
        .unwrap();
    }

    fn base(&self, name: &str) -> PathBuf {
        let b = self.home.join(name);
        std::fs::create_dir_all(b.join("ROLAND")).unwrap();
        b
    }

    fn info(&self, n: u32) -> ExportInfo {
        do_export_info(&self.st, &self.settings, &FileTempoStore, &Self::id(n)).unwrap()
    }

    fn slow(&self, n: u32, on: bool) -> Result<ExportInfo, String> {
        do_set_slow_count_in(&self.st, &self.settings, &FileTempoStore, &Self::id(n), on)
    }

    /// The left channel of the RC-5 WAV of `memory` in `base`.
    fn rc5_left(base: &Path, memory: u8) -> Vec<f32> {
        let b = std::fs::read(base.join(format!("ROLAND/WAVE/{memory:03}_1/{memory:03}_1.WAV")))
            .unwrap();
        b[44..]
            .chunks_exact(8)
            .map(|f| f32::from_le_bytes([f[0], f[1], f[2], f[3]]))
            .collect()
    }

    fn prepare(&self, n: u32, t: TargetReq) -> Result<Option<ExportPlan>, String> {
        do_prepare_export(
            &self.st,
            &self.settings,
            &self.export,
            &FileTempoStore,
            Some(self.home.clone()),
            &Self::id(n),
            t,
        )
    }

    fn rc5(memory: &str) -> TargetReq {
        Self::rc5_reuse(memory, None)
    }

    fn rc5_reuse(memory: &str, reuse: Option<&Path>) -> TargetReq {
        TargetReq::Rc5 {
            memory: memory.into(),
            reuse: reuse.map(|p| p.to_string_lossy().into_owned()),
        }
    }

    fn rc500(memory: &str, track: u8, reuse: Option<&Path>) -> TargetReq {
        TargetReq::Rc500 {
            memory: memory.into(),
            track,
            reuse: reuse.map(|p| p.to_string_lossy().into_owned()),
        }
    }

    fn start(&self, token: &str, overwrite: bool) -> Result<ExportSnapshot, String> {
        let sink: Sink = Arc::new(|_| {});
        let path = self.settings_path();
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

    fn settings_path(&self) -> PathBuf {
        self._tmp.path().join("settings.json")
    }

    fn wait(&self) -> ExportSnapshot {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let s = self.export.snapshot().unwrap();
            if !matches!(s.phase, ExportPhase::Writing | ExportPhase::Finishing) {
                return s;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn info_for_each_fixture() {
    let rig = Rig::new();
    let i = rig.info(401);
    assert!(i.available && i.reason.is_none());
    assert_eq!(i.source.as_deref(), Some("backings/backing.flac"));
    assert_eq!(
        i.count_in,
        Some(CountInInfo {
            bpm: 120.0,
            first_beat_ms: 0.0,
            slow: false,
            count_in_bpm: 120.0,
            lead_ms: 2000.0,
            silence_ms: 2000.0,
            skip_ms: 0.0
        })
    );
    assert_eq!(i.memory, 1);
    assert_eq!(
        rig.info(402).reason.as_deref(),
        Some("No mix saved yet: save one in the Editor")
    );
    assert!(
        !rig.info(402).available
            && rig.info(402).source.is_none()
            && rig.info(402).count_in.is_none()
    );
    let i = rig.info(403);
    assert!(i.available);
    assert_eq!(i.source.as_deref(), Some("backing.mp3"));
    assert!(rig.info(404).available);
    assert_eq!(
        rig.info(405).count_in,
        Some(CountInInfo {
            bpm: 100.0,
            first_beat_ms: 0.0,
            slow: false,
            count_in_bpm: 100.0,
            lead_ms: 2400.0,
            silence_ms: 2400.0,
            skip_ms: 0.0
        })
    );
    assert_eq!(rig.info(406).count_in.unwrap().first_beat_ms, 500.0);
    let i = rig.info(407);
    assert_eq!(
        i.count_in,
        Some(CountInInfo {
            bpm: 100.0,
            first_beat_ms: 3000.0,
            slow: false,
            count_in_bpm: 100.0,
            lead_ms: 2400.0,
            silence_ms: 2400.0,
            skip_ms: 0.0
        })
    );
    // A set first beat: the pane is told how much is left out.
    let dir = Repository::new(&rig.repo).tracks_dir().join(Rig::id(406));
    FileTempoStore
        .replace("t", &dir, &|m| {
            let mut m = m.clone();
            m.segments[0].found_ms = Some(500.0);
            Ok(m)
        })
        .unwrap();
    assert_eq!(rig.info(406).count_in.unwrap().skip_ms, 500.0);
    assert_eq!(
        rig.info(408).reason.as_deref(),
        Some("The saved mix (backings/backing.flac) is missing: save it again in the Editor")
    );
    assert!(rig.info(409).available);
    let i = rig.info(410);
    assert!(!i.available);
    assert_eq!(i.reason.as_deref(), Some(NO_TEMPO_REASON));
    assert_eq!(i.source.as_deref(), Some("backings/backing.flac"));
    assert!(i.count_in.is_none());
    assert!(do_export_info(&rig.st, &rig.settings, &FileTempoStore, "nope").is_err());
}

#[test]
fn prepare_refuses_no_tempo_and_no_backing_without_a_dialog() {
    let rig = Rig::new();
    let base = rig.base("rc5");
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    assert_eq!(
        rig.prepare(410, Rig::rc5("7")).unwrap_err(),
        NO_TEMPO_REASON
    );
    assert_eq!(
        rig.prepare(402, Rig::rc5("7")).unwrap_err(),
        "No mix saved yet: save one in the Editor"
    );
    assert!(rig.picker.starts().is_empty());
    assert!(!base.join("ROLAND/WAVE").exists());
}

#[test]
fn prepare_checks_before_the_dialog() {
    let rig = Rig::new();
    for bad in ["abc", "0", "100", ""] {
        assert_eq!(
            rig.prepare(401, Rig::rc5(bad)).unwrap_err(),
            "Enter a memory number from 1 to 99"
        );
    }
    assert!(rig.picker.starts().is_empty());
    // An ffmpeg that lists no encoders.
    use std::os::unix::fs::PermissionsExt;
    let fake = rig.home.join("ffmpeg");
    std::fs::write(&fake, "#!/bin/sh\necho ' A..... aac AAC'\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let f2 = fake.clone();
    let rig = Rig::with(ExportState::new(Box::new(move || Tools {
        ffmpeg: Some(f2.clone()),
        ..real_tools()
    })));
    let e = rig.prepare(401, TargetReq::Mp3).unwrap_err();
    assert!(e.contains("libmp3lame"), "{e}");
    assert!(rig
        .prepare(401, TargetReq::Ogg)
        .unwrap_err()
        .contains("libvorbis"));
    assert!(rig.picker.starts().is_empty());
    // No tools at all.
    let rig = Rig::with(ExportState::new(Box::new(Tools::default)));
    assert!(rig
        .prepare(401, Rig::rc5("1"))
        .unwrap_err()
        .starts_with("Install ffmpeg"));
    assert!(rig.picker.starts().is_empty());
}

#[test]
fn prepare_uses_and_remembers_folders() {
    let rig = Rig::new();
    let base = rig.base("rc5");
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    let plan = rig.prepare(401, Rig::rc5(" 7 ")).unwrap().unwrap();
    assert_eq!(
        plan.path,
        base.join("ROLAND/WAVE/007_1/007_1.WAV")
            .display()
            .to_string()
    );
    assert!(!plan.exists);
    assert_eq!(
        rig.picker.starts(),
        [(DialogKind::ExportRc5, Some(rig.home.clone()))]
    );
    assert_eq!(rig.settings.get().rc5_dir, Some(base.clone()));
    assert_eq!(rig.settings.get().export_dir, None);

    // Next time the dialog opens in the remembered base.
    let other = rig.base("other");
    rig.answer(&[format!("export-rc5 {}", other.display())]);
    rig.prepare(401, Rig::rc5("8")).unwrap().unwrap();
    assert_eq!(
        rig.picker.starts()[1],
        (DialogKind::ExportRc5, Some(base.clone()))
    );
    assert_eq!(rig.settings.get().rc5_dir, Some(other.clone()));

    // A missing remembered base: the dialog opens at home and the setting is kept.
    let moved = rig.home.join("moved");
    std::fs::rename(&other, &moved).unwrap();
    let plain = rig.home.join("plain");
    std::fs::create_dir(&plain).unwrap();
    rig.answer(&[format!("export-rc5 {}", plain.display())]);
    let e = rig.prepare(401, Rig::rc5("8")).unwrap_err();
    assert!(e.starts_with("No ROLAND folder in"), "{e}");
    assert_eq!(
        rig.picker.starts()[2],
        (DialogKind::ExportRc5, Some(rig.home.clone()))
    );
    // A refused base is not remembered; the old (missing) one stays.
    assert_eq!(rig.settings.get().rc5_dir, Some(other));

    // MP3: its own folder setting and dialog kind.
    let out = rig.home.join("out");
    std::fs::create_dir(&out).unwrap();
    rig.answer(&[
        format!("export-audio {}", out.display()),
        format!("export-audio {}", out.display()),
    ]);
    let plan = rig.prepare(401, TargetReq::Mp3).unwrap().unwrap();
    assert_eq!(
        plan.path,
        out.join("The Example Band - Stem Mix.mp3")
            .display()
            .to_string()
    );
    assert_eq!(
        rig.picker.starts()[3],
        (DialogKind::ExportAudio, Some(rig.home.clone()))
    );
    assert_eq!(rig.settings.get().export_dir, Some(out.clone()));
    rig.prepare(401, TargetReq::Ogg).unwrap().unwrap();
    assert_eq!(rig.picker.starts()[4], (DialogKind::ExportAudio, Some(out)));
    // After a restart.
    assert_eq!(
        SettingsStore::open(rig.settings_path()).get().rc5_dir,
        rig.settings.get().rc5_dir
    );
}

#[test]
fn dialog_cancel_is_none() {
    let rig = Rig::new();
    rig.answer(&["export-rc5 CANCEL".into(), "export-audio CANCEL".into()]);
    assert_eq!(rig.prepare(401, Rig::rc5("1")).unwrap(), None);
    assert_eq!(rig.prepare(401, TargetReq::Mp3).unwrap(), None);
    assert_eq!(rig.picker.starts().len(), 2);
    let s = rig.settings.get();
    assert!(s.rc5_dir.is_none() && s.export_dir.is_none() && s.rc5_memory.is_none());
}

#[test]
fn set_slow_count_in_changes_the_info_and_survives_a_restart() {
    let rig = Rig::new();
    let slow = rig.slow(401, true).unwrap();
    assert_eq!(
        slow.count_in,
        Some(CountInInfo {
            bpm: 120.0,
            first_beat_ms: 0.0,
            slow: true,
            count_in_bpm: 60.0,
            lead_ms: 4000.0,
            silence_ms: 4000.0,
            skip_ms: 0.0
        })
    );
    // A restart: a fresh RepoState on the same folder.
    let st = RepoState::new(rig.repo.clone(), Box::new(rig.picker.clone()));
    let again = do_export_info(&st, &rig.settings, &FileTempoStore, &Rig::id(401)).unwrap();
    assert_eq!(again, slow);
    assert!(
        !rig.info(405).count_in.unwrap().slow,
        "other tracks stay off"
    );
    let normal = rig.slow(401, false).unwrap().count_in.unwrap();
    assert_eq!(
        (
            normal.slow,
            normal.count_in_bpm,
            normal.lead_ms,
            normal.silence_ms
        ),
        (false, 120.0, 2000.0, 2000.0)
    );
    // Not exportable: the switch is still stored, the info says why.
    assert!(rig.slow(402, true).unwrap().count_in.is_none());
}

#[test]
fn set_slow_count_in_with_an_unknown_id_writes_nothing() {
    let rig = Rig::new();
    let before = std::fs::read(
        rig.repo
            .join("tracks")
            .join(Rig::id(401))
            .join("track.json"),
    );
    for id in ["nope", "../x", ""] {
        assert!(
            do_set_slow_count_in(&rig.st, &rig.settings, &FileTempoStore, id, true).is_err(),
            "{id}"
        );
    }
    assert!(!rig.repo.join("tracks").join("nope").exists());
    let after = std::fs::read(
        rig.repo
            .join("tracks")
            .join(Rig::id(401))
            .join("track.json"),
    );
    assert_eq!(before.unwrap(), after.unwrap());
}

#[test]
fn export_with_the_slow_switch_on_is_slow_and_the_flag_is_read_at_start() {
    let rig = Rig::new();
    let base = rig.base("rc5");
    rig.slow(401, true).unwrap();
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    let plan = rig.prepare(401, Rig::rc5("7")).unwrap().unwrap();
    rig.start(&plan.token, false).unwrap();
    assert_eq!(rig.wait().phase, ExportPhase::Done);
    let left = Rig::rc5_left(&base, 7);
    assert_eq!(left.len(), 352800 + 176400);
    assert!(left[..176400].iter().all(|&v| v == 0.0));
    let click = Click::new(44100).samples().to_vec();
    assert_eq!(
        &left[176400 + 44100..176400 + 44100 + click.len()],
        &click[..]
    );

    // Prepared with the switch off, switched on before the start: the file is slow.
    rig.slow(401, false).unwrap();
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    let plan = rig.prepare(401, Rig::rc5("8")).unwrap().unwrap();
    rig.slow(401, true).unwrap();
    rig.start(&plan.token, false).unwrap();
    assert_eq!(rig.wait().phase, ExportPhase::Done);
    assert_eq!(Rig::rc5_left(&base, 8).len(), 352800 + 176400);
}

#[test]
fn start_rereads_the_tempo() {
    let rig = Rig::new();
    let base = rig.base("rc5");
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    let plan = rig.prepare(406, Rig::rc5("7")).unwrap().unwrap();
    // The first beat moves between prepare and start (500 ms -> 1500 ms).
    let pj = rig
        .repo
        .join("tracks")
        .join(Rig::id(406))
        .join("player.json");
    std::fs::write(
        &pj,
        r#"{"schema_version": 6, "tempo": {"beats_per_bar": 4, "segments": [{"start_ms": 1500, "bpm": 120}]}}"#,
    )
    .unwrap();
    rig.start(&plan.token, false).unwrap();
    assert_eq!(rig.wait().phase, ExportPhase::Done);
    let b = std::fs::read(base.join("ROLAND/WAVE/007_1/007_1.WAV")).unwrap();
    let left: Vec<f32> = b[44..]
        .chunks_exact(8)
        .map(|f| f32::from_le_bytes([f[0], f[1], f[2], f[3]]))
        .collect();
    let click = Click::new(44100).samples().to_vec();
    // 88200 frames of silence, then the ticks from 88200 + 66150 (not 88200 + 22050).
    assert_eq!(&left[154350..154350 + click.len()], &click[..]);
    assert!(left[..110250 + click.len()].iter().all(|&v| v == 0.0));
    // Stale and emptied-map starts.
    assert_eq!(rig.start("x1", false).unwrap_err(), STALE_MESSAGE);
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    let plan = rig.prepare(406, Rig::rc5("8")).unwrap().unwrap();
    std::fs::write(&pj, r#"{"schema_version": 6}"#).unwrap();
    assert_eq!(rig.start(&plan.token, false).unwrap_err(), NO_TEMPO_REASON);
    assert!(!base.join("ROLAND/WAVE/008_1").exists());
}

#[test]
fn memory_is_remembered_after_done() {
    let rig = Rig::new();
    let base = rig.base("rc5");
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    let plan = rig.prepare(401, Rig::rc5("7")).unwrap().unwrap();
    assert_eq!(rig.settings.get().rc5_memory, None);
    rig.start(&plan.token, false).unwrap();
    assert_eq!(rig.wait().phase, ExportPhase::Done);
    // The settings file was written by the finished export (a second store reads it).
    let reopened = SettingsStore::open(rig.settings_path());
    assert_eq!(reopened.get().rc5_memory, Some(7));
    // The exported track now shows its recorded memory, any other one the next suggestion.
    assert_eq!(
        do_export_info(&rig.st, &reopened, &FileTempoStore, &Rig::id(401))
            .unwrap()
            .memory,
        7
    );
    assert_eq!(
        do_export_info(&rig.st, &reopened, &FileTempoStore, &Rig::id(403))
            .unwrap()
            .memory,
        8
    );
    reopened.set_rc5_memory(Some(99)).unwrap();
    assert_eq!(
        do_export_info(&rig.st, &reopened, &FileTempoStore, &Rig::id(401))
            .unwrap()
            .memory,
        7
    );
    assert_eq!(
        do_export_info(&rig.st, &reopened, &FileTempoStore, &Rig::id(403))
            .unwrap()
            .memory,
        99
    );

    // An MP3 export does not touch the memory.
    let out = rig.home.join("out");
    std::fs::create_dir(&out).unwrap();
    rig.answer(&[format!("export-audio {}", out.display())]);
    let plan = rig.prepare(403, TargetReq::Mp3).unwrap().unwrap();
    let ran = Arc::new(AtomicUsize::new(0));
    let r2 = ran.clone();
    do_start_export(
        &rig.st,
        &rig.export,
        &FileTempoStore,
        &plan.token,
        false,
        Arc::new(|_| {}),
        Box::new(move |_, _| {
            r2.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .unwrap();
    assert_eq!(rig.wait().phase, ExportPhase::Done);
    assert_eq!(ran.load(Ordering::SeqCst), 0);
    assert!(out.join("The Example Band - Plain MP3.mp3").is_file());
    // Its info was still recorded (the MP3 entry only).
    let ex = Repository::new(&rig.repo)
        .load_record(&Rig::id(403))
        .unwrap()
        .exports;
    assert!(ex.rc5.is_none() && ex.ogg.is_none());
    assert_eq!(
        ex.mp3.unwrap().path,
        out.join("The Example Band - Plain MP3.mp3")
            .display()
            .to_string()
    );
}

#[test]
fn start_uses_the_track_dir_of_the_plan_when_the_root_changed() {
    let rig = Rig::new();
    let out = rig.home.join("out2");
    std::fs::create_dir(&out).unwrap();
    rig.answer(&[format!("export-audio {}", out.display())]);
    let plan = rig.prepare(403, TargetReq::Mp3).unwrap().unwrap();
    let other = rig._tmp.path().join("other-root");
    std::fs::create_dir_all(&other).unwrap();
    *rig.st.lock() = other;
    rig.start(&plan.token, false).unwrap();
    assert_eq!(rig.wait().phase, ExportPhase::Done);
    assert!(out.join("The Example Band - Plain MP3.mp3").is_file());
    // The record went into the plan's repository, not the new root.
    let ex = Repository::new(&rig.repo)
        .load_record(&Rig::id(403))
        .unwrap()
        .exports;
    assert!(ex.mp3.is_some());
    assert!(!rig._tmp.path().join("other-root/tracks").exists());
}

impl Rig {
    fn exports(&self, n: u32) -> TrackExports {
        Repository::new(&self.repo)
            .load_record(&Self::id(n))
            .unwrap()
            .exports
    }

    fn export_to(&self, n: u32, t: TargetReq, dialog: &str, dir: &Path) -> ExportSnapshot {
        self.answer(&[format!("{dialog} {}", dir.display())]);
        let plan = self.prepare(n, t).unwrap().unwrap();
        self.start(&plan.token, plan.exists).unwrap();
        self.wait()
    }
}

#[test]
fn start_records_all_kinds_and_clears_the_other_holder() {
    let rig = Rig::new();
    let base = rig.base("rc5");
    let out = rig.home.join("out");
    std::fs::create_dir(&out).unwrap();
    assert_eq!(rig.info(401).last, TrackExports::default());
    let s = rig.export_to(401, Rig::rc5("7"), "export-rc5", &base);
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    let s = rig.export_to(401, TargetReq::Mp3, "export-audio", &out);
    assert_eq!(s.phase, ExportPhase::Done);
    rig.export_to(401, TargetReq::Ogg, "export-audio", &out);
    let ex = rig.exports(401);
    assert_eq!(ex.rc5.as_ref().map(|e| e.memory), Some(7));
    assert_eq!(
        ex.mp3.unwrap().path,
        out.join("The Example Band - Stem Mix.mp3")
            .display()
            .to_string()
    );
    assert_eq!(
        ex.ogg.unwrap().path,
        out.join("The Example Band - Stem Mix.ogg")
            .display()
            .to_string()
    );
    assert!(!ex.rc5.unwrap().at.is_empty());
    assert_eq!(rig.info(401).last.rc5.unwrap().memory, 7);

    // The Tascam: its path is relative to the drive, and only `exports` changes.
    let drive = rig.tascam("drive");
    let track_json = || -> (String, serde_json::Value) {
        let path = rig
            .repo
            .join("tracks")
            .join(Rig::id(401))
            .join("track.json");
        let mut v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("exports");
        let rec = Repository::new(&rig.repo)
            .load_record(&Rig::id(401))
            .unwrap();
        (rec.revision, v)
    };
    let before = track_json();
    let s = rig.export_to(401, TargetReq::Tascam, "export-tascam", &drive);
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    assert!(drive.join(TRACK_PATH).is_file());
    let entry = rig.exports(401).tascam.unwrap();
    assert_eq!(entry.path, TRACK_PATH);
    assert!(!entry.at.is_empty());
    assert_eq!(rig.info(401).last.tascam.unwrap(), entry);
    assert_eq!(track_json(), before);
    let ex = rig.exports(401);
    assert!(ex.rc5.is_some() && ex.mp3.is_some() && ex.ogg.is_some());

    // Another track to the same memory takes it over; the first keeps its MP3/OGG.
    let s = rig.export_to(403, Rig::rc5("7"), "export-rc5", &base);
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    assert_eq!(rig.exports(403).rc5.map(|e| e.memory), Some(7));
    let first = rig.exports(401);
    assert!(first.rc5.is_none() && first.mp3.is_some() && first.ogg.is_some());
}

#[test]
fn a_track_that_cannot_be_written_still_exports() {
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new();
    let base = rig.base("rc5");
    rig.answer(&[format!("export-rc5 {}", base.display())]);
    let plan = rig.prepare(401, Rig::rc5("7")).unwrap().unwrap();
    let dir = rig.repo.join("tracks").join(Rig::id(401));
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::File::create(dir.join("probe")).is_ok() {
        std::fs::remove_file(dir.join("probe")).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        return; // running as root: nothing is unwritable
    }
    rig.start(&plan.token, false).unwrap();
    let s = rig.wait();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(s.phase, ExportPhase::Done);
    assert!(base.join("ROLAND/WAVE/007_1/007_1.WAV").is_file());
    let m = s.info_error.unwrap();
    assert!(m.starts_with("The export info wasn't saved: "), "{m}");
    assert_eq!(rig.exports(401), TrackExports::default());
}

#[test]
fn the_recorded_mp3_folder_is_the_dialog_start() {
    let rig = Rig::new();
    let first = rig.home.join("first");
    let second = rig.home.join("second");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    rig.export_to(403, TargetReq::Mp3, "export-audio", &first);
    // The remembered folder is `first` too; move the remembered one elsewhere.
    rig.export_to(404, TargetReq::Mp3, "export-audio", &second);
    rig.answer(&[
        "export-audio CANCEL".into(),
        "export-audio CANCEL".into(),
        "export-audio CANCEL".into(),
    ]);
    assert_eq!(rig.prepare(403, TargetReq::Mp3).unwrap(), None);
    // OGG of the same track has no entry: the remembered folder.
    assert_eq!(rig.prepare(403, TargetReq::Ogg).unwrap(), None);
    // The recorded folder is gone: the remembered one, then.
    std::fs::remove_dir_all(&first).unwrap();
    assert_eq!(rig.prepare(403, TargetReq::Mp3).unwrap(), None);
    let starts = rig.picker.starts();
    assert_eq!(
        starts[starts.len() - 3],
        (DialogKind::ExportAudio, Some(first.clone()))
    );
    assert_eq!(
        starts[starts.len() - 2],
        (DialogKind::ExportAudio, Some(second.clone()))
    );
    assert_eq!(
        starts[starts.len() - 1],
        (DialogKind::ExportAudio, Some(second))
    );
}

#[test]
fn target_without_reuse_deserializes() {
    let t: TargetReq = serde_json::from_str(r#"{"kind":"rc5","memory":"7"}"#).unwrap();
    assert_eq!(Rig::rc5("7"), t);
    let t: TargetReq =
        serde_json::from_str(r#"{"kind":"rc5","memory":"7","reuse":"/m/B"}"#).unwrap();
    assert_eq!(Rig::rc5_reuse("7", Some(Path::new("/m/B"))), t);
    let t: TargetReq = serde_json::from_str(r#"{"kind":"tascam"}"#).unwrap();
    assert_eq!(TargetReq::Tascam, t);
}

#[test]
fn quick_prepare_skips_the_dialog_after_a_success() {
    let rig = Rig::new();
    let b = rig.base("B");
    // Nothing remembered yet: reuse alone opens the dialog, at the remembered folder.
    rig.answer(&["export-rc5 CANCEL".into()]);
    assert_eq!(
        rig.prepare(401, Rig::rc5_reuse("3", Some(&b))).unwrap(),
        None
    );
    assert_eq!(rig.picker.starts().len(), 1);
    assert_eq!(rig.export.rc5_quick(), None);

    let s = rig.export_to(401, Rig::rc5("3"), "export-rc5", &b);
    assert_eq!(s.phase, ExportPhase::Done);
    assert_eq!(rig.export.rc5_quick(), Some(b.clone()));
    let starts = rig.picker.starts().len();
    let settings_before = std::fs::read(rig.settings_path()).unwrap();
    std::fs::write(&rig.answers, "export-rc5 CANCEL\n").unwrap();

    let plan = rig
        .prepare(403, Rig::rc5_reuse("4", Some(&b)))
        .unwrap()
        .unwrap();
    assert_eq!(rig.picker.starts().len(), starts);
    assert_eq!(
        std::fs::read_to_string(&rig.answers).unwrap(),
        "export-rc5 CANCEL\n",
        "no answer was consumed"
    );
    assert_eq!(
        plan.path,
        b.join("ROLAND/WAVE/004_1/004_1.WAV").display().to_string()
    );
    assert_eq!(plan.base, b.to_string_lossy());
    assert!(!plan.exists);
    assert_eq!(std::fs::read(rig.settings_path()).unwrap(), settings_before);

    // The memory file of the first export exists: the overwrite question is still there.
    let plan = rig
        .prepare(403, Rig::rc5_reuse("3", Some(&b)))
        .unwrap()
        .unwrap();
    assert!(plan.exists);
    assert_eq!(rig.picker.starts().len(), starts);

    // A bad memory is refused before anything, reuse or not.
    assert_eq!(
        rig.prepare(403, Rig::rc5_reuse("abc", Some(&b)))
            .unwrap_err(),
        "Enter a memory number from 1 to 99"
    );
    assert_eq!(rig.picker.starts().len(), starts);
}

#[test]
fn quick_prepare_falls_back_to_the_dialog() {
    let rig = Rig::new();
    let b = rig.base("B");
    // Rust has no quick folder (first export), so `reuse` is ignored.
    rig.export_to(401, Rig::rc5_reuse("3", Some(&b)), "export-rc5", &b);
    let mut n = rig.picker.starts().len();
    let cancel = || std::fs::write(&rig.answers, "export-rc5 CANCEL\n").unwrap();
    let mut expect_dialog = |target: TargetReq| {
        cancel();
        assert_eq!(rig.prepare(403, target).unwrap(), None);
        let starts = rig.picker.starts();
        n += 1;
        assert_eq!(starts.len(), n);
        assert_eq!(
            starts[n - 1],
            (DialogKind::ExportRc5, Some(b.clone())),
            "starts at the remembered rc5_dir"
        );
    };
    // A different string.
    expect_dialog(Rig::rc5_reuse("4", Some(&rig.home.join("other"))));
    // ROLAND removed.
    std::fs::rename(b.join("ROLAND"), b.join("R_OLD")).unwrap();
    expect_dialog(Rig::rc5_reuse("4", Some(&b)));
    assert_eq!(rig.export.rc5_quick(), Some(b.clone()), "kept in Rust");
    std::fs::rename(b.join("R_OLD"), b.join("ROLAND")).unwrap();
    // The reuse is honoured again once ROLAND is back.
    assert!(rig
        .prepare(403, Rig::rc5_reuse("4", Some(&b)))
        .unwrap()
        .is_some());
    assert_eq!(rig.picker.starts().len(), n);
    // The folder removed: the dialog starts at home (the remembered folder is gone).
    std::fs::remove_dir_all(&b).unwrap();
    cancel();
    assert_eq!(
        rig.prepare(403, Rig::rc5_reuse("4", Some(&b))).unwrap(),
        None
    );
    assert_eq!(
        rig.picker.starts()[n],
        (DialogKind::ExportRc5, Some(rig.home.clone()))
    );
}

#[test]
fn choose_rc5_folder_cases() {
    let rig = Rig::new();
    let choose = |rig: &Rig| {
        do_choose_rc5_folder(&rig.st, &rig.settings, &rig.export, Some(rig.home.clone()))
    };
    let b = rig.base("B");
    // Cancel changes nothing; the dialog starts at home (nothing remembered).
    rig.answer(&["export-rc5 CANCEL".into()]);
    assert_eq!(choose(&rig), Ok(None));
    assert_eq!(rig.export.rc5_quick(), None);
    assert_eq!(rig.settings.get().rc5_dir, None);
    assert_eq!(
        rig.picker.starts(),
        [(DialogKind::ExportRc5, Some(rig.home.clone()))]
    );
    // A folder without ROLAND is refused with the export's message; nothing changes.
    let plain = rig.home.join("plain");
    std::fs::create_dir(&plain).unwrap();
    rig.export_to(401, Rig::rc5("3"), "export-rc5", &b);
    rig.answer(&[format!("export-rc5 {}", plain.display())]);
    let e = choose(&rig).unwrap_err();
    assert_eq!(
        e,
        format!(
            "No ROLAND folder in {}: is the RC-5 mounted?",
            plain.display()
        )
    );
    assert_eq!(rig.export.rc5_quick(), Some(b.clone()));
    assert_eq!(rig.settings.get().rc5_dir, Some(b.clone()));
    // The dialog started in the quick folder.
    assert_eq!(
        rig.picker.starts().last().unwrap(),
        &(DialogKind::ExportRc5, Some(b.clone()))
    );
    // A valid folder is taken, remembered, and used by the next skip.
    let c = rig.base("C");
    rig.answer(&[format!("export-rc5 {}", c.display())]);
    assert_eq!(choose(&rig), Ok(Some(c.to_string_lossy().into_owned())));
    assert_eq!(rig.export.rc5_quick(), Some(c.clone()));
    assert_eq!(rig.settings.get().rc5_dir, Some(c.clone()));
    let starts = rig.picker.starts().len();
    let plan = rig
        .prepare(403, Rig::rc5_reuse("4", Some(&c)))
        .unwrap()
        .unwrap();
    assert_eq!(rig.picker.starts().len(), starts);
    assert_eq!(
        plan.path,
        c.join("ROLAND/WAVE/004_1/004_1.WAV").display().to_string()
    );
    // Nothing was written on the drives by choosing.
    assert!(!c.join("ROLAND/WAVE").exists());
}

#[test]
fn choose_rc5_folder_is_busy_during_an_export() {
    let rig = Rig::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let b = rig.base("B");
    rig.answer(&[format!("export-rc5 {}", b.display())]);
    let plan = rig.prepare(401, Rig::rc5("3")).unwrap().unwrap();
    rig.start(&plan.token, false).unwrap();
    let starts = rig.picker.starts().len();
    let e = do_choose_rc5_folder(&rig.st, &rig.settings, &rig.export, None).unwrap_err();
    assert_eq!(e, BUSY_MESSAGE);
    assert_eq!(rig.picker.starts().len(), starts);
    let job = rig.export.snapshot().unwrap().job;
    rig.export.cancel(&job);
    rig.wait();
}

#[test]
fn rc500_info_prepare_refusals_and_remembered_folder() {
    let rig = Rig::new();
    let i = rig.info(401);
    assert_eq!((i.memory, i.rc500_memory, i.rc500_track), (1, 1, 1));
    remember_memory(&rig.settings, ExportKind::Rc500, 98);
    let i = rig.info(401);
    assert_eq!((i.memory, i.rc500_memory, i.rc500_track), (1, 99, 1));
    assert_eq!(rig.settings.get().rc5_memory, None);
    remember_memory(&rig.settings, ExportKind::Rc5, 4);
    assert_eq!(rig.info(401).rc500_memory, 99);
    assert_eq!(rig.settings.get().rc500_memory, Some(98));

    // Refusals come before any dialog.
    for (t, msg) in [
        (Rig::rc500("3", 0, None), "Choose Track 1 or Track 2"),
        (Rig::rc500("3", 3, None), "Choose Track 1 or Track 2"),
        (
            Rig::rc500("abc", 1, None),
            "Enter a memory number from 1 to 99",
        ),
    ] {
        assert_eq!(rig.prepare(401, t).unwrap_err(), msg);
    }
    assert!(rig.picker.starts().is_empty());

    // First time: the dialog starts at home; the RC-500 folder is remembered, the RC-5's is not.
    let base = rig.base("rc500");
    rig.answer(&[format!("export-rc500 {}", base.display())]);
    let plan = rig
        .prepare(401, Rig::rc500(" 7 ", 2, None))
        .unwrap()
        .unwrap();
    assert_eq!(
        plan.path,
        base.join("ROLAND/WAVE/007_2/007_2.WAV")
            .display()
            .to_string()
    );
    assert_eq!(
        rig.picker.starts(),
        [(DialogKind::ExportRc500, Some(rig.home.clone()))]
    );
    assert_eq!(rig.settings.get().rc500_dir, Some(base.clone()));
    assert_eq!(rig.settings.get().rc5_dir, None);
    // Next time it starts there; a folder without ROLAND is refused and not remembered.
    let plain = rig.home.join("plain");
    std::fs::create_dir(&plain).unwrap();
    rig.answer(&[format!("export-rc500 {}", plain.display())]);
    let e = rig.prepare(401, Rig::rc500("7", 1, None)).unwrap_err();
    assert_eq!(
        e,
        format!(
            "No ROLAND folder in {}: is the RC-500 mounted?",
            plain.display()
        )
    );
    assert_eq!(
        rig.picker.starts()[1],
        (DialogKind::ExportRc500, Some(base.clone()))
    );
    assert_eq!(rig.settings.get().rc500_dir, Some(base));
}

#[test]
fn rc500_done_records_remembers_and_clears_holders() {
    let rig = Rig::new();
    let base = rig.base("rc500");
    let s = rig.export_to(401, Rig::rc500("7", 2, None), "export-rc500", &base);
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    assert!(base.join("ROLAND/WAVE/007_2/007_2.WAV").is_file());
    // The finished export wrote the settings file (a second store reads it).
    let reopened = SettingsStore::open(rig.settings_path());
    let s = reopened.get();
    assert_eq!((s.rc500_memory, s.rc5_memory), (Some(7), None));
    let rec = rig.exports(401).rc500.unwrap();
    assert_eq!((rec.memory, rec.track), (7, 2));
    assert!(rig.exports(401).rc5.is_none());
    let i = do_export_info(&rig.st, &reopened, &FileTempoStore, &Rig::id(401)).unwrap();
    assert_eq!((i.rc500_memory, i.rc500_track), (7, 2));
    assert_eq!(i.memory, 1);
    // Another track: 7/1 and an RC-5 export leave the 7/2 record alone.
    rig.export_to(403, Rig::rc500("7", 1, None), "export-rc500", &base);
    rig.export_to(403, Rig::rc5("7"), "export-rc5", &base);
    assert_eq!(
        rig.exports(401).rc500.map(|e| (e.memory, e.track)),
        Some((7, 2))
    );
    assert_eq!(
        rig.exports(403).rc500.map(|e| (e.memory, e.track)),
        Some((7, 1))
    );
    assert_eq!(rig.exports(403).rc5.map(|e| e.memory), Some(7));
    // The same memory and track on another track takes it over; the records say so.
    let f = Finished {
        id: Rig::id(403),
        kind: ExportKind::Rc500,
        memory: Some(7),
        track: Some(2),
        path: base.join("ROLAND/WAVE/007_2/007_2.WAV"),
        base: base.clone(),
    };
    let out = record_finished(&*rig.st.repo_lock(), &rig.repo, &f, "2026-01-01T00:00:00Z");
    assert_eq!(out.info_error, None);
    let ids: Vec<_> = out.records.iter().map(|r| r.id.clone()).collect();
    assert_eq!(ids, [Rig::id(403), Rig::id(401)]);
    assert!(rig.exports(401).rc500.is_none());
    assert_eq!(
        rig.exports(403).rc500.map(|e| (e.memory, e.track)),
        Some((7, 2))
    );
    assert_eq!(rig.exports(403).rc5.map(|e| e.memory), Some(7));
}

#[test]
fn rc500_quick_and_choose_folder() {
    let rig = Rig::new();
    let b = rig.base("B");
    let choose = |rig: &Rig| {
        do_choose_rc500_folder(&rig.st, &rig.settings, &rig.export, Some(rig.home.clone()))
    };
    // Cancel: nothing changes.
    rig.answer(&["export-rc500 CANCEL".into()]);
    assert_eq!(choose(&rig), Ok(None));
    assert_eq!(rig.export.quick_dir(ExportKind::Rc500), None);
    // Refused (no ROLAND): nothing changes.
    let plain = rig.home.join("plain");
    std::fs::create_dir(&plain).unwrap();
    rig.answer(&[format!("export-rc500 {}", plain.display())]);
    assert!(choose(&rig)
        .unwrap_err()
        .ends_with("is the RC-500 mounted?"));
    assert_eq!(rig.settings.get().rc500_dir, None);
    // Picked: sets the quick folder and the setting, not the RC-5's.
    rig.answer(&[format!("export-rc500 {}", b.display())]);
    assert_eq!(choose(&rig), Ok(Some(b.to_string_lossy().into_owned())));
    assert_eq!(rig.export.quick_dir(ExportKind::Rc500), Some(b.clone()));
    assert_eq!(rig.export.quick_dir(ExportKind::Rc5), None);
    assert_eq!(rig.settings.get().rc500_dir, Some(b.clone()));
    assert_eq!(rig.settings.get().rc5_dir, None);
    // The next dialog starts in the quick folder.
    rig.answer(&["export-rc500 CANCEL".into()]);
    assert_eq!(choose(&rig), Ok(None));
    assert_eq!(
        rig.picker.starts().last().unwrap(),
        &(DialogKind::ExportRc500, Some(b.clone()))
    );
    // A success keeps it; a prepare with reuse skips the dialog, the RC-5's does not.
    let s = rig.export_to(401, Rig::rc500("3", 1, None), "export-rc500", &b);
    assert_eq!(s.phase, ExportPhase::Done);
    let starts = rig.picker.starts().len();
    let plan = rig
        .prepare(403, Rig::rc500("4", 2, Some(&b)))
        .unwrap()
        .unwrap();
    assert_eq!(rig.picker.starts().len(), starts);
    assert_eq!(
        plan.path,
        b.join("ROLAND/WAVE/004_2/004_2.WAV").display().to_string()
    );
    rig.answer(&["export-rc5 CANCEL".into()]);
    assert_eq!(
        rig.prepare(403, Rig::rc5_reuse("4", Some(&b))).unwrap(),
        None
    );
    assert_eq!(rig.picker.starts().len(), starts + 1);
    assert_eq!(rig.picker.starts()[starts].0, DialogKind::ExportRc5);
    // And the other way round: an RC-5 success sets only the RC-5 quick folder.
    let c = rig.base("C");
    rig.export_to(401, Rig::rc5("5"), "export-rc5", &c);
    assert_eq!(rig.export.quick_dir(ExportKind::Rc5), Some(c.clone()));
    assert_eq!(rig.export.quick_dir(ExportKind::Rc500), Some(b));
    // Serde.
    let t: TargetReq = serde_json::from_str(r#"{"kind":"rc500","memory":"7","track":2}"#).unwrap();
    assert_eq!(Rig::rc500("7", 2, None), t);
    assert!(
        serde_json::from_str::<TargetReq>(r#"{"kind":"rc500","memory":"7","track":"2"}"#).is_err()
    );
}

#[test]
fn choose_rc500_folder_is_busy_during_an_export() {
    let rig = Rig::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let b = rig.base("B");
    rig.answer(&[format!("export-rc500 {}", b.display())]);
    let plan = rig.prepare(401, Rig::rc500("3", 2, None)).unwrap().unwrap();
    rig.start(&plan.token, false).unwrap();
    let starts = rig.picker.starts().len();
    let e = do_choose_rc500_folder(&rig.st, &rig.settings, &rig.export, None).unwrap_err();
    assert_eq!(e, BUSY_MESSAGE);
    assert_eq!(rig.picker.starts().len(), starts);
    let job = rig.export.snapshot().unwrap().job;
    rig.export.cancel(&job);
    rig.wait();
}

// ---- a loop to the Tascam (gui-loop-export-tascam) ----

const LOOP_NAME: &str = "Stem Mix - The Example Band - loop 2.wav";

impl Rig {
    fn tascam(&self, name: &str) -> PathBuf {
        let b = self.home.join(name);
        std::fs::create_dir_all(b.join("MUSIC")).unwrap();
        b
    }

    /// Loop 2 of track 401 (its mix), one second from 0.25 s on.
    fn take(&self) -> LoopTake {
        LoopTake {
            id: Self::id(401),
            number: 2,
            source: "mix".into(),
            file: self
                .repo
                .join("tracks")
                .join(Self::id(401))
                .join("backings/backing.flac"),
            cut: LoopCut {
                from: 11025,
                frames: 44100,
                to_end: false,
                count_in: None,
            },
        }
    }

    fn prepare_loop(&self, settings: &SettingsStore) -> Result<Option<ExportPlan>, String> {
        do_prepare_loop_export(
            &self.st,
            settings,
            &self.export,
            || Ok(self.take()),
            Some(self.home.clone()),
            &Self::id(401),
        )
    }

    /// The settings of the other exports, which the Tascam must leave alone.
    fn set_other_dirs(&self) {
        self.settings.set_rc5_dir(Some("/a".into())).unwrap();
        self.settings.set_rc500_dir(Some("/b".into())).unwrap();
        self.settings.set_export_dir(Some("/c".into())).unwrap();
    }

    fn assert_other_dirs(&self) {
        let s = self.settings.get();
        assert_eq!(
            (s.rc5_dir, s.rc500_dir, s.export_dir),
            (Some("/a".into()), Some("/b".into()), Some("/c".into()))
        );
    }
}

#[test]
fn loop_prepare_asks_once_and_remembers_the_drive() {
    let rig = Rig::new();
    rig.set_other_dirs();
    let base = rig.tascam("drive");
    rig.answer(&[format!("export-tascam {}", base.display())]);
    let plan = rig.prepare_loop(&rig.settings).unwrap().unwrap();
    assert_eq!(
        plan.path,
        base.join("MUSIC/practice")
            .join(LOOP_NAME)
            .display()
            .to_string()
    );
    assert_eq!(
        rig.picker.starts(),
        [(DialogKind::ExportTascam, Some(rig.home.clone()))]
    );
    assert_eq!(rig.settings.get().tascam_dir, Some(base.clone()));

    // No second question, also after a restart.
    rig.answer(&["export-tascam CANCEL".into()]);
    assert!(rig.prepare_loop(&rig.settings).unwrap().is_some());
    let reopened = SettingsStore::open(rig.settings_path());
    assert!(rig.prepare_loop(&reopened).unwrap().is_some());
    assert_eq!(rig.picker.starts().len(), 1);

    // `music` is not `MUSIC`: asked again; cancelled keeps the folder.
    std::fs::rename(base.join("MUSIC"), base.join("music")).unwrap();
    assert_eq!(rig.prepare_loop(&rig.settings).unwrap(), None);
    assert_eq!(
        rig.picker.starts()[1],
        (DialogKind::ExportTascam, Some(base.clone()))
    );
    // The drive is gone, and the folder picked instead is refused and not remembered.
    std::fs::remove_dir_all(&base).unwrap();
    let plain = rig.home.join("plain");
    std::fs::create_dir(&plain).unwrap();
    rig.answer(&[format!("export-tascam {}", plain.display())]);
    let e = rig.prepare_loop(&rig.settings).unwrap_err();
    assert!(e.starts_with("No MUSIC folder"), "{e}");
    assert_eq!(
        rig.picker.starts()[2],
        (DialogKind::ExportTascam, Some(rig.home.clone()))
    );
    assert_eq!(rig.settings.get().tascam_dir, Some(base));
    rig.assert_other_dirs();
}

#[test]
fn loop_prepare_refusals_open_no_dialog() {
    let rig = Rig::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    let e = do_prepare_loop_export(
        &rig.st,
        &rig.settings,
        &rig.export,
        || Err("Set the loop end first".into()),
        Some(rig.home.clone()),
        &Rig::id(401),
    )
    .unwrap_err();
    assert_eq!(e, "Set the loop end first");
    assert!(rig.picker.starts().is_empty());

    // While an export runs: the loop is not read, nothing is asked.
    let b = rig.base("B");
    rig.answer(&[format!("export-rc5 {}", b.display())]);
    let plan = rig.prepare(401, Rig::rc5("3")).unwrap().unwrap();
    rig.start(&plan.token, false).unwrap();
    let starts = rig.picker.starts().len();
    let e = do_prepare_loop_export(
        &rig.st,
        &rig.settings,
        &rig.export,
        || panic!("the loop is not taken while busy"),
        None,
        &Rig::id(401),
    )
    .unwrap_err();
    assert_eq!(e, BUSY_MESSAGE);
    assert_eq!(
        do_choose_tascam_folder(&rig.st, &rig.settings, &rig.export, None).unwrap_err(),
        BUSY_MESSAGE
    );
    assert_eq!(rig.picker.starts().len(), starts);
    let job = rig.export.snapshot().unwrap().job;
    rig.export.cancel(&job);
    rig.wait();
}

#[test]
fn choose_tascam_folder_cases() {
    let rig = Rig::new();
    rig.set_other_dirs();
    let choose =
        || do_choose_tascam_folder(&rig.st, &rig.settings, &rig.export, Some(rig.home.clone()));
    rig.answer(&["export-tascam CANCEL".into()]);
    assert_eq!(choose(), Ok(None));
    assert_eq!(rig.settings.get().tascam_dir, None);

    let base = rig.tascam("drive");
    rig.answer(&[format!("export-tascam {}", base.display())]);
    assert_eq!(choose(), Ok(Some(base.to_string_lossy().into_owned())));
    assert_eq!(rig.settings.get().tascam_dir, Some(base.clone()));

    let plain = rig.home.join("plain");
    std::fs::create_dir(&plain).unwrap();
    rig.answer(&[format!("export-tascam {}", plain.display())]);
    assert!(choose().unwrap_err().ends_with("is the Tascam mounted?"));
    assert_eq!(rig.settings.get().tascam_dir, Some(base.clone()));
    assert_eq!(
        rig.picker.starts().last().unwrap(),
        &(DialogKind::ExportTascam, Some(base.clone()))
    );
    // Choosing exports nothing and writes nothing.
    assert_eq!(rig.export.snapshot(), None);
    assert!(!base.join("MUSIC/practice").exists());
    rig.assert_other_dirs();
}

#[test]
fn a_finished_loop_export_records_nothing() {
    let rig = Rig::new();
    let base = rig.tascam("drive");
    let track_json = rig
        .repo
        .join("tracks")
        .join(Rig::id(401))
        .join("track.json");
    let before = std::fs::read(&track_json).unwrap();
    rig.answer(&[format!("export-tascam {}", base.display())]);
    let plan = rig.prepare_loop(&rig.settings).unwrap().unwrap();
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = events.clone();
    do_start_export(
        &rig.st,
        &rig.export,
        &FileTempoStore,
        &plan.token,
        false,
        Arc::new(move |e| seen.lock().unwrap().push(e)),
        Box::new(|_, _| panic!("a loop has no memory to remember")),
    )
    .unwrap();
    let s = rig.wait();
    assert_eq!((s.phase, s.info_error), (ExportPhase::Done, None));
    assert!(base.join("MUSIC/practice").join(LOOP_NAME).is_file());
    // The `done` event is published right after the snapshot turns done.
    let end = Instant::now() + Duration::from_secs(5);
    while !matches!(
        events.lock().unwrap().last(),
        Some(ExportEvent::Done { .. })
    ) {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    let root = rig.repo.to_string_lossy();
    assert!(matches!(
        events.lock().unwrap().last(),
        Some(ExportEvent::Done { root: r, records, .. }) if *r == root && records.is_empty()
    ));
    assert_eq!(std::fs::read(&track_json).unwrap(), before);
}

// ---- a whole track to the Tascam (gui-export-tascam) ----

const TRACK_PATH: &str = "MUSIC/backing/The Example Band/Export Tests/03 - Stem Mix.wav";

impl Rig {
    fn prepare_track(&self, settings: &SettingsStore) -> Result<Option<ExportPlan>, String> {
        do_prepare_export(
            &self.st,
            settings,
            &self.export,
            &FileTempoStore,
            Some(self.home.clone()),
            &Self::id(401),
            TargetReq::Tascam,
        )
    }
}

#[test]
fn tascam_drive_is_asked_once_for_tracks_and_loops() {
    #[derive(Debug, Clone, Copy)]
    enum First {
        Track,
        Loop,
        Change,
    }
    for first in [First::Track, First::Loop, First::Change] {
        let rig = Rig::new();
        rig.set_other_dirs();
        assert_eq!(rig.info(401).tascam_dir, None);
        let base = rig.tascam("drive");
        rig.answer(&[format!("export-tascam {}", base.display())]);
        match first {
            First::Track => {
                let plan = rig.prepare_track(&rig.settings).unwrap().unwrap();
                assert_eq!(plan.path, base.join(TRACK_PATH).display().to_string());
                assert_eq!(plan.base, base.to_string_lossy());
            }
            First::Loop => {
                rig.prepare_loop(&rig.settings).unwrap().unwrap();
            }
            First::Change => {
                do_choose_tascam_folder(
                    &rig.st,
                    &rig.settings,
                    &rig.export,
                    Some(rig.home.clone()),
                )
                .unwrap()
                .unwrap();
            }
        }
        assert_eq!(
            rig.settings.get().tascam_dir,
            Some(base.clone()),
            "{first:?}"
        );

        rig.answer(&["export-tascam CANCEL".into()]);
        let reopened = SettingsStore::open(rig.settings_path());
        for settings in [&rig.settings, &reopened] {
            assert!(rig.prepare_track(settings).unwrap().is_some(), "{first:?}");
            assert!(rig.prepare_loop(settings).unwrap().is_some(), "{first:?}");
        }
        assert_eq!(
            rig.picker.starts(),
            [(DialogKind::ExportTascam, Some(rig.home.clone()))],
            "{first:?}"
        );
        assert_eq!(rig.info(401).tascam_dir, base.to_str().map(String::from));
        rig.assert_other_dirs();
    }
}

#[test]
fn tascam_track_without_music_asks_again() {
    let rig = Rig::new();
    rig.set_other_dirs();
    let base = rig.tascam("drive");
    rig.settings.set_tascam_dir(Some(base.clone())).unwrap();
    assert_eq!(rig.info(401).tascam_dir, base.to_str().map(String::from));
    std::fs::remove_dir(base.join("MUSIC")).unwrap();
    assert_eq!(rig.info(401).tascam_dir, None);
    // A track that cannot be exported still says which drive is in use: none here.
    assert_eq!(rig.info(402).tascam_dir, None);

    rig.answer(&["export-tascam CANCEL".into()]);
    assert_eq!(rig.prepare_track(&rig.settings).unwrap(), None);
    assert_eq!(
        rig.picker.starts(),
        [(DialogKind::ExportTascam, Some(base.clone()))]
    );
    let plain = rig.home.join("plain");
    std::fs::create_dir(&plain).unwrap();
    rig.answer(&[format!("export-tascam {}", plain.display())]);
    let e = rig.prepare_track(&rig.settings).unwrap_err();
    assert!(e.starts_with("No MUSIC folder"), "{e}");
    assert_eq!(rig.picker.starts().len(), 2);
    assert_eq!(rig.settings.get().tascam_dir, Some(base.clone()));
    assert_eq!(std::fs::read_dir(&plain).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    rig.assert_other_dirs();
}

#[test]
fn tascam_track_refusals_open_no_dialog() {
    let rig = Rig::with(ExportState::new(Box::new(real_tools)).with_pace(5.0));
    assert_eq!(
        rig.prepare(410, TargetReq::Tascam).unwrap_err(),
        NO_TEMPO_REASON
    );
    assert_eq!(
        rig.prepare(402, TargetReq::Tascam).unwrap_err(),
        "No mix saved yet: save one in the Editor"
    );
    assert!(rig.picker.starts().is_empty());

    let b = rig.base("B");
    rig.answer(&[format!("export-rc5 {}", b.display())]);
    let plan = rig.prepare(401, Rig::rc5("3")).unwrap().unwrap();
    rig.start(&plan.token, false).unwrap();
    let starts = rig.picker.starts().len();
    assert_eq!(
        rig.prepare(401, TargetReq::Tascam).unwrap_err(),
        BUSY_MESSAGE
    );
    assert_eq!(rig.picker.starts().len(), starts);
    let job = rig.export.snapshot().unwrap().job;
    rig.export.cancel(&job);
    rig.wait();
}
