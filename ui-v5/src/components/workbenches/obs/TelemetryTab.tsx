import { For, Show, createEffect, createMemo, createSignal, onMount } from 'solid-js';
import { api } from '@/api/client';
import { type ObservatorySummaryResponse, type TrendBucket, studioV5 } from '@/lib/studio';
import { privacyMask } from '@/state/studio';
import type { TelemetryRequestRow, TelemetryWindow } from '@/types';
import { maskText } from '@/utils/privacy';
import { computeDistribution, formatCost6, formatMs } from '@/utils/stats';

const WINDOWS: Array<{ id: TelemetryWindow; label: string }> = [
  { id: '1h', label: '1h' },
  { id: '24h', label: '24h' },
  { id: '7d', label: '7d' },
  { id: 'all', label: 'all' },
];

function fmtCompact(n: number): string {
  if (!Number.isFinite(n)) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return Math.round(n).toLocaleString();
}

function normalizeRow(raw: Record<string, unknown>, idx: number): TelemetryRequestRow {
  const dur = Number(raw.durationMs ?? raw.duration_ms ?? 0);
  const outTok = Number(raw.outputTokens ?? raw.output_tokens ?? 0);
  const ttftRaw = raw.ttftMs ?? raw.ttft_ms;
  const ttft = ttftRaw !== undefined && ttftRaw !== null ? Number(ttftRaw) : null;
  const decodeMs = Math.max(1, dur - (ttft ?? 0));
  const tpotRaw = raw.tpotMs ?? raw.tpot_ms;
  const tpot = tpotRaw !== undefined && tpotRaw !== null ? Number(tpotRaw) : outTok > 0 ? decodeMs / outTok : null;
  const activeTps = Number(
    raw.activeDecodeTps ??
      raw.active_decode_tps ??
      raw.tokensPerSecond ??
      raw.tokens_per_second ??
      (outTok > 0 ? (outTok * 1000) / decodeMs : 0),
  );
  const e2eTps = Number(raw.e2eTps ?? raw.e2e_tps ?? (dur > 0 && outTok > 0 ? (outTok * 1000) / dur : activeTps));
  return {
    traceId: String(raw.traceId ?? raw.trace_id ?? `trc-${idx}`),
    reqId: String(raw.reqId ?? raw.req_id ?? raw.traceId ?? `req-${idx}`),
    sessionId: String(raw.sessionId ?? raw.session_id ?? 'default'),
    workspace: raw.workspace ? String(raw.workspace) : undefined,
    gitBranch: raw.gitBranch ? String(raw.gitBranch) : undefined,
    role: String(raw.role ?? raw.surface ?? 'main'),
    providerId: String(raw.providerId ?? raw.provider ?? raw.provider_id ?? 'omnia'),
    modelId: String(raw.modelId ?? raw.model ?? raw.model_id ?? 'unknown'),
    wireDialect: String(raw.wireDialect ?? raw.wire_dialect ?? 'auto'),
    reasoningEffort: String(raw.reasoningEffort ?? raw.effort ?? 'max'),
    status: String(raw.status ?? (raw.isError || raw.is_error ? 'error' : 'ok')),
    ttftMs: ttft,
    tpotMs: tpot,
    durationMs: dur,
    activeDecodeTps: activeTps,
    e2eTps,
    stallRetries: Number(raw.stallRetries ?? raw.retries ?? 0),
    hedgeWins: Number(raw.hedgeWins ?? raw.hedge_wins ?? 0),
    inputTokens: Number(raw.inputTokens ?? raw.input_tokens ?? 0),
    outputTokens: outTok,
    reasoningTokens: Number(raw.reasoningTokens ?? raw.reasoning_tokens ?? 0),
    cacheReadTokens: Number(raw.cacheReadTokens ?? raw.cache_read_tokens ?? 0),
    cacheWriteTokens: Number(raw.cacheWriteTokens ?? raw.cache_write_tokens ?? 0),
    prefixHash: raw.prefixHash ? String(raw.prefixHash) : undefined,
    cacheBustReason: raw.cacheBustReason ? String(raw.cacheBustReason) : undefined,
    contextWindowFillPct: raw.contextWindowFillPct !== undefined ? Number(raw.contextWindowFillPct) : undefined,
    costUsd: Number(raw.costUsd ?? raw.cost_usd ?? 0),
    kvSavingsUsd: Number(raw.kvSavingsUsd ?? raw.kv_savings_usd ?? 0),
    isError: Boolean(raw.isError ?? raw.is_error),
    isOutlier: Boolean(raw.isOutlier ?? raw.is_outlier),
    errorNote: raw.errorNote ? String(raw.errorNote) : undefined,
    recordedAtMs: Number(raw.recordedAtMs ?? raw.recorded_at_ms ?? Date.now()),
  };
}

export function TelemetryTab(props: { refreshSeq: number }) {
  const [windowSel, setWindowSel] = createSignal<TelemetryWindow>('24h');
  const [modelFilter, setModelFilter] = createSignal('');
  const [outliersOnly, setOutliersOnly] = createSignal(false);
  const [summary, setSummary] = createSignal<Record<string, unknown> | null>(null);
  const [obsSummary, setObsSummary] = createSignal<ObservatorySummaryResponse | null>(null);
  const [rows, setRows] = createSignal<TelemetryRequestRow[]>([]);
  const [loading, setLoading] = createSignal(false);
  const [note, setNote] = createSignal('');

  const loadTelemetry = async () => {
    setLoading(true);
    const params = {
      window: windowSel(),
      model: modelFilter() || undefined,
      privacyMask: privacyMask(),
    };
    const [sumRes, reqRes, obsRes] = await Promise.all([
      api.getTelemetrySummary(params),
      api.getTelemetryRequests({ ...params, limit: 100 }),
      studioV5.getObservatorySummary({ window: windowSel(), privacyMask: privacyMask() }),
    ]);

    if (sumRes.ok) {
      const inner =
        sumRes.data.summary && typeof sumRes.data.summary === 'object'
          ? (sumRes.data.summary as Record<string, unknown>)
          : sumRes.data;
      setSummary(inner);
      setNote('');
    } else {
      const fb = await api.getSpotlightStats();
      if (fb.ok) {
        const inner =
          fb.data.summary && typeof fb.data.summary === 'object'
            ? (fb.data.summary as Record<string, unknown>)
            : fb.data;
        setSummary(inner);
        setNote('');
      } else {
        setNote(`Telemetry unavailable (${sumRes.error.code}): ${sumRes.error.message}`);
      }
    }

    if (obsRes.ok) {
      setObsSummary(obsRes.data);
    }

    if (reqRes.ok) {
      const list = (reqRes.data.requests ?? reqRes.data.traces ?? reqRes.data.items) as
        | Array<Record<string, unknown>>
        | undefined;
      if (Array.isArray(list)) setRows(list.map(normalizeRow));
    } else {
      const trFb = await api.getTraces();
      if (trFb.ok) {
        const list = (trFb.data.traces ?? trFb.data.recentTraces ?? []) as Array<Record<string, unknown>>;
        setRows(list.map(normalizeRow));
      }
    }
    setLoading(false);
  };

  onMount(() => void loadTelemetry());

  createEffect(() => {
    props.refreshSeq;
    windowSel();
    privacyMask();
    void loadTelemetry();
  });

  const uniqueModels = createMemo(() =>
    Array.from(new Set(rows().map((r) => r.modelId).filter(Boolean))).sort(),
  );

  const filteredRows = createMemo(() => {
    const m = modelFilter();
    const outOnly = outliersOnly();
    return rows().filter((r) => {
      if (m && r.modelId !== m) return false;
      if (outOnly && !r.isOutlier && !r.isError) return false;
      return true;
    });
  });

  const totals = createMemo(() => {
    const s = summary() ?? {};
    const list = filteredRows();
    const sumInput = list.reduce((a, r) => a + r.inputTokens, 0);
    const sumOutput = list.reduce((a, r) => a + r.outputTokens, 0);
    const sumCacheRead = list.reduce((a, r) => a + r.cacheReadTokens, 0);
    const sumCacheWrite = list.reduce((a, r) => a + r.cacheWriteTokens, 0);
    const sumCost = list.reduce((a, r) => a + r.costUsd, 0);
    const sumSavings = list.reduce((a, r) => a + r.kvSavingsUsd, 0);
    const errorCount = list.filter((r) => r.isError).length;

    const reqCount = Number(s.requestCount ?? s.request_count ?? s.totalRequests ?? list.length) || list.length;
    const inputTokens = Number(s.inputTokens ?? s.input_tokens ?? sumInput) || sumInput;
    const outputTokens = Number(s.outputTokens ?? s.output_tokens ?? sumOutput) || sumOutput;
    const cacheRead = Number(s.cacheReadTokens ?? s.cache_read_tokens ?? sumCacheRead) || sumCacheRead;
    const cacheWrite = Number(s.cacheWriteTokens ?? s.cache_write_tokens ?? sumCacheWrite) || sumCacheWrite;
    const totalTokens = inputTokens + outputTokens;
    const kvDenom = inputTokens + cacheRead;
    const kvHitPct = kvDenom > 0 ? (cacheRead / kvDenom) * 100 : 0;

    const durDist = computeDistribution(list.map((r) => r.durationMs).filter((v) => v > 0));
    const ttftDist = computeDistribution(
      list.map((r) => r.ttftMs).filter((v): v is number => v !== null && v >= 0),
    );
    const p50 = Number(s.p50Ms ?? s.p50_ms ?? durDist.p50) || durDist.p50;
    const p95 = Number(s.p95Ms ?? s.p95_ms ?? durDist.p95) || durDist.p95;
    const costUsd = Number(s.totalCostUsd ?? s.total_cost_usd ?? sumCost) || sumCost;
    const savingsUsd = Number(s.kvSavingsUsd ?? s.kv_savings_usd ?? sumSavings) || sumSavings;

    return {
      reqCount,
      errorCount,
      totalTokens,
      inputTokens,
      outputTokens,
      cacheRead,
      cacheWrite,
      kvHitPct,
      p50,
      p95,
      ttftP50: ttftDist.p50,
      costUsd,
      savingsUsd,
    };
  });

  const chartBars = createMemo(() => {
    const obs = obsSummary();
    const rawBuckets: TrendBucket[] =
      (windowSel() === '7d' || windowSel() === 'all'
        ? obs?.trends30d ?? obs?.trends_30d
        : obs?.trends24h ?? obs?.trends_24h) ?? [];

    if (rawBuckets.length > 0) {
      return rawBuckets.slice(-24).map((b, idx) => {
        const tokens = Number(b.totalTokens ?? b.total_tokens ?? b.tokens ?? (b.inputTokens ?? 0) + (b.outputTokens ?? 0));
        const reqs = Number(b.requests ?? 0);
        return {
          label: b.label ?? `#${idx + 1}`,
          value: tokens > 0 ? tokens : reqs,
          tokens,
          reqs,
          isError: Number(b.errors ?? 0) > 0,
        };
      });
    }

    const list = [...filteredRows()].slice(0, 24).reverse();
    return list.map((r, idx) => ({
      label: new Date(r.recordedAtMs).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) || `#${idx + 1}`,
      value: r.inputTokens + r.outputTokens || r.durationMs,
      tokens: r.inputTokens + r.outputTokens,
      reqs: 1,
      isError: r.isError,
    }));
  });

  const maxChartValue = createMemo(() => Math.max(1, ...chartBars().map((b) => b.value)));

  return (
    <div data-testid="obs-telemetry-tab" class="space-y-5">
      {/* Top Controls */}
      <div class="flex flex-wrap items-center justify-between gap-3">
        <p class="text-[13px] text-[var(--text-2)] m-0">
          Token throughput, KV-cache efficiency, and request latency across active sessions.
        </p>

        <div class="flex flex-wrap items-center gap-2">
          <div class="seg" role="group" aria-label="Telemetry time window">
            <For each={WINDOWS}>
              {(w) => (
                <button
                  type="button"
                  class="seg__item"
                  aria-pressed={windowSel() === w.id}
                  onClick={() => setWindowSel(w.id)}
                >
                  {w.label}
                </button>
              )}
            </For>
          </div>
        </div>
      </div>

      <Show when={note()}>
        <div class="banner banner--warn">
          <span>{note()}</span>
        </div>
      </Show>

      {/* 4 PR#1 Summary Cards */}
      <section class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
        <div class="card card--pad space-y-2.5">
          <div class="text-[12px] text-[var(--text-3)]">Requests</div>
          <div class="flex items-baseline gap-2">
            <span class="text-[22px] font-semibold tabular-nums text-[var(--text-1)] leading-none">
              {totals().reqCount.toLocaleString()}
            </span>
            <span class="chip chip--mono">in {windowSel()}</span>
          </div>
          <div class="pt-2 border-t border-[var(--line-1)] space-y-1 text-[12px]">
            <div class="flex justify-between text-[var(--text-2)]">
              <span>Completed</span>
              <span class="tabular-nums text-[var(--text-1)]">
                {Math.max(0, totals().reqCount - totals().errorCount).toLocaleString()}
              </span>
            </div>
            <div class="flex justify-between text-[var(--text-2)]">
              <span>Errors</span>
              <span class="tabular-nums text-[var(--text-1)]">{totals().errorCount.toLocaleString()}</span>
            </div>
          </div>
        </div>

        <div class="card card--pad space-y-2.5">
          <div class="text-[12px] text-[var(--text-3)]">Tokens &amp; KV Cache</div>
          <div class="flex items-baseline gap-2">
            <span class="text-[22px] font-semibold tabular-nums text-[var(--text-1)] leading-none">
              {fmtCompact(totals().totalTokens)}
            </span>
            <span class="status status--accent tabular-nums">
              {totals().kvHitPct.toFixed(0)}% hit
            </span>
          </div>
          <div class="meter">
            <div class="meter__fill meter__fill--accent" style={{ width: `${Math.min(100, Math.max(0, totals().kvHitPct))}%` }} />
          </div>
          <div class="pt-2 border-t border-[var(--line-1)] space-y-1 text-[12px]">
            <div class="flex justify-between text-[var(--text-2)]">
              <span>Input / Output</span>
              <span class="tabular-nums text-[var(--text-1)]">
                {fmtCompact(totals().inputTokens)} / {fmtCompact(totals().outputTokens)}
              </span>
            </div>
            <div class="flex justify-between text-[var(--text-2)]">
              <span>Cache read / write</span>
              <span class="tabular-nums text-[var(--text-1)]">
                {fmtCompact(totals().cacheRead)} / {fmtCompact(totals().cacheWrite)}
              </span>
            </div>
          </div>
        </div>

        <div class="card card--pad space-y-2.5">
          <div class="text-[12px] text-[var(--text-3)]">Latency p50 / p95</div>
          <div class="flex items-baseline gap-2">
            <span class="text-[22px] font-semibold tabular-nums text-[var(--text-1)] leading-none">
              {formatMs(totals().p50)}
            </span>
            <span class="text-[12px] text-[var(--text-3)] tabular-nums">
              p95 {formatMs(totals().p95)}
            </span>
          </div>
          <div class="pt-2 border-t border-[var(--line-1)] space-y-1 text-[12px]">
            <div class="flex justify-between text-[var(--text-2)]">
              <span>TTFT p50</span>
              <span class="tabular-nums text-[var(--text-1)]">{formatMs(totals().ttftP50)}</span>
            </div>
            <div class="flex justify-between text-[var(--text-2)]">
              <span>Sync state</span>
              <span class="status status--ok">{loading() ? 'Refreshing…' : 'Live'}</span>
            </div>
          </div>
        </div>

        <div class="card card--pad space-y-2.5">
          <div class="text-[12px] text-[var(--text-3)]">Est. Cost</div>
          <div class="flex items-baseline gap-2">
            <span class="text-[22px] font-semibold tabular-nums text-[var(--text-1)] leading-none">
              ${totals().costUsd.toFixed(4)}
            </span>
            <span class="text-[12px] text-[var(--text-3)]">USD</span>
          </div>
          <div class="pt-2 border-t border-[var(--line-1)] space-y-1 text-[12px]">
            <div class="flex justify-between text-[var(--text-2)]">
              <span>KV savings</span>
              <span class="tabular-nums text-[var(--ok)]">{formatCost6(totals().savingsUsd)}</span>
            </div>
            <div class="flex justify-between text-[var(--text-2)]">
              <span>Tracked traces</span>
              <span class="tabular-nums text-[var(--text-1)]">{filteredRows().length}</span>
            </div>
          </div>
        </div>
      </section>

      {/* PR#1 Warm Amber Volume Bar Chart Card */}
      <section class="card">
        <div class="card__header">
          <div>
            <h2 class="card__title">Token &amp; Request Volume</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Recent activity across {windowSel()} window
            </p>
          </div>
          <div class="flex items-center gap-4 text-[12px] text-[var(--text-2)]">
            <span class="inline-flex items-center gap-1.5">
              <span class="w-2.5 h-2.5 rounded-[2px] bg-[var(--viz-2)]" />
              <span>Tokens / volume</span>
            </span>
            <span class="inline-flex items-center gap-1.5">
              <span class="w-2.5 h-2.5 rounded-[2px] bg-[var(--viz-5)]" />
              <span>Error</span>
            </span>
          </div>
        </div>

        <div class="card__body">
          <Show
            when={chartBars().length > 0}
            fallback={
              <div class="py-10 text-center text-[13px] text-[var(--text-3)]">
                No telemetry volume samples recorded in this window yet.
              </div>
            }
          >
            <svg
              viewBox="0 0 720 150"
              class="w-full h-40 overflow-visible"
              role="img"
              aria-label="Telemetry volume bar chart"
            >
              <line x1="0" y1="24" x2="720" y2="24" stroke="var(--line-1)" stroke-width="1" />
              <line x1="0" y1="74" x2="720" y2="74" stroke="var(--line-1)" stroke-width="1" />
              <line x1="0" y1="124" x2="720" y2="124" stroke="var(--line-2)" stroke-width="1" />
              <For each={chartBars()}>
                {(bar, idx) => {
                  const count = Math.max(chartBars().length, 1);
                  const slotW = 720 / count;
                  const barW = Math.max(4, Math.min(22, slotW * 0.58));
                  const h = Math.max(3, (bar.value / maxChartValue()) * 100);
                  const x = idx() * slotW + (slotW - barW) / 2;
                  const y = 124 - h;
                  return (
                    <g>
                      <title>{`${bar.label}: ${fmtCompact(bar.tokens)} tokens (${bar.reqs} req)`}</title>
                      <rect
                        x={x}
                        y={y}
                        width={barW}
                        height={h}
                        rx="3"
                        fill={bar.isError ? 'var(--viz-5)' : 'var(--viz-2)'}
                        fill-opacity={bar.isError ? '0.75' : '0.95'}
                      />
                    </g>
                  );
                }}
              </For>
            </svg>
          </Show>
        </div>
      </section>

      {/* PR#1 Recent Traces Card */}
      <section class="card">
        <div class="card__header flex-wrap">
          <h2 class="card__title">Recent Traces</h2>
          <div class="flex flex-wrap items-center gap-2">
            <select
              aria-label="Filter by model"
              value={modelFilter()}
              onChange={(e) => setModelFilter(e.currentTarget.value)}
              class="select w-auto"
            >
              <option value="">All models</option>
              <For each={uniqueModels()}>{(m) => <option value={m}>{m}</option>}</For>
            </select>
            <button
              type="button"
              class="btn btn--sm"
              aria-pressed={outliersOnly()}
              onClick={() => setOutliersOnly((v) => !v)}
            >
              {outliersOnly() ? 'Outliers Only: ON' : 'Outliers Only'}
            </button>
          </div>
        </div>

        <Show
          when={filteredRows().length > 0}
          fallback={
            <div class="py-8 text-center text-[13px] text-[var(--text-3)]">
              No matching request traces in this window.
            </div>
          }
        >
          <div class="table-wrap">
            <table class="pr1-table">
              <thead>
                <tr>
                  <th>Model</th>
                  <th>Role</th>
                  <th class="text-right tabular-nums">TTFT</th>
                  <th class="text-right tabular-nums">Duration</th>
                  <th class="text-right tabular-nums">Tokens</th>
                  <th class="text-right tabular-nums">Cache Read</th>
                  <th class="text-right tabular-nums">Cost</th>
                  <th class="text-right">Status</th>
                </tr>
              </thead>
              <tbody>
                <For each={filteredRows().slice(0, 40)}>
                  {(row) => (
                    <tr>
                      <td class="font-mono text-[12px] text-[var(--text-1)]">
                        {maskText(row.modelId, privacyMask())}
                      </td>
                      <td class="text-[var(--text-2)]">{row.role}</td>
                      <td class="text-right tabular-nums text-[var(--text-2)]">
                        {formatMs(row.ttftMs)}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-1)]">
                        {formatMs(row.durationMs)}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-1)]">
                        {fmtCompact(row.inputTokens + row.outputTokens)}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-2)]">
                        {fmtCompact(row.cacheReadTokens)}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-2)]">
                        {formatCost6(row.costUsd)}
                      </td>
                      <td class="text-right">
                        <span
                          class={
                            row.isError
                              ? 'status status--danger'
                              : row.isOutlier
                                ? 'status status--warn'
                                : 'status status--ok'
                          }
                        >
                          {row.status}
                        </span>
                      </td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        </Show>
      </section>
    </div>
  );
}
