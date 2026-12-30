// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useRef, useState } from 'react';
import { NatalisApiError, streamInterpretation, streamSingleSection } from '../api/client';
import type {
  NatalChartApiRequest,
  ReadingStyle,
  ReadingTone,
  SaasErrorBanner,
  SectionDescriptor,
  SseQueuePayload,
} from '../types/chart';

const DEFAULT_SECTIONS: SectionDescriptor[] = [
  { index: 1, id: 'core_identity', title: 'Core Identity & Angles' },
  { index: 2, id: 'planetary_placements', title: 'All Planetary Placements' },
  { index: 3, id: 'aspect_matrix', title: 'Complete Aspect Matrix' },
  { index: 4, id: 'patterns_synthesis', title: 'Chart Patterns & Unfiltered Synthesis' },
];

export type SectionState = 'idle' | 'streaming' | 'done';

export interface NatalInterpretationController {
  sections: SectionDescriptor[];
  sectionText: Record<string, string>;
  sectionState: Record<string, SectionState>;
  isStreaming: boolean;
  regeneratingSectionId: string | null;
  style: ReadingStyle;
  tone: ReadingTone;
  setStyle: (style: ReadingStyle) => void;
  setTone: (tone: ReadingTone) => void;
  queueInfo: SseQueuePayload | null;
  errorBanner: SaasErrorBanner | null;
  announcement: string;
  completedSummary: string | null;
  hasContent: boolean;
  startReading: () => Promise<void>;
  startFreePreview: () => Promise<void>;
  regenerateSection: (sectionIndex: number) => Promise<void>;
  stopStream: () => void;
}

/**
 * Persistent streaming state hook so switching between the 3-column Bento view and the
 * full-width AI Reading tab never interrupts an active cloud AI stream.
 */
export function useNatalInterpretation(
  chartRequest: NatalChartApiRequest | null,
  onSectionsChange?: (sections: Array<{ title: string; text: string }>) => void,
  onUsageUpdated?: () => void,
  accountKey?: string,
): NatalInterpretationController {
  const [sections, setSections] = useState<SectionDescriptor[]>(DEFAULT_SECTIONS);
  const [sectionText, setSectionText] = useState<Record<string, string>>({});
  const [sectionState, setSectionState] = useState<Record<string, SectionState>>({});
  const [isStreaming, setIsStreaming] = useState(false);
  const [regeneratingSectionId, setRegeneratingSectionId] = useState<string | null>(null);
  const [style, setStyle] = useState<ReadingStyle>('deep');
  const [tone, setTone] = useState<ReadingTone>('traditional');
  const [queueInfo, setQueueInfo] = useState<SseQueuePayload | null>(null);
  const [errorBanner, setErrorBanner] = useState<SaasErrorBanner | null>(null);
  const [announcement, setAnnouncement] = useState('');
  const [completedSummary, setCompletedSummary] = useState<string | null>(null);

  const abortRef = useRef<AbortController | null>(null);

  const requestKey = chartRequest ? JSON.stringify(chartRequest) : '';
  useEffect(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setIsStreaming(false);
    setRegeneratingSectionId(null);
    setSectionText({});
    setSectionState({});
    setQueueInfo(null);
    setErrorBanner(null);
    setCompletedSummary(null);
  }, [requestKey]);

  // Clear stale auth/paywall error banners immediately when the user signs in, upgrades, or signs out.
  useEffect(() => {
    if (accountKey === undefined) return;
    setErrorBanner(null);
  }, [accountKey]);

  useEffect(() => {
    onSectionsChange?.(
      sections.map((s) => ({
        title: `${s.index}. ${s.title}`,
        text: sectionText[s.id] ?? '',
      })),
    );
  }, [sections, sectionText, onSectionsChange]);

  const stopStream = useCallback(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setIsStreaming(false);
    setRegeneratingSectionId(null);
    setQueueInfo(null);
    setAnnouncement('Interpretation stream stopped by user.');
  }, []);

  const runStream = useCallback(
    async (options: { style: ReadingStyle; tone: ReadingTone; section_index?: number }) => {
      if (!chartRequest) return;
      abortRef.current?.abort();

      const controller = new AbortController();
      abortRef.current = controller;

      setIsStreaming(true);
      setRegeneratingSectionId(null);
      setSectionText({});
      setSectionState({});
      setQueueInfo(null);
      setErrorBanner(null);
      setCompletedSummary(null);
      setAnnouncement(
        options.section_index
          ? `Connecting to Natalis AI for free preview (Section ${options.section_index})…`
          : 'Connecting to Natalis AI interpretation engine…',
      );

      try {
        await streamInterpretation(
          chartRequest,
          {
            onMeta: (secs) => {
              setSections(secs);
            },
            onQueue: (q) => {
              setQueueInfo(q);
              if (q.status === 'queued') {
                setAnnouncement(`Waiting for AI engine slot (queue position ${q.position}).`);
              } else {
                setAnnouncement('AI engine slot acquired; streaming reading.');
              }
            },
            onSectionStart: (sec) => {
              setSectionState((prev) => ({ ...prev, [sec.id]: 'streaming' }));
              setAnnouncement(`Streaming section ${sec.index}: ${sec.title}.`);
            },
            onToken: ({ section, text }) => {
              setSectionText((prev) => ({
                ...prev,
                [section]: (prev[section] ?? '') + text,
              }));
            },
            onSectionDone: (done) => {
              setSectionState((prev) => ({ ...prev, [done.id]: 'done' }));
              setAnnouncement(`Completed section ${done.index}.`);
            },
            onDone: (summary) => {
              if (summary.cached) {
                setCompletedSummary('Loaded instantaneously from cache (no quota used).');
              } else {
                setCompletedSummary(
                  `Completed ${summary.sections_completed} section${
                    summary.sections_completed === 1 ? '' : 's'
                  } (${summary.total_chunks_emitted} streamed chunks).`,
                );
              }
              setAnnouncement('Natal chart interpretation complete.');
              onUsageUpdated?.();
            },
            onStreamError: (err) => {
              setErrorBanner({ code: err.code, message: err.message });
              setAnnouncement(`Interpretation error: ${err.message}`);
            },
          },
          controller.signal,
          options,
        );
      } catch (err) {
        if ((err as Error).name === 'AbortError') {
          return;
        }
        if (err instanceof NatalisApiError) {
          setErrorBanner({
            status: err.status,
            code: `${err.status} ${err.code}`,
            message: err.message,
          });
        } else {
          setErrorBanner({
            code: 'network_error',
            message: err instanceof Error ? err.message : 'Failed to reach interpretation endpoint.',
          });
        }
      } finally {
        if (abortRef.current === controller) {
          abortRef.current = null;
        }
        setIsStreaming(false);
      }
    },
    [chartRequest, onUsageUpdated],
  );

  const startReading = useCallback(async () => {
    await runStream({ style, tone });
  }, [runStream, style, tone]);

  const startFreePreview = useCallback(async () => {
    setStyle('digest');
    await runStream({ style: 'digest', tone, section_index: 1 });
  }, [runStream, tone]);

  const regenerateSection = useCallback(
    async (sectionIndex: number) => {
      if (!chartRequest) return;
      const target = sections.find((s) => s.index === sectionIndex);
      if (!target) return;

      abortRef.current?.abort();
      const controller = new AbortController();
      abortRef.current = controller;

      setIsStreaming(true);
      setRegeneratingSectionId(target.id);
      setSectionText((prev) => ({ ...prev, [target.id]: '' }));
      setSectionState((prev) => ({ ...prev, [target.id]: 'streaming' }));
      setQueueInfo(null);
      setErrorBanner(null);
      setCompletedSummary(null);
      setAnnouncement(`Regenerating section ${target.index}: ${target.title}…`);

      try {
        await streamSingleSection(
          {
            natal: chartRequest,
            style,
            tone,
            section_index: sectionIndex,
          },
          {
            onQueue: (q) => {
              setQueueInfo(q);
            },
            onSectionStart: (sec) => {
              setSectionState((prev) => ({ ...prev, [sec.id]: 'streaming' }));
            },
            onToken: ({ section, text }) => {
              setSectionText((prev) => ({
                ...prev,
                [section]: (prev[section] ?? '') + text,
              }));
            },
            onSectionDone: (done) => {
              setSectionState((prev) => ({ ...prev, [done.id]: 'done' }));
              setAnnouncement(`Regenerated section ${done.index}: ${target.title}.`);
            },
            onDone: (summary) => {
              if (summary.cached) {
                setCompletedSummary(
                  'Loaded instantaneously from cache (0 quota used — this reading was already generated).',
                );
              } else {
                setCompletedSummary(
                  `Regenerated section ${target.index}: ${target.title} (${summary.total_chunks_emitted} streamed chunks).`,
                );
              }
              onUsageUpdated?.();
            },
            onStreamError: (err) => {
              setErrorBanner({ code: err.code, message: err.message });
              setAnnouncement(`Section regeneration error: ${err.message}`);
            },
          },
          controller.signal,
        );
      } catch (err) {
        if ((err as Error).name === 'AbortError') {
          return;
        }
        setSectionState((prev) => ({
          ...prev,
          [target.id]: prev[target.id] === 'done' ? 'done' : 'idle',
        }));
        if (err instanceof NatalisApiError) {
          setErrorBanner({
            status: err.status,
            code: `${err.status} ${err.code}`,
            message: err.message,
          });
        } else {
          setErrorBanner({
            code: 'network_error',
            message: err instanceof Error ? err.message : 'Failed to regenerate section.',
          });
        }
      } finally {
        if (abortRef.current === controller) {
          abortRef.current = null;
        }
        setIsStreaming(false);
        setRegeneratingSectionId(null);
      }
    },
    [chartRequest, sections, style, tone, onUsageUpdated],
  );

  const hasContent = Object.values(sectionText).some((v) => v.length > 0);

  return {
    sections,
    sectionText,
    sectionState,
    isStreaming,
    regeneratingSectionId,
    style,
    tone,
    setStyle,
    setTone,
    queueInfo,
    errorBanner,
    announcement,
    completedSummary,
    hasContent,
    startReading,
    startFreePreview,
    regenerateSection,
    stopStream,
  };
}
