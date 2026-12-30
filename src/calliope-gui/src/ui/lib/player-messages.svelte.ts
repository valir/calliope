// The Player's messages, all shown in the header row (gui-tablatures plan 2.8).
import { ui } from './app-state.svelte';
import { bm } from './bookmarks.svelte';
import { loopExportLine } from './loop-export.svelte';
import { pl } from './player-state.svelte';
import { tab } from './tab-state.svelte';
import { syncMessage, syncNote } from './tab-sync.svelte';

export interface PlayerMessage {
  text: string;
  error: boolean;
  testid?: string;
}

/**
 * What the header row has to tell, in order. What a panel would say is added only while that panel is
 * hidden, so that a refused key says why.
 */
export function playerMessages(): PlayerMessage[] {
  const list: PlayerMessage[] = [];
  const add = (text: string | null | undefined, error: boolean, testid?: string): void => {
    if (text) list.push({ text, error, testid });
  };
  if (pl.status === 'loading') add(`Loading... ${Math.round(pl.progress * 100)}%`, false);
  else if (pl.status === 'error') add(pl.message, true);
  else if (pl.status === 'inactive') add(pl.message, false);
  add(pl.audioError, true);
  add(pl.stateError, true, 'player-state-error');
  // With the waveform on the screen its triangle tells what was set or deleted.
  const note = bm.note;
  if (note && note.trackId === pl.trackId && (note.always || ui.playerHidden === 'all')) add(note.text, note.error, 'bookmark-note');
  add(pl.snap?.note, false, 'player-note');
  const line = loopExportLine();
  if (line) add(line.text, line.error, 'loop-export-line');

  // The tablature box. What is about the file is shown there, unless it has no room for text.
  add(tab.note, false, 'tab-note');
  add(tab.addError, true, 'tab-add-error');
  if (tab.space >= 0 && tab.space < 28) add(tab.error, true, 'tab-error');
  add(syncNote(), false, 'sync-note');
  const sync = syncMessage();
  if (sync) add(sync.text, sync.error, 'sync-message');

  // Sections and Loops.
  if (ui.playerHidden !== 'none') {
    add(pl.snap?.loop_message || pl.actionError, true);
    if (pl.sectionError) add(pl.sectionError, true);
    else add(pl.sectionNote, false);
  }
  // Playback.
  if (ui.playerHidden === 'all') add(pl.speedError, true);
  return list;
}
