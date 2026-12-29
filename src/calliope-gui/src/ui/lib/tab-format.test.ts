import { describe, expect, it } from 'vitest';
import { tabFormat } from './tab-format';

const bytes = (text: string): Uint8Array => Uint8Array.from(text, (c) => c.charCodeAt(0));

describe('tabFormat', () => {
  it.each([
    ['a.gp', 'PK\x03\x04rest', 'guitar-pro'],
    ['a.gp', 'PK\x03\x04', 'guitar-pro'],
    ['a.gp', 'PK\x03', 'unknown'],
    ['a.MXL', 'PK\x03\x04rest', 'musicxml'],
    ['a.gpx', 'BCFZ....', 'guitar-pro'],
    ['a.gpx', 'BCFS....', 'guitar-pro'],
    ['a.gpx', 'BCF', 'unknown'],
    ['a.gp5', '\x18FICHIER GUITAR PRO v5.10', 'guitar-pro'],
    ['a.gp5', '\x18FICHIER GUITAR PRO', 'guitar-pro'],
    ['a.gp5', '\x18FICHIER GUITAR PR', 'unknown'],
    ['a.gp5', 'FICHIER GUITAR PRO v5.10', 'unknown'],
    ['a.musicxml', '<?xml version="1.0"?>', 'musicxml'],
    ['a.xml', '\xef\xbb\xbf<?xml', 'musicxml'],
    ['a.xml', '\xef\xbb\xbf', 'unknown'],
    ['a.xml', '\xff\xfe<\x00', 'musicxml'],
    ['a.xml', '\xfe\xff\x00<', 'musicxml'],
    ['a.gp', 'hello world', 'unknown'],
    ['a.gp', '', 'unknown'],
    ['a.tg', 'PK\x03\x04rest', 'tuxguitar'],
    ['A.TG', '', 'tuxguitar'],
    ['a.ptb', 'ptab', 'power-tab'],
    ['noextension', 'PK\x03\x04', 'guitar-pro'],
  ])('%s %j is %s', (name, text, want) => {
    expect(tabFormat(name, bytes(text))).toBe(want);
  });
});
