// SPDX-License-Identifier: AGPL-3.0-or-later

import { useEffect, useRef, useState, type KeyboardEvent, type RefObject } from 'react';
import { type ChartAskController, MAX_QA_QUESTION_CHARS } from '../hooks/useChartAsk';
import type { AskEngine, AskFocusContext, AskSuggestionChip, WheelHighlight } from '../types/chart';
import { ENGINE_LABELS } from '../utils/askContext';
import { MarkdownProse } from './MarkdownProse';
import { SaasGateBanner } from './SaasGateBanner';

interface ChartAskPanelProps {
  controller: ChartAskController;
  engine: AskEngine;
  availableEngines: ReadonlyArray<{ id: AskEngine; label: string }>;
  onSelectEngine: (engine: AskEngine) => void;
  suggestionChips: ReadonlyArray<AskSuggestionChip>;
  llmOnline: boolean | null;
  disabled: boolean;
  focusMode: boolean;
  composerInputRef?: RefObject<HTMLTextAreaElement | null>;
  onHoverRef?: (hl: WheelHighlight | null) => void;
  onClickRef?: (focus: AskFocusContext) => void;
  unknownTime?: boolean;
  docked?: boolean;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
}

export function ChartAskPanel({
  controller,
  engine,
  availableEngines,
  onSelectEngine,
  suggestionChips,
  llmOnline,
  disabled,
  focusMode,
  composerInputRef,
  onHoverRef,
  onClickRef,
  unknownTime = false,
  docked = false,
  onOpenAuth,
  onOpenAccount,
}: ChartAskPanelProps) {
  const [draft, setDraft] = useState('');
  const threadEndRef = useRef<HTMLDivElement | null>(null);
  const localRef = useRef<HTMLTextAreaElement | null>(null);
  const textareaRef = composerInputRef ?? localRef;

  useEffect(() => {
    if (controller.messages.length === 0) return;
    const endEl = threadEndRef.current;
    if (endEl && typeof endEl.scrollIntoView === 'function') {
      endEl.scrollIntoView({ behavior: 'smooth', block: 'end' });
    }
  }, [controller.messages]);

  const handleSend = async (raw?: string) => {
    const text = (raw ?? draft).trim();
    if (!text || disabled || controller.isStreaming || controller.retryCountdown > 0) return;
    if (raw === undefined) {
      setDraft('');
    }
    await controller.askQuestion(text);
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void handleSend();
    }
  };

  const queueBadgeLabel =
    controller.queueInfo && controller.isStreaming && controller.queueInfo.status === 'queued'
      ? `Queued: #${controller.queueInfo.position}`
      : null;

  const sendDisabled =
    disabled ||
    controller.isStreaming ||
    controller.retryCountdown > 0 ||
    draft.trim().length === 0 ||
    draft.trim().length > MAX_QA_QUESTION_CHARS;

  return (
    <div
      className={`qa-panel ${focusMode ? 'qa-panel-focus' : ''} ${docked ? 'qa-panel-docked' : ''}`}
      aria-label="Ask about this chart Q&A"
    >
      <div className="qa-header">
        <div className="qa-title-group">
          <span className="ai-spark" aria-hidden="true">
            ✦
          </span>
          <h4>Ask About This Chart</h4>
          <span className="pill pill-subtle">{ENGINE_LABELS[engine]}</span>
          {queueBadgeLabel && (
            <span className="pill pill-state-streaming" role="status">
              {queueBadgeLabel}
            </span>
          )}
        </div>

        <div className="qa-header-actions no-print">
          {availableEngines.length > 1 && (
            <div className="qa-engine-pills" role="group" aria-label="Active Q&A chart context">
              {availableEngines.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={
                    item.id === engine ? 'btn-chip btn-chip-active' : 'btn-chip'
                  }
                  onClick={() => onSelectEngine(item.id)}
                >
                  {item.label}
                </button>
              ))}
            </div>
          )}

          {controller.messages.length > 0 && (
            <button
              type="button"
              className="btn-ghost"
              onClick={controller.clearChat}
            >
              Clear Chat
            </button>
          )}
        </div>
      </div>

      <div className="sr-only" role="status" aria-live="polite">
        {controller.announcement}
      </div>

      {controller.resetNotice && (
        <div className="alert alert-info qa-inline-alert" role="status">
          <span>{controller.resetNotice}</span>
          <button
            type="button"
            className="btn-link-subtle"
            onClick={controller.dismissResetNotice}
          >
            Dismiss
          </button>
        </div>
      )}

      {llmOnline === false && !controller.errorBanner && !controller.isStreaming && (
        <div className="alert alert-warning" role="status">
          <strong>AI Engine Offline:</strong> The cloud AI interpreter is currently unavailable
          (strict zero-fallback HTTP 503 policy).
        </div>
      )}

      {controller.errorBanner && (
        <SaasGateBanner
          error={controller.errorBanner}
          retryCountdown={controller.retryCountdown}
          onOpenAuth={onOpenAuth}
          onOpenAccount={onOpenAccount}
        />
      )}

      <div className="qa-thread" role="log" aria-live="polite" aria-relevant="additions text">
        {controller.messages.length === 0 ? (
          <div className="qa-empty">
            <p className="muted">
              Ask direct follow-up questions grounded strictly in the computed{' '}
              <strong>{ENGINE_LABELS[engine]}</strong> JSON—zero recalculated math, zero canned
              fallbacks, powered by Natalis cloud AI.
            </p>
            <p className="muted qa-empty-hint">
              Tip: Click any summary stat card above or pick a dynamic prompt chip below to scope
              your question.
            </p>
          </div>
        ) : (
          controller.messages.map((msg) => (
            <article
              key={msg.id}
              className={`qa-msg ${msg.role === 'user' ? 'qa-msg-user' : 'qa-msg-assistant'}`}
            >
              <header className="qa-msg-meta">
                <span className={msg.role === 'user' ? 'qa-role-user' : 'qa-role-assistant'}>
                  {msg.role === 'user' ? 'You' : '✦ Natalis'}
                </span>
                {msg.focusLabel && (
                  <span className="qa-focus-tag mono" title={msg.focusLabel}>
                    {msg.focusLabel}
                  </span>
                )}
                {msg.aborted && <span className="pill pill-subtle">Stopped</span>}
              </header>

              {msg.role === 'user' ? (
                <p className="qa-user-text">{msg.content}</p>
              ) : msg.content.length > 0 ? (
                <MarkdownProse
                  text={msg.content}
                  onHoverRef={onHoverRef}
                  onClickRef={onClickRef}
                  unknownTime={unknownTime}
                  trailing={
                    msg.isStreaming ? (
                      <span className="qa-cursor" aria-hidden="true">
                        ▍
                      </span>
                    ) : null
                  }
                />
              ) : (
                <p className="muted qa-awaiting">
                  {queueBadgeLabel
                    ? `${queueBadgeLabel}${
                        controller.queueInfo?.ahead ? ` (${controller.queueInfo.ahead} ahead)` : ''
                      } — waiting for AI engine slot…`
                    : 'Awaiting first grounded tokens from Natalis AI…'}
                  <span className="qa-cursor" aria-hidden="true">
                    ▍
                  </span>
                </p>
              )}
            </article>
          ))
        )}
        <div ref={threadEndRef} />
      </div>

      {suggestionChips.length > 0 && (
        <div className="qa-suggestions no-print" aria-label="Suggested chart questions">
          {suggestionChips.map((chip) => (
            <button
              key={chip.id}
              type="button"
              className="btn-chip qa-suggestion-chip"
              disabled={disabled || controller.isStreaming || controller.retryCountdown > 0}
              onClick={() => void handleSend(chip.question)}
              title={chip.question}
            >
              {chip.label}
            </button>
          ))}
        </div>
      )}

      {controller.focusContext && (
        <div className="qa-focus-pill no-print" role="status">
          <div className="qa-focus-pill-body">
            <span className="qa-focus-pill-text mono">
              Focus: {controller.focusContext.label}
            </span>
            {controller.focusContext.excerpt && (
              <span className="qa-focus-excerpt">
                “{controller.focusContext.excerpt}”
              </span>
            )}
          </div>
          <button
            type="button"
            className="qa-focus-clear"
            aria-label="Clear focus"
            onClick={() => controller.setFocusContext(null)}
          >
            ×
          </button>
        </div>
      )}

      <div className="qa-composer no-print">
        <textarea
          ref={textareaRef}
          className="qa-textarea"
          rows={focusMode ? 3 : 2}
          maxLength={MAX_QA_QUESTION_CHARS}
          disabled={disabled}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={handleKeyDown}
          aria-label="Ask a question about this chart"
          placeholder={
            disabled
              ? 'Calculate a chart first to start grounded Q&A…'
              : `Ask anything about this ${ENGINE_LABELS[engine]} (Enter to send, Shift+Enter newline)…`
          }
        />

        <div className="qa-composer-actions">
          {draft.length >= 450 && (
            <span className="mono muted qa-char-count">
              {draft.length}/{MAX_QA_QUESTION_CHARS}
            </span>
          )}

          {controller.isStreaming ? (
            <button type="button" className="btn-danger qa-send-btn" onClick={controller.stopStream}>
              Stop
            </button>
          ) : (
            <button
              type="button"
              className="btn-gold-outline qa-send-btn"
              disabled={sendDisabled}
              onClick={() => void handleSend()}
            >
              {controller.retryCountdown > 0 ? `Retry (${controller.retryCountdown}s)` : 'Ask'}
            </button>
          )}
        </div>
      </div>

      <p className="ai-legal-note muted">
        AI answers are for entertainment and self-reflection only — not medical, legal, or
        financial advice.
      </p>
    </div>
  );
}
