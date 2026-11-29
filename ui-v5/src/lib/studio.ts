import { type ApiError, api } from '@/api/client';

export type StudioApiResult<T> = { ok: true; data: T } | { ok: false; error: ApiError };

export const STUDIO_DEFAULT_ORIGIN = 'http://127.0.0.1:8787';

export function resolveStudioOrigin(): string {
  if (
    typeof window !== 'undefined' &&
    window.location?.origin &&
    /^https?:\/\//i.test(window.location.origin)
  ) {
    return window.location.origin.replace(/\/$/, '');
  }
  return STUDIO_DEFAULT_ORIGIN;
}

function buildQuery(
  path: string,
  params: Record<string, string | number | boolean | undefined | null>,
): string {
  const qs = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== null && value !== '') {
      qs.set(key, String(value));
    }
  }
  const encoded = qs.toString();
  if (!encoded) return path;
  return path.includes('?') ? `${path}&${encoded}` : `${path}?${encoded}`;
}

// ============================================================================
// Steer #27B — Super Engine & Auto-Proceed Types (`/api/v5/super/*`)
// ============================================================================

export type AutoProceedPolicyMode = 'off' | 'standard' | 'full';
export type SuperWorkflowMode = 'idle' | 'super_plan' | 'super_run' | string;

export interface SuperStatusResponse {
  ok?: boolean;
  mode?: SuperWorkflowMode;
  phase?: string;
  autoProceed?: AutoProceedPolicyMode | string;
  auto_proceed?: AutoProceedPolicyMode | string;
  goalPersistence?: boolean;
  goal_persistence?: boolean;
  auditStreak?: number;
  audit_streak?: number;
  tokenBudget?: null | number;
  token_budget?: null | number;
  activeGoal?: string | null;
  active_goal?: string | null;
  activeRunId?: string | null;
  steers?: Array<Record<string, unknown>>;
  [key: string]: unknown;
}

export interface SuperCapabilitiesResponse {
  ok?: boolean;
  crates?: number;
  agentTools?: number | Array<Record<string, unknown>>;
  computerTools?: number | Array<Record<string, unknown>>;
  skills?: Record<string, unknown>;
  mcpServers?: Array<Record<string, unknown>>;
  plugins?: Array<Record<string, unknown>>;
  workflows?: string[];
  lanes?: string[];
  [key: string]: unknown;
}

export interface SuperPlanRequest {
  prompt?: string;
  goal?: string;
  cwd?: string;
  dispatch?: boolean;
}

export interface SuperRunRequest {
  prompt?: string;
  goal?: string;
  cwd?: string;
  steer?: string;
  dispatch?: boolean;
}

export interface SuperAuditRecordRequest {
  reviewer: string;
  round?: number;
  commitSha?: string;
  treeSha?: string;
  findingsCount?: number;
  passed?: boolean;
  notes?: string;
}

// ============================================================================
// Steer #29 — Standing User DNA Profile & Static Artifact Inspector Types
// ============================================================================

export interface StandingUserProfile {
  alwaysOn: boolean;
  triTargetSync: string[];
  twoCommandEntrypoints: string[];
  autoRunContinuous: boolean;
  zeroLazyExhaustive: boolean;
  proofFirstSixState: boolean;
  verbatimFidelityArchival: boolean;
  ovtkFullStackSurfaces: string[];
  maxConcurrentSwarm: number;
  autoLearnThreeHostSync: boolean;
  customNotes?: string;
  updatedAt?: string;
  [key: string]: unknown;
}

export interface SuperProfileResponse {
  ok?: boolean;
  profile?: StandingUserProfile;
  path?: string;
  reset?: boolean;
  [key: string]: unknown;
}

export interface InspectFormatCapability {
  id?: string;
  label?: string;
  name?: string;
  format?: string;
  extensions?: string[];
  magic?: string;
  description?: string;
  capabilities?: string[];
  [key: string]: unknown;
}

export interface InspectFormatsResponse {
  ok?: boolean;
  count?: number;
  formats?: InspectFormatCapability[];
  defaultMaxBytes?: number;
  hardMaxBytes?: number;
  [key: string]: unknown;
}

export interface ArtifactInspectRequest {
  path?: string;
  inlineName?: string;
  inlineText?: string;
  maxBytes?: number;
}

export interface ArtifactSectionEntropy {
  name?: string;
  virtualSize?: number;
  virtual_size?: number;
  rawSize?: number;
  raw_size?: number;
  fileOffset?: number;
  characteristics?: string | number | null;
  entropy?: number;
  packedSuspected?: boolean;
  packed_suspected?: boolean;
  [key: string]: unknown;
}

export interface ArtifactSecuritySignals {
  authenticodePresent?: boolean;
  authenticodeSize?: number;
  tlsDirPresent?: boolean;
  loadConfigPresent?: boolean;
  notePresent?: boolean;
  nxCompat?: boolean | null;
  dynamicBaseAslr?: boolean | null;
  highEntropyVa?: boolean | null;
  controlFlowGuard?: boolean | null;
  details?: string[];
  [key: string]: unknown;
}

export interface ArtifactArchiveEntrySample {
  name?: string;
  compressedSize?: number;
  uncompressedSize?: number;
  ratio?: number;
  [key: string]: unknown;
}

export interface ArtifactModelMeta {
  kind?: string;
  version?: number | null;
  tensorCount?: number | null;
  kvCount?: number | null;
  metadataKeys?: string[];
  [key: string]: unknown;
}

export interface ArtifactInspectAnomaly {
  kind?: string;
  severity?: string;
  message?: string;
  offset?: number | null;
  [key: string]: unknown;
}

export interface ArtifactInspectReport {
  ok?: boolean;
  status?: 'success' | 'warning' | string;
  summary?: string;
  format?: string;
  fileName?: string;
  file_name?: string;
  byteSize?: number;
  byte_size?: number;
  sha256?: string;
  overallEntropy?: number;
  overall_entropy?: number;
  packedSuspected?: boolean;
  packed_suspected?: boolean;
  arch?: string | null;
  sections?: ArtifactSectionEntropy[];
  imports?: string[];
  delayLoadImports?: string[];
  delay_load_imports?: string[];
  exportsCount?: number;
  exports_count?: number;
  exportDllName?: string | null;
  securitySignals?: ArtifactSecuritySignals | Array<string | Record<string, unknown>>;
  security_signals?: ArtifactSecuritySignals | Array<string | Record<string, unknown>>;
  archiveEntryCount?: number | null;
  archive_entry_count?: number | null;
  archiveSample?: Array<string | ArtifactArchiveEntrySample>;
  archive_sample?: Array<string | ArtifactArchiveEntrySample>;
  modelMeta?: ArtifactModelMeta | Record<string, unknown> | null;
  model_meta?: ArtifactModelMeta | Record<string, unknown> | null;
  anomalies?: Array<string | ArtifactInspectAnomaly>;
  nextActions?: string[];
  next_actions?: string[];
  unknowns?: string[];
  report?: ArtifactInspectReport;
  [key: string]: unknown;
}

// ============================================================================
// Steer #30 — Calc Studio, 4-Way RRF Omni-Search, OS Probe & WCAG Design Audit
// ============================================================================

export interface CalcBaseRepr {
  dec: string;
  hex: string;
  bin: string;
  oct: string;
}

export interface CalcStepItem {
  label: string;
  value: string;
}

export interface CalcEvalResponse {
  ok: boolean;
  expr: string;
  value?: number;
  formatted?: string;
  unit?: string | null;
  bases?: CalcBaseRepr | null;
  steps?: CalcStepItem[];
  variables?: Record<string, number>;
  error?: string | null;
  [key: string]: unknown;
}

export interface OmniSearchSourceCounts {
  code: number;
  memory: number;
  graph: number;
  skills: number;
  [key: string]: number;
}

export interface OmniSearchResultItem {
  id: string;
  source: string;
  title: string;
  snippet: string;
  path?: string | null;
  line?: number | null;
  rrfScore: number;
  rrf_score?: number;
  freshnessScore?: number | null;
  freshness_score?: number | null;
  tags?: string[];
  [key: string]: unknown;
}

export interface OmniSearchResponse {
  ok: boolean;
  query: string;
  scope: string;
  latencyMs: number;
  latency_ms?: number;
  totalHits: number;
  total_hits?: number;
  sources: OmniSearchSourceCounts;
  memoryDecayEnabled: boolean;
  memory_decay_enabled?: boolean;
  results: OmniSearchResultItem[];
  [key: string]: unknown;
}

export interface MemoryHealthResponse {
  ok?: boolean;
  [key: string]: unknown;
}

export interface OsSnapshotResponse {
  ok?: boolean;
  snapshot?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface DesignAuditRequest {
  path?: string;
  name?: string;
  content?: string;
}

export interface DesignAuditResponse {
  ok?: boolean;
  report?: Record<string, unknown>;
  [key: string]: unknown;
}

// ============================================================================
// Steer #31 — Tri-Target Unified Bridge & 7-Gate Deterministic Verifiers
// ============================================================================

export interface TriTargetParityRow {
  capability: string;
  omnia: boolean;
  agyFast?: boolean;
  agy_fast?: boolean;
  antigravity: boolean;
  notes?: string;
  [key: string]: unknown;
}

export interface TriTargetBridgeReport {
  parityScore?: number;
  parity_score?: number;
  omnia?: Record<string, unknown>;
  agyFast?: Record<string, unknown>;
  agy_fast?: Record<string, unknown>;
  antigravity?: Record<string, unknown>;
  parityMatrix?: TriTargetParityRow[];
  parity_matrix?: TriTargetParityRow[];
  gaps?: string[];
  recommendations?: string[];
  [key: string]: unknown;
}

export interface TriTargetBridgeResponse {
  ok?: boolean;
  report?: TriTargetBridgeReport;
  [key: string]: unknown;
}

export interface DeterministicVerifyRequest {
  path?: string;
  checks?: string[];
}

export interface DeterministicVerifyCheckResult {
  check: string;
  passed: boolean;
  count?: number;
  summary?: string;
  [key: string]: unknown;
}

export interface DeterministicVerifyFinding {
  check: string;
  severity: string;
  file: string;
  line?: number | null;
  message: string;
  [key: string]: unknown;
}

export interface DeterministicVerifyReport {
  status?: string;
  targetLabel?: string;
  target_label?: string;
  filesScanned?: number;
  files_scanned?: number;
  passed?: boolean;
  totalChecks?: number;
  total_checks?: number;
  passedChecks?: number;
  passed_checks?: number;
  failedChecks?: number;
  failed_checks?: number;
  results?: DeterministicVerifyCheckResult[];
  findings?: DeterministicVerifyFinding[];
  [key: string]: unknown;
}

export interface DeterministicVerifyResponse {
  ok?: boolean;
  report?: DeterministicVerifyReport;
  [key: string]: unknown;
}

// ============================================================================
// Steer #32 — Long-Horizon Continuity, LSM Context Kernel & Task Graph
// ============================================================================

export interface ContextTierCounts {
  L0_RAW?: number;
  L1_CAPTURE?: number;
  L2_DISTILL?: number;
  L3_CONDENSE?: number;
  [key: string]: number | undefined;
}

export interface ContextTaskCounts {
  pending?: number;
  in_progress?: number;
  inProgress?: number;
  verified?: number;
  blocked?: number;
  cancelled?: number;
  [key: string]: number | undefined;
}

export interface ContextStatusPayload {
  headVersion?: number;
  head_version?: number;
  lsmBlockCount?: number;
  lsm_block_count?: number;
  tierCounts?: ContextTierCounts;
  tier_counts?: ContextTierCounts;
  totalRawBytes?: number;
  total_raw_bytes?: number;
  totalCompressedBytes?: number;
  total_compressed_bytes?: number;
  compressionRatio?: number;
  compression_ratio?: number;
  taskCounts?: ContextTaskCounts;
  task_counts?: ContextTaskCounts;
  activeDecisions?: number;
  active_decisions?: number;
  prefix0Invariant?: boolean;
  prefix0_invariant?: boolean;
  [key: string]: unknown;
}

export interface ContextStatusResponse {
  ok?: boolean;
  status?: ContextStatusPayload;
  [key: string]: unknown;
}

export interface ContextHydrationBrief {
  briefMarkdown?: string;
  brief_markdown?: string;
  briefBytes?: number;
  brief_bytes?: number;
  maxBriefBytes?: number;
  max_brief_bytes?: number;
  headVersion?: number;
  head_version?: number;
  readyTasks?: unknown[];
  ready_tasks?: unknown[];
  activeClaims?: unknown[];
  active_claims?: unknown[];
  activeDecisions?: unknown[];
  active_decisions?: unknown[];
  lsmBlockCount?: number;
  lsm_block_count?: number;
  compressionRatio?: number;
  compression_ratio?: number;
  prefix0Invariant?: boolean;
  prefix0_invariant?: boolean;
  [key: string]: unknown;
}

export interface ContextHydrateResponse {
  ok?: boolean;
  brief?: ContextHydrationBrief;
  [key: string]: unknown;
}

export interface ContextCompressRequest {
  label: string;
  rawText: string;
  tier?: string;
  tags?: string[];
  crushMode?: string;
}

export interface ContextCompressResponse {
  ok?: boolean;
  block?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface ContextSearchHit {
  blockId?: string;
  block_id?: string;
  id?: string;
  tier?: string;
  matchKind?: 'exact_needle' | 'anchor' | 'summary' | string;
  match_kind?: 'exact_needle' | 'anchor' | 'summary' | string;
  score?: number;
  summary?: string;
  matchedAnchors?: string[];
  matched_anchors?: string[];
  [key: string]: unknown;
}

export interface ContextSearchPayload {
  query?: string;
  totalHits?: number;
  total_hits?: number;
  hits?: ContextSearchHit[];
  [key: string]: unknown;
}

export interface ContextSearchResponse {
  ok?: boolean;
  result?: ContextSearchPayload;
  [key: string]: unknown;
}

export interface ContextTaskMutationRequest {
  action: 'add' | 'claim' | 'complete';
  expectedHeadVersion?: number;
  id: string;
  title?: string;
  owner?: string;
  leaseTtlSecs?: number;
  ownedPaths?: string[];
  dependsOn?: string[];
  receipt?: string;
}

export interface ContextTaskMutationResponse {
  ok?: boolean;
  mutation?: Record<string, unknown>;
  error?: string;
  [key: string]: unknown;
}

// ============================================================================
// Steer #27B — Native Computer Use Types (`/api/v5/computer/*`)
// ============================================================================

export interface ComputerStatusResponse {
  ok?: boolean;
  available?: boolean;
  policy?: string;
  unrestrictedDefault?: boolean;
  killSwitchEngaged?: boolean;
  dpiAware?: boolean;
  uiaReady?: boolean;
  ocrReady?: boolean;
  toolCount?: number;
  tools?: Array<string | Record<string, unknown>>;
  [key: string]: unknown;
}

// ============================================================================
// Steer #28B — Pro Network Lab Types (`/api/v5/network/*`)
// ============================================================================

export type SpeedtestProfile = 'quick' | 'standard' | 'exhaustive';
export type SpeedtestStreamMode = 'multi' | 'single';

export interface GlobalRadarRegion {
  id?: string;
  region?: string;
  label?: string;
  host?: string;
  endpoint?: string;
  rttMs?: number | null;
  rtt_ms?: number | null;
  p50Ms?: number | null;
  p50_ms?: number | null;
  status?: string;
  httpStatus?: number | null;
  error?: string | null;
}

export interface GlobalRadarResponse {
  ok?: boolean;
  provenance?: string;
  observedAtMs?: number;
  observed_at_ms?: number;
  regions?: GlobalRadarRegion[];
  probes?: GlobalRadarRegion[];
  [key: string]: unknown;
}

export interface TracerouteHop {
  hop: number;
  ip?: string | null;
  host?: string | null;
  rttMs?: number | null;
  rtt_ms?: number | null;
  rttsMs?: Array<number | null>;
  rtts_ms?: Array<number | null>;
  timedOut?: boolean;
  timed_out?: boolean;
  raw?: string;
}

export interface TracerouteResponse {
  ok?: boolean;
  target?: string;
  maxHops?: number;
  max_hops?: number;
  reached?: boolean;
  hops?: TracerouteHop[];
  durationMs?: number;
  duration_ms?: number;
  error?: string | null;
  [key: string]: unknown;
}

export interface PassiveMonitorSample {
  timestampMs?: number;
  timestamp_ms?: number;
  pingMs?: number | null;
  ping_ms?: number | null;
  jitterMs?: number | null;
  jitter_ms?: number | null;
  lossPct?: number;
  loss_pct?: number;
  rxBps?: number;
  rx_bps?: number;
  txBps?: number;
  tx_bps?: number;
}

export interface PassiveMonitorResponse {
  ok?: boolean;
  running?: boolean;
  active?: boolean;
  intervalMs?: number;
  interval_ms?: number;
  target?: string;
  capacity?: number;
  sampleCount?: number;
  sample_count?: number;
  samples?: PassiveMonitorSample[];
  [key: string]: unknown;
}

// ============================================================================
// Steer #28B — Observatory Analytics & Smart Alerts (`/api/v5/alerts/*`)
// ============================================================================

export interface ContextEtaSnapshot {
  tokensPerTurn?: number;
  tokens_per_turn?: number;
  tokensPerMin?: number;
  tokens_per_min?: number;
  estSecsTo200k?: number | null;
  est_secs_to_200k?: number | null;
  warnThreshold?: number;
  warn_threshold?: number;
  hardCap?: number;
  hard_cap?: number;
  currentTokens?: number;
  current_tokens?: number;
  fillPct?: number;
  fill_pct?: number;
  compactionEtaTurns?: number | null;
  compaction_eta_turns?: number | null;
}

export interface TrendBucket {
  label?: string;
  tsMs?: number;
  ts_ms?: number;
  tokens?: number;
  totalTokens?: number;
  total_tokens?: number;
  inputTokens?: number;
  outputTokens?: number;
  costUsd?: number;
  cost_usd?: number;
  requests?: number;
  errors?: number;
}

export interface McpToolTelemetryRow {
  tool?: string;
  toolName?: string;
  name?: string;
  server?: string;
  calls?: number;
  count?: number;
  avgLatencyMs?: number;
  avg_latency_ms?: number;
  p95LatencyMs?: number;
  p95_latency_ms?: number;
  tokensSaved?: number;
  tokens_saved?: number;
  costSavedUsd?: number;
  cost_saved_usd?: number;
  errorCount?: number;
  error_count?: number;
  errorRate?: number;
  error_rate?: number;
}

export interface AlertThresholdRules {
  ttftP95WarnMs?: number;
  ttft_p95_warn_ms?: number;
  cacheHitMinPct?: number;
  cache_hit_min_pct?: number;
  bufferbloatWarnMs?: number;
  bufferbloat_warn_ms?: number;
  contextWarnPct?: number;
  context_warn_pct?: number;
  diskFreeWarnPct?: number;
  disk_free_warn_pct?: number;
  errorRateWarnPct?: number;
  error_rate_warn_pct?: number;
  [key: string]: unknown;
}

export interface ObservatorySummaryResponse {
  ok?: boolean;
  activityHeatmap7x24?: number[][];
  activity_heatmap_7x24?: number[][];
  trends24h?: TrendBucket[];
  trends_24h?: TrendBucket[];
  trends30d?: TrendBucket[];
  trends_30d?: TrendBucket[];
  contextEta?: ContextEtaSnapshot;
  context_eta?: ContextEtaSnapshot;
  mcpToolTelemetry?: McpToolTelemetryRow[];
  mcp_tool_telemetry?: McpToolTelemetryRow[];
  alerts?: Array<Record<string, unknown>>;
  [key: string]: unknown;
}

// ============================================================================
// Typed Studio v5 Client Wrapper
// ============================================================================

export class StudioV5Client {
  // --- Super Engine (/api/v5/super/*) ---
  getSuperStatus(): Promise<StudioApiResult<SuperStatusResponse>> {
    return api.safeJson<SuperStatusResponse>('/api/v5/super/status');
  }

  getSuperCapabilities(): Promise<StudioApiResult<SuperCapabilitiesResponse>> {
    return api.safeJson<SuperCapabilitiesResponse>('/api/v5/super/capabilities');
  }

  startSuperPlan(req: SuperPlanRequest = {}): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/super/plan', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  }

  startSuperRun(req: SuperRunRequest = {}): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/super/run', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  }

  cancelSuperRun(req: { runId?: string; reason?: string } = {}): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/super/cancel', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  }

  getSuperProceed(): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/super/proceed');
  }

  setSuperProceed(
    policy: AutoProceedPolicyMode,
    reason?: string,
  ): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/super/proceed', {
      method: 'POST',
      body: JSON.stringify({ policy, mode: policy, reason }),
    });
  }

  recordSuperAudit(req: SuperAuditRecordRequest): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/super/record-audit', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  }

  completeSuperRun(
    req: { runId?: string; summary?: string } = {},
  ): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/super/complete', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  }

  // --- Standing User DNA Profile (/api/v5/super/profile) ---
  superProfile(): Promise<StudioApiResult<SuperProfileResponse>> {
    return api.safeJson<SuperProfileResponse>('/api/v5/super/profile');
  }

  updateSuperProfile(
    patch: Partial<StandingUserProfile>,
  ): Promise<StudioApiResult<SuperProfileResponse>> {
    return api.safeJson<SuperProfileResponse>('/api/v5/super/profile', {
      method: 'POST',
      body: JSON.stringify(patch),
    });
  }

  resetSuperProfile(): Promise<StudioApiResult<SuperProfileResponse>> {
    return api.safeJson<SuperProfileResponse>('/api/v5/super/profile/reset', {
      method: 'POST',
      body: JSON.stringify({}),
    });
  }

  // --- Static Binary, Package, Model & Entropy Inspector (/api/v5/inspect/*) ---
  inspectFormats(): Promise<StudioApiResult<InspectFormatsResponse>> {
    return api.safeJson<InspectFormatsResponse>('/api/v5/inspect/formats');
  }

  inspectArtifact(req: ArtifactInspectRequest): Promise<StudioApiResult<ArtifactInspectReport>> {
    return api.safeJson<ArtifactInspectReport>('/api/v5/inspect/artifact', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  }

  // --- Steer #30: Calc Studio, 4-Way RRF Omni-Search, OS Probe & WCAG Design Audit ---
  evalCalc(expr: string, precision?: number): Promise<StudioApiResult<CalcEvalResponse>> {
    return api.safeJson<CalcEvalResponse>('/api/v5/calc/eval', {
      method: 'POST',
      body: JSON.stringify({ expr, precision }),
    });
  }

  omniSearch(
    query: string,
    scope = 'all',
    limit = 8,
  ): Promise<StudioApiResult<OmniSearchResponse>> {
    return api.safeJson<OmniSearchResponse>('/api/v5/search/omni', {
      method: 'POST',
      body: JSON.stringify({ query, scope, limit }),
    });
  }

  getMemoryHealth(): Promise<StudioApiResult<MemoryHealthResponse>> {
    return api.safeJson<MemoryHealthResponse>('/api/v5/memory/health');
  }

  getOsSnapshot(): Promise<StudioApiResult<OsSnapshotResponse>> {
    return api.safeJson<OsSnapshotResponse>('/api/v5/os/snapshot');
  }

  auditDesignTokens(payload: DesignAuditRequest): Promise<StudioApiResult<DesignAuditResponse>> {
    return api.safeJson<DesignAuditResponse>('/api/v5/design/audit', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  }

  // --- Steer #31: Tri-Target Unified Bridge & 7-Gate Deterministic Verifiers ---
  getTriTargetBridge(): Promise<StudioApiResult<TriTargetBridgeResponse>> {
    return api.safeJson<TriTargetBridgeResponse>('/api/v5/bridge/tri-target');
  }

  runDeterministicVerify(
    payload: DeterministicVerifyRequest,
  ): Promise<StudioApiResult<DeterministicVerifyResponse>> {
    return api.safeJson<DeterministicVerifyResponse>('/api/v5/verify', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  }

  // --- Steer #32: Long-Horizon Continuity, LSM Context Kernel & Task Graph ---
  getContextStatus(): Promise<StudioApiResult<ContextStatusResponse>> {
    return api.safeJson<ContextStatusResponse>('/api/v5/context/status');
  }

  hydrateContextSession(): Promise<StudioApiResult<ContextHydrateResponse>> {
    return api.safeJson<ContextHydrateResponse>('/api/v5/context/hydrate');
  }

  compressContextBlock(
    payload: ContextCompressRequest,
  ): Promise<StudioApiResult<ContextCompressResponse>> {
    return api.safeJson<ContextCompressResponse>('/api/v5/context/compress', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  }

  searchContextBlocks(query: string, limit = 12): Promise<StudioApiResult<ContextSearchResponse>> {
    return api.safeJson<ContextSearchResponse>('/api/v5/context/search', {
      method: 'POST',
      body: JSON.stringify({ query, limit }),
    });
  }

  mutateContextTask(
    payload: ContextTaskMutationRequest,
  ): Promise<StudioApiResult<ContextTaskMutationResponse>> {
    return api.safeJson<ContextTaskMutationResponse>('/api/v5/context/task', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  }

  // --- Computer Use (/api/v5/computer/*) ---
  getComputerStatus(): Promise<StudioApiResult<ComputerStatusResponse>> {
    return api.safeJson<ComputerStatusResponse>('/api/v5/computer/status');
  }

  dispatchComputerTool(
    tool: string,
    args: Record<string, unknown> = {},
  ): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/computer/dispatch', {
      method: 'POST',
      body: JSON.stringify({ tool, arguments: args }),
    });
  }

  // --- Pro Network Lab (/api/v5/network/*) ---
  async getNetworkSnapshot(
    opts: {
      privacyMask?: boolean;
      customDns?: string;
      customHost?: string;
      force?: boolean;
    } = {},
  ): Promise<StudioApiResult<Record<string, unknown>>> {
    const query = {
      privacy_mask: opts.privacyMask,
      customDns: opts.customDns?.trim() || undefined,
      customHost: opts.customHost?.trim() || undefined,
      force: opts.force || undefined,
    };
    const snap = await api.safeJson<Record<string, unknown>>(
      buildQuery('/api/v5/network/snapshot', query),
    );
    if (snap.ok) return snap;
    return api.safeJson<Record<string, unknown>>(buildQuery('/api/v5/network/overview', query));
  }

  runDnsBenchmark(
    opts: {
      privacyMask?: boolean;
      customDns?: string;
      queryDomain?: string;
    } = {},
  ): Promise<StudioApiResult<Record<string, unknown>>> {
    const customDns = opts.customDns?.trim() || undefined;
    const queryDomain = opts.queryDomain?.trim() || undefined;
    return api.safeJson<Record<string, unknown>>(
      buildQuery('/api/v5/network/dns/benchmark', {
        privacy_mask: opts.privacyMask,
        customDns,
        queryDomain,
      }),
      {
        method: 'POST',
        body: JSON.stringify({
          privacy_mask: Boolean(opts.privacyMask),
          customDns,
          custom_dns_ip: customDns,
          queryDomain,
          query_domain: queryDomain,
        }),
      },
    );
  }

  probeProxyTls(
    opts: {
      force?: boolean;
      privacyMask?: boolean;
      customHost?: string;
    } = {},
  ): Promise<StudioApiResult<Record<string, unknown>>> {
    const customHost = opts.customHost?.trim() || undefined;
    return api.safeJson<Record<string, unknown>>(
      buildQuery('/api/v5/network/proxy-tls', {
        force: opts.force,
        privacy_mask: opts.privacyMask,
        customHost,
      }),
      {
        method: 'POST',
        body: JSON.stringify({
          force: Boolean(opts.force),
          privacy_mask: Boolean(opts.privacyMask),
          customHost,
          custom_host: customHost,
        }),
      },
    );
  }

  probeCustomTlsHost(
    host: string,
    privacyMask = false,
  ): Promise<StudioApiResult<Record<string, unknown>>> {
    const clean = host.trim();
    return api.safeJson<Record<string, unknown>>(
      buildQuery('/api/v5/network/tls-probe', { privacy_mask: privacyMask }),
      {
        method: 'POST',
        body: JSON.stringify({ host: clean, target: clean, privacy_mask: privacyMask }),
      },
    );
  }

  async startProSpeedtest(opts: {
    profile: SpeedtestProfile;
    streamMode?: SpeedtestStreamMode;
    privacyMask?: boolean;
  }): Promise<StudioApiResult<Record<string, unknown>>> {
    const streamMode = opts.streamMode ?? 'multi';
    const path = buildQuery('/api/v5/network/speedtest/start', {
      profile: opts.profile,
      streamMode,
      privacy_mask: opts.privacyMask,
    });
    const res = await api.safeJson<Record<string, unknown>>(path, {
      method: 'POST',
      body: JSON.stringify({
        profile: opts.profile,
        streamMode,
        stream_mode: streamMode,
        privacy_mask: Boolean(opts.privacyMask),
      }),
    });
    if (res.ok || res.error.status !== 404) return res;
    return api.safeJson<Record<string, unknown>>(
      buildQuery('/api/v5/network/speedtest', {
        profile: opts.profile,
        streamMode,
        privacy_mask: opts.privacyMask,
      }),
      {
        method: 'POST',
        body: JSON.stringify({
          profile: opts.profile,
          streamMode,
          stream_mode: streamMode,
        }),
      },
    );
  }

  getGlobalLatencyRadar(privacyMask = false): Promise<StudioApiResult<GlobalRadarResponse>> {
    return api.safeJson<GlobalRadarResponse>(
      buildQuery('/api/v5/network/radar', { privacy_mask: privacyMask }),
    );
  }

  runBoundedTraceroute(
    target: string,
    maxHops = 12,
    privacyMask = false,
  ): Promise<StudioApiResult<TracerouteResponse>> {
    const clampedHops = Math.max(1, Math.min(12, Math.round(maxHops)));
    const cleanTarget = target.trim();
    return api.safeJson<TracerouteResponse>(
      buildQuery('/api/v5/network/traceroute', { privacy_mask: privacyMask }),
      {
        method: 'POST',
        body: JSON.stringify({
          target: cleanTarget,
          host: cleanTarget,
          maxHops: clampedHops,
          max_hops: clampedHops,
          privacy_mask: privacyMask,
        }),
      },
    );
  }

  getPassiveMonitor(privacyMask = false): Promise<StudioApiResult<PassiveMonitorResponse>> {
    return api.safeJson<PassiveMonitorResponse>(
      buildQuery('/api/v5/network/monitor', { privacy_mask: privacyMask }),
    );
  }

  setPassiveMonitor(
    action: 'start' | 'stop' | 'reset',
    opts: { intervalMs?: number; target?: string; privacyMask?: boolean } = {},
  ): Promise<StudioApiResult<PassiveMonitorResponse>> {
    return api.safeJson<PassiveMonitorResponse>(
      buildQuery('/api/v5/network/monitor', { privacy_mask: opts.privacyMask }),
      {
        method: 'POST',
        body: JSON.stringify({
          action,
          enabled: action === 'start',
          intervalMs: opts.intervalMs,
          interval_ms: opts.intervalMs,
          target: opts.target?.trim() || undefined,
        }),
      },
    );
  }

  // --- Observatory Summary & Smart Alerts (/api/v5/observatory/summary, /api/v5/alerts/*) ---
  getObservatorySummary(
    opts: { window?: string; privacyMask?: boolean } = {},
  ): Promise<StudioApiResult<ObservatorySummaryResponse>> {
    return api.safeJson<ObservatorySummaryResponse>(
      buildQuery('/api/v5/observatory/summary', {
        window: opts.window ?? '24h',
        privacy_mask: opts.privacyMask,
      }),
    );
  }

  listSmartAlerts(privacyMask = false): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>(
      buildQuery('/api/v5/alerts', { privacy_mask: privacyMask }),
    );
  }

  ackSmartAlert(alertId: string, acked = true): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/alerts/ack', {
      method: 'POST',
      body: JSON.stringify({
        alertId,
        alert_id: alertId,
        id: alertId,
        acked,
        acknowledged: acked,
      }),
    });
  }

  getAlertRules(): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/alerts/rules');
  }

  saveAlertRules(rules: AlertThresholdRules): Promise<StudioApiResult<Record<string, unknown>>> {
    return api.safeJson<Record<string, unknown>>('/api/v5/alerts/rules', {
      method: 'POST',
      body: JSON.stringify({ rules, ...rules }),
    });
  }
}

export const studioV5 = new StudioV5Client();
