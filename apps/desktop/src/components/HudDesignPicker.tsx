import type { HudStyle } from '../lib/types';

export interface HudDesignMeta {
  id: HudStyle;
  label: string;
  kind:
    | 'bars'
    | 'ribbon'
    | 'dots'
    | 'blob'
    | 'ring'
    | 'line'
    | 'pulse_dot'
    | 'velvet'
    | 'ember'
    | 'seg_eq';
}

export const HUD_DESIGNS: HudDesignMeta[] = [
  { id: 'liquid_minimal', label: 'Liquid Minimal', kind: 'bars' },
  { id: 'aura_ribbon', label: 'Aura Ribbon', kind: 'ribbon' },
  { id: 'compact_pulse', label: 'Compact Pulse', kind: 'pulse_dot' },
  { id: 'prism_wave', label: 'Prism Wave', kind: 'bars' },
  { id: 'orbital_dots', label: 'Orbital Dots', kind: 'dots' },
  { id: 'mercury_drop', label: 'Mercury Drop', kind: 'blob' },
  { id: 'aurora_veil', label: 'Aurora Veil', kind: 'ribbon' },
  { id: 'pulse_ring', label: 'Pulse Ring', kind: 'ring' },
  { id: 'zen_line', label: 'Zen Line', kind: 'line' },
  { id: 'velvet_bars', label: 'Velvet Bars', kind: 'velvet' },
  { id: 'ember_spark', label: 'Ember Spark', kind: 'ember' },
  { id: 'crystal_eq', label: 'Crystal EQ', kind: 'seg_eq' },
];

interface HudDesignPickerProps {
  value: HudStyle;
  onSelect: (style: HudStyle) => void;
  columns?: number;
}

export function HudDesignPicker({ value, onSelect }: HudDesignPickerProps) {
  return (
    <div className="hud-design-grid" role="radiogroup" aria-label="Floating pill design">
      {HUD_DESIGNS.map((design) => {
        const active = value === design.id;
        return (
          <button
            key={design.id}
            type="button"
            role="radio"
            aria-checked={active}
            className={`hud-design-card ${active ? 'active' : ''}`}
            onClick={() => onSelect(design.id)}
          >
            <div className={`liquid-thumb style-${design.id}`} aria-hidden="true">
              {design.kind === 'bars' && (
                <span className="thumb-bars">
                  <i />
                  <i />
                  <i />
                  <i />
                  <i />
                  <i />
                  <i />
                </span>
              )}
              {design.kind === 'pulse_dot' && (
                <span className="thumb-pulse-wrap">
                  <span className="thumb-live-dot" />
                  <span className="thumb-bars thumb-bars-sm">
                    <i />
                    <i />
                    <i />
                    <i />
                    <i />
                  </span>
                </span>
              )}
              {design.kind === 'velvet' && (
                <span className="thumb-velvet">
                  <i />
                  <i />
                  <i />
                  <i />
                  <i />
                </span>
              )}
              {design.kind === 'seg_eq' && (
                <span className="thumb-seg-eq">
                  <i />
                  <i />
                  <i />
                  <i />
                  <i />
                </span>
              )}
              {design.kind === 'dots' && (
                <span className="thumb-dots">
                  <span className="thumb-filament" />
                  <i />
                  <i />
                  <i />
                  <i />
                  <i />
                </span>
              )}
              {design.kind === 'ribbon' && (
                <span className="thumb-ribbon-stack">
                  <i />
                  <i />
                </span>
              )}
              {design.kind === 'ember' && (
                <span className="thumb-ember">
                  <span className="thumb-ribbon" />
                  <i className="spark s1" />
                  <i className="spark s2" />
                  <i className="spark s3" />
                </span>
              )}
              {design.kind === 'blob' && <span className="thumb-blob" />}
              {design.kind === 'ring' && (
                <span className="thumb-ring-stack">
                  <i className="r-outer" />
                  <i className="r-core" />
                </span>
              )}
              {design.kind === 'line' && <span className="thumb-line" />}
            </div>
            <span className="hud-design-name">{design.label}</span>
          </button>
        );
      })}
    </div>
  );
}
