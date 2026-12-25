import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { createIdleHud, DEFAULT_APP_CONFIG, getBrowserPreview } from './mockPreview';
import type {
  ApiKeyPoolSnapshot,
  ApiKeyPublicInfo,
  AppConfig,
  AppSnapshot,
  AudioLevelsPayload,
  HudState,
  HudStatus,
  HydrogenStatusSnapshot,
  HydrogenSyncOutcome,
  KeyTestResult,
  MicrophoneDevice,
  MicTestLevel,
  PortableConfigBundle,
  RotationStrategy,
  SimulateHudParams,
  UpdateInfo,
  VaultComparison,
  VaultEntry,
} from './types';

export function hasTauri(): boolean {
  if (typeof window === 'undefined') return false;
  const win = window as unknown as Record<string, unknown>;
  return Boolean(win.__TAURI_INTERNALS__ || win.__TAURI__);
}

function normalizeHudState(raw: unknown, fallbackMode: AppConfig['transcriptionMode'] = 'VERBATIM'): HudState {
  if (!raw || typeof raw !== 'object') {
    return createIdleHud(fallbackMode);
  }
  const r = raw as Record<string, unknown>;
  const status = ((r.status ?? r.state ?? r.phase ?? 'idle') as string).toLowerCase() as HudStatus;
  return {
    status,
    mode: ((r.mode ?? fallbackMode) as AppConfig['transcriptionMode']),
    activeSlot: (r.activeSlot ?? r.active_slot ?? r.slot ?? null) as number | null,
    fromSlot: (r.fromSlot ?? r.from_slot ?? null) as number | null,
    toSlot: (r.toSlot ?? r.to_slot ?? null) as number | null,
    interimText: String(r.interimText ?? r.interim_text ?? ''),
    finalText: String(r.finalText ?? r.final_text ?? ''),
    detectedLanguage: (r.detectedLanguage ?? r.detected_language ?? null) as string | null,
    targetApp: (r.targetApp ?? r.target_app ?? null) as string | null,
    message: (r.message ?? null) as string | null,
    startedAtMs: (r.startedAtMs ?? r.started_at_ms ?? null) as number | null,
    elapsedMs: Number(r.elapsedMs ?? r.elapsed_ms ?? 0),
    sessionRecovered: Boolean(r.sessionRecovered ?? r.session_recovered ?? false),
    isVoiceEdit: Boolean(r.isVoiceEdit ?? r.is_voice_edit ?? false),
    micSilent: Boolean(r.micSilent),
  };
}

function normalizeKeyPool(raw: unknown): ApiKeyPoolSnapshot {
  if (Array.isArray(raw)) {
    return { strategy: 'priority', slots: raw as ApiKeyPublicInfo[] };
  }
  if (raw && typeof raw === 'object') {
    const obj = raw as Record<string, unknown>;
    const slots = (obj.slots ?? obj.keys ?? []) as ApiKeyPublicInfo[];
    return {
      strategy: ((obj.strategy ?? 'priority') as RotationStrategy),
      slots,
      configuredCount: obj.configuredCount as number | undefined,
      healthyCount: obj.healthyCount as number | undefined,
      finalPassResetsAt: obj.finalPassResetsAt as number | null | undefined,
    };
  }
  return { strategy: 'priority', slots: [] };
}

function normalizeMicrophones(raw: unknown): MicrophoneDevice[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((item, idx) => {
    if (typeof item === 'string') {
      return { id: item, name: item, isDefault: idx === 0 };
    }
    const obj = item as Record<string, unknown>;
    const id = String(obj.id ?? obj.name ?? `mic-${idx}`);
    const name = String(obj.name ?? obj.label ?? id);
    return {
      id,
      name,
      isDefault: Boolean(obj.isDefault ?? obj.is_default ?? false),
    };
  });
}

export function normalizeHudStyle(raw?: string | null): AppConfig['hudStyle'] {
  switch (raw) {
    case 'wispr_minimal':
    case 'liquid_minimal':
      return 'liquid_minimal';
    case 'aura_wave':
    case 'aura_ribbon':
      return 'aura_ribbon';
    case 'compact_bar':
    case 'compact_pulse':
      return 'compact_pulse';
    case 'prism_wave':
    case 'orbital_dots':
    case 'mercury_drop':
    case 'aurora_veil':
    case 'pulse_ring':
    case 'zen_line':
    case 'velvet_bars':
    case 'ember_spark':
    case 'crystal_eq':
      return raw;
    default:
      return 'liquid_minimal';
  }
}

export function normalizeConfig(raw?: Partial<AppConfig> | null): AppConfig {
  const src = raw ?? {};
  return {
    ...DEFAULT_APP_CONFIG,
    ...src,
    vadMode: src.vadMode ?? DEFAULT_APP_CONFIG.vadMode,
    hudStyle: normalizeHudStyle(src.hudStyle as string | undefined),
    pillSize: src.pillSize ?? DEFAULT_APP_CONFIG.pillSize,
    soundEffectsEnabled: src.soundEffectsEnabled ?? DEFAULT_APP_CONFIG.soundEffectsEnabled,
    liveTypingMode: src.liveTypingMode ?? DEFAULT_APP_CONFIG.liveTypingMode,
    hydrogenVocab: {
      ...DEFAULT_APP_CONFIG.hydrogenVocab,
      ...(src.hydrogenVocab ?? {}),
    },
  };
}

function normalizeSnapshot(raw: unknown): AppSnapshot {
  const obj = (raw ?? {}) as Record<string, unknown>;
  const config = normalizeConfig((obj.config ?? {}) as Partial<AppConfig>);
  const keyPool = normalizeKeyPool(obj.keyPool ?? obj.key_pool ?? obj.keys);
  const vault = ((obj.vault ?? obj.vaultEntries ?? obj.vault_entries ?? []) as VaultEntry[]);
  const hud = normalizeHudState(obj.hud ?? obj.hudState ?? obj.hud_state, config.transcriptionMode);
  const hydrogenStatus = (obj.hydrogenStatus ?? obj.hydrogen_status) as
    | HydrogenStatusSnapshot
    | undefined;
  const microphones = normalizeMicrophones(obj.microphones ?? []);

  const healthyLatencies = keyPool.slots
    .filter((s) => s.hasKey && s.enabled && s.health === 'healthy' && s.latencyEmaMs != null)
    .map((s) => s.latencyEmaMs as number);

  const avgRttMs =
    (obj.avgRttMs as number | null | undefined) ??
    (healthyLatencies.length > 0
      ? Math.round(healthyLatencies.reduce((a, b) => a + b, 0) / healthyLatencies.length)
      : null);

  return {
    config,
    keyPool,
    vault,
    hud,
    hydrogenStatus,
    microphones,
    trayActive: Boolean(obj.trayActive ?? obj.tray_active ?? true),
    modelId: String(obj.modelId ?? obj.model_id ?? 'gemini-transcribe-live-1'),
    avgRttMs,
    update: (obj.update ?? null) as UpdateInfo | null,
  };
}

export async function getAppSnapshot(): Promise<AppSnapshot> {
  if (!hasTauri()) {
    return getBrowserPreview().getSnapshot();
  }
  const raw = await invoke<unknown>('get_app_snapshot');
  return normalizeSnapshot(raw);
}

export async function startDictation(sourceText?: string | null): Promise<void> {
  if (!hasTauri()) {
    return getBrowserPreview().startDictation(sourceText);
  }
  await invoke('start_dictation', { sourceText: sourceText ?? null });
}

export async function stopDictation(): Promise<void> {
  if (!hasTauri()) {
    return getBrowserPreview().stopDictation();
  }
  await invoke('stop_dictation');
}

export async function cancelDictation(): Promise<void> {
  if (!hasTauri()) {
    return getBrowserPreview().cancelDictation();
  }
  await invoke('cancel_dictation');
}

export async function simulateHudState(params: SimulateHudParams): Promise<void> {
  if (!hasTauri()) {
    return getBrowserPreview().simulateHudState(params);
  }
  await invoke('simulate_hud_state', {
    status: params.status,
    state: params.status,
    message: params.message ?? null,
    targetApp: params.targetApp ?? null,
    activeSlot: params.activeSlot ?? null,
    fromSlot: params.fromSlot ?? null,
    toSlot: params.toSlot ?? null,
    interimText: params.interimText ?? null,
    finalText: params.finalText ?? null,
    detectedLanguage: params.detectedLanguage ?? null,
    mode: params.mode ?? null,
  });
}

export async function showStudioWindow(): Promise<void> {
  if (!hasTauri()) return;
  await invoke('show_studio_window');
}

export async function hideOverlayWindow(): Promise<void> {
  if (!hasTauri()) {
    await getBrowserPreview().simulateHudState({ status: 'idle' });
    return;
  }
  await invoke('hide_overlay_window');
}

export async function setOverlayVisible(visible: boolean): Promise<void> {
  if (!hasTauri()) {
    if (visible) {
      await getBrowserPreview().simulateHudState({ status: 'listening' });
    } else {
      await getBrowserPreview().simulateHudState({ status: 'idle' });
    }
    return;
  }
  await invoke('set_overlay_visible', { visible });
}

export async function saveConfig(config: AppConfig): Promise<AppConfig> {
  if (!hasTauri()) {
    return getBrowserPreview().saveConfig(config);
  }
  const saved = await invoke<AppConfig>('save_config', { config });
  return saved ?? config;
}

export async function setApiKey(
  slot: number,
  key: string | null,
  label?: string | null,
  enabled?: boolean | null
): Promise<ApiKeyPoolSnapshot> {
  if (!hasTauri()) {
    return getBrowserPreview().setApiKey(slot, key ?? '', label, enabled);
  }
  const trimmed = key?.trim() ?? '';
  if (trimmed) {
    const res = await invoke<unknown>('set_api_key', {
      slot,
      key: trimmed,
      label: label ?? null,
      enabled: enabled ?? null,
    });
    return normalizeKeyPool(res);
  }
  try {
    const res = await invoke<unknown>('set_api_key', {
      slot,
      key: null,
      label: label ?? null,
      enabled: enabled ?? null,
    });
    return normalizeKeyPool(res);
  } catch {
    const res = await invoke<unknown>('set_api_key', {
      slot,
      key: '',
      label: label ?? null,
      enabled: enabled ?? null,
    });
    return normalizeKeyPool(res);
  }
}

export async function clearApiKey(slot: number): Promise<ApiKeyPoolSnapshot> {
  if (!hasTauri()) {
    return getBrowserPreview().clearApiKey(slot);
  }
  const res = await invoke<unknown>('clear_api_key', { slot });
  return normalizeKeyPool(res);
}

export async function setRotationStrategy(strategy: RotationStrategy): Promise<ApiKeyPoolSnapshot> {
  if (!hasTauri()) {
    return getBrowserPreview().setRotationStrategy(strategy);
  }
  const res = await invoke<unknown>('set_rotation_strategy', { strategy });
  return normalizeKeyPool(res);
}

export async function testApiKeySlot(slot: number): Promise<KeyTestResult> {
  if (!hasTauri()) {
    return getBrowserPreview().testApiKeySlot(slot);
  }
  return invoke<KeyTestResult>('test_api_key_slot', { slot });
}

export async function testAllApiKeys(): Promise<KeyTestResult[]> {
  if (!hasTauri()) {
    return getBrowserPreview().testAllApiKeys();
  }
  return invoke<KeyTestResult[]>('test_all_api_keys');
}

export async function listVaultEntries(): Promise<VaultEntry[]> {
  if (!hasTauri()) {
    return getBrowserPreview().listVaultEntries();
  }
  return invoke<VaultEntry[]>('list_vault_entries');
}

export async function getVaultAudioBase64(id: string): Promise<string> {
  const raw = !hasTauri()
    ? getBrowserPreview().getVaultAudioBase64(id)
    : await invoke<string>('get_vault_audio_base64', { id });

  const commaIdx = raw.indexOf(',');
  return raw.startsWith('data:') && commaIdx >= 0 ? raw.slice(commaIdx + 1) : raw;
}

export async function getAppIconsMap(): Promise<Record<string, string>> {
  if (!hasTauri()) {
    return {};
  }
  try {
    return await invoke<Record<string, string>>('get_app_icons_map');
  } catch {
    return {};
  }
}

export async function retranscribeVaultEntry(id: string): Promise<VaultEntry> {
  if (!hasTauri()) {
    return getBrowserPreview().retranscribeVaultEntry(id);
  }
  return invoke<VaultEntry>('retranscribe_vault_entry', { id });
}

/** Runs one recording through the old and the new method. Uses the user's keys, saves nothing. */
export async function compareVaultEntry(id: string, translate: boolean): Promise<VaultComparison> {
  if (!hasTauri()) {
    return getBrowserPreview().compareVaultEntry(id, translate);
  }
  return invoke<VaultComparison>('compare_vault_entry', { id, translate });
}

export async function deleteVaultEntry(id: string): Promise<boolean> {
  if (!hasTauri()) {
    return getBrowserPreview().deleteVaultEntry(id);
  }
  return invoke<boolean>('delete_vault_entry', { id });
}

export async function listMicrophones(): Promise<MicrophoneDevice[]> {
  if (!hasTauri()) {
    return getBrowserPreview().getSnapshot().microphones;
  }
  const raw = await invoke<unknown>('list_microphones');
  return normalizeMicrophones(raw);
}

/** Listens for a few seconds and reports the loudness. Returns the name of the microphone. */
export async function startMicTest(device: string | null): Promise<string> {
  if (!hasTauri()) return getBrowserPreview().startMicTest(device);
  return invoke<string>('start_mic_test', { device });
}

export async function stopMicTest(): Promise<void> {
  if (!hasTauri()) return getBrowserPreview().stopMicTest();
  await invoke('stop_mic_test');
}

export async function onMicTest(cb: (level: MicTestLevel) => void): Promise<UnlistenFn> {
  if (!hasTauri()) return getBrowserPreview().onMicTest(cb);
  return listen<MicTestLevel>('kotha://mic-test', (ev) => cb(ev.payload));
}

export async function checkForUpdatesNow(): Promise<UpdateInfo> {
  if (!hasTauri()) return getBrowserPreview().checkForUpdates();
  return invoke<UpdateInfo>('check_for_updates_now');
}

export async function onUpdateInfo(cb: (info: UpdateInfo) => void): Promise<UnlistenFn> {
  if (!hasTauri()) return () => {};
  return listen<UpdateInfo>('kotha://update-info', (ev) => cb(ev.payload));
}

export async function exportPortableConfig(): Promise<PortableConfigBundle> {
  if (!hasTauri()) {
    return getBrowserPreview().exportPortableConfig();
  }
  const raw = await invoke<PortableConfigBundle | string>('export_portable_config');
  if (typeof raw === 'string') {
    return JSON.parse(raw) as PortableConfigBundle;
  }
  return raw;
}

export async function importPortableConfig(
  bundleOrJson: string | PortableConfigBundle
): Promise<AppConfig> {
  if (!hasTauri()) {
    return getBrowserPreview().importPortableConfig(bundleOrJson);
  }
  const jsonText =
    typeof bundleOrJson === 'string' ? bundleOrJson : JSON.stringify(bundleOrJson);
  const parsed =
    typeof bundleOrJson === 'string'
      ? (JSON.parse(bundleOrJson) as PortableConfigBundle | AppConfig)
      : bundleOrJson;
  const bundleObj: PortableConfigBundle =
    'config' in parsed
      ? parsed
      : { exportedAt: new Date().toISOString(), config: parsed };

  try {
    return await invoke<AppConfig>('import_portable_config', {
      bundleJson: jsonText,
      json: jsonText,
      bundle: bundleObj,
    });
  } catch {
    return saveConfig(bundleObj.config);
  }
}

export async function copyToClipboard(text: string): Promise<void> {
  if (!hasTauri()) {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
    }
    return;
  }
  try {
    await invoke('copy_to_clipboard', { text });
  } catch {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
    }
  }
}

// Event subscriptions
export async function onHudState(cb: (state: HudState) => void): Promise<UnlistenFn> {
  if (!hasTauri()) {
    return getBrowserPreview().onHud(cb);
  }
  return listen<unknown>('kotha://hud-state', (ev) => {
    cb(normalizeHudState(ev.payload));
  });
}

export async function onAudioLevels(cb: (levels: AudioLevelsPayload) => void): Promise<UnlistenFn> {
  if (!hasTauri()) {
    return getBrowserPreview().onLevels(cb);
  }
  return listen<unknown>('kotha://audio-levels', (ev) => {
    const p = ev.payload;
    if (Array.isArray(p)) {
      const bars = p.map(Number);
      const rms = bars.length ? bars.reduce((a, b) => a + b, 0) / bars.length : 0;
      cb({ rms, bars });
      return;
    }
    const obj = (p ?? {}) as Record<string, unknown>;
    const bars = Array.isArray(obj.bars) ? (obj.bars as number[]) : [];
    cb({
      rms: Number(obj.rms ?? 0),
      bars,
      rmsDbfs: obj.rmsDbfs as number | undefined,
    });
  });
}

export async function onVaultUpdated(cb: (entries?: VaultEntry[]) => void): Promise<UnlistenFn> {
  if (!hasTauri()) {
    return getBrowserPreview().onVault((entries) => cb(entries));
  }
  return listen<unknown>('kotha://vault-updated', (ev) => {
    if (Array.isArray(ev.payload)) {
      cb(ev.payload as VaultEntry[]);
    } else {
      cb(undefined);
    }
  });
}

export async function onKeysUpdated(cb: (pool?: ApiKeyPoolSnapshot) => void): Promise<UnlistenFn> {
  if (!hasTauri()) {
    return getBrowserPreview().onKeys((pool) => cb(pool));
  }
  return listen<unknown>('kotha://keys-updated', (ev) => {
    if (ev.payload) {
      cb(normalizeKeyPool(ev.payload));
    } else {
      cb(undefined);
    }
  });
}

export async function onConfigUpdated(cb: (config?: AppConfig) => void): Promise<UnlistenFn> {
  if (!hasTauri()) {
    return getBrowserPreview().onConfig((cfg) => cb(normalizeConfig(cfg)));
  }
  return listen<unknown>('kotha://config-updated', (ev) => {
    if (ev.payload && typeof ev.payload === 'object') {
      const p = ev.payload as Record<string, unknown>;
      cb(normalizeConfig((p.config ?? p) as Partial<AppConfig>));
    } else {
      cb(undefined);
    }
  });
}

export async function toggleDictation(): Promise<void> {
  if (!hasTauri()) {
    return getBrowserPreview().toggleDictation();
  }
  await invoke('toggle_dictation');
}

export async function setOverlayHitRect(rect: {
  x: number;
  y: number;
  width: number;
  height: number;
}): Promise<void> {
  if (!hasTauri()) {
    return;
  }
  await invoke('set_overlay_hit_rect', rect);
}

export async function getHydrogenStatus(): Promise<HydrogenStatusSnapshot> {
  if (!hasTauri()) {
    return getBrowserPreview().getHydrogenStatus();
  }
  return invoke<HydrogenStatusSnapshot>('get_hydrogen_status');
}

export async function runHydrogenVocabSyncNow(): Promise<HydrogenSyncOutcome> {
  if (!hasTauri()) {
    return getBrowserPreview().runHydrogenVocabSyncNow();
  }
  return invoke<HydrogenSyncOutcome>('run_hydrogen_vocab_sync_now');
}

export async function onHydrogenUpdated(
  cb: (status: HydrogenStatusSnapshot) => void
): Promise<UnlistenFn> {
  if (!hasTauri()) {
    return getBrowserPreview().onHydrogen(cb);
  }
  return listen<HydrogenStatusSnapshot>('kotha://hydrogen-updated', (ev) => {
    if (ev.payload) {
      cb(ev.payload);
    }
  });
}

export async function setHotkeysSuspended(suspended: boolean): Promise<void> {
  if (!hasTauri()) {
    return;
  }
  await invoke('set_hotkeys_suspended', { suspended });
}

export async function revealVaultEntryInExplorer(id: string): Promise<void> {
  if (!hasTauri()) return;
  await invoke('reveal_vault_entry_in_explorer', { id });
}

export async function openVaultFolder(): Promise<void> {
  if (!hasTauri()) return;
  await invoke('open_vault_folder');
}

export async function getVaultFolderPath(): Promise<string> {
  if (!hasTauri()) return '~/.local/share/Kotha/vault';
  return invoke<string>('get_vault_folder_path');
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!hasTauri()) {
    window.open(url, '_blank', 'noopener,noreferrer');
    return;
  }
  await invoke('open_external_url', { url });
}

export async function translateText(
  text: string,
  targetLanguage?: string
): Promise<string> {
  if (!hasTauri()) return text;
  return invoke<string>('translate_text', {
    text,
    targetLanguage: targetLanguage ?? null,
  });
}
