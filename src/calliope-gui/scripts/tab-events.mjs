// Writes the events of a tab file (see src/ui/lib/tab-events.ts) to standard output, as JSON.
// Run from src/calliope-gui: node scripts/tab-events.mjs <tab file>
import { readFileSync } from 'node:fs';
import * as alphaTab from '@coderline/alphatab/core';
import { tabEvents } from '../src/ui/lib/tab-events.ts';

const file = process.argv[2];
if (!file) {
  process.stderr.write('usage: node scripts/tab-events.mjs <tab file>\n');
  process.exit(2);
}
// alphaTab logs through the console: nothing but the JSON may reach standard output.
alphaTab.Logger.logLevel = alphaTab.LogLevel.Warning;
const settings = new alphaTab.Settings();
settings.importer.maxDecodingBufferSize = 32 * 1024 * 1024; // as in tab-sheet.ts
const score = alphaTab.importer.ScoreLoader.loadScoreFromBytes(new Uint8Array(readFileSync(file)), settings);
process.stdout.write(`${JSON.stringify(tabEvents(alphaTab, score))}\n`);
