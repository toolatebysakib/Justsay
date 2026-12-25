import { useEffect, useMemo, useRef, useState } from 'react';
import { createIdleHud } from '../lib/mockPreview';
import type { AudioLevelsPayload, HudState, HudStatus, PillSize } from '../lib/types';
import type { BackdropSource } from './backdrop';
import { GlassPill, type PillMotion } from './GlassPill';
import { SCENES } from './scenes';
import './lab.css';

const STATES: Array<{ id: string; label: string; status: HudStatus; message?: string; micSilent?: boolean }> = [
  { id: 'idle', label: 'Idle', status: 'idle' },
  { id: 'listening', label: 'Listening', status: 'listening' },
  { id: 'thinking', label: 'Thinking', status: 'processing' },
  { id: 'done', label: 'Done', status: 'inserted' },
  { id: 'copied', label: 'Copied', status: 'copied_fallback', message: 'Copied, press Ctrl+V' },
  { id: 'error', label: 'Error', status: 'error', message: 'No connection, audio saved' },
  { id: 'key', label: 'Key error', status: 'error', message: 'Key limit until 14:00, audio saved' },
  { id: 'silent', label: 'No sound', status: 'listening', micSilent: true },
  { id: 'other-mic', label: 'Other mic', status: 'listening', message: 'MIC_REPLACED' },
  { id: 'translate', label: 'Translate', status: 'listening', message: 'TRANSLATE' },
  { id: 'translating', label: 'Translating', status: 'processing', message: 'TRANSLATE' },
];

/** The pill in one scene, using the same path as the app: pixels behind it, then the glass. */
function Stage(props: {
  scene: (typeof SCENES)[number];
  hud: HudState;
  levels: AudioLevelsPayload;
  size: PillSize;
  motion: PillMotion;
  drawn: boolean;
}) {
  const { scene, hud, levels, size, motion, drawn } = props;
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    const ctx = canvas?.getContext('2d', { willReadFrequently: true });
    if (!canvas || !ctx) return;
    let frame = 0;
    const paint = (stamp: number) => {
      const dpr = window.devicePixelRatio || 1;
      const { width, height } = canvas.getBoundingClientRect();
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      scene.paint(ctx, width, height, stamp / 1000);
      if (scene.moving) frame = window.requestAnimationFrame(paint);
    };
    paint(0);
    void document.fonts?.ready.then(() => paint(performance.now()));
    return () => window.cancelAnimationFrame(frame);
  }, [scene]);

  const source = useMemo<BackdropSource | null>(
    () =>
      drawn
        ? null
        : async (rect) => {
            const canvas = canvasRef.current;
            const ctx = canvas?.getContext('2d', { willReadFrequently: true });
            if (!canvas || !ctx) return { kind: 'unavailable' };
            const dpr = canvas.width / canvas.getBoundingClientRect().width;
            // The overlay sits 26 px below the top of the scene and in its middle.
            const x = Math.round((rect.x + (canvas.width / dpr - 280) / 2) * dpr);
            const y = Math.round((rect.y + 26) * dpr);
            const image = ctx.getImageData(x, y, Math.round(rect.width * dpr), Math.round(rect.height * dpr));
            const pixels = new Uint8Array(image.data.buffer);
            return { kind: 'pixels', frame: { width: image.width, height: image.height, pixels, rect } };
          },
    [drawn]
  );

  return (
    <figure className="lab-scene">
      <canvas ref={canvasRef} />
      <div className="lab-window">
        <GlassPill
          key={drawn ? 'drawn' : 'live'}
          hud={hud}
          levels={levels}
          size={size}
          style="liquid_minimal"
          motion={motion}
          source={source}
          onClick={() => {}}
        />
      </div>
      <figcaption>{scene.name}</figcaption>
    </figure>
  );
}

export function GlassLab() {
  const query = new URLSearchParams(window.location.search);
  const [state, setState] = useState(query.get('state') ?? 'listening');
  const [size, setSize] = useState<PillSize>((query.get('size') as PillSize) ?? 'compact');
  const [motion, setMotion] = useState<PillMotion>((query.get('motion') as PillMotion) ?? 'always');
  const [drawn, setDrawn] = useState(query.has('drawn'));
  const [levels, setLevels] = useState<AudioLevelsPayload>({ rms: 0, bars: [] });
  const chosen = STATES.find((s) => s.id === state) ?? STATES[0];
  const speaking = chosen.status === 'listening';

  useEffect(() => {
    if (!speaking) return;
    const timer = window.setInterval(() => {
      const t = performance.now() / 1000;
      const loud = 0.12 + 0.22 * Math.max(0, Math.sin(t * 5.2) * Math.sin(t * 1.7 + 1));
      const bars = Array.from({ length: 24 }, (_, i) =>
        Math.min(1, loud * 2.4 * (1.1 - i / 34) * (0.7 + 0.3 * Math.sin(t * 9 + i * 1.7)))
      );
      setLevels({ rms: loud, bars });
    }, 30);
    return () => window.clearInterval(timer);
  }, [speaking]);

  const hud: HudState = { ...createIdleHud('VERBATIM'), status: chosen.status, message: chosen.message ?? null, micSilent: chosen.micSilent };
  const choice = (label: string, on: boolean, pick: () => void) => (
    <button key={label} type="button" aria-pressed={on} onClick={pick}>
      {label}
    </button>
  );
  return (
    <main className="lab">
      <h1>Pill preview</h1>
      <div className="lab-controls">
        <div role="group" aria-label="State">
          {STATES.map((s) => choice(s.label, s.id === state, () => setState(s.id)))}
        </div>
        <div role="group" aria-label="Size">
          {(['micro', 'compact', 'standard'] as const).map((s) => choice(s, s === size, () => setSize(s)))}
        </div>
        <div role="group" aria-label="Glass">
          {choice('Bends the desktop', !drawn, () => setDrawn(false))}
          {choice('Drawn only', drawn, () => setDrawn(true))}
        </div>
        <div role="group" aria-label="Motion">
          {(['auto', 'always', 'calm'] as const).map((m) => choice(m, m === motion, () => setMotion(m)))}
        </div>
      </div>
      <div className="lab-grid">
        {SCENES.map((scene) => (
          <Stage key={scene.name} {...{ scene, hud, levels, size, motion, drawn }} />
        ))}
      </div>
    </main>
  );
}
