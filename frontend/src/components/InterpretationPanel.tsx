// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useRef, useState } from 'react';
import type { ChartAskController } from '../hooks/useChartAsk';
import {
  type NatalInterpretationController,
  useNatalInterpretation,
} from '../hooks/useNatalInterpretation';
import type {
  AskEngine,
  AskFocusContext,
  AskSuggestionChip,
  MeResponse,
  NatalChart,
  NatalChartApiRequest,
  WheelHighlight,
} from '../types/chart';
import { buildSectionFocus, buildStatFocus } from '../utils/askContext';
import { buildSelectionFocus } from '../utils/inlineRefs';
import { ASPECT_GLYPHS, POINT_GLYPHS } from '../wheel/geometry';
import {
  AspectsVisualList,
  ExecutiveSnapshotCard,
  PlacementsVisualGrid,
  SectionUtilityFooter,
} from './AiReadingVisuals';
import { ChartAskPanel } from './ChartAskPanel';
import { MarkdownProse } from './MarkdownProse';
import { SaasGateBanner } from './SaasGateBanner';

interface InterpretationPanelProps {
  chartRequest: NatalChartApiRequest | null;
  chart?: NatalChart | null;
  llmOnline: boolean | null;
  onSectionsChange?: (sections: Array<{ title: string; text: string }>) => void;
  controller?: NatalInterpretationController;
  variant?: 'bento' | 'full';
  onOpenFullReader?: () => void;
  askController?: ChartAskController;
  askEngine?: AskEngine;
  availableEngines?: ReadonlyArray<{ id: AskEngine; label: string }>;
  onSelectAskEngine?: (engine: AskEngine) => void;
  suggestionChips?: ReadonlyArray<AskSuggestionChip>;
  onAskFocusFromBento?: (focus: AskFocusContext) => void;
  pendingFocusNonce?: number;
  onExportMarkdown?: () => void;
  splitPaneMode?: boolean;
  activeSectionId?: string;
  onActiveSectionChange?: (id: string) => void;
  readingLayout?: 'tabbed' | 'all';
  onReadingLayoutChange?: (layout: 'tabbed' | 'all') => void;
  onHoverHighlight?: (hl: WheelHighlight | null) => void;
  onScopeQuestion?: (focus: AskFocusContext) => void;
  onOpenMobileAsk?: () => void;
  account?: MeResponse | null;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
}

type FullViewMode = 'combined' | 'ask_only';

function prettyName(s: string): string {
  return s
    .split('_')
    .map((w) => (w.length > 0 ? w[0]!.toUpperCase() + w.slice(1) : w))
    .join(' ');
}

export function InterpretationPanel({
  chartRequest,
  chart = null,
  llmOnline,
  onSectionsChange,
  controller: externalController,
  variant = 'full',
  onOpenFullReader,
  askController,
  askEngine = 'natal',
  availableEngines = [],
  onSelectAskEngine,
  suggestionChips = [],
  onAskFocusFromBento,
  pendingFocusNonce = 0,
  onExportMarkdown,
  splitPaneMode = false,
  activeSectionId: controlledSectionId,
  onActiveSectionChange,
  readingLayout: controlledLayout,
  onReadingLayoutChange,
  onHoverHighlight,
  onScopeQuestion,
  onOpenMobileAsk,
  account = null,
  onOpenAuth,
  onOpenAccount,
}: InterpretationPanelProps) {
  const internalController = useNatalInterpretation(
    externalController ? null : chartRequest,
    externalController ? undefined : onSectionsChange,
  );
  const ctrl = externalController ?? internalController;

  const [viewMode, setViewMode] = useState<FullViewMode>('combined');
  const [innerSectionId, setInnerSectionId] = useState('core_identity');
  const [innerLayout, setInnerLayout] = useState<'tabbed' | 'all'>('tabbed');
  const [collapsedSections, setCollapsedSections] = useState<Record<string, boolean>>({});
  const [selectionTooltip, setSelectionTooltip] = useState<{
    text: string;
    sectionTitle: string;
    top: number;
    left: number;
  } | null>(null);

  const composerInputRef = useRef<HTMLTextAreaElement | null>(null);
  const canvasRef = useRef<HTMLElement | null>(null);

  const activeSectionId = controlledSectionId ?? innerSectionId;
  const setActiveSectionId = (id: string) => {
    setInnerSectionId(id);
    onActiveSectionChange?.(id);
  };

  const readingLayout = controlledLayout ?? innerLayout;
  const setReadingLayout = (next: 'tabbed' | 'all') => {
    setInnerLayout(next);
    onReadingLayoutChange?.(next);
  };

  const focusComposer = () => {
    window.setTimeout(() => {
      const el = composerInputRef.current;
      if (el) {
        if (typeof el.scrollIntoView === 'function') {
          el.scrollIntoView({ behavior: 'smooth', block: 'center' });
        }
        el.focus();
      }
    }, 30);
  };

  useEffect(() => {
    if (variant !== 'full' || splitPaneMode || pendingFocusNonce <= 0) return;
    const timer = window.setTimeout(() => {
      const el = composerInputRef.current;
      if (el) {
        if (typeof el.scrollIntoView === 'function') {
          el.scrollIntoView({ behavior: 'smooth', block: 'center' });
        }
        el.focus();
      }
    }, 30);
    return () => window.clearTimeout(timer);
  }, [variant, splitPaneMode, pendingFocusNonce]);

  // Dismiss Highlight-to-Ask tooltip on Escape or scroll.
  useEffect(() => {
    if (!selectionTooltip) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setSelectionTooltip(null);
    };
    const onScroll = () => setSelectionTooltip(null);
    window.addEventListener('keydown', onKey);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [selectionTooltip]);

  const unknownTime = Boolean(chart?.time.unknown_time || !chart?.angles);
  const sun = chart?.placements.find((p) => p.point === 'sun') ?? null;
  const moon = chart?.placements.find((p) => p.point === 'moon') ?? null;
  const tightestAspect = chart?.aspects[0] ?? null;

  const completedCount = ctrl.sections.filter((s) => ctrl.sectionState[s.id] === 'done').length;
  const canInteractStats = Boolean(chart && (askController || onAskFocusFromBento || onScopeQuestion));
  const chartKey = chart ? `${chart.time.utc_timestamp}-${chart.meta.zodiac_mode}` : 'none';

  const emitFocus = (focus: AskFocusContext) => {
    if (onScopeQuestion) {
      onScopeQuestion(focus);
      return;
    }
    if (variant === 'bento' && onAskFocusFromBento) {
      onAskFocusFromBento(focus);
      return;
    }
    if (askController) {
      askController.setFocusContext(focus);
      focusComposer();
    }
  };

  const handleStatClick = (kind: 'sun' | 'moon' | 'rising' | 'tightest_aspect') => {
    if (!chart) return;
    const focus = buildStatFocus(kind, chart);
    if (!focus) return;
    emitFocus({ ...focus, source: 'stat' });
  };

  const handleTextSelection = (sectionTitle: string) => {
    if (variant !== 'full') return;
    const sel = window.getSelection();
    const raw = sel ? sel.toString().trim() : '';
    if (raw.length < 4 || !sel || sel.rangeCount === 0) {
      setSelectionTooltip(null);
      return;
    }
    const rect = sel.getRangeAt(0).getBoundingClientRect();
    const hostRect = canvasRef.current?.getBoundingClientRect();
    if (!hostRect) return;
    setSelectionTooltip({
      text: raw,
      sectionTitle,
      top: Math.max(8, rect.top - hostRect.top - 40),
      left: Math.max(12, Math.min(hostRect.width - 170, rect.left - hostRect.left + rect.width / 2 - 75)),
    });
  };

  const toggleSection = (id: string) => {
    setCollapsedSections((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  const canTryFreePreview =
    Boolean(chartRequest) &&
    account !== null &&
    account.user.tier !== 'pro' &&
    account.user.report_credits === 0 &&
    account.usage.free_previews_used < account.limits.monthly_previews;

  const freePreviewExhausted =
    account !== null &&
    account.user.tier !== 'pro' &&
    account.user.report_credits === 0 &&
    account.usage.free_previews_used >= account.limits.monthly_previews;

  const showReportBody = variant === 'bento' || viewMode === 'combined';
  const visibleSections =
    variant === 'full' && readingLayout === 'tabbed'
      ? ctrl.sections.filter((s) => s.id === activeSectionId)
      : ctrl.sections;
  const effectiveSections = visibleSections.length > 0 ? visibleSections : ctrl.sections.slice(0, 1);

  return (
    <section
      ref={canvasRef}
      className={`card interp-panel ${variant === 'bento' ? 'card-ai-elevated' : 'card-ai-full'}`}
      aria-label="AI chart interpretation"
    >
      {/* Floating Highlight-to-Ask tooltip */}
      {selectionTooltip && (
        <button
          type="button"
          className="selection-ask-tooltip no-print"
          style={{ top: `${selectionTooltip.top}px`, left: `${selectionTooltip.left}px` }}
          onMouseDown={(e) => {
            e.preventDefault();
            const focus = buildSelectionFocus(selectionTooltip.text, selectionTooltip.sectionTitle);
            emitFocus(focus);
            setSelectionTooltip(null);
            window.getSelection()?.removeAllRanges();
          }}
        >
          ✦ Ask about selection
        </button>
      )}

      <div className="ai-card-top">
        <div className="ai-title-row">
          <span className="ai-spark" aria-hidden="true">
            ✦
          </span>
          <h3>AI Full Chart Reading</h3>
          <span className="pill pill-subtle">
            {ctrl.sections.length} Sections · Chart-Grounded
          </span>
          <span className="pill pill-subtle print-only-pill">
            {ctrl.style === 'digest' ? 'Visual Digest' : 'Deep Dive'} ·{' '}
            {ctrl.tone === 'plain' ? 'Plain English' : 'Traditional'}
          </span>
        </div>

        <div className="ai-header-controls no-print">
          {variant === 'full' && (
            <>
              {/* Style Toggle: Visual Digest vs Deep Dive */}
              <div className="segmented-toggle" role="group" aria-label="Reading style">
                <button
                  type="button"
                  className={
                    ctrl.style === 'digest'
                      ? 'segmented-btn segmented-btn-active'
                      : 'segmented-btn'
                  }
                  aria-pressed={ctrl.style === 'digest'}
                  onClick={() => ctrl.setStyle('digest')}
                >
                  Visual Digest
                </button>
                <button
                  type="button"
                  className={
                    ctrl.style === 'deep'
                      ? 'segmented-btn segmented-btn-active'
                      : 'segmented-btn'
                  }
                  aria-pressed={ctrl.style === 'deep'}
                  onClick={() => ctrl.setStyle('deep')}
                >
                  Deep Dive
                </button>
              </div>

              {/* Tone Toggle: Plain English vs Traditional */}
              <div className="segmented-toggle" role="group" aria-label="Reading tone">
                <button
                  type="button"
                  className={
                    ctrl.tone === 'plain'
                      ? 'segmented-btn segmented-btn-active'
                      : 'segmented-btn'
                  }
                  aria-pressed={ctrl.tone === 'plain'}
                  onClick={() => ctrl.setTone('plain')}
                >
                  Plain English
                </button>
                <button
                  type="button"
                  className={
                    ctrl.tone === 'traditional'
                      ? 'segmented-btn segmented-btn-active'
                      : 'segmented-btn'
                  }
                  aria-pressed={ctrl.tone === 'traditional'}
                  onClick={() => ctrl.setTone('traditional')}
                >
                  Traditional
                </button>
              </div>
            </>
          )}

          {variant === 'full' && askController && !splitPaneMode && (
            <div className="segmented-toggle" role="group" aria-label="AI reading view mode">
              <button
                type="button"
                className={
                  viewMode === 'combined'
                    ? 'segmented-btn segmented-btn-active'
                    : 'segmented-btn'
                }
                aria-pressed={viewMode === 'combined'}
                onClick={() => setViewMode('combined')}
              >
                Full Report + Q&amp;A
              </button>
              <button
                type="button"
                className={
                  viewMode === 'ask_only'
                    ? 'segmented-btn segmented-btn-active'
                    : 'segmented-btn'
                }
                aria-pressed={viewMode === 'ask_only'}
                onClick={() => setViewMode('ask_only')}
              >
                Ask Chart Only
              </button>
            </div>
          )}

          {variant === 'full' && splitPaneMode && onOpenMobileAsk && (
            <button
              type="button"
              className="btn-chip mobile-only-ask-toggle"
              onClick={onOpenMobileAsk}
            >
              ✦ Ask Chart
            </button>
          )}

          {variant === 'full' && onExportMarkdown && chart && (
            <div className="ai-export-cluster">
              <button type="button" className="btn-ghost" onClick={onExportMarkdown}>
                Export .md
              </button>
              <button type="button" className="btn-ghost" onClick={() => window.print()}>
                Print
              </button>
            </div>
          )}
        </div>
      </div>

      {/* Executive Snapshot (full view) + clickable summary stat cards */}
      {chart ? (
        <div className="ai-summary-preview" aria-label="Chart reading summary preview">
          {variant === 'full' && showReportBody && <ExecutiveSnapshotCard chart={chart} />}

          <div className="ai-preview-grid">
            {sun &&
              (canInteractStats ? (
                <button
                  type="button"
                  className="ai-preview-chip ai-preview-chip-interactive"
                  onMouseEnter={() => onHoverHighlight?.({ points: ['sun'] })}
                  onMouseLeave={() => onHoverHighlight?.(null)}
                  onClick={() => handleStatClick('sun')}
                >
                  <span className="ai-chip-top">
                    <span className="muted">Sun</span>
                    <span className="ai-chip-ask-hint" aria-hidden="true">
                      Ask ↗
                    </span>
                  </span>
                  <span className="mono">
                    {POINT_GLYPHS.sun} {sun.formatted_position}
                  </span>
                </button>
              ) : (
                <div className="ai-preview-chip">
                  <span className="muted">Sun</span>
                  <span className="mono">
                    {POINT_GLYPHS.sun} {sun.formatted_position}
                  </span>
                </div>
              ))}

            {moon &&
              (canInteractStats ? (
                <button
                  type="button"
                  className="ai-preview-chip ai-preview-chip-interactive"
                  onMouseEnter={() => onHoverHighlight?.({ points: ['moon'] })}
                  onMouseLeave={() => onHoverHighlight?.(null)}
                  onClick={() => handleStatClick('moon')}
                >
                  <span className="ai-chip-top">
                    <span className="muted">Moon</span>
                    <span className="ai-chip-ask-hint" aria-hidden="true">
                      Ask ↗
                    </span>
                  </span>
                  <span className="mono">
                    {POINT_GLYPHS.moon} {moon.formatted_position}
                    {unknownTime ? ' ±6.5°' : ''}
                  </span>
                </button>
              ) : (
                <div className="ai-preview-chip">
                  <span className="muted">Moon</span>
                  <span className="mono">
                    {POINT_GLYPHS.moon} {moon.formatted_position}
                  </span>
                </div>
              ))}

            {chart.angles && !chart.time.unknown_time ? (
              canInteractStats ? (
                <button
                  type="button"
                  className="ai-preview-chip ai-preview-chip-interactive"
                  onMouseEnter={() => onHoverHighlight?.({ points: ['ascendant'] })}
                  onMouseLeave={() => onHoverHighlight?.(null)}
                  onClick={() => handleStatClick('rising')}
                >
                  <span className="ai-chip-top">
                    <span className="muted">Rising</span>
                    <span className="ai-chip-ask-hint" aria-hidden="true">
                      Ask ↗
                    </span>
                  </span>
                  <span className="mono">ASC {chart.angles.ascendant.formatted_position}</span>
                </button>
              ) : (
                <div className="ai-preview-chip">
                  <span className="muted">Rising</span>
                  <span className="mono">ASC {chart.angles.ascendant.formatted_position}</span>
                </div>
              )
            ) : (
              <div className="ai-preview-chip">
                <span className="muted">Mode</span>
                <span className="mono">Solar Noon (No ASC)</span>
              </div>
            )}

            {tightestAspect &&
              (canInteractStats ? (
                <button
                  type="button"
                  className="ai-preview-chip ai-preview-chip-interactive"
                  onMouseEnter={() =>
                    onHoverHighlight?.({
                      points: [tightestAspect.body_a, tightestAspect.body_b],
                      aspectPair: [tightestAspect.body_a, tightestAspect.body_b],
                    })
                  }
                  onMouseLeave={() => onHoverHighlight?.(null)}
                  onClick={() => handleStatClick('tightest_aspect')}
                >
                  <span className="ai-chip-top">
                    <span className="muted">Tightest Aspect</span>
                    <span className="ai-chip-ask-hint" aria-hidden="true">
                      Ask ↗
                    </span>
                  </span>
                  <span className="mono">
                    {POINT_GLYPHS[tightestAspect.body_a]} {ASPECT_GLYPHS[tightestAspect.aspect]}{' '}
                    {POINT_GLYPHS[tightestAspect.body_b]} ({tightestAspect.orb.toFixed(2)}°)
                  </span>
                </button>
              ) : (
                <div className="ai-preview-chip">
                  <span className="muted">Tightest Aspect</span>
                  <span className="mono">
                    {POINT_GLYPHS[tightestAspect.body_a]} {ASPECT_GLYPHS[tightestAspect.aspect]}{' '}
                    {POINT_GLYPHS[tightestAspect.body_b]} ({tightestAspect.orb.toFixed(2)}°)
                  </span>
                </div>
              ))}
          </div>

          {showReportBody && variant === 'bento' && (
            <p className="muted ai-preview-desc">
              Streams detailed cloud AI prose covering all {chart.placements.length} placements,{' '}
              {chart.aspects.length} aspects
              {chart.patterns.length > 0 ? `, and ${chart.patterns.length} geometric patterns` : ''}{' '}
              grounded directly in your exact computed chart data.
            </p>
          )}
        </div>
      ) : (
        <p className="muted ai-preview-desc">
          Calculate a natal chart on the left to unlock a live 4-section chart-grounded AI reading.
        </p>
      )}

      {showReportBody && (
        <>
          <div className="ai-cta-row no-print">
            {!ctrl.isStreaming ? (
              <>
                <button
                  type="button"
                  className="btn-gold-outline ai-cta-btn"
                  disabled={!chartRequest}
                  onClick={ctrl.startReading}
                >
                  {ctrl.hasContent ? 'Re-Explain Full Chart' : 'Explain Full Chart'}
                </button>
                {canTryFreePreview && (
                  <button
                    type="button"
                    className="btn-chip"
                    onClick={() => {
                      setActiveSectionId('core_identity');
                      void ctrl.startFreePreview();
                    }}
                  >
                    Free Preview (Digest Sec 1)
                  </button>
                )}
              </>
            ) : (
              <button type="button" className="btn-danger ai-cta-btn" onClick={ctrl.stopStream}>
                Stop Stream
              </button>
            )}

            {variant === 'full' && (
              <div className="segmented-toggle" role="group" aria-label="Section display layout">
                <button
                  type="button"
                  className={
                    readingLayout === 'tabbed'
                      ? 'segmented-btn segmented-btn-active'
                      : 'segmented-btn'
                  }
                  aria-pressed={readingLayout === 'tabbed'}
                  onClick={() => setReadingLayout('tabbed')}
                >
                  Tabbed
                </button>
                <button
                  type="button"
                  className={
                    readingLayout === 'all'
                      ? 'segmented-btn segmented-btn-active'
                      : 'segmented-btn'
                  }
                  aria-pressed={readingLayout === 'all'}
                  onClick={() => setReadingLayout('all')}
                >
                  All Sections
                </button>
              </div>
            )}

            {variant === 'bento' && chart && onOpenFullReader && (
              <button type="button" className="btn-ghost" onClick={onOpenFullReader}>
                {ctrl.hasContent || ctrl.isStreaming ? 'Expand Reader →' : 'Ask Chart →'}
              </button>
            )}
          </div>

          {/* Section 01-04 Tab Pills (shown in full Tabbed mode) */}
          {variant === 'full' && readingLayout === 'tabbed' && (
            <div className="ai-section-tabs no-print" role="tablist" aria-label="Reading sections">
              {ctrl.sections.map((sec) => {
                const state = ctrl.sectionState[sec.id] ?? 'idle';
                const num = String(sec.index).padStart(2, '0');
                const active = sec.id === activeSectionId;
                return (
                  <button
                    key={sec.id}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    className={active ? 'section-tab-pill section-tab-pill-active' : 'section-tab-pill'}
                    onClick={() => setActiveSectionId(sec.id)}
                  >
                    <span className="mono">{num}</span>
                    <span>{sec.title.split('&')[0]?.trim() ?? sec.title}</span>
                    {state === 'streaming' && <span className="live-pulse" aria-hidden="true" />}
                    {state === 'done' && <span className="section-done-dot" aria-hidden="true" />}
                  </button>
                );
              })}
            </div>
          )}

          {/* Live screen-reader announcements */}
          <div className="sr-only" role="status" aria-live="polite">
            {ctrl.announcement}
          </div>

          {llmOnline === false && !ctrl.errorBanner && !ctrl.isStreaming && (
            <div className="alert alert-warning" role="status">
              <strong>AI Engine Offline:</strong> The cloud AI interpreter is currently unavailable
              (strict zero-fallback HTTP 503 policy).
            </div>
          )}

          {ctrl.queueInfo && ctrl.isStreaming && (
            <div className="alert alert-info" role="status">
              {ctrl.queueInfo.status === 'queued'
                ? `Queued for AI engine (position ${ctrl.queueInfo.position}${
                    ctrl.queueInfo.ahead ? `, ${ctrl.queueInfo.ahead} ahead` : ''
                  })…`
                : `Streaming live from Natalis AI (${completedCount}/${ctrl.sections.length} done)…`}
            </div>
          )}

          {freePreviewExhausted && !ctrl.errorBanner && !ctrl.isStreaming && (
            <div className="alert alert-info saas-gate-banner no-print" role="status">
              <div>
                <strong>
                  Free monthly preview used ({account.usage.free_previews_used}/
                  {account.limits.monthly_previews}):
                </strong>{' '}
                Re-opening this exact cached chart replays free; new charts or full 4-section
                readings require Natalis Pro.
              </div>
              {onOpenAccount && (
                <div className="saas-gate-actions">
                  <button type="button" className="btn-gold-outline" onClick={onOpenAccount}>
                    View Pro Plans ($9.99/mo)
                  </button>
                </div>
              )}
            </div>
          )}

          {ctrl.errorBanner && (
            <SaasGateBanner
              error={ctrl.errorBanner}
              onOpenAuth={onOpenAuth}
              onOpenAccount={onOpenAccount}
              onTryFreePreview={
                canTryFreePreview
                  ? () => {
                      setActiveSectionId('core_identity');
                      void ctrl.startFreePreview();
                    }
                  : undefined
              }
            />
          )}

          {ctrl.completedSummary && (
            <div className="alert alert-success no-print" role="status">
              {ctrl.completedSummary}
            </div>
          )}

          {/* Full Reading Canvas: keep all sections mounted so Print/PDF includes every section */}
          {variant === 'full' ? (
            <div className="sections-stack" aria-label="Visual AI reading sections">
              {ctrl.sections.map((sec) => {
                const state = ctrl.sectionState[sec.id] ?? 'idle';
                const content = ctrl.sectionText[sec.id] ?? '';
                const isInactiveTab =
                  readingLayout === 'tabbed' &&
                  effectiveSections.every((vis) => vis.id !== sec.id);
                const isCollapsed = readingLayout === 'all' && Boolean(collapsedSections[sec.id]);
                const num = String(sec.index).padStart(2, '0');
                return (
                  <article
                    key={sec.id}
                    id={`reading-section-${sec.id}`}
                    className={
                      isInactiveTab
                        ? 'interp-section interp-section-visual interp-section-inactive-tab'
                        : 'interp-section interp-section-visual'
                    }
                  >
                    <header className="interp-section-header">
                      <button
                        type="button"
                        className="interp-section-toggle"
                        aria-expanded={!isCollapsed}
                        onClick={() => {
                          if (readingLayout === 'all') toggleSection(sec.id);
                        }}
                      >
                        <span className="mono muted">{num}</span>
                        <h4>{sec.title}</h4>
                        {readingLayout === 'all' && (
                          <span className="section-chevron" aria-hidden="true">
                            {isCollapsed ? '▸' : '▾'}
                          </span>
                        )}
                      </button>
                      <span className={`pill pill-state-${state}`}>
                        {state === 'streaming'
                          ? 'Streaming…'
                          : state === 'done'
                            ? 'Complete'
                            : 'Ready'}
                      </span>
                    </header>

                    {!isCollapsed && (
                      <div
                        className="interp-section-body"
                        onMouseUp={() => handleTextSelection(sec.title)}
                        onKeyUp={() => handleTextSelection(sec.title)}
                      >
                        {/* Deterministic visual cards sourced strictly from Rust JSON */}
                        {sec.id === 'planetary_placements' && chart && (
                          <PlacementsVisualGrid
                            chart={chart}
                            onHover={onHoverHighlight}
                            onSelect={emitFocus}
                          />
                        )}

                        {sec.id === 'aspect_matrix' && chart && (
                          <AspectsVisualList
                            aspects={chart.aspects}
                            onHover={onHoverHighlight}
                            onSelect={emitFocus}
                          />
                        )}

                        {sec.id === 'patterns_synthesis' && chart?.chart_ruler && !unknownTime && (
                          <div className="ruler-strip mono">
                            Chart Ruler ({prettyName(chart.chart_ruler.ascendant_sign)} ASC):{' '}
                            <strong>{prettyName(chart.chart_ruler.traditional)}</strong>
                            {chart.chart_ruler.modern !== chart.chart_ruler.traditional
                              ? ` / ${prettyName(chart.chart_ruler.modern)}`
                              : ''}
                          </div>
                        )}

                        {content ? (
                          <MarkdownProse
                            text={content}
                            onHoverRef={onHoverHighlight}
                            onClickRef={emitFocus}
                            unknownTime={unknownTime}
                          />
                        ) : state === 'streaming' ? (
                          <p className="muted">Awaiting first tokens from Natalis AI…</p>
                        ) : (
                          <p className="muted section-idle-hint">
                            Click <strong>Explain Full Chart</strong> (or <strong>Regenerate Section</strong>{' '}
                            below) to stream this section in <strong>{ctrl.style === 'digest' ? 'Visual Digest' : 'Deep Dive'}</strong>{' '}
                            · <strong>{ctrl.tone === 'plain' ? 'Plain English' : 'Traditional'}</strong> mode.
                          </p>
                        )}

                        <SectionUtilityFooter
                          section={sec}
                          content={content}
                          isStreaming={ctrl.isStreaming}
                          chartKey={chartKey}
                          onRegenerate={
                            chartRequest
                              ? (idx) => {
                                  void ctrl.regenerateSection(idx);
                                }
                              : undefined
                          }
                          onAskSection={
                            askController || onScopeQuestion
                              ? () => {
                                  const f = buildSectionFocus(sec, content);
                                  emitFocus({ ...f, source: 'section' });
                                }
                              : undefined
                          }
                        />
                      </div>
                    )}
                  </article>
                );
              })}
            </div>
          ) : (
            (ctrl.hasContent || ctrl.isStreaming) && (
              <div
                className="sections-stack sections-stack-bento"
                aria-label="Streamed AI interpretation sections"
              >
                {ctrl.sections.map((sec) => {
                  const state = ctrl.sectionState[sec.id] ?? 'idle';
                  const content = ctrl.sectionText[sec.id] ?? '';
                  const isCollapsed = Boolean(collapsedSections[sec.id]);
                  const num = String(sec.index).padStart(2, '0');
                  return (
                    <article key={sec.id} className="interp-section">
                      <header className="interp-section-header">
                        <button
                          type="button"
                          className="interp-section-toggle"
                          aria-expanded={!isCollapsed}
                          onClick={() => toggleSection(sec.id)}
                        >
                          <span className="mono muted">{num}</span>
                          <h4>{sec.title}</h4>
                          <span className="section-chevron" aria-hidden="true">
                            {isCollapsed ? '▸' : '▾'}
                          </span>
                        </button>
                        <span className={`pill pill-state-${state}`}>
                          {state === 'streaming'
                            ? 'Streaming…'
                            : state === 'done'
                              ? 'Complete'
                              : 'Pending'}
                        </span>
                      </header>
                      {!isCollapsed &&
                        (content ? (
                          <MarkdownProse text={content} />
                        ) : state === 'streaming' ? (
                          <p className="muted">Awaiting first tokens from Natalis AI…</p>
                        ) : null)}
                    </article>
                  );
                })}
              </div>
            )
          )}
        </>
      )}

      {variant === 'full' && (
        <p className="ai-legal-note muted">
          AI interpretations are for entertainment and self-reflection only — not medical, legal,
          or financial advice.
        </p>
      )}

      {variant === 'full' && !splitPaneMode && askController && (
        <ChartAskPanel
          controller={askController}
          engine={askEngine}
          availableEngines={availableEngines}
          onSelectEngine={(next) => onSelectAskEngine?.(next)}
          suggestionChips={suggestionChips}
          llmOnline={llmOnline}
          disabled={!chart}
          focusMode={viewMode === 'ask_only'}
          composerInputRef={composerInputRef}
          onHoverRef={onHoverHighlight}
          onClickRef={emitFocus}
          unknownTime={unknownTime}
          onOpenAuth={onOpenAuth}
          onOpenAccount={onOpenAccount}
        />
      )}
    </section>
  );
}
