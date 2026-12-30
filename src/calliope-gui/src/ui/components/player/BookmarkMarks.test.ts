import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { createRawSnippet, mount, tick, unmount } from 'svelte';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import BookmarkMarks from './BookmarkMarks.svelte';
import WaveformView from './WaveformView.svelte';
import { deleteBookmark, jumpBookmark, setBookmark } from '$lib/bookmarks.svelte';
import { markSlots, sectionMarks, xOf } from '$lib/waveform-geometry';

vi.mock('$lib/bookmarks.svelte', () => ({ setBookmark: vi.fn(), deleteBookmark: vi.fn(), jumpBookmark: vi.fn() }));

let logs: string[];
beforeEach(() => {
  vi.clearAllMocks();
  logs = [];
  mockIPC((cmd, args) => {
    if (cmd === 'frontend_log') logs.push(String((args as { message: string }).message));
    return null;
  });
});
afterEach(() => {
  vi.useRealTimers();
  cleanup();
  clearMocks();
});

// 201 px for 20 s: 100 ms a pixel
const base = { durationMs: 20000, width: 201 };
const mk = (n: number, ms: number | null) => ({ n, ms });
const button = (n: number) => screen.getByRole('button', { name: `Bookmark ${n}` });
const leftOf = (n: number) => parseFloat(button(n).style.left);
const tipOf = (n: number) => {
  const points = button(n).querySelector('polygon')!.getAttribute('points')!.split(' ');
  return leftOf(n) + Number(points.find((p) => p.endsWith(',24'))!.split(',')[0]);
};
const at = (ms: number) => 1 + xOf(ms, 20000, 201);
const down = (n: number, x = 50) => fireEvent.pointerDown(button(n), { clientX: x, button: 0 });
const move = (n: number, x: number) => fireEvent.pointerMove(button(n), { clientX: x });
const up = (n: number) => fireEvent.pointerUp(button(n));

describe('BookmarkMarks', () => {
  it('puts the tips at the places and the tops beside each other', () => {
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000), mk(5, 5300), mk(7, 15000)] } });
    const lefts = markSlots([at(5000), at(5300), at(15000)], 24, 203);
    expect([3, 5, 7].map(leftOf)).toEqual(lefts);
    expect([3, 5, 7].map(tipOf)).toEqual([at(5000), at(5300), at(15000)]);
    expect(button(3).getAttribute('tabindex')).toBe('-1');
    expect(button(3).textContent!.trim()).toBe('3');
  });

  it('orders equal places 1 to 9, 0', () => {
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(0, 5000), mk(1, 5000), mk(9, 5000)] } });
    expect(leftOf(1)).toBeLessThan(leftOf(9));
    expect(leftOf(9)).toBeLessThan(leftOf(0));
    expect([0, 1, 9].map(tipOf)).toEqual([at(5000), at(5000), at(5000)]);
  });

  it('draws none without a place, a width or a duration', async () => {
    const { rerender } = render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, null)] } });
    expect(screen.queryByRole('button')).toBeNull();
    for (const props of [{ ...base, width: 0 }, { ...base, durationMs: 0 }]) {
      await rerender({ ...props, bookmarks: [mk(3, 1000)] });
      expect(screen.queryByRole('button')).toBeNull();
    }
  });

  it('a click jumps once, also after 3 px', async () => {
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    await down(3);
    await move(3, 53);
    await up(3);
    await fireEvent.click(button(3));
    expect(vi.mocked(jumpBookmark).mock.calls).toEqual([[3, 'mouse']]);
    expect(setBookmark).not.toHaveBeenCalled();
  });

  it('5 px are a drag: the drop sends the time by distance and does not jump', async () => {
    // Two on one place: the dragged one leans.
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000), mk(4, 5000)] } });
    await down(3);
    await move(3, 55);
    expect(screen.getByTestId('bookmark-readout').textContent!.trim()).toBe('Bookmark 3: 0:05.5');
    expect(leftOf(3)).toBe(at(5500) - 12);
    expect(tipOf(3)).toBe(at(5500));
    expect(leftOf(4)).toBe(at(5000) - 12);
    await up(3);
    await fireEvent.click(button(3));
    expect(vi.mocked(setBookmark).mock.calls).toEqual([[3, 5500, 'mouse']]);
    expect(jumpBookmark).not.toHaveBeenCalled();
    expect(screen.queryByTestId('bookmark-readout')).toBeNull();
  });

  it('a dropped one stays where it was dropped until Rust has answered', async () => {
    let answer = () => {};
    vi.mocked(setBookmark).mockReturnValueOnce(new Promise<void>((done) => (answer = done)));
    const { rerender } = render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    await down(3);
    await move(3, 55);
    await up(3);
    expect(tipOf(3)).toBe(at(5500));
    // Rust snaps to a beat: its place is shown from then on.
    await rerender({ ...base, bookmarks: [mk(3, 6000)] });
    answer();
    await waitFor(() => expect(tipOf(3)).toBe(at(6000)));
  });

  it('the drop stays within the track', async () => {
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    for (const x of [-500, 900]) {
      await down(3);
      await move(3, x);
      await up(3);
    }
    expect(vi.mocked(setBookmark).mock.calls.map((c) => c[1])).toEqual([0, 20000]);
  });

  it('Escape and a cancelled pointer end the drag without a call', async () => {
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    for (const end of [() => fireEvent.keyDown(window, { key: 'Escape' }), () => fireEvent.pointerCancel(button(3))]) {
      await down(3);
      await move(3, 60);
      await end();
      expect(screen.queryByTestId('bookmark-readout')).toBeNull();
      await up(3);
      await fireEvent.click(button(3));
    }
    expect(setBookmark).not.toHaveBeenCalled();
    expect(jumpBookmark).not.toHaveBeenCalled();
  });

  it('a bookmark deleted while dragged ends the drag', async () => {
    const { rerender } = render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    await down(3);
    await move(3, 60);
    await rerender({ ...base, bookmarks: [] });
    await rerender({ ...base, bookmarks: [mk(3, 5000)] });
    expect(screen.queryByTestId('bookmark-readout')).toBeNull();
    await up(3);
    expect(setBookmark).not.toHaveBeenCalled();
  });

  it('the right button offers Delete', async () => {
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    expect(await fireEvent.contextMenu(button(3))).toBe(false);
    await fireEvent.click(await screen.findByRole('button', { name: 'Delete bookmark 3' }));
    expect(vi.mocked(deleteBookmark).mock.calls).toEqual([[3, 'mouse']]);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('Escape closes the popover', async () => {
    render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    await fireEvent.contextMenu(button(3));
    await fireEvent.keyDown(await screen.findByRole('dialog'), { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(deleteBookmark).not.toHaveBeenCalled();
  });

  it('logs where the tops are, and once more when the last has gone', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const { rerender } = render(BookmarkMarks, { props: { ...base, bookmarks: [mk(3, 5000)] } });
    await vi.advanceTimersByTimeAsync(300);
    await rerender({ ...base, bookmarks: [] });
    await vi.advanceTimersByTimeAsync(300);
    expect(logs).toEqual(['player bookmarks marks=3:0 y=0', 'player bookmarks marks= y=0']);
  });

  it('on a section bar the triangle takes the pointer, below it the bar is dragged', async () => {
    vi.spyOn(HTMLCanvasElement.prototype, 'clientWidth', 'get').mockReturnValue(201);
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    const segments = [{ start_ms: 0, bpm: 120 }, { start_ms: 5000, bpm: 90 }];
    const overlay = createRawSnippet((width: () => number) => ({
      render: () => '<div></div>',
      setup: (target) => {
        const props = { bookmarks: [mk(3, 5000)], durationMs: 20000, get width() { return width(); } };
        const marks = mount(BookmarkMarks, { target, props });
        return () => void unmount(marks);
      },
    }));
    const moves: unknown[] = [];
    render(WaveformView, {
      props: {
        testid: 'wf', peaks: [], durationMs: 20000, positionMs: 0, segments, freeMove: true, selected: 0,
        onmove: (...a: unknown[]) => moves.push(a), overlay,
      },
    });
    await tick();
    const x = sectionMarks(segments, 20000, 201)[1].x!;
    await down(3, x);
    expect(screen.queryByTestId('wf-readout')).toBeNull();
    await up(3);
    const canvas = screen.getByTestId('wf');
    await fireEvent.pointerDown(canvas, { clientX: x, clientY: 30, button: 0 });
    await fireEvent.pointerMove(canvas, { clientX: x + 10 });
    expect(screen.queryByTestId('wf-readout')).not.toBeNull();
    await fireEvent.pointerUp(canvas);
    expect(moves).toHaveLength(1);
  });
});
