import { useEffect, useRef } from 'react';

interface VoiceBarsProps {
  bars: number[];
  rms: number;
  width: number;
  height: number;
}

const COUNT = 11;

/** Loudness of the voice as rounded bars that grow from the middle, in the current text color. */
export function VoiceBars({ bars, rms, width, height }: VoiceBarsProps) {
  const ref = useRef<HTMLCanvasElement | null>(null);
  const input = useRef({ bars, rms });
  input.current = { bars, rms };

  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext('2d');
    if (!canvas || !ctx) return;
    const level = new Array<number>(COUNT).fill(0);
    let frame = 0;
    const draw = () => {
      const dpr = Math.min(window.devicePixelRatio || 1, 3);
      const w = Math.round(width * dpr);
      const h = Math.round(height * dpr);
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, width, height);
      ctx.fillStyle = getComputedStyle(canvas).color;
      const { bars: raw, rms: loud } = input.current;
      const gap = width / COUNT;
      const thick = Math.min(3.4, gap * 0.46);
      for (let i = 0; i < COUNT; i += 1) {
        // Low, strong voice frequencies in the middle, higher ones towards both ends.
        const fromMiddle = Math.abs(i - (COUNT - 1) / 2) / ((COUNT - 1) / 2);
        const band = raw[Math.round(fromMiddle * (raw.length - 1) * 0.62)] ?? 0;
        const target = Math.min(1, (band * 0.95 + loud * 1.5) * (1.12 - fromMiddle * 0.5));
        level[i] += (target - level[i]) * (target > level[i] ? 0.42 : 0.16);
        const tall = Math.max(thick, level[i] * height);
        ctx.beginPath();
        ctx.roundRect(gap * (i + 0.5) - thick / 2, (height - tall) / 2, thick, tall, thick / 2);
        ctx.fill();
      }
      frame = window.requestAnimationFrame(draw);
    };
    frame = window.requestAnimationFrame(draw);
    return () => window.cancelAnimationFrame(frame);
  }, [width, height]);

  return <canvas ref={ref} style={{ width, height, display: 'block' }} aria-hidden="true" />;
}
