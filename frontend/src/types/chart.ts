// SPDX-License-Identifier: AGPL-3.0-or-later

export type ZodiacSign =
  | 'aries'
  | 'taurus'
  | 'gemini'
  | 'cancer'
  | 'leo'
  | 'virgo'
  | 'libra'
  | 'scorpio'
  | 'sagittarius'
  | 'capricorn'
  | 'aquarius'
  | 'pisces';

export type ZodiacMode = 'tropical' | 'sidereal_lahiri';
export type NatalHouseSystem = 'placidus' | 'whole_sign' | 'equal' | 'koch' | 'porphyry';
export type PolarHouseFallback = 'porphyry' | 'whole_sign';
export type NodeMode = 'true' | 'mean';
export type DstDisambiguation = 'earlier' | 'later';
export type MotionStatus = 'direct' | 'retrograde' | 'stationary';
export type AspectMotion = 'applying' | 'separating' | 'exact';
export type AspectNature = 'major_neutral' | 'harmonious' | 'challenging' | 'adjustment';
export type EssentialDignity = 'domicile' | 'exaltation' | 'detriment' | 'fall' | 'peregrine';

export type ChartPoint =
  | 'sun'
  | 'moon'
  | 'mercury'
  | 'venus'
  | 'mars'
  | 'jupiter'
  | 'saturn'
  | 'uranus'
  | 'neptune'
  | 'pluto'
  | 'north_node'
  | 'chiron'
  | 'part_of_fortune'
  | 'ascendant'
  | 'midheaven';

export type AspectType =
  | 'conjunction'
  | 'sextile'
  | 'square'
  | 'trine'
  | 'opposition'
  | 'semi_sextile'
  | 'semi_square'
  | 'quintile'
  | 'sesquiquadrate'
  | 'quincunx';

export interface ZodiacPosition {
  longitude: number;
  sign: ZodiacSign;
  degree: number;
  minute: number;
  second: number;
}

export interface LocationRecord {
  geoname_id: number;
  name: string;
  asciiname: string;
  country_code: string;
  admin1_code: string;
  latitude: number;
  longitude: number;
  timezone: string;
  population: number;
  region_name?: string;
  country_name?: string;
  source?: string;
}

export interface LocationSearchResponse {
  query: string;
  count: number;
  attribution: string;
  locations: LocationRecord[];
}

export interface NatalChartApiRequest {
  date: string;
  time?: string | null;
  unknown_time: boolean;
  timezone: string;
  disambiguation?: DstDisambiguation | null;
  latitude: number;
  longitude: number;
  zodiac_mode: ZodiacMode;
  house_system: NatalHouseSystem;
  polar_fallback: PolarHouseFallback;
  node_mode: NodeMode;
  include_minor_aspects: boolean;
}

export interface ResolvedTime {
  local_datetime: string;
  timezone: string;
  utc_timestamp: string;
  utc_offset_seconds: number;
  utc_offset_formatted: string;
  is_dst: boolean;
  tz_abbreviation: string;
  julian_day_ut: number;
  unknown_time: boolean;
  warnings: TimeWarning[];
}

export type TimeWarning =
  | {
      code: 'unknown_birth_time';
      defaulted_local_time: string;
      moon_uncertainty_degrees: string;
    }
  | {
      code: 'dst_fold_disambiguated';
      chosen: DstDisambiguation;
      applied_offset_seconds: number;
      alternative_offset_seconds: number;
    };

export type HouseWarning = {
  code: 'high_latitude_fallback';
  requested: NatalHouseSystem;
  effective: NatalHouseSystem;
  latitude: number;
};

export type ChartWarning =
  | ({ category: 'time' } & TimeWarning)
  | ({ category: 'house' } & HouseWarning);

export interface ChartMetadata {
  zodiac_mode: ZodiacMode;
  requested_house_system: NatalHouseSystem | null;
  effective_house_system: NatalHouseSystem | null;
  node_mode: NodeMode;
  include_minor_aspects: boolean;
  ayanamsa_degrees: number | null;
  latitude: number;
  longitude: number;
}

export interface ChartPlacement {
  point: ChartPoint;
  name: string;
  longitude: number;
  latitude: number;
  distance_au: number | null;
  speed_longitude: number;
  is_retrograde: boolean;
  motion: MotionStatus;
  zodiac: ZodiacPosition;
  formatted_position: string;
  house: number | null;
  primary_dignity: EssentialDignity | null;
  dignities: EssentialDignity[];
}

export interface AnglePoint {
  longitude: number;
  zodiac: ZodiacPosition;
  formatted_position: string;
}

export interface ChartAngles {
  ascendant: AnglePoint;
  midheaven: AnglePoint;
  descendant: AnglePoint;
  imum_coeli: AnglePoint;
  armc: number;
  vertex: AnglePoint;
}

export interface HouseCusps {
  requested_system: NatalHouseSystem;
  effective_system: NatalHouseSystem;
  zodiac_mode: ZodiacMode;
  cusps: number[];
  cusps_zodiac: ZodiacPosition[];
  ascendant: number;
  midheaven: number;
  descendant: number;
  imum_coeli: number;
  armc: number;
  vertex: number;
  warnings: HouseWarning[];
}

export interface PartOfFortune {
  longitude: number;
  zodiac: ZodiacPosition;
  is_day_chart: boolean;
}

export interface ChartRuler {
  ascendant_sign: ZodiacSign;
  traditional: ChartPoint;
  modern: ChartPoint;
}

export interface ChartAspect {
  body_a: ChartPoint;
  body_b: ChartPoint;
  aspect: AspectType;
  nature: AspectNature;
  exact_angle: number;
  separation: number;
  orb: number;
  max_orb: number;
  motion: AspectMotion;
}

export type AspectPattern =
  | {
      kind: 'stellium';
      members: ChartPoint[];
      sign: ZodiacSign | null;
      span_degrees: number;
    }
  | {
      kind: 'grand_trine';
      members: [ChartPoint, ChartPoint, ChartPoint];
      element: string | null;
      max_orb: number;
    }
  | {
      kind: 't_square';
      apex: ChartPoint;
      opposition_pair: [ChartPoint, ChartPoint];
      modality: string | null;
      max_orb: number;
    }
  | {
      kind: 'grand_cross';
      members: [ChartPoint, ChartPoint, ChartPoint, ChartPoint];
      modality: string | null;
      max_orb: number;
    }
  | {
      kind: 'yod';
      apex: ChartPoint;
      sextile_base: [ChartPoint, ChartPoint];
      max_orb: number;
    };

export interface ElementBalance {
  fire_planets: number;
  earth_planets: number;
  air_planets: number;
  water_planets: number;
  fire_weight: number;
  earth_weight: number;
  air_weight: number;
  water_weight: number;
}

export interface ModalityBalance {
  cardinal_planets: number;
  fixed_planets: number;
  mutable_planets: number;
  cardinal_weight: number;
  fixed_weight: number;
  mutable_weight: number;
}

export interface ChartSynthesis {
  elements: ElementBalance;
  modalities: ModalityBalance;
  retrograde_planets: ChartPoint[];
}

export interface NatalChart {
  meta: ChartMetadata;
  time: ResolvedTime;
  placements: ChartPlacement[];
  angles: ChartAngles | null;
  houses: HouseCusps | null;
  part_of_fortune: PartOfFortune | null;
  chart_ruler: ChartRuler | null;
  aspects: ChartAspect[];
  patterns: AspectPattern[];
  synthesis: ChartSynthesis;
  warnings: ChartWarning[];
}

export interface ComponentHealth {
  ok: boolean;
  detail: string;
}

export interface QueueSnapshot {
  max_concurrency: number;
  active: number;
  queued: number;
}

export interface HealthResponse {
  status: string;
  database: ComponentHealth;
  ephemeris: {
    ephe_dir: string;
    required_files: string[];
    source: string;
  };
  llm: ComponentHealth;
  llm_queue: QueueSnapshot;
}

export interface AmbiguousTimeDetails {
  local_datetime: string;
  timezone: string;
  earlier_offset_seconds: number;
  earlier_offset_formatted: string;
  earlier_utc: string;
  later_offset_seconds: number;
  later_offset_formatted: string;
  later_utc: string;
}

export interface NonExistentTimeDetails {
  local_datetime: string;
  timezone: string;
  before_offset_seconds: number;
  before_offset_formatted: string;
  after_offset_seconds: number;
  after_offset_formatted: string;
  next_valid_local: string;
}

export interface ApiErrorBody {
  code: string;
  message: string;
  details?: AmbiguousTimeDetails | NonExistentTimeDetails | Record<string, unknown> | null;
}

export interface SectionDescriptor {
  index: number;
  id: string;
  title: string;
}

export interface SseQueuePayload {
  status: 'queued' | 'started';
  position: number;
  ahead?: number;
  max_concurrency: number;
}

export interface SseTokenPayload {
  section: string;
  text: string;
}

export interface SseSectionDonePayload {
  index: number;
  id: string;
  chunks_emitted: number;
}

export interface SseDonePayload {
  sections_completed: number;
  total_chunks_emitted: number;
  cached?: boolean;
}

export interface SseErrorPayload {
  code: string;
  message: string;
}

export interface TransitChartApiRequest {
  natal: NatalChartApiRequest;
  transit_date: string;
  transit_time: string;
  transit_timezone: string;
  transit_disambiguation?: DstDisambiguation | null;
}

export interface TransitPlacement {
  point: ChartPoint;
  name: string;
  longitude: number;
  latitude: number;
  speed_longitude: number;
  is_retrograde: boolean;
  motion: MotionStatus;
  zodiac: ZodiacPosition;
  formatted_position: string;
  natal_house: number | null;
}

export interface TransitAspect {
  transit_body: ChartPoint;
  natal_point: ChartPoint;
  aspect: AspectType;
  nature: AspectNature;
  exact_angle: number;
  separation: number;
  orb: number;
  max_orb: number;
  motion: AspectMotion;
  is_peak_intensity: boolean;
}

export interface TransitChart {
  natal: NatalChart;
  transit_time: ResolvedTime;
  transit_placements: TransitPlacement[];
  aspects: TransitAspect[];
  peak_aspect_count: number;
  warnings: ChartWarning[];
}

export interface SynastryApiRequest {
  label_a: string;
  label_b: string;
  person_a: NatalChartApiRequest;
  person_b: NatalChartApiRequest;
}

export interface HouseOverlay {
  point: ChartPoint;
  name: string;
  formatted_position: string;
  house: number;
}

export interface SynastryAspect {
  point_a: ChartPoint;
  point_b: ChartPoint;
  aspect: AspectType;
  nature: AspectNature;
  exact_angle: number;
  separation: number;
  orb: number;
  max_orb: number;
  is_tight: boolean;
}

export interface DoubleWhammy {
  body_x: ChartPoint;
  body_y: ChartPoint;
  a_x_to_b_y_aspect: AspectType;
  a_x_to_b_y_orb: number;
  a_y_to_b_x_aspect: AspectType;
  a_y_to_b_x_orb: number;
}

export interface SynastrySummary {
  total_aspects: number;
  tight_contacts: number;
  conjunction_count: number;
  harmonious_count: number;
  challenging_count: number;
  adjustment_count: number;
  double_whammy_count: number;
}

export interface SynastryChart {
  label_a: string;
  label_b: string;
  chart_a: NatalChart;
  chart_b: NatalChart;
  b_in_a_houses: HouseOverlay[] | null;
  a_in_b_houses: HouseOverlay[] | null;
  aspects: SynastryAspect[];
  double_whammies: DoubleWhammy[];
  summary: SynastrySummary;
  warnings: ChartWarning[];
}

export interface ProgressionApiRequest {
  natal: NatalChartApiRequest;
  target_date: string;
  target_time: string;
  target_timezone: string;
  target_disambiguation?: DstDisambiguation | null;
}

export type ProgressedLunarPhase =
  | 'new'
  | 'crescent'
  | 'first_quarter'
  | 'gibbous'
  | 'full'
  | 'disseminating'
  | 'last_quarter'
  | 'balsamic';

export interface ProgressedLunarPhaseInfo {
  phase: ProgressedLunarPhase;
  label: string;
  elongation_degrees: number;
}

export interface ProgressedPlacement {
  point: ChartPoint;
  name: string;
  longitude: number;
  latitude: number;
  speed_longitude: number;
  is_retrograde: boolean;
  motion: MotionStatus;
  zodiac: ZodiacPosition;
  formatted_position: string;
  natal_house: number | null;
  progressed_house: number | null;
  sign_changed: boolean;
  motion_changed: boolean;
}

export interface ProgressedAspect {
  progressed_point: ChartPoint;
  natal_point: ChartPoint;
  aspect: AspectType;
  nature: AspectNature;
  exact_angle: number;
  separation: number;
  orb: number;
  max_orb: number;
  motion: AspectMotion;
  is_exact_peak: boolean;
}

export interface ProgressedToProgressedAspect {
  body_a: ChartPoint;
  body_b: ChartPoint;
  aspect: AspectType;
  nature: AspectNature;
  exact_angle: number;
  separation: number;
  orb: number;
  max_orb: number;
  motion: AspectMotion;
  is_exact_peak: boolean;
}

export interface ProgressedChart {
  natal: NatalChart;
  target_time: ResolvedTime;
  age_years: number;
  progressed_julian_day_ut: number;
  progressed_armc: number | null;
  progressed_angles: ChartAngles | null;
  progressed_houses: HouseCusps | null;
  lunar_phase: ProgressedLunarPhaseInfo;
  placements: ProgressedPlacement[];
  aspects_to_natal: ProgressedAspect[];
  progressed_aspects: ProgressedToProgressedAspect[];
  exact_peak_count: number;
  sign_change_count: number;
  motion_change_count: number;
  warnings: ChartWarning[];
}

export interface SolarReturnApiRequest {
  natal: NatalChartApiRequest;
  return_year: number;
  return_latitude?: number | null;
  return_longitude?: number | null;
  return_timezone?: string | null;
}

export interface SolarReturnNatalOverlay {
  point: ChartPoint;
  name: string;
  formatted_position: string;
  natal_house: number;
}

export interface SolarReturnAspect {
  sr_point: ChartPoint;
  natal_point: ChartPoint;
  aspect: AspectType;
  nature: AspectNature;
  exact_angle: number;
  separation: number;
  orb: number;
  max_orb: number;
  is_tight: boolean;
}

export interface SolarReturnChart {
  return_year: number;
  is_relocated: boolean;
  sun_convergence_arcsec: number;
  convergence_iterations: number;
  natal: NatalChart;
  solar_return: NatalChart;
  sr_asc_in_natal_house: number | null;
  sr_mc_in_natal_house: number | null;
  sr_in_natal_houses: SolarReturnNatalOverlay[] | null;
  aspects_to_natal: SolarReturnAspect[];
  tight_aspect_count: number;
  warnings: ChartWarning[];
}

export interface CompositeChart {
  label_a: string;
  label_b: string;
  reference_latitude: number;
  reference_longitude: number;
  inner_planet_hemisphere_adjusted: boolean;
  chart: NatalChart;
  warnings: ChartWarning[];
}

export type AskEngine =
  | 'natal'
  | 'transits'
  | 'synastry'
  | 'progressions'
  | 'solar_return'
  | 'composite';

export type ReadingStyle = 'digest' | 'deep';
export type ReadingTone = 'plain' | 'traditional';
export type FocusSource = 'stat' | 'wheel' | 'section' | 'selection';

export interface WheelHighlight {
  points: ChartPoint[];
  aspectPair?: [ChartPoint, ChartPoint];
}

export interface SingleSectionApiRequest {
  natal: NatalChartApiRequest;
  style: ReadingStyle;
  tone: ReadingTone;
  section_index: number;
}

export interface AskFocusContext {
  source?: FocusSource;
  label: string;
  payload_key?: string;
  summary: string;
  excerpt?: string;
}

export interface AskTurn {
  role: 'user' | 'assistant';
  content: string;
}

export interface ChartAskRequest {
  engine: AskEngine;
  chart_data: Record<string, unknown>;
  focus_context?: AskFocusContext | null;
  history: AskTurn[];
  question: string;
}

export interface SseAskDonePayload {
  total_chunks_emitted: number;
}

export interface QaMessage {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  engine: AskEngine;
  focusLabel?: string;
  isStreaming?: boolean;
  aborted?: boolean;
}

export interface AskSuggestionChip {
  id: string;
  label: string;
  question: string;
}

export interface PublicUser {
  id: string;
  email: string;
  display_name: string;
  tier: string;
  report_credits: number;
  ask_credits: number;
  email_verified: boolean;
}

export interface UsageSnapshot {
  period_ym: string;
  free_previews_used: number;
  pro_reports_used: number;
  ask_messages_used: number;
}

export interface TierLimits {
  monthly_previews: number;
  monthly_reports: number;
  monthly_asks: number;
  max_vault_charts: number | null;
}

export interface AuthResponse {
  user: PublicUser;
  token: string;
  usage: UsageSnapshot;
  limits: TierLimits;
}

export interface SubscriptionSummary {
  plan: string;
  status: string;
  current_period_end: string | null;
  customer_portal_url: string;
}

export interface BillingPlanInfo {
  id: string;
  name: string;
  price_label: string;
  badge: string;
  description: string;
  available: boolean;
}

export interface BillingPlansResponse {
  configured: boolean;
  plans: BillingPlanInfo[];
  has_billing_portal: boolean;
  customer_portal_url: string | null;
  subscription: SubscriptionSummary | null;
}

export interface MeResponse {
  user: PublicUser;
  usage: UsageSnapshot;
  limits: TierLimits;
  vault_count: number;
  subscription?: SubscriptionSummary | null;
  is_admin?: boolean;
}

export interface TransitAlertPref {
  enabled: boolean;
  saved_chart_id: string | null;
  timezone: string;
  last_sent_at: string | null;
}

export interface WeeklyPeakTransitHit {
  date: string;
  transit_body: string;
  aspect: string;
  natal_point: string;
  orb: number;
  motion: string;
  nature: string;
}

export interface TransitAlertsResponse {
  pref: TransitAlertPref;
  email_configured: boolean;
  chart_label: string | null;
  peak_transits: WeeklyPeakTransitHit[];
}

export interface SendTestDigestResponse {
  ok: boolean;
  sent: boolean;
  preview_only: boolean;
  subject: string;
  hit_count: number;
  hits: WeeklyPeakTransitHit[];
}

export interface SavedChartRecord {
  id: string;
  label: string;
  birth_input: Record<string, unknown>;
  created_at: string;
  updated_at: string;
}

export interface VaultListResponse {
  charts: SavedChartRecord[];
  count: number;
  max_charts: number | null;
}

export interface SaasErrorBanner {
  status?: number;
  code: string;
  message: string;
}

export interface AuthConfigResponse {
  turnstile_enabled: boolean;
  turnstile_site_key: string | null;
  google_oauth_enabled: boolean;
  email_verification_required: boolean;
  allow_password_signup: boolean;
}

export type AdminUserAction =
  | 'grant_comp_pro'
  | 'revoke_pro'
  | 'add_chart_pass'
  | 'reset_credits'
  | 'reset_monthly_usage'
  | 'mark_verified';

export interface AdminOverviewResponse {
  environment: 'production' | 'staging';
  period_ym: string;
  users: {
    total: number;
    verified: number;
    unverified: number;
    pro_tier: number;
    free_tier: number;
    new_today: number;
    new_7d: number;
    new_30d: number;
  };
  billing: {
    active_monthly: number;
    active_yearly: number;
    comp_pro: number;
    cancelled_active: number;
    past_due: number;
    expired: number;
    chart_passes_total: number;
    estimated_mrr_usd: number;
  };
  ai: {
    free_previews_month: number;
    pro_reports_month: number;
    ask_messages_month: number;
    cached_readings_total: number;
    estimated_ai_cost_usd: number;
    estimated_net_margin_usd: number;
  };
  platform: {
    saved_charts_total: number;
    transit_alerts_enabled: number;
  };
  funnel_30d: Record<string, number>;
  daily_series_14d: Array<{
    day: string;
    charts: number;
    ai_calls: number;
    signups: number;
    checkouts: number;
  }>;
  config: {
    billing_configured: boolean;
    billing_environment: string;
    turnstile_enabled: boolean;
    google_oauth_enabled: boolean;
    email_verification_required: boolean;
    alerts_email_configured: boolean;
    robots_noindex: boolean;
  };
}

export interface AdminUserRow {
  id: string;
  email: string;
  display_name: string;
  tier: string;
  email_verified: boolean;
  report_credits: number;
  ask_credits: number;
  free_previews_used: number;
  pro_reports_used: number;
  ask_messages_used: number;
  vault_count: number;
  sub_provider: string | null;
  sub_plan: string | null;
  sub_status: string | null;
  sub_period_end: string | null;
  created_at: string;
}

export interface AdminUsersResponse {
  period_ym: string;
  users: AdminUserRow[];
}

export interface AdminBillingEventRow {
  event_key: string;
  provider: string;
  event_name: string;
  user_email: string | null;
  processed_at: string;
}

export interface AdminSubscriptionRow {
  id: string;
  user_email: string;
  provider: string;
  external_subscription_id: string;
  plan: string;
  status: string;
  current_period_end: string | null;
  updated_at: string;
}

export interface AdminBillingEventsResponse {
  events: AdminBillingEventRow[];
  subscriptions: AdminSubscriptionRow[];
}

export type HealthLevel = 'healthy' | 'warning' | 'failure';

export interface TelemetryErrorEntry {
  timestamp_utc: string;
  service: string;
  code: string;
  summary: string;
}

export interface OpenRouterKeyProbe {
  reachable: boolean;
  http_status: number | null;
  latency_ms: number;
  label: string | null;
  usage_total_usd: number | null;
  usage_daily_usd: number | null;
  usage_weekly_usd: number | null;
  usage_monthly_usd: number | null;
  limit_usd: number | null;
  limit_remaining_usd: number | null;
  is_free_tier: boolean | null;
  disabled: boolean | null;
  error: string | null;
}

export interface LlmTelemetrySnapshot {
  requests_ok: number;
  upstream_429: number;
  upstream_5xx: number;
  fallback_retries: number;
  network_errors: number;
  last_error: string | null;
}

export interface AdminHealthResponse {
  overall_status: HealthLevel;
  environment: 'production' | 'staging';
  checked_at_utc: string;
  warnings: string[];
  failures: string[];
  database: {
    status: HealthLevel;
    ping_ms: number;
    locations_count: number | null;
    db_size_mb: number | null;
    wal_size_mb: number | null;
    wal_files: number | null;
    estimated_disk_mb: number | null;
    volume_budget_mb: number;
    pool_size: number;
    pool_idle: number;
    error: string | null;
  };
  openrouter: {
    status: HealthLevel;
    provider_mode: string;
    api_key_configured: boolean;
    free_model: string;
    pro_model: string;
    fallback_model: string | null;
    queue: {
      max_concurrency: number;
      active: number;
      queued: number;
    };
    probe: OpenRouterKeyProbe | null;
    telemetry: LlmTelemetrySnapshot;
    note: string;
  };
  api: {
    status: HealthLevel;
    uptime_seconds: number;
    total_requests: number;
    status_2xx_3xx: number;
    status_4xx: number;
    status_5xx: number;
    error_rate_5xx_pct: number;
    avg_latency_ms: number;
  };
  billing: {
    status: HealthLevel;
    provider: string;
    configured: boolean;
    environment: string;
    past_due_subscriptions: number;
    last_webhook_at: string | null;
    last_webhook_event: string | null;
  };
  integrations: {
    status: HealthLevel;
    ephemeris_ready: boolean;
    ephemeris_summary: string;
    resend_configured: boolean;
    email_sent_since_boot: number;
    email_failed_since_boot: number;
    transit_alerts_enabled: number;
    last_transit_alert_sent_at: string | null;
    google_oauth_enabled: boolean;
    turnstile_enabled: boolean;
    photon_calls_since_boot: number;
    photon_errors_since_boot: number;
  };
  recent_errors: TelemetryErrorEntry[];
}
