import type { VaultEntry } from './types';

export type VaultExportFormat = 'txt' | 'csv' | 'json';

function csvCell(value: string | number): string {
  let text = String(value);
  // A leading =, +, - or @ would run as a formula when the file is opened in Excel.
  if (typeof value === 'string' && /^[=+\-@\t\r]/.test(text)) text = `'${text}`;
  return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

function localStamp(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** Transcripts only. Audio stays in the recordings folder. */
export function buildVaultExport(entries: VaultEntry[], format: VaultExportFormat): string {
  if (format === 'json') {
    return JSON.stringify(
      entries.map((e) => ({
        createdAt: e.createdAt,
        app: e.targetApp,
        language: e.detectedLanguage,
        mode: e.mode,
        seconds: Math.round(e.durationMs / 100) / 10,
        transcript: e.transcript,
        audioFile: e.wavFilename,
      })),
      null,
      2
    );
  }
  if (format === 'csv') {
    const rows = entries.map((e) =>
      [
        localStamp(e.createdAt),
        e.targetApp ?? '',
        e.detectedLanguage ?? '',
        Math.round(e.durationMs / 100) / 10,
        e.transcript,
        e.wavFilename,
      ]
        .map(csvCell)
        .join(',')
    );
    // The byte order mark makes Excel read Bangla correctly.
    return `\uFEFF${['Date,App,Language,Seconds,Transcript,Audio file', ...rows].join('\r\n')}\r\n`;
  }
  return `${entries
    .map((e) => `${[localStamp(e.createdAt), e.targetApp].filter(Boolean).join(' · ')}\n${e.transcript}`)
    .join('\n\n')}\n`;
}

export function downloadTextFile(name: string, content: string, type: string): void {
  const url = URL.createObjectURL(new Blob([content], { type: `${type};charset=utf-8` }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  // The download reads the URL after this function returns.
  window.setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
