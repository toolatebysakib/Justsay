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
  PasteProfile,
  PortableConfigBundle,
  RotationStrategy,
  SimulateHudParams,
  UpdateInfo,
  VaultComparison,
  VaultEntry,
} from './types';

const STORAGE_KEY = 'kotha_browser_preview_v5';
const BUS_CHANNEL = 'kotha-preview-bus';

export const DEFAULT_PASTE_PROFILES: PasteProfile[] = [
  {
    id: 'whatsapp',
    appName: 'WhatsApp',
    matchPatterns: ['whatsapp'],
    strategy: 'clipboard_paste',
    prePasteDelayMs: 60,
    restoreDelayMs: 580,
    useShiftPaste: false,
    shiftEnterNewlines: true,
  },
  {
    id: 'instagram',
    appName: 'Instagram',
    matchPatterns: ['instagram'],
    strategy: 'clipboard_paste',
    prePasteDelayMs: 45,
    restoreDelayMs: 460,
    useShiftPaste: false,
    shiftEnterNewlines: true,
  },
  {
    id: 'claude',
    appName: 'Claude Desktop / Web',
    matchPatterns: ['claude', 'anthropic'],
    strategy: 'clipboard_paste',
    prePasteDelayMs: 40,
    restoreDelayMs: 420,
    useShiftPaste: false,
    shiftEnterNewlines: true,
  },
  {
    id: 'terminals',
    appName: 'Terminals (Windows Terminal / iTerm / GNOME)',
    matchPatterns: [
      'windowsterminal',
      'wt.exe',
      'cmd.exe',
      'powershell',
      'pwsh',
      'alacritty',
      'kitty',
      'wezterm',
      'gnome-terminal',
      'konsole',
      'iterm',
      'terminal',
    ],
    strategy: 'clipboard_paste',
    prePasteDelayMs: 40,
    restoreDelayMs: 420,
    useShiftPaste: true,
    shiftEnterNewlines: false,
  },
  {
    id: 'vscode',
    appName: 'VS Code / Editors',
    matchPatterns: ['code.exe', 'code', 'cursor', 'zed'],
    strategy: 'clipboard_paste',
    prePasteDelayMs: 35,
    restoreDelayMs: 380,
    useShiftPaste: false,
    shiftEnterNewlines: false,
  },
];

export const DEFAULT_APP_CONFIG: AppConfig = {
  schemaVersion: 5,
  pushToTalkShortcut: 'Right Alt',
  toggleShortcut: 'Right Ctrl+Right Alt',
  microphoneDevice: null,
  transcriptionMode: 'VERBATIM',
  finalPassEnabled: true,
  liveGlass: true,
  pillMotion: 'auto',
  translateModel: '',
  checkForUpdates: true,
  vadMode: 'auto',
  languageCodes: [],
  customVocabulary: [
    'Kotha',
    'Gemini',
    'WhatsApp',
    'Instagram',
    'Claude',
    'Banglish',
    'bKash',
    'Nagad',
    'Pathao',
    'Dhaka',
    'Chittagong',
    'Tauri',
    'TypeScript',
    'Antigravity',
    'Rust',
    'WebSocket',
    'Dashboard',
    'Screenshot',
  ],
  snippets: [
    { trigger: 'my email', replacement: 'team@kotha.app' },
    { trigger: 'meeting link', replacement: 'https://meet.google.com/kotha-sync' },
    { trigger: 'my address', replacement: 'Banani, Road 11, Dhaka 1213' },
    { trigger: 'sign off', replacement: 'Thanks & regards, Kotha Team' },
  ],
  pasteProfiles: DEFAULT_PASTE_PROFILES,
  defaultPasteStrategy: 'auto_detect',
  restoreClipboard: true,
  launchAtStartup: true,
  showTrayNotifications: false,
  pillPosition: 'top_center',
  hudStyle: 'liquid_minimal',
  pillSize: 'compact',
  showInterimCaption: false,
  keepIdlePillDocked: true,
  soundEffectsEnabled: true,
  liveTypingMode: 'off',
  audioVaultRetentionDays: 30,
  theme: 'system',
  banglaPhoneticEnabled: true,
  hydrogenVocab: {
    enabled: false,
    intervalMinutes: 12,
    maxRequestsPerKeyPerDay: 20,
    maxVocabularySize: 1000,
  },
};

const now = Date.now();

function buildInitialSlots(): ApiKeyPublicInfo[] {
  return [
    {
      slot: 1,
      label: 'Primary Studio (Demo)',
      maskedKey: 'AQ.demo••••0001',
      keyFormat: 'AI Studio (AQ)',
      hasKey: true,
      enabled: true,
      health: 'healthy',
      latencyEmaMs: 118,
      successCount: 42,
      errorCount: 0,
      cooldownRemainingSecs: 0,
      lastUsedAt: new Date(now - 1000 * 60 * 6).toISOString(),
      lastTestedAt: new Date(now - 1000 * 60 * 14).toISOString(),
      lastError: null,
    },
    {
      slot: 2,
      label: 'Backup Failover (Demo)',
      maskedKey: 'AIza••••0002',
      keyFormat: 'AI Studio (AIza)',
      hasKey: true,
      enabled: true,
      health: 'healthy',
      latencyEmaMs: 146,
      successCount: 19,
      errorCount: 1,
      cooldownRemainingSecs: 0,
      lastUsedAt: new Date(now - 1000 * 60 * 42).toISOString(),
      lastTestedAt: new Date(now - 1000 * 60 * 14).toISOString(),
      lastError: null,
    },
    {
      slot: 3,
      label: 'Overflow Slot (Demo)',
      maskedKey: 'AQ.demo••••0003',
      keyFormat: 'AI Studio (AQ)',
      hasKey: true,
      enabled: true,
      health: 'cooldown',
      latencyEmaMs: 184,
      successCount: 7,
      errorCount: 2,
      cooldownRemainingSecs: 24,
      lastUsedAt: new Date(now - 1000 * 60 * 95).toISOString(),
      lastTestedAt: new Date(now - 1000 * 60 * 14).toISOString(),
      lastError: 'Simulated 429 burst cooldown',
    },
    {
      slot: 4,
      label: 'Key #4',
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
    },
    {
      slot: 5,
      label: 'Key #5',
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
    },
  ];
}

function buildInitialVault(): VaultEntry[] {
  return [
    {
      id: 'preview-rec-1',
      createdAt: new Date(now - 1000 * 60 * 7).toISOString(),
      wavFilename: 'preview-rec-1.wav',
      durationMs: 4200,
      rmsDbfs: -18.4,
      transcript: 'আমি এখনই Gemini Transcribe Live ব্যবহার করে অফিসে যাচ্ছি, পৌঁছাতে ১৫ মিনিট লাগবে।',
      detectedLanguage: 'bn-BD',
      mode: 'SMART',
      targetApp: 'WhatsApp',
      insertionStatus: 'Inserted',
      apiKeySlot: 1,
      sessionRecovered: false,
      wordCount: 13,
    },
    {
      id: 'preview-rec-2',
      createdAt: new Date(now - 1000 * 60 * 38).toISOString(),
      wavFilename: 'preview-rec-2.wav',
      durationMs: 8600,
      rmsDbfs: -16.1,
      transcript:
        'Refactor the WebSocket reconnection loop so PCM frames stay buffered in memory and automatically replay to slot two if slot one hits a transient disconnect.',
      detectedLanguage: 'en-US',
      mode: 'SMART',
      targetApp: 'Claude Desktop / Web',
      insertionStatus: 'Inserted',
      apiKeySlot: 2,
      sessionRecovered: true,
      wordCount: 25,
    },
    {
      id: 'preview-rec-3',
      createdAt: new Date(now - 1000 * 60 * 110).toISOString(),
      wavFilename: 'preview-rec-3.wav',
      durationMs: 3400,
      rmsDbfs: -21.0,
      transcript: 'দারুণ হয়েছে! সন্ধ্যায় দেখা হচ্ছে, কফি নিয়ে কথা বলব।',
      detectedLanguage: 'bn-BD',
      mode: 'SMART',
      targetApp: 'Instagram',
      insertionStatus: 'Copied — Ctrl+V',
      apiKeySlot: 1,
      sessionRecovered: false,
      wordCount: 9,
    },
    {
      id: 'preview-rec-4',
      createdAt: new Date(now - 1000 * 60 * 215).toISOString(),
      wavFilename: 'preview-rec-4.wav',
      durationMs: 4900,
      rmsDbfs: -19.3,
      transcript: 'cargo test -p kotha-core -- --nocapture',
      detectedLanguage: 'en-US',
      mode: 'VERBATIM',
      targetApp: 'Terminals (Windows Terminal / iTerm / GNOME)',
      insertionStatus: 'Inserted',
      apiKeySlot: 1,
      sessionRecovered: false,
      wordCount: 6,
    },
  ];
}

export function createIdleHud(mode: AppConfig['transcriptionMode'] = 'VERBATIM'): HudState {
  return {
    status: 'idle',
    mode,
    activeSlot: 1,
    fromSlot: null,
    toSlot: null,
    interimText: '',
    finalText: '',
    detectedLanguage: null,
    targetApp: null,
    message: null,
    startedAtMs: null,
    elapsedMs: 0,
    sessionRecovered: false,
    isVoiceEdit: false,
  };
}

interface PreviewPersistedState {
  config: AppConfig;
  keyPool: ApiKeyPoolSnapshot;
  vault: VaultEntry[];
  hud: HudState;
}

const PREVIEW_MICS: MicrophoneDevice[] = [
  { id: 'default', name: 'System Default Microphone', isDefault: true },
  { id: 'built-in-array', name: 'Studio Array Mic (Built-in)', isDefault: false },
  { id: 'usb-condenser', name: 'USB Studio Condenser (48kHz)', isDefault: false },
];

type BusListener<T> = (payload: T) => void;

class BrowserPreviewController {
  private state: PreviewPersistedState;
  private channel: BroadcastChannel | null = null;
  private hudListeners = new Set<BusListener<HudState>>();
  private levelsListeners = new Set<BusListener<AudioLevelsPayload>>();
  private vaultListeners = new Set<BusListener<VaultEntry[]>>();
  private keysListeners = new Set<BusListener<ApiKeyPoolSnapshot>>();
  private configListeners = new Set<BusListener<AppConfig>>();
  private hydrogenListeners = new Set<BusListener<HydrogenStatusSnapshot>>();

  private activeSessionTimer: number | null = null;
  private levelRafOrInterval: number | null = null;
  private micStream: MediaStream | null = null;
  private audioContext: AudioContext | null = null;
  private analyser: AnalyserNode | null = null;
  private sessionStartTime = 0;
  private sessionSourceText: string | null = null;
  private activeSamplePhraseIndex = 0;
  private wavCache = new Map<string, string>();
  private cooldownTicker: number | null = null;
  private hydrogenRequestsToday = 0;
  private hydrogenLastSyncedAt: string | null = null;
  private hydrogenLastAddedTerms: string[] = [];
  private hydrogenTotalLearned = 0;

  constructor() {
    this.state = this.loadState();
    if (typeof BroadcastChannel !== 'undefined') {
      this.channel = new BroadcastChannel(BUS_CHANNEL);
      this.channel.onmessage = (ev) => {
        const msg = ev.data as { kind: string; payload: unknown };
        if (!msg || !msg.kind) return;
        if (msg.kind === 'hud') {
          this.state.hud = msg.payload as HudState;
          this.hudListeners.forEach((cb) => cb(this.state.hud));
        } else if (msg.kind === 'levels') {
          this.levelsListeners.forEach((cb) => cb(msg.payload as AudioLevelsPayload));
        } else if (msg.kind === 'vault') {
          this.state.vault = msg.payload as VaultEntry[];
          this.vaultListeners.forEach((cb) => cb(this.state.vault));
        } else if (msg.kind === 'keys') {
          this.state.keyPool = msg.payload as ApiKeyPoolSnapshot;
          this.keysListeners.forEach((cb) => cb(this.state.keyPool));
        } else if (msg.kind === 'config') {
          this.state.config = msg.payload as AppConfig;
          this.configListeners.forEach((cb) => cb(this.state.config));
        } else if (msg.kind === 'hydrogen') {
          this.hydrogenListeners.forEach((cb) => cb(msg.payload as HydrogenStatusSnapshot));
        }
      };
    }

    if (typeof window !== 'undefined') {
      this.cooldownTicker = window.setInterval(() => {
        let changed = false;
        const slots = this.state.keyPool.slots.map((slot) => {
          if (slot.health === 'cooldown' && slot.cooldownRemainingSecs > 0) {
            changed = true;
            const next = slot.cooldownRemainingSecs - 1;
            if (next <= 0) {
              return { ...slot, health: 'healthy' as const, cooldownRemainingSecs: 0 };
            }
            return { ...slot, cooldownRemainingSecs: next };
          }
          return slot;
        });
        if (changed) {
          this.state.keyPool = { ...this.state.keyPool, slots };
          this.persistAndEmit('keys', this.state.keyPool);
        }
      }, 1000);
    }
  }

  private loadState(): PreviewPersistedState {
    if (typeof localStorage !== 'undefined') {
      try {
        const raw = localStorage.getItem(STORAGE_KEY);
        if (raw) {
          const parsed = JSON.parse(raw) as PreviewPersistedState;
          if (parsed?.config && parsed?.keyPool && Array.isArray(parsed?.vault)) {
            return {
              ...parsed,
              config: {
                ...structuredClone(DEFAULT_APP_CONFIG),
                ...parsed.config,
                hydrogenVocab: {
                  ...structuredClone(DEFAULT_APP_CONFIG.hydrogenVocab),
                  ...parsed.config.hydrogenVocab,
                },
              },
              hud: parsed.hud ?? createIdleHud(parsed.config.transcriptionMode),
            };
          }
        }
      } catch {
        // Ignore corrupted preview cache
      }
    }
    return {
      config: structuredClone(DEFAULT_APP_CONFIG),
      keyPool: {
        strategy: 'priority',
        slots: buildInitialSlots(),
      },
      vault: buildInitialVault(),
      hud: createIdleHud(DEFAULT_APP_CONFIG.transcriptionMode),
    };
  }

  private persist(): void {
    if (typeof localStorage !== 'undefined') {
      try {
        localStorage.setItem(STORAGE_KEY, JSON.stringify(this.state));
      } catch {
        // Ignore storage quota errors
      }
    }
  }

  private persistAndEmit(
    kind: 'hud' | 'vault' | 'keys' | 'config' | 'levels' | 'hydrogen',
    payload: unknown
  ): void {
    if (kind !== 'levels' && kind !== 'hydrogen') {
      this.persist();
    }
    this.channel?.postMessage({ kind, payload });
    if (kind === 'hud') this.hudListeners.forEach((cb) => cb(payload as HudState));
    if (kind === 'levels') this.levelsListeners.forEach((cb) => cb(payload as AudioLevelsPayload));
    if (kind === 'vault') this.vaultListeners.forEach((cb) => cb(payload as VaultEntry[]));
    if (kind === 'keys') this.keysListeners.forEach((cb) => cb(payload as ApiKeyPoolSnapshot));
    if (kind === 'config') this.configListeners.forEach((cb) => cb(payload as AppConfig));
    if (kind === 'hydrogen') {
      this.hydrogenListeners.forEach((cb) => cb(payload as HydrogenStatusSnapshot));
    }
  }

  getSnapshot(): AppSnapshot {
    const healthyLatencies = this.state.keyPool.slots
      .filter((s) => s.hasKey && s.enabled && s.health === 'healthy' && s.latencyEmaMs != null)
      .map((s) => s.latencyEmaMs as number);
    const avgRttMs =
      healthyLatencies.length > 0
        ? Math.round(healthyLatencies.reduce((a, b) => a + b, 0) / healthyLatencies.length)
        : null;

    return {
      config: this.state.config,
      keyPool: this.state.keyPool,
      vault: this.state.vault,
      hud: this.state.hud,
      hydrogenStatus: this.getHydrogenStatus(),
      microphones: PREVIEW_MICS,
      trayActive: true,
      modelId: 'gemini-transcribe-live-1',
      avgRttMs,
    };
  }

  onHud(cb: BusListener<HudState>): () => void {
    this.hudListeners.add(cb);
    return () => this.hudListeners.delete(cb);
  }

  onLevels(cb: BusListener<AudioLevelsPayload>): () => void {
    this.levelsListeners.add(cb);
    return () => this.levelsListeners.delete(cb);
  }

  onVault(cb: BusListener<VaultEntry[]>): () => void {
    this.vaultListeners.add(cb);
    return () => this.vaultListeners.delete(cb);
  }

  onKeys(cb: BusListener<ApiKeyPoolSnapshot>): () => void {
    this.keysListeners.add(cb);
    return () => this.keysListeners.delete(cb);
  }

  onConfig(cb: BusListener<AppConfig>): () => void {
    this.configListeners.add(cb);
    return () => this.configListeners.delete(cb);
  }

  onHydrogen(cb: BusListener<HydrogenStatusSnapshot>): () => void {
    this.hydrogenListeners.add(cb);
    return () => this.hydrogenListeners.delete(cb);
  }

  private pickActiveSlot(): number {
    const enabled = this.state.keyPool.slots.filter(
      (s) => s.hasKey && s.enabled && s.health !== 'invalid'
    );
    if (enabled.length === 0) return 1;
    const healthy = enabled.find((s) => s.health === 'healthy');
    return (healthy ?? enabled[0]).slot;
  }

  async startDictation(sourceText?: string | null): Promise<void> {
    this.stopMediaCapture();
    if (this.activeSessionTimer) {
      window.clearInterval(this.activeSessionTimer);
      this.activeSessionTimer = null;
    }

    const slot = this.pickActiveSlot();
    this.sessionSourceText = sourceText?.trim() ? sourceText.trim() : null;
    this.sessionStartTime = Date.now();

    const connectingHud: HudState = {
      status: 'connecting',
      mode: this.state.config.transcriptionMode,
      activeSlot: slot,
      fromSlot: null,
      toSlot: null,
      interimText: '',
      finalText: '',
      detectedLanguage: null,
      targetApp: 'Kotha Live Studio',
      message: null,
      startedAtMs: this.sessionStartTime,
      elapsedMs: 0,
      sessionRecovered: false,
      isVoiceEdit: Boolean(this.sessionSourceText && this.state.config.transcriptionMode === 'SMART'),
    };
    this.state.hud = connectingHud;
    this.persistAndEmit('hud', connectingHud);

    await this.tryStartWebAudioMic();

    const sampleStreams = this.sessionSourceText && this.state.config.transcriptionMode === 'SMART'
      ? [
          {
            lang: 'en-US',
            steps: [
              'Make it',
              'Make it cleaner and',
              'Make it cleaner and ready for',
            ],
            final: `${this.sessionSourceText} — Updated cleanly via Kotha SMART voice editing.`,
          },
        ]
      : [
          {
            lang: 'bn-BD',
            steps: [
              'আমি এখন',
              'আমি এখন কথা স্টুডিওতে',
              'আমি এখন কথা স্টুডিওতে বাংলা এবং English',
              'আমি এখন কথা স্টুডিওতে বাংলা এবং English একসাথে বলছি',
            ],
            final: 'আমি এখন কথা স্টুডিওতে বাংলা এবং English একসাথে ডিক্টেট করছি।',
          },
          {
            lang: 'en-US',
            steps: [
              'Testing real-time',
              'Testing real-time streaming',
              'Testing real-time streaming with Gemini',
              'Testing real-time streaming with Gemini Transcribe Live One',
            ],
            final:
              'Testing real-time streaming with Gemini Transcribe Live One across the five-key rotation pool.',
          },
        ];

    const chosen = sampleStreams[this.activeSamplePhraseIndex % sampleStreams.length];
    this.activeSamplePhraseIndex += 1;

    window.setTimeout(() => {
      if (this.state.hud.status !== 'connecting') return;
      const listeningHud: HudState = {
        ...this.state.hud,
        status: 'listening',
        message: null,
        startedAtMs: Date.now(),
      };
      this.state.hud = listeningHud;
      this.persistAndEmit('hud', listeningHud);

      let stepIdx = 0;
      this.activeSessionTimer = window.setInterval(() => {
        if (this.state.hud.status !== 'listening') return;
        const elapsedMs = Date.now() - (this.state.hud.startedAtMs ?? Date.now());
        const nextInterim = chosen.steps[Math.min(stepIdx, chosen.steps.length - 1)];
        stepIdx += 1;
        this.state.hud = {
          ...this.state.hud,
          elapsedMs,
          interimText: nextInterim,
          detectedLanguage: chosen.lang,
        };
        this.persistAndEmit('hud', this.state.hud);
      }, 650);

      // Keep final script stashed on hud for stopDictation
      this.pendingFinal = { text: chosen.final, lang: chosen.lang };
    }, 380);
  }

  private pendingFinal: { text: string; lang: string } = {
    text: 'আমি এখন কথা স্টুডিওতে বাংলা এবং English একসাথে ডিক্টেট করছি।',
    lang: 'bn-BD',
  };

  async toggleDictation(): Promise<void> {
    if (this.state.hud.status === 'listening' || this.state.hud.status === 'connecting') {
      await this.stopDictation();
    } else if (this.state.hud.status === 'idle') {
      await this.startDictation();
    }
  }

  async stopDictation(): Promise<void> {
    if (this.activeSessionTimer) {
      window.clearInterval(this.activeSessionTimer);
      this.activeSessionTimer = null;
    }
    this.stopMediaCapture();

    const slot = this.state.hud.activeSlot ?? this.pickActiveSlot();
    const durationMs = Math.max(1200, Date.now() - (this.state.hud.startedAtMs ?? Date.now()));
    this.state.hud = {
      ...this.state.hud,
      status: 'processing',
      message: null,
    };
    this.persistAndEmit('hud', this.state.hud);

    window.setTimeout(() => {
      const id = `preview-${Date.now()}`;
      const text = this.pendingFinal.text;
      const newEntry: VaultEntry = {
        id,
        createdAt: new Date().toISOString(),
        wavFilename: `${id}.wav`,
        durationMs,
        rmsDbfs: -17.6,
        transcript: text,
        detectedLanguage: this.pendingFinal.lang,
        mode: this.state.config.transcriptionMode,
        targetApp: 'Kotha Live Studio',
        insertionStatus: 'Inserted',
        apiKeySlot: slot,
        sessionRecovered: false,
        wordCount: text.split(/\s+/).filter(Boolean).length,
      };
      this.state.vault = [newEntry, ...this.state.vault];
      this.persistAndEmit('vault', this.state.vault);

      this.state.hud = {
        ...this.state.hud,
        status: 'inserted',
        interimText: '',
        finalText: text,
        detectedLanguage: this.pendingFinal.lang,
        targetApp: 'Kotha Live Studio',
        message: null,
        elapsedMs: durationMs,
      };
      this.persistAndEmit('hud', this.state.hud);
    }, 520);
  }

  async cancelDictation(): Promise<void> {
    if (this.activeSessionTimer) {
      window.clearInterval(this.activeSessionTimer);
      this.activeSessionTimer = null;
    }
    this.stopMediaCapture();
    this.state.hud = createIdleHud(this.state.config.transcriptionMode);
    this.persistAndEmit('hud', this.state.hud);
  }

  async simulateHudState(params: SimulateHudParams): Promise<void> {
    if (this.activeSessionTimer) {
      window.clearInterval(this.activeSessionTimer);
      this.activeSessionTimer = null;
    }
    this.stopMediaCapture();

    const status: HudStatus = params.status;
    const mode = params.mode ?? this.state.config.transcriptionMode;
    const activeSlot = params.activeSlot ?? 1;

    if (status === 'listening') {
      this.startSyntheticLevels();
    }

    const defaultsByStatus: Record<HudStatus, Partial<HudState>> = {
      idle: {
        interimText: '',
        finalText: '',
        message: null,
        startedAtMs: null,
        elapsedMs: 0,
      },
      connecting: {
        interimText: '',
        message: null,
      },
      listening: {
        interimText:
          params.interimText ?? 'আমি এখন Gemini Transcribe Live দিয়ে বাংলা ও English লিখছি',
        detectedLanguage: params.detectedLanguage ?? 'bn-BD',
        message: null,
        startedAtMs: Date.now(),
      },
      processing: {
        interimText: '',
        message: null,
      },
      recovering: {
        fromSlot: params.fromSlot ?? 1,
        toSlot: params.toSlot ?? 2,
        activeSlot: params.toSlot ?? 2,
        interimText: '',
        sessionRecovered: true,
        message: 'Reconnecting',
      },
      inserted: {
        interimText: '',
        finalText:
          params.finalText ??
          'আমি এখন অফিসে যাচ্ছি, ১৫ মিনিটের মধ্যে মিটিং শুরু করব।',
        targetApp: params.targetApp ?? 'WhatsApp',
        message: null,
      },
      copied_fallback: {
        interimText: '',
        finalText: params.finalText ?? 'Copied transcript safely to clipboard.',
        message: params.message ?? 'Copied',
      },
      error: {
        interimText: '',
        message: params.message ?? 'All keys busy',
      },
    };

    this.state.hud = {
      ...createIdleHud(mode),
      ...defaultsByStatus[status],
      status,
      mode,
      activeSlot: params.toSlot ?? activeSlot,
      fromSlot: params.fromSlot ?? defaultsByStatus[status].fromSlot ?? null,
      toSlot: params.toSlot ?? defaultsByStatus[status].toSlot ?? null,
      targetApp: params.targetApp ?? defaultsByStatus[status].targetApp ?? null,
      message: params.message ?? defaultsByStatus[status].message ?? null,
    };
    this.persistAndEmit('hud', this.state.hud);
  }

  private async tryStartWebAudioMic(): Promise<void> {
    if (typeof navigator !== 'undefined' && navigator.mediaDevices?.getUserMedia) {
      try {
        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        this.micStream = stream;
        const ctx = new AudioContext();
        this.audioContext = ctx;
        const source = ctx.createMediaStreamSource(stream);
        const analyser = ctx.createAnalyser();
        analyser.fftSize = 64;
        analyser.smoothingTimeConstant = 0.72;
        source.connect(analyser);
        this.analyser = analyser;

        const freq = new Uint8Array(analyser.frequencyBinCount);
        this.levelRafOrInterval = window.setInterval(() => {
          if (!this.analyser) return;
          this.analyser.getByteFrequencyData(freq);
          const bars: number[] = [];
          let sum = 0;
          for (let i = 0; i < 24; i += 1) {
            const idx = Math.floor((i / 24) * freq.length);
            const v = Math.min(1, (freq[idx] ?? 0) / 190);
            const shaped = Math.max(0.06, Math.sqrt(v));
            bars.push(shaped);
            sum += v;
          }
          const rms = Math.min(1, sum / 24);
          this.persistAndEmit('levels', { rms, bars });
        }, 32);
        return;
      } catch {
        // Fall through to clean synthetic waveform
      }
    }
    this.startSyntheticLevels();
  }

  private startSyntheticLevels(): void {
    if (this.levelRafOrInterval) {
      window.clearInterval(this.levelRafOrInterval);
    }
    let phase = 0;
    this.levelRafOrInterval = window.setInterval(() => {
      phase += 0.24;
      const speechBurst = 0.45 + 0.45 * Math.max(0, Math.sin(phase * 0.55) + 0.4 * Math.cos(phase * 1.1));
      const bars: number[] = [];
      let sum = 0;
      for (let i = 0; i < 24; i += 1) {
        const centerDist = Math.abs(i - 11.5) / 12;
        const envelope = 1 - centerDist * 0.52;
        const wave = 0.5 + 0.5 * Math.sin(phase * 1.4 + i * 0.52) * Math.cos(phase * 0.7 - i * 0.28);
        const val = Math.max(0.08, Math.min(1, speechBurst * envelope * (0.35 + 0.65 * wave)));
        bars.push(val);
        sum += val;
      }
      this.persistAndEmit('levels', { rms: sum / 24, bars });
    }, 33);
  }

  private stopMediaCapture(): void {
    if (this.levelRafOrInterval) {
      window.clearInterval(this.levelRafOrInterval);
      this.levelRafOrInterval = null;
    }
    if (this.micStream) {
      this.micStream.getTracks().forEach((t) => t.stop());
      this.micStream = null;
    }
    if (this.audioContext) {
      void this.audioContext.close();
      this.audioContext = null;
    }
    this.analyser = null;
    this.persistAndEmit('levels', { rms: 0, bars: new Array(24).fill(0) });
  }

  saveConfig(config: AppConfig): AppConfig {
    this.state.config = { ...config };
    this.persistAndEmit('config', this.state.config);
    return this.state.config;
  }

  setApiKey(
    slot: number,
    key: string,
    label?: string | null,
    enabled?: boolean | null
  ): ApiKeyPoolSnapshot {
    const trimmed = key.trim();
    const slots = this.state.keyPool.slots.map((s) => {
      if (s.slot !== slot) return s;
      const nextLabel = label && label.trim() ? label.trim() : s.label;
      const nextEnabled = enabled ?? s.enabled;
      if (!trimmed) {
        return {
          ...s,
          label: nextLabel,
          enabled: nextEnabled,
        };
      }
      const keyFormat = trimmed.startsWith('AQ.')
        ? 'AI Studio (AQ)'
        : trimmed.startsWith('AIza')
          ? 'AI Studio (AIza)'
          : 'Custom Key';
      const maskedKey =
        trimmed.length <= 10
          ? '••••••••'
          : `${trimmed.slice(0, 6)}••••${trimmed.slice(-4)}`;
      return {
        ...s,
        label: nextLabel,
        maskedKey,
        keyFormat,
        hasKey: true,
        enabled: nextEnabled,
        health: 'untested' as const,
        latencyEmaMs: null,
        cooldownRemainingSecs: 0,
        lastError: null,
      };
    });
    this.state.keyPool = { ...this.state.keyPool, slots };
    this.persistAndEmit('keys', this.state.keyPool);
    return this.state.keyPool;
  }

  clearApiKey(slot: number): ApiKeyPoolSnapshot {
    const slots = this.state.keyPool.slots.map((s) =>
      s.slot === slot
        ? {
            ...s,
            maskedKey: '',
            keyFormat: 'Empty',
            hasKey: false,
            health: 'untested' as const,
            latencyEmaMs: null,
            cooldownRemainingSecs: 0,
            lastError: null,
          }
        : s
    );
    this.state.keyPool = { ...this.state.keyPool, slots };
    this.persistAndEmit('keys', this.state.keyPool);
    return this.state.keyPool;
  }

  setRotationStrategy(strategy: RotationStrategy): ApiKeyPoolSnapshot {
    this.state.keyPool = { ...this.state.keyPool, strategy };
    this.persistAndEmit('keys', this.state.keyPool);
    return this.state.keyPool;
  }

  async testApiKeySlot(slot: number): Promise<KeyTestResult> {
    await new Promise((r) => setTimeout(r, 420));
    const current = this.state.keyPool.slots.find((s) => s.slot === slot);
    if (!current || !current.hasKey) {
      return {
        slot,
        ok: false,
        model: 'gemini-transcribe-live-1',
        latencyMs: null,
        httpOk: false,
        wsSetupOk: false,
        failureKind: 'invalid_auth',
        message: 'API key is empty.',
      };
    }

    const rtt = 108 + slot * 19;
    const isSimulatedInvalid = current.label.toLowerCase().includes('invalid');
    const nowIso = new Date().toISOString();

    const slots = this.state.keyPool.slots.map((s) => {
      if (s.slot !== slot) return s;
      if (isSimulatedInvalid) {
        return {
          ...s,
          health: 'invalid' as const,
          errorCount: s.errorCount + 1,
          lastTestedAt: nowIso,
          lastError: 'HTTP 403: API key not valid',
        };
      }
      return {
        ...s,
        health: 'healthy' as const,
        latencyEmaMs: rtt,
        cooldownRemainingSecs: 0,
        lastTestedAt: nowIso,
        lastError: null,
      };
    });
    this.state.keyPool = { ...this.state.keyPool, slots };
    this.persistAndEmit('keys', this.state.keyPool);

    return {
      slot,
      ok: !isSimulatedInvalid,
      model: 'gemini-transcribe-live-1',
      latencyMs: isSimulatedInvalid ? null : rtt,
      httpOk: !isSimulatedInvalid,
      wsSetupOk: !isSimulatedInvalid,
      failureKind: isSimulatedInvalid ? 'invalid_auth' : null,
      message: isSimulatedInvalid ? 'HTTP 403: API key not valid' : `Verified (${rtt} ms RTT)`,
    };
  }

  async testAllApiKeys(): Promise<KeyTestResult[]> {
    const results: KeyTestResult[] = [];
    for (const slot of this.state.keyPool.slots) {
      if (slot.hasKey && slot.enabled) {
        results.push(await this.testApiKeySlot(slot.slot));
      }
    }
    return results;
  }

  listVaultEntries(): VaultEntry[] {
    return this.state.vault;
  }

  getVaultAudioBase64(id: string): string {
    const cached = this.wavCache.get(id);
    if (cached) return cached;
    const entry = this.state.vault.find((v) => v.id === id);
    const durationMs = Math.min(Math.max(entry?.durationMs ?? 2400, 1200), 9000);
    const b64 = generateSynthesizedWavBase64(durationMs, id);
    this.wavCache.set(id, b64);
    return b64;
  }

  async compareVaultEntry(id: string, translate: boolean): Promise<VaultComparison> {
    await new Promise((r) => setTimeout(r, 900));
    const text = this.state.vault.find((entry) => entry.id === id)?.transcript ?? '';
    return {
      transcripts: [
        { name: 'Version 2.4.0 (live, Smart)', text: text.replace(/^\S+\s/, ''), error: null, elapsedMs: 4100 },
        { name: 'Now (final pass)', text, error: null, elapsedMs: 1900 },
      ],
      translations: translate
        ? [
            { name: 'Translation of the old text (gemini-3.5-flash-lite)', text: 'Sample translation.', error: null, elapsedMs: 900 },
            { name: 'Translation of the new text', text: null, error: 'Sample error: limit reached on every key.', elapsedMs: 700 },
          ]
        : [],
    };
  }

  async retranscribeVaultEntry(id: string): Promise<VaultEntry> {
    await new Promise((r) => setTimeout(r, 650));
    const nextSlot = this.pickActiveSlot();
    let updated: VaultEntry | null = null;
    this.state.vault = this.state.vault.map((entry) => {
      if (entry.id !== id) return entry;
      updated = {
        ...entry,
        apiKeySlot: nextSlot,
        sessionRecovered: true,
        transcript: entry.transcript.endsWith('✓')
          ? entry.transcript
          : entry.transcript,
      };
      return updated;
    });
    if (!updated) {
      throw new Error(`Vault entry ${id} not found`);
    }
    this.persistAndEmit('vault', this.state.vault);
    return updated;
  }

  deleteVaultEntry(id: string): boolean {
    const before = this.state.vault.length;
    this.state.vault = this.state.vault.filter((e) => e.id !== id);
    this.wavCache.delete(id);
    this.persistAndEmit('vault', this.state.vault);
    return this.state.vault.length !== before;
  }

  private micTestTimer = 0;
  private micTestListeners = new Set<(level: MicTestLevel) => void>();

  async startMicTest(device: string | null): Promise<string> {
    this.stopMicTest();
    const started = Date.now();
    this.micTestTimer = window.setInterval(() => {
      const t = (Date.now() - started) / 1000;
      if (t > 12) return this.stopMicTest();
      const dbfs = -58 + 34 * Math.abs(Math.sin(t * 2.4)) * Math.min(1, t);
      this.micTestListeners.forEach((cb) => cb({ dbfs, running: true }));
    }, 100);
    return device ?? 'Sample microphone';
  }

  stopMicTest(): void {
    window.clearInterval(this.micTestTimer);
    this.micTestListeners.forEach((cb) => cb({ dbfs: -120, running: false }));
  }

  onMicTest(cb: (level: MicTestLevel) => void): () => void {
    this.micTestListeners.add(cb);
    return () => this.micTestListeners.delete(cb);
  }

  /** `?update` in the address shows the notice. */
  async checkForUpdates(): Promise<UpdateInfo> {
    const newer = new URLSearchParams(window.location.search).has('update');
    return {
      current: __APP_VERSION__,
      latest: newer ? '9.9.9' : __APP_VERSION__,
      newer,
      publishedAt: new Date().toISOString(),
      page: 'https://justsay.sakibulhasan.bd/#download',
    };
  }

  exportPortableConfig(): PortableConfigBundle {
    return {
      exportedAt: new Date().toISOString(),
      config: this.state.config,
    };
  }

  importPortableConfig(bundleOrJson: string | PortableConfigBundle): AppConfig {
    const parsed =
      typeof bundleOrJson === 'string'
        ? (JSON.parse(bundleOrJson) as PortableConfigBundle | AppConfig)
        : bundleOrJson;
    const nextCfg = 'config' in parsed ? parsed.config : parsed;
    return this.saveConfig({
      ...DEFAULT_APP_CONFIG,
      ...nextCfg,
    });
  }

  getHydrogenStatus(): HydrogenStatusSnapshot {
    const cfg = this.state.config;
    const configured = this.state.keyPool.slots.filter((s) => s.hasKey && s.enabled);
    const activeSlot = configured[0]?.slot ?? null;
    const maxPerKey = cfg.hydrogenVocab?.maxRequestsPerKeyPerDay ?? 20;
    return {
      enabled: cfg.hydrogenVocab?.enabled ?? false,
      intervalMinutes: cfg.hydrogenVocab?.intervalMinutes ?? 12,
      maxRequestsPerKeyPerDay: maxPerKey,
      vocabCount: cfg.customVocabulary.length,
      vocabLimit: cfg.hydrogenVocab?.maxVocabularySize ?? 1000,
      dailyRequestsUsed: this.hydrogenRequestsToday,
      dailyRequestsCapacity: configured.length * maxPerKey,
      activeSlot,
      lastRunAt: this.hydrogenLastSyncedAt,
      lastSyncedAt: this.hydrogenLastSyncedAt,
      lastAddedTerms: this.hydrogenLastAddedTerms,
      totalTermsLearned: this.hydrogenTotalLearned,
      lastError: null,
    };
  }

  async runHydrogenVocabSyncNow(): Promise<HydrogenSyncOutcome> {
    await new Promise((r) => setTimeout(r, 320));
    const existing = new Set(this.state.config.customVocabulary.map((w) => w.toLowerCase()));
    const candidates = ['Wispr Flow', 'Hotkey', 'Markdown', 'Antigravity'];
    const added = candidates.filter((c) => !existing.has(c.toLowerCase())).slice(0, 2);
    const cap = this.state.config.hydrogenVocab?.maxVocabularySize ?? 1000;
    const nextVocab = [...this.state.config.customVocabulary, ...added].slice(0, cap);

    this.hydrogenRequestsToday += 1;
    this.hydrogenLastSyncedAt = new Date().toISOString();
    if (added.length > 0) {
      this.hydrogenLastAddedTerms = added;
      this.hydrogenTotalLearned += added.length;
      this.state.config = { ...this.state.config, customVocabulary: nextVocab };
      this.persistAndEmit('config', this.state.config);
    }
    this.persistAndEmit('hydrogen', this.getHydrogenStatus());

    return {
      addedTerms: added,
      usedSlot: 1,
      skippedReason: added.length === 0 ? 'All detected English terms already saved' : null,
      vocabTotal: nextVocab.length,
    };
  }

  dispose(): void {
    if (this.cooldownTicker) window.clearInterval(this.cooldownTicker);
    this.stopMediaCapture();
    this.channel?.close();
  }
}

function generateSynthesizedWavBase64(durationMs: number, seedStr: string): string {
  const sampleRate = 16000;
  const totalSamples = Math.floor((sampleRate * durationMs) / 1000);
  const dataBytes = totalSamples * 2;
  const buffer = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buffer);

  const writeStr = (offset: number, str: string) => {
    for (let i = 0; i < str.length; i += 1) {
      view.setUint8(offset + i, str.charCodeAt(i));
    }
  };

  writeStr(0, 'RIFF');
  view.setUint32(4, 36 + dataBytes, true);
  writeStr(8, 'WAVE');
  writeStr(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, 'data');
  view.setUint32(40, dataBytes, true);

  let seed = 0;
  for (let i = 0; i < seedStr.length; i += 1) {
    seed = (seed * 31 + seedStr.charCodeAt(i)) % 997;
  }
  const baseHz = 185 + (seed % 70);

  for (let i = 0; i < totalSamples; i += 1) {
    const t = i / sampleRate;
    const syllableGate = Math.max(0, Math.sin(t * 7.5 + seed) * 0.65 + 0.35);
    const fadeIn = Math.min(1, t / 0.06);
    const fadeOut = Math.min(1, (durationMs / 1000 - t) / 0.08);
    const amp = 0.16 * syllableGate * fadeIn * fadeOut;
    const sample =
      Math.sin(2 * Math.PI * baseHz * t) * 0.65 +
      Math.sin(2 * Math.PI * (baseHz * 1.498) * t) * 0.35;
    const pcm16 = Math.max(-32767, Math.min(32767, Math.round(sample * amp * 32767)));
    view.setInt16(44 + i * 2, pcm16, true);
  }

  const bytes = new Uint8Array(buffer);
  let binary = '';
  const chunkSize = 8192;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

let singleton: BrowserPreviewController | null = null;
export function getBrowserPreview(): BrowserPreviewController {
  if (!singleton) {
    singleton = new BrowserPreviewController();
  }
  return singleton;
}
