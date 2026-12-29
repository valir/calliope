export type TabFormat = 'guitar-pro' | 'musicxml' | 'tuxguitar' | 'power-tab' | 'unknown';

const startsWith = (bytes: Uint8Array, prefix: string): boolean =>
  prefix.length <= bytes.length &&
  [...prefix].every((char, i) => bytes[i] === char.charCodeAt(0));

/** The format of a tablature file: by its extension for the two formats that cannot be drawn, else by its first bytes. */
export function tabFormat(name: string, bytes: Uint8Array): TabFormat {
  const ext = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1).toLowerCase() : '';
  if (ext === 'tg') return 'tuxguitar';
  if (ext === 'ptb') return 'power-tab';
  if (startsWith(bytes, 'PK\x03\x04')) return ext === 'mxl' ? 'musicxml' : 'guitar-pro';
  if (startsWith(bytes, 'BCFZ') || startsWith(bytes, 'BCFS')) return 'guitar-pro';
  if (startsWith(bytes.slice(1), 'FICHIER GUITAR PRO')) return 'guitar-pro';
  // The decoder drops a byte order mark.
  const encoding = startsWith(bytes, '\xFF\xFE') ? 'utf-16le' : startsWith(bytes, '\xFE\xFF') ? 'utf-16be' : 'utf-8';
  const text = new TextDecoder(encoding).decode(bytes.subarray(0, 16));
  return text.startsWith('<') ? 'musicxml' : 'unknown';
}
