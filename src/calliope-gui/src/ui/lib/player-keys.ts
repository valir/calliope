// The Player's keys (gui-tablatures plan 2.9): one table for the handler and the `?` list, who keeps
// which key, and when a button or dropdown gives the focus away.

export type PlayerAction =
  | 'play' | 'stop' | 'rew' | 'ff' | 'slower' | 'faster' | 'speed-reset'
  | 'loop-play' | 'loop-on' | 'count-in' | 'train' | 'prev-loop' | 'next-loop' | 'add-loop' | 'mark-start' | 'mark-end'
  | 'section-start' | 'section-end' | 'click'
  | 'zoom-in' | 'zoom-out' | 'page-up' | 'page-down' | 'tab-point' | 'tab-undo' | 'tab-follow' | 'hide' | 'help';

export interface PlayerKey {
  /** `KeyboardEvent.key`; letters in lower case. */
  key: string;
  text: string;
  action: PlayerAction;
  /** Holding the key repeats the action. */
  repeat: boolean;
}

const k = (key: string, action: PlayerAction, text: string, repeat = false): PlayerKey => ({ key, action, text, repeat });

export const PLAYER_KEYS: readonly PlayerKey[] = [
  k(' ', 'play', 'Play / pause'),
  k('s', 'stop', 'Stop: pause and go to the start'),
  k(',', 'rew', 'Rew 5 s'),
  k('.', 'ff', 'FF 5 s'),
  k('[', 'slower', 'Slower'),
  k(']', 'faster', 'Faster'),
  k('Backspace', 'speed-reset', 'Speed back to 100 %'),
  k('p', 'loop-play', 'Play / stop the current loop'),
  k('l', 'loop-on', 'Loop On'),
  k('c', 'count-in', 'Count-In of the loop'),
  k('t', 'train', 'Train on / off'),
  k('ArrowLeft', 'prev-loop', 'Previous loop'),
  k('ArrowRight', 'next-loop', 'Next loop'),
  k('n', 'add-loop', 'New loop'),
  k('b', 'mark-start', "Mark the loop's start"),
  k('e', 'mark-end', "Mark the loop's end"),
  k('Home', 'section-start', 'Start of the section'),
  k('End', 'section-end', 'End of the section'),
  k('m', 'click', 'Metronome of the section'),
  k('+', 'zoom-in', 'Zoom the tab in', true),
  k('-', 'zoom-out', 'Zoom the tab out', true),
  k('PageUp', 'page-up', 'Move up through the tab', true),
  k('PageDown', 'page-down', 'Move down through the tab', true),
  k('d', 'tab-point', 'Synced tab: the bar at the cursor starts here'),
  k('u', 'tab-undo', 'Synced tab: undo the last point'),
  k('f', 'tab-follow', 'Synced tab: follow the music'),
  k('h', 'hide', 'Hide all / show all'),
  k('?', 'help', 'This list'),
];

const NAMES: Record<string, string> = { ' ': 'Space', ArrowLeft: 'Left', ArrowRight: 'Right', PageUp: 'Page Up', PageDown: 'Page Down' };

/** The key as the `?` list shows it. */
export const keyName = (key: string): string => NAMES[key] ?? (/^[a-z]$/.test(key) ? key.toUpperCase() : key);

/** What has the focus, as far as keys are concerned. `text` keeps every key. */
export type Owner = 'page' | 'text' | 'button' | 'radio' | 'dropdown' | 'slider' | 'waveform' | 'tree';

const ARROWS = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'];
const KEPT: Record<Exclude<Owner, 'text'>, readonly string[]> = {
  page: [],
  button: [' ', 'Enter'],
  radio: [' ', 'Enter', ...ARROWS],
  dropdown: [' ', 'Enter', ...ARROWS, 'Home', 'End'],
  slider: [...ARROWS, 'Home', 'End', 'PageUp', 'PageDown'],
  waveform: [...ARROWS, 'Enter', 'Delete', 'a'],
  tree: [...ARROWS, 'Home', 'End', 'Enter', 'PageUp', 'PageDown'],
};

export interface KeyLike {
  key: string;
  /** `KeyboardEvent.code`; the key's position, the same with Shift and in every layout. */
  code?: string;
  shiftKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  getModifierState?: (key: string) => boolean;
}

/** Matched by character, not by position. `null` when the key is not the Player's. */
export function playerKey(e: KeyLike, owner: Owner): PlayerAction | null {
  if (owner === 'text' || e.metaKey || KEPT[owner].includes(e.key)) return null;
  const altGr = e.getModifierState?.('AltGraph') ?? false;
  if (/^[,.[\]+\-?=]$/.test(e.key)) {
    // Shift is ignored and AltGr allowed (Windows reports Ctrl+Alt with it): layouts need them.
    if (!altGr && (e.ctrlKey || e.altKey)) return null;
  } else {
    if (altGr || e.ctrlKey || e.altKey) return null;
  }
  // `=` is `+` without Shift on a US keyboard.
  const key = e.key === '=' ? '+' : /^[A-Za-z]$/.test(e.key) ? e.key.toLowerCase() : e.key;
  // Shift+L stays Loop On; Home and End jump with Shift too; Shift is nothing else on the other keys.
  if (e.shiftKey && (key === ' ' || key === 'Backspace' || key.startsWith('Arrow') || key.startsWith('Page') || (/^[a-z]$/.test(key) && key !== 'l'))) {
    return null;
  }
  return PLAYER_KEYS.find((x) => x.key === key)?.action ?? null;
}

export type BookmarkKey = { n: number; act: 'jump' | 'set' | 'delete' };

/** Matched by position (`Digit0` to `Digit9`), so that it stays the same with Shift and in every layout. */
export function bookmarkKey(e: KeyLike, owner: Owner): BookmarkKey | null {
  if (owner === 'text' || e.metaKey || e.altKey || e.getModifierState?.('AltGraph')) return null;
  const m = /^Digit([0-9])$/.exec(e.code ?? '');
  if (!m) return null;
  const n = Number(m[1]);
  if (e.ctrlKey) return { n, act: e.shiftKey ? 'delete' : 'set' };
  // No present key is lost: `-` is on the 6 key of a French keyboard, `=` on Shift+0 of a German one.
  if (playerKey(e, owner)) return null;
  // French layouts write digits with Shift; on a US keyboard Shift+3 stays without meaning.
  if (e.shiftKey) return /^[0-9]$/.test(e.key) ? { n, act: 'jump' } : null;
  return { n, act: 'jump' };
}

export const BOOKMARK_KEYS = [
  { keys: '1 to 9, 0', text: 'Go to the bookmark' },
  { keys: 'Ctrl + digit', text: 'Set or move the bookmark here' },
  { keys: 'Ctrl + Shift + digit', text: 'Delete the bookmark' },
] as const;

const TEXT_INPUT = 'input:not([type="button"], [type="checkbox"], [type="radio"], [type="submit"], [type="reset"], [type="range"])';
const DROPDOWN = '[aria-haspopup="listbox"], [role="combobox"]';
const OPEN_OVERLAY =
  '[role="dialog"]:not([data-state="closed"]), [role="alertdialog"]:not([data-state="closed"]), [role="listbox"][data-state="open"]';

/** Who has the focus, from the target of a key event. An open dialog or list keeps everything. */
export function ownerOf(target: EventTarget | null): Owner {
  if (document.querySelector(OPEN_OVERLAY)) return 'text';
  if (!(target instanceof Element)) return 'page';
  const in_ = (selector: string): boolean => target.closest(selector) !== null;
  if (in_('[role="dialog"], [role="alertdialog"], [data-popover-content], [role="listbox"], [role="option"]')) return 'text';
  if (in_(`${TEXT_INPUT}, textarea, select, [contenteditable="true"]`)) return 'text';
  if (in_('[data-player-keys]')) return 'waveform';
  if (in_(DROPDOWN)) return 'dropdown';
  if (in_('input[type="radio"], [role="radio"]')) return 'radio';
  if (in_('input[type="range"], [role="slider"]')) return 'slider';
  if (in_('button, a[href], input, [role="button"], [role="checkbox"], [role="switch"], [role="tab"]')) return 'button';
  if (in_('[role="tree"], [role="treeitem"]')) return 'tree';
  return 'page';
}

/**
 * A button clicked with the mouse gives the focus away, so that Space plays again. Not one that opens a
 * popover or list, and not inside a dialog. Reached with Tab (`detail` 0) it keeps Space.
 */
export function blurAfterClick(e: MouseEvent): void {
  if (e.detail === 0 || !(e.target instanceof Element)) return;
  const hit = e.target.closest<HTMLElement>(
    'button, a[href], input[type="checkbox"], input[type="radio"], [role="button"], [role="checkbox"], [role="switch"], [role="radio"]',
  );
  if (!hit || hit.matches('[aria-haspopup]:not([aria-haspopup="false"])')) return;
  if (hit.closest('[role="dialog"], [role="alertdialog"], [role="listbox"]')) return;
  if (hit === document.activeElement) hit.blur();
}

/** For `onOpenChange` of a dropdown: closing it gives the focus away too. */
export function blurClosedDropdown(open: boolean): void {
  const trigger = document.activeElement;
  if (open || !(trigger instanceof HTMLElement) || !trigger.matches(DROPDOWN)) return;
  // Later: Tab closes the list from within its own keydown, before the focus moves on.
  setTimeout(() => {
    if (document.activeElement === trigger) trigger.blur();
  });
}
