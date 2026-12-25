export type TranscriptionMode = 'SMART' | 'VERBATIM';
export type VadMode = 'manual' | 'auto';
export type PasteStrategy = 'auto_detect' | 'clipboard_paste' | 'direct_unicode';
export type PillPosition = 'bottom_center' | 'top_center' | 'bottom_right';
export type PillSize = 'micro' | 'compact' | 'standard';
export type LiveTypingMode = 'off' | 'live_smart' | 'live_direct';
export type HudStyle =
  | 'liquid_minimal'
  | 'aura_ribbon'
  | 'compact_pulse'
  | 'prism_wave'
  | 'orbital_dots'
  | 'mercury_drop'
  | 'aurora_veil'
  | 'pulse_ring'
  | 'zen_line'
  | 'velvet_bars'
  | 'ember_spark'
  | 'crystal_eq';
export type AppTheme = 'system' | 'light' | 'dark';

export type RotationStrategy = 'healthiest' | 'round_robin' | 'priority';
export type KeyHealth = 'untested' | 'healthy' | 'cooldown' | 'invalid';
export type KeyFailureKind = 'rate_limited' | 'transient' | 'invalid_auth';

export type HudStatus =
  | 'idle'
  | 'connecting'
  | 'listening'
  | 'processing'
  | 'recovering'
  | 'inserted'
  | 'copied_fallback'
  | 'error';

export type StudioTab = 'overview' | 'vault' | 'keys' | 'dictionary' | 'settings';

export interface PasteProfile {
  id: string;
  appName: string;
  matchPatterns: string[];
  strategy: PasteStrategy;
  prePasteDelayMs: number;
  restoreDelayMs: number;
  useShiftPaste: boolean;
  shiftEnterNewlines: boolean;
}

export interface TextSnippet {
  trigger: string;
  replacement: string;
}

export interface HydrogenVocabConfig {
  enabled: boolean;
  intervalMinutes: number;
  maxRequestsPerKeyPerDay: number;
  maxVocabularySize: number;
}

export interface HydrogenStatusSnapshot {
  enabled: boolean;
  intervalMinutes: number;
  maxRequestsPerKeyPerDay: number;
  vocabCount: number;
  vocabLimit: number;
  dailyRequestsUsed: number;
  dailyRequestsCapacity: number;
  activeSlot: number | null;
  lastRunAt: string | null;
  lastSyncedAt: string | null;
  lastAddedTerms: string[];
  totalTermsLearned: number;
  lastError: string | null;
}

export interface HydrogenSyncOutcome {
  addedTerms: string[];
  usedSlot: number | null;
  skippedReason: string | null;
  vocabTotal: number;
}

export interface AppConfig {
  schemaVersion: number;
  pushToTalkShortcut: string;
  toggleShortcut: string;
  microphoneDevice: string | null;
  transcriptionMode: TranscriptionMode;
  vadMode: VadMode;
  languageCodes: string[];
  customVocabulary: string[];
  snippets: TextSnippet[];
  pasteProfiles: PasteProfile[];
  defaultPasteStrategy: PasteStrategy;
  restoreClipboard: boolean;
  launchAtStartup: boolean;
  showTrayNotifications: boolean;
  pillPosition: PillPosition;
  hudStyle: HudStyle;
  pillSize: PillSize;
  showInterimCaption: boolean;
  keepIdlePillDocked: boolean;
  soundEffectsEnabled: boolean;
  liveTypingMode: LiveTypingMode;
  audioVaultRetentionDays: number;
  theme: AppTheme;
  banglaPhoneticEnabled: boolean;
  hydrogenVocab: HydrogenVocabConfig;
  vaultDir?: string | null;
  translateShortcut?: string;
  translateTargetLanguage?: string;
  /** Empty = the app chooses. */
  translateModel?: string;
  finalPassEnabled?: boolean;
  liveGlass?: boolean;
  pillMotion?: 'auto' | 'always' | 'calm';
  checkForUpdates?: boolean;
  hasSeenOnboarding?: boolean;
}

export interface PortableConfigBundle {
  exportedAt: string;
  config: AppConfig;
}

export interface ApiKeyPublicInfo {
  slot: number;
  label: string;
  maskedKey: string;
  keyFormat: string;
  hasKey: boolean;
  enabled: boolean;
  health: KeyHealth;
  latencyEmaMs: number | null;
  successCount: number;
  errorCount: number;
  cooldownRemainingSecs: number;
  lastUsedAt: string | null;
  lastTestedAt: string | null;
  lastError: string | null;
}

export interface ApiKeyPoolSnapshot {
  strategy: RotationStrategy;
  slots: ApiKeyPublicInfo[];
  configuredCount?: number;
  healthyCount?: number;
  /** When the careful second pass works again (ms), if every key has used up its limit for it. */
  finalPassResetsAt?: number | null;
}

export interface KeyTestResult {
  slot: number | null;
  ok: boolean;
  model: string;
  latencyMs: number | null;
  httpOk: boolean;
  wsSetupOk: boolean;
  failureKind: KeyFailureKind | null;
  message: string;
}

export interface VaultEntry {
  id: string;
  createdAt: string;
  wavFilename: string;
  durationMs: number;
  rmsDbfs: number;
  transcript: string;
  detectedLanguage: string | null;
  mode: TranscriptionMode;
  targetApp: string | null;
  targetAppIcon?: string | null;
  insertionStatus: string;
  apiKeySlot: number | null;
  sessionRecovered: boolean;
  wordCount: number;
  translateTo?: string;
}

export interface ComparedText {
  name: string;
  text: string | null;
  error: string | null;
  elapsedMs: number;
}

export interface VaultComparison {
  transcripts: ComparedText[];
  translations: ComparedText[];
}

export interface HudState {
  status: HudStatus;
  mode: TranscriptionMode;
  activeSlot: number | null;
  fromSlot: number | null;
  toSlot: number | null;
  interimText: string;
  finalText: string;
  detectedLanguage: string | null;
  targetApp: string | null;
  message: string | null;
  startedAtMs: number | null;
  elapsedMs: number;
  sessionRecovered: boolean;
  isVoiceEdit: boolean;
  micSilent?: boolean;
}

export interface UpdateInfo {
  current: string;
  latest: string | null;
  newer: boolean;
  publishedAt: string | null;
  page: string;
}

export interface MicTestLevel {
  dbfs: number;
  running: boolean;
}

export interface AudioLevelsPayload {
  rms: number;
  bars: number[];
  rmsDbfs?: number;
}

export interface MicrophoneDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface AppSnapshot {
  config: AppConfig;
  keyPool: ApiKeyPoolSnapshot;
  vault: VaultEntry[];
  hud: HudState;
  hydrogenStatus?: HydrogenStatusSnapshot;
  microphones: MicrophoneDevice[];
  trayActive: boolean;
  modelId: string;
  avgRttMs: number | null;
  update?: UpdateInfo | null;
}

export interface SimulateHudParams {
  status: HudStatus;
  message?: string | null;
  targetApp?: string | null;
  activeSlot?: number | null;
  fromSlot?: number | null;
  toSlot?: number | null;
  interimText?: string | null;
  finalText?: string | null;
  detectedLanguage?: string | null;
  mode?: TranscriptionMode;
}
