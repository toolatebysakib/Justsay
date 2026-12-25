import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { AlertCircle, Check, ClipboardCheck, KeyRound, Languages, Mic, MicOff, WifiOff } from 'lucide-react';
import { WaveformCanvas } from '../components/WaveformCanvas';
import type { AudioLevelsPayload, HudState, HudStyle, PillSize } from '../lib/types';
import { brightness, nextDelay, type BackdropSource, type Rect } from './backdrop';
import { GlassRenderer, type GlassLook, type GlassShape } from './renderer';
import { VoiceBars } from './VoiceBars';
import './glass.css';

export type PillMotion = 'auto' | 'always' | 'calm';

interface GlassPillProps {
  hud: HudState;
  levels: AudioLevelsPayload;
  size: PillSize;
  style: HudStyle;
  motion: PillMotion;
  source: BackdropSource | null;
  onClick: () => void;
  /** Reports where the pill is, so that clicks beside it reach the program behind it. */
  onRect?: (rect: Rect) => void;
}

const ACCENTS: Record<string, [number, number, number]> = {
  none: [1, 1, 1],
  error: [1, 0.27, 0.23],
  done: [0.2, 0.84, 0.45],
  translate: [0.26, 0.55, 1],
  warning: [1, 0.66, 0.15],
};

/** A value that follows its target like a weight on a spring. */
class Spring {
  velocity = 0;
  target: number;
  constructor(public value: number) {
    this.target = value;
  }
  step(dt: number, stiffness: number, damping: number) {
    this.velocity += ((this.target - this.value) * stiffness - this.velocity * damping) * dt;
    this.value += this.velocity * dt;
  }
  get resting() {
    return Math.abs(this.target - this.value) < 0.01 && Math.abs(this.velocity) < 0.05;
  }
  settle() {
    this.value = this.target;
    this.velocity = 0;
  }
}

function useCalmMotion(motion: PillMotion): boolean {
  const [reduced, setReduced] = useState(
    () => window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
  useEffect(() => {
    const query = window.matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => setReduced(query.matches);
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  }, []);
  return motion === 'calm' || (motion === 'auto' && reduced);
}

/** How long "Using another microphone" stays before the voice bars return. */
const NOTICE_MS = 2600;

function useNotice(hud: HudState, listening: boolean): string | null {
  const replaced = listening && hud.message === 'MIC_REPLACED';
  const [fresh, setFresh] = useState(true);
  useEffect(() => {
    setFresh(true);
    if (!replaced) return;
    const timer = window.setTimeout(() => setFresh(false), NOTICE_MS);
    return () => window.clearTimeout(timer);
  }, [replaced, hud.startedAtMs]);
  if (listening && hud.micSilent) return 'No sound. Is the mic muted?';
  return replaced && fresh ? 'Using another microphone' : null;
}

function ErrorIcon({ message }: { message: string }) {
  const props = { size: 14, strokeWidth: 2.3 };
  if (/\bkey\b/i.test(message)) return <KeyRound {...props} />;
  if (/connection/i.test(message)) return <WifiOff {...props} />;
  if (/microphone/i.test(message)) return <MicOff {...props} />;
  return <AlertCircle {...props} />;
}

export function GlassPill({ hud, levels, size, style, motion, source, onClick, onRect }: GlassPillProps) {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const pillRef = useRef<HTMLButtonElement | null>(null);
  const dropRef = useRef<HTMLSpanElement | null>(null);
  const wakeRef = useRef<() => void>(() => {});
  const lookAgainRef = useRef<() => void>(() => {});
  const [dark, setDark] = useState(true);
  const [webgl, setWebgl] = useState(true);
  // Counts up when the graphics card comes back, for example after sleep.
  const [revived, setRevived] = useState(0);
  const calm = useCalmMotion(motion);

  const status = hud.status;
  const listening = status === 'listening' || status === 'recovering';
  const thinking = status === 'processing' || status === 'connecting';
  const message = status === 'error' || status === 'copied_fallback';
  const translating = hud.message === 'TRANSLATE' && (listening || thinking);
  // Something the user should know while still speaking. It takes the place of the voice bars.
  const notice = useNotice(hud, listening);
  // The other voice patterns are drawn in light colors.
  const darkOnly = listening && !notice && style !== 'liquid_minimal';
  const accent =
    status === 'error'
      ? 'error'
      : status === 'inserted' || status === 'copied_fallback'
        ? 'done'
        : status === 'recovering'
          ? 'warning'
          : notice
            ? 'warning'
            : translating
              ? 'translate'
              : 'none';

  // The drawing loop reads the latest values from here instead of being restarted for each.
  const now = useRef({ listening, thinking, message, translating, accent, calm, darkOnly, rms: 0, idle: true });
  now.current = {
    listening,
    thinking,
    message: message || notice !== null,
    translating,
    accent,
    calm,
    darkOnly,
    rms: listening ? levels.rms : 0,
    idle: status === 'idle',
  };

  const measure = useCallback((): GlassShape | null => {
    const stage = stageRef.current;
    const pill = pillRef.current;
    if (!stage || !pill) return null;
    const s = stage.getBoundingClientRect();
    // offsetWidth ignores the scale of the press animation.
    const p = pill.getBoundingClientRect();
    const x = p.left + p.width / 2 - s.left;
    const y = p.top + p.height / 2 - s.top;
    const d = dropRef.current?.getBoundingClientRect();
    return {
      x,
      y,
      halfW: pill.offsetWidth / 2,
      halfH: pill.offsetHeight / 2,
      dropX: d ? d.left + d.width / 2 - s.left : x - pill.offsetWidth / 2 + pill.offsetHeight / 2,
      dropR: d ? d.width / 2 : 0,
    };
  }, []);

  useEffect(() => {
    const canvas = canvasRef.current;
    const stage = stageRef.current;
    if (!canvas || !stage) return;
    const renderer = GlassRenderer.create(canvas);
    setWebgl(renderer !== null);
    if (!renderer) return;

    const first = measure() ?? { x: 0, y: 0, halfW: 30, halfH: 8, dropX: 0, dropR: 0 };
    const spring = {
      x: new Spring(first.x),
      y: new Spring(first.y),
      halfW: new Spring(first.halfW),
      halfH: new Spring(first.halfH),
      dropX: new Spring(first.dropX),
      dropR: new Spring(first.dropR),
    };
    const soft = { dark: 1, calm: 0, voice: 0, think: 0, accent: 0 };
    let color: [number, number, number] = [1, 1, 1];
    let isDark = true;
    let frame = 0;
    let last = 0;
    let time = 0;
    let stopped = false;

    const draw = (stamp: number) => {
      frame = 0;
      const dt = Math.min(0.034, last ? (stamp - last) / 1000 : 0.016);
      last = stamp;
      const n = now.current;
      time += dt;

      const target = measure();
      if (target) {
        for (const key of Object.keys(spring) as Array<keyof typeof spring>) {
          spring[key].target = target[key];
        }
      }
      let moving = false;
      for (const [key, s] of Object.entries(spring)) {
        if (s.resting) {
          s.settle();
          continue;
        }
        moving = true;
        // Two half steps keep the spring stable when frames are slow.
        const [k, c] = n.calm ? [420, 41] : key === 'halfW' || key === 'dropX' ? [250, 19] : [330, 25];
        s.step(dt / 2, k, c);
        s.step(dt / 2, k, c);
      }

      const follow = (from: number, to: number, speed: number) => {
        const next = from + (to - from) * (1 - Math.exp(-dt * speed));
        if (Math.abs(to - next) < 0.004) return to;
        moving = true;
        return next;
      };
      soft.dark = follow(soft.dark, isDark || n.darkOnly ? 1 : 0, 9);
      soft.calm = follow(soft.calm, n.message ? 1 : n.idle ? 0 : 0.18, 12);
      const loud = n.calm ? 0 : Math.min(1, n.rms * 3.2);
      soft.voice = follow(soft.voice, loud, loud > soft.voice ? 22 : 7);
      soft.think = follow(soft.think, n.thinking ? 1 : 0, 8);
      soft.accent = follow(soft.accent, n.accent === 'none' ? 0 : 1, 10);
      if (n.accent !== 'none') color = ACCENTS[n.accent];

      // Liquid keeps its volume: while the pill grows wide it becomes a little flatter.
      const squash = n.calm ? 0 : Math.max(-0.13, Math.min(0.13, spring.halfW.velocity * 0.00042));
      const shape: GlassShape = {
        x: spring.x.value,
        y: spring.y.value,
        halfW: Math.max(2, spring.halfW.value),
        halfH: Math.max(2, spring.halfH.value * (1 - squash)),
        dropX: spring.dropX.value,
        dropR: Math.max(0, spring.dropR.value),
      };
      const look: GlassLook = {
        dark: soft.dark,
        calm: soft.calm,
        voice: soft.voice,
        think: n.calm ? soft.think * 0.6 : soft.think,
        accent: color,
        accentAmount: soft.accent,
        time: n.calm ? time * 0.45 : time,
        // The light comes from the upper left and drifts with the voice and with movement.
        light: -2.15 + soft.voice * 0.5 + (n.calm ? 0 : spring.halfW.velocity * 0.0011),
      };
      const box = stage.getBoundingClientRect();
      renderer.draw(box.width, box.height, Math.min(window.devicePixelRatio || 1, 3), shape, look);

      if (moving || n.thinking || soft.voice > 0) wake();
      else last = 0;
    };
    const wake = () => {
      if (!frame && !stopped) frame = window.requestAnimationFrame(draw);
    };
    wakeRef.current = wake;

    // ---- What is behind the pill ----
    let timer = 0;
    let busy = false;
    let again = false;
    let unchanged = 0;
    let shown = '';
    let onBattery = false;
    const battery = (navigator as { getBattery?: () => Promise<EventTarget & { charging: boolean }> })
      .getBattery?.();
    void battery
      ?.then((b) => {
        const update = () => (onBattery = !b.charging);
        update();
        b.addEventListener('chargingchange', update);
      })
      .catch(() => {});

    const look = async () => {
      window.clearTimeout(timer);
      if (stopped || !source) return;
      if (busy) {
        again = true;
        return;
      }
      busy = true;
      const s = measure();
      const started = performance.now();
      let result: Awaited<ReturnType<BackdropSource>> = { kind: 'unavailable' };
      if (s) {
        const margin = 14;
        const left = Math.max(0, Math.min(s.x - s.halfW, s.dropR ? s.dropX - s.dropR : Infinity) - margin);
        const box = stage.getBoundingClientRect();
        const rect = {
          x: Math.floor(left),
          y: Math.max(0, Math.floor(s.y - s.halfH - margin)),
          width: 0,
          height: 0,
        };
        rect.width = Math.min(box.width, Math.ceil(s.x + s.halfW + margin)) - rect.x;
        rect.height = Math.min(box.height, Math.ceil(s.y + s.halfH + margin)) - rect.y;
        const key = `${rect.x},${rect.y},${rect.width},${rect.height}`;
        try {
          result = await source(rect, key !== shown);
        } catch {
          result = { kind: 'unavailable' };
        }
        if (stopped) return;
        shown = result.kind === 'pixels' || result.kind === 'unchanged' ? key : '';
      }
      if (result.kind === 'pixels') {
        unchanged = 0;
        renderer.setBackdrop(result.frame);
        // Two thresholds, so that the glass does not flicker on a medium background.
        const level = brightness(result.frame);
        const next = isDark ? level < 0.6 : level < 0.45;
        if (next !== isDark) {
          isDark = next;
          setDark(next);
        }
        wake();
      } else if (result.kind === 'unchanged') {
        unchanged += 1;
      } else if (result.kind === 'unavailable') {
        renderer.setBackdrop(null);
        if (!isDark) {
          isDark = true;
          setDark(true);
        }
        wake();
      }
      busy = false;
      if (again) {
        again = false;
        void look();
        return;
      }
      timer = window.setTimeout(
        () => void look(),
        nextDelay({
          kind: result.kind,
          idle: now.current.idle,
          unchangedInARow: unchanged,
          onBattery,
          tookMs: performance.now() - started,
        })
      );
    };
    lookAgainRef.current = () => {
      unchanged = 0;
      void look();
    };

    const lost = (event: Event) => {
      event.preventDefault();
      stopped = true;
      setWebgl(false);
    };
    const restored = () => setRevived((n) => n + 1);
    canvas.addEventListener('webglcontextlost', lost);
    canvas.addEventListener('webglcontextrestored', restored);
    window.addEventListener('resize', wake);
    wake();
    void look();
    return () => {
      stopped = true;
      window.cancelAnimationFrame(frame);
      window.clearTimeout(timer);
      window.removeEventListener('resize', wake);
      canvas.removeEventListener('webglcontextlost', lost);
      canvas.removeEventListener('webglcontextrestored', restored);
    };
  }, [measure, source, revived]);

  useLayoutEffect(() => {
    wakeRef.current();
    lookAgainRef.current();
    const pill = pillRef.current?.getBoundingClientRect();
    if (pill) onRect?.({ x: pill.left, y: pill.top, width: pill.width, height: pill.height });
  }, [status, hud.message, notice, size, style, translating, calm, onRect]);

  useEffect(() => {
    if (listening) wakeRef.current();
  }, [levels, listening]);

  const text = hud.message || (status === 'error' ? 'Something went wrong' : 'Copied, press Ctrl+V');
  const label = message
    ? text
    : listening
      ? notice
        ? `${notice}. Stop dictation`
        : 'Stop dictation'
      : thinking
        ? 'Writing your words'
        : 'Start hands-free dictation';
  const wave = { micro: [64, 18], compact: [84, 22], standard: [104, 28] }[size];

  return (
    <div
      ref={stageRef}
      className={`glass-stage ${dark || darkOnly || !webgl ? 'on-dark' : 'on-light'} ${webgl ? '' : 'no-webgl'} ${calm ? 'calm' : ''}`}
    >
      <canvas ref={canvasRef} className="glass-canvas" aria-hidden="true" />
      {translating && (
        <span ref={dropRef} className={`glass-drop size-${size}`} aria-hidden="true">
          <Languages size={size === 'micro' ? 12 : 14} strokeWidth={2.2} />
        </span>
      )}
      <button
        ref={pillRef}
        type="button"
        className={`glass-pill state-${status} size-${size} ${notice ? 'has-notice' : ''}`}
        onClick={onClick}
        aria-label={label}
        title={message ? undefined : label}
      >
        <span className="glass-content" key={notice ?? (listening ? 'listening' : thinking ? 'thinking' : status)}>
          {status === 'idle' && <span className="glass-idle" />}
          {notice && (
            <span className="glass-message is-warning" role="status">
              {hud.micSilent ? <MicOff size={14} strokeWidth={2.3} /> : <Mic size={14} strokeWidth={2.3} />}
              <span>{notice}</span>
            </span>
          )}
          {listening &&
            !notice &&
            (style === 'liquid_minimal' ? (
              <VoiceBars bars={levels.bars} rms={levels.rms} width={wave[0]} height={wave[1]} />
            ) : (
              <WaveformCanvas
                bars={levels.bars}
                rms={levels.rms}
                active
                recovering={status === 'recovering'}
                styleVariant={style}
                monochrome
                width={wave[0]}
                height={wave[1]}
              />
            ))}
          {thinking && (
            <span className="glass-dots">
              <i />
              <i />
              <i />
            </span>
          )}
          {status === 'inserted' && (
            <svg className="glass-check" width="17" height="17" viewBox="0 0 16 16" fill="none">
              <path
                d="M3.2 8.6 6.4 11.8 12.8 4.6"
                stroke="currentColor"
                strokeWidth="2.2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          )}
          {message && (
            <span className={`glass-message ${status === 'error' ? 'is-error' : 'is-done'}`} role="status">
              {status === 'error' ? (
                <ErrorIcon message={text} />
              ) : /missing/.test(text) ? (
                <Check size={14} strokeWidth={2.4} />
              ) : (
                <ClipboardCheck size={14} strokeWidth={2.2} />
              )}
              <span>{text}</span>
            </span>
          )}
        </span>
      </button>
    </div>
  );
}
