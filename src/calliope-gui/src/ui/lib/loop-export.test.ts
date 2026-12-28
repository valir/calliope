import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { applyEvent, attachExport, ex, loadInfo, resetExport } from './export-state.svelte';
import {
  answerLoopConfirm, changeTascamFolder, clearLoopExport, exportLoop, loopExportLine, loopExportShort,
  resetLoopExport, tx,
} from './loop-export.svelte';
import { loop, pl, resetPlayer } from './player-state.svelte';
import type { ExportPlan, ExportSnapshot } from './ipc';

const PATH = '/t/MUSIC/practice/T - B - loop 1.wav';
const WRITTEN = `Written to ${PATH}. Eject the Tascam before you unplug it.`;
const snap = (o: Partial<ExportSnapshot> = {}): ExportSnapshot => ({
  job: 'j1', id: 't1', title: 'T', target: 'tascam-loop', path: PATH, phase: 'writing',
  progress: 0, message: null, clipped: 0, info_error: null, ...o,
});
const done = () => applyEvent({ phase: 'done', path: PATH, clipped: 0, root: '/r', records: [], info_error: null });

type Call = [string, Record<string, unknown>];
let calls: Call[];
let handlers: Record<string, (args: Record<string, unknown>) => unknown>;
let plan: ExportPlan | null;
const sent = (cmd: string) => calls.filter((c) => c[0] === cmd).map((c) => c[1]);
const logs = () => sent('frontend_log').map((a) => a.message as string);
const flush = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  resetExport();
  resetPlayer();
  resetLoopExport();
  pl.status = 'active';
  pl.trackId = 't1';
  calls = [];
  handlers = {};
  plan = { token: 'tok', path: PATH, exists: false, base: '/t' };
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    calls.push([cmd, a]);
    if (handlers[cmd]) return handlers[cmd](a);
    if (cmd === 'prepare_loop_export') return plan;
    if (cmd === 'start_export') return snap();
    return null;
  });
});
afterEach(() => clearMocks());

describe('loop export', () => {
  it('plans, starts and tells the progress and the result', async () => {
    await loadInfo('t1');
    await exportLoop();
    expect(sent('prepare_loop_export')).toEqual([{ id: 't1' }]);
    expect(sent('start_export')[0]).toMatchObject({ token: 'tok', overwrite: false });
    expect(ex.preparing).toBe(false);
    applyEvent({ phase: 'writing', progress: 0.424 });
    expect(loopExportShort()).toBe('Exporting... 42 %');
    expect(loopExportLine()).toBeNull();
    // A running export is neither cleared nor started again.
    clearLoopExport();
    await exportLoop();
    await changeTascamFolder();
    expect(sent('prepare_loop_export')).toHaveLength(1);
    expect(sent('choose_tascam_folder')).toHaveLength(0);
    expect(loopExportShort()).toBe('Exporting... 42 %');

    calls = [];
    done();
    await flush();
    expect(sent('export_info')).toEqual([]);
    expect(loopExportShort()).toBe('Export done');
    expect(loopExportLine()).toEqual({ text: WRITTEN, error: false });
    clearLoopExport();
    expect(loopExportShort()).toBe('');
    expect(loopExportLine()).toBeNull();
  });

  it('tells a failed and a cancelled job', async () => {
    await exportLoop();
    applyEvent({ phase: 'failed', message: 'disk full' });
    expect(loopExportShort()).toBe('Export failed');
    expect(loopExportLine()).toEqual({ text: 'Export failed: disk full', error: true });
    handlers.start_export = () => snap({ job: 'j2' });
    await exportLoop();
    applyEvent({ phase: 'cancelled' });
    expect(loopExportShort()).toBe('Export cancelled');
    expect(loopExportLine()).toEqual({ text: 'Export cancelled; nothing was written.', error: false });
  });

  it('asks before replacing a file', async () => {
    plan = { ...plan!, exists: true };
    await exportLoop();
    expect(tx.confirm?.path).toBe(PATH);
    await exportLoop();
    expect(sent('prepare_loop_export')).toHaveLength(1);
    await answerLoopConfirm(false);
    expect(tx.confirm).toBeNull();
    expect(sent('start_export')).toHaveLength(0);
    await exportLoop();
    await answerLoopConfirm(true);
    expect(sent('start_export')).toEqual([expect.objectContaining({ token: 'tok', overwrite: true })]);
    expect(logs()).toContain(`export confirm answer=yes path=${PATH}`);
  });

  it('shows a refusal and a start error here, not in the Export view', async () => {
    handlers.prepare_loop_export = () => { throw 'No MUSIC folder'; };
    await exportLoop();
    expect(loopExportLine()).toEqual({ text: 'Export failed: No MUSIC folder', error: true });
    expect(loopExportShort()).toBe('Export failed');
    delete handlers.prepare_loop_export;
    handlers.start_export = () => { throw 'An export is running'; };
    await exportLoop();
    expect(loopExportLine()).toEqual({ text: 'Export failed: An export is running', error: true });
    expect(ex.message).toBe('');
    expect(ex.preparing).toBe(false);
  });

  it('a cancelled dialog leaves no message', async () => {
    plan = null;
    await exportLoop();
    expect(loopExportLine()).toBeNull();
    expect(sent('start_export')).toHaveLength(0);
  });

  it('prepares only after a pending loop command has answered', async () => {
    let release: (v: unknown) => void = () => {};
    handlers.player_loop = () => new Promise((_, reject) => { release = reject; });
    void loop({ kind: 'mark', edge: 'end' });
    const exporting = exportLoop();
    await flush();
    expect(ex.preparing).toBe(true);
    expect(sent('prepare_loop_export')).toHaveLength(0);
    release('refused');
    await exporting;
    expect(sent('prepare_loop_export')).toHaveLength(1);
  });

  it('does nothing when the track changes while waiting', async () => {
    const exporting = exportLoop();
    pl.trackId = 't2';
    await exporting;
    expect(sent('prepare_loop_export')).toHaveLength(0);
    expect(ex.preparing).toBe(false);
  });

  it('drops an answer that arrives after the track has changed', async () => {
    let release: (v: unknown) => void = () => {};
    let refuse: (v: unknown) => void = () => {};
    handlers.prepare_loop_export = () => new Promise((ok, no) => { release = ok; refuse = no; });
    for (const answer of [() => release(plan), () => release({ ...plan!, exists: true }), () => refuse('No MUSIC folder')]) {
      pl.trackId = 't1';
      const exporting = exportLoop();
      await flush();
      pl.trackId = 't2';
      answer();
      await exporting;
      expect(tx.confirm).toBeNull();
      expect(loopExportLine()).toBeNull();
      expect(ex.preparing).toBe(false);
    }
    expect(sent('start_export')).toHaveLength(0);
  });

  it('does not tell a start error on another track', async () => {
    handlers.start_export = () => { pl.trackId = 't2'; throw 'An export is running'; };
    await exportLoop();
    expect(loopExportLine()).toBeNull();
    expect(logs()).toContain('export failed message=An export is running');
  });

  it('picks another folder', async () => {
    handlers.choose_tascam_folder = () => '/media/T';
    await changeTascamFolder();
    expect(loopExportLine()).toEqual({ text: 'Tascam folder: /media/T', error: false });
    expect(loopExportShort()).toBe('');
    handlers.choose_tascam_folder = () => { throw 'No MUSIC folder'; };
    await changeTascamFolder();
    expect(loopExportLine()).toEqual({ text: 'Folder not changed: No MUSIC folder', error: true });
    handlers.choose_tascam_folder = () => null;
    await changeTascamFolder();
    expect(loopExportLine()).toBeNull();
    expect(logs().filter((m) => m.startsWith('export change'))).toEqual([
      'export change kind=tascam result=picked',
      'export change kind=tascam result=refused',
      'export change kind=tascam result=cancelled',
    ]);
  });

  it('says nothing about another kind of export', async () => {
    handlers.watch_export = () => snap({ target: 'rc5', phase: 'done' });
    await attachExport();
    expect(loopExportLine()).toBeNull();
    expect(loopExportShort()).toBe('');
    // A whole track: its result gives no text, a running one only its progress.
    handlers.watch_export = () => snap({ target: 'tascam', phase: 'done' });
    await attachExport();
    expect(loopExportLine()).toBeNull();
    expect(loopExportShort()).toBe('');
    // Also over an older message, which would hide the progress.
    handlers.choose_tascam_folder = () => '/media/T';
    ex.snap = null;
    await changeTascamFolder();
    handlers.watch_export = () => snap({ target: 'tascam', progress: 0.424 });
    await attachExport();
    expect(loopExportShort()).toBe('Exporting track... 42 %');
    expect(loopExportLine()).toEqual({ text: 'Tascam folder: /media/T', error: false });
  });
});
