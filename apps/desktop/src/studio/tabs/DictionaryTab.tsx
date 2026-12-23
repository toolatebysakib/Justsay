import { useEffect, useMemo, useState } from 'react';
import {
  ArrowRight,
  ChevronDown,
  ChevronUp,
  Plus,
  Search,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import type { AppConfig, TextSnippet } from '../../lib/types';

interface DictionaryTabProps {
  config: AppConfig;
  onUpdateConfig: (next: AppConfig) => Promise<boolean>;
  onToast: (msg: string, kind?: 'info' | 'error') => void;
}

const QUICK_CHIPS = [
  'Dhaka',
  'bKash',
  'Nagad',
  'Pathao',
  'Bhai',
  'Inshallah',
  'Chittagong',
  'Tauri',
  'TypeScript',
  'Antigravity',
];

/** Saves when the field is left or Enter is pressed, not on every keystroke. */
function SnippetField({
  value,
  onCommit,
  className,
  label,
}: {
  value: string;
  onCommit: (next: string) => void;
  className: string;
  label: string;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);

  const commit = () => {
    const next = draft.trim();
    if (!next) setDraft(value);
    else if (next !== value) onCommit(next);
  };

  return (
    <input
      type="text"
      className={className}
      value={draft}
      aria-label={label}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') e.currentTarget.blur();
        if (e.key === 'Escape') setDraft(value);
      }}
    />
  );
}

export function DictionaryTab({
  config,
  onUpdateConfig,
  onToast,
}: DictionaryTabProps) {
  const [vocabInput, setVocabInput] = useState('');
  const [vocabFilter, setVocabFilter] = useState('');
  const [vocabExpanded, setVocabExpanded] = useState(false);
  const [snippetsExpanded, setSnippetsExpanded] = useState(false);
  const [newTrigger, setNewTrigger] = useState('');
  const [newReplacement, setNewReplacement] = useState('');

  const maxVocab = config.hydrogenVocab?.maxVocabularySize ?? 1000;
  const hydrogenEnabled = Boolean(config.hydrogenVocab?.enabled);

  const visibleVocab = useMemo(() => {
    const q = vocabFilter.trim().toLowerCase();
    if (!q) return config.customVocabulary;
    return config.customVocabulary.filter((w) => w.toLowerCase().includes(q));
  }, [config.customVocabulary, vocabFilter]);

  const shouldClampVocab = !vocabExpanded && !vocabFilter.trim() && visibleVocab.length > 6;
  const shouldClampSnippets = !snippetsExpanded && config.snippets.length > 2;
  const shownSnippets = shouldClampSnippets ? config.snippets.slice(0, 3) : config.snippets;

  const addVocabularyTerms = async (rawTerms: string[]) => {
    const existingLower = new Set(config.customVocabulary.map((t) => t.toLowerCase()));
    const additions: string[] = [];
    for (const term of rawTerms) {
      const clean = term.trim();
      if (!clean || existingLower.has(clean.toLowerCase())) continue;
      existingLower.add(clean.toLowerCase());
      additions.push(clean);
    }
    if (additions.length === 0) return;

    const merged = [...additions, ...config.customVocabulary].slice(0, maxVocab);
    await onUpdateConfig({ ...config, customVocabulary: merged });
  };

  const handleVocabSubmit = async () => {
    const tokens = vocabInput
      .split(/[,\n]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    if (tokens.length === 0) return;
    await addVocabularyTerms(tokens);
    setVocabInput('');
  };

  const handleRemoveVocab = async (term: string) => {
    const next = config.customVocabulary.filter((t) => t !== term);
    await onUpdateConfig({ ...config, customVocabulary: next });
  };

  const handleHydrogenToggle = async () => {
    await onUpdateConfig({
      ...config,
      hydrogenVocab: {
        ...config.hydrogenVocab,
        enabled: !hydrogenEnabled,
      },
    });
  };

  const handleAddSnippet = async () => {
    const trigger = newTrigger.trim();
    const replacement = newReplacement.trim();
    if (!trigger || !replacement) {
      onToast('Enter both a trigger phrase and replacement.', 'error');
      return;
    }
    // Prepend so newest snippet immediately appears at the top
    const nextSnippets: TextSnippet[] = [{ trigger, replacement }, ...config.snippets];
    await onUpdateConfig({ ...config, snippets: nextSnippets });
    setNewTrigger('');
    setNewReplacement('');
  };

  const handleUpdateSnippet = async (idx: number, patch: Partial<TextSnippet>) => {
    const nextSnippets = config.snippets.map((s, i) => (i === idx ? { ...s, ...patch } : s));
    await onUpdateConfig({ ...config, snippets: nextSnippets });
  };

  const handleDeleteSnippet = async (idx: number) => {
    const nextSnippets = config.snippets.filter((_, i) => i !== idx);
    await onUpdateConfig({ ...config, snippets: nextSnippets });
  };

  const atCap = config.customVocabulary.length >= maxVocab;
  const availableQuickChips = QUICK_CHIPS.filter(
    (c) => !config.customVocabulary.some((v) => v.toLowerCase() === c.toLowerCase())
  ).slice(0, 6);

  return (
    <div className="studio-container">
      <div className="page-header">
        <h1 className="page-title">Dictionary</h1>
      </div>

      {/* Custom Vocabulary — Compact Collapsible 2-Line Fade-Out Card */}
      <section className="card card-compact">
        <div className="card-header" style={{ marginBottom: 10 }}>
          <h2 className="card-title">Custom Vocabulary</h2>
          <span className="badge badge-mono">
            {config.customVocabulary.length} / {maxVocab}
          </span>
        </div>

        <div className="vocab-toolbar">
          <div style={{ display: 'flex', gap: 8, flex: 1, minWidth: 200 }}>
            <input
              type="text"
              className="input"
              style={{ flex: 1 }}
              value={vocabInput}
              onChange={(e) => setVocabInput(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void handleVocabSubmit();
                }
              }}
              placeholder="Add English or Bangla terms…"
              aria-label="Add custom vocabulary terms"
            />
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => void handleVocabSubmit()}
              disabled={!vocabInput.trim() || atCap}
            >
              <Plus size={14} strokeWidth={2.2} />
              Add
            </button>
          </div>

          {config.customVocabulary.length > 6 && (
            <div className="vocab-filter-wrap">
              <Search size={13} className="vocab-filter-icon" />
              <input
                type="search"
                className="input vocab-filter-input"
                value={vocabFilter}
                onChange={(e) => setVocabFilter(e.target.value)}
                placeholder="Filter…"
                aria-label="Filter vocabulary terms"
              />
            </div>
          )}
        </div>

        {availableQuickChips.length > 0 && (
          <div className="vocab-quick-row">
            {availableQuickChips.map((chip) => (
              <button
                key={chip}
                type="button"
                className="btn btn-xs"
                onClick={() => void addVocabularyTerms([chip])}
              >
                + {chip}
              </button>
            ))}
          </div>
        )}

        <div
          className={`vocab-cloud-wrap ${shouldClampVocab ? 'collapsed' : ''}`}
          onClick={() => {
            if (shouldClampVocab) setVocabExpanded(true);
          }}
          role={shouldClampVocab ? 'button' : undefined}
          tabIndex={shouldClampVocab ? 0 : undefined}
          aria-label={shouldClampVocab ? 'Expand full vocabulary list' : undefined}
          onKeyDown={(e) => {
            if (shouldClampVocab && (e.key === 'Enter' || e.key === ' ')) {
              e.preventDefault();
              setVocabExpanded(true);
            }
          }}
        >
          <div className="vocab-cloud" style={{ marginTop: 0 }}>
            {visibleVocab.length === 0 && (
              <span className="field-help">
                {vocabFilter.trim()
                  ? 'No word matches this filter.'
                  : 'No words yet. Add names and terms that are often misheard.'}
              </span>
            )}
            {visibleVocab.map((term) => (
              <span key={term} className="vocab-chip">
                <span>{term}</span>
                <button
                  type="button"
                  className="vocab-remove"
                  onClick={(e) => {
                    e.stopPropagation();
                    void handleRemoveVocab(term);
                  }}
                  aria-label={`Remove ${term}`}
                >
                  <X size={12} strokeWidth={2.2} />
                </button>
              </span>
            ))}
          </div>
          {shouldClampVocab && <div className="card-fade-overlay" aria-hidden="true" />}
        </div>

        {!vocabFilter.trim() && visibleVocab.length > 6 && (
          <button
            type="button"
            className="collapse-toggle-btn"
            onClick={() => setVocabExpanded((v) => !v)}
          >
            {vocabExpanded ? (
              <>
                <ChevronUp size={13} />
                Show less
              </>
            ) : (
              <>
                <ChevronDown size={13} />
                Show all {visibleVocab.length}
              </>
            )}
          </button>
        )}

        <div className="hydrogen-mini-row">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Sparkles size={14} strokeWidth={1.9} color="var(--accent-vermilion)" />
            <div>
              <span className="hydrogen-title">Auto-Learn English Words</span>
              <div className="field-help">
                Off by default. When on, recent transcripts are sent to Gemini to find names and terms.
              </div>
            </div>
          </div>
          <button
            type="button"
            className={`switch ${hydrogenEnabled ? 'on' : ''}`}
            role="switch"
            aria-checked={hydrogenEnabled}
            aria-label="Auto-learn English words"
            onClick={() => void handleHydrogenToggle()}
          >
            <span className="switch-thumb" />
          </button>
        </div>
      </section>

      {/* Voice Text Snippets — Add Form at Top + Compact Collapsible Rows */}
      <section className="card card-compact">
        <div className="card-header" style={{ marginBottom: 10 }}>
          <h2 className="card-title">Snippets</h2>
          {config.snippets.length > 0 && (
            <span className="badge badge-mono">{config.snippets.length}</span>
          )}
        </div>

        {/* New Snippet Form at the TOP */}
        <div className="snippet-add-row">
          <input
            type="text"
            className="input snippet-trigger-input"
            value={newTrigger}
            onChange={(e) => setNewTrigger(e.target.value)}
            placeholder="Trigger phrase…"
            aria-label="New snippet trigger"
            onKeyDown={(e) => {
              if (e.key === 'Enter' && newTrigger.trim() && newReplacement.trim()) {
                e.preventDefault();
                void handleAddSnippet();
              }
            }}
          />
          <ArrowRight size={14} className="snippet-arrow" aria-hidden="true" />
          <input
            type="text"
            className="input snippet-replacement-input"
            value={newReplacement}
            onChange={(e) => setNewReplacement(e.target.value)}
            placeholder="Replacement text…"
            aria-label="New snippet replacement"
            onKeyDown={(e) => {
              if (e.key === 'Enter' && newTrigger.trim() && newReplacement.trim()) {
                e.preventDefault();
                void handleAddSnippet();
              }
            }}
          />
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void handleAddSnippet()}
            disabled={!newTrigger.trim() || !newReplacement.trim()}
          >
            <Plus size={14} strokeWidth={2.2} />
            Add
          </button>
        </div>

        {config.snippets.length > 0 && (
          <div
            className={`snippet-list-wrap ${shouldClampSnippets ? 'collapsed' : ''}`}
            onClick={() => {
              if (shouldClampSnippets) setSnippetsExpanded(true);
            }}
          >
            <div className="snippet-list">
              {shownSnippets.map((snip, idx) => (
                <div key={idx} className="snippet-row">
                  <SnippetField
                    className="input snippet-trigger-input"
                    label="Snippet trigger phrase"
                    value={snip.trigger}
                    onCommit={(trigger) => void handleUpdateSnippet(idx, { trigger })}
                  />
                  <ArrowRight size={13} className="snippet-arrow" aria-hidden="true" />
                  <SnippetField
                    className="input snippet-replacement-input"
                    label="Snippet replacement text"
                    value={snip.replacement}
                    onCommit={(replacement) => void handleUpdateSnippet(idx, { replacement })}
                  />
                  <button
                    type="button"
                    className="btn btn-icon btn-icon-danger"
                    onClick={(e) => {
                      e.stopPropagation();
                      void handleDeleteSnippet(idx);
                    }}
                    title="Delete snippet"
                    aria-label="Delete snippet"
                  >
                    <Trash2 size={14} strokeWidth={1.85} />
                  </button>
                </div>
              ))}
            </div>
            {shouldClampSnippets && <div className="card-fade-overlay" aria-hidden="true" />}
          </div>
        )}

        {config.snippets.length > 2 && (
          <button
            type="button"
            className="collapse-toggle-btn"
            onClick={() => setSnippetsExpanded((v) => !v)}
          >
            {snippetsExpanded ? (
              <>
                <ChevronUp size={13} />
                Show less
              </>
            ) : (
              <>
                <ChevronDown size={13} />
                Show all {config.snippets.length}
              </>
            )}
          </button>
        )}
      </section>
    </div>
  );
}
