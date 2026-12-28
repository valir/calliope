import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import LibraryView from './LibraryView.svelte';
import { lib, mergeTracks, resetLibrary } from '$lib/library-state.svelte';
import { EDITOR_FIXTURE_TRACKS, FIXTURE_TRACKS } from '$lib/fixture-tracks';
import { formatStamp } from '$lib/export-format';
import type { Picked, SaveTrackRequest, TrackRecord } from '$lib/ipc';

let tracks: TrackRecord[] = [];
let calls: { cmd: string; args: unknown }[] = [];
let saves: SaveTrackRequest[] = [];
let pick: Picked | null = null;
let saveError: string | null = null;
let exportPath: string | null = null;
let logs: string[] = [];
const NEW_MODIFIED = '2026-10-05T09:00:00Z';

beforeEach(() => {
  tracks = structuredClone(FIXTURE_TRACKS);
  calls = [];
  logs = [];
  saves = [];
  pick = null;
  saveError = null;
  exportPath = '/tmp/out/export.zip';
  resetLibrary();
  mockIPC((cmd, args) => {
    if (cmd === 'frontend_log') logs.push(String((args as { message: string }).message));
    else calls.push({ cmd, args });
    switch (cmd) {
      case 'get_repository':
        return { root: '/tmp/repo', is_default: true, status: 'ok' };
      case 'list_tracks':
        return { root: '/tmp/repo', tracks, problems: [] };
      case 'pick_tablature':
        return pick;
      case 'save_track': {
        const req = (args as { request: SaveTrackRequest }).request;
        saves.push(req);
        if (saveError) throw new Error(saveError);
        const t = tracks.find((x) => x.id === req.id)!;
        const updated: TrackRecord = {
          ...t,
          ...req.edits,
          tablatures: req.tablatures.map((e) => (e.kind === 'add' ? `added-${e.token}.gp5` : e.name)),
          modified: NEW_MODIFIED,
          revision: 'r-new',
        };
        tracks = tracks.map((x) => (x.id === t.id ? updated : x));
        return { track: updated, warnings: [] };
      }
      case 'delete_track':
        tracks = tracks.filter((t) => t.id !== (args as { id: string }).id);
        return undefined;
      case 'export_track':
      case 'export_tablature':
        return exportPath;
    }
    return undefined;
  });
});
afterEach(() => {
  cleanup();
  clearMocks();
});

const barBtn = (name: string) =>
  within(screen.getByRole('toolbar', { name: 'Track actions' })).getByRole('button', { name }) as HTMLButtonElement;
const tabBtn = (name: string) =>
  within(screen.getByRole('region', { name: 'Tablature Files' })).getByRole('button', { name }) as HTMLButtonElement;
const BAR = ['Edit', 'Save', 'Cancel', 'Export', 'Delete'];
const btn = (name: string) => (BAR.includes(name) ? barBtn(name) : tabBtn(name));
const anyBtn = (name: string) => screen.getByRole('button', { name }) as HTMLButtonElement;
const field = (label: string) => screen.getByLabelText(label) as HTMLInputElement;
const tabs = () => screen.queryAllByRole('option');
const clickBtn = async (name: string) => {
  await fireEvent.click(btn(name));
  await tick();
};

// The row's accessible name starts with its type badge ("Backing track " / "Stem track ").
const rowName = (title: string) =>
  new RegExp(`^(Backing track |Stem track )?${title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`);

async function open(title: string | null): Promise<void> {
  render(LibraryView);
  await waitFor(() => expect(screen.queryAllByRole('treeitem').length).toBeGreaterThan(0));
  if (title === null) return;
  await fireEvent.click(anyBtn('Expand all'));
  await tick();
  await fireEvent.click(screen.getByRole('treeitem', { name: rowName(title) }));
  await tick();
}
const edit = async () => {
  await clickBtn('Edit');
  await tick();
};
const calledCmds = () => calls.map((c) => c.cmd);

describe('Track pane: states', () => {
  it('AC6: empty library shows empty disabled fields and disabled buttons', async () => {
    tracks = [];
    render(LibraryView);
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('No tracks'));
    for (const l of ['Band', 'Album', 'Title', 'Composers', 'Year', 'Source link', 'Copyright', 'Track ID', 'Modified']) {
      expect(field(l).disabled).toBe(true);
      expect(field(l).value).toBe('');
    }
    for (const b of ['Edit', 'Save', 'Cancel', 'Export', 'Delete', 'Add', 'Update', 'Remove']) {
      expect(btn(b).disabled).toBe(true);
    }
    expect(tabBtn('Export').disabled).toBe(true);
  });

  it('AC7: no selection shows the same inactive pane', async () => {
    await open(null);
    expect(field('Title').disabled).toBe(true);
    expect(field('Title').value).toBe('');
    for (const b of ['Edit', 'Save', 'Cancel', 'Export', 'Delete']) expect(btn(b).disabled).toBe(true);
    expect(btn('Add').disabled).toBe(true);
  });

  it('AC8: selection shows the metadata; Edit/Export/Delete on, Save off; bar after the fields', async () => {
    await open('Slow Burn');
    expect(field('Band').value).toBe('Amber Fields');
    expect(field('Title').value).toBe('Slow Burn');
    expect(field('Composers').value).toBe('Ann Example\nBo Sample');
    expect(field('Year').value).toBe('2019');
    expect(field('Track ID').value).toBe(FIXTURE_TRACKS[0].id);
    expect(field('Position').value).toBe('none');
    expect(field('Audio file').value).toBe('backing.mp3');
    expect(field('Modified').value).toBe('2026-10-01T12:00:00Z');
    expect(field('Title').readOnly).toBe(true);
    expect(btn('Edit').disabled).toBe(false);
    expect(btn('Export').disabled).toBe(false);
    expect(btn('Delete').disabled).toBe(false);
    expect(btn('Save').disabled).toBe(true);
    expect(btn('Cancel').disabled).toBe(true);
    const bar = screen.getByRole('toolbar', { name: 'Track actions' });
    expect(field('Copyright').compareDocumentPosition(bar) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(btn('Add').disabled).toBe(true);
  });

  it('AC9: Edit makes fields editable except the read-only ones; buttons switch', async () => {
    await open('Slow Burn');
    await edit();
    expect(field('Title').readOnly).toBe(false);
    expect(field('Composers').readOnly).toBe(false);
    expect(field('Track ID').readOnly).toBe(true);
    expect(field('Position').readOnly).toBe(true);
    expect(field('Audio file').readOnly).toBe(true);
    expect(field('Modified').readOnly).toBe(true);
    expect(btn('Edit').disabled).toBe(true);
    expect(btn('Export').disabled).toBe(true);
    expect(btn('Delete').disabled).toBe(true);
    expect(btn('Save').disabled).toBe(false);
    expect(btn('Cancel').disabled).toBe(false);
    expect(btn('Add').disabled).toBe(false);
    expect((screen.getByRole('searchbox') as HTMLInputElement).disabled).toBe(true);
  });

  it('Ctrl+E edits, Escape cancels an unchanged edit without asking', async () => {
    await open('Slow Burn');
    await fireEvent.keyDown(window, { key: 'e', code: 'KeyE', ctrlKey: true });
    await tick();
    expect(btn('Save').disabled).toBe(false);
    await fireEvent.keyDown(window, { key: 'Escape', code: 'Escape' });
    await tick();
    expect(btn('Edit').disabled).toBe(false);
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });
});

describe('Track pane: stem tracks', () => {
  it('shows Stem track, the six stem names and the original file; audio is none', async () => {
    await open('Glass Harbour');
    expect(field('Type').value).toBe('Stem track');
    expect(field('Audio file').value).toBe('none');
    expect(field('Original').value).toBe('original.flac');
    expect(field('Stem model').value).toBe('htdemucs_6s');
    const names = within(screen.getByRole('list', { name: 'Stems' })).getAllByRole('listitem');
    expect(names.map((n) => n.textContent!.trim())).toEqual(
      ['vocals', 'drums', 'bass', 'guitar', 'piano', 'other'],
    );
  });

  it('a backing track shows its type and audio file, no Original or Stems', async () => {
    await open('Slow Burn');
    expect(field('Type').value).toBe('Backing track');
    expect(field('Audio file').value).toBe('backing.mp3');
    expect(screen.queryByLabelText('Original')).toBeNull();
    expect(screen.queryByRole('list', { name: 'Stems' })).toBeNull();
  });
});

describe('Track pane: backing tracks row', () => {
  it('lists name (file) for a track with backings, and nothing without', async () => {
    tracks = structuredClone([...FIXTURE_TRACKS.slice(0, 6), EDITOR_FIXTURE_TRACKS[0]]);
    await open('Glass Harbour');
    const items = within(screen.getByRole('list', { name: 'Backing tracks' })).getAllByRole('listitem');
    expect(items.map((n) => n.textContent!.trim())).toEqual(['Backing (backings/backing.flac)']);
    cleanup();
    await open('Slow Burn');
    expect(screen.queryByRole('list', { name: 'Backing tracks' })).toBeNull();
  });
});

describe('Track pane: saving and discarding', () => {
  it('AC10: save sends the edits, shows the returned Modified, returns to view mode', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.input(field('Title'), { target: { value: '  Slow Burn II ' } });
    await fireEvent.input(field('Year'), { target: { value: '' } });
    await fireEvent.input(field('Composers'), { target: { value: 'A\n\nB\n' } });
    await clickBtn('Save');
    await waitFor(() => expect(btn('Edit').disabled).toBe(false));
    expect(saves.length).toBe(1);
    expect(saves[0].id).toBe(FIXTURE_TRACKS[0].id);
    expect(saves[0].revision).toBe('r1');
    expect(saves[0].edits.title).toBe('Slow Burn II');
    expect(saves[0].edits.year).toBeNull();
    expect(saves[0].edits.composers).toEqual(['A', 'B']);
    expect(field('Modified').value).toBe(NEW_MODIFIED);
    expect(field('Title').readOnly).toBe(true);
    expect(screen.getByRole('status').textContent).toContain('Saved');
  });

  it('Ctrl+S saves', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.keyDown(window, { key: 's', code: 'KeyS', ctrlKey: true });
    await waitFor(() => expect(saves.length).toBe(1));
  });

  it('a validation error stays in edit mode without calling save_track', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.input(field('Title'), { target: { value: '  ' } });
    await clickBtn('Save');
    expect(saves.length).toBe(0);
    expect(screen.getByText('Title is required')).toBeTruthy();
    expect(field('Title').getAttribute('aria-invalid')).toBe('true');
    expect(btn('Save').disabled).toBe(false);
  });

  it('a save error stays in edit mode and shows the message', async () => {
    saveError = 'disk full';
    await open('Slow Burn');
    await edit();
    await fireEvent.input(field('Title'), { target: { value: 'X' } });
    await clickBtn('Save');
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('disk full'));
    expect(btn('Save').disabled).toBe(false);
    expect(field('Title').value).toBe('X');
  });

  it('a conflict keeps edit mode and the draft; Cancel then discards and reloads without asking', async () => {
    saveError = 'conflict: track changed on disk';
    await open('Slow Burn');
    await edit();
    await fireEvent.input(field('Title'), { target: { value: 'Typed' } });
    await clickBtn('Save');
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Cancel to reload it'));
    expect(field('Title').value).toBe('Typed');
    expect(btn('Cancel').disabled).toBe(false);
    expect(calledCmds().filter((c) => c === 'list_tracks').length).toBe(1);
    await clickBtn('Cancel');
    await waitFor(() => expect(btn('Edit').disabled).toBe(false));
    expect(screen.queryByRole('alertdialog')).toBeNull();
    expect(field('Title').value).not.toBe('Typed');
    expect(calledCmds().filter((c) => c === 'list_tracks').length).toBe(2);
  });

  it('Escape after a conflict also discards and reloads', async () => {
    saveError = 'conflict: track changed on disk';
    await open('Slow Burn');
    await edit();
    await fireEvent.input(field('Title'), { target: { value: 'Typed' } });
    await clickBtn('Save');
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Cancel to reload it'));
    await fireEvent.keyDown(window, { key: 'Escape', code: 'Escape' });
    await waitFor(() => expect(btn('Edit').disabled).toBe(false));
    expect(calledCmds().filter((c) => c === 'list_tracks').length).toBe(2);
  });

  it('Cancel with changes asks "Discard your changes?"; No keeps editing, Yes discards', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.input(field('Title'), { target: { value: 'Changed' } });
    await clickBtn('Cancel');
    const dlg = await screen.findByRole('alertdialog');
    expect(dlg.textContent).toContain('Discard your changes?');
    await fireEvent.click(within(dlg).getByRole('button', { name: 'No' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    expect(field('Title').value).toBe('Changed');
    expect(btn('Save').disabled).toBe(false);

    await fireEvent.keyDown(window, { key: 'Escape', code: 'Escape' });
    const dlg2 = await screen.findByRole('alertdialog');
    await fireEvent.click(within(dlg2).getByRole('button', { name: 'Yes' }));
    await waitFor(() => expect(btn('Edit').disabled).toBe(false));
    expect(field('Title').value).toBe('Slow Burn');
    expect(saves.length).toBe(0);
  });
});

describe('Track pane: position and rename', () => {
  it('the Position row shows the number, and stays read-only while editing', async () => {
    tracks[0] = { ...tracks[0], position: 3 };
    await open('3. Slow Burn');
    expect(field('Position').value).toBe('3');
    await edit();
    expect(field('Position').readOnly).toBe(true);
  });

  it('an album change asks first; No keeps editing and saves nothing, Yes sends one save_track with the group', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.input(field('Album'), { target: { value: 'Northern Road' } });
    await clickBtn('Save');
    const dlg = await screen.findByRole('alertdialog');
    expect(dlg.textContent).toContain('Rename the album "Northern Roads" to "Northern Road" for 2 tracks?');
    await fireEvent.click(within(dlg).getByRole('button', { name: 'No' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    expect(saves.length).toBe(0);
    expect(field('Album').value).toBe('Northern Road');
    expect(btn('Save').disabled).toBe(false);

    await clickBtn('Save');
    await fireEvent.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: 'Yes' }));
    await waitFor(() => expect(saves.length).toBe(1));
    expect(saves[0].group?.map((g) => [g.id, g.album])).toEqual([[FIXTURE_TRACKS[1].id, 'Northern Road']]);
  });
});

describe('Track pane: delete and export', () => {
  it('Delete confirms, then calls delete_track and clears the selection', async () => {
    await open('Slow Burn');
    await clickBtn('Delete');
    const dlg = await screen.findByRole('alertdialog');
    expect(dlg.textContent).toContain(
      'Delete track "Slow Burn"? It will be moved to the repository\'s trash folder.',
    );
    expect(calledCmds()).not.toContain('delete_track');
    await fireEvent.click(within(dlg).getByRole('button', { name: 'Yes' }));
    await waitFor(() => expect(calledCmds()).toContain('delete_track'));
    expect(calls.find((c) => c.cmd === 'delete_track')!.args).toEqual({
      id: FIXTURE_TRACKS[0].id,
      revision: 'r1',
    });
    await waitFor(() => expect(field('Title').value).toBe(''));
  });

  it('Delete answered No does nothing', async () => {
    await open('Slow Burn');
    await clickBtn('Delete');
    const dlg = await screen.findByRole('alertdialog');
    await fireEvent.click(within(dlg).getByRole('button', { name: 'No' }));
    await tick();
    expect(calledCmds()).not.toContain('delete_track');
  });

  it('Export shows "Exported to <path>"; a cancelled dialog shows nothing', async () => {
    await open('Slow Burn');
    await clickBtn('Export');
    await waitFor(() => expect(screen.getByRole('status').textContent).toBe('Exported to /tmp/out/export.zip'));
    exportPath = null;
    await clickBtn('Export');
    await tick();
    expect(screen.queryByRole('status')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

describe('Tablature panel', () => {
  it('AC11: track 1 lists its 2 tablatures in edit mode', async () => {
    await open('Slow Burn');
    await edit();
    expect(tabs().map((o) => o.textContent!.trim())).toEqual(['slow-burn.gp5', 'slow-burn-solo.gp']);
    expect(screen.getByText('Tablature Files')).toBeTruthy();
  });

  it('AC12: track 2 has no tablatures; only Add is enabled', async () => {
    await open('after midnight');
    await edit();
    expect(tabs().length).toBe(0);
    expect(btn('Add').disabled).toBe(false);
    for (const b of ['Update', 'Export', 'Remove']) expect(tabBtn(b).disabled).toBe(true);
  });

  it('AC13: a selected row enables Update, Export and Remove', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.click(tabs()[0]);
    await tick();
    expect(tabs()[0].getAttribute('aria-selected')).toBe('true');
    for (const b of ['Add', 'Update', 'Export', 'Remove']) expect(tabBtn(b).disabled).toBe(false);
  });

  it('AC14/AC15: Add calls pick_tablature("add") and selects the new row', async () => {
    pick = { token: 'p1', name: 'riff.gp5' };
    await open('after midnight');
    await edit();
    await clickBtn('Add');
    await waitFor(() => expect(tabs().length).toBe(1));
    expect(calls.find((c) => c.cmd === 'pick_tablature')!.args).toEqual({ purpose: 'add' });
    expect(tabs()[0].textContent).toContain('riff.gp5');
    expect(tabs()[0].textContent).toContain('new');
    expect(tabs()[0].getAttribute('aria-selected')).toBe('true');
    expect(btn('Remove').disabled).toBe(false);
  });

  it('a cancelled pick changes nothing', async () => {
    pick = null;
    await open('Slow Burn');
    await edit();
    await clickBtn('Add');
    await tick();
    expect(tabs().length).toBe(2);
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('a name clash shows an error and adds nothing', async () => {
    pick = { token: 'p2', name: 'SLOW-BURN.GP5' };
    await open('Slow Burn');
    await edit();
    await clickBtn('Add');
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('already listed'));
    expect(tabs().length).toBe(2);
  });

  it('AC16: Save after Add sends {kind:"add", token}', async () => {
    pick = { token: 'p1', name: 'riff.gp5' };
    await open('after midnight');
    await edit();
    await clickBtn('Add');
    await waitFor(() => expect(tabs().length).toBe(1));
    await clickBtn('Save');
    await waitFor(() => expect(saves.length).toBe(1));
    expect(saves[0].tablatures).toContainEqual({ kind: 'add', token: 'p1' });
  });

  it('Update stages a replace of the selected row', async () => {
    pick = { token: 'p3', name: 'better.gp5' };
    await open('Slow Burn');
    await edit();
    await fireEvent.click(tabs()[0]);
    await clickBtn('Update');
    await waitFor(() => expect(tabs()[0].textContent).toContain('better.gp5'));
    expect(calls.find((c) => c.cmd === 'pick_tablature')!.args).toEqual({ purpose: 'update' });
    expect(tabs()[0].textContent).toContain('updated');
    await clickBtn('Save');
    await waitFor(() => expect(saves.length).toBe(1));
    expect(saves[0].tablatures[0]).toEqual({ kind: 'replace', name: 'slow-burn.gp5', token: 'p3' });
  });

  async function removeFirst(answer: 'Yes' | 'No'): Promise<HTMLElement> {
    await open('Slow Burn');
    await edit();
    await fireEvent.click(tabs()[0]);
    await clickBtn('Remove');
    const dlg = await screen.findByRole('alertdialog');
    await fireEvent.click(within(dlg).getByRole('button', { name: answer }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    return dlg;
  }

  it('AC17: Remove asks Delete tablature "<name>"?', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.click(tabs()[0]);
    await clickBtn('Remove');
    const dlg = await screen.findByRole('alertdialog');
    expect(dlg.textContent).toContain('Delete tablature "slow-burn.gp5"?');
  });

  it('AC18: Yes removes the row without any IPC call; No keeps it', async () => {
    await removeFirst('No');
    expect(tabs().length).toBe(2);
    cleanup();
    resetLibrary();
    calls = [];
    await removeFirst('Yes');
    expect(tabs().map((o) => o.textContent!.trim())).toEqual(['slow-burn-solo.gp']);
    expect(calledCmds()).not.toContain('save_track');
    expect(calledCmds()).not.toContain('delete_tablature');
    expect(btn('Remove').disabled).toBe(true);
  });

  it('AC19: Save after Remove omits the removed name', async () => {
    await removeFirst('Yes');
    await clickBtn('Save');
    await waitFor(() => expect(saves.length).toBe(1));
    expect(saves[0].tablatures).toEqual([{ kind: 'keep', name: 'slow-burn-solo.gp' }]);
  });

  it('tablature Export calls export_tablature for a saved row', async () => {
    await open('Slow Burn');
    await edit();
    await fireEvent.click(tabs()[1]);
    await fireEvent.click(tabBtn('Export'));
    await waitFor(() =>
      expect(calls.find((c) => c.cmd === 'export_tablature')!.args).toEqual({
        id: FIXTURE_TRACKS[0].id,
        name: 'slow-burn-solo.gp',
      }),
    );
  });

  it('Track 5 (5 tablatures) renders a scrollable list that fits 4 rows', async () => {
    await open('Open Water');
    await edit();
    expect(tabs().length).toBe(5);
    const list = screen.getByRole('listbox');
    expect(list.className).toContain('overflow-y-auto');
    expect(list.className).toContain('max-h-32'); // 8rem = 4 rows of h-8
    expect(tabs()[0].className).toContain('h-8');
  });
});

describe('Track pane: export rows', () => {
  const withExports = (): TrackRecord => ({
    ...structuredClone(FIXTURE_TRACKS[0]),
    exports: {
      rc5: { memory: 7, at: '2026-10-24T12:00:00Z' },
      mp3: { path: '/m/A - B.mp3', at: '2026-10-24T12:00:00Z' },
      ogg: null,
    },
  });
  const exportIds = () => Array.from(document.querySelectorAll('[id^="track-export-"]')).map((e) => e.id);

  it('a never-exported track shows no export rows', async () => {
    await open(FIXTURE_TRACKS[0].title);
    expect(exportIds()).toEqual([]);
  });

  it('shows the recorded kinds, read-only also in edit mode, and saves no exports', async () => {
    tracks[0] = withExports();
    await open(tracks[0].title);
    expect(exportIds()).toEqual(['track-export-rc5', 'track-export-mp3']);
    expect(field('RC-5').value).toMatch(/^memory 7 \(2026-10-2\d \d\d:\d\d\)$/);
    expect(field('MP3').value).toContain('/m/A - B.mp3 (');
    await clickBtn('Edit');
    expect(field('RC-5').readOnly).toBe(true);
    expect(field('MP3').readOnly).toBe(true);
    await fireEvent.input(field('Title'), { target: { value: 'Changed' } });
    await clickBtn('Save');
    expect(saves).toHaveLength(1);
    expect('exports' in saves[0]).toBe(false);
  });

  it('shows the RC-500 and Tascam rows between RC-5 and MP3', async () => {
    const t = withExports();
    const path = 'MUSIC/backing/B/A/03 - S.wav';
    t.exports = {
      ...t.exports!,
      rc500: { memory: 7, track: 2, at: '2026-11-07T17:30:00Z' },
      tascam: { path, at: '2026-12-28T20:00:00Z' },
    };
    tracks[0] = t;
    await open(t.title);
    expect(exportIds()).toEqual(['track-export-rc5', 'track-export-rc500', 'track-export-tascam', 'track-export-mp3']);
    expect(field('Tascam').value).toBe(`${path} (${formatStamp('2026-12-28T20:00:00Z')})`);
    expect(field('RC-500').value).toBe(`memory 7, track 2 (${formatStamp('2026-11-07T17:30:00Z')})`);
    expect(logs).toContain('track exports id=' + t.id + ' rows=rc5,rc500,tascam,mp3');
  });

  it('mergeTracks during edit mode updates the rows and keeps the draft', async () => {
    await open(FIXTURE_TRACKS[0].title);
    await clickBtn('Edit');
    await fireEvent.input(field('Title'), { target: { value: 'Draft title' } });
    mergeTracks('/tmp/repo', [withExports()]);
    await tick();
    expect(exportIds()).toEqual(['track-export-rc5', 'track-export-mp3']);
    expect(field('Title').value).toBe('Draft title');
    expect(lib.mode).toBe('edit');
  });
});
