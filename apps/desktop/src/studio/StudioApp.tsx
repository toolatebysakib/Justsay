import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  AudioWaveform,
  BookOpenText,
  CheckCircle2,
  Download,
  KeyRound,
  LayoutGrid,
  Monitor,
  Moon,
  Settings2,
  Sun,
  X,
} from 'lucide-react';
import { applyDocumentTheme } from '../lib/format';
import { createIdleHud, DEFAULT_APP_CONFIG } from '../lib/mockPreview';
import {
  getAppSnapshot,
  getHydrogenStatus,
  listVaultEntries,
  onConfigUpdated,
  onHudState,
  onHydrogenUpdated,
  onKeysUpdated,
  onUpdateInfo,
  onVaultUpdated,
  openExternalUrl,
  saveConfig,
} from '../lib/tauri';
import type {
  ApiKeyPoolSnapshot,
  AppConfig,
  AppSnapshot,
  AppTheme,
  HudState,
  HydrogenStatusSnapshot,
  MicrophoneDevice,
  StudioTab,
  UpdateInfo,
  VaultEntry,
} from '../lib/types';
import { DictionaryTab } from './tabs/DictionaryTab';
import { KeyPoolTab } from './tabs/KeyPoolTab';
import { OverviewTab } from './tabs/OverviewTab';
import { SettingsTab } from './tabs/SettingsTab';
import { VaultTab } from './tabs/VaultTab';

const TABS: { id: StudioTab; label: string }[] = [
  { id: 'overview', label: 'Overview' },
  { id: 'vault', label: 'Audio Vault' },
  { id: 'keys', label: 'API Key Pool' },
  { id: 'dictionary', label: 'Dictionary' },
  { id: 'settings', label: 'Settings' },
];

type ToastState = { message: string; kind: 'info' | 'error' } | null;

function KothaEmblem() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="3" y="9" width="2.8" height="6" rx="1.4" fill="currentColor" opacity="0.72" />
      <rect x="8" y="4.5" width="2.8" height="15" rx="1.4" fill="var(--accent-vermilion)" />
      <rect x="13" y="7" width="2.8" height="10" rx="1.4" fill="currentColor" />
      <rect x="18" y="9.5" width="2.8" height="5" rx="1.4" fill="currentColor" opacity="0.72" />
    </svg>
  );
}

export function StudioApp() {
  const [activeTab, setActiveTab] = useState<StudioTab>('overview');
  const [config, setConfig] = useState<AppConfig>(DEFAULT_APP_CONFIG);
  const [keyPool, setKeyPool] = useState<ApiKeyPoolSnapshot>({
    strategy: 'priority',
    slots: [],
  });
  const [vault, setVault] = useState<VaultEntry[]>([]);
  const [hud, setHud] = useState<HudState>(() =>
    createIdleHud(DEFAULT_APP_CONFIG.transcriptionMode)
  );
  const [, setHydrogenStatus] = useState<HydrogenStatusSnapshot | null>(null);
  const [microphones, setMicrophones] = useState<MicrophoneDevice[]>([]);
  const [avgRttMs, setAvgRttMs] = useState<number | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [hiddenVersion, setHiddenVersion] = useState<string | null>(null);
  const [toast, setToast] = useState<ToastState>(null);
  const toastTimerRef = useRef<number | null>(null);

  const showToast = useCallback((message: string, kind: 'info' | 'error' = 'info') => {
    setToast({ message, kind });
    if (toastTimerRef.current) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
    }, kind === 'error' ? 4000 : 2400);
  }, []);

  const applySnapshot = useCallback((snap: AppSnapshot) => {
    setConfig(snap.config);
    setKeyPool(snap.keyPool);
    setVault(snap.vault);
    setHud(snap.hud);
    setMicrophones(snap.microphones);
    setAvgRttMs(snap.avgRttMs);
    if (snap.update) setUpdate(snap.update);
    if (snap.hydrogenStatus) {
      setHydrogenStatus(snap.hydrogenStatus);
    }
  }, []);

  useEffect(() => {
    applyDocumentTheme(config.theme);
  }, [config.theme]);

  useEffect(() => {
    let mounted = true;
    const unlisteners: Array<() => void> = [];

    void (async () => {
      try {
        const snap = await getAppSnapshot();
        if (mounted) {
          applySnapshot(snap);
          if (!snap.hydrogenStatus) {
            void getHydrogenStatus()
              .then((hs) => {
                if (mounted) setHydrogenStatus(hs);
              })
              .catch(() => undefined);
          }
        }
      } catch (err) {
        if (mounted) {
          showToast(
            `Failed to load Studio state: ${err instanceof Error ? err.message : String(err)}`,
            'error'
          );
        }
      }

      const uHud = await onHudState((next) => {
        if (mounted) setHud(next);
      });
      const uVault = await onVaultUpdated((entries) => {
        if (!mounted) return;
        if (entries) {
          setVault(entries);
        } else {
          void listVaultEntries().then((v) => {
            if (mounted) setVault(v);
          });
        }
      });
      const uKeys = await onKeysUpdated((pool) => {
        if (!mounted) return;
        if (pool) {
          setKeyPool(pool);
          const lats = pool.slots
            .filter((s) => s.hasKey && s.enabled && s.health === 'healthy' && s.latencyEmaMs != null)
            .map((s) => s.latencyEmaMs as number);
          setAvgRttMs(
            lats.length ? Math.round(lats.reduce((a, b) => a + b, 0) / lats.length) : null
          );
        } else {
          void getAppSnapshot().then((s) => {
            if (mounted) applySnapshot(s);
          });
        }
      });
      const uConfig = await onConfigUpdated((cfg) => {
        if (mounted && cfg) setConfig(cfg);
      });
      const uHydrogen = await onHydrogenUpdated((hs) => {
        if (mounted && hs) setHydrogenStatus(hs);
      });

      const uUpdate = await onUpdateInfo((info) => {
        if (mounted) setUpdate(info);
      });

      if (!mounted) {
        uUpdate();
        uHud();
        uVault();
        uKeys();
        uConfig();
        uHydrogen();
      } else {
        unlisteners.push(uUpdate, uHud, uVault, uKeys, uConfig, uHydrogen);
      }
    })();

    return () => {
      mounted = false;
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
      unlisteners.forEach((fn) => fn());
    };
  }, [applySnapshot, showToast]);

  // Resolves to false when the app rejected the change; the old setting is shown again then.
  const handleUpdateConfig = useCallback(
    async (next: AppConfig) => {
      const previous = config;
      setConfig(next);
      try {
        const saved = await saveConfig(next);
        setConfig(saved);
        return true;
      } catch (err) {
        setConfig(previous);
        showToast(
          `Setting not saved: ${err instanceof Error ? err.message : String(err)}`,
          'error'
        );
        return false;
      }
    },
    [config, showToast]
  );

  const healthyCount = keyPool.slots.filter(
    (s) => s.hasKey && s.enabled && s.health === 'healthy'
  ).length;
  const configuredCount = keyPool.slots.filter((s) => s.hasKey && s.enabled).length;
  const isOnline = healthyCount > 0 || configuredCount > 0;
  const nextMode = config.transcriptionMode === 'SMART' ? 'VERBATIM' : 'SMART';

  return (
    <div className="studio-shell">
      {/* Sidebar / Responsive Top Bar */}
      <aside className="studio-sidebar">
        <div className="sidebar-top">
          <div className="brand-header">
            <div className="brand-mark">
              <KothaEmblem />
            </div>
            <div className="brand-meta">
              <div className="brand-title-row">
                <span className="brand-name">Justsay</span>
                <span className="brand-version">v{__APP_VERSION__}</span>
              </div>
              <div className="brand-byline">by Sakib</div>
            </div>
          </div>

          <nav className="nav-list" aria-label="Justsay Navigation">
            {TABS.map((tab) => {
              const Icon =
                tab.id === 'overview'
                  ? LayoutGrid
                  : tab.id === 'vault'
                    ? AudioWaveform
                    : tab.id === 'keys'
                      ? KeyRound
                      : tab.id === 'dictionary'
                        ? BookOpenText
                        : Settings2;

              return (
                <button
                  key={tab.id}
                  type="button"
                  className={`nav-item ${activeTab === tab.id ? 'active' : ''}`}
                  aria-current={activeTab === tab.id ? 'page' : undefined}
                  onClick={() => setActiveTab(tab.id)}
                >
                  <span className="nav-item-left">
                    <Icon size={15} strokeWidth={1.85} className="nav-icon" />
                    <span className="nav-label">{tab.label}</span>
                  </span>
                </button>
              );
            })}
          </nav>
        </div>

        <div className="sidebar-footer">
          <div className="theme-switcher" role="group" aria-label="Theme switcher">
            {(
              [
                ['light', 'Light', Sun],
                ['dark', 'Dark', Moon],
                ['system', 'Auto', Monitor],
              ] as [AppTheme, string, typeof Sun][]
            ).map(([mode, label, Icon]) => (
              <button
                key={mode}
                type="button"
                className={`theme-btn ${config.theme === mode ? 'active' : ''}`}
                aria-pressed={config.theme === mode}
                onClick={() => void handleUpdateConfig({ ...config, theme: mode })}
                title={`Theme: ${label}`}
                aria-label={`Theme: ${label}`}
              >
                <Icon size={12} />
              </button>
            ))}
          </div>

          <button
            type="button"
            className={`status-mode-pill ${isOnline ? 'online' : 'offline'}`}
            onClick={() =>
              void handleUpdateConfig({ ...config, transcriptionMode: nextMode })
            }
            title={`${isOnline ? 'Key added' : 'No API key yet'}. Click to switch formatting.`}
            aria-label={`Formatting: ${config.transcriptionMode === 'SMART' ? 'Tidy up' : 'As spoken'}. Click to switch.`}
          >
            <span className="status-mode-label">
              {config.transcriptionMode === 'SMART' ? 'Tidy up' : 'As spoken'}
            </span>
          </button>
        </div>
      </aside>

      {/* Main Content */}
      <main className="studio-main">
        {update?.newer && update.latest !== hiddenVersion && (
          <div className="studio-container notice-slot">
            <div className="info-banner" role="status">
              <div>
                <div className="info-banner-title">Version {update.latest} is out</div>
                <div className="info-banner-body">
                  You have {update.current}. Download the installer and open it. Your settings, keys and
                  recordings stay.
                </div>
              </div>
              <div className="notice-actions">
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  onClick={() =>
                    void openExternalUrl(update.page).catch((err) => showToast(String(err), 'error'))
                  }
                >
                  <Download size={13} />
                  Download page
                </button>
                <button
                  type="button"
                  className="btn btn-sm btn-ghost"
                  aria-label="Hide this notice"
                  onClick={() => setHiddenVersion(update.latest)}
                >
                  <X size={14} />
                </button>
              </div>
            </div>
          </div>
        )}
        {activeTab === 'overview' && (
          <OverviewTab
            config={config}
            keyPool={keyPool}
            vault={vault}
            hud={hud}
            avgRttMs={avgRttMs}
            onVaultChange={setVault}
            onUpdateConfig={handleUpdateConfig}
            onToast={showToast}
          />
        )}
        {activeTab === 'vault' && (
          <VaultTab
            vault={vault}
            onVaultChange={setVault}
            onToast={showToast}
          />
        )}
        {activeTab === 'keys' && (
          <KeyPoolTab
            keyPool={keyPool}
            onKeysChange={setKeyPool}
            onRefresh={async () => {
              const snap = await getAppSnapshot();
              applySnapshot(snap);
            }}
            onToast={showToast}
          />
        )}
        {activeTab === 'dictionary' && (
          <DictionaryTab
            config={config}
            onUpdateConfig={handleUpdateConfig}
            onToast={showToast}
          />
        )}
        {activeTab === 'settings' && (
          <SettingsTab
            config={config}
            microphones={microphones}
            update={update}
            onUpdateInfo={setUpdate}
            onMicrophonesChange={setMicrophones}
            onUpdateConfig={handleUpdateConfig}
            onToast={showToast}
          />
        )}
      </main>

      {toast && (
        <div
          className={`toast-banner ${toast.kind === 'error' ? 'error' : ''}`}
          role="status"
          aria-live="polite"
        >
          {toast.kind === 'error' ? (
            <AlertCircle size={15} color="var(--accent-danger)" />
          ) : (
            <CheckCircle2 size={15} color="var(--accent-emerald)" />
          )}
          <span>{toast.message}</span>
        </div>
      )}
    </div>
  );
}
