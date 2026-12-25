import { useCallback, useEffect, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronUp,
  Code2,
  Download,
  ExternalLink,
  FolderOpen,
  Globe,
  Languages,
  Mail,
  Mic,
  Radio,
  RefreshCw,
  RotateCcw,
  Upload,
  Volume2,
} from 'lucide-react';
import { HudDesignPicker } from '../../components/HudDesignPicker';
import { MicTest } from '../../components/MicTest';
import {
  checkForUpdatesNow,
  exportPortableConfig,
  getVaultFolderPath,
  importPortableConfig,
  listMicrophones,
  openExternalUrl,
  openVaultFolder,
  setHotkeysSuspended,
} from '../../lib/tauri';
import type {
  AppConfig,
  AppTheme,
  LiveTypingMode,
  MicrophoneDevice,
  PillPosition,
  PillSize,
  UpdateInfo,
  VadMode,
} from '../../lib/types';

interface SettingsTabProps {
  config: AppConfig;
  microphones: MicrophoneDevice[];
  update: UpdateInfo | null;
  onUpdateInfo: (info: UpdateInfo) => void;
  onMicrophonesChange: (mics: MicrophoneDevice[]) => void;
  onUpdateConfig: (next: AppConfig) => Promise<boolean>;
  onToast: (msg: string, kind?: 'info' | 'error') => void;
}

const MODIFIER_TOKENS = new Set([
  'Right Ctrl',
  'Left Ctrl',
  'Ctrl',
  'Right Alt',
  'Left Alt',
  'Alt',
  'Right Shift',
  'Left Shift',
  'Shift',
  'Right Super',
  'Left Super',
  'Super',
]);

const TOKEN_ORDER: Record<string, number> = {
  Ctrl: 1,
  'Left Ctrl': 2,
  'Right Ctrl': 3,
  Alt: 4,
  'Left Alt': 5,
  'Right Alt': 6,
  Shift: 7,
  'Left Shift': 8,
  'Right Shift': 9,
  Super: 10,
  'Left Super': 11,
  'Right Super': 12,
};

function mapEventCodeToToken(e: KeyboardEvent): string | null {
  switch (e.code) {
    case 'AltRight':
      return 'Right Alt';
    case 'AltLeft':
      return 'Left Alt';
    case 'ControlRight':
      return 'Right Ctrl';
    case 'ControlLeft':
      return 'Left Ctrl';
    case 'ShiftRight':
      return 'Right Shift';
    case 'ShiftLeft':
      return 'Left Shift';
    case 'MetaRight':
      return 'Right Super';
    case 'MetaLeft':
      return 'Left Super';
    case 'Space':
      return 'Space';
    case 'Tab':
      return 'Tab';
    case 'Enter':
      return 'Enter';
    case 'Backspace':
      return 'Backspace';
    case 'Insert':
      return 'Insert';
    case 'Delete':
      return 'Delete';
    case 'Home':
      return 'Home';
    case 'End':
      return 'End';
    case 'PageUp':
      return 'PageUp';
    case 'PageDown':
      return 'PageDown';
    case 'ArrowUp':
      return 'Up';
    case 'ArrowDown':
      return 'Down';
    case 'ArrowLeft':
      return 'Left';
    case 'ArrowRight':
      return 'Right';
    case 'CapsLock':
      return 'CapsLock';
    case 'Backquote':
      return '`';
    case 'Minus':
      return '-';
    case 'Equal':
      return '=';
    case 'BracketLeft':
      return '[';
    case 'BracketRight':
      return ']';
    case 'Backslash':
      return '\\';
    case 'Semicolon':
      return ';';
    case 'Quote':
      return "'";
    case 'Comma':
      return ',';
    case 'Period':
      return '.';
    case 'Slash':
      return '/';
    default: {
      if (e.code.startsWith('Key') && e.code.length === 4) {
        return e.code.slice(3).toUpperCase();
      }
      if (e.code.startsWith('Digit') && e.code.length === 6) {
        return e.code.slice(5);
      }
      if (/^F([1-9]|1[0-9]|2[0-4])$/.test(e.code)) {
        return e.code;
      }
      return null;
    }
  }
}

function formatChordTokens(tokens: Iterable<string>): string {
  const unique = Array.from(new Set(tokens));
  unique.sort((a, b) => {
    const oa = TOKEN_ORDER[a] ?? 99;
    const ob = TOKEN_ORDER[b] ?? 99;
    if (oa !== ob) return oa - ob;
    return a.localeCompare(b);
  });
  return unique.join('+');
}

/** Recommended order of the app. Figures and dates are in crates/kotha-core/src/translate.rs. */
const TRANSLATE_MODELS = [
  'gemma-4-31b-it',
  'gemma-4-26b-a4b-it',
  'gemini-3.5-flash-lite',
  'gemini-3.1-flash-lite',
  'gemini-4-hydrogen',
];

function TranslateModelField({
  config,
  onUpdateConfig,
}: Pick<SettingsTabProps, 'config' | 'onUpdateConfig'>) {
  const saved = config.translateModel ?? '';
  const [custom, setCustom] = useState(saved !== '' && !TRANSLATE_MODELS.includes(saved));
  const [draft, setDraft] = useState(saved);
  const save = (translateModel: string) => void onUpdateConfig({ ...config, translateModel });

  return (
    <div style={{ marginTop: 12 }}>
      <div className="switch-row" style={{ marginBottom: 0 }}>
        <label className="switch-label" htmlFor="translate-model">
          Translation model
        </label>
        <select
          id="translate-model"
          className="select"
          style={{ width: 210 }}
          value={custom ? 'custom' : saved}
          onChange={(e) => {
            setCustom(e.target.value === 'custom');
            if (e.target.value !== 'custom') save(e.target.value);
          }}
        >
          <option value="">Automatic (Gemma 4 first)</option>
          {TRANSLATE_MODELS.map((model) => (
            <option key={model} value={model}>
              {model}
            </option>
          ))}
          <option value="custom">Other model…</option>
        </select>
      </div>
      {custom && (
        <input
          className="input"
          style={{ marginTop: 8 }}
          value={draft}
          placeholder="Model name from AI Studio"
          aria-label="Name of another translation model"
          spellCheck={false}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={() => save(draft.trim())}
          onKeyDown={(e) => e.key === 'Enter' && save(draft.trim())}
        />
      )}
      <p className="setting-hint">
        If a model reaches its limit or is retired, the next one is used. Your own limits are listed at
        aistudio.google.com/rate-limit.
      </p>
    </div>
  );
}

export function SettingsTab({
  config,
  microphones,
  update,
  onUpdateInfo,
  onMicrophonesChange,
  onUpdateConfig,
  onToast,
}: SettingsTabProps) {
  const [recordingTarget, setRecordingTarget] = useState<
    'ptt' | 'toggle' | 'translate' | null
  >(null);
  const [livePreviewTokens, setLivePreviewTokens] = useState<string>('');
  const [refreshingMics, setRefreshingMics] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [devOpen, setDevOpen] = useState(false);
  const [editingVaultDir, setEditingVaultDir] = useState(false);
  const [vaultDirDraft, setVaultDirDraft] = useState(config.vaultDir ?? '');
  const [vaultPath, setVaultPath] = useState('');

  useEffect(() => {
    void getVaultFolderPath()
      .then((p) => {
        if (p) setVaultPath(p);
      })
      .catch(() => undefined);
  }, [config.vaultDir]);

  // A microphone may have been plugged in since the app started.
  useEffect(() => {
    void listMicrophones().then(onMicrophonesChange).catch(() => undefined);
  }, [onMicrophonesChange]);

  const chosenMic = config.microphoneDevice;
  const chosenMicMissing =
    !!chosenMic && microphones.length > 0 && !microphones.some((m) => m.id === chosenMic);

  const handleUpdateCheck = async () => {
    setCheckingUpdate(true);
    try {
      onUpdateInfo(await checkForUpdatesNow());
    } catch (err) {
      onToast(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setCheckingUpdate(false);
    }
  };

  const saveVaultDir = async (next: string | null) => {
    if (await onUpdateConfig({ ...config, vaultDir: next })) {
      setEditingVaultDir(false);
      onToast(next ? 'New recordings go to this folder' : 'Recordings folder reset');
    }
  };

  // Links in a desktop window must be handed to the browser.
  const openLink = (e: React.MouseEvent<HTMLAnchorElement>) => {
    e.preventDefault();
    void openExternalUrl(e.currentTarget.href).catch((err) => onToast(String(err), 'error'));
  };

  const importInputRef = useRef<HTMLInputElement | null>(null);
  const capturedSetRef = useRef<Set<string>>(new Set());
  const heldSetRef = useRef<Set<string>>(new Set());

  const stopRecording = useCallback(() => {
    capturedSetRef.current.clear();
    heldSetRef.current.clear();
    setLivePreviewTokens('');
    setRecordingTarget(null);
    void setHotkeysSuspended(false);
  }, []);

  const commitCapturedShortcut = useCallback(
    async (target: 'ptt' | 'toggle' | 'translate', shortcut: string) => {
      stopRecording();
      if (!shortcut) return;

      const norm = shortcut.trim().toLowerCase();
      const existing: Array<{ id: 'ptt' | 'toggle' | 'translate'; value: string }> = [
        { id: 'ptt', value: config.pushToTalkShortcut },
        { id: 'toggle', value: config.toggleShortcut },
        { id: 'translate', value: config.translateShortcut ?? 'Left Alt' },
      ];
      if (existing.some((item) => item.id !== target && item.value.trim().toLowerCase() === norm)) {
        onToast('Push-to-Talk, Hands-Free, and Translate hotkeys must be different.', 'error');
        return;
      }

      if (target === 'ptt') {
        await onUpdateConfig({ ...config, pushToTalkShortcut: shortcut });
      } else if (target === 'toggle') {
        await onUpdateConfig({ ...config, toggleShortcut: shortcut });
      } else {
        await onUpdateConfig({ ...config, translateShortcut: shortcut });
      }
    },
    [config, onToast, onUpdateConfig, stopRecording]
  );

  useEffect(() => {
    if (!recordingTarget) return;

    void setHotkeysSuspended(true);
    capturedSetRef.current.clear();
    heldSetRef.current.clear();
    setLivePreviewTokens('');

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.code === 'Escape') {
        stopRecording();
        return;
      }

      const token = mapEventCodeToToken(e);
      if (!token) return;

      heldSetRef.current.add(token);
      capturedSetRef.current.add(token);

      const formatted = formatChordTokens(capturedSetRef.current);
      setLivePreviewTokens(formatted);

      if (!MODIFIER_TOKENS.has(token)) {
        void commitCapturedShortcut(recordingTarget, formatted);
      }
    };

    const onKeyUp = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      const token = mapEventCodeToToken(e);
      if (token) {
        heldSetRef.current.delete(token);
      }

      if (capturedSetRef.current.size > 0 && heldSetRef.current.size === 0) {
        const formatted = formatChordTokens(capturedSetRef.current);
        void commitCapturedShortcut(recordingTarget, formatted);
      }
    };

    const onWindowBlur = () => stopRecording();

    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('keyup', onKeyUp, true);
    window.addEventListener('blur', onWindowBlur);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('keyup', onKeyUp, true);
      window.removeEventListener('blur', onWindowBlur);
      void setHotkeysSuspended(false);
    };
  }, [commitCapturedShortcut, recordingTarget, stopRecording]);

  const handleRefreshMics = async () => {
    setRefreshingMics(true);
    try {
      const next = await listMicrophones();
      onMicrophonesChange(next);
    } catch (err) {
      onToast(
        `Microphone error: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    } finally {
      setRefreshingMics(false);
    }
  };

  const handleExportPortable = async () => {
    try {
      const bundle = await exportPortableConfig();
      const json = JSON.stringify(bundle, null, 2);
      const blob = new Blob([json], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `justsay-settings-${new Date().toISOString().slice(0, 10)}.json`;
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
      URL.revokeObjectURL(url);
    } catch (err) {
      onToast(
        `Export failed: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    }
  };

  const handleImportPortableFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      if (await onUpdateConfig(await importPortableConfig(text))) onToast('Settings imported');
    } catch (err) {
      onToast(
        `Import failed: ${err instanceof Error ? err.message : String(err)}`,
        'error'
      );
    } finally {
      e.target.value = '';
    }
  };

  return (
    <div className="studio-container">
      <div className="page-header">
        <h1 className="page-title">Settings</h1>
      </div>

      {/* Compact Inline Hotkeys Card */}
      <section className="card card-compact">
        <div className="switch-row">
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <Mic size={14} color="var(--ink-secondary)" />
            <span className="switch-label">Push to Talk</span>
          </div>
          <div className="hotkey-actions">
            <button
              type="button"
              className={`hotkey-capture-btn ${recordingTarget === 'ptt' ? 'recording' : ''}`}
              onClick={() =>
                setRecordingTarget((cur) => (cur === 'ptt' ? null : 'ptt'))
              }
              aria-label="Set Push to Talk shortcut"
            >
              {recordingTarget === 'ptt'
                ? livePreviewTokens || 'Press key…'
                : config.pushToTalkShortcut}
            </button>
            {config.pushToTalkShortcut !== 'Right Alt' && (
              <button
                type="button"
                className="btn btn-xs btn-ghost"
                title="Reset to Right Alt"
                aria-label="Reset Push to Talk to Right Alt"
                onClick={() =>
                  void onUpdateConfig({ ...config, pushToTalkShortcut: 'Right Alt' })
                }
              >
                <RotateCcw size={12} />
              </button>
            )}
          </div>
        </div>

        <div className="switch-row">
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <Radio size={14} color="var(--ink-secondary)" />
            <span className="switch-label">Hands-Free</span>
          </div>
          <div className="hotkey-actions">
            <button
              type="button"
              className={`hotkey-capture-btn ${recordingTarget === 'toggle' ? 'recording' : ''}`}
              onClick={() =>
                setRecordingTarget((cur) => (cur === 'toggle' ? null : 'toggle'))
              }
              aria-label="Set Hands-Free shortcut"
            >
              {recordingTarget === 'toggle'
                ? livePreviewTokens || 'Press keys…'
                : config.toggleShortcut}
            </button>
            {config.toggleShortcut !== 'Right Ctrl+Right Alt' && (
              <button
                type="button"
                className="btn btn-xs btn-ghost"
                title="Reset to Right Ctrl+Right Alt"
                aria-label="Reset Hands-Free to Right Ctrl+Right Alt"
                onClick={() =>
                  void onUpdateConfig({
                    ...config,
                    toggleShortcut: 'Right Ctrl+Right Alt',
                  })
                }
              >
                <RotateCcw size={12} />
              </button>
            )}
          </div>
        </div>

        <div className="switch-row">
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <Languages size={14} color="var(--ink-secondary)" />
            <span className="switch-label">Translate</span>
          </div>
          <div className="hotkey-actions">
            <button
              type="button"
              className={`hotkey-capture-btn ${recordingTarget === 'translate' ? 'recording' : ''}`}
              onClick={() =>
                setRecordingTarget((cur) => (cur === 'translate' ? null : 'translate'))
              }
              aria-label="Set Translate shortcut"
            >
              {recordingTarget === 'translate'
                ? livePreviewTokens || 'Press keys…'
                : (config.translateShortcut ?? 'Left Alt') || 'Off'}
            </button>
            {config.translateShortcut !== '' && (
              <button
                type="button"
                className="btn btn-xs btn-ghost"
                title="Turn the Translate key off, so that Left Alt works normally in other programs"
                aria-label="Turn the Translate key off"
                onClick={() => void onUpdateConfig({ ...config, translateShortcut: '' })}
              >
                Turn off
              </button>
            )}
            {(config.translateShortcut ?? 'Left Alt') !== 'Left Alt' && (
              <button
                type="button"
                className="btn btn-xs btn-ghost"
                title="Reset to Left Alt"
                aria-label="Reset Translate to Left Alt"
                onClick={() =>
                  void onUpdateConfig({
                    ...config,
                    translateShortcut: 'Left Alt',
                  })
                }
              >
                <RotateCcw size={12} />
              </button>
            )}
          </div>
        </div>
      </section>

      {/* Dictation Formatting & Microphone */}
      <section className="card card-compact">
        <div className="setting-grid">
          <div className="field">
            <span className="field-label">Formatting</span>
            <div>
              <div className="segmented" role="group" aria-label="Formatting mode">
                <button
                  type="button"
                  className={`segmented-btn ${config.transcriptionMode === 'SMART' ? 'active' : ''}`}
                  aria-pressed={config.transcriptionMode === 'SMART'}
                  onClick={() =>
                    void onUpdateConfig({ ...config, transcriptionMode: 'SMART' })
                  }
                >
                  Tidy up
                </button>
                <button
                  type="button"
                  className={`segmented-btn ${config.transcriptionMode === 'VERBATIM' ? 'active' : ''}`}
                  aria-pressed={config.transcriptionMode === 'VERBATIM'}
                  onClick={() =>
                    void onUpdateConfig({ ...config, transcriptionMode: 'VERBATIM' })
                  }
                >
                  As spoken
                </button>
              </div>
              <p className="setting-hint">
                {config.transcriptionMode === 'SMART'
                  ? 'Google removes fillers, fixes grammar and follows phrases like “remove that”. It can change your words.'
                  : 'Your own words, in the language you spoke.'}
              </p>
            </div>
          </div>

          <div className="field">
            <span className="field-label">Microphone</span>
            <div style={{ display: 'flex', gap: 8 }}>
              <select
                className="select"
                value={config.microphoneDevice ?? ''}
                aria-label="Microphone device"
                onChange={(e) =>
                  void onUpdateConfig({
                    ...config,
                    microphoneDevice: e.target.value || null,
                  })
                }
              >
                <option value="">System Default</option>
                {chosenMicMissing && <option value={chosenMic}>{chosenMic} (not connected)</option>}
                {microphones
                  .filter((m) => m.id !== 'default')
                  .map((mic) => (
                    <option key={mic.id} value={mic.id}>
                      {mic.name}
                    </option>
                  ))}
              </select>
              <button
                type="button"
                className="btn btn-icon"
                onClick={() => void handleRefreshMics()}
                disabled={refreshingMics}
                aria-label="Refresh microphones"
              >
                <RefreshCw size={13} className={refreshingMics ? 'spin' : ''} />
              </button>
            </div>
            {chosenMicMissing && (
              <p className="setting-hint">Until it is back, the system default is used.</p>
            )}
            <MicTest device={chosenMic} onError={(message) => onToast(message, 'error')} />
          </div>

          <div className="field">
            <label className="field-label" htmlFor="spoken-languages">
              Languages you speak
            </label>
            <select
              id="spoken-languages"
              className="select"
              value={config.languageCodes.join(',')}
              onChange={(e) =>
                void onUpdateConfig({
                  ...config,
                  languageCodes: e.target.value ? e.target.value.split(',') : [],
                })
              }
            >
              <option value="">Detect automatically</option>
              <option value="bn-BD,en-US">Bangla and English</option>
              <option value="bn-BD">Bangla only</option>
              <option value="en-US">English only</option>
              {!['', 'bn-BD,en-US', 'bn-BD', 'en-US'].includes(config.languageCodes.join(',')) && (
                <option value={config.languageCodes.join(',')}>{config.languageCodes.join(', ')}</option>
              )}
            </select>
            <p className="setting-hint">
              If Bangla comes out in another script, choose your languages here.
            </p>
          </div>
        </div>

        <div className="switch-row" style={{ marginTop: 12, marginBottom: 0 }}>
          <div>
            <div className="switch-label">Check the whole recording before pasting</div>
            <p className="setting-hint">
              The live text is a preview. A second, more careful model writes the final text. When your
              keys reach Google's limit for it, the live text is used until the limit resets.
            </p>
          </div>
          <button
            type="button"
            className={`switch ${config.finalPassEnabled !== false ? 'on' : ''}`}
            role="switch"
            aria-checked={config.finalPassEnabled !== false}
            aria-label="Check the whole recording before pasting"
            onClick={() =>
              void onUpdateConfig({ ...config, finalPassEnabled: config.finalPassEnabled === false })
            }
          >
            <span className="switch-thumb" />
          </button>
        </div>
      </section>

      {/* Translate Target Language */}
      <section className="card card-compact">
        <div className="switch-row" style={{ marginBottom: 0 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
            <Languages size={14} color="var(--ink-secondary)" />
            <span className="switch-label">Translate To</span>
          </div>
          <select
            className="select"
            style={{ width: 170 }}
            value={config.translateTargetLanguage ?? 'English'}
            aria-label="Translate target language"
            onChange={(e) =>
              void onUpdateConfig({
                ...config,
                translateTargetLanguage: e.target.value,
              })
            }
          >
            <option value="English">English</option>
            <option value="Bangla">Bangla</option>
            <option value="Hindi">Hindi</option>
            <option value="Urdu">Urdu</option>
            <option value="Arabic">Arabic</option>
            <option value="Spanish">Spanish</option>
            <option value="French">French</option>
            <option value="German">German</option>
            <option value="Japanese">Japanese</option>
            <option value="Chinese">Chinese</option>
          </select>
        </div>
        <TranslateModelField config={config} onUpdateConfig={onUpdateConfig} />
      </section>

      {/* Audio Vault Storage Folder */}
      <section className="card card-compact">
        <div className="switch-row" style={{ marginBottom: editingVaultDir ? 10 : 0 }}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 2, minWidth: 0, flex: 1 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 9 }}>
              <FolderOpen size={14} color="var(--ink-secondary)" />
              <span className="switch-label">Audio Vault Folder</span>
            </div>
            <span
              style={{
                fontSize: 12,
                color: 'var(--ink-tertiary)',
                fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
              title={vaultPath}
            >
              {vaultPath || 'Default app data folder'}
            </span>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                setVaultDirDraft(config.vaultDir ?? '');
                setEditingVaultDir((v) => !v);
              }}
            >
              {editingVaultDir ? 'Cancel' : 'Change'}
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void openVaultFolder().catch((err) => onToast(String(err), 'error'))}
            >
              <FolderOpen size={13} />
              Open
            </button>
          </div>
        </div>

        {editingVaultDir && (
          <p className="field-help" style={{ margin: '0 0 8px' }}>
            For new recordings. Older ones stay where they are and still play here.
          </p>
        )}
        {editingVaultDir && (
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <input
              type="text"
              className="input"
              style={{ flex: 1, fontSize: 12.5, fontFamily: 'ui-monospace, monospace' }}
              value={vaultDirDraft}
              placeholder="C:\Users\You\Documents\JustsayVault"
              aria-label="Folder for new recordings"
              onChange={(e) => setVaultDirDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void saveVaultDir(vaultDirDraft.trim() || null);
              }}
            />
            <button
              type="button"
              className="btn btn-sm btn-primary"
              onClick={() => void saveVaultDir(vaultDirDraft.trim() || null)}
            >
              Save
            </button>
            {config.vaultDir && (
              <button
                type="button"
                className="btn btn-sm btn-ghost"
                title="Reset to default folder"
                aria-label="Reset to default folder"
                onClick={() => void saveVaultDir(null)}
              >
                <RotateCcw size={12} />
              </button>
            )}
          </div>
        )}
      </section>

      {/* Floating HUD: 12 Liquid Glass Presets + Size + Placement */}
      <section className="card">
        <div className="card-header" style={{ marginBottom: 12 }}>
          <h2 className="card-title">Floating HUD</h2>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <div className="segmented" role="group" aria-label="Pill size">
              {(
                [
                  { value: 'micro', label: 'Micro' },
                  { value: 'compact', label: 'Compact' },
                  { value: 'standard', label: 'Standard' },
                ] as { value: PillSize; label: string }[]
              ).map((sz) => (
                <button
                  key={sz.value}
                  type="button"
                  className={`segmented-btn ${config.pillSize === sz.value ? 'active' : ''}`}
                  aria-pressed={config.pillSize === sz.value}
                  onClick={() => void onUpdateConfig({ ...config, pillSize: sz.value })}
                >
                  {sz.label}
                </button>
              ))}
            </div>

            <div className="segmented" role="group" aria-label="Pill position">
              {(
                [
                  { value: 'top_center', label: 'Top' },
                  { value: 'bottom_center', label: 'Bottom' },
                  { value: 'bottom_right', label: 'Corner' },
                ] as { value: PillPosition; label: string }[]
              ).map((pos) => (
                <button
                  key={pos.value}
                  type="button"
                  className={`segmented-btn ${config.pillPosition === pos.value ? 'active' : ''}`}
                  aria-pressed={config.pillPosition === pos.value}
                  onClick={() => void onUpdateConfig({ ...config, pillPosition: pos.value })}
                >
                  {pos.label}
                </button>
              ))}
            </div>
          </div>
        </div>

        <HudDesignPicker
          value={config.hudStyle}
          onSelect={(hudStyle) => void onUpdateConfig({ ...config, hudStyle })}
        />

        <div className="switch-row" style={{ marginTop: 12 }}>
          <div>
            <div className="switch-label">Bend the desktop behind the pill</div>
            <p className="setting-hint">
              Copies the small area behind the pill to draw the glass. It stays in memory and is never
              saved or sent. While this is on, the pill is missing from screenshots and recordings.
            </p>
          </div>
          <button
            type="button"
            className={`switch ${config.liveGlass !== false ? 'on' : ''}`}
            role="switch"
            aria-checked={config.liveGlass !== false}
            aria-label="Bend the desktop behind the pill"
            onClick={() => void onUpdateConfig({ ...config, liveGlass: config.liveGlass === false })}
          >
            <span className="switch-thumb" />
          </button>
        </div>

        <div className="switch-row" style={{ marginTop: 12 }}>
          <label className="switch-label" htmlFor="pill-motion">
            Pill movement
          </label>
          <select
            id="pill-motion"
            className="select"
            style={{ width: 170 }}
            value={config.pillMotion ?? 'auto'}
            onChange={(e) =>
              void onUpdateConfig({
                ...config,
                pillMotion: e.target.value as AppConfig['pillMotion'],
              })
            }
          >
            <option value="auto">Follow Windows</option>
            <option value="always">Liquid</option>
            <option value="calm">Calm</option>
          </select>
        </div>

        <div className="switch-row" style={{ marginTop: 12 }}>
          <div className="switch-label">Keep idle pill docked</div>
          <button
            type="button"
            className={`switch ${config.keepIdlePillDocked ? 'on' : ''}`}
            role="switch"
            aria-checked={config.keepIdlePillDocked}
            aria-label="Keep idle pill docked"
            onClick={() =>
              void onUpdateConfig({
                ...config,
                keepIdlePillDocked: !config.keepIdlePillDocked,
              })
            }
          >
            <span className="switch-thumb" />
          </button>
        </div>
      </section>

      {/* Appearance & System */}
      <section className="card card-compact">
        <div className="setting-grid" style={{ marginBottom: 8 }}>
          <div className="field">
            <span className="field-label">Theme</span>
            <div>
              <div className="segmented" role="group" aria-label="Appearance theme">
                {(['system', 'light', 'dark'] as AppTheme[]).map((t) => (
                  <button
                    key={t}
                    type="button"
                    className={`segmented-btn ${config.theme === t ? 'active' : ''}`}
                    aria-pressed={config.theme === t}
                    onClick={() => void onUpdateConfig({ ...config, theme: t })}
                  >
                    {t[0].toUpperCase() + t.slice(1)}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="field">
            <span className="field-label">Vault Retention</span>
            <select
              className="select"
              aria-label="Audio Vault retention"
              value={config.audioVaultRetentionDays}
              onChange={(e) =>
                void onUpdateConfig({
                  ...config,
                  audioVaultRetentionDays: Number(e.target.value),
                })
              }
            >
              <option value={7}>7 days</option>
              <option value={30}>30 days</option>
              <option value={90}>90 days</option>
              <option value={0}>Keep forever</option>
            </select>
          </div>
        </div>

        <div className="switch-row">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Volume2 size={14} strokeWidth={1.85} color="var(--ink-secondary)" />
            <span className="switch-label">Dictation sounds</span>
          </div>
          <button
            type="button"
            className={`switch ${config.soundEffectsEnabled ? 'on' : ''}`}
            role="switch"
            aria-checked={config.soundEffectsEnabled}
            aria-label="Dictation sounds"
            onClick={() =>
              void onUpdateConfig({
                ...config,
                soundEffectsEnabled: !config.soundEffectsEnabled,
              })
            }
          >
            <span className="switch-thumb" />
          </button>
        </div>

        <div className="switch-row">
          <div className="switch-label">Launch at startup</div>
          <button
            type="button"
            className={`switch ${config.launchAtStartup ? 'on' : ''}`}
            role="switch"
            aria-checked={config.launchAtStartup}
            aria-label="Launch at startup"
            onClick={() =>
              void onUpdateConfig({ ...config, launchAtStartup: !config.launchAtStartup })
            }
          >
            <span className="switch-thumb" />
          </button>
        </div>

        <div className="switch-row">
          <div className="switch-label">Restore clipboard after paste</div>
          <button
            type="button"
            className={`switch ${config.restoreClipboard ? 'on' : ''}`}
            role="switch"
            aria-checked={config.restoreClipboard}
            aria-label="Restore clipboard after paste"
            onClick={() =>
              void onUpdateConfig({ ...config, restoreClipboard: !config.restoreClipboard })
            }
          >
            <span className="switch-thumb" />
          </button>
        </div>

        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 10,
            marginTop: 10,
            flexWrap: 'wrap',
          }}
        >
          <span style={{ fontSize: 12.5, color: 'var(--ink-secondary)', fontWeight: 500 }}>
            Backup config
          </span>
          <div style={{ display: 'flex', gap: 8 }}>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void handleExportPortable()}
            >
              <Download size={13} strokeWidth={1.85} />
              Export
            </button>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => importInputRef.current?.click()}
            >
              <Upload size={13} strokeWidth={1.85} />
              Import
            </button>
            <input
              ref={importInputRef}
              type="file"
              accept=".json,application/json"
              style={{ display: 'none' }}
              onChange={(e) => void handleImportPortableFile(e)}
            />
          </div>
        </div>
      </section>

      <section className="card card-compact">
        <div className="switch-row">
          <div>
            <div className="switch-label">Tell me about new versions</div>
            <p className="setting-hint">
              Asks GitHub twice a day. You download and install a new version yourself.
            </p>
          </div>
          <button
            type="button"
            className={`switch ${config.checkForUpdates !== false ? 'on' : ''}`}
            role="switch"
            aria-checked={config.checkForUpdates !== false}
            aria-label="Tell me about new versions"
            onClick={() =>
              void onUpdateConfig({ ...config, checkForUpdates: config.checkForUpdates === false })
            }
          >
            <span className="switch-thumb" />
          </button>
        </div>
        <div className="switch-row" style={{ marginBottom: 0 }}>
          <span className="switch-label" role="status">
            {update?.newer
              ? `Version ${update.latest} is ready to download`
              : update
                ? `You have the newest version (${update.current})`
                : `This is version ${__APP_VERSION__}`}
          </span>
          {update?.newer ? (
            <button
              type="button"
              className="btn btn-sm btn-primary"
              onClick={() =>
                void openExternalUrl(update.page).catch((err) => onToast(String(err), 'error'))
              }
            >
              <ExternalLink size={13} />
              Download page
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-sm"
              disabled={checkingUpdate}
              onClick={() => void handleUpdateCheck()}
            >
              <RefreshCw size={13} className={checkingUpdate ? 'spin' : ''} />
              Check now
            </button>
          )}
        </div>
      </section>

      {/* Collapsible Developer Section */}
      <section className="card card-compact">
        <button
          type="button"
          className="dev-accordion-head"
          aria-expanded={devOpen}
          onClick={() => setDevOpen((open) => !open)}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Code2 size={15} strokeWidth={1.85} color="var(--ink-secondary)" />
            <span className="card-title" style={{ fontSize: 14 }}>Developer</span>
          </div>
          {devOpen ? (
            <ChevronUp size={15} color="var(--ink-secondary)" />
          ) : (
            <ChevronDown size={15} color="var(--ink-secondary)" />
          )}
        </button>

        {devOpen && (
          <div className="dev-accordion-body">
            <div className="dev-row">
              <div>
                <div className="switch-label">Live Text-Box Typing</div>
                <div className="field-help">Stream words directly into focused box while speaking</div>
              </div>
              <div className="segmented" role="group" aria-label="Live Text-Box Typing mode">
                {(
                  [
                    { value: 'off', label: 'Off' },
                    { value: 'live_smart', label: 'Live + Smart' },
                    { value: 'live_direct', label: 'Live Direct' },
                  ] as { value: LiveTypingMode; label: string }[]
                ).map((item) => (
                  <button
                    key={item.value}
                    type="button"
                    className={`segmented-btn ${config.liveTypingMode === item.value ? 'active' : ''}`}
                    aria-pressed={config.liveTypingMode === item.value}
                    onClick={() =>
                      void onUpdateConfig({ ...config, liveTypingMode: item.value })
                    }
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="dev-row">
              <div>
                <div className="switch-label">Streaming VAD</div>
                <div className="field-help">Auto finalizes segments on pauses for faster stop</div>
              </div>
              <div className="segmented" role="group" aria-label="Streaming VAD mode">
                {(
                  [
                    { value: 'auto', label: 'Auto (Fast)' },
                    { value: 'manual', label: 'Manual' },
                  ] as { value: VadMode; label: string }[]
                ).map((item) => (
                  <button
                    key={item.value}
                    type="button"
                    className={`segmented-btn ${config.vadMode === item.value ? 'active' : ''}`}
                    aria-pressed={config.vadMode === item.value}
                    onClick={() => void onUpdateConfig({ ...config, vadMode: item.value })}
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>
          </div>
        )}
      </section>

      {/* About & Developer Details */}
      <section className="card card-compact about-card">
        <div className="about-header">
          <div>
            <div className="about-app-row">
              <span className="about-app-name">Justsay</span>
              <span className="brand-version">v{__APP_VERSION__}</span>
            </div>
            <div className="about-author">
              by <strong>Sakibul Hasan Sakib</strong>
            </div>
          </div>
          <span className="badge">Open Source · MIT</span>
        </div>

        <div className="about-links">
          <a
            href="mailto:realsakibulhasan@gmail.com"
            onClick={openLink}
            className="about-link"
          >
            <Mail size={13} strokeWidth={1.9} />
            <span>realsakibulhasan@gmail.com</span>
          </a>
          <a
            href="https://developer.sakibulhasan.bd"
            onClick={openLink}
            className="about-link"
          >
            <Globe size={13} strokeWidth={1.9} />
            <span>developer.sakibulhasan.bd</span>
            <ExternalLink size={11} />
          </a>
          <a
            href="https://www.linkedin.com/in/sakibulhasanbd"
            onClick={openLink}
            className="about-link"
          >
            <ExternalLink size={13} strokeWidth={1.9} />
            <span>linkedin.com/in/sakibulhasanbd</span>
          </a>
          <a
            href="https://github.com/toolatebysakib/Justsay"
            onClick={openLink}
            className="about-link"
          >
            <Code2 size={13} strokeWidth={1.9} />
            <span>github.com/toolatebysakib/Justsay</span>
            <ExternalLink size={11} />
          </a>
        </div>
      </section>
    </div>
  );
}
