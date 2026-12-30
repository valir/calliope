// Writes the tablature fixtures. All music here is our own. Run from src/calliope-gui: node tests/fixtures/tablature/make-fixtures.mjs
import { writeFileSync } from 'node:fs';
import { crc32, deflateRawSync, inflateRawSync } from 'node:zlib';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as alphaTab from '@coderline/alphatab/core';
import { tabEvents } from '../../../src/ui/lib/tab-events.ts';

const here = dirname(fileURLToPath(import.meta.url));
const riff = ['3.6.8 5.6 3.5 5.5 3.4 5.4 3.5 5.5', '7.4.4 5.4 7.5 5.5', '0.6.2 3.6.4 5.6', '5.3.8 7.3 5.2 8.2 5.1 8.1 5.2 7.3'];
const bars = (n) => Array.from({ length: n }, (_, i) => riff[i % riff.length]).join(' | ');
const guitar = (name, n) => `\\track "${name}" \\instrument 29 \\tuning E4 B3 G3 D3 A2 E2 ${bars(n)}`;
const vocals = (n) => `\\track "Voice" \\instrument 52 \\tuning E4 B3 G3 D3 A2 E2 ${Array(n).fill('1.1.2 3.1.2').join(' | ')}`;
const bass = (n) => `\\track "Bass" \\instrument 33 \\tuning G2 D2 A1 E1 ${Array(n).fill('3.4.4 3.4 5.3 5.3').join(' | ')}`;
const drums = (n) => `\\track "Drums" \\instrument percussion ${Array(n).fill('r.1').join(' | ')}`;

const write = (name, ...tracks) => {
  const score = alphaTab.importer.ScoreLoader.loadAlphaTex(`\\title "${name}" \\artist "Calliope tests" \\tempo 120 . ${tracks.join(' ')}`);
  const data = new alphaTab.exporter.Gp7Exporter().export(score, new alphaTab.Settings());
  writeFileSync(join(here, `${name}.gp`), data);
  return data;
};
const band = write('band', vocals(40), guitar('Guitar one', 40), guitar('Guitar two', 40), bass(40), drums(40));
write('solo', guitar('Solo', 24));
write('drums', drums(8));
writeFileSync(join(here, 'damaged.gp'), band.slice(0, band.length >> 1));
writeFileSync(join(here, 'song.tg'), 'not a real TuxGuitar file');

// --- One small song in the other formats the Library accepts (acceptance_tablature.test.ts).
// Two lanes, 5 bars: a repeat over bars 1 and 2, 3/4 from bar 3, a lane name with diacritics.
// The .gp3/.gp4/.gp5 and .gpx writers below follow alphaTab's readers, so they show that Calliope
// takes these formats to the screen, not that every file written by Guitar Pro is read.

const GUITAR = 'Chitară';
const TUNINGS = [[64, 59, 55, 50, 45, 40], [43, 38, 33, 28]];
/** [string counted from the highest, fret] of the quarter notes of each bar. */
export const SONG = [
  [[[0, 1], [0, 2], [0, 3], [0, 4]], [[0, 5], [0, 6], [0, 7], [0, 8]], [[1, 9], [1, 10], [1, 11]], [[1, 12], [1, 13], [1, 14]], [[2, 15], [2, 16], [2, 17]]],
  [[[0, 3], [0, 3], [0, 3], [0, 3]], [[0, 5], [0, 5], [0, 5], [0, 5]], [[1, 7], [1, 7], [1, 7]], [[1, 8], [1, 8], [1, 8]], [[2, 2], [2, 2], [2, 2]]],
];

const latin = (s) => Buffer.from(s.replace('ă', 'ã'), 'latin1'); // Windows-1252 has no "ă"
const u8 = (...v) => Buffer.from(v.map((x) => x & 0xff));
const i32 = (v) => { const b = Buffer.alloc(4); b.writeInt32LE(v); return b; };
const i16 = (v) => { const b = Buffer.alloc(2); b.writeInt16LE(v); return b; };
const intString = (s) => Buffer.concat([i32(s.length + 1), u8(s.length), latin(s)]);
const byteString = (s, size) => { const b = Buffer.alloc(size); latin(s).copy(b); return Buffer.concat([u8(s.length), b]); };

function gp345(version) {
  const v = Math.round(version * 100);
  const out = [byteString(`FICHIER GUITAR PRO v${version.toFixed(2)}`, 30)];
  const push = (...b) => out.push(...b);
  for (let i = 0; i < (v >= 500 ? 9 : 8); i++) push(intString(i === 0 ? 'formats' : ''));
  push(i32(0)); // notice lines
  if (v < 500) push(u8(0)); // triplet feel
  if (v >= 400) { push(i32(0)); for (let i = 0; i < 5; i++) push(i32(1), i32(0)); }
  if (v >= 510) push(Buffer.alloc(19));
  if (v >= 500) {
    push(Buffer.alloc(28), i16(0));
    for (let i = 0; i < 10; i++) push(intString(''));
    push(intString('')); // tempo name
  }
  push(i32(120));
  if (v >= 510) push(u8(0));
  push(i32(0));
  if (v >= 400) push(u8(0));
  for (let c = 0; c < 64; c++) push(i32(c === 1 ? 33 : 29), Buffer.alloc(8, 8));
  if (v >= 500) { for (let i = 0; i < 19; i++) push(i16(-1)); push(i32(0)); }
  push(i32(5), i32(2));
  for (let bar = 0; bar < 5; bar++) {
    let flags = 0;
    if (bar === 0) flags |= 1 | 2 | 4;
    if (bar === 1) flags |= 8;
    if (bar === 2) flags |= 1;
    push(u8(flags));
    if (flags & 1) push(u8(bar === 0 ? 4 : 3));
    if (flags & 2) push(u8(4));
    if (flags & 8) push(u8(v >= 500 ? 2 : 1));
    if (v >= 500) { if (flags & 3) push(Buffer.alloc(4)); push(u8(0), u8(0), u8(0)); }
  }
  [GUITAR, 'Bass'].forEach((name, t) => {
    const tuning = TUNINGS[t];
    push(u8(0), byteString(name, 40), i32(tuning.length));
    for (let i = 0; i < 7; i++) push(i32(tuning[i] ?? 0));
    push(i32(1), i32(t + 1), i32(t + 1), i32(24), i32(0), u8(0, 0, 0, 0));
    if (v >= 500) {
      push(u8(3, 0, 0, 0, 0), i32(0), i32(0), i32(0), Buffer.alloc(10), u8(0, 0), Buffer.alloc(16));
      if (v >= 510) push(Buffer.alloc(4), intString(''), intString(''));
    }
  });
  for (let bar = 0; bar < 5; bar++) {
    for (let t = 0; t < 2; t++) {
      if (v >= 500) push(u8(0));
      push(i32(SONG[t][bar].length));
      for (const [string, fret] of SONG[t][bar]) {
        push(u8(0), u8(0), u8(1 << (6 - string)), u8(0x20), u8(1), u8(fret));
        if (v >= 500) push(u8(0), i16(0));
      }
      if (v >= 500) push(i32(0)); // second voice
    }
  }
  return Buffer.concat(out);
}

// Zip, for reading the .gp written by alphaTab and for writing .mxl.
function unzip(data, wanted) {
  const zip = Buffer.from(data);
  for (let at = zip.indexOf('PK\x01\x02'); at >= 0; at = zip.indexOf('PK\x01\x02', at + 4)) {
    const name = zip.toString('utf8', at + 46, at + 46 + zip.readUInt16LE(at + 28));
    if (name !== wanted) continue;
    const local = zip.readUInt32LE(at + 42);
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const body = zip.subarray(start, start + zip.readUInt32LE(at + 20));
    return zip.readUInt16LE(at + 10) === 8 ? inflateRawSync(body) : body;
  }
  throw new Error(`${wanted} not in the zip`);
}

function zipOf(entries) {
  const files = [];
  const directory = [];
  let offset = 0;
  for (const [name, text] of entries) {
    const data = Buffer.from(text);
    const packed = deflateRawSync(data);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(20, 4);
    head.writeUInt16LE(8, 8);
    head.writeUInt32LE(crc32(data), 14);
    head.writeUInt32LE(packed.length, 18);
    head.writeUInt32LE(data.length, 22);
    head.writeUInt16LE(name.length, 26);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 6);
    head.copy(central, 8, 6, 30);
    central.writeUInt32LE(offset, 42);
    files.push(head, Buffer.from(name), packed);
    directory.push(central, Buffer.from(name));
    offset += 30 + name.length + packed.length;
  }
  const size = directory.reduce((n, b) => n + b.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(size, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...files, ...directory, end]);
}

/** Guitar Pro 6: a file system of 4096-byte sectors holding score.gpif, packed with literal runs only. */
function gpx(gpif) {
  const SECTOR = 4096;
  const count = Math.ceil(gpif.length / SECTOR);
  const fs = Buffer.alloc(SECTOR * (2 + count));
  fs.writeInt32LE(2, SECTOR);
  fs.write('score.gpif', SECTOR + 4);
  fs.writeInt32LE(gpif.length, SECTOR + 140);
  for (let i = 0; i < count; i++) fs.writeInt32LE(2 + i, SECTOR + 148 + 4 * i);
  gpif.copy(fs, SECTOR * 2);
  const plain = Buffer.concat([Buffer.from('BCFS'), fs]);
  const bits = [];
  for (let at = 0; at < plain.length; at += 3) {
    const run = plain.subarray(at, at + 3);
    bits.push(0, run.length & 1, run.length >> 1);
    for (const byte of run) for (let b = 7; b >= 0; b--) bits.push((byte >> b) & 1);
  }
  const packed = Buffer.alloc(Math.ceil(bits.length / 8));
  bits.forEach((bit, i) => (packed[i >> 3] |= bit << (7 - (i & 7))));
  return Buffer.concat([Buffer.from('BCFZ'), i32(plain.length), packed]);
}

function musicXml() {
  const STEPS = ['C', 'C', 'D', 'D', 'E', 'F', 'F', 'G', 'G', 'A', 'A', 'B'];
  const ALTER = [0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0];
  const pitch = (tag, midi) => `<${tag}step>${STEPS[midi % 12]}</${tag}step>${ALTER[midi % 12] ? `<${tag}alter>1</${tag}alter>` : ''}<${tag}octave>${Math.floor(midi / 12) - 1}</${tag}octave>`;
  const part = (t) => {
    const tuning = TUNINGS[t];
    const staff = `<staff-details><staff-lines>${tuning.length}</staff-lines>${[...tuning].reverse().map((m, i) => `<staff-tuning line="${i + 1}">${pitch('tuning-', m)}</staff-tuning>`).join('')}</staff-details>`;
    return `<part id="P${t + 1}">` + SONG[t].map((notes, bar) => {
      const time = bar === 0 || bar === 2 ? `<time><beats>${notes.length}</beats><beat-type>4</beat-type></time>` : '';
      const attributes = bar === 0 ? `<attributes><divisions>1</divisions>${time}<clef><sign>TAB</sign><line>5</line></clef>${staff}</attributes>` : time ? `<attributes>${time}</attributes>` : '';
      const left = bar === 0 ? '<barline location="left"><repeat direction="forward"/></barline>' : '';
      const right = bar === 1 ? '<barline location="right"><repeat direction="backward"/></barline>' : '';
      const body = notes.map(([string, fret]) => `<note><pitch>${pitch('', tuning[string] + fret)}</pitch><duration>1</duration><type>quarter</type><notations><technical><string>${string + 1}</string><fret>${fret}</fret></technical></notations></note>`).join('');
      return `<measure number="${bar + 1}">${attributes}${left}${body}${right}</measure>`;
    }).join('') + '</part>';
  };
  return `<?xml version="1.0" encoding="UTF-8"?>\n<score-partwise version="4.0"><part-list><score-part id="P1"><part-name>${GUITAR}</part-name><midi-instrument id="P1-I1"><midi-program>30</midi-program></midi-instrument></score-part><score-part id="P2"><part-name>Bass</part-name><midi-instrument id="P2-I1"><midi-program>34</midi-program></midi-instrument></score-part></part-list>${part(0)}${part(1)}</score-partwise>\n`;
}

const put = (name, data) => writeFileSync(join(here, name), data);
put('formats.gp3', gp345(3));
put('formats.gp4', gp345(4.06));
put('formats.gp5', gp345(5));
put('formats-510.gp5', gp345(5.1));

const beat = ([string, fret]) => `${fret}.${string + 1}`;
const lane = (name, program, tuning, t) =>
  `\\track "${name}" \\instrument ${program} \\tuning ${tuning} \\ts (4 4) \\ro ${SONG[t][0].map(beat).join(' ')} | \\rc 2 ${SONG[t][1].map(beat).join(' ')} | \\ts (3 4) ${SONG[t].slice(2).map((b) => b.map(beat).join(' ')).join(' | ')}`;
const song = alphaTab.importer.ScoreLoader.loadAlphaTex(`\\title "formats" \\tempo 120 . ${lane(GUITAR, 29, 'E4 B3 G3 D3 A2 E2', 0)} ${lane('Bass', 33, 'G2 D2 A1 E1', 1)}`);
put('formats.gpx', gpx(unzip(new alphaTab.exporter.Gp7Exporter().export(song, new alphaTab.Settings()), 'Content/score.gpif')));

put('formats.musicxml', musicXml());
put('formats.xml', Buffer.concat([u8(0xff, 0xfe), Buffer.from(musicXml().replace('UTF-8', 'UTF-16'), 'utf16le')]));
put('formats.mxl', zipOf([
  ['META-INF/container.xml', '<?xml version="1.0" encoding="UTF-8"?><container><rootfiles><rootfile full-path="score.musicxml"/></rootfiles></container>'],
  ['score.musicxml', musicXml()],
]));

// --- Tablature sync: `sync.gp` and its events `sync-events.json`, which the Rust tests play as audio.
// 24 written bars, 32 played: bars 5 to 14 repeat, with a first ending (bar 13) and a second (bar 14).
// Every bar has its own chord and rhythm, so no stretch of it can be taken for another one.

{
  const BARS = 24;
  // A fixed generator: the same music at every run.
  let state = 7;
  const pick = (list) => list[(state = (state * 48271) % 2147483647) % list.length];

  /** Lengths in eighths that fill one 4/4 bar. */
  const rhythms = [[2, 2, 2, 2], [3, 3, 2], [2, 1, 1, 4], [1, 1, 2, 1, 1, 2], [4, 2, 1, 1], [1, 3, 1, 3], [6, 1, 1], [1, 1, 1, 1, 4]];
  const duration = { 1: '8', 2: '4', 3: '4{d}', 4: '2', 6: '2{d}' };
  const beatsOf = (note) => pick(rhythms).map((eighths) => `${note()}.${duration[eighths]}`).join(' ');
  // Roots as frets of the low E and the A string.
  const roots = Array.from({ length: BARS }, () => ({ fret: pick([0, 1, 2, 3, 5, 7, 8, 10]), string: pick([6, 5]) }));

  const marks = (bar) => [bar === 4 ? '\\ro' : '', bar === 12 ? '\\ae 1 \\rc 2' : '', bar === 13 ? '\\ae 2' : ''].join(' ');
  const staff = (bar) => Array.from({ length: BARS }, (_, i) => `${marks(i)} ${bar(roots[i], i)}`).join(' | ');
  const strings = 'E4 B3 G3 D3 A2 E2';

  const rhythmGuitar = staff(({ fret, string }) => beatsOf(() => `(${fret}.${string} ${fret + 2}.${string - 1} ${fret + 2}.${string - 2})`));
  const leadGuitar = staff(({ fret }) => beatsOf(() => `${fret + pick([0, 2, 3, 5, 7, 9, 10, 12])}.${pick([1, 2, 3])}`));
  const lowBass = staff(({ fret, string }) => beatsOf(() => `${pick([fret, fret, fret + 2])}.${string - 2}`));
  const kit = staff(() => beatsOf(() => pick(['(36)', '(38)', '(42)', '(36 42)', '(38 42)', '(36 49)', '(45)'])));

  const tex = [
    `\\title "sync" \\artist "Calliope tests" \\tempo 120 .`,
    `\\track "Rhythm" \\instrument 29 \\tuning (${strings}) ${rhythmGuitar}`,
    `\\track "Lead" \\instrument 27 \\tuning (${strings}) ${leadGuitar}`,
    `\\track "Bass" \\instrument 33 \\tuning (G2 D2 A1 E1) ${lowBass}`,
    `\\track "Drums" \\instrument percussion \\articulation defaults ${kit}`,
  ].join(' ');
  const data = new alphaTab.exporter.Gp7Exporter().export(alphaTab.importer.ScoreLoader.loadAlphaTex(tex), new alphaTab.Settings());
  put('sync.gp', data);
  const events = tabEvents(alphaTab, alphaTab.importer.ScoreLoader.loadScoreFromBytes(data, new alphaTab.Settings()));
  put('sync-events.json', `${JSON.stringify(events)}\n`);
}
