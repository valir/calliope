//! Matches a tab with the stems of a recording from the command line, and compares the bar times
//! with known ones. Writes nothing.
//!
//!     align <events.json> <folder with guitar.flac, bass.flac, ...> [--full-audio]
//!           [--reference bars.json] [--bars 158-181,200-210]
//!
//! `events.json` is what `node scripts/tab-events.mjs <tab>` writes (in src/calliope-gui).
//! `--full-audio` compares every group with `audio.flac` or `original.flac` of the folder, or
//! else with all its stems added up. `bars.json`: `{"bars": [seconds, ...]}`, the start of every
//! played bar and then the end of the last one. `--bars`: ranges of played bars (from 1, both ends
//! in them) to say the red notes of.
//!
//! Per lane of a guitar or bass: `red lane=.. group=.. judged=.. chords=.. red=.. share=..` (share in
//! percent of the chords not heard); per bar whose notes are all red `doubtful bar=.. rule=..`; per
//! range of `--bars` `range bars=a-b doubtful=.. chords=.. red=.. share=..`. The last line has the numbers as `key=value`. Exit code 0: matched, 3: refused, 1: error.
//! Run it with `--release` for times that mean something.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use calliope_tabsync::{
    align, heard, Alignment, AudioFeatures, Doubt, Fit, Group, Progress, Refusal, Tab, TabEvents,
};

const USAGE: &str =
    "usage: align <events.json> <stems folder> [--full-audio] [--reference <json>] [--bars a-b,...]";
const STEMS: [&str; 6] = ["guitar", "bass", "drums", "vocals", "other", "piano"];
const REFUSED: u8 = 3;
/// Longer files are refused by the matching; no need to read more than this.
const MAX_SECONDS: usize = 20 * 60;

struct Args {
    events: String,
    folder: String,
    full_audio: bool,
    reference: Option<String>,
    /// Ranges of played bars from 1, both ends in them.
    ranges: Vec<(usize, usize)>,
}

/// `a-b,c-d`; a single number is a range of one bar.
fn parse_ranges(text: &str) -> Option<Vec<(usize, usize)>> {
    text.split(',')
        .map(|r| {
            let (a, b) = r.split_once('-').unwrap_or((r, r));
            let (a, b) = (a.parse().ok()?, b.parse().ok()?);
            (1 <= a && a <= b).then_some((a, b))
        })
        .collect()
}

fn parse(args: &[String]) -> Result<Args, String> {
    let (mut paths, mut full_audio, mut reference) = (Vec::new(), false, None);
    let mut ranges = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--full-audio" => full_audio = true,
            "--reference" => reference = Some(rest.next().ok_or(USAGE)?.clone()),
            "--bars" => ranges = rest.next().and_then(|t| parse_ranges(t)).ok_or(USAGE)?,
            a if a.starts_with("--") => return Err(USAGE.into()),
            _ => paths.push(arg.clone()),
        }
    }
    let [events, folder] = paths.try_into().map_err(|_| USAGE.to_string())?;
    Ok(Args {
        events,
        folder,
        full_audio,
        reference,
        ranges,
    })
}

/// Mono samples (full scale is 1) and the sample rate.
struct Audio {
    samples: Vec<f32>,
    rate: u32,
}

/// `None` when there is no such file.
fn read_flac(path: &Path) -> Result<Option<Audio>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let fail = |e: claxon::Error| format!("{}: {e}", path.display());
    let mut reader = claxon::FlacReader::open(path).map_err(fail)?;
    let info = reader.streaminfo();
    let channels = info.channels as usize;
    let scale = 1.0 / (1u64 << (info.bits_per_sample - 1)) as f32;
    let most = (MAX_SECONDS * info.sample_rate as usize + 1) * channels;
    let mut samples = Vec::new();
    let (mut sum, mut in_frame) = (0.0f32, 0);
    for sample in reader.samples().take(most) {
        sum += sample.map_err(fail)? as f32 * scale;
        in_frame += 1;
        if in_frame == channels {
            samples.push(sum / channels as f32);
            (sum, in_frame) = (0.0, 0);
        }
    }
    Ok(Some(Audio {
        samples,
        rate: info.sample_rate,
    }))
}

/// The files that are there, added up.
fn read_sum(folder: &Path, names: &[&str]) -> Result<Option<Audio>, String> {
    let mut sum: Option<Audio> = None;
    for name in names {
        let Some(mut audio) = read_flac(&folder.join(format!("{name}.flac")))? else {
            continue;
        };
        if let Some(before) = &sum {
            if before.rate != audio.rate {
                return Err(format!("{name}.flac has another sample rate"));
            }
            if audio.samples.len() < before.samples.len() {
                audio.samples.resize(before.samples.len(), 0.0);
            }
            for (a, b) in audio.samples.iter_mut().zip(&before.samples) {
                *a += b;
            }
        }
        sum = Some(audio);
    }
    Ok(sum)
}

/// The features of the folder's audio, and the seconds spent reading the files.
fn features(folder: &Path, full_audio: bool) -> Result<(AudioFeatures, f64), String> {
    let cancel = AtomicBool::new(false);
    let mut reading = 0.0;
    let mut read = |names: &[&str]| {
        let start = Instant::now();
        let audio = read_sum(folder, names);
        reading += start.elapsed().as_secs_f64();
        audio
    };
    let mut out = match full_audio {
        true => AudioFeatures::of_full_audio(),
        false => AudioFeatures::new(),
    };
    let mut found = false;
    let mut add = |group, audio: &Audio| {
        found = true;
        out.add(group, &audio.samples, audio.rate, &cancel)
            .map_err(|e| e.to_string())
    };
    let groups = [Group::Guitar, Group::Bass, Group::Drums, Group::Rest];
    if full_audio {
        let mut mix = read(&["audio"])?;
        if mix.is_none() {
            mix = read(&["original"])?;
        }
        if mix.is_none() {
            mix = read(&STEMS)?;
        }
        if let Some(mix) = mix {
            for group in groups {
                add(group, &mix)?;
            }
        }
    } else {
        let names: [&[&str]; 4] = [&["guitar"], &["bass"], &["drums"], &STEMS[3..]];
        for (group, names) in groups.into_iter().zip(names) {
            if let Some(audio) = read(names)? {
                add(group, &audio)?;
            }
        }
    }
    if !found {
        return Err(format!("no FLAC files in {}", folder.display()));
    }
    out.finish();
    Ok((out, reading))
}

/// `{"bars": [...]}`; a bar without a time may be `null` or `NaN` (as Python writes it).
fn read_reference(path: &str) -> Result<Vec<Option<f64>>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&text.replace("NaN", "null")).map_err(|e| format!("{path}: {e}"))?;
    let bars = value["bars"]
        .as_array()
        .ok_or_else(|| format!("{path}: no \"bars\""))?;
    bars.iter()
        .map(|b| match b.is_null() || b.is_number() {
            true => Ok(b.as_f64()),
            false => Err(format!("{path}: \"bars\" has something that is not a time")),
        })
        .collect()
}

/// Peak memory of this process in MB (Linux), 0 where it cannot be told.
fn peak_mb() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))
        .and_then(|v| v.trim().trim_end_matches(" kB").parse::<u64>().ok())
        .map_or(0, |kb| kb.div_ceil(1024))
}

fn fit_values(fit: &Fit) -> String {
    format!(
        "key={} tempo={:.4} margin={:.4} q={:.4} coverage={:.3}",
        fit.key, fit.tempo, fit.margin, fit.q, fit.coverage
    )
}

/// Prints how far the bars are from the reference; returns the shares for the last line.
fn compare(
    got: &Alignment,
    reference: &[Option<f64>],
    out: &mut dyn Write,
) -> Result<String, String> {
    let count = got.bars.len();
    if reference.len() != count && reference.len() != count + 1 {
        return Err(format!(
            "the reference has {} times, the tab {count} bars",
            reference.len()
        ));
    }
    // Bar, ours, theirs, difference; a bar we have no time for is infinitely far.
    let mut off: Vec<(usize, Option<f64>, f64, f64)> = got
        .bars
        .iter()
        .zip(reference)
        .enumerate()
        .filter_map(|(q, (&ours, &theirs))| {
            let theirs = theirs?;
            let d = ours.map_or(f64::INFINITY, |t| t - theirs);
            Some((q + 1, ours, theirs, d))
        })
        .collect();
    let total = off.len().max(1) as f64;
    let share =
        |limit: f64| 100.0 * off.iter().filter(|b| b.3.abs() <= limit).count() as f64 / total;
    let shares = format!(
        "compared={} within20={:.1} within50={:.1} within100={:.1}",
        off.len(),
        share(0.02),
        share(0.05),
        share(0.1)
    );
    off.sort_by(|a, b| b.3.abs().total_cmp(&a.3.abs()).then(a.0.cmp(&b.0)));
    let write = |e: std::io::Error| e.to_string();
    writeln!(out, "against the reference: {shares}").map_err(write)?;
    for (bar, ours, theirs, d) in off.iter().take(5) {
        match ours {
            Some(t) => writeln!(
                out,
                "  bar {bar}: {t:.3} s, reference {theirs:.3} s ({:+.0} ms)",
                d * 1e3
            ),
            None => writeln!(out, "  bar {bar}: no time, reference {theirs:.3} s"),
        }
        .map_err(write)?;
    }
    Ok(shares)
}

/// Writes the red notes and the doubtful bars; returns the counts for the last line.
fn red(
    tab: &Tab,
    audio: &AudioFeatures,
    got: &Alignment,
    ranges: &[(usize, usize)],
    out: &mut dyn Write,
) -> Result<String, String> {
    let write = |e: std::io::Error| e.to_string();
    let share = |red: usize, chords: usize| 100.0 * red as f64 / chords.max(1) as f64;
    let judged = heard(tab, audio, got);
    let mut lanes: Vec<_> = tab.lanes().to_vec();
    lanes.sort_by_key(|l| l.index);
    let (mut chords, mut unheard) = (0, 0);
    for lane in &lanes {
        let group = match Group::of(lane) {
            Group::Guitar => "guitar",
            Group::Bass => "bass",
            _ => continue,
        };
        let found = judged.iter().find(|l| l.lane == lane.index);
        let (n, red) = found.map_or((0, 0), |l| (l.chords, l.unheard.len()));
        (chords, unheard) = (chords + n, unheard + red);
        writeln!(
            out,
            "red lane={} group={group} judged={} chords={n} red={red} share={:.2} spread={:.2}",
            lane.index,
            found.is_some(),
            share(red, n),
            found.map_or(0.0, |l| l.spread),
        )
        .map_err(write)?;
    }
    for (&bar, doubt) in &got.doubtful {
        writeln!(out, "doubtful bar={} rule={}", bar + 1, doubt.as_str()).map_err(write)?;
    }
    for &(a, b) in ranges {
        let bars = a - 1..b.min(tab.bars().len());
        // The judged chords that start in these bars.
        let mut inside: Vec<(u32, u32)> = tab
            .notes()
            .iter()
            .filter(|n| judged.iter().any(|l| l.lane == n[3]))
            .filter(|n| {
                let q = tab.bars().partition_point(|bar| bar[0] <= n[0]) - 1;
                bars.contains(&q) && got.bars[q].is_some()
            })
            .map(|n| (n[3], n[0]))
            .collect();
        inside.sort_unstable();
        inside.dedup();
        let red = inside
            .iter()
            .filter(|c| got.unheard.binary_search(c).is_ok())
            .count();
        writeln!(
            out,
            "range bars={a}-{b} doubtful={} chords={} red={red} share={:.2}",
            got.doubtful.keys().filter(|q| bars.contains(q)).count(),
            inside.len(),
            share(red, inside.len()),
        )
        .map_err(write)?;
    }
    let time = got.doubtful.values().filter(|&&d| d == Doubt::Time).count();
    Ok(format!(
        "doubtful={} time={time} chords={chords} red={unheard} red_share={:.2}",
        got.doubtful.len(),
        share(unheard, chords)
    ))
}

fn matched(args: &Args, out: &mut dyn Write) -> Result<u8, String> {
    let write = |e: std::io::Error| e.to_string();
    let text = fs::read_to_string(&args.events).map_err(|e| format!("{}: {e}", args.events))?;
    let events: TabEvents =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", args.events))?;
    let tab = Tab::new(&events)?;
    let reference = args.reference.as_deref().map(read_reference).transpose()?;

    let start = Instant::now();
    let (audio, reading) = features(Path::new(&args.folder), args.full_audio)?;
    let spectra = start.elapsed().as_secs_f64() - reading;
    let cancel = AtomicBool::new(false);
    let report = |_| {};
    let matching = Instant::now();
    let result = align(&tab, &audio, &Progress::new(&cancel, &report));
    let matching = matching.elapsed().as_secs_f64();
    let seconds = start.elapsed().as_secs_f64();
    let peak = peak_mb();
    writeln!(
        out,
        "reading {reading:.2} s, features {spectra:.2} s, matching {matching:.2} s; peak memory {peak} MB"
    )
    .map_err(write)?;
    let cost = format!("seconds={seconds:.2} peak_mb={peak}");

    let got = match result {
        Ok(got) => got,
        Err(refusal) => {
            writeln!(out, "{refusal}").map_err(write)?;
            let what = match refusal {
                Refusal::DoesNotFit(fit) => format!("reason=does_not_fit {}", fit_values(&fit)),
                Refusal::NothingToCompare => "reason=nothing_to_compare".into(),
                Refusal::Cancelled => return Err(refusal.to_string()),
            };
            writeln!(out, "result=refused {what} {cost}").map_err(write)?;
            return Ok(REFUSED);
        }
    };

    let missing: Vec<usize> = (1..=got.bars.len())
        .filter(|&q| got.bars[q - 1].is_none())
        .collect();
    if !missing.is_empty() {
        writeln!(out, "bars not in the recording: {missing:?}").map_err(write)?;
    }
    for &(bar, end) in &got.holes {
        let next = got.bars[bar + 1..]
            .iter()
            .find_map(|&t| t)
            .unwrap_or(got.end);
        writeln!(
            out,
            "hole after bar {}: {:.1} s from {end:.1} s are not in the tab",
            bar + 1,
            next - end
        )
        .map_err(write)?;
    }
    let shares = match &reference {
        Some(reference) => format!(" {}", compare(&got, reference, out)?),
        None => String::new(),
    };
    let marks = red(&tab, &audio, &got, &args.ranges, out)?;
    let timed: Vec<f64> = got.bars.iter().filter_map(|&t| t).collect();
    writeln!(
        out,
        "result=match {} bars={} missing={} holes={} weak={} first={:.3} last={:.3} end={:.3} {marks} {cost}{shares}",
        fit_values(&got.fit),
        got.bars.len(),
        missing.len(),
        got.holes.len(),
        got.weak,
        timed.first().copied().unwrap_or(0.0),
        timed.last().copied().unwrap_or(0.0),
        got.end,
    )
    .map_err(write)?;
    Ok(0)
}

/// The exit code.
fn run(args: &[String], out: &mut dyn Write) -> u8 {
    parse(args)
        .and_then(|args| matched(&args, out))
        .unwrap_or_else(|e| {
            eprintln!("error: {e}");
            // The exit code says it too.
            let _ = writeln!(out, "result=error");
            1
        })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(run(&args, &mut std::io::stdout()))
}

#[cfg(all(test, feature = "synth"))]
mod tests {
    use std::path::PathBuf;

    use calliope_tabsync::synth::{clock, render, song, RATE};
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;

    use super::*;

    /// A folder of this test run, removed at the end.
    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_flac(path: &Path, samples: &[f32]) {
        let samples: Vec<i32> = samples.iter().map(|&s| (s * 16_000.0) as i32).collect();
        let config = flacenc::config::Encoder::default().into_verified().unwrap();
        let source = flacenc::source::MemSource::from_samples(&samples, 1, 16, RATE as usize);
        let stream =
            flacenc::encode_with_fixed_block_size(&config, source, config.block_size).unwrap();
        let mut sink = flacenc::bitsink::ByteSink::new();
        stream.write(&mut sink).unwrap();
        fs::write(path, sink.as_slice()).unwrap();
    }

    fn call(args: &[&str]) -> (u8, String) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let mut out = Vec::new();
        let code = run(&args, &mut out);
        (code, String::from_utf8(out).unwrap())
    }

    #[test]
    fn runs_on_a_folder_of_the_generated_band() {
        let folder = Folder(
            std::env::temp_dir().join(format!("calliope-tabsync-align-{}", std::process::id())),
        );
        let dir = &folder.0;
        fs::create_dir_all(dir).unwrap();
        let (events, times) = (song(0, 48), clock(0, 48));
        for (group, samples) in render(&events, &times, 0) {
            let name = match group {
                Group::Guitar => "guitar",
                Group::Bass => "bass",
                Group::Drums => "drums",
                Group::Rest => "other",
            };
            write_flac(&dir.join(format!("{name}.flac")), &samples);
        }
        let file = |name: &str, text: String| {
            let path = dir.join(name);
            fs::write(&path, text).unwrap();
            path.to_str().unwrap().to_string()
        };
        let tab = file("events.json", serde_json::to_string(&events).unwrap());
        let other = file("other.json", serde_json::to_string(&song(1, 48)).unwrap());
        let reference = file(
            "bars.json",
            serde_json::json!({ "bars": times }).to_string(),
        );
        let dir = dir.to_str().unwrap();

        for full in [false, true] {
            let mut args = vec![tab.as_str(), dir, "--reference", &reference];
            if full {
                args.push("--full-audio");
            }
            args.extend(["--bars", "9-16,48"]);
            let (code, text) = call(&args);
            println!("{text}");
            assert_eq!(code, 0, "{text}");
            for part in [
                "red lane=0 group=guitar judged=true chords=384 red=0 share=0.00",
                "red lane=1 group=bass judged=true chords=192 red=0 share=0.00",
                "range bars=9-16 doubtful=0 chords=96 red=0 share=0.00",
                "range bars=48-48 doubtful=0 chords=12 red=0 share=0.00",
            ] {
                assert!(text.contains(part), "{part:?} not in {text:?}");
            }
            let last = text.lines().last().unwrap();
            for part in [
                "result=match key=0 ",
                " bars=48 missing=0 holes=0 ",
                " compared=48 ",
                " within50=100.0 ",
                " chords=576 red=0 red_share=0.00 ",
            ] {
                assert!(last.contains(part), "{part:?} not in {last:?}");
            }
        }

        let (code, text) = call(&[&other, dir]);
        assert_eq!(code, REFUSED, "{text}");
        assert!(text.contains("result=refused reason=does_not_fit key="));

        assert_eq!(call(&[&tab, "/nonexistent"]).0, 1);
        assert_eq!(call(&[&tab]).0, 1);
        for ranges in ["0-4", "5-2", "x", ""] {
            assert_eq!(call(&[&tab, dir, "--bars", ranges]).0, 1, "{ranges}");
        }
        assert_eq!(call(&[&tab, dir, "--reference", &tab]).0, 1);
    }
}
