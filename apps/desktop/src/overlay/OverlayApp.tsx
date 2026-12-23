import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { AlertCircle, Check, Languages, Sparkles } from 'lucide-react';
import { HUD_DESIGNS } from '../components/HudDesignPicker';
import { WaveformCanvas } from '../components/WaveformCanvas';
import { buildLiquidGlassDisplacementMap } from '../lib/liquidGlass';
import { createIdleHud, DEFAULT_APP_CONFIG } from '../lib/mockPreview';
import {
  getAppSnapshot,
  hasTauri,
  onAudioLevels,
  onConfigUpdated,
  onHudState,
  setOverlayHitRect,
  showStudioWindow,
  simulateHudState,
  toggleDictation,
} from '../lib/tauri';
import type {
  AppConfig,
  AudioLevelsPayload,
  HudState,
  HudStatus,
  HudStyle,
  PillSize,
} from '../lib/types';

function applyThemeAttribute(theme: AppConfig['theme']) {
  const root = document.documentElement;
  if (theme === 'system') {
    root.removeAttribute('data-theme');
  } else {
    root.setAttribute('data-theme', theme);
  }
}

const PREVIEW_STATES: Array<{ status: HudStatus; label: string }> = [
  { status: 'idle', label: 'Idle' },
  { status: 'listening', label: 'Listening' },
  { status: 'processing', label: 'Processing' },
  { status: 'inserted', label: 'Inserted' },
  { status: 'copied_fallback', label: 'Copied' },
  { status: 'error', label: 'Error' },
];

const PILL_SIZES: Array<{ id: PillSize; label: string }> = [
  { id: 'micro', label: 'Micro' },
  { id: 'compact', label: 'Compact' },
  { id: 'standard', label: 'Standard' },
];

export function OverlayApp() {
  const [config, setConfig] = useState<AppConfig>(DEFAULT_APP_CONFIG);
  const [hud, setHud] = useState<HudState>(() => createIdleHud('SMART'));
  const [levels, setLevels] = useState<AudioLevelsPayload>({
    rms: 0,
    bars: new Array(24).fill(0),
  });
  const [previewStyleOverride, setPreviewStyleOverride] = useState<HudStyle | null>(null);
  const [previewSizeOverride, setPreviewSizeOverride] = useState<PillSize | null>(null);
  const [glassMapUrl, setGlassMapUrl] = useState<string>('');

  const pillRef = useRef<HTMLButtonElement | null>(null);
  const isBrowserPreview = !hasTauri();
  const hudStyle: HudStyle = previewStyleOverride ?? config.hudStyle ?? 'liquid_minimal';
  const pillSize: PillSize = previewSizeOverride ?? config.pillSize ?? 'compact';

  useEffect(() => {
    setGlassMapUrl(buildLiquidGlassDisplacementMap(256, 96, 0.48, 1.5));
  }, []);

  useEffect(() => {
    let mounted = true;
    const unsubs: Array<() => void> = [];

    const boot = async () => {
      try {
        const snap = await getAppSnapshot();
        if (!mounted) return;
        setConfig(snap.config);
        setHud(snap.hud);
        applyThemeAttribute(snap.config.theme);
      } catch {
        // Safe fallback inside transparent window
      }

      unsubs.push(
        await onHudState((next) => {
          if (mounted) setHud(next);
        })
      );
      unsubs.push(
        await onAudioLevels((next) => {
          if (mounted) setLevels(next);
        })
      );
      unsubs.push(
        await onConfigUpdated((nextCfg) => {
          if (mounted && nextCfg) {
            setConfig(nextCfg);
            applyThemeAttribute(nextCfg.theme);
          }
        })
      );
    };

    void boot();
    return () => {
      mounted = false;
      unsubs.forEach((u) => u());
    };
  }, []);

  const syncHitRect = useCallback(() => {
    const el = pillRef.current;
    if (!el || isBrowserPreview) return;
    const r = el.getBoundingClientRect();
    void setOverlayHitRect({
      x: r.left,
      y: r.top,
      width: r.width,
      height: r.height,
    });
  }, [isBrowserPreview]);

  useLayoutEffect(() => {
    syncHitRect();
    const id = window.requestAnimationFrame(syncHitRect);
    return () => window.cancelAnimationFrame(id);
  }, [hud.status, hudStyle, pillSize, hud.message, syncHitRect]);

  useEffect(() => {
    const el = pillRef.current;
    if (!el || isBrowserPreview || typeof ResizeObserver === 'undefined') return;
    const obs = new ResizeObserver(() => syncHitRect());
    obs.observe(el);
    return () => obs.disconnect();
  }, [isBrowserPreview, syncHitRect]);

  const handlePillClick = useCallback(() => {
    // A missing or rejected key can only be fixed in the app, not by trying again.
    if (hud.status === 'error' && /\bkey\b/i.test(hud.message ?? '')) void showStudioWindow();
    else void toggleDictation();
  }, [hud.status, hud.message]);

  const isListening = hud.status === 'listening' || hud.status === 'recovering';
  const isRecovering = hud.status === 'recovering';
  const isProcessing = hud.status === 'processing' || hud.status === 'connecting';
  const isCompactSuccess = hud.status === 'inserted';
  const isTranslating = hud.message === 'TRANSLATE' && (isListening || isProcessing);

  const waveDimensions =
    pillSize === 'micro'
      ? { w: 60, h: 18 }
      : pillSize === 'standard'
        ? { w: 96, h: 26 }
        : { w: 78, h: 22 };

  return (
    <div className="overlay-stage" data-preview={isBrowserPreview ? 'true' : 'false'}>
      <button
        ref={pillRef}
        type="button"
        className={`hud-pill state-${hud.status} style-${hudStyle} size-${pillSize} ${isTranslating ? 'is-translating' : ''}`}
        onClick={handlePillClick}
        aria-label={isListening ? 'Stop dictation' : 'Click to toggle hands-free dictation'}
        title={isListening ? 'Click to stop' : 'Click for hands-free dictation'}
      >
        {hud.status === 'idle' && (
          <span className="idle-shimmer" aria-hidden="true">
            <span className="idle-glint" />
          </span>
        )}

        {isProcessing && (
          <div className="hud-proc" aria-hidden="true">
            <span className="hud-proc-orb">
              <svg className="hud-proc-ring" viewBox="0 0 20 20" fill="none">
                <circle
                  cx="10"
                  cy="10"
                  r="7.5"
                  stroke="currentColor"
                  strokeOpacity="0.18"
                  strokeWidth="1.8"
                />
                <path
                  d="M10 2.5a7.5 7.5 0 0 1 7.5 7.5"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                />
              </svg>
              {isTranslating ? (
                <Languages size={9} strokeWidth={2.4} className="hud-proc-glyph" />
              ) : (
                <Sparkles size={9} strokeWidth={2.4} className="hud-proc-glyph" />
              )}
            </span>
            <span className="hud-proc-track">
              <span className="hud-proc-runner" />
            </span>
          </div>
        )}

        {isListening && (
          <div className="hud-wave-wrap">
            {isTranslating && <Languages size={12} strokeWidth={2.2} className="hud-translate-icon" />}
            <WaveformCanvas
              bars={levels.bars}
              rms={levels.rms}
              active={true}
              recovering={isRecovering}
              styleVariant={hudStyle}
              monochrome={true}
              width={waveDimensions.w}
              height={waveDimensions.h}
            />
          </div>
        )}

        {isCompactSuccess && (
          <span className="hud-check-only" aria-label="Inserted">
            <svg
              className="hud-check-svg"
              width="15"
              height="15"
              viewBox="0 0 16 16"
              fill="none"
              aria-hidden="true"
            >
              <path
                d="M3.2 8.4L6.5 11.7L12.8 4.8"
                stroke="currentColor"
                strokeWidth="2.4"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </span>
        )}

        {hud.status === 'copied_fallback' && (
          <span className="hud-short-badge copied">
            <Check size={12} strokeWidth={2.6} />
            <span>{hud.message || 'Copied'}</span>
          </span>
        )}

        {hud.status === 'error' && (
          <span className="hud-short-badge error">
            <AlertCircle size={12} strokeWidth={2.4} />
            <span>{hud.message || 'Error'}</span>
          </span>
        )}
      </button>

      {isBrowserPreview && (
        <div className="preview-toolbar" aria-label="HUD design preview">
          <div className="preview-group">
            {PILL_SIZES.map((sz) => (
              <button
                key={sz.id}
                type="button"
                className={`preview-chip ${pillSize === sz.id ? 'active' : ''}`}
                onClick={() => setPreviewSizeOverride(sz.id)}
              >
                {sz.label}
              </button>
            ))}
            <span className="preview-sep" />
            {PREVIEW_STATES.map((item) => (
              <button
                key={item.status}
                type="button"
                className={`preview-chip ${hud.status === item.status ? 'active' : ''}`}
                onClick={() => void simulateHudState({ status: item.status })}
              >
                {item.label}
              </button>
            ))}
          </div>
          <div className="preview-group">
            {HUD_DESIGNS.map((d) => (
              <button
                key={d.id}
                type="button"
                className={`preview-chip ${hudStyle === d.id ? 'active' : ''}`}
                onClick={() => setPreviewStyleOverride(d.id)}
              >
                {d.label}
              </button>
            ))}
          </div>
        </div>
      )}
      {glassMapUrl && (
        <svg
          width="0"
          height="0"
          style={{ position: 'absolute', pointerEvents: 'none' }}
          aria-hidden="true"
        >
          <defs>
            <filter
              id="liquid-glass-refract"
              x="-15%"
              y="-15%"
              width="130%"
              height="130%"
              colorInterpolationFilters="sRGB"
            >
              <feImage
                href={glassMapUrl}
                x="0%"
                y="0%"
                width="100%"
                height="100%"
                preserveAspectRatio="none"
                result="dispMap"
              />
              <feDisplacementMap
                in="SourceGraphic"
                in2="dispMap"
                scale="16"
                xChannelSelector="R"
                yChannelSelector="G"
                result="redShift"
              />
              <feColorMatrix
                in="redShift"
                type="matrix"
                values="1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0"
                result="redOnly"
              />
              <feDisplacementMap
                in="SourceGraphic"
                in2="dispMap"
                scale="13"
                xChannelSelector="R"
                yChannelSelector="G"
                result="greenShift"
              />
              <feColorMatrix
                in="greenShift"
                type="matrix"
                values="0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0"
                result="greenOnly"
              />
              <feDisplacementMap
                in="SourceGraphic"
                in2="dispMap"
                scale="10"
                xChannelSelector="R"
                yChannelSelector="G"
                result="blueShift"
              />
              <feColorMatrix
                in="blueShift"
                type="matrix"
                values="0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0"
                result="blueOnly"
              />
              <feBlend in="redOnly" in2="greenOnly" mode="screen" result="rg" />
              <feBlend in="rg" in2="blueOnly" mode="screen" />
            </filter>
          </defs>
        </svg>
      )}
    </div>
  );
}
