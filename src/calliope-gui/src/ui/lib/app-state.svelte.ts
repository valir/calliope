import {
  checkEdgeAi, frontendLog, setPlayerHidden as savePlayerHidden, type EdgeAiState, type PlayerHidden, type Theme,
} from './ipc';
import type { ViewId } from './views';

export const ui = $state({
  view: 'library' as ViewId,
  theme: 'dark' as Theme,
  version: '',
  navCollapsed: false,
  /** Edge-AI status for the footer; refreshed at start-up and after Settings changes. */
  edgeAi: 'not-configured' as EdgeAiState,
  /** Set by "Change in Settings"; the Stem extraction card scrolls to itself and clears it. */
  settingsTarget: '' as '' | 'stem',
  /** What the Player hides to give the tablature its room, for all tracks. */
  playerHidden: 'none' as PlayerHidden,
  /** Zoom of the tablatures in percent, for all tracks. */
  tabZoom: 100,
});

export function applyEdgeAi(state: EdgeAiState): void {
  ui.edgeAi = state;
}

export async function refreshEdgeAi(): Promise<void> {
  try {
    ui.edgeAi = (await checkEdgeAi()).state;
  } catch {
    ui.edgeAi = 'unreachable';
  }
}

/** Changes what the Player hides and remembers it; when saving fails the state holds for this run. */
export function hidePlayerParts(hidden: PlayerHidden, via: 'button' | 'key' | 'add'): void {
  if (ui.playerHidden === hidden) return;
  ui.playerHidden = hidden;
  void frontendLog(`player hidden=${hidden} via=${via}`);
  savePlayerHidden(hidden).catch((e) => void frontendLog(`error set_player_hidden: ${String(e)}`));
}
