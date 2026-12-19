import { useState } from 'react';
import { Check, Copy, Mic, Square, X } from 'lucide-react';
import { HudDesignPicker } from '../../components/HudDesignPicker';
import { copyToClipboard, startDictation, stopDictation, cancelDictation } from '../../lib/tauri';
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
  onUpdateConfig: (next: AppConfig) => Promise<void>;
  onToast: (msg: string, kind?: 'info' | 'error') => void;
}

export function OverviewTab({
  config,
  keyPool,
  vault,
  hud,
  avgRttMs,
  onUpdateConfig,
  onToast,
}: OverviewTabProps) {
  const [copiedResult, setCopiedResult] = useState(false);

  const isListening = hud.status === 'listening' || hud.status === 'connecting';
  const isBusy = hud.status === 'processing' || hud.status === 'recovering';

  const totalWords = vault.reduce((acc, item) => acc + (item.wordCount || 0), 0);
  const totalDurationMs = vault.reduce((acc, item) => acc + (item.durationMs || 0), 0);
  const totalMinutes = (totalDurationMs / 60000).toFixed(1);
  const configuredSlots = keyPool.slots.filter((s) => s.hasKey && s.enabled);
  const healthySlots = configuredSlots.filter((s) => s.health === 'healthy');

  const liveText = (hud.finalText || hud.interimText).trim();

  const handleModeChange = async (mode: TranscriptionMode) => {
    if (mode === config.transcriptionMode) return;
    await onUpdateConfig({ ...config, transcriptionMode: mode });
  };

  const handleStartStop = async () => {
    if (isListening) {
      await stopDictation();
      return;
    }
    if (configuredSlots.length === 0) {
      onToast('Add an API key in API Key Pool first.', 'error');
      return;
    }
    await startDictation(null);
  };

  const handleCopyOutput = async () => {
    if (!liveText) return;
    await copyToClipboard(liveText);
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
              onClick={() => void cancelDictation()}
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

      {/* Minimal 4-Metric Bar */}
      <div className="metrics-bar metrics-clean">
        <div className="metric-cell">
          <span className="metric-label">Words</span>
          <span className="metric-value">{totalWords.toLocaleString()}</span>
        </div>
        <div className="metric-cell">
          <span className="metric-label">Avg RTT</span>
          <span className="metric-value mono">{avgRttMs != null ? `${avgRttMs} ms` : '—'}</span>
        </div>
        <div className="metric-cell">
          <span className="metric-label">Recordings</span>
          <span className="metric-value mono">
            {vault.length} / {totalMinutes}m
          </span>
        </div>
        <div className="metric-cell">
          <span className="metric-label">Active Keys</span>
          <span className="metric-value mono">{healthySlots.length} / 5</span>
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
              onClick={() => void handleModeChange('SMART')}
            >
              Smart
            </button>
            <button
              type="button"
              className={`segmented-btn ${config.transcriptionMode === 'VERBATIM' ? 'active' : ''}`}
              onClick={() => void handleModeChange('VERBATIM')}
            >
              Verbatim
            </button>
          </div>
        </div>

        <div className="compact-live-row">
          <div className="compact-live-box" aria-live="polite">
            {liveText ? (
              <span>{liveText}</span>
            ) : (
              <span className="compact-live-placeholder">
                {isListening ? 'Listening…' : 'Live transcript appears here…'}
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
