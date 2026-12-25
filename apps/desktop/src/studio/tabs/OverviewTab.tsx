import { useState } from 'react';
import { Check, Copy, Mic, RotateCw, Square, X } from 'lucide-react';
import { HudDesignPicker } from '../../components/HudDesignPicker';
import {
  cancelDictation,
  copyToClipboard,
  retranscribeVaultEntry,
  startDictation,
  stopDictation,
} from '../../lib/tauri';
import type {
  ApiKeyPoolSnapshot,
  AppConfig,
  HudState,
  TranscriptionMode,
  VaultEntry,
} from '../../lib/types';

interface OverviewTabProps {
  config: AppConfig;
  keyPool: ApiKeyPoolSnapshot;
  vault: VaultEntry[];
  hud: HudState;
  avgRttMs: number | null;
  onVaultChange: React.Dispatch<React.SetStateAction<VaultEntry[]>>;
  onUpdateConfig: (next: AppConfig) => Promise<boolean>;
  onToast: (msg: string, kind?: 'info' | 'error') => void;
}

export function OverviewTab({
  config,
  keyPool,
  vault,
  hud,
  avgRttMs,
  onVaultChange,
  onUpdateConfig,
  onToast,
}: OverviewTabProps) {
  const [copiedResult, setCopiedResult] = useState(false);

  const [retrying, setRetrying] = useState(false);

  // While the connection recovers the microphone is still on, so it must stay possible to stop.
  const isListening = ['listening', 'connecting', 'recovering'].includes(hud.status);
  const isBusy = hud.status === 'processing';

  const totalWords = vault.reduce((acc, item) => acc + (item.wordCount || 0), 0);
  const totalDurationMs = vault.reduce((acc, item) => acc + (item.durationMs || 0), 0);
  const totalMinutes = (totalDurationMs / 60000).toFixed(1);
  const configuredSlots = keyPool.slots.filter((s) => s.hasKey && s.enabled);
  const healthySlots = configuredSlots.filter((s) => s.health === 'healthy');

  const last = vault.reduce<VaultEntry | null>(
    (newest, entry) => (!newest || entry.createdAt > newest.createdAt ? entry : newest),
    null
  );
  const lastFailed = last !== null && !last.transcript.trim() && last.insertionStatus !== 'Empty';
  const resetsAt = keyPool.finalPassResetsAt ?? 0;
  const resetTime =
    config.finalPassEnabled !== false && resetsAt > Date.now()
      ? new Date(resetsAt).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
      : null;

  const handleRetry = async () => {
    if (!last) return;
    setRetrying(true);
    try {
      const updated = await retranscribeVaultEntry(last.id);
      onVaultChange((prev) => prev.map((v) => (v.id === updated.id ? updated : v)));
      if (!updated.transcript.trim()) {
        onToast('No speech found in this recording', 'error');
        return;
      }
      await copyToClipboard(updated.transcript);
      onToast('New text copied. Paste it with Ctrl+V.');
    } catch (err) {
      onToast(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setRetrying(false);
    }
  };

  const liveText = (hud.finalText || hud.interimText).trim();

  const handleModeChange = async (mode: TranscriptionMode) => {
    if (mode === config.transcriptionMode) return;
    await onUpdateConfig({ ...config, transcriptionMode: mode });
  };

  const handleStartStop = async () => {
    if (!isListening && configuredSlots.length === 0) {
      onToast('Add an API key in API Key Pool first.', 'error');
      return;
    }
    try {
      await (isListening ? stopDictation() : startDictation(null));
    } catch (err) {
      onToast(err instanceof Error ? err.message : String(err), 'error');
    }
  };

  const handleCopyOutput = async () => {
    if (!liveText) return;
    try {
      await copyToClipboard(liveText);
    } catch (err) {
      onToast(err instanceof Error ? err.message : String(err), 'error');
      return;
    }
    setCopiedResult(true);
    window.setTimeout(() => setCopiedResult(false), 1600);
  };

  return (
    <div className="studio-container">
      <div className="page-header">
        <h1 className="page-title">Overview</h1>
        <div className="header-actions">
          {isListening && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void cancelDictation().catch(() => undefined)}
              aria-label="Cancel dictation"
            >
              <X size={14} />
            </button>
          )}
          <button
            type="button"
            className={`btn btn-sm ${isListening ? 'btn-vermilion' : 'btn-primary'}`}
            onClick={() => void handleStartStop()}
            disabled={isBusy}
          >
            {isListening ? (
              <>
                <Square size={12} fill="currentColor" />
                Stop
              </>
            ) : (
              <>
                <Mic size={14} />
                Dictate
              </>
            )}
          </button>
        </div>
      </div>

      {resetTime && (
        <div className="info-banner" role="status">
          <div>
            <div className="info-banner-title">Your keys reached Google&apos;s limit for the careful check</div>
            <div className="info-banner-body">
              Dictation still works with the live text, which makes more mistakes. The careful check returns
              at about {resetTime}.
            </div>
          </div>
        </div>
      )}

      {last && (
        <section className={`card card-compact last-recording ${lastFailed ? 'has-problem' : ''}`}>
          <div className="last-recording-text">
            <h2 className="card-title">Last recording</h2>
            <p>{last.transcript.trim() || 'No text yet. The recording is saved, so you can try again.'}</p>
          </div>
          <button
            type="button"
            className={`btn btn-sm ${lastFailed ? 'btn-primary' : ''}`}
            disabled={retrying || isListening || isBusy}
            onClick={() => void handleRetry()}
          >
            <RotateCw size={13} className={retrying ? 'spin' : ''} />
            {retrying ? 'Trying…' : 'Try again and copy'}
          </button>
        </section>
      )}

      {/* Minimal 4-Metric Bar */}
      <div className="metrics-bar metrics-clean">
        <div className="metric-cell">
          <span className="metric-label">Words</span>
          <span className="metric-value">{totalWords.toLocaleString()}</span>
        </div>
        <div className="metric-cell">
          <span className="metric-label">Response Time</span>
          <span className="metric-value mono">{avgRttMs != null ? `${avgRttMs} ms` : '—'}</span>
        </div>
        <div className="metric-cell">
          <span className="metric-label">Recordings</span>
          <span className="metric-value mono">
            {vault.length} / {totalMinutes}m
          </span>
        </div>
        <div className="metric-cell">
          <span className="metric-label">Working Keys</span>
          <span className="metric-value mono">{healthySlots.length} / {configuredSlots.length}</span>
        </div>
      </div>

      {/* Compact Live Pad */}
      <section className="card card-compact">
        <div className="card-header" style={{ marginBottom: 10 }}>
          <h2 className="card-title">Live Pad</h2>
          <div className="segmented" role="group" aria-label="Transcription Mode">
            <button
              type="button"
              className={`segmented-btn ${config.transcriptionMode === 'SMART' ? 'active' : ''}`}
              aria-pressed={config.transcriptionMode === 'SMART'}
              onClick={() => void handleModeChange('SMART')}
            >
              Tidy up
            </button>
            <button
              type="button"
              className={`segmented-btn ${config.transcriptionMode === 'VERBATIM' ? 'active' : ''}`}
              aria-pressed={config.transcriptionMode === 'VERBATIM'}
              onClick={() => void handleModeChange('VERBATIM')}
            >
              As spoken
            </button>
          </div>
        </div>

        <div className="compact-live-row">
          <div className="compact-live-box" aria-live="polite">
            {liveText ? (
              <span>{liveText}</span>
            ) : (
              <span className="compact-live-placeholder">
                {hud.status === 'error' && hud.message
                  ? hud.message
                  : isListening
                    ? 'Listening…'
                    : 'Live transcript appears here…'}
              </span>
            )}
          </div>
          <button
            type="button"
            className="btn btn-icon"
            onClick={() => void handleCopyOutput()}
            disabled={!liveText}
            title="Copy transcript"
            aria-label="Copy transcript"
          >
            {copiedResult ? <Check size={15} color="var(--accent-emerald)" /> : <Copy size={15} />}
          </button>
        </div>
      </section>

      {/* Rapid 12 Liquid Glass Pill Design Selector */}
      <section className="card card-compact">
        <div className="card-header" style={{ marginBottom: 10 }}>
          <h2 className="card-title">Pill Design</h2>
        </div>
        <HudDesignPicker
          value={config.hudStyle}
          onSelect={(hudStyle) => void onUpdateConfig({ ...config, hudStyle })}
        />
      </section>

      {/* Minimal Shortcuts & System Strip */}
      <div className="mini-summary-bar">
        <div className="mini-summary-group">
          <span>
            Push-to-Talk <kbd className="kbd">{config.pushToTalkShortcut}</kbd>
          </span>
          <span>
            Hands-Free <kbd className="kbd">{config.toggleShortcut}</kbd>
          </span>
          {config.translateShortcut !== '' && (
            <span>
              Translate <kbd className="kbd">{config.translateShortcut ?? 'Left Alt'}</kbd>
            </span>
          )}
          <span>
            Cancel <kbd className="kbd">Esc</kbd>
          </span>
        </div>
        <div className="mini-summary-group">
          <span className="badge badge-mono">
            Startup: {config.launchAtStartup ? 'On' : 'Off'}
          </span>
          <span className="badge badge-mono">
            Vault: {config.audioVaultRetentionDays === 0 ? 'Forever' : `${config.audioVaultRetentionDays}d`}
          </span>
        </div>
      </div>
    </div>
  );
}
