// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import { NatalisApiError, streamChartAsk } from '../api/client';
import type {
  AskEngine,
  AskFocusContext,
  AskTurn,
  QaMessage,
  SaasErrorBanner,
  SseQueuePayload,
} from '../types/chart';

export const MAX_QA_QUESTION_CHARS = 600;
const MAX_HISTORY_TURNS = 8;

export interface ChartAskController {
  messages: QaMessage[];
  isStreaming: boolean;
  queueInfo: SseQueuePayload | null;
  focusContext: AskFocusContext | null;
  errorBanner: SaasErrorBanner | null;
  retryCountdown: number;
  announcement: string;
  resetNotice: string | null;
  setFocusContext: (focus: AskFocusContext | null) => void;
  dismissResetNotice: () => void;
  askQuestion: (rawQuestion: string, overrideFocus?: AskFocusContext | null) => Promise<void>;
  stopStream: () => void;
  clearChat: () => void;
}

interface UseChartAskParams {
  engine: AskEngine;
  chartData: unknown;
  chartIdentityKey: string;
  onUsageUpdated?: () => void;
  accountKey?: string;
}

function makeMessageId(prefix: string): string {
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

/**
 * Persistent in-memory Q&A SSE streaming hook.
 * Lifted in `App.tsx` so switching between Chart, Placements, Patterns, Aspects, and AI Reading
 * tabs never interrupts an active cloud AI stream.
 */
export function useChartAsk({
  engine,
  chartData,
  chartIdentityKey,
  onUsageUpdated,
  accountKey,
}: UseChartAskParams): ChartAskController {
  const [messages, setMessages] = useState<QaMessage[]>([]);
  const [isStreaming, setIsStreaming] = useState(false);
  const [queueInfo, setQueueInfo] = useState<SseQueuePayload | null>(null);
  const [focusContext, setFocusContext] = useState<AskFocusContext | null>(null);
  const [errorBanner, setErrorBanner] = useState<SaasErrorBanner | null>(null);
  const [retryCountdown, setRetryCountdown] = useState(0);
  const [announcement, setAnnouncement] = useState('');
  const [resetNotice, setResetNotice] = useState<string | null>(null);

  const abortRef = useRef<AbortController | null>(null);
  const messagesRef = useRef<QaMessage[]>([]);
  const prevKeyRef = useRef<string>(chartIdentityKey);

  useEffect(() => {
    messagesRef.current = messages;
  }, [messages]);

  // Reset chat cleanly whenever the active chart data or engine changes so stale context never mixes.
  useEffect(() => {
    if (prevKeyRef.current === chartIdentityKey) {
      return;
    }
    prevKeyRef.current = chartIdentityKey;

    abortRef.current?.abort();
    abortRef.current = null;

    const hadMessages = messagesRef.current.length > 0;
    setIsStreaming(false);
    setMessages([]);
    setQueueInfo(null);
    setFocusContext(null);
    setErrorBanner(null);
    setResetNotice(
      hadMessages
        ? 'Chart or engine changed — started a fresh Q&A thread to keep answers grounded.'
        : null,
    );
  }, [chartIdentityKey]);

  // Clear stale auth/paywall error banners immediately when auth/tier state changes.
  useEffect(() => {
    if (accountKey === undefined) return;
    setErrorBanner(null);
  }, [accountKey]);

  // Live per-second countdown after HTTP 429 rate limiting.
  useEffect(() => {
    if (retryCountdown <= 0) return;
    const id = window.setInterval(() => {
      setRetryCountdown((prev) => (prev <= 1 ? 0 : prev - 1));
    }, 1000);
    return () => window.clearInterval(id);
  }, [retryCountdown]);

  const dismissResetNotice = useCallback(() => {
    setResetNotice(null);
  }, []);

  const stopStream = useCallback(() => {
    if (!abortRef.current) return;
    abortRef.current.abort();
    abortRef.current = null;
    setIsStreaming(false);
    setQueueInfo(null);
    setMessages((prev) => {
      const next: QaMessage[] = [];
      for (const msg of prev) {
        if (msg.isStreaming) {
          if (msg.content.trim().length > 0) {
            next.push({ ...msg, isStreaming: false, aborted: true });
          }
        } else {
          next.push(msg);
        }
      }
      return next;
    });
    setAnnouncement('Q&A answer stopped.');
  }, []);

  const clearChat = useCallback(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setIsStreaming(false);
    setMessages([]);
    setQueueInfo(null);
    setFocusContext(null);
    setErrorBanner(null);
    setResetNotice(null);
    setAnnouncement('Cleared Q&A transcript.');
  }, []);

  const askQuestion = useCallback(
    async (rawQuestion: string, overrideFocus?: AskFocusContext | null) => {
      const question = rawQuestion.trim();
      if (!question || !chartData || typeof chartData !== 'object') return;
      if (question.length > MAX_QA_QUESTION_CHARS) {
        setErrorBanner({
          code: 'question_too_long',
          message: `Question must not exceed ${MAX_QA_QUESTION_CHARS} characters.`,
        });
        return;
      }
      if (retryCountdown > 0) {
        return;
      }

      abortRef.current?.abort();
      const controller = new AbortController();
      abortRef.current = controller;

      const activeFocus = overrideFocus !== undefined ? overrideFocus : focusContext;

      const priorHistory: AskTurn[] = messagesRef.current
        .filter((m) => !m.isStreaming && m.content.trim().length > 0)
        .slice(-MAX_HISTORY_TURNS)
        .map((m) => ({ role: m.role, content: m.content }));

      const userMsg: QaMessage = {
        id: makeMessageId('user'),
        role: 'user',
        content: question,
        engine,
        focusLabel: activeFocus?.label,
      };
      const assistantId = makeMessageId('asst');
      const assistantPlaceholder: QaMessage = {
        id: assistantId,
        role: 'assistant',
        content: '',
        engine,
        focusLabel: activeFocus?.label,
        isStreaming: true,
      };

      setErrorBanner(null);
      setResetNotice(null);
      setQueueInfo(null);
      setIsStreaming(true);
      setMessages((prev) => [...prev, userMsg, assistantPlaceholder]);
      setAnnouncement('Sending grounded question to Natalis AI…');

      try {
        await streamChartAsk(
          {
            engine,
            chart_data: chartData as Record<string, unknown>,
            focus_context: activeFocus ?? null,
            history: priorHistory,
            question,
          },
          {
            onQueue: (q) => {
              setQueueInfo(q);
              if (q.status === 'queued') {
                const aheadText =
                  q.ahead != null && q.ahead > 0 ? ` (${q.ahead} ahead)` : '';
                setAnnouncement(`Queued for AI engine: #${q.position}${aheadText}.`);
              } else {
                setAnnouncement('AI engine slot acquired; streaming answer.');
              }
            },
            onToken: ({ text }) => {
              setMessages((prev) =>
                prev.map((m) => (m.id === assistantId ? { ...m, content: m.content + text } : m)),
              );
            },
            onDone: () => {
              setMessages((prev) =>
                prev.map((m) => (m.id === assistantId ? { ...m, isStreaming: false } : m)),
              );
              setQueueInfo(null);
              setAnnouncement('Answer complete.');
              onUsageUpdated?.();
            },
            onStreamError: (err) => {
              setErrorBanner({ code: err.code, message: err.message });
              setMessages((prev) =>
                prev
                  .filter((m) => !(m.id === assistantId && m.content.trim().length === 0))
                  .map((m) => (m.id === assistantId ? { ...m, isStreaming: false } : m)),
              );
              setAnnouncement(`Q&A error: ${err.message}`);
            },
          },
          controller.signal,
        );
      } catch (err) {
        if ((err as Error).name === 'AbortError') {
          return;
        }
        setMessages((prev) =>
          prev.filter((m) => !(m.id === assistantId && m.content.trim().length === 0)),
        );
        if (err instanceof NatalisApiError) {
          if (err.status === 429) {
            const detailsObj =
              err.details && typeof err.details === 'object'
                ? (err.details as Record<string, unknown>)
                : null;
            const retrySecs =
              detailsObj && typeof detailsObj.retry_after_seconds === 'number'
                ? Math.max(1, Math.ceil(detailsObj.retry_after_seconds))
                : 4;
            setRetryCountdown(retrySecs);
            setErrorBanner({
              status: err.status,
              code: '429 rate_limited',
              message: err.message,
            });
          } else {
            setErrorBanner({
              status: err.status,
              code: `${err.status} ${err.code}`,
              message: err.message,
            });
          }
        } else {
          setErrorBanner({
            code: 'network_error',
            message: err instanceof Error ? err.message : 'Unable to reach /api/ai/ask.',
          });
        }
      } finally {
        if (abortRef.current === controller) {
          abortRef.current = null;
          setIsStreaming(false);
          setQueueInfo(null);
        }
      }
    },
    [chartData, engine, focusContext, retryCountdown, onUsageUpdated],
  );

  return {
    messages,
    isStreaming,
    queueInfo,
    focusContext,
    errorBanner,
    retryCountdown,
    announcement,
    resetNotice,
    setFocusContext,
    dismissResetNotice,
    askQuestion,
    stopStream,
    clearChat,
  };
}
