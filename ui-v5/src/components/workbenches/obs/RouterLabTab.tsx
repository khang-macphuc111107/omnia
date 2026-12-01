import { For, Show, createEffect, createMemo, createSignal, onMount } from 'solid-js';
import { AlertTriangle, Check, CheckCircle2, Copy, Info, Play, ShieldAlert, XCircle } from 'lucide-solid';
import { api } from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { studioV5 } from '@/lib/studio';
import { flashNotice, langPref, privacyMask, refreshSmartAlerts, smartAlerts } from '@/state/studio';
import { maskJson } from '@/utils/privacy';

const MIN_TOKENS = 64;
const MAX_TOKENS = 120000;
const RANGE_STEP = 64;

const TASK_CLASSES: Array<{ id: string; labelEn: string; labelVi: string }> = [
  { id: 'code_generation', labelEn: 'Code generation · code_generation', labelVi: 'Sinh mã · code_generation' },
  {
    id: 'architecture_synthesis',
    labelEn: 'Architecture synthesis · architecture_synthesis',
    labelVi: 'Thiết kế kiến trúc · architecture_synthesis',
  },
  { id: 'math_derivation', labelEn: 'Math derivation · math_derivation', labelVi: 'Suy luận toán học · math_derivation' },
  {
    id: 'multimodal_vision',
    labelEn: 'Multimodal vision · multimodal_vision',
    labelVi: 'Thị giác đa phương thức · multimodal_vision',
  },
  { id: 'fast_triage', labelEn: 'Fast triage · fast_triage', labelVi: 'Phân loại nhanh · fast_triage' },
];

const PRIVACY_TIERS: Array<{ id: string; labelEn: string; labelVi: string }> = [
  { id: 'strict_local_zero_retention', labelEn: 'Local', labelVi: 'Cục bộ' },
  { id: 'enterprise_zdr', labelEn: 'ZDR', labelVi: 'ZDR' },
  { id: 'private_vpc', labelEn: 'Private VPC', labelVi: 'VPC riêng' },
  { id: 'standard_cloud', labelEn: 'Public', labelVi: 'Công khai' },
];

const SCORE_KEYS = [
  { key: 'capability', field: 'capabilityScore', cls: 's1', labelEn: 'Capability', labelVi: 'Năng lực' },
  { key: 'privacy', field: 'privacyScore', cls: 's2', labelEn: 'Privacy', labelVi: 'Riêng tư' },
  { key: 'quota', field: 'quotaScore', cls: 's3', labelEn: 'Quota', labelVi: 'Quota' },
  { key: 'latency', field: 'latencyScore', cls: 's4', labelEn: 'Latency', labelVi: 'Độ trễ' },
  { key: 'reliability', field: 'reliabilityScore', cls: 's5', labelEn: 'Reliability', labelVi: 'Ổn định' },
] as const;

interface NormalizedCandidate {
  id: string;
  providerId: string;
  modelId: string;
  privacyTier: string;
  region: string;
  circuit: 'Closed' | 'HalfOpen' | 'Open' | string;
  quotaState: 'Known' | 'Unknown' | 'Stale' | 'Contradictory' | string;
  remainingTokens: number | null;
  reserveTokens: number | null;
  ewmaMs: number | null;
  p95Ms: number | null;
  errorRate: number;
  capabilities: string[];
  capabilitiesFlags: Record<string, boolean>;
  totalScore: number | null;
  raw: Record<string, unknown>;
}

function normalizeCircuit(raw: Record<string, unknown>): string {
  const c = String(raw.circuit ?? raw.circuitState ?? raw.circuit_state ?? '');
  if (c === 'Open' || c === 'open' || raw.circuitOpen === true || raw.circuit_open === true) return 'Open';
  if (c === 'HalfOpen' || c === 'half_open' || c === 'halfOpen') return 'HalfOpen';
  if (c === 'Closed' || c === 'closed' || raw.circuitOpen === false || raw.circuit_open === false) return 'Closed';
  return c || 'Closed';
}

function normalizeCandidate(raw: Record<string, unknown>, idx: number): NormalizedCandidate {
  const providerId = String(raw.providerId ?? raw.provider_id ?? raw.provider ?? 'omnia');
  const modelId = String(raw.modelId ?? raw.model_id ?? raw.model ?? `model-${idx}`);
  const id = String(
    raw.id ??
      raw.candidateId ??
      raw.candidate_id ??
      (providerId && modelId ? `${providerId}:${modelId.replace(/^[^/]+\//, '')}` : `candidate-${idx}`),
  );
  const remRaw = raw.remainingTokens ?? raw.remaining_tokens;
  const resRaw = raw.reserveTokens ?? raw.reserve_tokens;
  const ewmaRaw = raw.ewmaMs ?? raw.ewma_ms;
  const p95Raw = raw.p95Ms ?? raw.p95_ms;
  const errRaw = raw.errorRate ?? raw.error_rate ?? 0;
  const qState = String(raw.quotaState ?? raw.quota_state ?? 'Unknown');
  const caps = Array.isArray(raw.capabilities) ? raw.capabilities.map(String) : [];
  const flagsObj =
    raw.capabilitiesFlags && typeof raw.capabilitiesFlags === 'object'
      ? (raw.capabilitiesFlags as Record<string, unknown>)
      : raw.capabilities_flags && typeof raw.capabilities_flags === 'object'
        ? (raw.capabilities_flags as Record<string, unknown>)
        : {};
  const capabilitiesFlags: Record<string, boolean> = {};
  for (const [k, v] of Object.entries(flagsObj)) {
    capabilitiesFlags[k] = Boolean(v);
  }
  const scoreRaw = raw.totalScore ?? raw.total_score;
  return {
    id,
    providerId,
    modelId: modelId.includes('/') ? modelId.split('/').slice(1).join('/') : modelId,
    privacyTier: String(raw.privacyTier ?? raw.privacy_tier ?? raw.privacy ?? 'standard_cloud'),
    region: String(raw.region ?? 'global'),
    circuit: normalizeCircuit(raw),
    quotaState: qState,
    remainingTokens: remRaw !== undefined && remRaw !== null && Number.isFinite(Number(remRaw)) ? Number(remRaw) : null,
    reserveTokens: resRaw !== undefined && resRaw !== null && Number.isFinite(Number(resRaw)) ? Number(resRaw) : null,
    ewmaMs: ewmaRaw !== undefined && ewmaRaw !== null && Number(ewmaRaw) > 0 ? Number(ewmaRaw) : null,
    p95Ms: p95Raw !== undefined && p95Raw !== null && Number(p95Raw) > 0 ? Number(p95Raw) : null,
    errorRate: Number.isFinite(Number(errRaw)) ? Number(errRaw) : 0,
    capabilities: caps,
    capabilitiesFlags,
    totalScore: scoreRaw !== undefined && scoreRaw !== null && Number.isFinite(Number(scoreRaw)) ? Number(scoreRaw) : null,
    raw,
  };
}

function shortHash(hash: unknown, head = 8, tail = 4): string {
  const body = String(hash ?? '').replace(/^sha256:/, '');
  if (!body) return '—';
  return body.length <= head + tail + 1 ? body : `${body.slice(0, head)}…${body.slice(-tail)}`;
}

function clampTokens(val: number): number {
  if (!Number.isFinite(val)) return 8192;
  return Math.min(MAX_TOKENS, Math.max(MIN_TOKENS, Math.round(val)));
}

export function RouterLabTab(props: { refreshSeq: number }) {
  const [taskClass, setTaskClass] = createSignal('code_generation');
  const [tokensEst, setTokensEst] = createSignal(8192);
  const [privacyBoundary, setPrivacyBoundary] = createSignal('enterprise_zdr');
  const [streaming, setStreaming] = createSignal(true);
  const [routerState, setRouterState] = createSignal<Record<string, unknown> | null>(null);
  const [routeDecision, setRouteDecision] = createSignal<Record<string, unknown> | null>(null);
  const [decisionKind, setDecisionKind] = createSignal<'sim' | 'trip' | 'reset'>('sim');
  const [decisionAt, setDecisionAt] = createSignal<number>(0);
  const [selectedId, setSelectedId] = createSignal<string>('');
  const [busy, setBusy] = createSignal(false);
  const [statusMsg, setStatusMsg] = createSignal('');
  const [ackBusyId, setAckBusyId] = createSignal<string | null>(null);

  const isVi = () => langPref() === 'vi';

  const privacyLabel = (tier: string): string => {
    const t = tier.toLowerCase();
    if (t.includes('local')) return isVi() ? 'Cục bộ' : 'Local';
    if (t.includes('zdr') || t === 'strict') return 'ZDR';
    if (t.includes('vpc')) return isVi() ? 'VPC riêng' : 'Private VPC';
    if (t.includes('cloud') || t.includes('public') || t === 'standard') return isVi() ? 'Công khai' : 'Public';
    return tier || 'Public';
  };

  const circuitLabel = (circuit: string): string => {
    if (circuit === 'Closed') return isVi() ? 'Hoạt động' : 'Active';
    if (circuit === 'HalfOpen') return isVi() ? 'Thử lại' : 'Retrying';
    if (circuit === 'Open') return isVi() ? 'Đang ngắt' : 'Tripped';
    return circuit || 'Active';
  };

  const loadState = async () => {
    const [res] = await Promise.all([api.getRouterState(privacyMask()), refreshSmartAlerts()]);
    if (res.ok) {
      setRouterState(res.data);
      setStatusMsg('');
    } else {
      setStatusMsg(`Router state error (${res.error.code}): ${res.error.message}`);
    }
  };

  onMount(() => void loadState());

  createEffect(() => {
    props.refreshSeq;
    privacyMask();
    void loadState();
  });

  const handleSimulate = async (e?: Event) => {
    e?.preventDefault();
    if (busy()) return;
    setBusy(true);
    const res = await api.decideRoute({
      task_class: taskClass(),
      token_estimate: tokensEst(),
      privacy_boundary: privacyBoundary(),
      streaming: streaming(),
      simulate: true,
    });
    if (res.ok) {
      setRouteDecision(res.data);
      setDecisionKind('sim');
      setDecisionAt(Date.now());
      setStatusMsg(
        isVi()
          ? 'Mô phỏng hoàn tất; không giữ token hay slot đồng thời.'
          : 'Simulation completed; no tokens or concurrency slot were reserved.',
      );
      await loadState();
    } else {
      setStatusMsg(`Route simulation error (${res.error.code}): ${res.error.message}`);
    }
    setBusy(false);
  };

  const handleTrip = async (candId: string) => {
    if (busy()) return;
    setBusy(true);
    const res = await api.tripRouterCandidate(candId);
    if (res.ok) {
      setRouteDecision(res.data);
      setDecisionKind('trip');
      setDecisionAt(Date.now());
      const msg = isVi() ? `Đã ngắt circuit của ${candId}` : `Tripped the circuit of ${candId}`;
      setStatusMsg(msg);
      flashNotice(msg);
      await loadState();
    } else {
      setStatusMsg(`Trip failed (${res.error.code}): ${res.error.message}`);
    }
    setBusy(false);
  };

  const handleReset = async (candId: string) => {
    if (busy()) return;
    setBusy(true);
    const res = await api.resetRouterCandidate(candId);
    if (res.ok) {
      setRouteDecision(res.data);
      setDecisionKind('reset');
      setDecisionAt(Date.now());
      const msg = isVi() ? `Đã khôi phục circuit của ${candId}` : `Reset the circuit of ${candId}`;
      setStatusMsg(msg);
      flashNotice(msg);
      await loadState();
    } else {
      setStatusMsg(`Reset failed (${res.error.code}): ${res.error.message}`);
    }
    setBusy(false);
  };

  const handleAckAlert = async (alertId: string) => {
    setAckBusyId(alertId);
    const res = await studioV5.ackSmartAlert(alertId, true);
    if (res.ok) {
      await refreshSmartAlerts();
    }
    setAckBusyId(null);
  };

  const copyToClipboard = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      flashNotice(isVi() ? `Đã sao chép ${label}` : `Copied ${label}`);
    } catch {
      // ignore clipboard errors
    }
  };

  const candidates = createMemo<NormalizedCandidate[]>(() => {
    const raw =
      routerState()?.candidates ??
      routeDecision()?.rankedCandidates ??
      routeDecision()?.candidates ??
      [];
    if (!Array.isArray(raw)) return [];
    return (raw as Array<Record<string, unknown>>).map(normalizeCandidate);
  });

  const summaryCounts = createMemo(() => {
    const list = candidates();
    return {
      total: list.length,
      active: list.filter((c) => c.circuit === 'Closed').length,
      retrying: list.filter((c) => c.circuit === 'HalfOpen').length,
      tripped: list.filter((c) => c.circuit === 'Open').length,
    };
  });

  const maxKnownQuota = createMemo(() => {
    let max = 0;
    for (const c of candidates()) {
      if (c.quotaState === 'Known' && c.remainingTokens !== null && c.remainingTokens > max) {
        max = c.remainingTokens;
      }
    }
    return max;
  });

  const selectedCandidate = createMemo<NormalizedCandidate | null>(() => {
    const id = selectedId();
    if (!id) return null;
    return candidates().find((c) => c.id === id) ?? null;
  });

  const decisionReceipt = createMemo<Record<string, unknown> | null>(() => {
    const d = routeDecision();
    if (!d) return null;
    if (d.receipt && typeof d.receipt === 'object') return d.receipt as Record<string, unknown>;
    return d;
  });

  const normalizedScores = createMemo(() => {
    const d = routeDecision();
    const rcpt = decisionReceipt();
    const rawScores = (rcpt?.scores ?? d?.rankedCandidates ?? d?.scores ?? []) as Array<Record<string, unknown>>;
    if (!Array.isArray(rawScores) || rawScores.length === 0) return [];
    const list = rawScores.map((s, idx) => {
      const cid = String(s.candidateId ?? s.candidate_id ?? s.id ?? s.model ?? `candidate-${idx}`);
      const eligible = s.eligible !== false;
      const total = Number(s.totalScore ?? s.total_score ?? 0) || 0;
      const bps = Number(s.totalScoreBps ?? s.total_score_bps ?? total * 100) || 0;
      const parts = SCORE_KEYS.map((sk) => {
        const direct = Number(s[sk.field]);
        if (Number.isFinite(direct) && direct > 0) return direct;
        return eligible && total > 0 ? Math.round(total / 5) : 0;
      });
      const sum = parts.reduce((a, b) => a + b, 0);
      return {
        candidateId: cid,
        eligible,
        total,
        bps,
        rawTotal: bps / 100,
        parts,
        sum,
        preference: Number(s.preferenceScore ?? 0) || 0,
        priority: Number(s.priorityScore ?? 0) || 0,
        rejectedReason: s.rejectedReason ? String(s.rejectedReason) : null,
      };
    });
    const scale = Math.max(100, ...list.filter((r) => r.eligible).map((r) => r.sum));
    return list
      .map((row) => ({
        ...row,
        segments: SCORE_KEYS.map((sk, i) => ({
          key: sk.key,
          cls: sk.cls,
          value: row.parts[i],
          pct: row.eligible ? Math.min(100, Math.max(0, Math.round((row.parts[i] / scale) * 1000) / 10)) : 0,
        })),
      }))
      .sort((a, b) => Number(b.eligible) - Number(a.eligible) || b.bps - a.bps);
  });

  const recentReceipts = createMemo<Array<Record<string, unknown>>>(() => {
    const raw = (routerState()?.recentReceipts ?? routerState()?.receipts ?? []) as Array<Record<string, unknown>>;
    if (!Array.isArray(raw)) return [];
    return [...raw]
      .sort((a, b) => Number(b.decidedAt ?? b.decided_at ?? 0) - Number(a.decidedAt ?? a.decided_at ?? 0))
      .slice(0, 10);
  });

  const selectedRouteId = createMemo(() => {
    const d = routeDecision();
    if (!d) return '';
    return String(
      d.selectedCandidateId ??
        d.selected_candidate_id ??
        d.selectedRoute ??
        (d.selected && typeof d.selected === 'object'
          ? (d.selected as Record<string, unknown>).candidateId ?? (d.selected as Record<string, unknown>).id
          : '') ??
        '',
    );
  });

  return (
    <div
      data-testid="obs-router-tab"
      class="flex-1 min-w-0 min-h-0 flex flex-col xl:flex-row overflow-y-auto xl:overflow-hidden"
    >
      {/* LEFT MAIN COLUMN: 4 Summary Tiles + Providers Card + Scores Card + Receipts Card + Smart Alerts */}
      <section
        class="flex-1 min-w-0 min-h-0 xl:overflow-y-auto px-6 py-5 space-y-5"
        aria-label={isVi() ? 'Provider và receipt' : 'Providers and receipts'}
      >
        <Show when={statusMsg()}>
          <div class="banner banner--info">
            <Info class="w-4 h-4 text-[var(--info)] shrink-0 mt-0.5" />
            <div class="flex-1 min-w-0 text-[13px] text-[var(--text-1)]">{statusMsg()}</div>
          </div>
        </Show>

        {/* 1. 4 PR#1 Summary Tiles */}
        <div
          class="grid grid-cols-2 sm:grid-cols-4 gap-3"
          role="group"
          aria-label={isVi() ? 'Tóm tắt provider' : 'Provider summary'}
        >
          <div class="card card--pad flex flex-col gap-0.5">
            <span class="text-[12px] text-[var(--text-3)]">{isVi() ? 'Provider' : 'Providers'}</span>
            <span class="inline-flex items-center gap-2 text-[22px] font-semibold tabular-nums text-[var(--text-1)]">
              <span>{summaryCounts().total.toLocaleString()}</span>
            </span>
          </div>

          <div class="card card--pad flex flex-col gap-0.5">
            <span class="text-[12px] text-[var(--text-3)]">{isVi() ? 'Hoạt động' : 'Active'}</span>
            <span class="inline-flex items-center gap-2 text-[22px] font-semibold tabular-nums text-[var(--text-1)]">
              <span class="dot dot--ok" aria-hidden="true" />
              <span>{summaryCounts().active.toLocaleString()}</span>
            </span>
          </div>

          <div class="card card--pad flex flex-col gap-0.5">
            <span class="text-[12px] text-[var(--text-3)]">{isVi() ? 'Thử lại' : 'Retrying'}</span>
            <span class="inline-flex items-center gap-2 text-[22px] font-semibold tabular-nums text-[var(--text-1)]">
              <span class="dot dot--warn" aria-hidden="true" />
              <span>{summaryCounts().retrying.toLocaleString()}</span>
            </span>
          </div>

          <div class="card card--pad flex flex-col gap-0.5">
            <span class="text-[12px] text-[var(--text-3)]">{isVi() ? 'Đang ngắt' : 'Tripped'}</span>
            <span class="inline-flex items-center gap-2 text-[22px] font-semibold tabular-nums text-[var(--text-1)]">
              <span class="dot dot--danger" aria-hidden="true" />
              <span>{summaryCounts().tripped.toLocaleString()}</span>
            </span>
          </div>
        </div>

        {/* 2. PR#1 Providers Card */}
        <div class="card" role="region" aria-label={isVi() ? 'Provider' : 'Providers'}>
          <div class="card__header">
            <h2 class="card__title">{isVi() ? 'Provider' : 'Providers'}</h2>
            <span class="text-[12px] text-[var(--text-3)]">
              {isVi() ? 'Chọn một dòng để xem chi tiết' : 'Select a row to see details'}
            </span>
          </div>

          <Show
            when={candidates().length > 0}
            fallback={
              <div class="py-10 px-6 text-center text-[13px] text-[var(--text-3)]">
                {isVi()
                  ? 'Server không trả về provider nào trong bộ định tuyến.'
                  : 'The server returned no providers in the router.'}
              </div>
            }
          >
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th scope="col">{isVi() ? 'Provider / model' : 'Provider / model'}</th>
                    <th scope="col">{isVi() ? 'Riêng tư' : 'Privacy'}</th>
                    <th scope="col">Circuit</th>
                    <th scope="col">Quota</th>
                    <th scope="col" class="text-right tabular-nums">
                      {isVi() ? 'EWMA · p95 · Lỗi' : 'EWMA · p95 · Errors'}
                    </th>
                    <th scope="col" class="text-right">
                      <span class="sr-only">{isVi() ? 'Thao tác' : 'Actions'}</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <For each={candidates()}>
                    {(cand) => {
                      const isOpen = () => cand.circuit === 'Open';
                      const isHalf = () => cand.circuit === 'HalfOpen';
                      const isSelected = () => selectedId() === cand.id;
                      const maxK = () => maxKnownQuota();
                      const quotaPct = () =>
                        cand.quotaState === 'Known' && cand.remainingTokens !== null && maxK() > 0
                          ? Math.min(100, Math.max(0, Math.round((cand.remainingTokens / maxK()) * 100)))
                          : 0;
                      const errPct = () => {
                        const r = cand.errorRate;
                        const pct = r <= 1 && r > 0 ? r * 100 : r;
                        return `${Math.round(pct)}%`;
                      };

                      return (
                        <tr aria-selected={isSelected()} class="align-top">
                          <td class="align-top min-w-[180px]">
                            <div class="flex flex-col gap-0.5">
                              <button
                                type="button"
                                aria-pressed={isSelected()}
                                onClick={() => setSelectedId(isSelected() ? '' : cand.id)}
                                class="text-left font-mono font-semibold text-[13px] rounded px-1 -mx-1 py-0.5 hover:bg-[var(--surface-4)] transition-colors cursor-pointer bg-transparent border-0"
                                style={{
                                  color: isSelected() ? 'var(--accent-text)' : 'var(--text-1)',
                                }}
                              >
                                {cand.id}
                              </button>
                              <span class="text-[12px] font-mono text-[var(--text-3)]">
                                {cand.providerId} / {cand.modelId}
                              </span>
                            </div>
                          </td>

                          <td class="align-top">
                            <span class="chip">{privacyLabel(cand.privacyTier)}</span>
                          </td>

                          <td class="align-top">
                            <div class="flex flex-col items-start gap-1">
                              <span
                                class={
                                  isOpen()
                                    ? 'status status--danger'
                                    : isHalf()
                                      ? 'status status--warn'
                                      : 'status status--ok'
                                }
                              >
                                <Show
                                  when={!isOpen() && !isHalf()}
                                  fallback={
                                    <Show when={isHalf()} fallback={<XCircle class="w-3 h-3" />}>
                                      <AlertTriangle class="w-3 h-3" />
                                    </Show>
                                  }
                                >
                                  <CheckCircle2 class="w-3 h-3" />
                                </Show>
                                <span>{circuitLabel(cand.circuit)}</span>
                              </span>
                              <span class="font-mono text-[12px] text-[var(--text-3)]">{cand.circuit}</span>
                            </div>
                          </td>

                          <td class="align-top min-w-[175px]">
                            <Show
                              when={cand.quotaState === 'Known' && cand.remainingTokens !== null}
                              fallback={
                                <div class="flex flex-col gap-1">
                                  <span
                                    class={
                                      cand.quotaState === 'Contradictory'
                                        ? 'status status--danger w-full justify-start'
                                        : 'status status--warn w-full justify-start'
                                    }
                                  >
                                    <Info class="w-3 h-3 shrink-0" />
                                    <span>
                                      {cand.quotaState === 'Stale'
                                        ? isVi()
                                          ? 'Đã cũ · quá TTL'
                                          : 'Stale · past TTL'
                                        : cand.quotaState === 'Contradictory'
                                          ? isVi()
                                            ? 'Mâu thuẫn'
                                            : 'Contradictory'
                                          : isVi()
                                            ? 'Không rõ'
                                            : 'Unknown'}
                                    </span>
                                  </span>
                                  <span class="text-[12px] text-[var(--text-3)]">
                                    {isVi() ? 'Không bao giờ coi là 0' : 'Never treated as 0'}
                                  </span>
                                  <div class="meter meter--unknown" aria-hidden="true" />
                                </div>
                              }
                            >
                              <div class="flex flex-col gap-1">
                                <span class="text-[12px] tabular-nums text-[var(--text-2)]">
                                  {cand.remainingTokens?.toLocaleString()}{' '}
                                  {isVi() ? 'còn' : 'left'}
                                  <Show when={cand.reserveTokens !== null}>
                                    {' · '}
                                    {isVi() ? 'dự phòng ' : 'reserve '}
                                    {cand.reserveTokens?.toLocaleString()}
                                  </Show>
                                </span>
                                <div class="meter">
                                  <div class="meter__fill" style={{ width: `${quotaPct()}%` }} />
                                </div>
                              </div>
                            </Show>
                          </td>

                          <td class="align-top text-right tabular-nums whitespace-nowrap">
                            <div class="text-[var(--text-1)]">
                              {cand.ewmaMs !== null ? Math.round(cand.ewmaMs).toLocaleString() : '—'} ·{' '}
                              {cand.p95Ms !== null ? Math.round(cand.p95Ms).toLocaleString() : '—'} ms
                            </div>
                            <div class="text-[12px] text-[var(--text-3)]">{errPct()}</div>
                          </td>

                          <td class="align-top text-right whitespace-nowrap">
                            <Show
                              when={isOpen()}
                              fallback={
                                <button
                                  type="button"
                                  class="btn btn--sm btn--danger"
                                  disabled={busy()}
                                  onClick={() => void handleTrip(cand.id)}
                                >
                                  {isVi() ? 'Ngắt' : 'Trip'}
                                </button>
                              }
                            >
                              <button
                                type="button"
                                class="btn btn--sm"
                                disabled={busy()}
                                onClick={() => void handleReset(cand.id)}
                              >
                                {isVi() ? 'Khôi phục' : 'Reset'}
                              </button>
                            </Show>
                          </td>
                        </tr>
                      );
                    }}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>

          {/* Expandable Candidate Details (.kv) */}
          <Show when={selectedCandidate()}>
            {(cand) => {
              const flagEntries = () =>
                Object.entries(cand().capabilitiesFlags).sort((a, b) => a[0].localeCompare(b[0]));
              const matchingScore = () =>
                normalizedScores().find((s) => s.candidateId === cand().id) ?? null;

              return (
                <div class="card__body border-t border-[var(--line-1)] space-y-3">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <h3 class="font-mono font-semibold text-[13.5px] text-[var(--text-1)]">{cand().id}</h3>
                    <div class="flex flex-wrap items-center gap-1.5">
                      <span
                        class={
                          cand().circuit === 'Open'
                            ? 'status status--danger'
                            : cand().circuit === 'HalfOpen'
                              ? 'status status--warn'
                              : 'status status--ok'
                        }
                      >
                        {circuitLabel(cand().circuit)}
                      </span>
                      <span class="chip">{privacyLabel(cand().privacyTier)}</span>
                    </div>
                  </div>

                  <div class="grid grid-cols-1 md:grid-cols-2 gap-5">
                    <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-[13px]">
                      <dt class="text-[var(--text-3)]">Provider</dt>
                      <dd class="font-mono text-[var(--text-1)] m-0">{cand().providerId}</dd>
                      <dt class="text-[var(--text-3)]">Model</dt>
                      <dd class="font-mono text-[var(--text-1)] m-0">{cand().modelId}</dd>
                      <dt class="text-[var(--text-3)]">{isVi() ? 'Ranh giới riêng tư' : 'Privacy boundary'}</dt>
                      <dd class="font-mono text-[var(--text-1)] m-0">{cand().privacyTier}</dd>
                      <dt class="text-[var(--text-3)]">{isVi() ? 'Vùng' : 'Region'}</dt>
                      <dd class="font-mono text-[var(--text-1)] m-0">{cand().region || '—'}</dd>
                      <dt class="text-[var(--text-3)]">{isVi() ? 'Trạng thái quota' : 'Quota state'}</dt>
                      <dd class="font-mono text-[var(--text-1)] m-0">{cand().quotaState}</dd>
                      <dt class="text-[var(--text-3)]">{isVi() ? 'Còn lại' : 'Remaining'}</dt>
                      <dd class="tabular-nums text-[var(--text-1)] m-0">
                        {cand().remainingTokens !== null
                          ? `${cand().remainingTokens?.toLocaleString()} tokens`
                          : isVi()
                            ? 'Không có giá trị'
                            : 'No value'}
                      </dd>
                      <dt class="text-[var(--text-3)]">{isVi() ? 'Dự phòng' : 'Reserve'}</dt>
                      <dd class="tabular-nums text-[var(--text-1)] m-0">
                        {cand().reserveTokens !== null ? `${cand().reserveTokens?.toLocaleString()} tokens` : '—'}
                      </dd>
                    </dl>

                    <div class="space-y-3">
                      <div class="space-y-1.5">
                        <div class="text-[12px] font-semibold text-[var(--text-3)]">
                          {isVi() ? 'Năng lực' : 'Capabilities'}
                        </div>
                        <div class="flex flex-wrap gap-1.5">
                          <Show
                            when={cand().capabilities.length > 0}
                            fallback={<span class="text-[12.5px] text-[var(--text-3)]">—</span>}
                          >
                            <For each={cand().capabilities}>
                              {(cap) => <span class="chip chip--mono">{cap}</span>}
                            </For>
                          </Show>
                        </div>
                      </div>

                      <div class="space-y-1.5">
                        <div class="text-[12px] font-semibold text-[var(--text-3)]">
                          {isVi() ? 'Cờ năng lực' : 'Capability flags'}
                        </div>
                        <div class="flex flex-wrap gap-1.5">
                          <Show
                            when={flagEntries().length > 0}
                            fallback={<span class="text-[12.5px] text-[var(--text-3)]">—</span>}
                          >
                            <For each={flagEntries()}>
                              {([flagName, enabled]) => (
                                <span
                                  class="chip chip--mono"
                                  style={{ color: enabled ? 'var(--text-2)' : 'var(--text-3)' }}
                                >
                                  {enabled ? '✓' : '×'} {flagName}
                                </span>
                              )}
                            </For>
                          </Show>
                        </div>
                      </div>

                      <div class="space-y-1">
                        <div class="text-[12px] font-semibold text-[var(--text-3)]">
                          {isVi() ? 'Điểm gần nhất' : 'Latest score'}
                        </div>
                        <Show
                          when={matchingScore()}
                          fallback={
                            <span class="text-[12.5px] text-[var(--text-3)]">
                              {isVi()
                                ? 'Chưa có điểm trong phiên giao diện này.'
                                : 'No score in this UI session yet.'}
                            </span>
                          }
                        >
                          {(sc) => (
                            <Show
                              when={sc().eligible}
                              fallback={
                                <span class="text-[12.5px] text-[var(--danger)]">
                                  {isVi() ? 'Bị loại' : 'Rejected'}:{' '}
                                  <span class="font-mono">{sc().rejectedReason || '—'}</span>
                                </span>
                              }
                            >
                              <span class="text-[13px] tabular-nums text-[var(--text-1)]">
                                {sc().total} / 100{' '}
                                <span class="text-[var(--text-3)]">
                                  · {isVi() ? 'điểm thô' : 'raw score'} {sc().rawTotal.toFixed(1)}
                                </span>
                              </span>
                            </Show>
                          )}
                        </Show>
                      </div>
                    </div>
                  </div>
                </div>
              );
            }}
          </Show>
        </div>

        {/* 3. PR#1 Scores Stackbar Card */}
        <div
          class="card"
          role="region"
          aria-label={
            isVi()
              ? 'Điểm của lần định tuyến gần nhất trong phiên này'
              : 'Scores of the latest decision in this session'
          }
        >
          <div class="card__header">
            <h2 class="card__title">
              {isVi()
                ? 'Điểm của lần định tuyến gần nhất trong phiên này'
                : 'Scores of the latest decision in this session'}
            </h2>
            <Show when={decisionReceipt()}>
              {(rcpt) => (
                <div class="flex items-center gap-2">
                  <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                    {decisionKind() === 'sim'
                      ? isVi()
                        ? 'mô phỏng'
                        : 'simulation'
                      : decisionKind() === 'trip'
                        ? isVi()
                          ? 'ngắt circuit'
                          : 'circuit trip'
                        : isVi()
                          ? 'khôi phục circuit'
                          : 'circuit reset'}
                    <Show when={decisionAt() > 0}>
                      {' · '}
                      {new Date(decisionAt()).toLocaleTimeString([], {
                        hour: '2-digit',
                        minute: '2-digit',
                        second: '2-digit',
                        hour12: false,
                      })}
                    </Show>
                  </span>
                  <Show when={rcpt().receiptId}>
                    <span class="chip chip--mono">{String(rcpt().receiptId)}</span>
                  </Show>
                </div>
              )}
            </Show>
          </div>

          <Show
            when={normalizedScores().length > 0}
            fallback={
              <div class="py-8 px-6 text-center space-y-1">
                <p class="text-[14px] font-semibold text-[var(--text-1)]">
                  {isVi()
                    ? 'Chưa có lần định tuyến nào trong phiên này'
                    : 'No routing decision in this session yet'}
                </p>
                <p class="text-[12.5px] text-[var(--text-3)] max-w-[54ch] mx-auto">
                  {isVi()
                    ? 'Điểm chỉ hiện sau khi bạn chạy mô phỏng (hoặc ngắt/khôi phục một circuit). Trang không tự chạy định tuyến.'
                    : 'Scores appear after you run a simulation (or trip/reset a circuit). The page never routes on its own.'}
                </p>
              </div>
            }
          >
            <div class="card__body space-y-4">
              {/* Warm Amber Legend */}
              <div class="flex flex-wrap gap-x-4 gap-y-1.5 text-[12px] text-[var(--text-2)]">
                <For each={SCORE_KEYS}>
                  {(sk) => (
                    <span class="inline-flex items-center gap-1.5">
                      <span class={`inline-block w-2 h-2 rounded-[2px] ${sk.cls}`} />
                      <span>{isVi() ? sk.labelVi : sk.labelEn}</span>
                    </span>
                  )}
                </For>
              </div>

              <div class="space-y-3">
                <For each={normalizedScores()}>
                  {(row) => (
                    <div class="space-y-1.5">
                      <div class="flex items-center justify-between gap-2 text-[13px]">
                        <span class="inline-flex items-center gap-2 min-w-0">
                          <span class="font-mono truncate text-[var(--text-1)]">{row.candidateId}</span>
                          <Show when={row.candidateId === selectedRouteId()}>
                            <span class="status status--accent">
                              <Check class="w-3 h-3" />
                              <span>{isVi() ? 'Được chọn' : 'Selected'}</span>
                            </span>
                          </Show>
                        </span>
                        <span class="tabular-nums font-semibold text-[var(--text-1)] shrink-0">
                          {row.eligible ? `${row.total} / 100` : isVi() ? 'Bị loại' : 'Rejected'}
                          <Show when={row.eligible && row.bps > 10000}>
                            <span class="text-[12px] font-normal text-[var(--text-3)]">
                              {' '}
                              · {isVi() ? 'điểm thô' : 'raw score'} {row.rawTotal.toFixed(1)}
                            </span>
                          </Show>
                        </span>
                      </div>

                      <div class="stackbar" role="img" aria-label={row.candidateId}>
                        <For each={row.segments}>
                          {(seg) => <span class={seg.cls} style={{ width: `${seg.pct}%` }} />}
                        </For>
                      </div>

                      <Show when={!row.eligible && row.rejectedReason}>
                        <div class="text-[12px] text-[var(--danger)]">
                          {isVi() ? 'Bị loại' : 'Rejected'}:{' '}
                          <span class="font-mono">{row.rejectedReason}</span>
                        </div>
                      </Show>
                    </div>
                  )}
                </For>
              </div>
            </div>
          </Show>
        </div>

        {/* 4. PR#1 Receipt Log Card */}
        <div class="card" role="region" aria-label={isVi() ? 'Nhật ký receipt' : 'Receipt log'}>
          <div class="card__header">
            <h2 class="card__title">{isVi() ? 'Nhật ký receipt' : 'Receipt log'}</h2>
            <span class="text-[12px] text-[var(--text-3)]">
              {isVi() ? '10 gần nhất · từ /api/router/state' : 'Latest 10 · from /api/router/state'}
            </span>
          </div>

          <Show
            when={recentReceipts().length > 0}
            fallback={
              <div class="py-8 px-6 text-center space-y-1">
                <p class="text-[14px] font-semibold text-[var(--text-1)]">
                  {isVi() ? 'Chưa có receipt nào' : 'No receipts yet'}
                </p>
                <p class="text-[12.5px] text-[var(--text-3)]">
                  {isVi()
                    ? 'Receipt xuất hiện sau mỗi lần server định tuyến.'
                    : 'Receipts appear after each routing decision on the server.'}
                </p>
              </div>
            }
          >
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th scope="col">Receipt</th>
                    <th scope="col">{isVi() ? 'Thời gian' : 'Time'}</th>
                    <th scope="col">{isVi() ? 'Tuyến được chọn' : 'Selected route'}</th>
                    <th scope="col">{isVi() ? 'Chính sách' : 'Policy'}</th>
                    <th scope="col" class="text-right tabular-nums">
                      {isVi() ? 'Giữ chỗ' : 'Reserved'}
                    </th>
                    <th scope="col">Policy hash</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={recentReceipts()}>
                    {(r) => {
                      const rid = String(r.receiptId ?? r.receipt_id ?? r.id ?? 'rcpt');
                      const hash = String(r.policyHash ?? r.policy_hash ?? '');
                      const decidedAt = Number(r.decidedAt ?? r.decided_at ?? 0);
                      const reserved = r.reservedTokens ?? r.reserved_tokens;
                      return (
                        <tr>
                          <td class="font-mono text-[12.5px]">{rid}</td>
                          <td class="tabular-nums text-[var(--text-3)]">
                            {decidedAt > 0
                              ? new Date(decidedAt).toLocaleTimeString([], {
                                  hour: '2-digit',
                                  minute: '2-digit',
                                  second: '2-digit',
                                  hour12: false,
                                })
                              : '—'}
                          </td>
                          <td class="font-mono text-[12.5px]">
                            {String(r.selectedRoute ?? r.selected_route ?? r.selectedCandidateId ?? '—')}
                          </td>
                          <td class="font-mono text-[12px] text-[var(--text-2)]">
                            {String(r.policyClass ?? r.policy_class ?? r.taskClass ?? '—')}
                          </td>
                          <td class="text-right tabular-nums">
                            {reserved !== undefined && reserved !== null && Number.isFinite(Number(reserved))
                              ? Number(reserved).toLocaleString()
                              : '—'}
                          </td>
                          <td>
                            <span class="inline-flex items-center gap-1">
                              <span class="font-mono text-[12px] text-[var(--text-3)]" title={hash}>
                                {shortHash(hash)}
                              </span>
                              <Show when={hash}>
                                <button
                                  type="button"
                                  class="btn btn--ghost btn--icon btn--sm"
                                  title={isVi() ? 'Sao chép policy hash' : 'Copy policy hash'}
                                  onClick={() => void copyToClipboard(hash, 'policy hash')}
                                >
                                  <Copy class="w-3 h-3" />
                                </button>
                              </Show>
                            </span>
                          </td>
                        </tr>
                      );
                    }}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </div>

        {/* 5. Smart Alerts Card (Preserved from SUB) */}
        <Show when={smartAlerts.length > 0}>
          <div class="card">
            <div class="card__header">
              <h2 class="card__title">{isVi() ? 'Cảnh báo thông minh' : 'Smart Alerts'}</h2>
              <span class="chip tabular-nums">{smartAlerts.length} active</span>
            </div>
            <div class="divide-y divide-[var(--line-1)]">
              <For each={smartAlerts}>
                {(al) => (
                  <div class="p-4 flex items-start justify-between gap-4">
                    <div class="space-y-1 min-w-0">
                      <div class="flex items-center gap-2">
                        <span
                          class={
                            al.severity === 'critical'
                              ? 'status status--danger'
                              : al.severity === 'warning'
                                ? 'status status--warn'
                                : 'status status--info'
                          }
                        >
                          <ShieldAlert class="w-3 h-3" />
                          <span>{al.severity}</span>
                        </span>
                        <span class="text-[13.5px] font-semibold text-[var(--text-1)] truncate">
                          {al.title}
                        </span>
                      </div>
                      <p class="text-[12.5px] text-[var(--text-2)]">{al.detail}</p>
                    </div>
                    <button
                      type="button"
                      class="btn btn--sm shrink-0"
                      disabled={ackBusyId() === al.id}
                      onClick={() => void handleAckAlert(al.id)}
                    >
                      {ackBusyId() === al.id
                        ? isVi()
                          ? 'Đang xác nhận…'
                          : 'Acking…'
                        : isVi()
                          ? 'Xác nhận'
                          : 'Acknowledge'}
                    </button>
                  </div>
                )}
              </For>
            </div>
          </div>
        </Show>
      </section>

      {/* RIGHT 360px PANEL: PR#1 Routing Simulation */}
      <aside
        class="panel w-full xl:w-[360px] shrink-0 xl:overflow-y-auto border-t xl:border-t-0 xl:border-l border-[var(--line-1)]"
        aria-label={isVi() ? 'Mô phỏng định tuyến' : 'Routing simulation'}
      >
        <div class="panel__header">
          <h2 class="text-[14px] font-semibold text-[var(--text-1)]">
            {isVi() ? 'Mô phỏng định tuyến' : 'Routing simulation'}
          </h2>
        </div>

        <form class="panel__section" onSubmit={(e) => void handleSimulate(e)} novalidate>
          {/* Task class */}
          <div class="flex flex-col gap-1.5">
            <label class="text-[13px] font-medium text-[var(--text-1)]" for="pr1-routing-task">
              {isVi() ? 'Loại tác vụ' : 'Task class'}
            </label>
            <select
              id="pr1-routing-task"
              value={taskClass()}
              onChange={(e) => setTaskClass(e.currentTarget.value)}
              class="select"
            >
              <For each={TASK_CLASSES}>
                {(tc) => <option value={tc.id}>{isVi() ? tc.labelVi : tc.labelEn}</option>}
              </For>
            </select>
          </div>

          {/* Estimated tokens + amber range slider */}
          <div class="flex flex-col gap-1.5">
            <label class="text-[13px] font-medium text-[var(--text-1)]" for="pr1-routing-tokens">
              {isVi() ? 'Token ước tính' : 'Estimated tokens'}
            </label>
            <div class="grid grid-cols-[112px_minmax(0,1fr)] items-center gap-3">
              <input
                id="pr1-routing-tokens"
                type="number"
                min={MIN_TOKENS}
                max={MAX_TOKENS}
                step={1}
                value={tokensEst()}
                onInput={(e) => setTokensEst(clampTokens(Number(e.currentTarget.value)))}
                class="input tabular-nums"
              />
              <input
                type="range"
                min={MIN_TOKENS}
                max={MAX_TOKENS}
                step={RANGE_STEP}
                value={tokensEst()}
                aria-label={isVi() ? 'Token ước tính (thanh trượt)' : 'Estimated tokens (slider)'}
                onInput={(e) => setTokensEst(clampTokens(Number(e.currentTarget.value)))}
                class="range"
              />
            </div>
            <span class="text-[12px] text-[var(--text-3)]">
              {isVi() ? 'Từ 64 đến 120.000 token' : 'From 64 to 120,000 tokens'}
            </span>
          </div>

          {/* Privacy boundary segmented control */}
          <div class="flex flex-col gap-1.5">
            <span class="text-[13px] font-medium text-[var(--text-1)]">
              {isVi() ? 'Ranh giới riêng tư' : 'Privacy boundary'}
            </span>
            <div
              class="seg flex-wrap"
              role="radiogroup"
              aria-label={isVi() ? 'Ranh giới riêng tư' : 'Privacy boundary'}
            >
              <For each={PRIVACY_TIERS}>
                {(tier) => (
                  <button
                    type="button"
                    role="radio"
                    aria-checked={privacyBoundary() === tier.id}
                    class="seg__item"
                    onClick={() => setPrivacyBoundary(tier.id)}
                  >
                    {isVi() ? tier.labelVi : tier.labelEn}
                  </button>
                )}
              </For>
            </div>
          </div>

          {/* Require streaming switch */}
          <div class="flex items-center gap-3 pt-1">
            <button
              type="button"
              role="switch"
              aria-checked={streaming()}
              aria-label={isVi() ? 'Yêu cầu streaming' : 'Require streaming'}
              onClick={() => setStreaming((v) => !v)}
              class="om-switch"
            >
              <span class="om-switch-thumb" />
            </button>
            <span
              class="text-[13px] text-[var(--text-1)] cursor-pointer select-none"
              onClick={() => setStreaming((v) => !v)}
            >
              {isVi() ? 'Yêu cầu streaming' : 'Require streaming'}
            </span>
          </div>

          {/* Warm amber warning banner */}
          <div class="banner banner--warn">
            <AlertTriangle class="w-4 h-4 text-[var(--warn)] shrink-0 mt-0.5" />
            <div class="flex-1 min-w-0 text-[12.5px] text-[var(--text-2)]">
              {isVi()
                ? 'Mô phỏng chỉ tính điểm định tuyến và không giữ token hay slot đồng thời trên server.'
                : 'Simulation only scores the route and does not reserve tokens or a concurrency slot on the server.'}
            </div>
          </div>

          {/* Full-width PR#1 warm amber CTA */}
          <button
            type="submit"
            data-testid="router-simulate-btn"
            disabled={busy()}
            class="btn btn--primary btn--block"
          >
            <Play class="w-3.5 h-3.5" />
            <span>
              {busy()
                ? isVi()
                  ? 'Đang chạy…'
                  : 'Running…'
                : isVi()
                  ? 'Chạy mô phỏng'
                  : 'Run simulation'}
            </span>
          </button>
        </form>

        {/* Simulation Result Section */}
        <div class="panel__section">
          <Show
            when={routeDecision()}
            fallback={
              <p class="text-[13px] text-[var(--text-3)] m-0">
                {isVi()
                  ? 'Chưa chạy mô phỏng nào. Kết quả sẽ hiện ở đây.'
                  : 'No simulation yet. The result will appear here.'}
              </p>
            }
          >
            {(dec) => {
              const rcpt = () => decisionReceipt() ?? {};
              const statusStr = () => String(dec().status ?? rcpt().status ?? 'SIMULATED_DETERMINISTIC');
              const isFenced = () => dec().ok === false || statusStr().startsWith('FENCED');

              return (
                <div class="space-y-3">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class={isFenced() ? 'status status--danger' : 'status status--ok'}>
                      <Show when={!isFenced()} fallback={<XCircle class="w-3 h-3" />}>
                        <CheckCircle2 class="w-3 h-3" />
                      </Show>
                      <span>{statusStr()}</span>
                    </span>
                    <Show when={decisionAt() > 0}>
                      <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                        {new Date(decisionAt()).toLocaleTimeString([], {
                          hour: '2-digit',
                          minute: '2-digit',
                          second: '2-digit',
                          hour12: false,
                        })}
                      </span>
                    </Show>
                  </div>

                  <div class="flex flex-col gap-0.5">
                    <span class="text-[12px] text-[var(--text-3)]">
                      {isVi() ? 'Tuyến được chọn' : 'Selected route'}
                    </span>
                    <Show
                      when={selectedRouteId()}
                      fallback={
                        <span class="text-[13px] text-[var(--danger)]">
                          {isVi()
                            ? 'Không có tuyến nào được chọn (mọi tuyến bị chặn)'
                            : 'No route selected (every route is fenced)'}
                        </span>
                      }
                    >
                      <span class="font-mono font-semibold text-[13px] text-[var(--text-1)] break-all">
                        {selectedRouteId()}
                      </span>
                    </Show>
                  </div>

                  <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-[12.5px]">
                    <dt class="text-[var(--text-3)]">Receipt</dt>
                    <dd class="font-mono text-[var(--text-1)] m-0 truncate">
                      {String(rcpt().receiptId ?? rcpt().receipt_id ?? '—')}
                    </dd>
                    <dt class="text-[var(--text-3)]">{isVi() ? 'Chính sách' : 'Policy'}</dt>
                    <dd class="font-mono text-[var(--text-1)] m-0 truncate">
                      {String(rcpt().policyClass ?? rcpt().policy_class ?? taskClass())}
                    </dd>
                    <dt class="text-[var(--text-3)]">Policy hash</dt>
                    <dd class="font-mono text-[12px] text-[var(--text-1)] m-0 flex items-center gap-1">
                      <span class="truncate">{shortHash(rcpt().policyHash ?? rcpt().policy_hash)}</span>
                      <Show when={rcpt().policyHash ?? rcpt().policy_hash}>
                        <button
                          type="button"
                          class="btn btn--ghost btn--icon btn--sm"
                          onClick={() =>
                            void copyToClipboard(
                              String(rcpt().policyHash ?? rcpt().policy_hash),
                              'policy hash',
                            )
                          }
                        >
                          <Copy class="w-3 h-3" />
                        </button>
                      </Show>
                    </dd>
                    <dt class="text-[var(--text-3)]">{isVi() ? 'Giữ chỗ' : 'Reserved'}</dt>
                    <dd class="tabular-nums text-[var(--text-1)] m-0">
                      {rcpt().reservedTokens !== undefined && rcpt().reservedTokens !== null
                        ? `${Number(rcpt().reservedTokens).toLocaleString()} tokens`
                        : '0 tokens'}
                    </dd>
                    <dt class="text-[var(--text-3)]">{isVi() ? 'Bí mật lộ ra' : 'Secrets exposed'}</dt>
                    <dd class="tabular-nums text-[var(--text-1)] m-0">
                      {String(rcpt().secretsExposed ?? rcpt().secrets_exposed ?? 0)}
                    </dd>
                  </dl>

                  <StructuredPayloadView
                    title={isVi() ? 'JSON receipt' : 'Receipt JSON'}
                    data={maskJson(dec(), privacyMask())}
                    compact
                  />
                </div>
              );
            }}
          </Show>
        </div>
      </aside>
    </div>
  );
}
