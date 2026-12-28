use super::*;
use crate::metronome::count_in_plan as players_count_in;
use crate::tempo_map::{SectionMeta, Segment};
use std::process::Command;
use std::time::Instant;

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

// ---- count_in_plan ----

#[test]
fn plan_worked_examples() {
    let p = count_in_plan(&map(500.0, 120.0), 44100, false).unwrap();
    assert_eq!((p.beat_frames, p.lead_frames), (22050, 176400));
    assert_eq!((p.silence_frames, p.count_in_frames), (88200, 88200));
    assert_eq!(p.ticks, [110250, 132300, 154350, 165375, 176400, 187425]);
    assert_eq!(p.first_beat_frame, 198450);
    assert_eq!(p.bpm, 120.0);
    let p = count_in_plan(&map(3000.0, 100.0), 44100, false).unwrap();
    assert_eq!((p.beat_frames, p.lead_frames), (26460, 211680));
    assert_eq!(p.ticks, [238140, 264600, 291060, 304290, 317520, 330750]);
    assert_eq!(p.first_beat_frame, 343980);
}

#[test]
fn plan_set_first_beat_skips_the_audio_before_it() {
    let mut m = map(1200.0, 120.0);
    m.segments[0].found_ms = Some(1200.0);
    let p = count_in_plan(&m, 44100, false).unwrap();
    assert_eq!(p.skip_frames, 52920);
    assert_eq!(p.ticks, [88200, 110250, 132300, 143325, 154350, 165375]);
    assert_eq!(p.first_beat_frame, 176400);
    assert_eq!(p.first_beat_frame, p.lead_frames);
    let p = count_in_plan(&map(1200.0, 120.0), 44100, false).unwrap();
    assert_eq!(p.skip_frames, 0);
    assert_eq!(p.first_beat_frame, 176400 + 52920);
    assert_eq!(p.ticks[0], 88200 + 52920);
}

#[test]
fn plan_empty_map_and_first_beat_at_zero() {
    assert_eq!(count_in_plan(&TempoMap::default(), 44100, false), None);
    let p = count_in_plan(&map(0.0, 120.0), 44100, false).unwrap();
    assert_eq!(p.ticks, [88200, 110250, 132300, 143325, 154350, 165375]);
    assert_eq!(p.first_beat_frame, p.lead_frames);
}

#[test]
fn plan_odd_beats_round_half_away_from_zero() {
    let bpm = (0..100)
        .map(|i| 120.0 + f64::from(i) / 10.0)
        .find(|b| ((44100.0f64 * 60.0 / b).round() as u64) % 2 == 1)
        .unwrap();
    let p = count_in_plan(&map(0.0, bpm), 44100, false).unwrap();
    let beat = (44100.0f64 * 60.0 / bpm).round() as u64;
    assert_eq!(p.beat_frames, beat);
    assert_eq!(p.lead_frames, 2 * LEAD_BEATS * beat);
    let half = (2.5 * beat as f64).round() as u64;
    // 2.5 * odd beat ends in .5 and goes up
    assert_eq!(beat % 2, 1, "the test needs an odd beat ({beat})");
    let silence = p.silence_frames;
    assert_eq!(p.ticks[3] - silence, (5 * beat).div_ceil(2));
    assert_eq!(p.ticks[3] - silence, half);
    assert_eq!(p.ticks[5] - silence, (7 * beat).div_ceil(2));
}

#[test]
fn plan_extreme_tempos_other_rates_and_meter() {
    let p = count_in_plan(&map(0.0, 300.0), 44100, false).unwrap();
    assert_eq!(p.beat_frames, 8820);
    let p = count_in_plan(&map(0.0, 20.0), 44100, false).unwrap();
    assert_eq!((p.beat_frames, p.lead_frames), (132300, 1058400));
    let p = count_in_plan(&map(0.0, 100.0), 48000, false).unwrap();
    assert_eq!((p.beat_frames, p.lead_frames), (28800, 230400));
    let mut three = map(500.0, 120.0);
    three.beats_per_bar = 3;
    assert_eq!(
        count_in_plan(&three, 44100, false),
        count_in_plan(&map(500.0, 120.0), 44100, false)
    );
}

#[test]
fn plan_later_first_beat_moves_the_ticks_only() {
    let a = count_in_plan(&map(500.0, 120.0), 44100, false).unwrap();
    let b = count_in_plan(&map(1500.0, 120.0), 44100, false).unwrap();
    assert_eq!(a.lead_frames, b.lead_frames);
    for (x, y) in a.ticks.iter().zip(b.ticks) {
        assert_eq!(y - x, 44100);
    }
}

#[test]
fn plan_normal_and_slow_at_120_bpm() {
    let p = count_in_plan(&map(0.0, 120.0), 44100, false).unwrap();
    assert!(!p.slow);
    assert_eq!((p.silence_frames, p.count_in_frames), (88200, 88200));
    assert_eq!(p.lead_frames, 176400);
    assert_eq!(p.ticks, [88200, 110250, 132300, 143325, 154350, 165375]);
    assert_eq!(p.first_beat_frame, 176400);
    let p = count_in_plan(&map(0.0, 120.0), 44100, true).unwrap();
    assert!(p.slow);
    assert_eq!((p.silence_frames, p.count_in_frames), (176400, 176400));
    assert_eq!(p.lead_frames, 352800);
    let want = [0, 44100, 88200, 110250, 132300, 154350].map(|t| 176400 + t);
    assert_eq!(p.ticks, want);
    assert_eq!(p.first_beat_frame, 352800);
    assert_eq!((p.bpm, p.beat_frames), (120.0, 22050));
}

#[test]
fn plan_slow_with_a_set_or_unset_first_beat() {
    let mut m = map(1200.0, 120.0);
    m.segments[0].found_ms = Some(1200.0);
    let p = count_in_plan(&m, 44100, true).unwrap();
    assert_eq!(p.skip_frames, 52920);
    assert_eq!(p.ticks[0], 176400);
    assert_eq!(p.ticks[5], 176400 + 154350);
    assert_eq!(p.first_beat_frame, 352800);
    let p = count_in_plan(&map(1200.0, 120.0), 44100, true).unwrap();
    assert_eq!(p.skip_frames, 0);
    assert_eq!(p.ticks[0], 176400 + 52920);
    assert_eq!(p.ticks[1], 176400 + 52920 + 44100);
    assert_eq!(p.first_beat_frame, 352800 + 52920);
}

#[test]
fn plan_slow_ticks_are_twice_as_far_for_any_bpm() {
    for bpm in [60.0, 97.3, 117.3, 120.0, 143.7, 180.0, 233.3] {
        let n = count_in_plan(&map(0.0, bpm), 44100, false).unwrap();
        let s = count_in_plan(&map(0.0, bpm), 44100, true).unwrap();
        assert_eq!(s.silence_frames, 2 * n.silence_frames, "{bpm}");
        for k in 0..6 {
            // Exact, except that 2.5 and 3.5 beats of an odd beat are rounded in the normal plan.
            let (a, b) = (s.ticks[k] - s.silence_frames, n.ticks[k] - n.silence_frames);
            assert!(a.abs_diff(2 * b) <= 1, "{bpm} tick {k}");
            if n.beat_frames.is_multiple_of(2) || matches!(k, 0 | 1 | 2 | 4) {
                assert_eq!(a, 2 * b, "{bpm} tick {k}");
            }
        }
    }
}

#[test]
fn the_players_count_in_constants_are_unchanged() {
    assert_eq!(crate::metronome::LEAD_BEATS, 4);
    assert_eq!(crate::metronome::TICK_BEATS, [0.0, 1.0, 2.0, 2.5, 3.0, 3.5]);
}

// ---- mix_ticks ----

#[test]
fn mix_ticks_blocks_equal_one_block_and_leave_the_rest_alone() {
    let plan = count_in_plan(&map(0.0, 120.0), 22050, false).unwrap();
    let click = Click::new(22050).samples().to_vec();
    let total = 4 * 22050usize;
    let src: Vec<f32> = (0..total * 2)
        .map(|i| ((i % 97) as f32 - 48.0) / 400.0)
        .collect();
    let mut one = src.clone();
    let c1 = mix_ticks(&mut one, 2, 0, &plan.ticks, &click);
    // Uneven blocks, some boundaries inside a click.
    let mut many = src.clone();
    let mut pos = 0usize;
    let mut c2 = 0;
    for len in [1000usize, 7, 333, 11025, 5, 4096].iter().cycle() {
        if pos >= total {
            break;
        }
        let n = (*len).min(total - pos);
        c2 += mix_ticks(
            &mut many[pos * 2..(pos + n) * 2],
            2,
            pos as u64,
            &plan.ticks,
            &click,
        );
        pos += n;
    }
    assert_eq!(one, many);
    assert_eq!(c1, c2);
    // Bit-exact away from the ticks.
    let under = |f: usize| {
        plan.ticks
            .iter()
            .any(|&t| (f as u64) >= t && (f as u64) < t + click.len() as u64)
    };
    for f in 0..total {
        if !under(f) {
            assert_eq!(one[f * 2], src[f * 2]);
            assert_eq!(one[f * 2 + 1], src[f * 2 + 1]);
        }
    }
    assert_ne!(one, src);
}

#[test]
fn mix_ticks_clamps_and_counts() {
    let plan = CountInPlan {
        bpm: 120.0,
        beat_frames: 10,
        slow: false,
        silence_frames: 20,
        count_in_frames: 20,
        lead_frames: 40,
        first_beat_frame: 40,
        skip_frames: 0,
        ticks: [2, 100, 200, 300, 400, 500],
    };
    let click = vec![0.5f32; 4];
    let mut b = vec![0.9f32; 20]; // 10 mono frames
    let n = mix_ticks(&mut b, 1, 0, &plan.ticks, &click);
    assert_eq!(n, 4);
    assert_eq!(&b[..2], &[0.9, 0.9]);
    assert_eq!(&b[2..6], &[1.0, 1.0, 1.0, 1.0]);
    assert_eq!(b[6], 0.9);
    let mut neg = vec![-0.9f32; 10];
    let click = vec![-0.5f32; 4];
    assert_eq!(mix_ticks(&mut neg, 1, 0, &plan.ticks, &click), 4);
    assert_eq!(neg[3], -1.0);
}

// ---- args ----

#[test]
fn encoder_args_shape() {
    let tags = vec![("title", "T".to_string()), ("artist", "B".to_string())];
    let part = Path::new("/d/.x.part");
    for (kind, q) in [(ExportKind::Mp3, "2"), (ExportKind::Ogg, "6")] {
        let a: Vec<String> = encoder_args(kind, 48000, 2, &tags, part)
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(a.contains(&"-y".to_string()));
        assert!(!a.contains(&"-n".to_string()));
        assert_eq!(a.last().unwrap(), "file:/d/.x.part");
        let pos = |x: &str| a.iter().position(|s| s == x).unwrap();
        assert_eq!(a[pos("-map_metadata") + 1], "-1");
        assert_eq!(a[pos("-q:a") + 1], q);
        assert_eq!(a[pos("-ar") + 1], "48000");
        assert!(a.contains(&"title=T".to_string()) && a.contains(&"artist=B".to_string()));
        assert!(a.contains(&"pipe:0".to_string()));
    }
    let d: Vec<String> = decoder_args(Path::new("/a b/x.flac"), 44100, 2)
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert!(d.contains(&"file:/a b/x.flac".to_string()) && d.contains(&"pipe:1".to_string()));
    assert!(
        !d.contains(&"-t".to_string()),
        "the decoder must not truncate the source"
    );
}

// ---- helpers for the real ffmpeg ----

fn fixture(n: u32) -> (tempfile::TempDir, PathBuf) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/library-export/tracks");
    let id = format!("0199c0a0-0000-7000-8000-000000000{n}");
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join(&id);
    copy_dir(&from.join(&id), &to);
    (dir, to)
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

fn reference(src: &Path, rate: u32, ch: u32) -> Vec<f32> {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(src)
        .args([
            "-map",
            "0:a:0",
            "-f",
            "f32le",
            "-acodec",
            "pcm_f32le",
            "-ac",
        ])
        .arg(ch.to_string())
        .arg("-ar")
        .arg(rate.to_string())
        .arg("pipe:1")
        .output()
        .unwrap();
    assert!(out.status.success());
    out.stdout
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

fn pipeline(src: &Path, rate: u32, ch: u32, plan: CountInPlan, part: &Path) -> Pipeline {
    Pipeline {
        ffmpeg: "ffmpeg".into(),
        source: src.to_path_buf(),
        rate,
        channels: ch,
        mono_to_both: false,
        layout: Layout::from(&plan),
        part: part.to_path_buf(),
        pace: None,
    }
}

fn no_progress() -> impl FnMut(u64) {
    |_| {}
}

/// Renders to a WAV in a temp dir and returns the samples (after checking the header).
fn render_wav(src: &Path, start_ms: f64, bpm: f64) -> (RunStats, Vec<f32>, CountInPlan) {
    let plan = count_in_plan(&map(start_ms, bpm), 44100, false).unwrap();
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("out.wav");
    let w = WavWriter::create(&part, 44100).unwrap();
    let p = pipeline(src, 44100, 2, plan.clone(), &part);
    let stats = run(
        &p,
        Output::Wav(w),
        &AtomicBool::new(false),
        &mut no_progress(),
    )
    .unwrap();
    let bytes = std::fs::read(&part).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[36..40], b"data");
    let n = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), 44 + n);
    let s = bytes[44..]
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    (stats, s, plan)
}

fn goertzel(x: &[f32], hz: f32, rate: u32) -> f32 {
    let w = 2.0 * std::f32::consts::PI * hz / rate as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &v in x {
        let s = v + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2).max(0.0).sqrt() / x.len().max(1) as f32
}

fn left(x: &[f32]) -> Vec<f32> {
    x.chunks_exact(2).map(|f| f[0]).collect()
}

/// `lead` zero frames ++ the reference decode, ticks mixed in at their frames.
fn expected(src: &Path, plan: &CountInPlan) -> Vec<f32> {
    let mut e = vec![0.0f32; plan.lead_frames as usize * 2];
    e.extend(reference(src, 44100, 2));
    let click = Click::new(44100).samples().to_vec();
    mix_ticks(&mut e, 2, 0, &plan.ticks, &click);
    e
}

#[test]
fn wav_equals_lead_plus_original_with_ticks() {
    for (n, file, start, bpm) in [
        (401, "backings/backing.flac", 0.0, 120.0),
        (406, "backings/backing.flac", 500.0, 120.0),
    ] {
        let (_d, dir) = fixture(n);
        let src = dir.join(file);
        let (stats, got, plan) = render_wav(&src, start, bpm);
        let want = expected(&src, &plan);
        assert_eq!(got.len(), want.len(), "{n}");
        assert!(got == want, "{n}: samples differ");
        assert_eq!(stats.frames, (got.len() / 2) as u64);
        assert_eq!(stats.frames, 176400 + 176400, "{n}");
        assert!(stats.clipped < 50);
    }
}

#[test]
fn long_intro_ticks_fall_in_silence() {
    let (_d, dir) = fixture(407);
    let src = dir.join("intro.flac");
    let (stats, got, plan) = render_wav(&src, 3000.0, 100.0);
    assert_eq!(plan.first_beat_frame, 343980);
    assert_eq!(stats.frames, 211680 + 264600);
    let click = Click::new(44100).samples().to_vec();
    let mut want = vec![0.0f32; 343980 * 2];
    mix_ticks(&mut want, 2, 0, &plan.ticks, &click);
    assert!(
        got[..343980 * 2] == want[..],
        "silence + exactly the six ticks until the first beat"
    );
    for &t in &plan.ticks {
        let w = &left(&got)[t as usize..t as usize + click.len()];
        assert!(goertzel(w, 1500.0, 44100) > 0.05);
    }
    let after = &left(&got)[343980..343980 + 20000];
    assert!(goertzel(after, 440.0, 44100) > 10.0 * goertzel(after, 1000.0, 44100));
    let before = &left(&got)[343980 - 5000..343980];
    assert!(before.iter().all(|&v| v == 0.0));
}

#[test]
fn mono_becomes_stereo_and_48k_is_resampled() {
    let (_d, dir) = fixture(404);
    let (stats, got, _) = render_wav(&dir.join("backing.flac"), 0.0, 120.0);
    assert_eq!(stats.frames, 176400 + 176400);
    assert!(got.chunks_exact(2).all(|f| f[0] == f[1]));
    assert!(got.iter().any(|&v| v.abs() > 0.1));

    let (_d, dir) = fixture(405);
    let (stats, got, plan) = render_wav(&dir.join("backing.flac"), 0.0, 100.0);
    assert_eq!(plan.lead_frames, 211680);
    let want = 211680 + (4.0f64 * 44100.0).round() as u64;
    assert!(
        stats.frames.abs_diff(want) <= 1,
        "{} vs {want}",
        stats.frames
    );
    let l = left(&got);
    let after = &l[plan.lead_frames as usize + 20000..plan.lead_frames as usize + 40000];
    assert!(goertzel(after, 1000.0, 44100) > 5.0 * goertzel(after, 440.0, 44100));
    assert!(goertzel(after, 1000.0, 44100) > 0.02);
}

// ---- encoders ----

fn probe(path: &Path, entries: &str) -> serde_json::Value {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", entries, "-of", "json"])
        .arg(path)
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn encodes_mp3_and_ogg_with_tags() {
    for (n, start) in [(401u32, 0.0f64), (406, 500.0)] {
        for kind in [ExportKind::Mp3, ExportKind::Ogg] {
            let (_d, dir) = fixture(n);
            let src = dir.join("backings/backing.flac");
            let out = tempfile::tempdir().unwrap();
            let ext = if kind == ExportKind::Mp3 {
                "mp3"
            } else {
                "ogg"
            };
            let part = out.path().join(format!(".t.{ext}.part"));
            std::fs::File::create(&part).unwrap();
            let plan = count_in_plan(&map(start, 120.0), 44100, false).unwrap();
            let tags = vec![
                ("title", "Stem Mix".to_string()),
                ("artist", "The Example Band".to_string()),
                ("album", "Export Tests".to_string()),
                ("track", "3".to_string()),
                ("date", "2021".to_string()),
            ];
            let args = encoder_args(kind, 44100, 2, &tags, &part);
            let p = pipeline(&src, 44100, 2, plan, &part);
            let stats = run(
                &p,
                Output::Encode {
                    ffmpeg: "ffmpeg".into(),
                    args,
                },
                &AtomicBool::new(false),
                &mut no_progress(),
            )
            .unwrap_or_else(|e| panic!("{n} {kind:?}: {e}"));
            assert_eq!(stats.frames, 352800);
            let back = reference(&part, 44100, 2);
            let secs = (back.len() / 2) as f64 / 44100.0;
            assert!((secs - 8.0).abs() <= 0.03, "{n} {kind:?}: {secs}");
            let v = probe(&part, "format_tags:stream_tags");
            let mut tags = v["format"]["tags"].as_object().cloned().unwrap_or_default();
            tags.extend(
                v["streams"][0]["tags"]
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            );
            let get = |k: &str| {
                tags.iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(k))
                    .map(|(_, v)| v.as_str().unwrap().to_string())
            };
            assert_eq!(get("title").as_deref(), Some("Stem Mix"));
            assert_eq!(get("artist").as_deref(), Some("The Example Band"));
            assert_eq!(get("album").as_deref(), Some("Export Tests"));
            assert_eq!(
                get("track").or_else(|| get("tracknumber")).as_deref(),
                Some("3"),
                "{kind:?}"
            );
            assert_eq!(get("date").as_deref(), Some("2021"));
        }
    }
}

// ---- fakes ----

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    // Written under another name and renamed into place: opening a script that a process is
    // still running for writing fails with "Text file busy", a rename does not.
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::rename(&tmp, &p).unwrap();
    p
}

fn alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
        && !std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |s| s.contains(") Z"))
}

#[test]
fn cancel_returns_promptly_and_leaves_no_child() {
    let d = tempfile::tempdir().unwrap();
    let pidfile = d.path().join("pid");
    let argv = d.path().join("argv");
    let fake = script(
        d.path(),
        "ffmpeg",
        &format!(
            "echo $$ > {}\nprintf '%s\\n' \"$@\" > {}\nexec sleep 60",
            pidfile.display(),
            argv.display()
        ),
    );
    let plan = count_in_plan(&map(0.0, 120.0), 44100, false).unwrap();
    let part = d.path().join("out.wav");
    let w = WavWriter::create(&part, 44100).unwrap();
    let mut p = pipeline(Path::new("/x/song.flac"), 44100, 2, plan, &part);
    p.ffmpeg = fake;
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        c2.store(true, Ordering::SeqCst);
    });
    let t0 = Instant::now();
    let e = run(&p, Output::Wav(w), &cancel, &mut no_progress()).unwrap_err();
    t.join().unwrap();
    assert_eq!(e, CANCELLED);
    assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
    let pid: u32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(!alive(pid));
    let a = std::fs::read_to_string(&argv).unwrap();
    assert!(
        a.contains("file:/x/song.flac") && a.contains("pcm_f32le"),
        "{a}"
    );
}

#[test]
fn encoder_failure_names_its_message_and_decoder_failure_too() {
    let d = tempfile::tempdir().unwrap();
    let (_f, dir) = fixture(401);
    let src = dir.join("backings/backing.flac");
    let enc = script(
        d.path(),
        "ffmpeg",
        "echo 'No space left on device' >&2\nexit 1",
    );
    let part = d.path().join("out.mp3");
    let plan = count_in_plan(&map(0.0, 120.0), 44100, false).unwrap();
    let p = pipeline(&src, 44100, 2, plan.clone(), &part);
    let args = encoder_args(ExportKind::Mp3, 44100, 2, &[], &part);
    let e = run(
        &p,
        Output::Encode { ffmpeg: enc, args },
        &AtomicBool::new(false),
        &mut no_progress(),
    )
    .unwrap_err();
    assert_eq!(e, "Cannot encode: No space left on device");

    // A decoder that fails.
    let bad = script(d.path(), "bad", "echo 'broken file' >&2\nexit 1");
    let mut p = pipeline(&src, 44100, 2, plan, &part);
    p.ffmpeg = bad;
    let w = WavWriter::create(&part, 44100).unwrap();
    let e = run(
        &p,
        Output::Wav(w),
        &AtomicBool::new(false),
        &mut no_progress(),
    )
    .unwrap_err();
    assert_eq!(e, "Cannot decode backing.flac: broken file");
}

#[test]
fn progress_is_reported_up_to_the_end() {
    let (_d, dir) = fixture(401);
    let src = dir.join("backings/backing.flac");
    let plan = count_in_plan(&map(0.0, 120.0), 44100, false).unwrap();
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("o.wav");
    let w = WavWriter::create(&part, 44100).unwrap();
    let p = pipeline(&src, 44100, 2, plan, &part);
    let mut last = 0;
    let mut calls = 0;
    run(&p, Output::Wav(w), &AtomicBool::new(false), &mut |f| {
        assert!(f >= last);
        last = f;
        calls += 1;
    })
    .unwrap();
    assert_eq!(last, 352800);
    assert!(calls > 10);
}

#[test]
fn set_first_beat_wav_drops_the_noisy_lead_in() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("noisy-intro.flac");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/first-beat/noisy-intro.flac"),
        &src,
    )
    .unwrap();
    let mut m = map(1200.0, 120.0);
    m.segments[0].found_ms = Some(1200.0);
    let plan = count_in_plan(&m, 44100, false).unwrap();
    let part = d.path().join("out.wav");
    let w = WavWriter::create(&part, 44100).unwrap();
    let p = pipeline(&src, 44100, 2, plan.clone(), &part);
    let stats = run(
        &p,
        Output::Wav(w),
        &AtomicBool::new(false),
        &mut no_progress(),
    )
    .unwrap();
    assert_eq!(stats.frames, 176400 + 229320 - 52920);
    let bytes = std::fs::read(&part).unwrap();
    let got: Vec<f32> = bytes[44..]
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    assert_eq!(got.len() as u64, stats.frames * 2);
    let lead = plan.lead_frames as usize;
    let click = Click::new(44100).samples().to_vec();
    let mut want_lead = vec![0.0f32; lead * 2];
    mix_ticks(&mut want_lead, 2, 0, &plan.ticks, &click);
    assert!(
        got[..lead * 2] == want_lead[..],
        "lead is silence plus ticks"
    );
    let src_pcm = reference(&src, 44100, 2);
    assert_eq!(src_pcm.len(), 229320 * 2);
    assert!(
        got[lead * 2..] == src_pcm[52920 * 2..],
        "audio from the first beat, bit-exact"
    );
}

// ---- a loop's layout ----

/// Runs a loop's layout to a WAV in `dir`; returns the stats and the samples.
fn render_cut(p: &Pipeline, cancel: &AtomicBool) -> Result<(RunStats, Vec<f32>), String> {
    let w = WavWriter::create(&p.part, p.rate).unwrap();
    let stats = run(p, Output::Wav(w), cancel, &mut no_progress())?;
    let samples = std::fs::read(&p.part).unwrap()[44..]
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    Ok((stats, samples))
}

fn cut_pipeline(src: &Path, cut: &LoopCut, dir: &Path) -> Pipeline {
    let none = count_in_plan(&map(0.0, 120.0), 44100, false).unwrap();
    let mut p = pipeline(src, 44100, 2, none, &dir.join("cut.wav"));
    p.layout = Layout::from(cut);
    p
}

#[test]
fn a_cut_is_the_same_slice_of_the_source() {
    let cut = LoopCut {
        from: 11_032,
        frames: 44_113,
        to_end: false,
        count_in: None,
    };
    for (n, file) in [
        (401, "backings/backing.flac"),
        (403, "backing.mp3"),
        (405, "backing.flac"),
    ] {
        let (_d, dir) = fixture(n);
        let src = dir.join(file);
        let out = tempfile::tempdir().unwrap();
        let p = cut_pipeline(&src, &cut, out.path());
        let (stats, got) = render_cut(&p, &AtomicBool::new(false)).unwrap();
        assert_eq!(stats.frames, cut.frames, "{n}");
        let all = reference(&src, 44100, 2);
        let from = cut.from as usize * 2;
        assert!(
            got == all[from..from + cut.frames as usize * 2],
            "{n}: samples differ"
        );
    }
}

#[test]
fn a_cut_with_a_count_in_has_the_clicks_before_the_slice() {
    let count_in = players_count_in(120.0, 44100);
    let cut = LoopCut {
        from: 22_050,
        frames: 44_100,
        to_end: false,
        count_in: Some(count_in),
    };
    let (_d, dir) = fixture(401);
    let src = dir.join("backings/backing.flac");
    let out = tempfile::tempdir().unwrap();
    let p = cut_pipeline(&src, &cut, out.path());
    let (stats, got) = render_cut(&p, &AtomicBool::new(false)).unwrap();
    let lead = count_in.start as usize * 2;
    assert_eq!(stats.frames, count_in.start + cut.frames);
    let mut clicks = vec![0.0f32; lead];
    let click = Click::new(44100).samples().to_vec();
    mix_ticks(&mut clicks, 2, 0, &count_in.clicks, &click);
    assert!(got[..lead] == clicks[..], "lead is the six clicks only");
    let all = reference(&src, 44100, 2);
    assert!(got[lead..] == all[22_050 * 2..66_150 * 2]);
}

#[test]
fn a_take_longer_than_the_source_returns_what_exists() {
    let (_d, dir) = fixture(401);
    let src = dir.join("backings/backing.flac");
    let cut = LoopCut {
        from: 44_100,
        frames: 100 * 44_100,
        to_end: false,
        count_in: None,
    };
    let out = tempfile::tempdir().unwrap();
    let p = cut_pipeline(&src, &cut, out.path());
    let (stats, got) = render_cut(&p, &AtomicBool::new(false)).unwrap();
    let all = reference(&src, 44100, 2);
    assert!(got == all[44_100 * 2..]);
    assert_eq!(stats.frames, (all.len() / 2) as u64 - 44_100);
}

/// A decoder that never ends, and the file it writes its pid to.
fn endless_decoder(dir: &Path) -> (PathBuf, PathBuf) {
    let pidfile = dir.join("pid");
    let body = format!("echo $$ > {}\nexec cat /dev/zero", pidfile.display());
    (script(dir, "endless", &body), pidfile)
}

fn pid_in(file: &Path) -> u32 {
    std::fs::read_to_string(file)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn the_decoder_is_stopped_once_the_take_is_reached() {
    let d = tempfile::tempdir().unwrap();
    let (fake, pidfile) = endless_decoder(d.path());
    let cut = LoopCut {
        from: 1000,
        frames: 100_000,
        to_end: false,
        count_in: None,
    };
    let mut p = cut_pipeline(Path::new("/x/song.flac"), &cut, d.path());
    p.ffmpeg = fake;
    let t0 = Instant::now();
    let (stats, got) = render_cut(&p, &AtomicBool::new(false)).unwrap();
    assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
    assert_eq!((stats.frames, got.len()), (100_000, 200_000));
    assert!(!alive(pid_in(&pidfile)));
}

#[test]
fn a_cancel_while_frames_are_being_dropped() {
    let d = tempfile::tempdir().unwrap();
    let (fake, pidfile) = endless_decoder(d.path());
    let cut = LoopCut {
        from: u64::MAX,
        frames: 1,
        to_end: false,
        count_in: None,
    };
    let mut p = cut_pipeline(Path::new("/x/song.flac"), &cut, d.path());
    p.ffmpeg = fake;
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        c2.store(true, Ordering::SeqCst);
    });
    let e = render_cut(&p, &cancel).unwrap_err();
    t.join().unwrap();
    assert_eq!(e, CANCELLED);
    assert!(!alive(pid_in(&pidfile)));
}

#[test]
fn a_full_drive_is_reported_and_stops_the_decoder() {
    let d = tempfile::tempdir().unwrap();
    let (fake, pidfile) = endless_decoder(d.path());
    let cut = LoopCut {
        from: 0,
        frames: 10_000_000,
        to_end: false,
        count_in: None,
    };
    let mut p = cut_pipeline(Path::new("/x/song.flac"), &cut, d.path());
    p.ffmpeg = fake;
    // Every write to /dev/full fails as on a full drive.
    p.part = PathBuf::from("/dev/full");
    let w = WavWriter::create(&p.part, 44100).unwrap();
    let e = run(
        &p,
        Output::Wav(w),
        &AtomicBool::new(false),
        &mut no_progress(),
    )
    .unwrap_err();
    assert!(e.starts_with("Cannot write "), "{e}");
    assert!(e.contains("No space left on device"), "{e}");
    assert!(!alive(pid_in(&pidfile)));
}
