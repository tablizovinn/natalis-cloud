// SPDX-License-Identifier: AGPL-3.0-or-later

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  NatalisApiError,
  computeCompositeChart,
  computeNatalChart,
  computeSecondaryProgressions,
  computeSynastry,
  computeTransitChart,
  fetchHealth,
  fetchMe,
  recordAnalyticsEvent,
} from './api/client';
import { AuthModal } from './components/AuthModal';
import { BalanceSummaryCard, TopAspectsCard } from './components/BentoRightPanels';
import { BirthForm } from './components/BirthForm';
import { ChartTables } from './components/ChartTables';
import { CompositePanel } from './components/CompositePanel';
import { InterpretationPanel } from './components/InterpretationPanel';
import { NatalWheel } from './components/NatalWheel';
import { ChartAskPanel } from './components/ChartAskPanel';
import { SidebarPartnerB } from './components/SidebarPartnerB';
import { TimeMachineScrubber } from './components/TimeMachineScrubber';
import { shiftDateString } from './utils/dateShift';
import { DEFAULT_PARTNER_B, type PartnerBFormState } from './utils/partnerState';
import { useChartAsk } from './hooks/useChartAsk';
import { useNatalInterpretation } from './hooks/useNatalInterpretation';
import { ProgressionPanel } from './components/ProgressionPanel';
import { SolarReturnPanel } from './components/SolarReturnPanel';
import { SynastryPanel } from './components/SynastryPanel';
import { TransitPanel } from './components/TransitPanel';
import {
  ENGINE_LABELS,
  buildChartIdentityKey,
  buildSuggestionChips,
} from './utils/askContext';
import { parseCoordinate } from './utils/coordinates';
import { buildPlanetFocus } from './utils/inlineRefs';
import {
  downloadChartPng,
  downloadChartSvg,
  downloadReportMarkdown,
} from './utils/export';
import {
  downloadBigThreeShareCard,
  downloadNatalShareCard,
  type BigThreeShareFormat,
} from './utils/shareCards';
import { extractBigThree } from './utils/bigThreeCopy';
import {
  SEO_ROUTES,
  applyDocumentMeta,
  applySeoDocumentMeta,
  matchSeoRoute,
  type SeoRouteConfig,
} from './utils/seoRoutes';
import {
  LEGAL_ROUTES,
  LEGAL_SUPPORT_EMAIL,
  applyLegalDocumentMeta,
  matchLegalRoute,
  type LegalRouteConfig,
} from './utils/legalRoutes';
import { LegalPage } from './components/LegalPage';
import { PricingPage } from './components/PricingPage';
import { AdminDashboard } from './components/AdminDashboard';
import { SignGuidePage } from './components/SignGuidePage';
import {
  applySignGuideDocumentMeta,
  matchSignGuideRoute,
  type SignGuideRoute,
} from './utils/signGuides';
import {
  BigThreeCard,
  HomeShowcaseSection,
  WelcomeHeroStrip,
} from './components/LandingSections';
import type {
  AskEngine,
  AskFocusContext,
  ChartPoint,
  CompositeChart,
  HealthResponse,
  MeResponse,
  NatalChart,
  NatalChartApiRequest,
  ProgressedChart,
  SolarReturnChart,
  SynastryApiRequest,
  SynastryChart,
  TransitChart,
  WheelHighlight,
} from './types/chart';

type SectionTab = 'chart' | 'placements' | 'patterns' | 'aspects' | 'ai';

const SECTION_TABS: ReadonlyArray<{ id: SectionTab; label: string }> = [
  { id: 'chart', label: 'Chart' },
  { id: 'placements', label: 'Placements' },
  { id: 'patterns', label: 'Patterns' },
  { id: 'aspects', label: 'Aspects' },
  { id: 'ai', label: 'AI Reading' },
];

const ENGINE_SWITCHER_TABS: ReadonlyArray<{ id: AskEngine; label: string }> = [
  { id: 'natal', label: 'Natal' },
  { id: 'transits', label: 'Transits' },
  { id: 'synastry', label: 'Synastry' },
  { id: 'progressions', label: 'Progressions' },
  { id: 'solar_return', label: 'Solar Return' },
  { id: 'composite', label: 'Composite' },
];

const TZ_REFERENCE_COORDS: Readonly<Record<string, { lat: number; lon: number }>> = {
  'Asia/Manila': { lat: 14.5995, lon: 120.9842 },
  'Asia/Tokyo': { lat: 35.6762, lon: 139.6503 },
  'Asia/Seoul': { lat: 37.5665, lon: 126.978 },
  'Asia/Singapore': { lat: 1.3521, lon: 103.8198 },
  'Asia/Shanghai': { lat: 31.2304, lon: 121.4737 },
  'Asia/Hong_Kong': { lat: 22.3193, lon: 114.1694 },
  'Asia/Kolkata': { lat: 28.6139, lon: 77.209 },
  'Asia/Bangkok': { lat: 13.7563, lon: 100.5018 },
  'Asia/Dubai': { lat: 25.2048, lon: 55.2708 },
  'Europe/London': { lat: 51.5074, lon: -0.1278 },
  'Europe/Paris': { lat: 48.8566, lon: 2.3522 },
  'Europe/Berlin': { lat: 52.52, lon: 13.405 },
  'Europe/Zurich': { lat: 47.3769, lon: 8.5417 },
  'Europe/Oslo': { lat: 59.9139, lon: 10.7522 },
  'America/New_York': { lat: 40.7128, lon: -74.006 },
  'America/Chicago': { lat: 41.8781, lon: -87.6298 },
  'America/Denver': { lat: 39.7392, lon: -104.9903 },
  'America/Los_Angeles': { lat: 34.0522, lon: -118.2437 },
  'America/Toronto': { lat: 43.6532, lon: -79.3832 },
  'America/Sao_Paulo': { lat: -23.5505, lon: -46.6333 },
  'Australia/Sydney': { lat: -33.8688, lon: 151.2093 },
  'Australia/Melbourne': { lat: -37.8136, lon: 144.9631 },
  'Pacific/Auckland': { lat: -36.8485, lon: 174.7633 },
  'Pacific/Honolulu': { lat: 21.3069, lon: -157.8583 },
  'Africa/Johannesburg': { lat: -26.2041, lon: 28.0473 },
  UTC: { lat: 51.5074, lon: -0.1278 },
};

function nowLocalParts(): { date: string; time: string; tz: string } {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return {
    date: `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`,
    time: `${pad(now.getHours())}:${pad(now.getMinutes())}:00`,
    tz: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
  };
}

function nowUtcParts(): { date: string; time: string; tz: string } {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return {
    date: `${now.getUTCFullYear()}-${pad(now.getUTCMonth() + 1)}-${pad(now.getUTCDate())}`,
    time: `${pad(now.getUTCHours())}:${pad(now.getUTCMinutes())}:00`,
    tz: 'UTC',
  };
}

function referenceCoordsForTz(tz: string): { lat: number; lon: number } {
  return TZ_REFERENCE_COORDS[tz] ?? { lat: 51.5074, lon: -0.1278 };
}

function prettyWord(s: string): string {
  return s
    .split('_')
    .map((w) => (w.length > 0 ? w[0]!.toUpperCase() + w.slice(1) : w))
    .join(' ');
}

function isPricingPath(pathname: string): boolean {
  return pathname.replace(/\/+$/, '') === '/pricing';
}

function isAdminPath(pathname: string): boolean {
  return pathname.replace(/\/+$/, '') === '/admin';
}

export function App() {
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [account, setAccount] = useState<MeResponse | null>(null);
  const [authModalOpen, setAuthModalOpen] = useState(false);
  const [authModalInitialTab, setAuthModalInitialTab] = useState<'login' | 'register'>('login');
  const [authModalInitialError, setAuthModalInitialError] = useState<string | null>(null);
  const [chart, setChart] = useState<NatalChart | null>(null);
  const [transits, setTransits] = useState<TransitChart | null>(null);
  const [synastry, setSynastry] = useState<SynastryChart | null>(null);
  const [progressions, setProgressions] = useState<ProgressedChart | null>(null);
  const [solarReturn, setSolarReturn] = useState<SolarReturnChart | null>(null);
  const [composite, setComposite] = useState<CompositeChart | null>(null);

  const initialSeoRoute = useMemo(
    () => (typeof window !== 'undefined' ? matchSeoRoute(window.location.pathname) : null),
    [],
  );
  const initialLegalRoute = useMemo(
    () => (typeof window !== 'undefined' ? matchLegalRoute(window.location.pathname) : null),
    [],
  );
  const initialSignGuideRoute = useMemo(
    () => (typeof window !== 'undefined' ? matchSignGuideRoute(window.location.pathname) : null),
    [],
  );
  const [seoRoute, setSeoRoute] = useState<SeoRouteConfig | null>(initialSeoRoute);
  const [legalRoute, setLegalRoute] = useState<LegalRouteConfig | null>(initialLegalRoute);
  const [signGuideRoute, setSignGuideRoute] = useState<SignGuideRoute | null>(
    initialSignGuideRoute,
  );
  const [pricingRoute, setPricingRoute] = useState<boolean>(
    () => typeof window !== 'undefined' && isPricingPath(window.location.pathname),
  );
  const [adminRoute, setAdminRoute] = useState<boolean>(
    () => typeof window !== 'undefined' && isAdminPath(window.location.pathname),
  );
  const initialNow = useMemo(() => nowLocalParts(), []);
  const [activeSection, setActiveSection] = useState<SectionTab>('chart');
  const [activeEngine, setActiveEngine] = useState<AskEngine>(initialSeoRoute?.engine ?? 'natal');
  const [activeRequest, setActiveRequest] = useState<NatalChartApiRequest | null>(null);
  const [isCalculating, setIsCalculating] = useState(false);
  const [isLiveSky, setIsLiveSky] = useState(false);
  const [liveSkyError, setLiveSkyError] = useState<string | null>(null);
  const [apiError, setApiError] = useState<NatalisApiError | null>(null);
  const [readingSections, setReadingSections] = useState<
    Array<{ title: string; text: string }>
  >([]);
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [askEngine, setAskEngine] = useState<AskEngine>('natal');
  const [pendingFocusNonce, setPendingFocusNonce] = useState(0);

  // 3-Column Sticky Split-Pane state for AI Reading tab
  const [aiBirthEditOpen, setAiBirthEditOpen] = useState(false);
  const [aiActiveSectionId, setAiActiveSectionId] = useState('core_identity');
  const [aiReadingLayout, setAiReadingLayout] = useState<'tabbed' | 'all'>('tabbed');
  const [qaPaneCollapsed, setQaPaneCollapsed] = useState(false);
  const [mobileAskOpen, setMobileAskOpen] = useState(false);
  const [wheelHighlight, setWheelHighlight] = useState<WheelHighlight | null>(null);
  const dockedAskInputRef = useRef<HTMLTextAreaElement | null>(null);
  const mobileAskInputRef = useRef<HTMLTextAreaElement | null>(null);

  // Shared controlled target date/time/tz for Transits & Progressions Time-Machine Scrubber
  const [transitTarget, setTransitTarget] = useState(initialNow);
  const [progTarget, setProgTarget] = useState(initialNow);
  const [isScrubbing, setIsScrubbing] = useState(false);

  // Shared controlled Person B state for Sidebar Drawer + Synastry/Composite Panels
  const [partnerB, setPartnerB] = useState<PartnerBFormState>(DEFAULT_PARTNER_B);
  const [partnerLoading, setPartnerLoading] = useState(false);
  const [partnerError, setPartnerError] = useState<string | null>(null);

  const calcSeqRef = useRef(0);
  const scrubSeqRef = useRef(0);

  const refreshAccount = useCallback(async () => {
    try {
      const me = await fetchMe();
      setAccount(me);
    } catch {
      setAccount(null);
    }
  }, []);

  const openAuthModal = useCallback((mode: 'login' | 'register') => {
    setAuthModalInitialError(null);
    setAuthModalInitialTab(mode);
    setAuthModalOpen(true);
  }, []);

  const openAccountModal = useCallback(() => {
    setAuthModalInitialError(null);
    setAuthModalInitialTab('login');
    setAuthModalOpen(true);
  }, []);

  const accountKey = account
    ? `${account.user.id}:${account.user.tier}:${account.user.report_credits}:${account.user.ask_credits}`
    : 'guest';

  const interpController = useNatalInterpretation(
    activeRequest,
    setReadingSections,
    () => {
      void refreshAccount();
    },
    accountKey,
  );

  const availableEngines = useMemo(() => {
    const list: Array<{ id: AskEngine; label: string }> = [];
    if (chart) list.push({ id: 'natal', label: ENGINE_LABELS.natal });
    if (transits) list.push({ id: 'transits', label: ENGINE_LABELS.transits });
    if (synastry) list.push({ id: 'synastry', label: ENGINE_LABELS.synastry });
    if (progressions) list.push({ id: 'progressions', label: ENGINE_LABELS.progressions });
    if (solarReturn) list.push({ id: 'solar_return', label: ENGINE_LABELS.solar_return });
    if (composite) list.push({ id: 'composite', label: ENGINE_LABELS.composite });
    return list;
  }, [chart, transits, synastry, progressions, solarReturn, composite]);

  const effectiveAskEngine: AskEngine = useMemo(() => {
    if (availableEngines.some((e) => e.id === askEngine)) return askEngine;
    return 'natal';
  }, [askEngine, availableEngines]);

  const activeAskChartData: unknown = useMemo(() => {
    switch (effectiveAskEngine) {
      case 'transits':
        return transits;
      case 'synastry':
        return synastry;
      case 'progressions':
        return progressions;
      case 'solar_return':
        return solarReturn;
      case 'composite':
        return composite;
      case 'natal':
        return chart;
    }
  }, [effectiveAskEngine, chart, transits, synastry, progressions, solarReturn, composite]);

  const askIdentityKey = useMemo(
    () => buildChartIdentityKey(effectiveAskEngine, activeAskChartData),
    [effectiveAskEngine, activeAskChartData],
  );

  const suggestionChips = useMemo(
    () => buildSuggestionChips(effectiveAskEngine, activeAskChartData),
    [effectiveAskEngine, activeAskChartData],
  );

  const askController = useChartAsk({
    engine: effectiveAskEngine,
    chartData: activeAskChartData,
    chartIdentityKey: askIdentityKey,
    onUsageUpdated: () => {
      void refreshAccount();
    },
    accountKey,
  });

  const handleExportMarkdown = useCallback(() => {
    if (!chart) return;
    downloadReportMarkdown(chart, readingSections, {
      transits,
      synastry,
      progressions,
      solarReturn,
      composite,
      qaMessages: askController.messages,
    });
    setExportStatus('Downloaded Markdown chart report.');
  }, [chart, readingSections, transits, synastry, progressions, solarReturn, composite, askController.messages]);

  const handleAskFocusFromBento = useCallback(
    (focus: AskFocusContext) => {
      setAskEngine('natal');
      askController.setFocusContext(focus);
      setActiveSection('ai');
      setQaPaneCollapsed(false);
      setPendingFocusNonce((n) => n + 1);
    },
    [askController],
  );

  const handleScopeQuestion = useCallback(
    (focus: AskFocusContext) => {
      askController.setFocusContext(focus);
      setQaPaneCollapsed(false);
      const isNarrow = typeof window !== 'undefined' && window.innerWidth < 1280;
      if (isNarrow) {
        setMobileAskOpen(true);
        window.setTimeout(() => mobileAskInputRef.current?.focus(), 60);
      } else {
        window.setTimeout(() => dockedAskInputRef.current?.focus(), 40);
      }
    },
    [askController],
  );

  const handleMiniWheelSelectPoint = useCallback(
    (point: ChartPoint) => {
      const targetChart = effectiveAskEngine === 'composite' && composite ? composite.chart : chart;
      if (!targetChart) return;
      const focus = buildPlanetFocus(point, targetChart, 'wheel');
      if (focus) {
        handleScopeQuestion(focus);
      }
    },
    [effectiveAskEngine, composite, chart, handleScopeQuestion],
  );

  // Close mobile Q&A slide-over drawer cleanly on Escape.
  useEffect(() => {
    if (!mobileAskOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMobileAskOpen(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [mobileAskOpen]);

  useEffect(() => {
    if (!account) return;
    const onFocus = () => {
      void refreshAccount();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [account, refreshAccount]);

  useEffect(() => {
    const controller = new AbortController();
    fetchHealth(controller.signal)
      .then(setHealth)
      .catch(() => {
        setHealth(null);
      });
    fetchMe(controller.signal)
      .then(setAccount)
      .catch(() => {
        setAccount(null);
      });

    if (typeof window !== 'undefined' && window.location.search) {
      const params = new URLSearchParams(window.location.search);
      const authStatus = params.get('auth');
      const authErr = params.get('auth_error');
      if (authStatus || authErr) {
        if (authErr) {
          const messageMap: Record<string, string> = {
            google_auth_cancelled: 'Google sign-in was cancelled.',
            google_state_invalid: 'Google sign-in session expired. Please try again.',
            disposable_email_not_allowed:
              'Disposable or temporary email addresses are not allowed.',
          };
          setAuthModalInitialError(
            messageMap[authErr] ?? 'Google sign-in could not be completed. Please try again.',
          );
          setAuthModalInitialTab('login');
          setAuthModalOpen(true);
        }
        params.delete('auth');
        params.delete('auth_error');
        const nextQuery = params.toString();
        const nextUrl = `${window.location.pathname}${nextQuery ? `?${nextQuery}` : ''}${window.location.hash}`;
        window.history.replaceState({}, '', nextUrl);
      }
    }

    return () => controller.abort();
  }, []);

  useEffect(() => {
    if (legalRoute) {
      applyLegalDocumentMeta(legalRoute);
    } else if (adminRoute) {
      document.title = 'Admin Console — NatalisChart';
    } else if (pricingRoute) {
      applyDocumentMeta(
        'Pricing — NatalisChart (Free, $4.99 Chart Pass & Pro Plans)',
        'Free birth chart calculator, $4.99 One-Time Chart Pass (no subscription), or Natalis Pro ($9.99/mo or $79/yr).',
        '/pricing',
      );
      recordAnalyticsEvent('page:pricing');
    } else if (signGuideRoute) {
      applySignGuideDocumentMeta(signGuideRoute);
    } else {
      applySeoDocumentMeta(seoRoute);
    }
  }, [seoRoute, legalRoute, pricingRoute, adminRoute, signGuideRoute]);

  useEffect(() => {
    const onPopState = () => {
      const nextAdmin = isAdminPath(window.location.pathname);
      const nextPricing = !nextAdmin && isPricingPath(window.location.pathname);
      const nextLegal =
        nextAdmin || nextPricing ? null : matchLegalRoute(window.location.pathname);
      const nextSignGuide =
        nextAdmin || nextPricing || nextLegal
          ? null
          : matchSignGuideRoute(window.location.pathname);
      setAdminRoute(nextAdmin);
      setPricingRoute(nextPricing);
      setLegalRoute(nextLegal);
      setSignGuideRoute(nextSignGuide);
      const next =
        nextAdmin || nextPricing || nextLegal || nextSignGuide
          ? null
          : matchSeoRoute(window.location.pathname);
      setSeoRoute(next);
      if (next) {
        setActiveEngine(next.engine);
        setActiveSection('chart');
      }
    };
    window.addEventListener('popstate', onPopState);
    return () => window.removeEventListener('popstate', onPopState);
  }, []);

  const navigateSeoRoute = useCallback((path: string) => {
    window.history.pushState({}, '', path);
    const nextAdmin = isAdminPath(path);
    const nextPricing = !nextAdmin && isPricingPath(path);
    const nextLegal = nextAdmin || nextPricing ? null : matchLegalRoute(path);
    const nextSignGuide =
      nextAdmin || nextPricing || nextLegal ? null : matchSignGuideRoute(path);
    setAdminRoute(nextAdmin);
    setPricingRoute(nextPricing);
    setLegalRoute(nextLegal);
    setSignGuideRoute(nextSignGuide);
    const next =
      nextAdmin || nextPricing || nextLegal || nextSignGuide ? null : matchSeoRoute(path);
    setSeoRoute(next);
    if (next) {
      setActiveEngine(next.engine);
      setActiveSection('chart');
    } else if (!nextLegal && !nextPricing && !nextAdmin && !nextSignGuide) {
      setActiveEngine('natal');
      setActiveSection('chart');
    }
    window.scrollTo({ top: 0, behavior: 'smooth' });
  }, []);

  // Automatically calculate the current Live Sky on initial mount so the Bento workspace
  // is immediately balanced and interactive (zero server storage).
  useEffect(() => {
    const seq = ++calcSeqRef.current;
    const local = nowLocalParts();
    const coords = referenceCoordsForTz(local.tz);
    const localReq: NatalChartApiRequest = {
      date: local.date,
      time: local.time,
      unknown_time: false,
      timezone: local.tz,
      disambiguation: 'earlier',
      latitude: coords.lat,
      longitude: coords.lon,
      zodiac_mode: initialSeoRoute?.zodiacMode ?? 'tropical',
      house_system: 'placidus',
      polar_fallback: 'porphyry',
      node_mode: 'true',
      include_minor_aspects: false,
    };

    const applyLiveSky = (req: NatalChartApiRequest, computed: NatalChart) => {
      if (calcSeqRef.current !== seq) return;
      setChart(computed);
      setActiveRequest(req);
      setIsLiveSky(true);
      setLiveSkyError(null);
    };

    computeNatalChart(localReq)
      .then((computed) => applyLiveSky(localReq, computed))
      .catch(() => {
        if (calcSeqRef.current !== seq) return;
        const utc = nowUtcParts();
        const utcReq: NatalChartApiRequest = {
          ...localReq,
          date: utc.date,
          time: utc.time,
          timezone: 'UTC',
          latitude: 51.5074,
          longitude: -0.1278,
        };
        computeNatalChart(utcReq)
          .then((computed) => applyLiveSky(utcReq, computed))
          .catch((err) => {
            if (calcSeqRef.current !== seq) return;
            setLiveSkyError(
              err instanceof Error ? err.message : 'Unable to compute Live Sky chart.',
            );
          });
      });
  }, [initialSeoRoute]);

  const handleCalculate = useCallback(async (request: NatalChartApiRequest) => {
    const seq = ++calcSeqRef.current;
    setIsCalculating(true);
    setApiError(null);
    setLiveSkyError(null);
    setPartnerError(null);
    try {
      const computed = await computeNatalChart(request);
      if (calcSeqRef.current !== seq) return;
      setChart(computed);
      setIsLiveSky(false);
      setTransits(null);
      setSynastry(null);
      setProgressions(null);
      setSolarReturn(null);
      setComposite(null);
      setAskEngine('natal');
      setActiveEngine('natal');
      setActiveRequest(request);
      setActiveSection('chart');
    } catch (err) {
      if (calcSeqRef.current !== seq) return;
      if (err instanceof NatalisApiError) {
        setApiError(err);
      } else {
        setApiError(
          new NatalisApiError(0, {
            code: 'network_error',
            message: err instanceof Error ? err.message : 'Unable to reach Natalis backend.',
            details: null,
          }),
        );
      }
    } finally {
      if (calcSeqRef.current === seq) {
        setIsCalculating(false);
      }
    }
  }, []);

  const runTransitStep = useCallback(
    async (natalReq: NatalChartApiRequest, nextDate: string, nextTime: string, nextTz: string) => {
      const seq = ++scrubSeqRef.current;
      setTransitTarget({ date: nextDate, time: nextTime, tz: nextTz });
      setIsScrubbing(true);
      try {
        const result = await computeTransitChart({
          natal: natalReq,
          transit_date: nextDate,
          transit_time: nextTime,
          transit_timezone: nextTz.trim() || 'UTC',
          transit_disambiguation: 'earlier',
        });
        if (scrubSeqRef.current !== seq) return;
        setTransits(result);
        setAskEngine('transits');
      } catch {
        // Keep previous overlay intact on transient scrub/DST errors.
      } finally {
        if (scrubSeqRef.current === seq) setIsScrubbing(false);
      }
    },
    [],
  );

  const runProgressionStep = useCallback(
    async (natalReq: NatalChartApiRequest, nextDate: string, nextTime: string, nextTz: string) => {
      const seq = ++scrubSeqRef.current;
      const safeDate = nextDate < natalReq.date ? natalReq.date : nextDate;
      setProgTarget({ date: safeDate, time: nextTime, tz: nextTz });
      setIsScrubbing(true);
      try {
        const result = await computeSecondaryProgressions({
          natal: natalReq,
          target_date: safeDate,
          target_time: nextTime,
          target_timezone: nextTz.trim() || 'UTC',
          target_disambiguation: 'earlier',
        });
        if (scrubSeqRef.current !== seq) return;
        setProgressions(result);
        setAskEngine('progressions');
      } catch {
        // Keep previous overlay intact on transient scrub/DST errors.
      } finally {
        if (scrubSeqRef.current === seq) setIsScrubbing(false);
      }
    },
    [],
  );

  const handleEngineSwitch = useCallback(
    (nextEngine: AskEngine) => {
      setActiveEngine(nextEngine);
      setPartnerError(null);
      if (nextEngine === 'transits' && activeRequest && !transits) {
        void runTransitStep(activeRequest, transitTarget.date, transitTarget.time, transitTarget.tz);
      } else if (nextEngine === 'progressions' && activeRequest && !progressions) {
        const minSafe =
          progTarget.date <= activeRequest.date
            ? shiftDateString(activeRequest.date, { days: 1 })
            : progTarget.date;
        void runProgressionStep(activeRequest, minSafe, progTarget.time, progTarget.tz);
      }
      if (nextEngine === 'natal') {
        setAskEngine('natal');
      } else if (
        (nextEngine === 'transits' && transits) ||
        (nextEngine === 'synastry' && synastry) ||
        (nextEngine === 'progressions' && progressions) ||
        (nextEngine === 'solar_return' && solarReturn) ||
        (nextEngine === 'composite' && composite)
      ) {
        setAskEngine(nextEngine);
      }
    },
    [
      activeRequest,
      transits,
      synastry,
      progressions,
      solarReturn,
      composite,
      transitTarget,
      progTarget,
      runTransitStep,
      runProgressionStep,
    ],
  );

  const handleSidebarPartnerSubmit = useCallback(async () => {
    if (!activeRequest) return;
    if (activeEngine !== 'synastry' && activeEngine !== 'composite') return;
    const lat = parseCoordinate(partnerB.latitude, 'lat');
    const lon = parseCoordinate(partnerB.longitude, 'lon');
    if (lat === null || lon === null) {
      setPartnerError('Partner B coordinates are invalid.');
      return;
    }

    const req: SynastryApiRequest = {
      label_a: partnerB.labelA.trim() || 'Person A',
      label_b: partnerB.labelB.trim() || 'Person B',
      person_a: activeRequest,
      person_b: {
        date: partnerB.date,
        time: partnerB.unknownTime ? null : partnerB.time,
        unknown_time: partnerB.unknownTime,
        timezone: partnerB.timezone.trim() || 'UTC',
        disambiguation: null,
        latitude: lat,
        longitude: lon,
        zodiac_mode: activeRequest.zodiac_mode,
        house_system: activeRequest.house_system,
        polar_fallback: activeRequest.polar_fallback,
        node_mode: activeRequest.node_mode,
        include_minor_aspects: activeRequest.include_minor_aspects,
      },
    };

    setPartnerLoading(true);
    setPartnerError(null);
    try {
      if (activeEngine === 'synastry') {
        const result = await computeSynastry(req);
        setSynastry(result);
        setAskEngine('synastry');
      } else {
        const result = await computeCompositeChart(req);
        setComposite(result);
        setAskEngine('composite');
      }
    } catch (err) {
      setPartnerError(err instanceof Error ? err.message : 'Failed to compute relationship chart.');
    } finally {
      setPartnerLoading(false);
    }
  }, [activeRequest, activeEngine, partnerB]);

  const engineReady = Boolean(health?.database.ok && health?.llm.ok);
  const mathReadyOnly = Boolean(health?.database.ok && !health?.llm.ok);
  const engineStatusClass = engineReady
    ? 'engine-dot-ok'
    : mathReadyOnly
      ? 'engine-dot-warn'
      : 'engine-dot-off';
  const engineStatusLabel = engineReady
    ? 'Engine Ready'
    : mathReadyOnly
      ? 'Engine Ready (LLM Offline)'
      : 'Engine Offline';
  const engineStatusTooltip = health
    ? `PostgreSQL: ${health.database.ok ? 'Ready' : 'Offline'} · DE441 .se1: Verified · Cloud AI: ${health.llm.ok ? 'Online' : 'Offline'}`
    : 'Backend readiness check pending or unreachable';

  const accountLabel = account
    ? account.user.display_name || account.user.email
    : 'Sign In / Free Account';
  const accountIsPro = account?.user.tier === 'pro';

  return (
    <div className="app-shell">
      <header className="site-header">
        <div
          className="brand"
          style={{ cursor: 'pointer' }}
          onClick={() => {
            if (pricingRoute || legalRoute || adminRoute) {
              navigateSeoRoute('/');
            } else {
              setActiveSection('chart');
            }
          }}
        >
          <span className="brand-mark" aria-hidden="true">
            ✦
          </span>
          <div className="brand-copy">
            <h1>Natalis</h1>
            <p className="subtitle">Swiss Ephemeris · Cloud AI</p>
          </div>
        </div>

        <nav className="top-nav no-print" role="tablist" aria-label="Chart sections">
          {SECTION_TABS.map((tab) => {
            const disabled = !chart && tab.id !== 'chart';
            const isActive = !pricingRoute && !legalRoute && !adminRoute && activeSection === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={isActive}
                disabled={disabled}
                className={isActive ? 'top-nav-tab top-nav-tab-active' : 'top-nav-tab'}
                onClick={() => {
                  if (pricingRoute || legalRoute || adminRoute || signGuideRoute) {
                    window.history.pushState({}, '', '/');
                    setPricingRoute(false);
                    setAdminRoute(false);
                    setLegalRoute(null);
                    setSignGuideRoute(null);
                    setSeoRoute(null);
                  }
                  setActiveSection(tab.id);
                }}
              >
                {tab.label}
                {tab.id === 'ai' && (interpController.isStreaming || askController.isStreaming) && (
                  <span className="live-pulse" aria-label="streaming" />
                )}
              </button>
            );
          })}
        </nav>

        <div className="header-right-controls">
          {account?.is_admin && (
            <a
              href="/admin"
              className={
                adminRoute
                  ? 'btn-chip btn-chip-active no-print pricing-nav-link'
                  : 'btn-chip no-print pricing-nav-link'
              }
              onClick={(e) => {
                e.preventDefault();
                navigateSeoRoute('/admin');
              }}
            >
              Admin
            </a>
          )}

          <a
            href="/pricing"
            className={
              pricingRoute
                ? 'btn-chip btn-chip-active no-print pricing-nav-link'
                : 'btn-chip no-print pricing-nav-link'
            }
            onClick={(e) => {
              e.preventDefault();
              navigateSeoRoute('/pricing');
            }}
          >
            Pricing
          </a>

          <button
            type="button"
            className={account ? 'account-pill account-pill-signed-in no-print' : 'account-pill no-print'}
            onClick={() => openAuthModal('login')}
            title={account ? `${account.user.email} (${accountIsPro ? 'Pro' : 'Free'})` : 'Sign in or create a free account'}
          >
            {account && (
              <span
                className={accountIsPro ? 'tier-badge tier-badge-pro' : 'tier-badge tier-badge-free'}
              >
                {accountIsPro ? 'PRO' : 'FREE'}
              </span>
            )}
            <span className="account-pill-text">{accountLabel}</span>
          </button>

          <div
            className="engine-status"
            title={engineStatusTooltip}
            aria-label={`Backend status: ${engineStatusLabel}`}
          >
            <span className={`engine-dot ${engineStatusClass}`} aria-hidden="true" />
            <span>{engineStatusLabel}</span>
          </div>
        </div>
      </header>

      {legalRoute ? (
        <main className="legal-main">
          <LegalPage route={legalRoute} onNavigate={navigateSeoRoute} />
        </main>
      ) : adminRoute ? (
        <main className="legal-main admin-main">
          {account?.is_admin ? (
            <AdminDashboard onNavigate={navigateSeoRoute} />
          ) : (
            <article className="card legal-page">
              <h2>Administrator Access Required</h2>
              <p className="muted">
                Sign in with an allowlisted founder email address (configured via{' '}
                <code>ADMIN_EMAILS</code>) to access the NatalisChart Founder Console.
              </p>
              <div className="welcome-hero-actions">
                <button
                  type="button"
                  className="btn-gold-solid"
                  onClick={() => openAuthModal('login')}
                >
                  Sign In
                </button>
                <button
                  type="button"
                  className="btn-chip"
                  onClick={() => navigateSeoRoute('/')}
                >
                  &larr; Back to Calculator
                </button>
              </div>
            </article>
          )}
        </main>
      ) : pricingRoute ? (
        <main className="legal-main pricing-main">
          <PricingPage
            isSignedIn={Boolean(account)}
            isPro={accountIsPro}
            onNavigate={navigateSeoRoute}
            onOpenAuth={openAuthModal}
          />
        </main>
      ) : signGuideRoute ? (
        <main className="legal-main">
          <SignGuidePage route={signGuideRoute} onNavigate={navigateSeoRoute} />
        </main>
      ) : (
        <>
          {!seoRoute && !accountIsPro && activeSection === 'chart' && (
            <WelcomeHeroStrip
              onFocusBirthForm={() => {
                const input = document.getElementById('birth-date');
                if (input) {
                  input.scrollIntoView({ behavior: 'smooth', block: 'center' });
                  input.focus();
                }
              }}
              onNavigatePricing={() => navigateSeoRoute('/pricing')}
            />
          )}

          {seoRoute && (
            <section className="card seo-intro-banner no-print" aria-label={seoRoute.heading}>
              <div className="seo-intro-copy">
                <h2>{seoRoute.heading}</h2>
                <p className="muted">{seoRoute.lead}</p>
                {seoRoute.highlightRole && chart && (() => {
                  const big3 = extractBigThree(chart);
                  let labelText: string;
                  if (seoRoute.highlightRole === 'rising') {
                    labelText = big3.rising
                      ? `Your Rising Sign: ${big3.rising.copy.glyph} ${big3.rising.copy.label} (${big3.rising.formattedPosition})`
                      : 'Enter your exact birth time to reveal your Rising sign';
                  } else if (seoRoute.highlightRole === 'moon') {
                    labelText = big3.moon
                      ? `Your Moon Sign: ${big3.moon.copy.glyph} ${big3.moon.copy.label} (${big3.moon.formattedPosition})`
                      : 'Calculate your chart to reveal your Moon sign';
                  } else {
                    const parts: string[] = [];
                    if (big3.sun) parts.push(`${big3.sun.copy.glyph} ${big3.sun.copy.label} Sun`);
                    if (big3.moon) parts.push(`${big3.moon.copy.glyph} ${big3.moon.copy.label} Moon`);
                    if (big3.rising) {
                      parts.push(`${big3.rising.copy.glyph} ${big3.rising.copy.label} Rising`);
                    }
                    labelText = `Your Big Three: ${parts.join(' · ')}`;
                  }
                  return (
                    <div className="seo-result-pill" role="status">
                      <span>{labelText}</span>
                      <button
                        type="button"
                        className="btn-chip btn-chip-active"
                        onClick={() => {
                          void downloadBigThreeShareCard(chart, 'story').then((ok) => {
                            setExportStatus(
                              ok
                                ? 'Downloaded Big Three Story Card (9:16) PNG.'
                                : 'Big Three Share Card export failed.',
                            );
                          });
                        }}
                      >
                        Download Story Card
                      </button>
                    </div>
                  );
                })()}
              </div>
              <div className="seo-intro-links">
                {SEO_ROUTES.map((r) => (
                  <a
                    key={r.path}
                    href={r.path}
                    className={r.path === seoRoute.path ? 'btn-chip btn-chip-active' : 'btn-chip'}
                    onClick={(e) => {
                      e.preventDefault();
                      navigateSeoRoute(r.path);
                    }}
                  >
                    {r.shortLabel}
                  </a>
                ))}
              </div>
            </section>
          )}

          <main
        className={`bento-workspace ${
          activeSection === 'ai'
            ? `ai-split-workspace ${qaPaneCollapsed ? 'ai-split-qa-collapsed' : ''}`
            : activeSection !== 'chart'
              ? 'bento-focused'
              : ''
        }`}
      >
        {activeSection !== 'ai' ? (
          /* Column 1: Compact Left Sidebar (Birth Data + Vault + Conditional Person B Drawer) */
          <aside className="bento-sidebar" aria-label="Birth data calculator">
            <BirthForm
              onSubmit={handleCalculate}
              isLoading={isCalculating}
              apiError={apiError}
              account={account}
              onVaultChanged={() => void refreshAccount()}
              onOpenAuth={openAuthModal}
              onOpenAccount={openAccountModal}
              initialZodiacMode={seoRoute?.zodiacMode}
            />
            {(activeEngine === 'synastry' || activeEngine === 'composite') && activeRequest && (
              <SidebarPartnerB
                mode={activeEngine}
                partnerB={partnerB}
                onChange={setPartnerB}
                onSubmit={() => void handleSidebarPartnerSubmit()}
                isLoading={partnerLoading}
                errorMsg={partnerError}
              />
            )}
          </aside>
        ) : (
          /* AI Reading Tab — Left Sticky Companion (Birth Summary + Mini-Wheel + Section Nav) */
          <aside className="ai-left-companion" aria-label="AI reading companion">
            {chart && (
              <div className="card birth-summary-card">
                <div className="birth-summary-top">
                  <div className="birth-summary-copy">
                    <span className="birth-summary-label">Active Chart</span>
                    <strong className="birth-summary-title">{chart.time.timezone}</strong>
                    <span className="mono muted birth-summary-meta">
                      {chart.time.local_datetime.slice(0, 10)} ·{' '}
                      {chart.meta.zodiac_mode === 'tropical' ? 'Tropical' : 'Sidereal'}
                      {chart.meta.effective_house_system
                        ? ` · ${prettyWord(chart.meta.effective_house_system)}`
                        : ' · No Houses'}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="btn-chip no-print"
                    aria-expanded={aiBirthEditOpen}
                    onClick={() => setAiBirthEditOpen((v) => !v)}
                  >
                    {aiBirthEditOpen ? 'Close ▴' : 'Edit ▾'}
                  </button>
                </div>

                {aiBirthEditOpen && (
                  <div className="birth-summary-editor">
                    <BirthForm
                      onSubmit={(req) => {
                        setAiBirthEditOpen(false);
                        void handleCalculate(req);
                      }}
                      isLoading={isCalculating}
                      apiError={apiError}
                      account={account}
                      onVaultChanged={() => void refreshAccount()}
                      onOpenAuth={openAuthModal}
                      onOpenAccount={openAccountModal}
                      initialZodiacMode={seoRoute?.zodiacMode}
                    />
                  </div>
                )}
              </div>
            )}

            {chart && (
              <div className="card mini-wheel-card" aria-label="Interactive mini chart wheel">
                <div className="mini-wheel-head">
                  <span className="mini-wheel-title">
                    {effectiveAskEngine === 'composite' ? 'Composite Wheel' : 'Live Mini-Wheel'}
                  </span>
                  <span className="muted mini-wheel-hint no-print">Click glyph to ask</span>
                </div>
                <NatalWheel
                  compact
                  svgId="natalis-mini-wheel"
                  chart={
                    effectiveAskEngine === 'composite' && composite ? composite.chart : chart
                  }
                  transits={effectiveAskEngine === 'transits' ? transits : null}
                  synastry={effectiveAskEngine === 'synastry' ? synastry : null}
                  progressions={effectiveAskEngine === 'progressions' ? progressions : null}
                  solarReturn={effectiveAskEngine === 'solar_return' ? solarReturn : null}
                  externalHighlight={wheelHighlight}
                  onSelectPoint={handleMiniWheelSelectPoint}
                />
              </div>
            )}

            <nav className="card ai-section-nav no-print" aria-label="Section navigator">
              <div className="ai-section-nav-head">
                <span className="ai-section-nav-title">Sections</span>
                <div className="segmented-toggle" role="group" aria-label="Navigator view mode">
                  <button
                    type="button"
                    className={
                      aiReadingLayout === 'tabbed'
                        ? 'segmented-btn segmented-btn-active'
                        : 'segmented-btn'
                    }
                    aria-pressed={aiReadingLayout === 'tabbed'}
                    onClick={() => setAiReadingLayout('tabbed')}
                  >
                    Tabbed
                  </button>
                  <button
                    type="button"
                    className={
                      aiReadingLayout === 'all'
                        ? 'segmented-btn segmented-btn-active'
                        : 'segmented-btn'
                    }
                    aria-pressed={aiReadingLayout === 'all'}
                    onClick={() => setAiReadingLayout('all')}
                  >
                    All
                  </button>
                </div>
              </div>

              <div className="ai-section-nav-list">
                {interpController.sections.map((sec) => {
                  const state = interpController.sectionState[sec.id] ?? 'idle';
                  const isActive = aiActiveSectionId === sec.id;
                  const num = String(sec.index).padStart(2, '0');
                  return (
                    <button
                      key={sec.id}
                      type="button"
                      className={
                        isActive ? 'section-nav-item section-nav-item-active' : 'section-nav-item'
                      }
                      onClick={() => {
                        setAiActiveSectionId(sec.id);
                        if (aiReadingLayout === 'all') {
                          document
                            .getElementById(`reading-section-${sec.id}`)
                            ?.scrollIntoView({ behavior: 'smooth', block: 'start' });
                        }
                      }}
                    >
                      <span className="mono section-nav-num">{num}</span>
                      <span className="section-nav-label">{sec.title}</span>
                      {state === 'streaming' && <span className="live-pulse" aria-hidden="true" />}
                      {state === 'done' && <span className="section-done-dot" aria-hidden="true" />}
                    </button>
                  );
                })}
              </div>
            </nav>
          </aside>
        )}

        {activeSection === 'chart' ? (
          <>
            {/* Column 2: 6-Engine Switcher + Centerpiece Wheel + Scrubber + Active Module */}
            <div className="bento-center">
              <div
                className="engine-switcher-strip no-print"
                role="tablist"
                aria-label="Chart engine"
              >
                {ENGINE_SWITCHER_TABS.map((eng) => {
                  const isActive = activeEngine === eng.id;
                  const hasOverlay =
                    (eng.id === 'transits' && Boolean(transits)) ||
                    (eng.id === 'synastry' && Boolean(synastry)) ||
                    (eng.id === 'progressions' && Boolean(progressions)) ||
                    (eng.id === 'solar_return' && Boolean(solarReturn)) ||
                    (eng.id === 'composite' && Boolean(composite));
                  return (
                    <button
                      key={eng.id}
                      type="button"
                      role="tab"
                      aria-selected={isActive}
                      className={isActive ? 'engine-pill engine-pill-active' : 'engine-pill'}
                      onClick={() => handleEngineSwitch(eng.id)}
                    >
                      <span>{eng.label}</span>
                      {hasOverlay && <span className="engine-pill-dot" aria-hidden="true" />}
                    </button>
                  );
                })}
              </div>

              {chart ? (
                <>
                  <section
                    className="card wheel-stage"
                    aria-label="Interactive natal chart wheel"
                  >
                    <div className="wheel-panel-header">
                      <div>
                        <div className="wheel-title-row">
                          <h2>Natal Chart Wheel</h2>
                          {isLiveSky && (
                            <span className="live-sky-badge" aria-label="Live Sky current moment">
                              <span className="live-sky-dot" aria-hidden="true" />
                              LIVE SKY · NOW
                            </span>
                          )}
                        </div>
                        <span className="mono muted wheel-meta-line">
                          {chart.time.utc_timestamp} ·{' '}
                          {chart.meta.zodiac_mode === 'tropical'
                            ? 'Tropical'
                            : 'Sidereal (Lahiri)'}
                          {chart.meta.effective_house_system
                            ? ` · ${prettyWord(chart.meta.effective_house_system)}`
                            : ' · No Houses'}
                        </span>
                      </div>
                      <div className="export-actions no-print" aria-label="Export and print controls">
                        <button
                          type="button"
                          className="btn-ghost"
                          onClick={() => {
                            const ok = downloadChartSvg('natalis-chart-wheel', chart);
                            setExportStatus(
                              ok ? 'Downloaded vector SVG wheel.' : 'SVG export failed.',
                            );
                          }}
                        >
                          Export SVG
                        </button>
                        <button
                          type="button"
                          className="btn-ghost"
                          onClick={async () => {
                            const ok = await downloadChartPng('natalis-chart-wheel', chart);
                            setExportStatus(
                              ok ? 'Downloaded 2x PNG wheel.' : 'PNG export failed.',
                            );
                          }}
                        >
                          Export PNG
                        </button>
                        <button
                          type="button"
                          className="btn-ghost"
                          onClick={async () => {
                            const ok = await downloadNatalShareCard('natalis-chart-wheel', chart);
                            setExportStatus(
                              ok
                                ? 'Downloaded 1080×1920 vertical Share Card PNG.'
                                : 'Share Card export failed.',
                            );
                          }}
                        >
                          Share Card
                        </button>
                        <button
                          type="button"
                          className="btn-ghost"
                          onClick={handleExportMarkdown}
                        >
                          Export Report (.md)
                        </button>
                        <button
                          type="button"
                          className="btn-ghost"
                          onClick={() => window.print()}
                        >
                          Print Report
                        </button>
                      </div>
                    </div>

                    {exportStatus && (
                      <p className="muted export-status no-print" role="status" aria-live="polite">
                        {exportStatus}
                      </p>
                    )}

                    {/* Inline astronomical notices (Unknown Birth Time, Arctic Fallback, DST Fold) */}
                    {chart.warnings.length > 0 && (
                      <div className="stage-warnings">
                        {chart.warnings.map((w, idx) => {
                          if (w.category === 'time' && w.code === 'unknown_birth_time') {
                            return (
                              <div key={idx} className="alert alert-info" role="status">
                                <strong>Unknown Birth Time Mode:</strong> Calculated at{' '}
                                {w.defaulted_local_time} local noon. Ascendant, Midheaven, and
                                Houses omitted. Moon carries a {w.moon_uncertainty_degrees} daily
                                range.
                              </div>
                            );
                          }
                          if (w.category === 'house' && w.code === 'high_latitude_fallback') {
                            return (
                              <div key={idx} className="alert alert-warning" role="status">
                                <strong>High-Latitude House Fallback:</strong>{' '}
                                {prettyWord(w.requested)} undefined at {w.latitude.toFixed(2)}°;
                                using <strong>{prettyWord(w.effective)}</strong> houses.
                              </div>
                            );
                          }
                          if (w.category === 'time' && w.code === 'dst_fold_disambiguated') {
                            return (
                              <div key={idx} className="alert alert-info" role="status">
                                <strong>DST Fall-Back Disambiguated:</strong> Resolved using the{' '}
                                <strong>{w.chosen}</strong> occurrence.
                              </div>
                            );
                          }
                          return null;
                        })}
                      </div>
                    )}

                    <div className="wheel-glow-stage">
                      <NatalWheel
                        chart={chart}
                        transits={activeEngine === 'transits' ? transits : null}
                        synastry={activeEngine === 'synastry' ? synastry : null}
                        progressions={activeEngine === 'progressions' ? progressions : null}
                        solarReturn={activeEngine === 'solar_return' ? solarReturn : null}
                      />
                    </div>

                    {activeRequest &&
                      (activeEngine === 'transits' || activeEngine === 'progressions') && (
                        <TimeMachineScrubber
                          mode={activeEngine}
                          date={activeEngine === 'transits' ? transitTarget.date : progTarget.date}
                          time={activeEngine === 'transits' ? transitTarget.time : progTarget.time}
                          timezone={
                            activeEngine === 'transits' ? transitTarget.tz : progTarget.tz
                          }
                          minDate={
                            activeEngine === 'progressions' ? activeRequest.date : undefined
                          }
                          isLoading={isScrubbing}
                          onStepDate={(nextDate, nextTime, nextTz) => {
                            if (activeEngine === 'transits') {
                              void runTransitStep(activeRequest, nextDate, nextTime, nextTz);
                            } else {
                              void runProgressionStep(activeRequest, nextDate, nextTime, nextTz);
                            }
                          }}
                        />
                      )}
                  </section>

                  {activeRequest && activeEngine !== 'natal' && (
                    <div className="overlay-container">
                      {activeEngine === 'transits' ? (
                        <TransitPanel
                          natalRequest={activeRequest}
                          transits={transits}
                          targetDate={transitTarget.date}
                          targetTime={transitTarget.time}
                          targetTimezone={transitTarget.tz}
                          onTargetChange={(d, t, tz) => setTransitTarget({ date: d, time: t, tz })}
                          onTransitsChange={(next) => {
                            setTransits(next);
                            setAskEngine(next ? 'transits' : 'natal');
                          }}
                          llmOnline={health ? health.llm.ok : null}
                          onOpenAuth={openAuthModal}
                          onOpenAccount={openAccountModal}
                          onUsageUpdated={() => void refreshAccount()}
                        />
                      ) : activeEngine === 'synastry' ? (
                        <SynastryPanel
                          natalRequest={activeRequest}
                          synastry={synastry}
                          partnerB={partnerB}
                          onPartnerBChange={setPartnerB}
                          onSynastryChange={(next) => {
                            setSynastry(next);
                            setAskEngine(next ? 'synastry' : 'natal');
                          }}
                          llmOnline={health ? health.llm.ok : null}
                          onOpenAuth={openAuthModal}
                          onOpenAccount={openAccountModal}
                          onUsageUpdated={() => void refreshAccount()}
                        />
                      ) : activeEngine === 'progressions' ? (
                        <ProgressionPanel
                          natalRequest={activeRequest}
                          progressions={progressions}
                          targetDate={progTarget.date}
                          targetTime={progTarget.time}
                          targetTimezone={progTarget.tz}
                          onTargetChange={(d, t, tz) => setProgTarget({ date: d, time: t, tz })}
                          onProgressionsChange={(next) => {
                            setProgressions(next);
                            setAskEngine(next ? 'progressions' : 'natal');
                          }}
                          llmOnline={health ? health.llm.ok : null}
                          onOpenAuth={openAuthModal}
                          onOpenAccount={openAccountModal}
                          onUsageUpdated={() => void refreshAccount()}
                        />
                      ) : activeEngine === 'solar_return' ? (
                        <SolarReturnPanel
                          natalRequest={activeRequest}
                          solarReturn={solarReturn}
                          onSolarReturnChange={(next) => {
                            setSolarReturn(next);
                            setAskEngine(next ? 'solar_return' : 'natal');
                          }}
                          llmOnline={health ? health.llm.ok : null}
                          onOpenAuth={openAuthModal}
                          onOpenAccount={openAccountModal}
                          onUsageUpdated={() => void refreshAccount()}
                        />
                      ) : (
                        <CompositePanel
                          natalRequest={activeRequest}
                          composite={composite}
                          partnerB={partnerB}
                          onPartnerBChange={setPartnerB}
                          onCompositeChange={(next) => {
                            setComposite(next);
                            setAskEngine(next ? 'composite' : 'natal');
                          }}
                          llmOnline={health ? health.llm.ok : null}
                          onOpenAuth={openAuthModal}
                          onOpenAccount={openAccountModal}
                          onUsageUpdated={() => void refreshAccount()}
                        />
                      )}
                    </div>
                  )}
                </>
              ) : (
                <section className="card wheel-stage empty-stage">
                  <div className="empty-orb" aria-hidden="true">
                    ✦
                  </div>
                  <h2>{liveSkyError ? 'Unable to Load Live Sky' : 'Calculating Live Sky…'}</h2>
                  <p className="muted empty-copy">
                    {liveSkyError
                      ? liveSkyError
                      : 'Querying the local DE441 Swiss Ephemeris engine for the current planetary positions.'}
                  </p>
                </section>
              )}
            </div>

            {/* Column 3: Right Bento Stack (Elevated AI Reading -> Balance & Elements -> Top Aspects) */}
            <aside className="bento-right" aria-label="AI reading and chart synthesis">
              <InterpretationPanel
                chartRequest={activeRequest}
                chart={chart}
                llmOnline={health ? health.llm.ok : null}
                controller={interpController}
                variant="bento"
                onOpenFullReader={() => setActiveSection('ai')}
                onAskFocusFromBento={handleAskFocusFromBento}
                account={account}
                onOpenAuth={openAuthModal}
                onOpenAccount={openAccountModal}
              />

              {chart && (
                <>
                  <BalanceSummaryCard
                    chart={chart}
                    onOpenPatterns={() => setActiveSection('patterns')}
                  />
                  <TopAspectsCard
                    chart={chart}
                    onOpenAspects={() => setActiveSection('aspects')}
                  />
                </>
              )}
            </aside>
          </>
        ) : activeSection === 'ai' ? (
          <>
            {/* Column 2: Center Visual Reading Canvas */}
            <div className="ai-center-canvas">
              <InterpretationPanel
                chartRequest={activeRequest}
                chart={chart}
                llmOnline={health ? health.llm.ok : null}
                controller={interpController}
                variant="full"
                splitPaneMode
                activeSectionId={aiActiveSectionId}
                onActiveSectionChange={setAiActiveSectionId}
                readingLayout={aiReadingLayout}
                onReadingLayoutChange={setAiReadingLayout}
                onHoverHighlight={setWheelHighlight}
                onScopeQuestion={handleScopeQuestion}
                onOpenMobileAsk={() => setMobileAskOpen(true)}
                askController={askController}
                askEngine={effectiveAskEngine}
                availableEngines={availableEngines}
                onSelectAskEngine={setAskEngine}
                suggestionChips={suggestionChips}
                pendingFocusNonce={pendingFocusNonce}
                onExportMarkdown={handleExportMarkdown}
                account={account}
                onOpenAuth={openAuthModal}
                onOpenAccount={openAccountModal}
              />
            </div>

            {/* Column 3: Right Docked Q&A Split Pane (Desktop >= 1280px) */}
            <aside
              className={`ai-right-qa no-print ${qaPaneCollapsed ? 'ai-right-qa-collapsed' : ''}`}
              aria-label="Docked chart Q&A panel"
            >
              <button
                type="button"
                className="qa-collapse-btn"
                aria-expanded={!qaPaneCollapsed}
                aria-label={qaPaneCollapsed ? 'Expand Q&A panel' : 'Collapse Q&A panel'}
                title={qaPaneCollapsed ? 'Expand Q&A' : 'Collapse Q&A'}
                onClick={() => setQaPaneCollapsed((v) => !v)}
              >
                {qaPaneCollapsed ? '◀ ✦' : 'Collapse Q&A ▶'}
              </button>
              {!qaPaneCollapsed && (
                <ChartAskPanel
                  docked
                  controller={askController}
                  engine={effectiveAskEngine}
                  availableEngines={availableEngines}
                  onSelectEngine={setAskEngine}
                  suggestionChips={suggestionChips}
                  llmOnline={health ? health.llm.ok : null}
                  disabled={!chart}
                  focusMode={false}
                  composerInputRef={dockedAskInputRef}
                  onHoverRef={setWheelHighlight}
                  onClickRef={handleScopeQuestion}
                  unknownTime={Boolean(chart?.time.unknown_time || !chart?.angles)}
                  onOpenAuth={openAuthModal}
                  onOpenAccount={openAccountModal}
                />
              )}
            </aside>

            {/* Mobile / Tablet Floating Ask Button & Slide-Over Drawer (< 1280px) */}
            <button
              type="button"
              className="mobile-ask-fab no-print"
              onClick={() => setMobileAskOpen(true)}
              aria-expanded={mobileAskOpen}
            >
              ✦ Ask Chart
            </button>

            {mobileAskOpen && (
              <div
                className="mobile-ask-backdrop no-print"
                onClick={() => setMobileAskOpen(false)}
              >
                <div
                  className="mobile-ask-drawer"
                  role="dialog"
                  aria-modal="true"
                  aria-label="Ask about this chart"
                  onClick={(e) => e.stopPropagation()}
                >
                  <div className="mobile-ask-drawer-head">
                    <strong>✦ Ask About This Chart</strong>
                    <button
                      type="button"
                      className="btn-chip"
                      aria-label="Close Q&A drawer"
                      onClick={() => setMobileAskOpen(false)}
                    >
                      Close ×
                    </button>
                  </div>
                  <ChartAskPanel
                    docked
                    controller={askController}
                    engine={effectiveAskEngine}
                    availableEngines={availableEngines}
                    onSelectEngine={setAskEngine}
                    suggestionChips={suggestionChips}
                    llmOnline={health ? health.llm.ok : null}
                    disabled={!chart}
                    focusMode={false}
                    composerInputRef={mobileAskInputRef}
                    onHoverRef={setWheelHighlight}
                    onClickRef={handleScopeQuestion}
                    unknownTime={Boolean(chart?.time.unknown_time || !chart?.angles)}
                    onOpenAuth={openAuthModal}
                    onOpenAccount={openAccountModal}
                  />
                </div>
              </div>
            )}
          </>
        ) : (
          /* Focused Full-Width Section View (Placements · Patterns · Aspects) */
          <div className="bento-focused-stage">
            {chart && activeSection === 'placements' && (
              <ChartTables chart={chart} view="placements" />
            )}
            {chart && activeSection === 'patterns' && (
              <ChartTables chart={chart} view="patterns" />
            )}
            {chart && activeSection === 'aspects' && (
              <ChartTables chart={chart} view="aspects" />
            )}
          </div>
        )}
      </main>

      {activeSection === 'chart' && (
        <>
          {chart && (
            <BigThreeCard
              chart={chart}
              highlightRole={seoRoute?.highlightRole}
              onOpenAiReading={() => {
                setActiveSection('ai');
                window.scrollTo({ top: 0, behavior: 'smooth' });
              }}
              onDownloadBigThreeCard={(format: BigThreeShareFormat) => {
                void downloadBigThreeShareCard(chart, format).then((ok) => {
                  const label = format === 'story' ? 'Story Card (9:16)' : 'Square Card (1:1)';
                  setExportStatus(
                    ok
                      ? `Downloaded Big Three ${label} PNG.`
                      : `Big Three ${label} export failed.`,
                  );
                });
              }}
            />
          )}
          <HomeShowcaseSection
            seoRoute={seoRoute}
            onSelectEngine={(engine) => {
              handleEngineSwitch(engine);
              setActiveSection('chart');
              window.scrollTo({ top: 0, behavior: 'smooth' });
            }}
            onNavigate={navigateSeoRoute}
          />
        </>
      )}
        </>
      )}

      <footer className="site-footer">
        <div className="footer-links no-print" aria-label="Calculator landing pages">
          {SEO_ROUTES.map((r) => (
            <a
              key={r.path}
              href={r.path}
              onClick={(e) => {
                e.preventDefault();
                navigateSeoRoute(r.path);
              }}
            >
              {r.shortLabel}
            </a>
          ))}
          <a
            href="/pricing"
            onClick={(e) => {
              e.preventDefault();
              navigateSeoRoute('/pricing');
            }}
          >
            Pricing
          </a>
          {LEGAL_ROUTES.map((r) => (
            <a
              key={r.path}
              href={r.path}
              onClick={(e) => {
                e.preventDefault();
                navigateSeoRoute(r.path);
              }}
            >
              {r.shortLabel}
            </a>
          ))}
          <a href={`mailto:${LEGAL_SUPPORT_EMAIL}`}>Support: {LEGAL_SUPPORT_EMAIL}</a>
          <a href="https://github.com/tablizovinn/natalis-cloud" target="_blank" rel="noreferrer">
            Backend Source (AGPL-3.0)
          </a>
        </div>
        <p>
          Astronomical engine powered by Swiss Ephemeris (DE441) under{' '}
          <strong>AGPL-3.0-or-later</strong>. Geographic city data from{' '}
          <a href="https://www.geonames.org/" target="_blank" rel="noreferrer">
            GeoNames
          </a>{' '}
          under <strong>CC-BY 4.0</strong>. Guest charts stay in your browser; signed-in accounts
          sync saved charts securely to your private Cloud Vault.
        </p>
        <p className="muted">
          For educational, self-reflection, and entertainment purposes only &mdash; not medical,
          legal, psychological, or financial advice. 100% automated digital software; no live human
          readings.
        </p>
      </footer>

      <AuthModal
        open={authModalOpen}
        initialTab={authModalInitialTab}
        initialError={authModalInitialError}
        account={account}
        onClose={() => {
          setAuthModalOpen(false);
          setAuthModalInitialError(null);
        }}
        onAuthSuccess={refreshAccount}
        onSignedOut={() => setAccount(null)}
        onRefreshAccount={refreshAccount}
      />
    </div>
  );
}
