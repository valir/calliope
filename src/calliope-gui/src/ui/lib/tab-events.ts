/**
 * The notes of a tab as it is played, with repeats and endings, for `calliope-tabsync` (`TabEvents` in its
 * `events.rs`). alphaTab's MIDI generator plays the tab; no synthesizer is needed.
 *
 * Only types are imported: alphaTab stays loaded on demand, and `node` can run this file as it is
 * (scripts/tab-events.mjs).
 */
import type * as AlphaTab from '@coderline/alphatab/core';

/** Every tick is in alphaTab's resolution, 960 per quarter. */
export interface TabEvents {
  /** Start tick, end tick, index of the drawn bar; in played order, without gaps. */
  bars: [number, number, number][];
  /** Tick, BPM. */
  tempo: [number, number][];
  lanes: { index: number; program: number; drums: boolean }[];
  /** Tick, length in ticks, MIDI key, lane (the `index` of one of `lanes`). */
  notes: [number, number, number, number][];
}

// The limits of `events.rs`: what would be refused there must not run for ever here.
const MAX_BARS = 5_000;
const MAX_NOTES = 100_000;
const MAX_TEMPO_CHANGES = 10_000;
const MIN_BPM = 10;
const MAX_BPM = 1000;
/** 30 minutes at the highest tempo: nothing longer can pass. */
const MAX_TICK = 30 * MAX_BPM * 960;
/** A time signature such as 1000000/4 would click without end. */
const MAX_CLICKS = 1_000_000;

/** No drum sound of MIDI: the matching counts it with the cymbals and everything else. */
const UNKNOWN_DRUM = 0;

const TOO_LONG = 'The tab is longer than 30 minutes.';

/** Throws an `Error` whose message is for the user when the tab is beyond the limits. */
export function tabEvents(core: typeof AlphaTab, score: AlphaTab.model.Score): TabEvents {
  const tempo: TabEvents['tempo'] = [];
  const notes: TabEvents['notes'] = [];
  let clicks = 0;
  const drums = new Set(score.tracks.filter((t) => t.staves.some((s) => s.isPercussion)).map((t) => t.index));

  // The generator adds a bar to its lookup before it sends anything of that bar.
  const checkBars = (): void => {
    if (generator.tickLookup.masterBars.length > MAX_BARS) {
      throw new Error(`The tab has more than ${MAX_BARS} played bars.`);
    }
  };
  const ignore = (): void => {};
  const handler: AlphaTab.midi.IMidiFileHandler = {
    addNote(track, start, length, key) {
      checkBars();
      // Ornaments split a note into thirds, so ticks can be fractions.
      const tick = Math.round(start);
      const end = Math.round(start + length);
      let pitch = Math.round(key);
      if (!Number.isFinite(tick) || !Number.isFinite(end)) return;
      if (!(pitch >= 0 && pitch <= 127)) {
        // A key that MIDI does not have (a high harmonic) cannot be compared. A drum sound the file does not
        // name still tells when something is hit.
        if (!drums.has(track)) return;
        pitch = UNKNOWN_DRUM;
      }
      if (notes.length >= MAX_NOTES) throw new Error(`The tab has more than ${MAX_NOTES} notes.`);
      notes.push([tick, end - tick, pitch, track]);
    },
    addTempo(tick, bpm) {
      checkBars();
      // Also false for NaN, which JSON would turn into `null`.
      if (!(bpm >= MIN_BPM && bpm <= MAX_BPM)) {
        throw new Error(`The tab has a tempo outside ${MIN_BPM} to ${MAX_BPM} BPM.`);
      }
      if (tempo.length >= MAX_TEMPO_CHANGES) {
        throw new Error(`The tab has more than ${MAX_TEMPO_CHANGES} tempo changes.`);
      }
      tempo.push([Math.round(tick), bpm]);
    },
    addTimeSignature: checkBars,
    addMetronome(tick) {
      checkBars();
      if (tick > MAX_TICK || ++clicks > MAX_CLICKS) throw new Error(TOO_LONG);
    },
    addRest: ignore,
    addControlChange: ignore,
    addProgramChange: ignore,
    addNoteBend: ignore,
    addBend: ignore,
    finishTrack: ignore,
    // Grace notes before the first bar: their ticks are below 0 and are moved up to it below.
    addTickShift: ignore,
  };
  const generator = new core.midi.MidiFileGenerator(score, new core.Settings(), handler);
  generator.generate();
  checkBars();

  const bars = generator.tickLookup.masterBars.map((bar): [number, number, number] => [
    bar.start,
    bar.end,
    bar.masterBar.index,
  ]);
  const first = bars[0]?.[0] ?? 0;
  const last = bars[bars.length - 1]?.[1] ?? 0;
  if (last > MAX_TICK) throw new Error(TOO_LONG);

  const lanes = score.tracks.map((track) => ({
    index: track.index,
    // Old files can name an instrument that MIDI does not have.
    program: Math.max(0, Math.min(127, Math.trunc(track.playbackInfo.program) || 0)),
    drums: drums.has(track.index),
  }));

  return {
    bars,
    tempo,
    lanes,
    // Within the bars: a note ahead of the first one starts with it, one ringing past the last ends there.
    notes: notes.flatMap(([tick, length, key, lane]): TabEvents['notes'] => {
      const from = Math.max(first, tick);
      if (from >= last) return [];
      return [[from, Math.max(0, Math.min(last, tick + length) - from), key, lane]];
    }),
  };
}
