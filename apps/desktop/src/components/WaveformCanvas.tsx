import { useEffect, useRef } from 'react';
import type { HudStyle } from '../lib/types';

interface WaveformCanvasProps {
  bars: number[];
  rms?: number;
  active: boolean;
  recovering?: boolean;
  styleVariant?: HudStyle;
  monochrome?: boolean;
  width?: number;
  height?: number;
  className?: string;
}

interface EmberParticle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  size: number;
  hue: string;
}

export function WaveformCanvas({
  bars,
  rms = 0,
  active,
  recovering = false,
  styleVariant = 'liquid_minimal',
  monochrome = false,
  width = 78,
  height = 22,
  className = '',
}: WaveformCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const barsRef = useRef<number[]>(bars);
  const rmsRef = useRef<number>(rms);
  const activeRef = useRef<boolean>(active);
  const recoveringRef = useRef<boolean>(recovering);
  const variantRef = useRef<HudStyle>(styleVariant);
  const monoRef = useRef<boolean>(monochrome);

  const valsRef = useRef<number[]>(new Array(24).fill(0.08));
  const velsRef = useRef<number[]>(new Array(24).fill(0));
  const peaksRef = useRef<number[]>(new Array(24).fill(0.12));
  const sparksRef = useRef<EmberParticle[]>([]);

  barsRef.current = bars;
  rmsRef.current = rms;
  activeRef.current = active;
  recoveringRef.current = recovering;
  variantRef.current = styleVariant;
  monoRef.current = monochrome;

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let rafId = 0;
    let phase = 0;

    const getVar = (name: string, fallback: string) => {
      const val = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
      return val || fallback;
    };

    const drawSmoothPath = (pts: Array<{ x: number; y: number }>, closeToY?: number) => {
      if (pts.length < 2) return;
      ctx.beginPath();
      if (closeToY !== undefined) {
        ctx.moveTo(pts[0].x, closeToY);
        ctx.lineTo(pts[0].x, pts[0].y);
      } else {
        ctx.moveTo(pts[0].x, pts[0].y);
      }
      for (let i = 0; i < pts.length - 1; i += 1) {
        const xc = (pts[i].x + pts[i + 1].x) * 0.5;
        const yc = (pts[i].y + pts[i + 1].y) * 0.5;
        ctx.quadraticCurveTo(pts[i].x, pts[i].y, xc, yc);
      }
      const last = pts[pts.length - 1];
      ctx.lineTo(last.x, last.y);
      if (closeToY !== undefined) {
        ctx.lineTo(last.x, closeToY);
        ctx.closePath();
      }
    };

    const draw = () => {
      phase += 0.065;
      const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
      const targetW = Math.round(width * dpr);
      const targetH = Math.round(height * dpr);
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }

      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, width, height);

      const variant = variantRef.current;
      const isMono = monoRef.current;
      const isActive = activeRef.current;
      const isRecovering = recoveringRef.current;

      const accentAmber = '#F59E0B';
      const inkLight =
        variant === 'crystal_eq'
          ? '#0F172A'
          : isMono
            ? '#F8FAFC'
            : getVar('--ink-primary', '#141413');

      const rawBars = barsRef.current;
      const sampleCount =
        variant === 'liquid_minimal'
          ? 9
          : variant === 'orbital_dots'
            ? 7
            : variant === 'compact_pulse'
              ? 13
              : variant === 'velvet_bars'
                ? 11
                : variant === 'prism_wave'
                  ? 13
                  : variant === 'crystal_eq'
                    ? 11
                    : variant === 'pulse_ring'
                      ? 12
                      : 20;

      const vals = valsRef.current;
      const vels = velsRef.current;
      const peaks = peaksRef.current;
      while (vals.length < 24) {
        vals.push(0.08);
        vels.push(0);
        peaks.push(0.12);
      }

      let peakRms = 0;
      for (let i = 0; i < sampleCount; i += 1) {
        const srcIdx = Math.min(
          rawBars.length > 0 ? Math.floor((i / sampleCount) * rawBars.length) : 0,
          Math.max(0, rawBars.length - 1)
        );
        const normPos = sampleCount > 1 ? (i / (sampleCount - 1)) * 2 - 1 : 0;
        const centerWeight = 1 - Math.abs(normPos) * 0.38;

        let target = 0.08;
        if (isActive) {
          const micSample = rawBars[srcIdx] ?? rmsRef.current;
          const harmonic =
            0.16 +
            0.09 * Math.sin(phase * 1.45 + i * 0.68) +
            0.05 * Math.cos(phase * 0.85 - i * 0.42);
          target = Math.max(harmonic, Math.min(1, micSample * 1.24)) * centerWeight;
        } else {
          target = (0.1 + 0.04 * Math.sin(phase * 0.8 + i * 0.55)) * centerWeight;
        }

        // True damped spring physics for silky, weighty liquid motion
        const stiffness = target > vals[i] ? 0.34 : 0.19;
        const damping = 0.64;
        const force = (target - vals[i]) * stiffness;
        vels[i] = (vels[i] + force) * damping;
        vals[i] = Math.max(0.04, Math.min(1.05, vals[i] + vels[i]));

        if (vals[i] > peaks[i]) {
          peaks[i] = vals[i];
        } else {
          peaks[i] = Math.max(vals[i], peaks[i] - 0.014);
        }

        if (vals[i] > peakRms) peakRms = vals[i];
      }

      const midY = height * 0.5;

      if (variant === 'orbital_dots') {
        const slotW = (width - 8) / sampleCount;
        const offsetX = 4;
        const pts: Array<{ x: number; y: number; v: number }> = [];
        for (let i = 0; i < sampleCount; i += 1) {
          const v = vals[i];
          const x = offsetX + i * slotW + slotW * 0.5;
          const y = midY + Math.sin(phase * 1.6 + i * 0.85) * (height * 0.25 * (0.35 + v));
          pts.push({ x, y, v });
        }

        // Gossamer filament connecting the glass beads
        const lineGrad = ctx.createLinearGradient(0, 0, width, 0);
        lineGrad.addColorStop(0, 'rgba(125,211,252,0.12)');
        lineGrad.addColorStop(0.5, isRecovering ? 'rgba(245,158,11,0.55)' : 'rgba(224,242,254,0.62)');
        lineGrad.addColorStop(1, 'rgba(167,139,250,0.16)');
        ctx.strokeStyle = lineGrad;
        ctx.lineWidth = 1;
        drawSmoothPath(pts);
        ctx.stroke();

        // Luminous sapphire-white glass orbs
        for (let i = 0; i < pts.length; i += 1) {
          const { x, y, v } = pts[i];
          const radius = Math.max(1.8, 1.8 + v * 2.1);
          ctx.save();
          ctx.shadowBlur = 8;
          ctx.shadowColor = isRecovering ? accentAmber : i % 2 === 0 ? '#7DD3FC' : '#C4B5FD';
          const orb = ctx.createRadialGradient(
            x - radius * 0.3,
            y - radius * 0.3,
            0.2,
            x,
            y,
            radius
          );
          orb.addColorStop(0, '#FFFFFF');
          orb.addColorStop(0.6, isRecovering ? '#FCD34D' : i % 2 === 0 ? '#BAE6FD' : '#DDD6FE');
          orb.addColorStop(1, isRecovering ? '#F59E0B' : '#38BDF8');
          ctx.fillStyle = orb;
          ctx.globalAlpha = 0.82 + v * 0.18;
          ctx.beginPath();
          ctx.arc(x, y, radius, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }
      } else if (variant === 'mercury_drop') {
        const stepX = (width - 8) / (sampleCount - 1);
        const topPts: Array<{ x: number; y: number }> = [];
        const botPts: Array<{ x: number; y: number }> = [];
        for (let i = 0; i < sampleCount; i += 1) {
          const t = i / (sampleCount - 1);
          const x = 4 + i * stepX;
          const env = Math.pow(Math.sin(t * Math.PI), 0.72);
          const wave = 1 + 0.18 * Math.sin(phase * 1.9 + i * 0.65);
          const r = (2.1 + vals[i] * (height * 0.42) * wave) * env;
          topPts.push({ x, y: midY - r });
          botPts.unshift({ x, y: midY + r });
        }

        const chrome = ctx.createLinearGradient(0, midY - height * 0.42, 0, midY + height * 0.42);
        chrome.addColorStop(0, '#FFFFFF');
        chrome.addColorStop(0.32, isRecovering ? '#FDE68A' : '#E2E8F0');
        chrome.addColorStop(0.55, isRecovering ? '#F59E0B' : '#94A3B8');
        chrome.addColorStop(0.85, isRecovering ? '#FBBF24' : '#CBD5E1');
        chrome.addColorStop(1, '#F8FAFC');

        ctx.save();
        ctx.shadowBlur = 9;
        ctx.shadowColor = isRecovering ? 'rgba(245,158,11,0.5)' : 'rgba(226,232,240,0.48)';
        ctx.beginPath();
        ctx.moveTo(topPts[0].x, midY);
        for (let i = 0; i < topPts.length - 1; i += 1) {
          const xc = (topPts[i].x + topPts[i + 1].x) * 0.5;
          const yc = (topPts[i].y + topPts[i + 1].y) * 0.5;
          ctx.quadraticCurveTo(topPts[i].x, topPts[i].y, xc, yc);
        }
        ctx.lineTo(topPts[topPts.length - 1].x, midY);
        for (let i = 0; i < botPts.length - 1; i += 1) {
          const xc = (botPts[i].x + botPts[i + 1].x) * 0.5;
          const yc = (botPts[i].y + botPts[i + 1].y) * 0.5;
          ctx.quadraticCurveTo(botPts[i].x, botPts[i].y, xc, yc);
        }
        ctx.closePath();
        ctx.fillStyle = chrome;
        ctx.fill();

        // Crisp liquid specular arc along upper chrome crest
        ctx.shadowBlur = 0;
        ctx.strokeStyle = 'rgba(255,255,255,0.88)';
        ctx.lineWidth = 1.1;
        const specPts = topPts.slice(3, topPts.length - 3).map((p) => ({ x: p.x, y: p.y + 1.5 }));
        drawSmoothPath(specPts);
        ctx.stroke();
        ctx.restore();
      } else if (variant === 'pulse_ring') {
        const cx = width * 0.5;
        const cy = midY;
        const maxR = Math.min(width * 0.42, height * 0.46);
        for (let rIdx = 0; rIdx < 3; rIdx += 1) {
          const wave = (phase * 0.48 + rIdx * 0.33) % 1;
          const radY = 2.2 + wave * maxR * (0.72 + peakRms * 0.44);
          const radX = radY * (2.3 - wave * 0.25);
          ctx.save();
          ctx.strokeStyle = isRecovering
            ? accentAmber
            : rIdx === 0
              ? '#E0F2FE'
              : rIdx === 1
                ? '#38BDF8'
                : '#818CF8';
          ctx.lineWidth = 1.5 - wave * 0.6;
          ctx.shadowBlur = 7;
          ctx.shadowColor = isRecovering ? accentAmber : '#38BDF8';
          ctx.globalAlpha = (1 - wave) * (0.55 + peakRms * 0.42);
          ctx.beginPath();
          ctx.ellipse(cx, cy, radX, radY, 0, 0, Math.PI * 2);
          ctx.stroke();
          ctx.restore();
        }
        // Crystal core orb
        ctx.save();
        ctx.shadowBlur = 10;
        ctx.shadowColor = isRecovering ? accentAmber : '#7DD3FC';
        const coreR = 2.4 + peakRms * 2.2;
        const coreGrad = ctx.createRadialGradient(cx - 0.8, cy - 0.8, 0.2, cx, cy, coreR);
        coreGrad.addColorStop(0, '#FFFFFF');
        coreGrad.addColorStop(1, isRecovering ? '#F59E0B' : '#38BDF8');
        ctx.fillStyle = coreGrad;
        ctx.beginPath();
        ctx.arc(cx, cy, coreR, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      } else if (variant === 'zen_line') {
        const stepX = (width - 6) / (sampleCount - 1);
        const pts: Array<{ x: number; y: number }> = [];
        for (let i = 0; i < sampleCount; i += 1) {
          const t = i / (sampleCount - 1);
          const env = Math.sin(t * Math.PI);
          const osc = Math.sin(phase * 2.1 + i * 0.72) * 0.7 + Math.sin(phase * 3.1 - i * 1.1) * 0.3;
          pts.push({
            x: 3 + i * stepX,
            y: midY + osc * height * 0.36 * (0.22 + vals[i] * 0.85) * env,
          });
        }

        ctx.save();
        ctx.lineCap = 'round';
        ctx.lineJoin = 'round';
        // Outer cyan laser halo
        ctx.shadowBlur = 10;
        ctx.shadowColor = isRecovering ? accentAmber : '#7DD3FC';
        ctx.strokeStyle = isRecovering ? 'rgba(245,158,11,0.55)' : 'rgba(125,211,252,0.55)';
        ctx.lineWidth = 3.1;
        drawSmoothPath(pts);
        ctx.stroke();

        // Crisp luminous white string core
        ctx.shadowBlur = 4;
        ctx.shadowColor = '#FFFFFF';
        ctx.strokeStyle = '#FFFFFF';
        ctx.lineWidth = 1.4;
        drawSmoothPath(pts);
        ctx.stroke();
        ctx.restore();
      } else if (variant === 'aurora_veil') {
        const stepX = width / (sampleCount - 1);
        const makeCurtain = (freq: number, offset: number, ampScale: number, flip: number) => {
          const pts: Array<{ x: number; y: number }> = [];
          for (let i = 0; i < sampleCount; i += 1) {
            const t = i / (sampleCount - 1);
            const env = Math.sin(t * Math.PI);
            const v = vals[i];
            const y =
              midY +
              flip *
                (1.5 +
                  (0.32 + v * 0.82) *
                    ampScale *
                    height *
                    0.42 *
                    env *
                    (0.75 + 0.25 * Math.sin(phase * freq + i * 0.55 + offset)));
            pts.push({ x: i * stepX, y });
          }
          return pts;
        };

        ctx.save();
        const g1 = ctx.createLinearGradient(0, 0, width, 0);
        g1.addColorStop(0, 'rgba(16,185,129,0.2)');
        g1.addColorStop(0.35, 'rgba(52,211,153,0.72)');
        g1.addColorStop(0.68, 'rgba(56,189,248,0.75)');
        g1.addColorStop(1, 'rgba(167,139,250,0.25)');
        drawSmoothPath(makeCurtain(1.3, 0.2, 1.0, -1), midY + 2);
        ctx.fillStyle = g1;
        ctx.fill();

        const g2 = ctx.createLinearGradient(0, 0, width, 0);
        g2.addColorStop(0, 'rgba(56,189,248,0.18)');
        g2.addColorStop(0.5, 'rgba(167,139,250,0.62)');
        g2.addColorStop(1, 'rgba(52,211,153,0.2)');
        drawSmoothPath(makeCurtain(1.6, 1.8, 0.86, 1), midY - 2);
        ctx.fillStyle = g2;
        ctx.fill();

        // Horizon shimmer line
        ctx.strokeStyle = 'rgba(240,253,250,0.88)';
        ctx.lineWidth = 1.25;
        drawSmoothPath(makeCurtain(1.45, 0.9, 0.48, -1));
        ctx.stroke();
        ctx.restore();
      } else if (variant === 'aura_ribbon') {
        // Triple-layer additive Siri silk ribbons with luminous bloom
        const stepX = (width - 4) / (sampleCount - 1);
        const drawSilk = (
          ampScale: number,
          offset: number,
          freq: number,
          stroke: string | CanvasGradient,
          lineW: number,
          alpha: number,
          blurColor: string
        ) => {
          const pts: Array<{ x: number; y: number }> = [];
          for (let i = 0; i < sampleCount; i += 1) {
            const t = i / (sampleCount - 1);
            const env = Math.sin(t * Math.PI);
            const amp = (0.18 + vals[i] * 0.92) * height * 0.44 * ampScale * env;
            pts.push({
              x: 2 + i * stepX,
              y: midY + Math.sin(phase * freq + i * 0.56 + offset) * amp,
            });
          }
          ctx.save();
          ctx.globalCompositeOperation = 'lighter';
          ctx.globalAlpha = alpha;
          ctx.strokeStyle = stroke;
          ctx.lineWidth = lineW;
          ctx.lineCap = 'round';
          ctx.shadowBlur = 8;
          ctx.shadowColor = blurColor;
          drawSmoothPath(pts);
          ctx.stroke();
          ctx.restore();
        };

        const gCoral = ctx.createLinearGradient(0, 0, width, 0);
        gCoral.addColorStop(0, 'rgba(255,90,54,0.15)');
        gCoral.addColorStop(0.5, isRecovering ? '#F59E0B' : '#FF5A36');
        gCoral.addColorStop(1, 'rgba(251,113,133,0.2)');

        const gPeach = ctx.createLinearGradient(0, 0, width, 0);
        gPeach.addColorStop(0, 'rgba(253,186,116,0.15)');
        gPeach.addColorStop(0.5, '#FDBA74');
        gPeach.addColorStop(1, 'rgba(196,181,253,0.25)');

        drawSilk(1.05, 0, 1.55, gCoral, 2.2, 0.85, '#FF5A36');
        drawSilk(0.92, 1.9, 1.9, gPeach, 1.8, 0.72, '#FB923C');
        drawSilk(0.76, 3.6, 1.35, '#FFFFFF', 1.4, 0.92, '#FFFFFF');
      } else if (variant === 'ember_spark') {
        const stepX = (width - 4) / (sampleCount - 1);
        const pts: Array<{ x: number; y: number }> = [];
        for (let i = 0; i < sampleCount; i += 1) {
          const t = i / (sampleCount - 1);
          const env = Math.sin(t * Math.PI);
          const v = vals[i];
          const y = midY + Math.sin(phase * 2.1 + i * 0.62) * height * 0.36 * (0.2 + v * 0.9) * env;
          pts.push({ x: 2 + i * stepX, y });
        }

        // Spawn delicate rising micro-ember particles on speech energy
        if (isActive && peakRms > 0.2 && sparksRef.current.length < 18 && Math.random() < 0.45) {
          const pick = Math.floor(Math.random() * (sampleCount - 4)) + 2;
          const sp = pts[pick] ?? { x: width * 0.5, y: midY };
          sparksRef.current.push({
            x: sp.x + (Math.random() - 0.5) * 6,
            y: sp.y,
            vx: (Math.random() - 0.5) * 0.42,
            vy: -(0.35 + Math.random() * 0.55),
            life: 0,
            maxLife: 24 + Math.random() * 18,
            size: 0.9 + Math.random() * 1.1,
            hue: Math.random() > 0.4 ? '#FDE047' : '#FB923C',
          });
        }

        const flameGrad = ctx.createLinearGradient(0, 0, width, 0);
        flameGrad.addColorStop(0, 'rgba(239,68,68,0.2)');
        flameGrad.addColorStop(0.4, '#F97316');
        flameGrad.addColorStop(0.65, '#FDE047');
        flameGrad.addColorStop(1, 'rgba(239,68,68,0.25)');

        ctx.save();
        ctx.shadowBlur = 9;
        ctx.shadowColor = '#F97316';
        ctx.strokeStyle = flameGrad;
        ctx.lineWidth = 2.0;
        ctx.lineCap = 'round';
        drawSmoothPath(pts);
        ctx.stroke();

        ctx.strokeStyle = 'rgba(255,247,237,0.88)';
        ctx.lineWidth = 1.0;
        drawSmoothPath(pts.map((p) => ({ x: p.x, y: p.y - 0.4 })));
        ctx.stroke();

        // Update & render sparks
        ctx.shadowBlur = 5;
        const alive: EmberParticle[] = [];
        for (const p of sparksRef.current) {
          p.x += p.vx;
          p.y += p.vy;
          p.life += 1;
          if (p.life < p.maxLife && p.y > 0) {
            const alpha = (1 - p.life / p.maxLife) * 0.92;
            ctx.globalAlpha = alpha;
            ctx.fillStyle = p.hue;
            ctx.shadowColor = p.hue;
            ctx.beginPath();
            ctx.arc(p.x, p.y, p.size, 0, Math.PI * 2);
            ctx.fill();
            alive.push(p);
          }
        }
        sparksRef.current = alive;
        ctx.restore();
      } else if (variant === 'compact_pulse') {
        // Warm glowing studio dot on left + ultra-crisp fine-grained spectrum ticks
        const dotX = 6;
        const dotR = 2.6 + peakRms * 1.1;
        ctx.save();
        ctx.shadowBlur = 8;
        ctx.shadowColor = isRecovering ? accentAmber : '#FF5A36';
        ctx.fillStyle = isRecovering ? accentAmber : '#FF5A36';
        ctx.beginPath();
        ctx.arc(dotX, midY, dotR, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();

        const startX = 14;
        const availW = width - startX - 2;
        const slotW = availW / sampleCount;
        const barW = Math.max(1.5, slotW * 0.48);
        const maxBarH = height - 4;
        for (let i = 0; i < sampleCount; i += 1) {
          const v = vals[i];
          const barH = Math.max(2.4, 2.4 + v * (maxBarH - 2.4));
          const x = startX + i * slotW + (slotW - barW) * 0.5;
          const y = (height - barH) * 0.5;
          ctx.fillStyle = isRecovering ? accentAmber : 'rgba(248,250,252,0.95)';
          ctx.globalAlpha = 0.58 + v * 0.42;
          ctx.beginPath();
          ctx.roundRect(x, y, barW, barH, barW * 0.5);
          ctx.fill();
        }
      } else if (variant === 'prism_wave') {
        // Chromatic cyan-violet-magenta spectral bars with mirrored glass refraction
        const slotW = (width - 6) / sampleCount;
        const barW = Math.max(1.8, slotW * 0.5);
        const upperMax = height * 0.44;
        const grad = ctx.createLinearGradient(0, 0, width, 0);
        grad.addColorStop(0, '#38BDF8');
        grad.addColorStop(0.5, '#C084FC');
        grad.addColorStop(1, '#F472B6');

        ctx.save();
        ctx.shadowBlur = 7;
        ctx.shadowColor = 'rgba(192,132,252,0.5)';
        for (let i = 0; i < sampleCount; i += 1) {
          const v = vals[i];
          const hTop = Math.max(2.6, 2.6 + v * upperMax);
          const x = 3 + i * slotW + (slotW - barW) * 0.5;
          ctx.fillStyle = isRecovering ? accentAmber : grad;
          ctx.globalAlpha = 0.9;
          ctx.beginPath();
          ctx.roundRect(x, midY - hTop, barW, hTop, barW * 0.5);
          ctx.fill();

          // Soft inverted liquid glass reflection underneath
          ctx.shadowBlur = 0;
          ctx.globalAlpha = 0.34;
          ctx.beginPath();
          ctx.roundRect(x, midY + 1, barW, hTop * 0.58, barW * 0.5);
          ctx.fill();
          ctx.shadowBlur = 7;
        }
        ctx.restore();
      } else if (variant === 'velvet_bars') {
        // Rose-gold plush bars + spring peak-hold floating beads
        const slotW = (width - 6) / sampleCount;
        const barW = Math.max(2, slotW * 0.52);
        const maxBarH = height - 6;
        const grad = ctx.createLinearGradient(0, height, 0, 0);
        grad.addColorStop(0, '#F472B6');
        grad.addColorStop(0.55, '#FDE2E4');
        grad.addColorStop(1, '#FFFFFF');

        ctx.save();
        for (let i = 0; i < sampleCount; i += 1) {
          const v = vals[i];
          const pk = peaks[i];
          const barH = Math.max(3, 3 + v * (maxBarH - 3));
          const x = 3 + i * slotW + (slotW - barW) * 0.5;
          const y = (height - barH) * 0.5 + 1;
          ctx.fillStyle = isRecovering ? accentAmber : grad;
          ctx.globalAlpha = 0.88;
          ctx.beginPath();
          ctx.roundRect(x, y, barW, barH, barW * 0.5);
          ctx.fill();

          // Floating peak-hold pearl bead
          const peakH = Math.max(3, 3 + pk * (maxBarH - 3));
          const py = Math.max(2, (height - peakH) * 0.5 - 1.5);
          ctx.globalAlpha = 0.95;
          ctx.fillStyle = '#FFFFFF';
          ctx.beginPath();
          ctx.arc(x + barW * 0.5, py, barW * 0.42, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      } else if (variant === 'crystal_eq') {
        // Frosted light-glass crisp segmented equalizer bars
        const slotW = (width - 8) / sampleCount;
        const barW = Math.max(2.2, slotW * 0.56);
        const segH = 2.4;
        const segGap = 1.6;
        const maxSegs = Math.max(3, Math.floor((height - 2) / (segH + segGap)));
        ctx.save();
        for (let i = 0; i < sampleCount; i += 1) {
          const lit = Math.max(1, Math.round(vals[i] * maxSegs));
          const x = 4 + i * slotW + (slotW - barW) * 0.5;
          for (let s = 0; s < lit; s += 1) {
            const y = height - 2 - (s + 1) * segH - s * segGap;
            ctx.fillStyle = isRecovering
              ? accentAmber
              : s === lit - 1
                ? '#0284C7'
                : 'rgba(15,23,42,0.82)';
            ctx.globalAlpha = 0.6 + (s / maxSegs) * 0.4;
            ctx.beginPath();
            ctx.roundRect(x, y, barW, segH, 1.1);
            ctx.fill();
          }
        }
        ctx.restore();
      } else {
        // liquid_minimal — Dynamic Island pure obsidian pearlescent voice bars + soft halo
        const slotW = (width - 10) / sampleCount;
        const barW = Math.max(2.4, slotW * 0.5);
        const minBarH = 3.2;
        const maxBarH = height - 3;

        ctx.save();
        ctx.shadowBlur = 7;
        ctx.shadowColor = isRecovering ? 'rgba(245,158,11,0.55)' : 'rgba(255,255,255,0.45)';
        for (let i = 0; i < sampleCount; i += 1) {
          const v = vals[i];
          const barH = Math.max(minBarH, minBarH + v * (maxBarH - minBarH));
          const x = 5 + i * slotW + (slotW - barW) * 0.5;
          const y = (height - barH) * 0.5;
          ctx.fillStyle = isRecovering ? accentAmber : inkLight;
          ctx.globalAlpha = isActive ? Math.min(1, 0.72 + v * 0.3) : 0.7;
          ctx.beginPath();
          ctx.roundRect(x, y, barW, barH, barW * 0.5);
          ctx.fill();
        }
        ctx.restore();
      }

      ctx.restore();
      rafId = window.requestAnimationFrame(draw);
    };

    rafId = window.requestAnimationFrame(draw);
    return () => window.cancelAnimationFrame(rafId);
  }, [width, height, styleVariant]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: `${width}px`, height: `${height}px` }}
      className={`waveform-canvas ${className}`.trim()}
      aria-hidden="true"
    />
  );
}
