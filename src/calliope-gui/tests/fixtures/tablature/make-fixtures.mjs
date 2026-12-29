// Writes the tablature fixtures. All music here is our own. Run from src/calliope-gui: node tests/fixtures/tablature/make-fixtures.mjs
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import * as alphaTab from '@coderline/alphatab/core';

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
