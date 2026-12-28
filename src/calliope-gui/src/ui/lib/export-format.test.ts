process.env.TZ = 'Europe/Bucharest';
import { describe, expect, it } from 'vitest';
import {
  BUSY_TEXT, CHECKING_TEXT, SELECT_TRACK_TEXT, confirmText, countInText, disabledReason, exportRows, exportTarget, formatDay, formatStamp,
  lastShort, lastText, progressText, resultText, shortPath,
} from './export-format';
import type { ExportInfo, ExportSnapshot, TrackRecord } from './ipc';

const track = { id: 't1', title: 'T' } as TrackRecord;
const snap = (o: Partial<ExportSnapshot> = {}): ExportSnapshot => ({
  job: 'j', id: 't1', title: 'Stem Mix', target: 'mp3', path: '/m/Stem Mix.mp3', phase: 'writing',
  progress: 0.424, message: null, clipped: 0, info_error: null, ...o,
});
const info = (o: Partial<ExportInfo> = {}): ExportInfo => ({
  id: 't1', available: true, reason: null, source: 'backings/backing.flac',
  count_in: { bpm: 120, first_beat_ms: 0, slow: false, count_in_bpm: 120, lead_ms: 2000, silence_ms: 2000, skip_ms: 0 }, memory: 1, rc500_memory: 1, rc500_track: 1,
  last: { rc5: null, mp3: null, ogg: null }, ...o,
});

describe('exportTarget', () => {
  it('band and album keys are groups, even with a selected track', () => {
    expect(exportTarget('b:x', track)).toEqual({ kind: 'group' });
    expect(exportTarget('b:x|a:y', track)).toEqual({ kind: 'group' });
  });
  it('a track key or no focus uses the selected track', () => {
    expect(exportTarget('t:t1', track)).toEqual({ kind: 'track', track });
    expect(exportTarget(null, track)).toEqual({ kind: 'track', track });
    expect(exportTarget(null, null)).toEqual({ kind: 'none' });
    expect(exportTarget('t:t1', null)).toEqual({ kind: 'none' });
  });
});

describe('texts', () => {
  it('progressText', () => {
    expect(progressText(snap())).toBe('Exporting Stem Mix to /m/Stem Mix.mp3 · 42 %');
  });
  it('countInText', () => {
    const c = (o: Partial<NonNullable<ExportInfo['count_in']>>) =>
      info({ count_in: { ...info().count_in!, ...o } });
    expect(countInText(info())).toBe('Count-in: 4 beats at 120 BPM, after 2.0 s of silence (adds 4.0 s)');
    expect(countInText(c({ first_beat_ms: 1200, skip_ms: 1200 }))).toBe(
      'Count-in: 4 beats at 120 BPM, after 2.0 s of silence (adds 4.0 s; the 1.2 s before the first beat are left out)',
    );
    expect(countInText(c({ bpm: 180, slow: true, count_in_bpm: 90, lead_ms: 2666.7, silence_ms: 2666.7 }))).toBe(
      'Count-in: 4 beats at 90 BPM (half of 180), after 2.7 s of silence (adds 5.3 s)',
    );
    expect(countInText(c({ slow: true, count_in_bpm: 60, lead_ms: 4000, silence_ms: 4000, skip_ms: 1200 }))).toBe(
      'Count-in: 4 beats at 60 BPM (half of 120), after 4.0 s of silence (adds 8.0 s; the 1.2 s before the first beat are left out)',
    );
    expect(countInText(info({ count_in: null }))).toBe('');
    expect(countInText(null)).toBe('');
  });
  it('resultText', () => {
    expect(resultText(snap({ phase: 'done' }))).toBe('Written to /m/Stem Mix.mp3.');
    expect(resultText(snap({ phase: 'done', target: 'rc5', path: '/r/ROLAND/WAVE/007_1/007_1.wav' })))
      .toBe('Written to /r/ROLAND/WAVE/007_1/007_1.wav. Eject the RC-5 before unplugging it.');
    expect(resultText(snap({ phase: 'done', target: 'rc500', path: '/r/ROLAND/WAVE/007_2/007_2.WAV' })))
      .toBe('Written to /r/ROLAND/WAVE/007_2/007_2.WAV. Eject the RC-500 before unplugging it.');
    expect(resultText(snap({ phase: 'done', target: 'tascam-loop', path: '/t/MUSIC/practice/a.wav' })))
      .toBe('Written to /t/MUSIC/practice/a.wav. Eject the Tascam before you unplug it.');
    expect(resultText(snap({ phase: 'done', target: 'tascam', path: '/t/MUSIC/backing/B/A/03 - S.wav' })))
      .toBe('Written to /t/MUSIC/backing/B/A/03 - S.wav. Eject the Tascam before you unplug it.');
    expect(resultText(snap({ phase: 'failed', message: 'disk full' }))).toBe('Export failed: disk full');
    expect(resultText(snap({ phase: 'cancelled' }))).toBe('Export cancelled; nothing was written.');
    expect(resultText(snap())).toBe('');
    expect(resultText(null)).toBe('');
  });
  it('confirmText names the file', () => {
    expect(confirmText('/m/a.mp3')).toBe('Replace the existing file /m/a.mp3? Its old content will be lost.');
  });
});

describe('disabledReason', () => {
  const t = { kind: 'track', track } as const;
  it('enabled for an available track', () => expect(disabledReason(t, info(), false)).toBeNull());
  it('busy wins', () => expect(disabledReason(t, info(), true)).toBe(BUSY_TEXT));
  it('group or none', () => {
    expect(disabledReason({ kind: 'group' }, null, false)).toBe(SELECT_TRACK_TEXT);
    expect(disabledReason({ kind: 'none' }, null, false)).toBe(SELECT_TRACK_TEXT);
  });
  it('the info reason, and waiting for the info', () => {
    expect(disabledReason(t, info({ available: false, reason: 'No mix saved yet: save one in the Editor' }), false))
      .toBe('No mix saved yet: save one in the Editor');
    expect(disabledReason(t, null, false)).toBe(CHECKING_TEXT);
    expect(disabledReason(t, info({ id: 'other' }), false)).toBe(CHECKING_TEXT);
  });
});

describe('export info texts', () => {
  const none = { rc5: null, mp3: null, ogg: null };
  const last = {
    rc5: { memory: 7, at: '2026-10-24T18:30:00Z' },
    mp3: { path: '/m/A - B.mp3', at: '2026-10-24T18:32:00Z' },
    ogg: null,
  };
  it('formats local time and rejects bad values', () => {
    expect(formatStamp('2026-10-24T18:30:00Z')).toBe('2026-10-24 21:30');
    expect(formatDay('2026-10-24T22:30:00Z')).toBe('2026-10-25');
    for (const bad of ['', 'nonsense']) {
      expect(formatStamp(bad)).toBe('');
      expect(formatDay(bad)).toBe('');
    }
  });
  it('exportRows lists the present kinds in order', () => {
    expect(exportRows(last)).toEqual([
      { id: 'track-export-rc5', label: 'RC-5', value: 'memory 7 (2026-10-24 21:30)' },
      { id: 'track-export-mp3', label: 'MP3', value: '/m/A - B.mp3 (2026-10-24 21:32)' },
    ]);
    const all = {
      ...last, rc500: { memory: 7, track: 2, at: '2026-10-24T18:31:00Z' }, ogg: { path: '/o.ogg', at: '' },
    };
    expect(exportRows(all).map((r) => r.id)).toEqual([
      'track-export-rc5', 'track-export-rc500', 'track-export-mp3', 'track-export-ogg',
    ]);
    expect(exportRows({ ...none, rc500: all.rc500 })).toEqual([
      { id: 'track-export-rc500', label: 'RC-500', value: 'memory 7, track 2 (2026-10-24 21:31)' },
    ]);
    expect(exportRows(none)).toEqual([]);
    expect(exportRows(undefined)).toEqual([]);
    expect(exportRows({ ...none, ogg: { path: '/o.ogg', at: '' } })[0].value).toBe('/o.ogg');
  });
  it('the Tascam row and its Last: line', () => {
    const tascam = { path: 'MUSIC/backing/B/A/03 - S.wav', at: '2026-10-24T18:33:00Z' };
    expect(exportRows({ ...last, tascam })).toEqual([
      { id: 'track-export-rc5', label: 'RC-5', value: 'memory 7 (2026-10-24 21:30)' },
      { id: 'track-export-tascam', label: 'Tascam', value: 'MUSIC/backing/B/A/03 - S.wav (2026-10-24 21:33)' },
      { id: 'track-export-mp3', label: 'MP3', value: '/m/A - B.mp3 (2026-10-24 21:32)' },
    ]);
    expect(lastText('tascam', { ...last, tascam })).toBe('Last: B/A/03 - S.wav, 2026-10-24');
    expect(lastText('tascam', { ...last, tascam: { path: 'MUSIC/BACKING/S.wav', at: '' } })).toBe('Last: MUSIC/BACKING/S.wav');
    expect(lastText('tascam', last)).toBe('');
  });
  it('shortPath cuts the folder first', () => {
    expect(shortPath('/a/b.mp3', 8)).toBe('/a/b.mp3');
    expect(shortPath('/home/me/music/b.mp3', 14)).toBe('/home/m…/b.mp3');
    expect(shortPath('/home/me/music/b.mp3', 14)).toHaveLength(14);
  });
  it('shortPath then cuts the end of the stem, keeping the extension, within max', () => {
    expect(shortPath('/home/a very long name.mp3', 16)).toBe('…/a very lo….mp3');
    expect(shortPath('/home/a very long name.mp3', 16)).toHaveLength(16);
    expect(shortPath('no folder at all.mp3', 10)).toBe('no fo….mp3');
    expect(shortPath('/x/.a very long hidden name', 10)).toBe('…/.a very…');
    expect(shortPath('/x/a.very long extension', 10)).toBe('…/a.very …');
    expect(shortPath('/home/a very long name.mp3', 5)).toBe('…/a …');
    const long = `/music/${'A very long name '.repeat(6)}.mp3`;
    const short = lastShort('mp3', { ...last, mp3: { path: long, at: '2026-10-24T18:32:00Z' } });
    expect(short).toBe(`Last: …/${'A very long name '.repeat(3).slice(0, 43)}….mp3, 2026-10-24`);
  });
  it('shortPath never leaves half of a surrogate pair', () => {
    // The cut in the folder part, then the one in the stem.
    expect(shortPath('/ab🎸cd/efgh/b.mp3', 11)).toBe('/ab…/b.mp3');
    expect(shortPath('/x/ab🎸cdefgh.mp3', 10)).toBe('…/ab….mp3');
  });
  it('lastShort keeps the file name and the date of a long path', () => {
    const path = '/home/player/Music/Backing tracks/For the looper/2026/The Example Band - Stem Mix.mp3';
    const long = { ...last, mp3: { path, at: '2026-10-24T18:32:00Z' } };
    expect(lastShort('mp3', long)).toBe('Last: /home/player/Musi…/The Example Band - Stem Mix.mp3, 2026-10-24');
    expect(lastText('mp3', long)).toBe(`Last: ${path}, 2026-10-24`);
    expect(lastShort('rc5', last)).toBe(lastText('rc5', last));
    expect(lastShort('mp3', last)).toBe(lastText('mp3', last));
    expect(lastShort('mp3', undefined)).toBe('');
  });
  it('lastText', () => {
    expect(lastText('rc5', last)).toBe('Last: memory 7, 2026-10-24');
    expect(lastText('mp3', last)).toBe('Last: /m/A - B.mp3, 2026-10-24');
    expect(lastText('ogg', last)).toBe('');
    expect(lastText('rc500', last)).toBe('');
    expect(lastText('rc500', { ...last, rc500: { memory: 7, track: 2, at: '2026-11-07T10:00:00Z' } })).toBe(
      'Last: memory 7, track 2, 2026-11-07',
    );
    expect(lastText('rc500', { ...last, rc500: { memory: 7, track: 2, at: '' } })).toBe('Last: memory 7, track 2');
    expect(lastText('ogg', undefined)).toBe('');
  });
});
