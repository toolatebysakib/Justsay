/**
 * The pill on the website. It uses the same drawing code as the app, on sample backgrounds.
 * Built with `pnpm build:site` into apps/website/public/pill-demo.js.
 */
import { brightness } from './backdrop';
import { GlassRenderer, type GlassLook, type GlassShape } from './renderer';
import { SCENES } from './scenes';

type State = 'listening' | 'thinking' | 'inserted' | 'copied' | 'silent' | 'translate';

const ACCENT: Partial<Record<State, [number, number, number]>> = {
  inserted: [0.2, 0.84, 0.45],
  copied: [0.2, 0.84, 0.45],
  silent: [1, 0.66, 0.15],
  translate: [0.26, 0.55, 1],
};
const BARS = 11;
const HEIGHT = 48;

function start(stage: HTMLElement) {
  const sceneCanvas = stage.querySelector<HTMLCanvasElement>('.demo-scene')!;
  const glassCanvas = stage.querySelector<HTMLCanvasElement>('.demo-glass')!;
  const pill = stage.querySelector<HTMLElement>('.demo-pill')!;
  const drop = stage.querySelector<HTMLElement>('.demo-drop')!;
  const bars = [...pill.querySelectorAll<HTMLElement>('.demo-bars i')];
  const ctx = sceneCanvas.getContext('2d', { willReadFrequently: true });
  const renderer = GlassRenderer.create(glassCanvas);
  if (!ctx || !renderer) return;
  stage.classList.add('is-live');
  document.querySelectorAll<HTMLElement>('[data-demo-controls]').forEach((el) => (el.hidden = false));

  const calm = window.matchMedia('(prefers-reduced-motion: reduce)');
  let state: State = 'listening';
  let scene = SCENES.find((s) => s.name === 'Evening landscape') ?? SCENES[0];
  let dirty = true;
  let dark = true;
  let visible = false;
  let last = 0;
  let time = 0;
  let voice = 0;
  // Where the pill is, as a share of the free space, so that it survives a change of size.
  const at = { x: 0.5, y: 0.5 };
  const width = { now: 120, speed: 0 };
  const soft = { dark: 1, calm: 0.18, think: 0, accent: 0, drop: 0 };
  let accent: [number, number, number] = [1, 1, 1];

  const draw = (stamp: number) => {
    if (!visible) return;
    window.requestAnimationFrame(draw);
    const dt = Math.min(0.034, last ? (stamp - last) / 1000 : 0.016);
    last = stamp;
    time += dt * (calm.matches ? 0.3 : 1);
    const w = stage.clientWidth;
    const h = stage.clientHeight;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (dirty || scene.moving || sceneCanvas.width !== Math.round(w * dpr)) {
      sceneCanvas.width = Math.round(w * dpr);
      sceneCanvas.height = Math.round(h * dpr);
      // The scenes were made for a stage about 480 pixels wide.
      const zoom = Math.max(1, w / 480);
      ctx.setTransform(dpr * zoom, 0, 0, dpr * zoom, 0, 0);
      scene.paint(ctx, w / zoom, h / zoom, time);
      dirty = true;
    }

    const target = pill.offsetWidth;
    width.speed += ((target - width.now) * 250 - width.speed * (calm.matches ? 41 : 19)) * dt;
    width.now += width.speed * dt;
    const free = { x: Math.max(0, w - target - 72), y: Math.max(0, h - HEIGHT - 24) };
    const x = 36 + target / 2 + free.x * at.x;
    const y = 12 + HEIGHT / 2 + free.y * at.y;
    pill.style.transform = `translate(${x - target / 2}px, ${y - HEIGHT / 2}px)`;

    const listening = state === 'listening' || state === 'translate';
    const loud = listening ? 0.25 + 0.55 * Math.max(0, Math.sin(time * 5.2) * Math.sin(time * 1.7 + 1)) : 0;
    voice += (loud - voice) * Math.min(1, dt * 14);
    bars.forEach((bar, i) => {
      const middle = 1 - Math.abs(i - (BARS - 1) / 2) / ((BARS - 1) / 2);
      const size = voice * (0.45 + 0.65 * middle) * (0.75 + 0.35 * Math.sin(time * 9 + i * 1.7));
      bar.style.height = `${Math.max(4, Math.min(28, size * 34))}px`;
    });

    const follow = (from: number, to: number, speed: number) => from + (to - from) * (1 - Math.exp(-dt * speed));
    const texty = state === 'copied' || state === 'silent';
    soft.dark = follow(soft.dark, dark ? 1 : 0, 9);
    soft.calm = follow(soft.calm, texty ? 1 : 0.18, 12);
    soft.think = follow(soft.think, state === 'thinking' ? 1 : 0, 8);
    soft.accent = follow(soft.accent, ACCENT[state] ? 1 : 0, 10);
    soft.drop = follow(soft.drop, state === 'translate' ? 1 : 0, 12);
    accent = ACCENT[state] ?? accent;

    const dropX = x - target / 2 - 7 - HEIGHT / 2;
    drop.style.transform = `translate(${dropX - HEIGHT / 2}px, ${y - HEIGHT / 2}px)`;
    drop.style.opacity = String(soft.drop);
    const squash = Math.max(-0.13, Math.min(0.13, width.speed * 0.00042));
    const shape: GlassShape = {
      x,
      y,
      halfW: Math.max(8, width.now / 2),
      halfH: (HEIGHT / 2) * (1 - squash),
      dropX: dropX + (1 - soft.drop) * 40,
      dropR: (HEIGHT / 2) * soft.drop,
    };
    const look: GlassLook = {
      dark: soft.dark,
      calm: soft.calm,
      voice: calm.matches ? 0 : voice,
      think: soft.think,
      accent,
      accentAmount: soft.accent,
      time,
      light: -2.15 + voice * 0.5,
    };

    // Only the area around the pill, as in the app.
    const margin = 14;
    const left = Math.max(0, Math.floor(dropX - HEIGHT / 2 - margin));
    const top = Math.max(0, Math.floor(y - HEIGHT / 2 - margin));
    const rect = {
      x: left,
      y: top,
      width: Math.min(w, Math.ceil(x + target / 2 + margin)) - left,
      height: Math.min(h, Math.ceil(y + HEIGHT / 2 + margin)) - top,
    };
    if (dirty) {
      const image = ctx.getImageData(rect.x * dpr, rect.y * dpr, rect.width * dpr, rect.height * dpr);
      const frame = { width: image.width, height: image.height, pixels: new Uint8Array(image.data.buffer), rect };
      renderer.setBackdrop(frame);
      const level = brightness(frame);
      dark = dark ? level < 0.6 : level < 0.45;
      stage.classList.toggle('on-light', !dark);
      dirty = false;
    }
    renderer.draw(w, h, dpr, shape, look);
  };

  new IntersectionObserver(([entry]) => {
    const was = visible;
    visible = entry.isIntersecting;
    if (visible && !was) {
      last = 0;
      dirty = true;
      window.requestAnimationFrame(draw);
    }
  }).observe(stage);
  new ResizeObserver(() => (dirty = true)).observe(stage);
  void document.fonts?.ready.then(() => (dirty = true));

  const choose = (group: string, pick: (value: string) => void) => {
    const buttons = document.querySelectorAll<HTMLButtonElement>(`[data-demo-${group}]`);
    buttons.forEach((button) =>
      button.addEventListener('click', () => {
        buttons.forEach((b) => b.setAttribute('aria-pressed', String(b === button)));
        pick(button.getAttribute(`data-demo-${group}`)!);
        dirty = true;
      })
    );
  };
  choose('state', (value) => {
    state = value as State;
    pill.dataset.state = state === 'translate' ? 'listening' : state;
  });
  choose('scene', (value) => (scene = SCENES.find((s) => s.name === value) ?? scene));

  const move = (x: number, y: number) => {
    at.x = Math.max(0, Math.min(1, x));
    at.y = Math.max(0, Math.min(1, y));
    pill.setAttribute('aria-valuenow', String(Math.round(at.x * 100)));
    dirty = true;
  };
  let grab: { x: number; y: number; from: typeof at } | null = null;
  pill.addEventListener('pointerdown', (e) => {
    pill.setPointerCapture(e.pointerId);
    grab = { x: e.clientX, y: e.clientY, from: { ...at } };
  });
  pill.addEventListener('pointermove', (e) => {
    if (!grab) return;
    const freeX = Math.max(1, stage.clientWidth - pill.offsetWidth - 72);
    const freeY = Math.max(1, stage.clientHeight - HEIGHT - 24);
    move(grab.from.x + (e.clientX - grab.x) / freeX, grab.from.y + (e.clientY - grab.y) / freeY);
  });
  for (const type of ['pointerup', 'pointercancel'] as const) pill.addEventListener(type, () => (grab = null));
  pill.addEventListener('keydown', (e) => {
    const step = { ArrowLeft: [-0.06, 0], ArrowRight: [0.06, 0], ArrowUp: [0, -0.15], ArrowDown: [0, 0.15] }[e.key];
    if (!step) return;
    e.preventDefault();
    move(at.x + step[0], at.y + step[1]);
  });
  glassCanvas.addEventListener('webglcontextlost', () => {
    visible = false;
    stage.classList.remove('is-live');
  });
}

const stage = document.getElementById('pill-stage');
if (stage) start(stage);
