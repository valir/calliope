// The tablature box of the Player (gui-tablatures plan 2.4 to 2.6). It follows the selected track, not the
// Player's session, so a track without audio shows its tab too. The parsed file is kept while the view is away;
// the layout is made by TabRows.svelte, only while it is mounted.
import { hidePlayerParts, ui } from './app-state.svelte';
import {
  addTablature, frontendLog, getTablatureView, readTablature, setTablatureView, setTabZoom, type TabChange, type TrackRecord,
} from './ipc';
import { mergeTracks } from './library-state.svelte';
import { moveTop, pageDown, pageUp, rowsThatFit, stepZoom } from './tab-paging';
import { openTab, TabError, type TabFile, type TabLayout } from './tab-sheet';

// Short: the app does not handle the closing of its window, so what still waits then is lost.
const WRITE_DELAY_MS = 50;

export interface TabSheet {
  file: TabFile;
  lane: number;
  layout: TabLayout;
  zoom: number;
  width: number;
  /** How long the layout took. */
  ms: number;
}

class TabState {
  trackId = $state<string | null>(null);
  /** The track's tablatures. */
  files = $state.raw<string[]>([]);
  /** The stored choices of the track have arrived. */
  ready = $state(false);
  /** The file chosen; `shownName` says which one is shown. */
  active = $state<string | null>(null);
  lanes = $state<Record<string, number>>({});
  /** About `tablature.json`. */
  note = $state('');
  /** Why Browse or Add failed. */
  addError = $state('');
  adding = $state(false);
  /** Why the file cannot be shown. */
  error = $state('');
  file = $state.raw<TabFile | null>(null);
  sheet = $state.raw<TabSheet | null>(null);
  /** The first bar of the top row, kept through zoom, resize and hiding. */
  topBar = $state(0);
  /** Height for rows in CSS px; -1 while not measured. */
  space = $state(-1);
  /** A file just added by Browse or Add: the panels are hidden if no row of it fits. */
  added = $state<string | null>(null);
}

export const tab = new TabState();

/** Numbers of the loads of a track and of a file: answers of an older one are dropped. */
let trackLoad = 0;
let fileLoad = 0;
/** What `tab.file` (or `tab.error`) was loaded for. */
let fileKey = '';
let revision = '';

const clean = (err: unknown): string => String(err).replace(/^Error: /, '');
const log = (line: string): void => void frontendLog(line);

export const shownName = (): string | null =>
  tab.active !== null && tab.files.includes(tab.active) ? tab.active : (tab.files[0] ?? null);

export function shownLane(): number | null {
  const file = tab.file;
  if (!file) return null;
  const saved = tab.lanes[file.name];
  return file.lanes.some((l) => l.index === saved) ? saved : file.defaultLane;
}

// --- writing the choices ---

interface Pending {
  id: string;
  active?: string;
  lanes: Record<string, number>;
}

let pending: Pending | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let writes: Promise<void> = Promise.resolve();

let zoomTimer: ReturnType<typeof setTimeout> | undefined;

/** Saves the zoom when a change of it waits; when saving fails it holds for this run. */
function flushZoom(): void {
  if (zoomTimer === undefined) return;
  clearTimeout(zoomTimer);
  zoomTimer = undefined;
  setTabZoom(ui.tabZoom).catch((err) => log(`error set_tab_zoom: ${clean(err)}`));
}

/** Writes what is waiting, after the writes already under way. */
export function flushTab(): Promise<void> {
  flushZoom();
  clearTimeout(timer);
  const p = pending;
  if (!p) return writes;
  pending = null;
  // One change holds one lane.
  const [first, ...rest] = Object.entries(p.lanes).map(([name, lane]) => ({ name, lane }));
  const changes: TabChange[] = [{ active: p.active, lane: first }, ...rest.map((lane) => ({ lane }))];
  writes = writes.then(async () => {
    for (const change of changes) {
      try {
        const view = await setTablatureView(p.id, change);
        // Only the note: with a file of a newer version the answer holds the defaults plus this change.
        if (view && tab.trackId === p.id) tab.note = view.note ?? '';
      } catch (err) {
        log(`error set_tablature_view: ${clean(err)}`);
        if (tab.trackId === p.id) tab.note = `The tablature choices could not be saved: ${clean(err)}`;
      }
    }
  });
  return writes;
}

/** Joins a change with the ones that follow at once (a held key). */
function remember(id: string, change: TabChange): void {
  if (pending && pending.id !== id) void flushTab();
  const p: Pending = (pending ??= { id, lanes: {} });
  if (change.active !== undefined) p.active = change.active;
  if (change.lane) p.lanes[change.lane.name] = change.lane.lane;
  clearTimeout(timer);
  timer = setTimeout(() => void flushTab(), WRITE_DELAY_MS);
}

// --- loading ---

function clearTab(): void {
  fileLoad++;
  fileKey = '';
  tab.file = null;
  tab.sheet = null;
  tab.error = '';
  tab.topBar = 0;
}

export function resetTab(): void {
  clearTimeout(timer);
  clearTimeout(zoomTimer);
  zoomTimer = undefined;
  pending = null;
  writes = Promise.resolve();
  trackLoad++;
  clearTab();
  revision = '';
  tab.trackId = null;
  tab.files = [];
  tab.ready = false;
  tab.active = null;
  tab.lanes = {};
  tab.note = '';
  tab.addError = '';
  tab.adding = false;
  tab.space = -1;
  tab.added = null;
}

/** Follows the selected track. */
export function syncTab(track: TrackRecord | null): void {
  const id = track?.id ?? null;
  const files = track?.tablatures ?? [];
  revision = track?.revision ?? '';
  if (id !== tab.trackId) {
    void flushTab();
    clearTab();
    const n = ++trackLoad;
    Object.assign(tab, { trackId: id, files, ready: false, active: null, lanes: {}, note: '', addError: '', added: null });
    if (!id) return;
    if (files.length === 0) log('tab none');
    void loadView(id, n);
    return;
  }
  const hadFiles = tab.files.length > 0;
  tab.files = files;
  if (hadFiles && files.length === 0) log('tab none');
  if (tab.ready) void loadFile();
}

async function loadView(id: string, n: number): Promise<void> {
  await writes;
  try {
    const view = await getTablatureView(id);
    if (n !== trackLoad) return;
    if (view) {
      tab.active = view.active;
      tab.lanes = { ...view.lanes };
      tab.note = view.note ?? '';
    }
  } catch (err) {
    if (n !== trackLoad) return;
    log(`error get_tablature_view: ${clean(err)}`);
    tab.note = `The tablature choices could not be read: ${clean(err)}`;
  }
  tab.ready = true;
  await loadFile();
}

/** Why the backend refused to read a file, from its text (plan 2.5). */
function readReason(message: string): string {
  if (message.includes('larger than 8 MB')) return 'too-large';
  if (message.includes('is missing from') || message.includes('not a regular file')) return 'missing';
  return 'damaged';
}

function fail(name: string, reason: string, message: string, detail: string): void {
  tab.error = message;
  tab.sheet = null;
  tab.added = null;
  log(`tab failed name=${name} reason=${reason} detail=${detail.replace(/\s+/g, ' ')}`);
}

/** A file that opened can still fail when it is laid out or drawn: it is kept, to try another lane or zoom. */
export function failTab(name: string, err: unknown): void {
  if (err instanceof TabError) fail(name, err.reason, err.message, err.detail);
  else fail(name, 'damaged', `${name} is damaged or not a tablature Calliope can read.`, clean(err));
}

/** Loads the shown file, unless it is loaded already. */
async function loadFile(): Promise<void> {
  const id = tab.trackId;
  const name = shownName();
  if (!id || !name) {
    clearTab();
    return;
  }
  // The revision changes when the Library updates a file under the same name.
  const key = `${id}/${name}/${revision}`;
  if (key === fileKey) return;
  if (!fileKey.startsWith(`${id}/${name}/`)) clearTab();
  fileKey = key;
  const n = ++fileLoad;
  tab.error = '';
  let bytes: ArrayBuffer;
  try {
    bytes = await readTablature(id, name);
  } catch (err) {
    if (n !== fileLoad) return;
    tab.file = null;
    fail(name, readReason(clean(err)), clean(err), clean(err));
    return;
  }
  if (n !== fileLoad) return;
  const start = performance.now();
  try {
    const file = await openTab(name, new Uint8Array(bytes));
    if (n !== fileLoad) return;
    tab.file = file;
    log(`tab open name=${name} bars=${file.bars} lanes=${file.lanes.length} lane=${shownLane()} parse_ms=${Math.round(performance.now() - start)}`);
  } catch (err) {
    if (n !== fileLoad) return;
    tab.file = null;
    failTab(name, err);
  }
}

/** A file that could not be shown is read again the next time the view is opened. */
export function retryFailedTab(): void {
  if (tab.error) fileKey = '';
}

// --- the choices ---

export function chooseTab(name: string): void {
  if (!tab.trackId || name === shownName()) return;
  tab.addError = '';
  tab.active = name;
  remember(tab.trackId, { active: name });
  void loadFile();
}

export function chooseLane(lane: number): void {
  if (!tab.trackId || !tab.file || lane === shownLane()) return;
  tab.addError = '';
  tab.lanes[tab.file.name] = lane;
  remember(tab.trackId, { lane: { name: tab.file.name, lane } });
}

export function zoomTab(dir: -1 | 1): void {
  const zoom = stepZoom(ui.tabZoom, dir);
  if (!tab.trackId || zoom === ui.tabZoom) return;
  tab.addError = '';
  ui.tabZoom = zoom;
  // A held key writes once.
  clearTimeout(zoomTimer);
  zoomTimer = setTimeout(flushZoom, WRITE_DELAY_MS);
}

/** Browse and Add: the chosen file is copied into the track and shown. */
export async function addTab(): Promise<void> {
  const id = tab.trackId;
  if (!id || tab.adding) return;
  tab.adding = true;
  tab.addError = '';
  try {
    const added = await addTablature(id);
    if (!added) return;
    // The dialog does not stop the track from being changed.
    remember(id, { active: added.name });
    if (tab.trackId === id) {
      tab.active = added.name;
      tab.added = added.name;
      tab.files = added.track.tablatures;
      revision = added.track.revision;
    } else {
      void flushTab();
    }
    mergeTracks(added.root, [added.track]);
    if (tab.trackId === id) void loadFile();
  } catch (err) {
    log(`error add_tablature: ${clean(err)}`);
    if (tab.trackId === id) tab.addError = clean(err);
  } finally {
    tab.adding = false;
  }
}

// --- rows and paging ---

export function tabRows(): { heights: number[]; top: number; shown: number } {
  const layout = tab.sheet?.layout;
  const heights = layout?.rows.map((r) => r.height) ?? [];
  const top = layout ? Math.max(0, layout.rowOfBar(tab.topBar)) : 0;
  return { heights, top, shown: rowsThatFit(heights, top, Math.max(0, tab.space)) };
}

/** A tab is there and not even one row of it fits. */
export const noRoom = (): boolean => tab.sheet !== null && tab.space >= 0 && tabRows().shown === 0;

/** After Browse or Add the file must be shown: with no room for a row of it the panels are hidden. */
export function showAdded(): void {
  if (!tab.added || tab.sheet?.file.name !== tab.added || tab.space < 0) return;
  tab.added = null;
  if (ui.playerHidden === 'none' && noRoom()) hidePlayerParts('panels', 'add');
}

/** Whether there is anything to move through: false leaves the wheel to the pane. */
export function canMoveTab(): boolean {
  const { heights, top, shown } = tabRows();
  return heights.some((h) => h <= tab.space) && !(top === 0 && shown === heights.length);
}

function goTo(row: number): void {
  const found = tab.sheet?.layout.rows[row];
  if (found) tab.topBar = found.firstBar;
}

/** Moves by `rows`; never against the direction, also when the view starts below the last full page. */
export function moveTab(rows: number): void {
  if (!canMoveTab()) return;
  const { heights, top } = tabRows();
  const next = moveTop(heights, top, rows, tab.space);
  if (rows > 0 ? next > top : next < top) goTo(next);
}

export function pageTab(dir: -1 | 1): void {
  if (!canMoveTab()) return;
  const { heights, top } = tabRows();
  const next = (dir > 0 ? pageDown : pageUp)(heights, top, tab.space);
  if (dir > 0 ? next > top : next < top) goTo(next);
}
