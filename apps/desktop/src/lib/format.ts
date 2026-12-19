import type { AppTheme } from './types';

export function applyDocumentTheme(theme: AppTheme): void {
  if (typeof document === 'undefined') return;
  document.documentElement.setAttribute('data-theme', theme);
}

export function formatTimerMmSs(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

export function formatDurationSeconds(ms: number): string {
  if (ms < 1000) return `${ms}ms`;
  const sec = ms / 1000;
  if (sec < 60) return `${sec.toFixed(1)}s`;
  const mins = Math.floor(sec / 60);
  const rem = Math.round(sec % 60);
  return `${mins}m ${rem}s`;
}

export function formatRelativeTime(iso: string): string {
  const t = new Date(iso).getTime();
  if (Number.isNaN(t)) return iso;
  const diffSec = Math.max(0, Math.floor((Date.now() - t) / 1000));
  if (diffSec < 45) return 'Just now';
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  return new Date(t).toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function resampleBars(bars: number[], targetCount = 24): number[] {
  if (!bars || bars.length === 0) {
    return new Array<number>(targetCount).fill(0.08);
  }
  if (bars.length === targetCount) {
    return bars.map((v) => Math.max(0.06, Math.min(1, v)));
  }
  const out: number[] = [];
  for (let i = 0; i < targetCount; i += 1) {
    const srcIdx = Math.min(bars.length - 1, Math.floor((i / targetCount) * bars.length));
    const v = bars[srcIdx] ?? 0;
    out.push(Math.max(0.06, Math.min(1, v)));
  }
  return out;
}

export function formatLanguageLabel(code: string | null | undefined): string {
  if (!code) return 'Auto';
  const normalized = code.toLowerCase();
  if (normalized.startsWith('bn')) return `বাংলা (${code})`;
  if (normalized.startsWith('en')) return `English (${code})`;
  return code;
}
