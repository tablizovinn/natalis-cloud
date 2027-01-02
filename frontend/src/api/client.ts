// SPDX-License-Identifier: AGPL-3.0-or-later

import type {
  AdminBillingEventsResponse,
  AdminHealthResponse,
  AdminOverviewResponse,
  AdminUserAction,
  AdminUsersResponse,
  ApiErrorBody,
  AuthConfigResponse,
  AuthResponse,
  BillingPlansResponse,
  ChartAskRequest,
  CompositeChart,
  HealthResponse,
  LocationSearchResponse,
  MeResponse,
  NatalChart,
  NatalChartApiRequest,
  ProgressedChart,
  ProgressionApiRequest,
  ReadingStyle,
  ReadingTone,
  SavedChartRecord,
  SectionDescriptor,
  SendTestDigestResponse,
  SingleSectionApiRequest,
  SolarReturnApiRequest,
  SolarReturnChart,
  SseAskDonePayload,
  SseDonePayload,
  SseErrorPayload,
  SseQueuePayload,
  SseSectionDonePayload,
  SseTokenPayload,
  SynastryApiRequest,
  SynastryChart,
  TransitAlertsResponse,
  TransitChart,
  TransitChartApiRequest,
  VaultListResponse,
} from '../types/chart';

const API_BASE = (import.meta.env.VITE_API_BASE_URL as string | undefined) ?? '';

export class NatalisApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: ApiErrorBody['details'];

  constructor(status: number, body: ApiErrorBody) {
    super(body.message);
    this.name = 'NatalisApiError';
    this.status = status;
    this.code = body.code;
    this.details = body.details;
  }
}

async function parseErrorResponse(resp: Response): Promise<NatalisApiError> {
  const retryHeader = resp.headers.get('retry-after');
  const retrySeconds = retryHeader ? Number.parseInt(retryHeader, 10) : Number.NaN;
  const fallbackDetails =
    resp.status === 429 && Number.isFinite(retrySeconds) && retrySeconds > 0
      ? { retry_after_seconds: retrySeconds }
      : null;

  try {
    const json = (await resp.json()) as Partial<ApiErrorBody>;
    const mergedDetails =
      json.details ?? fallbackDetails;
    return new NatalisApiError(resp.status, {
      code: json.code ?? `http_${resp.status}`,
      message: json.message ?? `Request failed with HTTP ${resp.status}`,
      details: mergedDetails,
    });
  } catch {
    return new NatalisApiError(resp.status, {
      code: `http_${resp.status}`,
      message: `Request failed with HTTP ${resp.status}`,
      details: fallbackDetails,
    });
  }
}

export async function fetchHealth(signal?: AbortSignal): Promise<HealthResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/health`, { credentials: 'include', signal });
  if (!resp.ok && resp.status !== 503) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as HealthResponse;
}

export async function searchLocations(
  query: string,
  limit = 10,
  signal?: AbortSignal,
): Promise<LocationSearchResponse> {
  const params = new URLSearchParams({ q: query, limit: String(limit) });
  const resp = await fetch(`${API_BASE}/api/v1/locations/search?${params.toString()}`, {
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as LocationSearchResponse;
}

export async function computeNatalChart(
  request: NatalChartApiRequest,
  signal?: AbortSignal,
): Promise<NatalChart> {
  const resp = await fetch(`${API_BASE}/api/v1/charts/natal`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as NatalChart;
}

export async function computeTransitChart(
  request: TransitChartApiRequest,
  signal?: AbortSignal,
): Promise<TransitChart> {
  const resp = await fetch(`${API_BASE}/api/v1/charts/transits`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as TransitChart;
}

export async function computeSynastry(
  request: SynastryApiRequest,
  signal?: AbortSignal,
): Promise<SynastryChart> {
  const resp = await fetch(`${API_BASE}/api/v1/charts/synastry`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as SynastryChart;
}

export async function computeSecondaryProgressions(
  request: ProgressionApiRequest,
  signal?: AbortSignal,
): Promise<ProgressedChart> {
  const resp = await fetch(`${API_BASE}/api/v1/charts/progressions`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as ProgressedChart;
}

export async function computeSolarReturn(
  request: SolarReturnApiRequest,
  signal?: AbortSignal,
): Promise<SolarReturnChart> {
  const resp = await fetch(`${API_BASE}/api/v1/charts/solar-return`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as SolarReturnChart;
}

export async function computeCompositeChart(
  request: SynastryApiRequest,
  signal?: AbortSignal,
): Promise<CompositeChart> {
  const resp = await fetch(`${API_BASE}/api/v1/charts/composite`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(request),
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as CompositeChart;
}

export async function fetchAuthConfig(signal?: AbortSignal): Promise<AuthConfigResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/config`, {
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as AuthConfigResponse;
}

export async function verifyEmailCode(
  code: string,
): Promise<{ ok: boolean; email_verified: boolean }> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/verify-email`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ code }),
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as { ok: boolean; email_verified: boolean };
}

export async function resendVerificationCode(): Promise<{
  ok: boolean;
  sent: boolean;
  already_verified?: boolean;
}> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/resend-verification`, {
    method: 'POST',
    credentials: 'include',
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as { ok: boolean; sent: boolean; already_verified?: boolean };
}

export async function registerAccount(payload: {
  email: string;
  password: string;
  display_name?: string;
  turnstile_token?: string;
  accept_terms: boolean;
}): Promise<AuthResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/register`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as AuthResponse;
}

export async function loginAccount(payload: {
  email: string;
  password: string;
}): Promise<AuthResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/login`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as AuthResponse;
}

export async function logoutAccount(): Promise<void> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/logout`, {
    method: 'POST',
    credentials: 'include',
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
}

export async function deleteAccount(): Promise<void> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/me`, {
    method: 'DELETE',
    credentials: 'include',
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
}

export async function fetchMe(signal?: AbortSignal): Promise<MeResponse | null> {
  const resp = await fetch(`${API_BASE}/api/v1/auth/me`, {
    credentials: 'include',
    signal,
  });
  if (resp.status === 401) {
    return null;
  }
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as MeResponse;
}

export async function listVaultCharts(signal?: AbortSignal): Promise<VaultListResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/vault/charts`, {
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as VaultListResponse;
}

export async function createVaultChart(
  label: string,
  birthInput: Record<string, unknown>,
): Promise<SavedChartRecord> {
  const resp = await fetch(`${API_BASE}/api/v1/vault/charts`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ label, birth_input: birthInput }),
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as SavedChartRecord;
}

export async function deleteVaultChart(id: string): Promise<void> {
  const resp = await fetch(`${API_BASE}/api/v1/vault/charts/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    credentials: 'include',
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
}

export async function fetchBillingPlans(signal?: AbortSignal): Promise<BillingPlansResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/billing/plans`, {
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as BillingPlansResponse;
}

export async function createBillingCheckout(
  plan: 'pro_monthly' | 'pro_yearly' | 'chart_pass',
): Promise<{ checkout_url: string }> {
  const resp = await fetch(`${API_BASE}/api/v1/billing/checkout`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ plan }),
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as { checkout_url: string };
}

export async function createBillingPortal(): Promise<{ customer_portal_url: string }> {
  const resp = await fetch(`${API_BASE}/api/v1/billing/portal`, {
    method: 'POST',
    credentials: 'include',
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as { customer_portal_url: string };
}

export async function fetchTransitAlerts(signal?: AbortSignal): Promise<TransitAlertsResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/alerts/transits`, {
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as TransitAlertsResponse;
}

export async function updateTransitAlerts(payload: {
  enabled: boolean;
  saved_chart_id: string | null;
  timezone: string;
}): Promise<TransitAlertsResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/alerts/transits`, {
    method: 'PUT',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as TransitAlertsResponse;
}

export async function sendTestTransitDigest(): Promise<SendTestDigestResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/alerts/transits/send-test`, {
    method: 'POST',
    credentials: 'include',
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as SendTestDigestResponse;
}

export interface InterpretCallbacks {
  onMeta?: (sections: SectionDescriptor[]) => void;
  onQueue?: (queue: SseQueuePayload) => void;
  onSectionStart?: (section: SectionDescriptor) => void;
  onToken?: (token: SseTokenPayload) => void;
  onSectionDone?: (done: SseSectionDonePayload) => void;
  onDone?: (summary: SseDonePayload) => void;
  onStreamError?: (err: SseErrorPayload) => void;
}

/**
 * Stream the 4-section (or single `section_index`) unfiltered cloud AI natal interpretation via SSE.
 */
export async function streamInterpretation(
  request: NatalChartApiRequest,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
  options?: { style?: ReadingStyle; tone?: ReadingTone; section_index?: number },
): Promise<void> {
  const payload = options ? { ...request, ...options } : request;
  return streamSsePost('/api/v1/charts/natal/interpret', payload, callbacks, signal);
}

/**
 * Stream a single regenerated natal reading section via SSE.
 */
export async function streamSingleSection(
  request: SingleSectionApiRequest,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  return streamSsePost('/api/ai/section', request, callbacks, signal);
}

/**
 * Stream the 3-section unfiltered cloud AI transit interpretation via SSE (Phase 6 — Module 1).
 */
export async function streamTransitInterpretation(
  request: TransitChartApiRequest,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  return streamSsePost('/api/v1/charts/transits/interpret', request, callbacks, signal);
}

/**
 * Stream the 4-section unfiltered cloud AI synastry interpretation via SSE (Phase 6 — Module 2).
 */
export async function streamSynastryInterpretation(
  request: SynastryApiRequest,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  return streamSsePost('/api/v1/charts/synastry/interpret', request, callbacks, signal);
}

/**
 * Stream the 3-section unfiltered cloud AI Secondary Progressions interpretation via SSE (Phase 6 — Module 3).
 */
export async function streamProgressionInterpretation(
  request: ProgressionApiRequest,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  return streamSsePost('/api/v1/charts/progressions/interpret', request, callbacks, signal);
}

/**
 * Stream the 3-section unfiltered cloud AI Solar Return interpretation via SSE (Phase 6 — Module 4).
 */
export async function streamSolarReturnInterpretation(
  request: SolarReturnApiRequest,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  return streamSsePost('/api/v1/charts/solar-return/interpret', request, callbacks, signal);
}

/**
 * Stream the 3-section unfiltered cloud AI Composite Chart interpretation via SSE (Phase 6 — Module 5).
 */
export async function streamCompositeInterpretation(
  request: SynastryApiRequest,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  return streamSsePost('/api/v1/charts/composite/interpret', request, callbacks, signal);
}

export interface AskCallbacks {
  onQueue?: (queue: SseQueuePayload) => void;
  onToken?: (token: SseTokenPayload) => void;
  onDone?: (summary: SseAskDonePayload) => void;
  onStreamError?: (err: SseErrorPayload) => void;
}

/**
 * Stream a grounded, KV-cached Q&A answer from `POST /api/ai/ask` (zero-fallback HTTP 503).
 */
export async function streamChartAsk(
  request: ChartAskRequest,
  callbacks: AskCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  return streamSsePost(
    '/api/ai/ask',
    request,
    {
      onQueue: callbacks.onQueue,
      onToken: callbacks.onToken,
      onDone: (done) => callbacks.onDone?.(done as unknown as SseAskDonePayload),
      onStreamError: callbacks.onStreamError,
    },
    signal,
  );
}

async function streamSsePost(
  path: string,
  payload: unknown,
  callbacks: InterpretCallbacks,
  signal?: AbortSignal,
): Promise<void> {
  const resp = await fetch(`${API_BASE}${path}`, {
    method: 'POST',
    credentials: 'include',
    headers: {
      'Content-Type': 'application/json',
      Accept: 'text/event-stream',
    },
    body: JSON.stringify(payload),
    signal,
  });

  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  if (!resp.body) {
    throw new NatalisApiError(502, {
      code: 'empty_stream',
      message: 'Backend returned an empty response stream.',
      details: null,
    });
  }

  const reader = resp.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';

  const dispatchBlock = (block: string) => {
    let eventName = '';
    const dataLines: string[] = [];

    for (const rawLine of block.split(/\r?\n/)) {
      if (rawLine.startsWith('event:')) {
        eventName = rawLine.slice(6).trim();
      } else if (rawLine.startsWith('data:')) {
        dataLines.push(rawLine.slice(5).trim());
      }
    }

    if (!eventName || dataLines.length === 0) {
      return;
    }

    const rawData = dataLines.join('\n');
    let parsed: unknown;
    try {
      parsed = JSON.parse(rawData);
    } catch {
      return;
    }

    switch (eventName) {
      case 'meta': {
        const meta = parsed as { sections?: SectionDescriptor[] };
        if (meta.sections) callbacks.onMeta?.(meta.sections);
        break;
      }
      case 'queue':
        callbacks.onQueue?.(parsed as SseQueuePayload);
        break;
      case 'section_start':
        callbacks.onSectionStart?.(parsed as SectionDescriptor);
        break;
      case 'token':
        callbacks.onToken?.(parsed as SseTokenPayload);
        break;
      case 'section_done':
        callbacks.onSectionDone?.(parsed as SseSectionDonePayload);
        break;
      case 'done':
        callbacks.onDone?.(parsed as SseDonePayload);
        break;
      case 'error':
        callbacks.onStreamError?.(parsed as SseErrorPayload);
        break;
      default:
        break;
    }
  };

  while (true) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });

    let sepIndex = buffer.indexOf('\n\n');
    while (sepIndex !== -1) {
      const block = buffer.slice(0, sepIndex);
      buffer = buffer.slice(sepIndex + 2);
      dispatchBlock(block);
      sepIndex = buffer.indexOf('\n\n');
    }
  }

  const remaining = buffer.trim();
  if (remaining.length > 0) {
    dispatchBlock(remaining);
  }
}

export function recordAnalyticsEvent(event: 'page:pricing'): void {
  void fetch(`${API_BASE}/api/v1/analytics/event`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ event }),
  }).catch(() => {
    // Non-fatal anonymous counter.
  });
}

export async function fetchAdminOverview(signal?: AbortSignal): Promise<AdminOverviewResponse> {
  const resp = await fetch(`${API_BASE}/api/v1/admin/overview`, {
    method: 'GET',
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as AdminOverviewResponse;
}

export async function fetchAdminUsers(
  q: string,
  limit = 50,
  signal?: AbortSignal,
): Promise<AdminUsersResponse> {
  const params = new URLSearchParams({ q, limit: String(limit) });
  const resp = await fetch(`${API_BASE}/api/v1/admin/users?${params.toString()}`, {
    method: 'GET',
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as AdminUsersResponse;
}

export async function runAdminUserAction(
  userId: string,
  action: AdminUserAction,
): Promise<{ ok: boolean; action: string; detail: string }> {
  const resp = await fetch(`${API_BASE}/api/v1/admin/users/${encodeURIComponent(userId)}/action`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ action }),
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as { ok: boolean; action: string; detail: string };
}

export async function fetchAdminBillingEvents(
  limit = 50,
  signal?: AbortSignal,
): Promise<AdminBillingEventsResponse> {
  const params = new URLSearchParams({ limit: String(limit) });
  const resp = await fetch(`${API_BASE}/api/v1/admin/billing-events?${params.toString()}`, {
    method: 'GET',
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as AdminBillingEventsResponse;
}

export async function fetchAdminHealth(
  fresh = false,
  signal?: AbortSignal,
): Promise<AdminHealthResponse> {
  const url = fresh
    ? `${API_BASE}/api/v1/admin/health?fresh=true`
    : `${API_BASE}/api/v1/admin/health`;
  const resp = await fetch(url, {
    method: 'GET',
    credentials: 'include',
    signal,
  });
  if (!resp.ok) {
    throw await parseErrorResponse(resp);
  }
  return (await resp.json()) as AdminHealthResponse;
}
