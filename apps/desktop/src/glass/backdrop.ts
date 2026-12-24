import { invoke } from '@tauri-apps/api/core';
import type { BackdropFrame } from './renderer';

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type Backdrop =
  | { kind: 'unavailable' | 'hidden' | 'unchanged' }
  | { kind: 'pixels'; frame: BackdropFrame };

/** Gives the pixels behind `rect`. `force` asks for them even if nothing changed. */
export type BackdropSource = (rect: Rect, force: boolean) => Promise<Backdrop>;

/** The desktop behind the pill, copied by the app. The page keeps only the latest copy. */
export const desktopBackdrop: BackdropSource = async (rect, force) => {
  const answer = new Uint8Array(await invoke<ArrayBuffer>('grab_backdrop', { ...rect, force }));
  switch (answer[0]) {
    case 1:
      return { kind: 'hidden' };
    case 2:
      return { kind: 'unchanged' };
    case 3: {
      const width = answer[4] | (answer[5] << 8);
      const height = answer[6] | (answer[7] << 8);
      const pixels = answer.subarray(8);
      if (pixels.length !== width * height * 4) return { kind: 'unavailable' };
      return { kind: 'pixels', frame: { width, height, pixels, rect } };
    }
    default:
      return { kind: 'unavailable' };
  }
};

/** Average brightness of the middle of a frame as the eye sees it, 0 to 1. */
export function brightness(frame: BackdropFrame): number {
  let sum = 0;
  let count = 0;
  const { width, height, pixels } = frame;
  const step = Math.max(1, Math.floor(Math.min(width, height) / 16));
  for (let y = Math.floor(height * 0.2); y < height * 0.8; y += step) {
    for (let x = Math.floor(width * 0.1); x < width * 0.9; x += step) {
      const i = (y * width + x) * 4;
      sum += pixels[i] * 0.299 + pixels[i + 1] * 0.587 + pixels[i + 2] * 0.114;
      count += 1;
    }
  }
  return count ? sum / count / 255 : 0;
}

/** Milliseconds until the next copy: often while something happens, rarely on a still desktop. */
export function nextDelay(input: {
  kind: Backdrop['kind'];
  idle: boolean;
  unchangedInARow: number;
  onBattery: boolean;
  tookMs: number;
}): number {
  const { kind, idle, unchangedInARow, onBattery, tookMs } = input;
  if (kind === 'unavailable') return 3000;
  if (kind === 'hidden') return 500;
  let delay = idle ? (unchangedInARow > 8 ? 700 : 220) : unchangedInARow > 20 ? 120 : 45;
  if (onBattery) delay *= 2.5;
  // A slow computer gets at most a quarter of its time taken.
  return Math.max(delay, tookMs * 3);
}
