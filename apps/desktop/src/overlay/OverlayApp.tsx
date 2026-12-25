import { useCallback, useEffect, useState } from 'react';
import { desktopBackdrop, type Rect } from '../glass/backdrop';
import { GlassLab } from '../glass/GlassLab';
import { GlassPill } from '../glass/GlassPill';
import { createIdleHud, DEFAULT_APP_CONFIG } from '../lib/mockPreview';
import {
  getAppSnapshot,
  hasTauri,
  onAudioLevels,
  onConfigUpdated,
  onHudState,
  setOverlayHitRect,
  showStudioWindow,
  toggleDictation,
} from '../lib/tauri';
import type { AppConfig, AudioLevelsPayload, HudState } from '../lib/types';

export function OverlayApp() {
  // In an ordinary browser there is no desktop to float on, so the page shows test backgrounds.
  return hasTauri() ? <DesktopPill /> : <GlassLab />;
}

function DesktopPill() {
  const [config, setConfig] = useState<AppConfig>(DEFAULT_APP_CONFIG);
  const [hud, setHud] = useState<HudState>(() => createIdleHud('VERBATIM'));
  const [levels, setLevels] = useState<AudioLevelsPayload>({ rms: 0, bars: new Array(24).fill(0) });

  useEffect(() => {
    let mounted = true;
    const unsubs: Array<() => void> = [];
    const keep = (unsubscribe: () => void) => {
      if (mounted) unsubs.push(unsubscribe);
      else unsubscribe();
    };
    const boot = async () => {
      try {
        const snap = await getAppSnapshot();
        if (!mounted) return;
        setConfig(snap.config);
        setHud(snap.hud);
      } catch {
        // The defaults above are good enough until the first event arrives.
      }
      keep(await onHudState((next) => mounted && setHud(next)));
      keep(await onAudioLevels((next) => mounted && setLevels(next)));
      keep(await onConfigUpdated((next) => mounted && next && setConfig(next)));
    };
    void boot();
    return () => {
      mounted = false;
      unsubs.forEach((u) => u());
    };
  }, []);

  const handleRect = useCallback((rect: Rect) => void setOverlayHitRect(rect), []);

  const handleClick = useCallback(() => {
    // A missing or rejected key can only be fixed in the app, not by trying again.
    if (hud.status === 'error' && /\bkey\b/i.test(hud.message ?? '')) void showStudioWindow();
    else void toggleDictation();
  }, [hud.status, hud.message]);

  return (
    <GlassPill
      hud={hud}
      levels={levels}
      size={config.pillSize ?? 'compact'}
      style={config.hudStyle ?? 'liquid_minimal'}
      motion={config.pillMotion ?? 'auto'}
      source={desktopBackdrop}
      onClick={handleClick}
      onRect={handleRect}
    />
  );
}
