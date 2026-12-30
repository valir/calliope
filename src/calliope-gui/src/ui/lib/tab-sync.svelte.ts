// The sync of the shown tablature with the recording (gui-tablature-sync plan 2.10 to 2.13). The job runs in
// Rust; its channel is handled here, so it goes on when the view or the track changes. Everything is bound to
// `<track>/<file>`: what belongs to another tab than the one on the screen is not shown.
import {
  cancelTabSync, frontendLog, getTabSync, setTabPoint, startTabSync, type SyncEvent, type SyncState, type SyncView,
} from './ipc';
import { lib } from './library-state.svelte';
import { jumpToBar, pl, transportClock } from './player-state.svelte';
import { nearestBar, passOf, placeAt, pointPassOf } from './tab-follow';
import { redKeys, type TabFile } from './tab-sheet';
import { shownLane, tab } from './tab-state.svelte';

/** For a job whose channel is gone (the page was loaded again). */
const POLL_MS = 500;
const BUSY = 'Another sync is running.';
/** The cursor runs on this long after the last transport at most. */
const RUN_ON_MS = 300;
/** Smaller steps back are not shown. */
const TREMBLE_MS = 60;
/** A larger step from one transport to the next is a jump. */
const JUMP_MS = 500;
const STEMS = ['guitar', 'bass', 'drums', 'vocals', 'other', 'piano'];

export interface SyncJob {
  key: string;
  id: string;
  name: string;
  /** 0 to 1. */
  progress: number;
  /** Found running by `get_tab_sync`: there is no channel. */
  orphan: boolean;
}

/** A point before it was changed. */
interface PointStep {
  bar: number;
  ms: number | null;
}

class TabSync {
  /** What the backend holds for one tab. */
  loaded = $state.raw<{ key: string; view: SyncView | null; note: string | null } | null>(null);
  job = $state.raw<SyncJob | null>(null);
  /** The outcome to tell in the header row; `error` null = the tab was synced, `dropped` points not kept. */
  result = $state.raw<{ key: string; error: string | null; dropped?: number; hint?: string } | null>(null);
  /** The tab follows the music. */
  following = $state(true);
  /** Counts up when the row of the cursor has to go to the top, also without another row. */
  retop = $state(0);
  /** The changes of points since the tab was opened, the last one at the end. */
  history = $state.raw<PointStep[]>([]);
}

export const tabSync = new TabSync();

/** The tab of the last `loadSync`. */
let openKey = '';
let loads = 0;
/** How many jobs have ended: an answer of `get_tab_sync` from before is asked for again. */
let ended = 0;
/** The job whose channel is listened to. */
let channel = 0;
let poll: ReturnType<typeof setTimeout> | undefined;
let reds = new WeakMap<SyncView, { file: TabFile; lanes: Map<number, ReadonlySet<string>[]> }>();

const clean = (err: unknown): string => String(err).replace(/^Error: /, '');
const log = (line: string): void => void frontendLog(line);

export function resetTabSync(): void {
  clearTimeout(poll);
  channel++;
  loads++;
  openKey = '';
  reds = new WeakMap();
  tabSync.loaded = null;
  tabSync.job = null;
  tabSync.result = null;
  tabSync.following = true;
  tabSync.history = [];
  shown = 0;
}

export const shownKey = (): string | null => (tab.file && tab.trackId ? `${tab.trackId}/${tab.file.name}` : null);

/** The sync of the shown tab, when it fits the tab's bars. */
export function syncView(): SyncView | null {
  const found = tabSync.loaded;
  if (!found?.view || found.key !== shownKey()) return null;
  return found.view.bars.length === tab.file?.events?.bars.length ? found.view : null;
}

/** Why the stored sync of the shown tab is not used. */
export const syncNote = (): string | null =>
  tabSync.loaded && tabSync.loaded.key === shownKey() ? tabSync.loaded.note : null;

/** The red notes of the shown lane, one set for each played bar (`redKeys`); null without a sync. */
export function syncRed(): ReadonlySet<string>[] | null {
  const view = syncView();
  const file = tab.file;
  const lane = shownLane();
  if (!view || !file || lane === null) return null;
  let found = reds.get(view);
  if (found?.file !== file) reds.set(view, (found = { file, lanes: new Map() }));
  let keys = found.lanes.get(lane);
  if (!keys) found.lanes.set(lane, (keys = redKeys(file, lane, view.unheard, Object.keys(view.doubtful).map(Number))));
  return keys;
}

/** Played bars with red notes in the shown lane. */
export const redBarCount = (): number => syncRed()?.filter((keys) => keys.size > 0).length ?? 0;

export function syncedText(view: SyncView): string {
  const bars = view.bars.length;
  const red = redBarCount();
  const lane = red === 0 ? 'no bar has red notes' : red === 1 ? '1 has red notes' : `${red} have red notes`;
  return `Synced: ${bars} ${bars === 1 ? 'bar' : 'bars'}. In this lane ${lane}.`;
}

export function keyText(view: SyncView): string | null {
  if (view.key === 0) return null;
  const n = Math.abs(view.key);
  return `The tab is written ${n} ${n === 1 ? 'semitone' : 'semitones'} ${view.key > 0 ? 'higher' : 'lower'} than the recording.`;
}

export const SYNC_FIRST = 'Press "Sync tab" first. Then the notes light up as they are played, and a click on a bar plays from there.';

export const WEAK_TEXT = 'Few instruments to compare: check it by ear.';

function droppedText(n: number): string {
  const points = n === 1 ? '1 point set by hand was' : `${n} points set by hand were`;
  return `${points} not kept: the recording has changed.`;
}

export function syncMessage(): { text: string; error: boolean } | null {
  const result = tabSync.result;
  if (!result || result.key !== shownKey()) return null;
  if (result.error !== null) return { text: result.error, error: true };
  if (result.hint) return { text: result.hint, error: false };
  const view = syncView();
  if (!view) return null;
  const dropped = result.dropped ? droppedText(result.dropped) : null;
  const text = [syncedText(view), keyText(view), view.weak ? WEAK_TEXT : null, dropped].filter(Boolean).join(' ');
  return { text, error: false };
}

/** A click on a tab that is not synced: says what is missing, for nothing else happens. */
export function hintSync(): void {
  const key = shownKey();
  if (!key || !syncReady() || syncView() || tabSync.job?.key === key) return;
  tabSync.result = { key, error: null, hint: syncBlocked() ?? SYNC_FIRST };
}

export const dismissSyncMessage = (): void => void (tabSync.result = null);

/** The job that was in the way has ended. */
function dropBusy(): void {
  // As the error of an action or as the hint of a click.
  if (tabSync.result?.error === BUSY || tabSync.result?.hint === BUSY) tabSync.result = null;
}

function hasAudio(): boolean {
  const track = lib.library?.tracks.find((t) => t.id === tab.trackId);
  if (!track) return false;
  const files = [...track.stems.filter((s) => STEMS.includes(s.name)).map((s) => s.file), track.audio, track.original];
  return files.some((f) => !!f && !track.missing.includes(f));
}

/** Why no sync or point can be started for the shown tab. */
export function syncBlocked(): string | null {
  if (lib.mode === 'edit' && lib.selectedId === tab.trackId) return 'Finish editing the track in the Library first';
  if (tabSync.job && tabSync.job.key !== shownKey()) return BUSY;
  if (tab.error) return 'The tab cannot be shown.';
  if (tab.file && !hasAudio()) return 'This track has no audio.';
  if (tab.file && !tab.file.events) return tab.file.eventsError;
  return null;
}

/** The tab is shown and what the backend holds for it has arrived. */
export const syncReady = (): boolean => tabSync.loaded !== null && tabSync.loaded.key === shownKey();

export function follow(via: string): void {
  tabSync.retop++;
  if (tabSync.following) return;
  tabSync.following = true;
  log(`tab follow=on via=${via}`);
}

export function stopFollowing(via: string): void {
  if (!tabSync.following) return;
  tabSync.following = false;
  log(`tab follow=off via=${via}`);
}

function logView(): void {
  const view = syncView();
  if (view) log(`tab sync view bars=${view.bars.length} red=${redBarCount()} points=${Object.keys(view.points).length}`);
}

/** Asks for the sync of the shown tab; called when a tab is shown. */
export async function loadSync(): Promise<void> {
  const key = shownKey();
  const id = tab.trackId;
  const name = tab.file?.name;
  if (!key || !id || !name) return;
  if (key !== openKey) {
    // A message that has been on the screen goes when its tab is left.
    if (tabSync.result?.key === openKey) tabSync.result = null;
    openKey = key;
    tabSync.history = [];
    tabSync.following = true;
  }
  const n = ++loads;
  const before = ended;
  let state: SyncState | null;
  try {
    state = await getTabSync(id, name);
  } catch (err) {
    if (n !== loads) return;
    log(`error get_tab_sync: ${clean(err)}`);
    tabSync.loaded = { key, view: null, note: null };
    tabSync.result = { key, error: clean(err) };
    return;
  }
  if (n !== loads) return;
  if (before !== ended) return loadSync();
  tabSync.loaded = { key, view: state?.view ?? null, note: state?.note ?? null };
  adopt(state?.running ?? null);
  logView();
}

/** Takes what `get_tab_sync` says is running, unless the job's channel is here. */
function adopt(running: SyncState['running']): void {
  if (tabSync.job && !tabSync.job.orphan) return;
  clearTimeout(poll);
  if (!running) {
    tabSync.job = null;
    dropBusy();
    return;
  }
  const key = `${running.id}/${running.name}`;
  tabSync.job = { key, id: running.id, name: running.name, progress: running.progress, orphan: true };
  poll = setTimeout(() => void pollJob(), POLL_MS);
}

async function pollJob(): Promise<void> {
  const job = tabSync.job;
  if (!job?.orphan) return;
  let running: SyncState['running'] = null;
  try {
    running = (await getTabSync(job.id, job.name))?.running ?? null;
  } catch (err) {
    log(`error get_tab_sync: ${clean(err)}`);
  }
  if (tabSync.job !== job) return;
  adopt(running);
  if (!running) {
    ended++;
    void loadSync();
  }
}

type Request = { keep: boolean } | { bar: number; ms: number | null; undo: boolean };

async function run(request: Request): Promise<void> {
  const file = tab.file;
  const id = tab.trackId;
  const key = shownKey();
  if (!file?.events || !id || !key || tabSync.job) return;
  const point = 'bar' in request ? request : null;
  const before = point ? (syncView()?.points[point.bar] ?? null) : null;
  const mine = ++channel;
  const job: SyncJob = { key, id, name: file.name, progress: 0, orphan: false };
  tabSync.job = job;
  tabSync.result = null;

  const end = (): void => {
    channel++;
    ended++;
    tabSync.job = null;
    dropBusy();
  };
  const onEvent = (e: SyncEvent): void => {
    if (mine !== channel) return;
    if (e.phase === 'progress') {
      tabSync.job = { ...job, progress: e.fraction };
      return;
    }
    end();
    if (e.phase === 'failed') {
      tabSync.result = { key, error: e.message };
      // The recording may have changed: the stored sync may not count any more.
      void loadSync();
      return;
    }
    if (e.phase !== 'done') return;
    if (!point) tabSync.result = { key, error: null, dropped: e.dropped };
    // Another tab is on the screen: it asks again when this one comes back.
    if (shownKey() !== key) return;
    tabSync.loaded = { key, view: e.view, note: null };
    if (!point) {
      tabSync.history = [];
      follow('sync');
    } else if (point.undo) {
      tabSync.history = tabSync.history.slice(0, -1);
    } else {
      tabSync.history = [...tabSync.history, { bar: point.bar, ms: before }];
    }
    logView();
  };

  try {
    if (point) await setTabPoint(id, file.name, file.events, point.bar, point.ms, onEvent);
    else await startTabSync(id, file.name, file.events, (request as { keep: boolean }).keep, onEvent);
  } catch (err) {
    if (mine !== channel) return;
    end();
    log(`error ${point ? 'set_tab_point' : 'start_tab_sync'}: ${clean(err)}`);
    tabSync.result = { key, error: clean(err) };
    // It may be that a job runs which is not known here.
    void loadSync();
  }
}

/** Syncs the shown tab. `keep`: points set by hand stay. */
export async function startSync(keep = true): Promise<void> {
  if (syncReady() && !syncBlocked()) await run({ keep });
}

/** Asks the job to stop; `cancelled` ends it. */
export function cancelSync(): void {
  if (tabSync.job) void cancelTabSync().catch((err) => log(`error cancel_tab_sync: ${clean(err)}`));
}

async function changePoint(bar: number, ms: number | null, undo: boolean): Promise<void> {
  const key = shownKey();
  if (!key || !syncView()) return;
  const why = syncBlocked() ?? (tabSync.job ? BUSY : null);
  if (why) {
    tabSync.result = { key, error: why };
    return;
  }
  await run({ bar, ms, undo });
}

/** Sets where a played bar (from 0) starts, in ms; null removes the point. */
export const setPoint = (bar: number, ms: number | null): Promise<void> =>
  changePoint(bar, ms === null ? null : Math.max(0, Math.round(ms)), false);

/** Takes back the last change of a point made since the tab was opened. */
export async function undoPoint(): Promise<void> {
  const last = tabSync.history.at(-1);
  if (last) await changePoint(last.bar, last.ms, true);
}

// --- playback ---

/** The position shown last. */
let shown = 0;

/** Play is on, also in a count-in. */
export const going = (): boolean => pl.transport.playing || pl.transport.counting_in || pl.transport.resume_pending;

/** The music moves: not paused and not counting in. */
export const running = (): boolean =>
  pl.transport.playing && !pl.transport.counting_in && !pl.transport.resume_pending;

/**
 * Where the sound is now, in ms: `heard_ms` of the last transport, run on by the time since it came. Null when
 * the Player does not have the track of the tab.
 */
export function heardMs(): number | null {
  if (pl.status !== 'active' || pl.trackId !== tab.trackId) return null;
  const t = pl.transport;
  let ms = t.heard_ms;
  if (running()) {
    const step = t.heard_ms - transportClock.before;
    // The same value twice: the sound has not reached the target of a jump yet.
    if (step > 0 && step <= JUMP_MS) {
      ms += Math.min(RUN_ON_MS, Math.max(0, performance.now() - transportClock.at)) * (t.speed_pct / 100);
      const current = pl.snap?.current_loop ?? null;
      const loop = current === null ? undefined : pl.snap?.loops[current];
      const end = loop && (t.loop_playing || loop.repeat) ? loop.end_ms : null;
      if (end !== null && t.heard_ms < end) ms = Math.min(ms, Math.max(t.heard_ms, end - 1));
    }
    if (ms < shown && shown - ms < TREMBLE_MS) ms = shown;
  }
  shown = ms;
  return ms;
}

/** Runs `move` (wheel, Page Up / Down). When it moves a synced tab that plays, the tab stops following. */
export function lookAround(via: string, move: () => void): void {
  const before = tab.topBar;
  move();
  if (tab.topBar !== before && going() && syncView()) stopFollowing(via);
}

/** The drawn bar of each played bar. */
export const drawnBars = (): number[] => tab.file?.events?.bars.map((bar) => bar[2]) ?? [];

/** A click on a drawn bar plays from its pass nearest to the present position. */
export async function clickBar(drawnBar: number): Promise<void> {
  const view = syncView();
  if (!view) return;
  const drawn = drawnBars();
  const pass = passOf(view.bars, drawn, drawnBar, heardMs() ?? pl.transport.position_ms);
  if (pass < 0) return;
  const ms = view.bars[pass]!;
  const time = drawn.slice(0, pass + 1).filter((bar) => bar === drawnBar).length;
  if (await jumpToBar(ms, `tab click bar=${pass} pass=${time} ms=${ms}`)) follow('click');
}

/**
 * Shift + click: that bar (its nearest pass) starts where the sound is. A bar without a time in the recording
 * can be set too: the matching may have left it out wrongly.
 */
export async function setPointAtBar(drawnBar: number): Promise<void> {
  const view = syncView();
  const ms = heardMs();
  if (!view || ms === null) return;
  const drawn = drawnBars();
  const pass = pointPassOf(view.bars, drawn, drawnBar, ms);
  if (pass >= 0) await setPoint(pass, ms);
}

/** `D`: the bar line nearest to the cursor starts where the sound is. Without a cursor it does nothing. */
export async function setPointHere(): Promise<void> {
  const view = syncView();
  const ms = heardMs();
  if (!view || ms === null || !placeAt(view.bars, view.end, view.holes, ms)) return;
  const bar = nearestBar(view.bars, ms);
  if (bar >= 0) await setPoint(bar, ms);
}
