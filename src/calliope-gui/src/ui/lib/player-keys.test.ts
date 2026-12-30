import { afterEach, describe, expect, it } from 'vitest';
import { bookmarkKey, keyName, ownerOf, playerKey, PLAYER_KEYS, type BookmarkKey, type KeyLike, type Owner } from './player-keys';

const ev = (key: string, mods: Partial<KeyLike> & { altGraph?: boolean } = {}): KeyLike => ({
  key, shiftKey: false, ctrlKey: false, altKey: false, metaKey: false, ...mods,
  getModifierState: (name) => name === 'AltGraph' && !!mods.altGraph,
});
const page = (key: string, mods: Parameters<typeof ev>[1] = {}) => playerKey(ev(key, mods), 'page');

describe('playerKey', () => {
  it('maps every key of the table, and no key or action twice', () => {
    for (const k of PLAYER_KEYS) expect(page(k.key), k.key).toBe(k.action);
    expect(new Set(PLAYER_KEYS.map((k) => k.key)).size).toBe(PLAYER_KEYS.length);
    expect(new Set(PLAYER_KEYS.map((k) => k.action)).size).toBe(PLAYER_KEYS.length);
    expect(PLAYER_KEYS.filter((k) => k.repeat).map((k) => keyName(k.key))).toEqual(['+', '-', 'Page Up', 'Page Down']);
    expect(page('x')).toBeNull();
    expect(page('Escape')).toBeNull();
  });

  it('takes punctuation with AltGr as Linux and as Windows report it, and ignores Shift on it', () => {
    expect(page('[', { altGraph: true })).toBe('slower');
    expect(page('[', { altGraph: true, ctrlKey: true, altKey: true })).toBe('slower');
    expect(page(']', { altGraph: true, ctrlKey: true, altKey: true })).toBe('faster');
    expect(page('?', { shiftKey: true })).toBe('help');
    expect(page('+', { shiftKey: true })).toBe('zoom-in');
    expect(page('=')).toBe('zoom-in');
    expect(page('[', { ctrlKey: true, altKey: true })).toBeNull();
    expect(page('[', { altGraph: true, metaKey: true })).toBeNull();
  });

  it('takes letters in both cases, without Shift except Shift+L', () => {
    expect(page('S')).toBe('stop');
    expect(page('H')).toBe('hide');
    expect(page('L', { shiftKey: true })).toBe('loop-on');
    expect(page('l', { shiftKey: true })).toBe('loop-on');
    expect(page('S', { shiftKey: true })).toBeNull();
    expect(page(' ', { shiftKey: true })).toBeNull();
    expect(page('Home', { shiftKey: true })).toBe('section-start');
    expect(page('s', { altGraph: true })).toBeNull();
  });

  it('does nothing with Ctrl, Alt or Meta', () => {
    for (const k of PLAYER_KEYS) {
      for (const mod of ['ctrlKey', 'altKey', 'metaKey'] as const) expect(page(k.key, { [mod]: true }), `${mod} ${k.key}`).toBeNull();
    }
  });

  it.each<[Owner, string[], string[]]>([
    ['text', [' ', 's', '?', 'Backspace'], []],
    ['button', [' ', 'Enter'], ['s', 'Home', 'ArrowLeft']],
    ['radio', [' ', 'ArrowLeft'], ['s', 'Home']],
    ['dropdown', [' ', 'ArrowLeft', 'Home', 'End'], ['s', 'PageDown', 'Backspace']],
    ['slider', ['ArrowRight', 'Home', 'PageUp'], [' ', 's']],
    ['waveform', ['ArrowLeft', 'Delete', 'a', 'Enter'], [' ', 'Backspace', 'Home']],
    ['tree', ['ArrowLeft', 'Home', 'End', 'PageDown', 'Enter'], [' ', 's', 'Backspace']],
  ])('%s keeps its keys and passes the others', (owner, kept, passed) => {
    for (const key of kept) expect(playerKey(ev(key), owner), key).toBeNull();
    for (const key of passed) expect(playerKey(ev(key), owner), key).not.toBeNull();
  });
});

describe('ownerOf', () => {
  afterEach(() => void (document.body.innerHTML = ''));
  const of = (html: string): Owner => {
    document.body.innerHTML = html;
    return ownerOf(document.querySelector('#t'));
  };

  it('names what has the focus', () => {
    expect(of('<div id="t"></div>')).toBe('page');
    expect(of('<input id="t">')).toBe('text');
    expect(of('<input type="text" readonly id="t">')).toBe('text');
    expect(of('<textarea id="t"></textarea>')).toBe('text');
    expect(of('<select id="t"></select>')).toBe('text');
    expect(of('<button id="t"></button>')).toBe('button');
    expect(of('<a href="#" id="t">x</a>')).toBe('button');
    expect(of('<input type="checkbox" id="t">')).toBe('button');
    expect(of('<button role="switch" id="t"></button>')).toBe('button');
    expect(of('<input type="radio" id="t">')).toBe('radio');
    expect(of('<button aria-haspopup="listbox" id="t"></button>')).toBe('dropdown');
    expect(of('<span role="slider" id="t"></span>')).toBe('slider');
    expect(of('<canvas role="slider" data-player-keys id="t"></canvas>')).toBe('waveform');
    expect(of('<div role="tree"><div role="treeitem" id="t"></div></div>')).toBe('tree');
    expect(of('<div role="dialog"><button id="t"></button></div>')).toBe('text');
  });

  it('keeps every key while a dialog or a list is open', () => {
    expect(of('<div role="alertdialog"></div><div id="t"></div>')).toBe('text');
    expect(of('<div role="listbox" data-state="open"></div><div id="t"></div>')).toBe('text');
    expect(of('<div role="dialog" data-state="closed"></div><div id="t"></div>')).toBe('page');
  });
});

describe('bookmarkKey', () => {
  const bm = (key: string, code: string | undefined, mods: Parameters<typeof ev>[1] = {}): BookmarkKey | null =>
    bookmarkKey(ev(key, { code, ...mods }), 'page');

  it.each<[string, string | undefined, Parameters<typeof ev>[1], BookmarkKey | null]>([
    ['3', 'Digit3', {}, { n: 3, act: 'jump' }],
    ['0', 'Digit0', {}, { n: 0, act: 'jump' }],
    ['3', 'Digit3', { ctrlKey: true }, { n: 3, act: 'set' }],
    ['#', 'Digit3', { ctrlKey: true, shiftKey: true }, { n: 3, act: 'delete' }],
    ['"', 'Digit3', { ctrlKey: true }, { n: 3, act: 'set' }],
    ['3', 'Digit3', { shiftKey: true }, { n: 3, act: 'jump' }],
    ['#', 'Digit3', { shiftKey: true }, null],
    ['-', 'Digit6', {}, null],
    ['6', 'Digit6', { shiftKey: true }, { n: 6, act: 'jump' }],
    ['=', 'Digit0', { shiftKey: true }, null],
    ['3', 'Digit3', { altKey: true }, null],
    ['3', 'Digit3', { metaKey: true }, null],
    ['3', 'Digit3', { ctrlKey: true, altKey: true }, null],
    ['3', 'Digit3', { altGraph: true }, null],
    ['3', 'Numpad3', {}, null],
    ['End', 'Numpad1', {}, null],
    ['F3', 'F3', {}, null],
    ['3', undefined, {}, null],
  ])('%s %s %j', (key, code, mods, want) => {
    expect(bm(key, code, mods), `${key} ${code}`).toEqual(want);
  });

  it('leaves the digits to text fields, with Ctrl or not', () => {
    for (const mods of [{}, { ctrlKey: true }, { ctrlKey: true, shiftKey: true }]) {
      expect(bookmarkKey(ev('3', { code: 'Digit3', ...mods }), 'text')).toBeNull();
    }
  });

  it.each<Owner>(['button', 'radio', 'dropdown', 'slider', 'waveform', 'tree'])('%s passes the digit on', (owner) => {
    expect(bookmarkKey(ev('3', { code: 'Digit3' }), owner)).toEqual({ n: 3, act: 'jump' });
  });
});
