import { useEffect, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  Eye,
  EyeOff,
  HelpCircle,
  RefreshCw,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import {
  clearApiKey,
  openExternalUrl,
  setApiKey,
  testAllApiKeys,
  testApiKeySlot,
} from '../../lib/tauri';
import type { ApiKeyPoolSnapshot, ApiKeyPublicInfo } from '../../lib/types';

interface KeyPoolTabProps {
  keyPool: ApiKeyPoolSnapshot;
  onKeysChange: (next: ApiKeyPoolSnapshot) => void;
  onRefresh: () => Promise<void>;
  onToast: (msg: string, kind?: 'info' | 'error') => void;
}

export function KeyPoolTab({ keyPool, onKeysChange, onRefresh, onToast }: KeyPoolTabProps) {
  const [draftKeys, setDraftKeys] = useState<Record<number, string>>({});
  const [revealedSlots, setRevealedSlots] = useState<Record<number, boolean>>({});
  const [expandedDetails, setExpandedDetails] = useState<Record<number, boolean>>({});
  const [testingSlot, setTestingSlot] = useState<number | null>(null);
  const [testingAll, setTestingAll] = useState(false);
  const [savingSlot, setSavingSlot] = useState<number | null>(null);
  const [localCooldowns, setLocalCooldowns] = useState<Record<number, number>>({});
  const [showGuide, setShowGuide] = useState<boolean>(
    () => !keyPool.slots.some((s) => s.hasKey)
  );

  useEffect(() => {
    const next: Record<number, number> = {};
    keyPool.slots.forEach((s) => {
      next[s.slot] = s.cooldownRemainingSecs;
    });
    setLocalCooldowns(next);
  }, [keyPool.slots]);

  useEffect(() => {
    const id = window.setInterval(() => {
      setLocalCooldowns((prev) => {
        let changed = false;
        const copy = { ...prev };
        for (const k of Object.keys(copy)) {
          const num = Number(k);
          if (copy[num] > 0) {
            copy[num] = copy[num] - 1;
            changed = true;
          }
        }
        return changed ? copy : prev;
      });
    }, 1000);
    return () => window.clearInterval(id);
  }, []);

  const slots = keyPool.slots.length
    ? keyPool.slots
    : ([1, 2, 3, 4, 5].map((slot) => ({
        slot,
        label: `Key ${slot}`,
        maskedKey: '',
        keyFormat: 'Empty',
        hasKey: false,
        enabled: true,
        health: 'untested',
        latencyEmaMs: null,
        successCount: 0,
        errorCount: 0,
        cooldownRemainingSecs: 0,
        lastUsedAt: null,
        lastTestedAt: null,
        lastError: null,
      })) as ApiKeyPublicInfo[]);

  const configuredCount = slots.filter((s) => s.hasKey && s.enabled).length;

  const handleSaveSlotKey = async (slotInfo: ApiKeyPublicInfo) => {
    const draft = (draftKeys[slotInfo.slot] ?? '').trim();
    if (!draft) return;

    setSavingSlot(slotInfo.slot);
    try {
      const updated = await setApiKey(slotInfo.slot, draft, `Key ${slotInfo.slot}`, true);
      onKeysChange(updated);
      setDraftKeys((prev) => ({ ...prev, [slotInfo.slot]: '' }));
      setRevealedSlots((prev) => ({ ...prev, [slotInfo.slot]: false }));

      // Automatically verify newly pasted key cleanly
      setTestingSlot(slotInfo.slot);
      try {
        await testApiKeySlot(slotInfo.slot);
        await onRefresh();
      } finally {
        setTestingSlot(null);
      }
    } catch (err) {
      onToast(
        `Key ${slotInfo.slot} failed: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    } finally {
      setSavingSlot(null);
    }
  };

  const handleToggleEnabled = async (slotInfo: ApiKeyPublicInfo) => {
    try {
      const updated = await setApiKey(
        slotInfo.slot,
        null,
        slotInfo.label,
        !slotInfo.enabled
      );
      onKeysChange(updated);
    } catch (err) {
      onToast(
        `Could not toggle Key ${slotInfo.slot}: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    }
  };

  const handleClearSlot = async (slot: number) => {
    try {
      const updated = await clearApiKey(slot);
      onKeysChange(updated);
      setDraftKeys((prev) => ({ ...prev, [slot]: '' }));
      setExpandedDetails((prev) => ({ ...prev, [slot]: false }));
    } catch (err) {
      onToast(`Clear failed: ${err instanceof Error ? err.message : String(err)}`, 'error');
    }
  };

  const handleTestSlot = async (slot: number) => {
    setTestingSlot(slot);
    try {
      const res = await testApiKeySlot(slot);
      await onRefresh();
      if (!res.ok) {
        onToast(`Key ${slot}: ${res.message}`, 'error');
      }
    } catch (err) {
      onToast(`Test error: ${err instanceof Error ? err.message : String(err)}`, 'error');
    } finally {
      setTestingSlot(null);
    }
  };

  const handleTestAll = async () => {
    if (configuredCount === 0) {
      onToast('Paste at least one API key first.', 'error');
      return;
    }
    setTestingAll(true);
    try {
      const results = await testAllApiKeys();
      await onRefresh();
      const okCount = results.filter((r) => r.ok).length;
      if (okCount === 0) {
        onToast('No healthy keys responded', 'error');
      }
    } catch (err) {
      onToast(`Test failed: ${err instanceof Error ? err.message : String(err)}`, 'error');
    } finally {
      setTestingAll(false);
    }
  };

  return (
    <div className="studio-container">
      <div className="page-header">
        <h1 className="page-title">API Keys</h1>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => void openExternalUrl('https://aistudio.google.com/apikey')}
            title="Open Google AI Studio API Keys"
          >
            <ExternalLink size={13} />
            Get API Key
          </button>
          <button
            type="button"
            className="btn btn-icon"
            onClick={() => setShowGuide((v) => !v)}
            title="Quick start guide"
            aria-label="Quick start guide"
          >
            <HelpCircle size={15} />
          </button>
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={() => void handleTestAll()}
            disabled={testingAll || configuredCount === 0}
          >
            <Zap size={13} className={testingAll ? 'spin' : ''} />
            {testingAll ? 'Testing…' : 'Test All'}
          </button>
        </div>
      </div>

      {showGuide && (
        <section
          style={{
            marginBottom: 14,
            padding: '14px 16px',
            borderRadius: 12,
            border: '1px solid var(--border-subtle)',
            background: 'var(--bg-elevated)',
            position: 'relative',
          }}
        >
          <button
            type="button"
            className="btn btn-icon"
            onClick={() => setShowGuide(false)}
            aria-label="Close guide"
            style={{ position: 'absolute', top: 10, right: 10 }}
          >
            <X size={14} />
          </button>
          <div style={{ fontSize: 13, fontWeight: 700, marginBottom: 8 }}>
            Quick Setup (Free Google AI Studio Key)
          </div>
          <ol
            style={{
              margin: 0,
              paddingLeft: 18,
              fontSize: 12.5,
              lineHeight: 1.65,
              color: 'var(--ink-secondary)',
            }}
          >
            <li>
              Click <strong>Get API Key</strong> above to open Google AI Studio.
            </li>
            <li>
              Create a free key, copy it, and paste it into <strong>Key 1</strong> (add backup keys 2–5 anytime).
            </li>
            <li>
              Hold <strong>Right Alt</strong> to dictate — or press <strong>Right Ctrl + Right Alt</strong> for hands-free mode.
            </li>
          </ol>
        </section>
      )}

      {/* 5 Minimal Key Cards */}
      <div className="slots-list">
        {slots.map((slot) => {
          const draftKey = draftKeys[slot.slot] ?? '';
          const isRevealed = Boolean(revealedSlots[slot.slot]);
          const isTesting = testingSlot === slot.slot;
          const isSaving = savingSlot === slot.slot;
          const cooldownSecs = localCooldowns[slot.slot] ?? slot.cooldownRemainingSecs;
          const isExpanded = Boolean(expandedDetails[slot.slot]);
          const hasDetails = Boolean(
            slot.lastError || slot.latencyEmaMs != null || cooldownSecs > 0
          );

          const cardStateClass = !slot.hasKey || !slot.enabled
            ? 'state-neutral'
            : slot.health === 'healthy'
              ? 'state-healthy'
              : slot.health === 'invalid' || slot.health === 'cooldown'
                ? 'state-error'
                : 'state-neutral';

          return (
            <section key={slot.slot} className={`slot-card slot-compact ${cardStateClass}`}>
              <div className="slot-inline-row">
                <span className="slot-key-title">Key {slot.slot}</span>

                {slot.hasKey ? (
                  <div className="key-input-group">
                    <input
                      type="text"
                      className="input input-mono input-locked"
                      value={slot.maskedKey}
                      readOnly
                      disabled
                      aria-label={`Saved Key ${slot.slot}`}
                    />
                  </div>
                ) : (
                  <div className="key-input-group">
                    <input
                      type={isRevealed ? 'text' : 'password'}
                      className="input input-mono"
                      style={{ paddingRight: 34 }}
                      value={draftKey}
                      onChange={(e) =>
                        setDraftKeys((prev) => ({
                          ...prev,
                          [slot.slot]: e.target.value,
                        }))
                      }
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' && draftKey.trim()) {
                          void handleSaveSlotKey(slot);
                        }
                      }}
                      placeholder="Paste AI Studio key…"
                      aria-label={`Key ${slot.slot} input`}
                    />
                    <button
                      type="button"
                      className="key-visibility-btn"
                      onClick={() =>
                        setRevealedSlots((prev) => ({
                          ...prev,
                          [slot.slot]: !prev[slot.slot],
                        }))
                      }
                      aria-label={isRevealed ? 'Hide key' : 'Show key'}
                    >
                      {isRevealed ? <EyeOff size={14} /> : <Eye size={14} />}
                    </button>
                  </div>
                )}

                <div className="slot-right-controls">
                  {!slot.hasKey && draftKey.trim() && (
                    <button
                      type="button"
                      className="btn btn-icon btn-primary"
                      onClick={() => void handleSaveSlotKey(slot)}
                      disabled={isSaving}
                      title="Save & test key"
                      aria-label="Save & test key"
                    >
                      <Check size={14} />
                    </button>
                  )}

                  {slot.hasKey && (
                    <>
                      <button
                        type="button"
                        className="btn btn-icon"
                        onClick={() => void handleTestSlot(slot.slot)}
                        disabled={isTesting || testingAll}
                        title="Test key"
                        aria-label="Test key"
                      >
                        <RefreshCw size={13} className={isTesting ? 'spin' : ''} />
                      </button>

                      <button
                        type="button"
                        className="btn btn-icon btn-danger-soft"
                        onClick={() => void handleClearSlot(slot.slot)}
                        title="Clear key"
                        aria-label="Clear key"
                      >
                        <Trash2 size={13} />
                      </button>

                      <button
                        type="button"
                        role="switch"
                        aria-checked={slot.enabled}
                        aria-label={`Enable Key ${slot.slot}`}
                        className={`switch ${slot.enabled ? 'on' : ''}`}
                        onClick={() => void handleToggleEnabled(slot)}
                      >
                        <span className="switch-thumb" />
                      </button>
                    </>
                  )}

                  {hasDetails && (
                    <button
                      type="button"
                      className="btn btn-icon btn-ghost"
                      onClick={() =>
                        setExpandedDetails((prev) => ({
                          ...prev,
                          [slot.slot]: !prev[slot.slot],
                        }))
                      }
                      aria-label="Toggle key details"
                      title="Details"
                    >
                      {isExpanded ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                    </button>
                  )}
                </div>
              </div>

              {isExpanded && hasDetails && (
                <div className="slot-details-dropdown">
                  {slot.latencyEmaMs != null && (
                    <span className="badge badge-mono">{slot.latencyEmaMs} ms</span>
                  )}
                  {cooldownSecs > 0 && (
                    <span className="badge badge-amber">Cooldown {cooldownSecs}s</span>
                  )}
                  {slot.lastError && (
                    <span className="slot-error-text" title={slot.lastError}>
                      {slot.lastError}
                    </span>
                  )}
                </div>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}
