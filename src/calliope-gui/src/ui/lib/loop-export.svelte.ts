// "To Tascam": the Player's loop export. The job itself is the shared one of the Export view (`ex.snap`).
import { percent, resultText } from './export-format';
import { ex, isRunning, launch } from './export-state.svelte';
import { chooseTascamFolder, frontendLog, prepareLoopExport, type ExportPlan, type ExportSnapshot } from './ipc';
import { loopSettled, pl } from './player-state.svelte';

export const tx = $state({
  /** A refusal, a start error or the picked folder, as the full line to show. */
  message: '',
  error: false,
  /** The plan waiting for the overwrite question. */
  confirm: null as ExportPlan | null,
  /** The id of the finished job whose result was cleared. */
  hidden: null as string | null,
});

const FAILED = 'Export failed';

export function resetLoopExport(): void {
  tx.message = '';
  tx.error = false;
  tx.confirm = null;
  tx.hidden = null;
}

/** Drops the shown message and result; a running export is not touched. */
export function clearLoopExport(): void {
  tx.message = '';
  tx.error = false;
  if (ex.snap?.target === 'tascam-loop' && !isRunning()) tx.hidden = ex.snap.job;
}

function show(message: string, error: boolean): void {
  tx.message = message;
  tx.error = error;
}

async function startLoop(plan: ExportPlan): Promise<void> {
  const id = pl.trackId;
  const error = await launch(plan);
  if (error === null) return;
  // Told on the track it belongs to only; the log keeps it either way.
  if (pl.trackId === id) show(`${FAILED}: ${error}`, true);
  void frontendLog(`export failed message=${error}`);
}

/**
 * Exports the current loop of the Player's track; asks first when the file exists. `edit` is the
 * bar box edit that the same click ended: when it is refused, nothing is exported.
 */
export async function exportLoop(edit: Promise<boolean> | null = null): Promise<void> {
  const id = pl.trackId;
  if (pl.status !== 'active' || !id || isRunning() || ex.preparing || tx.confirm) return;
  // Also locks the Export view's buttons: there is one export slot.
  ex.preparing = true;
  clearLoopExport();
  try {
    // Leaving a bar box by clicking the button commits it: the export must see that loop.
    await loopSettled();
    // The reason is in the loop status.
    if (edit && !(await edit)) return;
    if (pl.trackId !== id) return;
    let plan: ExportPlan | null;
    try {
      plan = await prepareLoopExport(id);
    } catch (e) {
      // An answer that arrives on another track is dropped.
      if (pl.trackId === id) show(`${FAILED}: ${e}`, true);
      void frontendLog('export prepare target=tascam-loop result=refused exists=false');
      return;
    }
    if (!plan) {
      void frontendLog('export prepare target=tascam-loop result=cancelled exists=false');
      return;
    }
    void frontendLog(`export prepare target=tascam-loop result=plan exists=${plan.exists}`);
    if (pl.trackId !== id) return;
    if (plan.exists) tx.confirm = plan;
    else await startLoop(plan);
  } finally {
    ex.preparing = false;
  }
}

export async function answerLoopConfirm(yes: boolean): Promise<void> {
  const plan = tx.confirm;
  tx.confirm = null;
  if (!plan) return;
  void frontendLog(`export confirm answer=${yes ? 'yes' : 'no'} path=${plan.path}`);
  if (!yes) return;
  ex.preparing = true;
  try {
    await startLoop(plan);
  } finally {
    ex.preparing = false;
  }
}

/** Picks another Tascam drive; exports nothing. */
export async function changeTascamFolder(): Promise<void> {
  if (isRunning() || ex.preparing || tx.confirm) return;
  ex.preparing = true;
  clearLoopExport();
  let result = 'cancelled';
  try {
    const dir = await chooseTascamFolder();
    if (dir !== null) {
      show(`Tascam folder: ${dir}`, false);
      result = 'picked';
    }
  } catch (e) {
    show(`Folder not changed: ${e}`, true);
    result = 'refused';
  } finally {
    void frontendLog(`export change kind=tascam result=${result}`);
    ex.preparing = false;
  }
}

/** The loop job to tell about: none for another kind's job or a cleared result. */
function job(): ExportSnapshot | null {
  const s = ex.snap;
  return s && s.target === 'tascam-loop' && s.job !== tx.hidden ? s : null;
}

/** The full line for the Player's message box. */
export function loopExportLine(): { text: string; error: boolean } | null {
  if (tx.message !== '') return { text: tx.message, error: tx.error };
  const s = job();
  const text = resultText(s);
  return text === '' ? null : { text, error: s?.phase === 'failed' };
}

/** The status beside the button; '' when there is nothing to tell. */
export function loopExportShort(): string {
  // A whole track (from the Export view): only its progress is told here, over any older message.
  const running = ex.snap;
  if (running?.target === 'tascam' && isRunning()) return `Exporting track... ${percent(running.progress)} %`;
  if (tx.message !== '') return tx.message.startsWith(FAILED) ? FAILED : '';
  const s = job();
  switch (s?.phase) {
    case 'writing':
    case 'finishing':
      return `Exporting... ${percent(s.progress)} %`;
    case 'done':
      return 'Export done';
    case 'failed':
      return FAILED;
    case 'cancelled':
      return 'Export cancelled';
    default:
      return '';
  }
}
