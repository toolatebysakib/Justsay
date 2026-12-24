import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from 'react';
import {
  Check,
  Columns2,
  Copy,
  FolderOpen,
  Pause,
  Play,
  RefreshCw,
  Search,
  Trash2,
  Volume2,
} from 'lucide-react';
import { ConfirmButton } from '../../components/ConfirmButton';
import { formatRelativeTime, formatTimerMmSs } from '../../lib/format';
import {
  compareVaultEntry,
  copyToClipboard,
  deleteVaultEntry,
  getAppIconsMap,
  getVaultAudioBase64,
  retranscribeVaultEntry,
  revealVaultEntryInExplorer,
} from '../../lib/tauri';
import { buildVaultExport, downloadTextFile, type VaultExportFormat } from '../../lib/vaultExport';
import type { ComparedText, VaultComparison, VaultEntry } from '../../lib/types';

interface VaultTabProps {
  vault: VaultEntry[];
  onVaultChange: Dispatch<SetStateAction<VaultEntry[]>>;
  onToast: (msg: string, kind?: 'info' | 'error') => void;
}

type VaultFilter = 'all' | 'bangla' | 'english' | 'recovered' | 'copied' | 'no_text';

const PAGE_SIZE = 60;

const EXPORT_TYPES: Record<VaultExportFormat, string> = {
  txt: 'text/plain',
  csv: 'text/csv',
  json: 'application/json',
};

/** Explains a recording that did not end up as text in the target app. */
function problemLabel(entry: VaultEntry): string | null {
  if (entry.insertionStatus === 'Failed') return 'Not pasted';
  if (entry.transcript.trim()) return null;
  if (entry.insertionStatus === 'Recovered') return 'Interrupted recording';
  if (entry.insertionStatus === 'NotTranscribed') return 'Not transcribed';
  return 'No text';
}

function normalizeProcessIconKey(targetApp: string | null): string | null {
  if (!targetApp) return null;
  const procPart = targetApp.split('—')[0]?.split('(')[0]?.trim() ?? '';
  if (!procPart) return null;
  const stripped = procPart.replace(/\.exe$/i, '').toLowerCase();
  const sanitized = stripped.replace(/[^a-z0-9_-]+/g, '_').replace(/^_+|_+$/g, '').slice(0, 48);
  return sanitized ? `proc_${sanitized}` : null;
}

function resolveRealAppIcon(
  entry: VaultEntry,
  iconMap: Record<string, string>
): string | null {
  if (entry.targetAppIcon && iconMap[entry.targetAppIcon]) {
    return iconMap[entry.targetAppIcon];
  }
  const procKey = normalizeProcessIconKey(entry.targetApp);
  if (procKey && iconMap[procKey]) {
    return iconMap[procKey];
  }
  return null;
}

function TargetAppIcon({
  entry,
  iconMap,
}: {
  entry: VaultEntry;
  iconMap: Record<string, string>;
}) {
  const title = entry.targetApp ?? 'App';
  const realIconUrl = resolveRealAppIcon(entry, iconMap);

  if (realIconUrl) {
    return (
      <span className="vault-app-icon real" title={title} aria-label={title}>
        <img
          className="vault-app-real-icon"
          src={realIconUrl}
          alt={title}
          title={title}
        />
      </span>
    );
  }

  const lower = (entry.targetApp ?? '').toLowerCase();

  // Branded vector fallback glyphs when running outside Windows or before icon is cached
  if (lower.includes('whatsapp')) {
    return (
      <span className="vault-app-icon whatsapp" title={title} aria-label={title}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12.04 2C6.58 2 2.13 6.45 2.13 11.91c0 1.75.46 3.45 1.32 4.95L2 22l5.25-1.38a9.87 9.87 0 0 0 4.79 1.22h.01c5.46 0 9.91-4.45 9.91-9.91 0-2.65-1.03-5.14-2.9-7.01A9.82 9.82 0 0 0 12.04 2zm5.77 14.12c-.24.68-1.42 1.3-1.95 1.38-.5.08-1.14.11-1.84-.12-.42-.14-.97-.32-1.67-.62-2.94-1.27-4.86-4.23-5.01-4.43-.15-.2-1.2-1.6-1.2-3.05 0-1.45.76-2.16 1.03-2.46.27-.29.59-.37.78-.37h.56c.18 0 .42-.07.66.5.24.58.83 2.02.9 2.16.07.15.12.32.02.52-.1.2-.15.32-.29.49-.15.17-.31.38-.44.51-.15.15-.3.31-.13.6.17.29.76 1.25 1.63 2.03 1.12 1 2.06 1.31 2.35 1.46.29.15.46.12.64-.07.17-.2.73-.86.93-1.15.2-.29.39-.24.66-.15.27.1 1.71.81 2 .95.29.15.49.22.56.34.08.13.08.71-.16 1.39z" />
        </svg>
      </span>
    );
  }
  if (lower.includes('instagram')) {
    return (
      <span className="vault-app-icon instagram" title={title} aria-label={title}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <rect x="3" y="3" width="18" height="18" rx="5" />
          <circle cx="12" cy="12" r="4" />
          <circle cx="17.5" cy="6.5" r="1" fill="currentColor" stroke="none" />
        </svg>
      </span>
    );
  }
  if (lower.includes('claude') || lower.includes('anthropic')) {
    return (
      <span className="vault-app-icon claude" title={title} aria-label={title}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 2.2l1.6 6.2 5.4-3.6-3.6 5.4 6.2 1.6-6.2 1.6 3.6 5.4-5.4-3.6L12 21.8l-1.6-6.2-5.4 3.6 3.6-5.4L2.4 12l6.2-1.6L5 5l5.4 3.6L12 2.2z" />
        </svg>
      </span>
    );
  }
  if (
    lower.includes('terminal') ||
    lower.includes('powershell') ||
    lower.includes('cmd') ||
    lower.includes('iterm')
  ) {
    return (
      <span className="vault-app-icon terminal" title={title} aria-label={title}>
        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M4 17l6-5-6-5" />
          <path d="M12 19h8" />
        </svg>
      </span>
    );
  }
  if (
    lower.includes('code') ||
    lower.includes('cursor') ||
    lower.includes('antigravity') ||
    lower.includes('zed')
  ) {
    return (
      <span className="vault-app-icon vscode" title={title} aria-label={title}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M17.5 2L9 9.7 4.2 6 2 7.2v9.6L4.2 18 9 14.3 17.5 22 22 19.8V4.2L17.5 2zm0 14.1L12.1 12l5.4-4.1v8.2z" />
        </svg>
      </span>
    );
  }
  if (
    lower.includes('chrome') ||
    lower.includes('edge') ||
    lower.includes('firefox') ||
    lower.includes('brave') ||
    lower.includes('browser')
  ) {
    return (
      <span className="vault-app-icon browser" title={title} aria-label={title}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
          <circle cx="12" cy="12" r="9" />
          <circle cx="12" cy="12" r="3.5" />
          <path d="M12 8.5h8.2M8.97 13.75L4.88 6.65M15.03 13.75L10.94 20.85" />
        </svg>
      </span>
    );
  }

  return (
    <span className="vault-app-icon" title={title} aria-label={title}>
      <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="3" y="4" width="18" height="16" rx="3" />
        <path d="M3 9h18" />
      </svg>
    </span>
  );
}

function highlightMatch(text: string, query: string) {
  const q = query.trim();
  if (!q) return text;
  const escaped = q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const parts = text.split(new RegExp(`(${escaped})`, 'gi'));
  return parts.map((part, i) =>
    part.toLowerCase() === q.toLowerCase() ? <mark key={i}>{part}</mark> : part
  );
}

function ComparedColumn({ item }: { item: ComparedText }) {
  return (
    <div className="compare-column">
      <h4>
        {item.name} <span>{(item.elapsedMs / 1000).toFixed(1)} s</span>
      </h4>
      <p className={item.error ? 'compare-error' : ''}>{item.error ?? (item.text || 'No text')}</p>
    </div>
  );
}

function Comparison({ result }: { result: VaultComparison | null }) {
  if (!result) {
    return (
      <p className="setting-hint" role="status">
        Running this recording through the old and the new method…
      </p>
    );
  }
  return (
    <div className="compare" role="region" aria-label="Comparison with version 2.4.0">
      <div className="compare-row">
        {result.transcripts.map((item) => (
          <ComparedColumn key={item.name} item={item} />
        ))}
      </div>
      {result.translations.length > 0 && (
        <div className="compare-row">
          {result.translations.map((item) => (
            <ComparedColumn key={item.name} item={item} />
          ))}
        </div>
      )}
      <p className="setting-hint">The saved transcript was not changed.</p>
    </div>
  );
}

export function VaultTab({ vault, onVaultChange, onToast }: VaultTabProps) {
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<VaultFilter>('all');
  const [visibleCount, setVisibleCount] = useState(PAGE_SIZE);
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [playingId, setPlayingId] = useState<string | null>(null);
  const [loadingAudioId, setLoadingAudioId] = useState<string | null>(null);
  const [retranscribingId, setRetranscribingId] = useState<string | null>(null);
  const [comparison, setComparison] = useState<{ id: string; result: VaultComparison | null } | null>(
    null
  );
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [appIconsMap, setAppIconsMap] = useState<Record<string, string>>({});
  const [progressById, setProgressById] = useState<
    Record<string, { currentMs: number; totalMs: number }>
  >({});

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const audioCacheRef = useRef<Map<string, string>>(new Map());

  useEffect(() => {
    let mounted = true;
    void getAppIconsMap().then((map) => {
      if (mounted && map) {
        setAppIconsMap(map);
      }
    });
    return () => {
      mounted = false;
    };
  }, [vault.length]);

  useEffect(() => {
    const cache = audioCacheRef.current;
    return () => {
      if (audioRef.current) {
        audioRef.current.pause();
        audioRef.current = null;
      }
      cache.forEach((url) => URL.revokeObjectURL(url));
      cache.clear();
    };
  }, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return vault.filter((entry) => {
      if (filter === 'bangla' && !(entry.detectedLanguage || '').toLowerCase().startsWith('bn')) {
        return false;
      }
      if (filter === 'english' && !(entry.detectedLanguage || '').toLowerCase().startsWith('en')) {
        return false;
      }
      if (filter === 'recovered' && !entry.sessionRecovered) {
        return false;
      }
      if (filter === 'copied' && !entry.insertionStatus.toLowerCase().includes('cop')) {
        return false;
      }
      if (filter === 'no_text' && entry.transcript.trim()) {
        return false;
      }
      if (!q) return true;
      return (
        entry.transcript.toLowerCase().includes(q) ||
        (entry.targetApp || '').toLowerCase().includes(q) ||
        (entry.detectedLanguage || '').toLowerCase().includes(q)
      );
    });
  }, [vault, query, filter]);

  useEffect(() => setVisibleCount(PAGE_SIZE), [query, filter]);

  const exportable = filtered.filter((entry) => entry.transcript.trim());

  const handleExport = (format: VaultExportFormat) => {
    const day = new Date().toISOString().slice(0, 10);
    downloadTextFile(
      `justsay-transcripts-${day}.${format}`,
      buildVaultExport(exportable, format),
      EXPORT_TYPES[format]
    );
    onToast(`Exported ${exportable.length} transcript${exportable.length === 1 ? '' : 's'}`);
  };

  const handleTogglePlay = async (entry: VaultEntry) => {
    if (playingId === entry.id && audioRef.current) {
      audioRef.current.pause();
      setPlayingId(null);
      return;
    }

    if (audioRef.current) {
      audioRef.current.pause();
      setPlayingId(null);
    }

    setLoadingAudioId(entry.id);
    try {
      let url = audioCacheRef.current.get(entry.id);
      if (!url) {
        const payload = await getVaultAudioBase64(entry.id);
        const commaIdx = payload.indexOf(',');
        const cleanB64 = (
          payload.startsWith('data:') && commaIdx >= 0 ? payload.slice(commaIdx + 1) : payload
        ).replace(/\s+/g, '');
        const raw = atob(cleanB64);
        const bytes = new Uint8Array(raw.length);
        for (let i = 0; i < raw.length; i += 1) {
          bytes[i] = raw.charCodeAt(i);
        }
        const blob = new Blob([bytes], { type: 'audio/wav' });
        url = URL.createObjectURL(blob);
        audioCacheRef.current.set(entry.id, url);
      }

      const audio = new Audio(url);
      audioRef.current = audio;

      audio.ontimeupdate = () => {
        setProgressById((prev) => ({
          ...prev,
          [entry.id]: {
            currentMs: Math.round(audio.currentTime * 1000),
            totalMs: Number.isFinite(audio.duration)
              ? Math.round(audio.duration * 1000)
              : entry.durationMs,
          },
        }));
      };

      audio.onended = () => {
        setPlayingId(null);
        setProgressById((prev) => ({
          ...prev,
          [entry.id]: { currentMs: 0, totalMs: entry.durationMs },
        }));
      };

      await audio.play();
      setPlayingId(entry.id);
    } catch (err) {
      onToast(
        `Unable to play WAV audio: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    } finally {
      setLoadingAudioId(null);
    }
  };

  const handleScrub = (entry: VaultEntry, ratio: number) => {
    if (playingId !== entry.id || !audioRef.current) return;
    const duration = Number.isFinite(audioRef.current.duration)
      ? audioRef.current.duration
      : entry.durationMs / 1000;
    audioRef.current.currentTime = Math.max(0, Math.min(duration, duration * ratio));
  };

  const handleCopy = async (entry: VaultEntry) => {
    try {
      await copyToClipboard(entry.transcript);
    } catch (err) {
      onToast(`Copy failed: ${err instanceof Error ? err.message : String(err)}`, 'error');
      return;
    }
    setCopiedId(entry.id);
    window.setTimeout(() => setCopiedId((cur) => (cur === entry.id ? null : cur)), 1600);
  };

  const handleRetranscribe = async (entry: VaultEntry) => {
    setRetranscribingId(entry.id);
    try {
      const updated = await retranscribeVaultEntry(entry.id);
      onVaultChange((prev) => prev.map((v) => (v.id === entry.id ? updated : v)));
      if (updated.transcript.trim()) onToast('Transcript updated');
      else onToast('No speech found in this recording', 'error');
    } catch (err) {
      onToast(
        `Re-transcribe failed: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    } finally {
      setRetranscribingId(null);
    }
  };

  const handleCompare = async (entry: VaultEntry) => {
    if (comparison?.id === entry.id) {
      if (comparison.result) setComparison(null);
      return;
    }
    setComparison({ id: entry.id, result: null });
    try {
      const result = await compareVaultEntry(entry.id, true);
      setComparison((cur) => (cur?.id === entry.id ? { id: entry.id, result } : cur));
    } catch (err) {
      setComparison((cur) => (cur?.id === entry.id ? null : cur));
      onToast(`Comparison failed: ${err instanceof Error ? err.message : String(err)}`, 'error');
    }
  };

  const handleDelete = async (entry: VaultEntry) => {
    setDeletingId(entry.id);
    try {
      if (playingId === entry.id && audioRef.current) {
        audioRef.current.pause();
        setPlayingId(null);
      }
      await deleteVaultEntry(entry.id);
      const cached = audioCacheRef.current.get(entry.id);
      if (cached) {
        URL.revokeObjectURL(cached);
        audioCacheRef.current.delete(entry.id);
      }
      onVaultChange((prev) => prev.filter((v) => v.id !== entry.id));
    } catch (err) {
      onToast(
        `Delete failed: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    } finally {
      setDeletingId(null);
    }
  };

  const toggleExpand = (id: string) => {
    setExpandedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  return (
    <div className="studio-container">
      <div className="page-header">
        <h1 className="page-title">Audio Vault</h1>
        <select
          className="select export-select"
          value=""
          disabled={exportable.length === 0}
          aria-label={`Export ${exportable.length} shown transcripts`}
          title="Exports the transcripts shown below. Audio files stay in the recordings folder."
          onChange={(e) => handleExport(e.target.value as VaultExportFormat)}
        >
          <option value="" disabled>
            Export {exportable.length} as…
          </option>
          <option value="txt">Text (.txt)</option>
          <option value="csv">Spreadsheet (.csv)</option>
          <option value="json">JSON (.json)</option>
        </select>
      </div>

      {/* Search & Filter Toolbar */}
      <div className="search-toolbar">
        <div className="search-input-wrap">
          <Search size={15} strokeWidth={1.9} className="search-input-icon" />
          <input
            type="search"
            className="input"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search transcripts…"
            aria-label="Search Audio Vault"
          />
        </div>

        <div className="segmented" role="group" aria-label="Filter vault entries">
          {(
            [
              ['all', 'All'],
              ['bangla', 'Bangla'],
              ['english', 'English'],
              ['recovered', 'Recovered'],
              ['copied', 'Copied'],
              ['no_text', 'No text'],
            ] as [VaultFilter, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className={`segmented-btn ${filter === id ? 'active' : ''}`}
              aria-pressed={filter === id}
              onClick={() => setFilter(id)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {/* Compact Timeline Cards */}
      {filtered.length === 0 ? (
        <div className="card" style={{ textAlign: 'center', padding: '36px 20px' }}>
          <Volume2 size={24} strokeWidth={1.7} color="var(--ink-tertiary)" style={{ marginBottom: 8 }} />
          {vault.length === 0 ? (
            <>
              <div className="empty-title">No recordings yet</div>
              <p className="empty-text">Hold your push-to-talk key and speak. Every dictation is listed here.</p>
            </>
          ) : (
            <>
              <div className="empty-title">Nothing matches</div>
              <p className="empty-text">
                {vault.length} recording{vault.length === 1 ? '' : 's'} hidden by the search or filter.
              </p>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  setQuery('');
                  setFilter('all');
                }}
              >
                Show all
              </button>
            </>
          )}
        </div>
      ) : (
        <div className="vault-list">
          {filtered.slice(0, visibleCount).map((entry) => {
            const isPlaying = playingId === entry.id;
            const isLoadingAudio = loadingAudioId === entry.id;
            const prog = progressById[entry.id];
            const totalMs = prog?.totalMs || entry.durationMs || 1;
            const currentMs = prog?.currentMs || 0;
            const pct = Math.min(100, Math.round((currentMs / Math.max(1, totalMs)) * 100));
            const isExpanded = Boolean(expandedIds[entry.id]);
            const problem = problemLabel(entry);
            const hasText = Boolean(entry.transcript.trim());

            return (
              <article key={entry.id} className="vault-card compact-vault-card">
                <div className="vault-card-top">
                  <div className="vault-badges">
                    <TargetAppIcon entry={entry} iconMap={appIconsMap} />
                    <span className="vault-mode-chip">
                      {entry.mode === 'SMART' ? 'Tidied up' : 'As spoken'}
                    </span>
                    {problem && <span className="badge badge-amber">{problem}</span>}
                  </div>

                  <span className="vault-time" title={entry.createdAt}>
                    {formatRelativeTime(entry.createdAt)}
                  </span>
                </div>

                {hasText ? (
                  <button
                    type="button"
                    className={`vault-transcript ${isExpanded ? 'expanded' : 'clamped'}`}
                    aria-expanded={isExpanded}
                    onClick={() => {
                      // Selecting text to copy a part of it is not a click.
                      if (!window.getSelection()?.toString()) toggleExpand(entry.id);
                    }}
                    title={isExpanded ? 'Click to collapse' : 'Click to expand full text'}
                  >
                    {highlightMatch(entry.transcript, query)}
                  </button>
                ) : (
                  <p className="vault-no-text">
                    The audio is saved. Press Re-transcribe to turn it into text.
                  </p>
                )}

                <div className="vault-player-row">
                  <div className="wav-player">
                    <button
                      type="button"
                      className="wav-play-btn"
                      onClick={() => void handleTogglePlay(entry)}
                      aria-label={isPlaying ? 'Pause' : 'Play'}
                      disabled={isLoadingAudio}
                    >
                      {isLoadingAudio ? (
                        <RefreshCw size={12} className="spin" />
                      ) : isPlaying ? (
                        <Pause size={12} fill="currentColor" />
                      ) : (
                        <Play size={12} fill="currentColor" style={{ marginLeft: 1 }} />
                      )}
                    </button>

                    <div
                      className="wav-scrubber"
                      role="slider"
                      aria-label="Audio playback progress"
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={pct}
                      aria-valuetext={`${formatTimerMmSs(currentMs)} of ${formatTimerMmSs(totalMs)}`}
                      aria-disabled={!isPlaying}
                      tabIndex={isPlaying ? 0 : -1}
                      onKeyDown={(e) => {
                        const step = e.key === 'ArrowRight' ? 0.05 : e.key === 'ArrowLeft' ? -0.05 : 0;
                        if (!step) return;
                        e.preventDefault();
                        handleScrub(entry, currentMs / Math.max(1, totalMs) + step);
                      }}
                      onClick={(e) => {
                        const rect = e.currentTarget.getBoundingClientRect();
                        const ratio = (e.clientX - rect.left) / Math.max(1, rect.width);
                        handleScrub(entry, ratio);
                      }}
                    >
                      <div className="wav-scrubber-fill" style={{ width: `${pct}%` }} />
                    </div>

                    <span className="wav-time">
                      {formatTimerMmSs(isPlaying ? currentMs : entry.durationMs)}
                    </span>
                  </div>

                  <div className="vault-actions">
                    <button
                      type="button"
                      className="btn btn-icon"
                      onClick={() => void handleCopy(entry)}
                      disabled={!hasText}
                      title="Copy transcript"
                      aria-label="Copy transcript"
                    >
                      {copiedId === entry.id ? (
                        <Check size={14} strokeWidth={2.2} color="var(--accent-emerald)" />
                      ) : (
                        <Copy size={14} strokeWidth={1.85} />
                      )}
                    </button>

                    <button
                      type="button"
                      className="btn btn-icon"
                      onClick={() =>
                        void revealVaultEntryInExplorer(entry.id).catch((err) =>
                          onToast(String(err), 'error')
                        )
                      }
                      title="Show in Explorer"
                      aria-label="Show in Explorer"
                    >
                      <FolderOpen size={14} strokeWidth={1.85} />
                    </button>

                    <button
                      type="button"
                      className="btn btn-icon"
                      onClick={() => void handleRetranscribe(entry)}
                      disabled={retranscribingId === entry.id}
                      title="Re-transcribe"
                      aria-label="Re-transcribe"
                    >
                      <RefreshCw
                        size={14}
                        strokeWidth={1.85}
                        className={retranscribingId === entry.id ? 'spin' : ''}
                      />
                    </button>

                    <button
                      type="button"
                      className="btn btn-icon"
                      onClick={() => void handleCompare(entry)}
                      disabled={comparison !== null && comparison.result === null}
                      aria-expanded={comparison?.id === entry.id}
                      title="Compare with version 2.4.0. Uses up to 4 requests of your keys."
                      aria-label="Compare with version 2.4.0"
                    >
                      <Columns2 size={14} strokeWidth={1.85} />
                    </button>

                    <ConfirmButton
                      label="recording"
                      confirmText="Delete"
                      className="btn btn-icon btn-icon-danger"
                      disabled={deletingId === entry.id}
                      onConfirm={() => void handleDelete(entry)}
                    >
                      <Trash2 size={14} strokeWidth={1.85} />
                    </ConfirmButton>
                  </div>
                </div>
                {comparison?.id === entry.id && <Comparison result={comparison.result} />}
              </article>
            );
          })}
          {filtered.length > visibleCount && (
            <button
              type="button"
              className="btn"
              onClick={() => setVisibleCount((n) => n + PAGE_SIZE)}
            >
              Show {Math.min(PAGE_SIZE, filtered.length - visibleCount)} more of {filtered.length}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
