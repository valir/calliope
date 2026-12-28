import type { CountInInfo, ExportInfo, ExportKind, ExportSnapshot, TrackExports, TrackRecord } from './ipc';

export type ExportTarget =
  | { kind: 'group' }
  | { kind: 'track'; track: TrackRecord }
  | { kind: 'none' };

export const SELECT_TRACK_TEXT = 'Select a track to export it';
export const BUSY_TEXT = 'An export is running';
export const CHECKING_TEXT = 'Checking the track...';

/** A band or album tree key (`b:x`, `b:x|a:y`) is a group; the focused row decides, else the selected track. */
export function exportTarget(treeFocus: string | null, selected: TrackRecord | null): ExportTarget {
  if (treeFocus !== null && treeFocus.startsWith('b:')) return { kind: 'group' };
  return selected ? { kind: 'track', track: selected } : { kind: 'none' };
}

export function percent(progress: number): number {
  return Math.max(0, Math.min(100, Math.round(progress * 100)));
}

export function progressText(snap: ExportSnapshot): string {
  return `Exporting ${snap.title} to ${snap.path} · ${percent(snap.progress)} %`;
}

function seconds(ms: number): string {
  return (ms / 1000).toFixed(1);
}

export function countInText(info: { count_in: CountInInfo | null } | null): string {
  const c = info?.count_in;
  if (!c) return '';
  const left = c.skip_ms > 0 ? `; the ${seconds(c.skip_ms)} s before the first beat are left out` : '';
  const tempo = c.slow ? `${c.count_in_bpm} BPM (half of ${c.bpm})` : `${c.bpm} BPM`;
  return `Count-in: 4 beats at ${tempo}, after ${seconds(c.silence_ms)} s of silence (adds ${seconds(c.silence_ms + c.lead_ms)} s${left})`;
}

export function resultText(snap: ExportSnapshot | null): string {
  if (!snap) return '';
  switch (snap.phase) {
    case 'done':
      return (
        `Written to ${snap.path}.` +
        (snap.target === 'rc5' ? ' Eject the RC-5 before unplugging it.' : '') +
        (snap.target === 'rc500' ? ' Eject the RC-500 before unplugging it.' : '') +
        (snap.target === 'tascam' || snap.target === 'tascam-loop' ? ' Eject the Tascam before you unplug it.' : '')
      );
    case 'failed':
      return `Export failed: ${snap.message ?? 'unknown error'}`;
    case 'cancelled':
      return 'Export cancelled; nothing was written.';
    default:
      return '';
  }
}

export function confirmText(path: string): string {
  return `Replace the existing file ${path}? Its old content will be lost.`;
}

/** null = the buttons are enabled. */
export function disabledReason(target: ExportTarget, info: ExportInfo | null, busy: boolean): string | null {
  if (busy) return BUSY_TEXT;
  if (target.kind !== 'track') return SELECT_TRACK_TEXT;
  if (!info || info.id !== target.track.id) return CHECKING_TEXT;
  return info.available ? null : (info.reason ?? 'This track cannot be exported');
}

const pad = (n: number): string => String(n).padStart(2, '0');

/** `YYYY-MM-DD` in local time; '' for an empty or unparseable value. */
export function formatDay(iso: string): string {
  const d = new Date(iso);
  if (iso === '' || Number.isNaN(d.getTime())) return '';
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** `YYYY-MM-DD HH:MM` in local time; '' for an empty or unparseable value. */
export function formatStamp(iso: string): string {
  const day = formatDay(iso);
  if (day === '') return '';
  const d = new Date(iso);
  return `${day} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export interface ExportRow { id: string; label: string; value: string }

/** One read-only row per export kind present: RC-5, RC-500, Tascam, MP3, OGG. */
export function exportRows(exports?: TrackExports): ExportRow[] {
  if (!exports) return [];
  const row = (id: string, label: string, what: string, at: string): ExportRow => {
    const stamp = formatStamp(at);
    return { id, label, value: stamp ? `${what} (${stamp})` : what };
  };
  const rows: ExportRow[] = [];
  if (exports.rc5) rows.push(row('track-export-rc5', 'RC-5', `memory ${exports.rc5.memory}`, exports.rc5.at));
  if (exports.rc500) {
    const r = exports.rc500;
    rows.push(row('track-export-rc500', 'RC-500', `memory ${r.memory}, track ${r.track}`, r.at));
  }
  if (exports.tascam) rows.push(row('track-export-tascam', 'Tascam', exports.tascam.path, exports.tascam.at));
  if (exports.mp3) rows.push(row('track-export-mp3', 'MP3', exports.mp3.path, exports.mp3.at));
  if (exports.ogg) rows.push(row('track-export-ogg', 'OGG', exports.ogg.path, exports.ogg.at));
  return rows;
}

/** The longest path that leaves a "Last:" line with its date within two lines of the narrow column. */
const LAST_PATH_MAX = 50;

/** The first `n` characters of `text`, one less rather than half of a surrogate pair. */
const head = (text: string, n: number): string => text.slice(0, Math.max(0, n)).replace(/[\uD800-\uDBFF]$/, '');

/**
 * `path` within `max` characters: the end of the folder part goes first; when the folder is gone and that is not
 * enough, the end of the file's stem, keeping the extension.
 */
export function shortPath(path: string, max: number): string {
  if (path.length <= max) return path;
  const cut = path.lastIndexOf('/');
  const file = path.slice(cut + 1);
  // What the folder part may keep beside `…/file`.
  const room = max - file.length - 2;
  if (cut >= 0 && room >= 0) return `${head(path, room)}…/${file}`;
  const folder = cut < 0 ? '' : '…/';
  const dot = file.lastIndexOf('.');
  const ext = dot > 0 ? file.slice(dot) : '';
  const stem = max - folder.length - ext.length - 1;
  if (stem > 0) return `${folder}${head(file, stem)}…${ext}`;
  // No room for any of the stem beside this extension: cut the end.
  return `${head(folder + file, max - 1)}…`;
}

/** The "Last:" line under an export button, whole; '' when that kind was never exported. */
export function lastText(kind: ExportKind, last?: TrackExports | null, max = Infinity): string {
  const e = last?.[kind];
  if (!e) return '';
  // All of the Tascam's files are in MUSIC/backing: leaving it out saves a line.
  const path = 'path' in e ? shortPath(e.path.replace(/^MUSIC\/backing\//, ''), max) : '';
  const what = 'track' in e ? `memory ${e.memory}, track ${e.track}` : 'memory' in e ? `memory ${e.memory}` : path;
  const day = formatDay(e.at);
  return day ? `Last: ${what}, ${day}` : `Last: ${what}`;
}

/** `lastText` with a long path shortened, as the pane shows it (the whole text is its tooltip). */
export const lastShort = (kind: ExportKind, last?: TrackExports | null): string => lastText(kind, last, LAST_PATH_MAX);
