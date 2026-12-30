//! The sync job (gui-tablature-sync plan 2.11): one at a time, on its own thread. It reads the
//! track's stems (or its full audio), matches the tab with `calliope-tabsync` and stores the result
//! in `tablature.json`. The features of the last synced recording stay in memory for points set by
//! hand. No Tauri. The repository lock is never held while computing.

use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use calliope_tabsync::Doubt as Found;
use calliope_tabsync::{
    align, rematch, Alignment, AudioFeatures, Fit, Group, PointError, Progress, Refusal, Tab,
};
use serde::Serialize;

use crate::import_job::{locked, RepoLock};
use crate::player_source;
use crate::repository::{Repository, TrackRecord};
use crate::stem_audio::StemReader;
use crate::tab_sync_store::{
    self, AudioId, Doubt, Status, StoredSync, SyncEntry, SyncView, TabId, MAX_MS,
};
use crate::tablature_state;

pub const BUSY_MESSAGE: &str = "Another sync is running.";
pub const CHANGED_MESSAGE: &str = "The track was changed meanwhile. Sync again.";
pub const NO_AUDIO_MESSAGE: &str = "This track has no audio.";
pub const NOT_SYNCED_MESSAGE: &str = "Sync the tab first.";
const TOO_LONG_MESSAGE: &str = "The recording is longer than 20 minutes.";
const PANIC_MESSAGE: &str = "The sync failed unexpectedly.";

/// Parts of the progress: reading, then matching, then the checks before saving.
const READ_END: f64 = 0.45;
const MATCH_END: f64 = 0.95;
/// At most 10 progress messages a second.
const THROTTLE: Duration = Duration::from_millis(100);
/// Longer recordings are not matched.
const MAX_SECONDS: u64 = 20 * 60;
/// Higher sample rates are refused, so that the length limit also limits the memory.
const MAX_RATE: u32 = 192_000;
/// Frames read between two looks at the cancel flag.
const BLOCK: usize = 65_536;
const READERS: usize = 2;

/// What the progress channel carries. `Done`, `Failed` and `Cancelled` come once, at the end.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "phase", rename_all = "lowercase")]
pub enum SyncEvent {
    Progress {
        fraction: f64,
    },
    /// `dropped`: points set by hand that a new sync could not keep, because the recording has
    /// changed; else 0.
    Done {
        view: SyncView,
        dropped: u32,
    },
    Failed {
        message: String,
    },
    Cancelled,
}

pub type Sink = Arc<dyn Fn(SyncEvent) + Send + Sync>;

/// The job that is running.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Running {
    pub id: String,
    pub name: String,
    pub progress: f64,
}

/// The audio a track is matched with: per group the files whose sum it is compared with, relative
/// to the track folder.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sources {
    full_audio: bool,
    /// With `full_audio` one entry, used for every group.
    groups: Vec<(Group, Vec<String>)>,
}

impl Sources {
    /// The stems that are there; without any, `audio`, else `original` (plan 2.4 "Groups").
    pub(crate) fn of(record: &TrackRecord) -> Result<Sources, String> {
        let present = |f: &str| !record.missing.iter().any(|m| m == f);
        let stem = |name: &str| {
            record
                .stems
                .iter()
                .find(|s| s.name == name && present(&s.file))
                .map(|s| s.file.clone())
        };
        let wanted: [(Group, &[&str]); 4] = [
            (Group::Guitar, &["guitar"]),
            (Group::Bass, &["bass"]),
            (Group::Drums, &["drums"]),
            (Group::Rest, &["vocals", "other", "piano"]),
        ];
        let groups: Vec<_> = wanted
            .into_iter()
            .map(|(g, names)| (g, names.iter().filter_map(|n| stem(n)).collect::<Vec<_>>()))
            .filter(|(_, files)| !files.is_empty())
            .collect();
        if !groups.is_empty() {
            return Ok(Sources {
                full_audio: false,
                groups,
            });
        }
        let full = [&record.audio, &record.original]
            .into_iter()
            .flatten()
            .find(|f| present(f))
            .ok_or(NO_AUDIO_MESSAGE)?;
        Ok(Sources {
            full_audio: true,
            groups: vec![(Group::Guitar, vec![full.clone()])],
        })
    }

    fn files(&self) -> impl Iterator<Item = &String> {
        self.groups.iter().flat_map(|g| &g.1)
    }

    fn stem_count(&self) -> usize {
        match self.full_audio {
            true => 0,
            false => self.files().count(),
        }
    }

    fn ids(&self, dir: &Path) -> Result<Vec<AudioId>, String> {
        self.files()
            .map(|f| tab_sync_store::audio_id(dir, f))
            .collect()
    }
}

/// What the cached features were made from.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    dir: PathBuf,
    sources: Sources,
    ids: Vec<AudioId>,
}

type Cache = Arc<Mutex<Option<(Key, Arc<AudioFeatures>)>>>;

/// The points set by hand that a new sync starts from.
#[derive(Default)]
struct Kept {
    points: BTreeMap<u32, u32>,
    /// They were set on another version of the recording: a refused one is left out.
    taken_over: bool,
    /// How many could not be taken over at all.
    dropped: u32,
}

/// What the job does with the tab.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Action {
    /// `keep`: points set by hand stay.
    Sync { keep: bool },
    /// Sets (`Some`) or removes a point.
    Point { bar: u32, ms: Option<u32> },
}

/// What a job works on, checked by the caller.
pub(crate) struct Task {
    pub(crate) root: PathBuf,
    pub(crate) dir: PathBuf,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) tab: Tab,
    pub(crate) sources: Sources,
    pub(crate) action: Action,
}

struct Job {
    id: String,
    name: String,
    progress: f64,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Inner {
    /// The one slot: `Some` while a job runs.
    job: Option<Job>,
    thread: Option<JoinHandle<()>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The managed state of the tab sync.
pub struct TabSyncState {
    repo_lock: Arc<dyn RepoLock>,
    ffmpeg: Option<PathBuf>,
    inner: Arc<Mutex<Inner>>,
    cache: Cache,
    throttle: Duration,
}

impl TabSyncState {
    /// `repo_lock` is `RepoState::repo_lock`; `ffmpeg` decodes audio that is not FLAC.
    pub fn new(repo_lock: Arc<dyn RepoLock>, ffmpeg: Option<PathBuf>) -> TabSyncState {
        TabSyncState {
            repo_lock,
            ffmpeg,
            inner: Arc::default(),
            cache: Arc::default(),
            throttle: THROTTLE,
        }
    }

    /// The least time between two progress messages (tests use zero).
    pub fn with_throttle(mut self, throttle: Duration) -> TabSyncState {
        self.throttle = throttle;
        self
    }

    pub fn running(&self) -> Option<Running> {
        lock(&self.inner).job.as_ref().map(|j| Running {
            id: j.id.clone(),
            name: j.name.clone(),
            progress: j.progress,
        })
    }

    pub(crate) fn start(&self, task: Task, sink: Sink) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        if inner.job.is_some() {
            return Err(BUSY_MESSAGE.into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let work = Work {
            task,
            cancel: cancel.clone(),
            repo_lock: self.repo_lock.clone(),
            ffmpeg: self.ffmpeg.clone(),
            inner: self.inner.clone(),
            cache: self.cache.clone(),
            sink,
            throttle: self.throttle,
            sent: Mutex::new((None, 0.0)),
        };
        inner.job = Some(Job {
            id: work.task.id.clone(),
            name: work.task.name.clone(),
            progress: 0.0,
            cancel,
        });
        match thread::Builder::new()
            .name("tabsync".into())
            .spawn(move || work.run())
        {
            Ok(handle) => inner.thread = Some(handle),
            Err(e) => {
                inner.job = None;
                return Err(format!("cannot start the sync: {e}"));
            }
        }
        Ok(())
    }

    /// Asks the running job to stop; it sends `Cancelled` and frees the slot.
    pub fn cancel(&self) {
        if let Some(job) = &lock(&self.inner).job {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// App exit: cancels and waits up to `cap` for the job's thread.
    pub fn shutdown(&self, cap: Duration) -> bool {
        self.cancel();
        let Some(thread) = lock(&self.inner).thread.take() else {
            return true;
        };
        let end = Instant::now() + cap;
        while !thread.is_finished() {
            if Instant::now() >= end {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = thread.join();
        true
    }
}

/// Why a job ended without a result.
enum Stop {
    Cancelled,
    Failed(String),
}

impl From<String> for Stop {
    fn from(message: String) -> Stop {
        Stop::Failed(message)
    }
}

/// The matching counts the bars as played, the user as they are written in the tab.
fn point_refused(tab: &Tab, e: PointError) -> Stop {
    let written = |q: usize| tab.bars().get(q).map_or(q, |b| b[2] as usize);
    let e = match e {
        PointError::Cancelled => return Stop::Cancelled,
        PointError::Outside { bar, length_ms } => PointError::Outside {
            bar: written(bar),
            length_ms,
        },
        PointError::TooNear { bar, other, ms } => PointError::TooNear {
            bar: written(bar),
            other: written(other),
            ms,
        },
        PointError::NoSuchBar => e,
    };
    Stop::Failed(e.to_string())
}

fn ms(seconds: f64) -> u32 {
    // `as` saturates and takes NaN to 0.
    ((seconds * 1000.0).round() as u32).min(MAX_MS)
}

/// The matching and the storage each have their own type for the reason of a red bar.
fn stored_doubt(d: Found) -> Doubt {
    match d {
        Found::Hole => Doubt::Hole,
        Found::Missing => Doubt::Missing,
        Found::Time => Doubt::Time,
    }
}

fn found_doubt(d: Doubt) -> Found {
    match d {
        Doubt::Hole => Found::Hole,
        Doubt::Missing => Found::Missing,
        Doubt::Time => Found::Time,
    }
}

fn view_of(a: &Alignment) -> SyncView {
    SyncView {
        bars: a.bars.iter().map(|b| b.map(ms)).collect(),
        end: ms(a.end),
        holes: a.holes.iter().map(|&(q, t)| (q as u32, ms(t))).collect(),
        points: a.points.iter().map(|(&q, &t)| (q as u32, t)).collect(),
        key: a.fit.key,
        tempo: a.fit.tempo,
        margin: a.fit.margin,
        q: a.fit.q,
        weak: a.weak,
        doubtful: a
            .doubtful
            .iter()
            .map(|(&q, &d)| (q as u32, stored_doubt(d)))
            .collect(),
        unheard: a.unheard.iter().map(|&(lane, tick)| [lane, tick]).collect(),
    }
}

/// A stored result as the matching takes it. The coverage is not stored and not used.
fn alignment_of(v: &SyncView) -> Alignment {
    let seconds = |t: u32| f64::from(t) / 1000.0;
    Alignment {
        bars: v.bars.iter().map(|b| b.map(seconds)).collect(),
        end: seconds(v.end),
        holes: v
            .holes
            .iter()
            .map(|(&q, &t)| (q as usize, seconds(t)))
            .collect(),
        fit: Fit {
            key: v.key,
            tempo: v.tempo,
            margin: v.margin,
            q: v.q,
            coverage: 1.0,
        },
        weak: v.weak,
        doubtful: v
            .doubtful
            .iter()
            .map(|(&q, &d)| (q as usize, found_doubt(d)))
            .collect(),
        unheard: v.unheard.iter().map(|&[lane, tick]| (lane, tick)).collect(),
        points: v.points.iter().map(|(&q, &t)| (q as usize, t)).collect(),
    }
}

/// Mono samples (full scale is 1) and the sample rate.
struct Mono {
    samples: Vec<f32>,
    rate: u32,
}

struct Work {
    task: Task,
    cancel: Arc<AtomicBool>,
    repo_lock: Arc<dyn RepoLock>,
    ffmpeg: Option<PathBuf>,
    inner: Arc<Mutex<Inner>>,
    cache: Cache,
    sink: Sink,
    throttle: Duration,
    /// When the last progress was sent, and the highest fraction so far.
    sent: Mutex<(Option<Instant>, f64)>,
}

impl Work {
    fn run(self) {
        let result = panic::catch_unwind(AssertUnwindSafe(|| self.work()))
            .unwrap_or_else(|_| Err(Stop::Failed(PANIC_MESSAGE.into())));
        let event = match result {
            Ok((view, dropped)) => SyncEvent::Done { view, dropped },
            Err(Stop::Cancelled) => {
                eprintln!("calliope: tabsync cancelled");
                SyncEvent::Cancelled
            }
            Err(Stop::Failed(message)) => {
                eprintln!("calliope: tabsync failed id={} {message}", self.task.id);
                SyncEvent::Failed { message }
            }
        };
        // Free before the message, so that whoever gets it can start the next one.
        lock(&self.inner).job = None;
        (self.sink)(event);
    }

    fn go_on(&self) -> Result<(), Stop> {
        match self.cancel.load(Ordering::SeqCst) {
            true => Err(Stop::Cancelled),
            false => Ok(()),
        }
    }

    fn progress(&self, fraction: f64) {
        // Held while sending, so that the messages of two threads stay in order.
        let mut sent = lock(&self.sent);
        if fraction < sent.1 {
            return;
        }
        sent.1 = fraction;
        if let Some(job) = &mut lock(&self.inner).job {
            job.progress = fraction;
        }
        if sent.0.is_none_or(|at| at.elapsed() >= self.throttle) {
            sent.0 = Some(Instant::now());
            (self.sink)(SyncEvent::Progress { fraction });
        }
    }

    /// The entry of this tab as it is on disk.
    fn stored_sync(&self) -> SyncEntry {
        let task = &self.task;
        locked(&*self.repo_lock, || {
            tablature_state::load(&task.dir).0.sync(&task.name)
        })
    }

    /// The sync of this tab as it is on disk, when it still counts.
    fn current_sync(&self) -> Result<StoredSync, String> {
        let task = &self.task;
        let sync = match self.stored_sync() {
            SyncEntry::Stored(sync) => sync,
            SyncEntry::Newer => return Err(tab_sync_store::NOTE_NEWER_SYNC.into()),
            SyncEntry::None => return Err(NOT_SYNCED_MESSAGE.into()),
        };
        match tab_sync_store::status(&task.dir, &task.name, &sync) {
            Status::Current if sync.view.bars.len() == task.tab.bars().len() => Ok(*sync),
            Status::RecordingChanged => Err(tab_sync_store::NOTE_RECORDING_CHANGED.into()),
            _ => Err(NOT_SYNCED_MESSAGE.into()),
        }
    }

    /// The points to keep. After a change of the recording (the same tab) they are taken over
    /// when the files the sync was made from are all still FLAC files of the same length, and
    /// the track has not gone from its full audio to stems or back.
    fn kept_points(&self) -> Kept {
        let task = &self.task;
        let SyncEntry::Stored(sync) = self.stored_sync() else {
            return Kept::default();
        };
        let same_bars = sync.view.bars.len() == task.tab.bars().len();
        match tab_sync_store::status(&task.dir, &task.name, &sync) {
            Status::Current if same_bars => Kept {
                points: sync.view.points,
                ..Kept::default()
            },
            Status::RecordingChanged => {
                let same_length = |old: &AudioId| {
                    let now = tab_sync_store::audio_id(&task.dir, old.file());
                    matches!(
                        (old, now),
                        (AudioId::Flac { frames: a, .. }, Ok(AudioId::Flac { frames: b, .. }))
                            if *a == b && b > 0
                    ) && old.file().starts_with("stems/") != task.sources.full_audio
                };
                if same_bars && sync.audio.iter().all(same_length) {
                    Kept {
                        points: sync.view.points,
                        taken_over: true,
                        dropped: 0,
                    }
                } else {
                    Kept {
                        dropped: sync.view.points.len() as u32,
                        ..Kept::default()
                    }
                }
            }
            _ => Kept::default(),
        }
    }

    /// The result and the number of points that were not kept.
    fn work(&self) -> Result<(SyncView, u32), Stop> {
        let started = Instant::now();
        let task = &self.task;
        // The identities are taken before anything is read; they are compared again before saving.
        let tab_id = tab_sync_store::read_tab_id(&task.dir, &task.name)
            .map_err(|e| format!("cannot read {}: {e}", task.name))?;
        let ids = task.sources.ids(&task.dir)?;
        // Read before the work: what the job starts from.
        let before = match task.action {
            Action::Point { .. } => Some(self.current_sync()?),
            Action::Sync { .. } => None,
        };
        let kept = match task.action {
            Action::Sync { keep: true } => self.kept_points(),
            _ => Kept::default(),
        };
        eprintln!(
            "calliope: tabsync start id={} name={} notes={} bars={} stems={}",
            task.id,
            task.name,
            task.tab.notes().len(),
            task.tab.bars().len(),
            task.sources.stem_count()
        );
        self.progress(0.0);
        self.go_on()?;
        let audio = self.features(&ids)?;
        self.progress(READ_END);
        self.go_on()?;

        let mut dropped = kept.dropped;
        let view = match task.action {
            Action::Sync { .. } => {
                let (view, skipped) = self.matched(&audio, &kept)?;
                dropped += skipped;
                view
            }
            Action::Point { bar, ms: at } => {
                // `before` is `Some` for a point.
                let view = before.ok_or_else(|| NOT_SYNCED_MESSAGE.to_string())?.view;
                self.point(&audio, &view, bar, at)?
            }
        };

        self.progress(MATCH_END);
        self.go_on()?;
        self.save(tab_id, ids, &view)?;
        if let Action::Sync { .. } = task.action {
            let time = view.doubtful.values().filter(|&&d| d == Doubt::Time);
            eprintln!(
                "calliope: tabsync done id={} ms={} key={} tempo={:.4} margin={:.4} q={:.4} bars={} missing={} holes={} out_of_time={} unheard={}",
                task.id,
                started.elapsed().as_millis(),
                view.key,
                view.tempo,
                view.margin,
                view.q,
                view.bars.len(),
                view.bars.iter().filter(|b| b.is_none()).count(),
                view.holes.len(),
                time.count(),
                view.unheard.len()
            );
        }
        Ok((view, dropped))
    }

    /// Also gives the number of taken-over points that were refused and left out.
    fn matched(&self, audio: &AudioFeatures, kept: &Kept) -> Result<(SyncView, u32), Stop> {
        let report = |f: f64| self.progress(READ_END + (MATCH_END - READ_END) * f);
        let progress = Progress::new(&self.cancel, &report);
        let mut got = align(&self.task.tab, audio, &progress).map_err(|refusal| match refusal {
            Refusal::Cancelled => Stop::Cancelled,
            Refusal::DoesNotFit(fit) => {
                eprintln!(
                    "calliope: tabsync refused margin={:.4} q={:.4}",
                    fit.margin, fit.q
                );
                Stop::Failed(refusal.to_string())
            }
            Refusal::NothingToCompare => Stop::Failed(refusal.to_string()),
        })?;
        // In the order of the bars, each stretch is matched once with both its ends.
        let quiet = |_| {};
        let progress = Progress::new(&self.cancel, &quiet);
        let mut skipped = 0;
        for (&bar, &at) in &kept.points {
            // After an error `got` is unchanged.
            let set = rematch(
                &self.task.tab,
                audio,
                &mut got,
                bar as usize,
                Some(i64::from(at)),
                &progress,
            );
            match set {
                Ok(()) => {}
                Err(e) if kept.taken_over && e != PointError::Cancelled => skipped += 1,
                Err(e) => return Err(point_refused(&self.task.tab, e)),
            }
        }
        Ok((view_of(&got), skipped))
    }

    fn point(
        &self,
        audio: &AudioFeatures,
        view: &SyncView,
        bar: u32,
        at: Option<u32>,
    ) -> Result<SyncView, Stop> {
        let report = |f: f64| self.progress(READ_END + (MATCH_END - READ_END) * f);
        let progress = Progress::new(&self.cancel, &report);
        let mut got = alignment_of(view);
        rematch(
            &self.task.tab,
            audio,
            &mut got,
            bar as usize,
            at.map(i64::from),
            &progress,
        )
        .map_err(|e| point_refused(&self.task.tab, e))?;
        let out = view_of(&got);
        let of = |v: &SyncView| v.bars.get(bar as usize).copied().flatten();
        let text = |t: Option<u32>| t.map_or("none".to_string(), |t| t.to_string());
        let moved = of(view)
            .zip(of(&out))
            .map(|(old, new)| i64::from(old) - i64::from(new));
        eprintln!(
            "calliope: tabsync point bar={bar} ms={} moved_ms={}",
            text(at),
            moved.map_or("none".to_string(), |m| m.to_string())
        );
        Ok(out)
    }

    /// The features of the recording: the cached ones when they were made from these files, else
    /// new ones, which are then kept.
    fn features(&self, ids: &[AudioId]) -> Result<Arc<AudioFeatures>, Stop> {
        let key = Key {
            dir: self.task.dir.clone(),
            sources: self.task.sources.clone(),
            ids: ids.to_vec(),
        };
        {
            let mut cache = lock(&self.cache);
            match &*cache {
                Some((k, features)) if *k == key => return Ok(features.clone()),
                // Freed before the next ones are made.
                _ => *cache = None,
            }
        }
        let features = Arc::new(self.read_features()?);
        // A file replaced while it was read: what was made of it belongs to neither identity.
        if self.task.sources.ids(&self.task.dir).ok().as_deref() != Some(ids) {
            return Err(Stop::Failed(CHANGED_MESSAGE.into()));
        }
        *lock(&self.cache) = Some((key, features.clone()));
        Ok(features)
    }

    /// Two threads read the files; this one makes the features.
    fn read_features(&self) -> Result<AudioFeatures, Stop> {
        let sources = &self.task.sources;
        let mut out = match sources.full_audio {
            true => AudioFeatures::of_full_audio(),
            false => AudioFeatures::new(),
        };
        let all = [Group::Guitar, Group::Bass, Group::Drums, Group::Rest];
        let adds = match sources.full_audio {
            true => all.len(),
            false => sources.groups.len(),
        };
        let next = AtomicUsize::new(0);
        let (send, receive) = mpsc::sync_channel(0);
        thread::scope(|scope| {
            for _ in 0..READERS.min(sources.groups.len()) {
                let send = send.clone();
                let next = &next;
                scope.spawn(move || {
                    while let Some((group, files)) =
                        sources.groups.get(next.fetch_add(1, Ordering::SeqCst))
                    {
                        if send.send((*group, self.read_sum(files))).is_err() {
                            return;
                        }
                    }
                });
            }
            drop(send);
            let mut done = 0;
            // Returning early drops the receiver, which ends the readers.
            for (group, audio) in receive {
                let audio = audio?;
                let groups = match sources.full_audio {
                    true => all.to_vec(),
                    false => vec![group],
                };
                for group in groups {
                    self.go_on()?;
                    out.add(group, &audio.samples, audio.rate, &self.cancel)
                        .map_err(|e| match self.go_on() {
                            Err(stop) => stop,
                            Ok(()) => Stop::Failed(e.to_string()),
                        })?;
                    done += 1;
                    self.progress(READ_END * done as f64 / adds as f64);
                }
            }
            Ok::<(), Stop>(())
        })?;
        out.finish();
        Ok(out)
    }

    /// The files added up (vocals, other and piano for the rest of the band).
    fn read_sum(&self, files: &[String]) -> Result<Mono, Stop> {
        let mut sum: Option<Mono> = None;
        for file in files {
            let mut audio = self.read_mono(file).map_err(|e| match self.go_on() {
                Err(stop) => stop,
                Ok(()) => Stop::Failed(e),
            })?;
            if let Some(before) = &sum {
                if before.rate != audio.rate {
                    return Err(Stop::Failed(format!(
                        "The stems have different sample rates ({file} has {} Hz)",
                        audio.rate
                    )));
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
        sum.ok_or_else(|| Stop::Failed(NO_AUDIO_MESSAGE.into()))
    }

    fn read_mono(&self, file: &str) -> Result<Mono, String> {
        let path = self.task.dir.join(file);
        if !player_source::is_flac(&path) {
            let Some(ffmpeg) = &self.ffmpeg else {
                return Err(format!("Install ffmpeg to sync with {file}."));
            };
            let pcm = player_source::decode(&path, Some(ffmpeg), &self.cancel, &mut |_, _| {})?;
            if pcm.frames > MAX_SECONDS * u64::from(pcm.rate) {
                return Err(TOO_LONG_MESSAGE.into());
            }
            let channels = pcm.channels.max(1) as usize;
            let scale = 1.0 / (32768.0 * channels as f32);
            let samples = pcm
                .samples
                .chunks_exact(channels)
                .map(|f| f.iter().map(|&s| f32::from(s)).sum::<f32>() * scale)
                .collect();
            return Ok(Mono {
                samples,
                rate: pcm.rate,
            });
        }
        let mut reader = StemReader::open(&path)?;
        let rate = reader.sample_rate();
        if rate > MAX_RATE {
            return Err(format!("{file} has a sample rate over {MAX_RATE} Hz"));
        }
        let most = MAX_SECONDS * u64::from(rate);
        let frames = reader.frames().unwrap_or(0);
        if frames > most {
            return Err(TOO_LONG_MESSAGE.into());
        }
        let mut samples = Vec::with_capacity(frames as usize);
        let mut block = vec![0.0f32; 2 * BLOCK];
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                return Err("Cancelled.".into());
            }
            let n = reader.read(&mut block, BLOCK)?;
            if n == 0 {
                break;
            }
            samples.extend(block[..2 * n].chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5));
            if samples.len() as u64 > most {
                return Err(TOO_LONG_MESSAGE.into());
            }
        }
        Ok(Mono { samples, rate })
    }

    /// Stores the result, if the track still has this tab and these files.
    fn save(&self, tab: TabId, audio: Vec<AudioId>, view: &SyncView) -> Result<(), Stop> {
        let task = &self.task;
        let sync = StoredSync::new(tab, audio, view.clone());
        locked(&*self.repo_lock, || {
            let record = Repository::new(task.root.clone())
                .load_record(&task.id)
                .map_err(|_| CHANGED_MESSAGE.to_string())?;
            if !record.tablatures.contains(&task.name)
                || tab_sync_store::status(&task.dir, &task.name, &sync) != Status::Current
            {
                return Err(CHANGED_MESSAGE.to_string());
            }
            let (mut state, note) = tablature_state::load(&task.dir);
            if let (true, Some(note)) = (state.read_only, note) {
                return Err(note);
            }
            state.set_sync(&task.name, Some(&sync))?;
            state.retain_listed(&record.tablatures);
            tablature_state::save(&task.dir, &state)
        })
        .map_err(Stop::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calliope_tabsync::TabEvents;

    #[test]
    fn a_refused_point_names_the_bars_as_written() {
        // Bars 1 and 2 are played twice, then bar 3.
        let bars = [0, 1, 0, 1, 2];
        let tab = Tab::new(&TabEvents {
            bars: (0..5)
                .map(|q| [q * 3840, (q + 1) * 3840, bars[q as usize]])
                .collect(),
            tempo: vec![(0, 120.0)],
            lanes: vec![],
            notes: vec![],
        })
        .unwrap();
        let text = |e| match point_refused(&tab, e) {
            Stop::Failed(message) => message,
            Stop::Cancelled => "cancelled".into(),
        };
        let near = PointError::TooNear {
            bar: 4,
            other: 3,
            ms: 42_300,
        };
        assert_eq!(
            text(near),
            "Bar 3 cannot start here: bar 2 is set to 0:42.3."
        );
        let outside = PointError::Outside {
            bar: 2,
            length_ms: 60_000,
        };
        assert!(text(outside).starts_with("Bar 1 cannot start here"));
        assert_eq!(text(PointError::Cancelled), "cancelled");
    }
}
