import { For, Show, createEffect, createMemo, createSignal, onMount } from 'solid-js';
import { api } from '@/api/client';
import { privacyMask } from '@/state/studio';
import { formatMs } from '@/utils/stats';

type BenchSection = 'suite_v5' | 'public_9' | 'models_51' | 'effort_5';

const EFFORT_ORDER = ['low', 'medium', 'high', 'xhigh', 'max'];

function extractPassPct(row: Record<string, unknown>): number {
  const direct = row.pass_at_1_pct ?? row.passAt1Pct ?? row.passRatePct ?? row.pass_rate_pct;
  if (direct !== undefined && direct !== null && Number.isFinite(Number(direct))) return Number(direct);
  const ratio = row.passRate ?? row.pass_rate ?? row.pass_at_1 ?? row.passAt1;
  if (ratio !== undefined && ratio !== null && Number.isFinite(Number(ratio))) {
    const n = Number(ratio);
    return n <= 1 ? n * 100 : n;
  }
  const solved = Number(row.solved ?? row.passed ?? 0);
  const runs = Number(row.runs ?? row.total ?? 0);
  return runs > 0 ? (solved / runs) * 100 : 0;
}

export function BenchmarksTab(props: { refreshSeq: number }) {
  const [section, setSection] = createSignal<BenchSection>('suite_v5');
  const [payload, setPayload] = createSignal<Record<string, unknown> | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [note, setNote] = createSignal('');

  const loadScoreboard = async () => {
    setLoading(true);
    const res = await api.getBenchmarks(privacyMask());
    if (res.ok) {
      setPayload(res.data);
      setNote('');
    } else {
      setNote(`Scoreboard unavailable (${res.error.code}): ${res.error.message}`);
    }
    setLoading(false);
  };

  onMount(() => void loadScoreboard());

  createEffect(() => {
    props.refreshSeq;
    privacyMask();
    void loadScoreboard();
  });

  const finalScoreboard = createMemo(() => {
    const p = payload();
    if (!p) return null;
    if (p.finalScoreboard && typeof p.finalScoreboard === 'object') {
      return p.finalScoreboard as Record<string, unknown>;
    }
    if (p.suiteV5 || p.suite_v5 || p.publicSuites || p.public_suites || p.allModels) return p;
    const runs = Array.isArray(p.runs) ? (p.runs as Array<Record<string, unknown>>) : [];
    const hit = runs.find((r) => String(r.file ?? '').includes('final_scoreboard'));
    return (hit?.receipt as Record<string, unknown> | undefined) ?? p;
  });

  const suiteV5Rows = createMemo((): Array<Record<string, unknown>> => {
    const p = payload() ?? {};
    const fs = finalScoreboard() ?? {};
    const sv5 = (p.suiteV5 ?? fs.suiteV5 ?? fs.suite_v5 ?? fs.leaderboard ?? fs.harnesses) as unknown;
    let rows: Array<Record<string, unknown>> = [];
    if (Array.isArray(sv5)) {
      rows = sv5 as Array<Record<string, unknown>>;
    } else if (sv5 && typeof sv5 === 'object') {
      const obj = sv5 as Record<string, unknown>;
      if (Array.isArray(obj.harnesses)) rows = obj.harnesses as Array<Record<string, unknown>>;
      else if (Array.isArray(obj.rows)) rows = obj.rows as Array<Record<string, unknown>>;
      else {
        const src = (obj.harnesses && typeof obj.harnesses === 'object' ? obj.harnesses : obj) as Record<string, unknown>;
        rows = Object.entries(src)
          .filter(([, v]) => v && typeof v === 'object')
          .map(([harness, v]) => ({ harness, ...(v as Record<string, unknown>) }));
      }
    }
    return [...rows].sort((a, b) => extractPassPct(b) - extractPassPct(a));
  });

  const publicSuites = createMemo((): Array<Record<string, unknown>> => {
    const p = payload() ?? {};
    const fs = finalScoreboard() ?? {};
    const ps = (p.publicSuites ?? fs.publicSuites ?? fs.public_suites) as unknown;
    if (Array.isArray(ps)) return ps as Array<Record<string, unknown>>;
    if (ps && typeof ps === 'object') {
      return Object.entries(ps as Record<string, unknown>)
        .filter(([, v]) => v && typeof v === 'object')
        .map(([suite, v]) => ({ suite, ...(v as Record<string, unknown>) }));
    }
    return [];
  });

  const modelsCatalog = createMemo((): Array<Record<string, unknown>> => {
    const p = payload() ?? {};
    const fs = finalScoreboard() ?? {};
    const raw = (p.modelsCatalog ?? p.allModels ?? fs.allModels ?? fs.all_models ?? fs.modelsCatalog) as unknown;
    if (Array.isArray(raw)) return raw as Array<Record<string, unknown>>;
    if (raw && typeof raw === 'object') {
      const obj = raw as Record<string, unknown>;
      if (Array.isArray(obj.models)) return obj.models as Array<Record<string, unknown>>;
      if (Array.isArray(obj.entries)) return obj.entries as Array<Record<string, unknown>>;
    }
    return [];
  });

  const effortSweepRows = createMemo((): Array<Record<string, unknown>> => {
    const p = payload() ?? {};
    const fs = finalScoreboard() ?? {};
    const sw = (p.effortSweep ?? fs.effortSweep ?? fs.effort_sweep) as unknown;
    let rows: Array<Record<string, unknown>> = [];
    if (Array.isArray(sw)) {
      rows = sw as Array<Record<string, unknown>>;
    } else if (sw && typeof sw === 'object') {
      const obj = sw as Record<string, unknown>;
      const nested = (obj.by_effort ?? obj.byEffort ?? obj) as Record<string, unknown>;
      rows = Object.entries(nested)
        .filter(([, v]) => v && typeof v === 'object')
        .map(([effort, v]) => ({ effort, ...(v as Record<string, unknown>) }));
    }
    return [...rows].sort((a, b) => {
      const ia = EFFORT_ORDER.indexOf(String(a.effort ?? a.level ?? '').toLowerCase());
      const ib = EFFORT_ORDER.indexOf(String(b.effort ?? b.level ?? '').toLowerCase());
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    });
  });

  return (
    <div data-testid="obs-benchmarks-tab" class="space-y-5">
      <div class="card">
        <div class="card__header flex-wrap">
          <div>
            <h2 class="card__title">Benchmark Scoreboard</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Live results from <code>/api/benchmarks/scoreboard</code> ({String(payload()?.runCount ?? 0)} receipts
              {loading() ? ' · refreshing…' : ''}).
            </p>
          </div>

          <div class="seg" role="group" aria-label="Benchmark view">
            {(
              [
                { id: 'suite_v5', label: 'Suite v5' },
                { id: 'public_9', label: 'Public Suites' },
                { id: 'models_51', label: 'All-51 Matrix' },
                { id: 'effort_5', label: 'Effort Sweep' },
              ] as const
            ).map((item) => (
              <button
                type="button"
                class="seg__item"
                aria-pressed={section() === item.id}
                onClick={() => setSection(item.id)}
              >
                {item.label}
              </button>
            ))}
          </div>
        </div>

        <Show when={note()}>
          <div class="px-4 py-2.5 border-b border-[var(--line-1)] text-[12.5px] text-[var(--warn)]">
            {note()}
          </div>
        </Show>

        {/* Suite v5 */}
        <Show when={section() === 'suite_v5'}>
          <Show
            when={suiteV5Rows().length > 0}
            fallback={<div class="card__body text-[13px] text-[var(--text-3)]">No Suite v5 leaderboard rows available.</div>}
          >
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th>#</th>
                    <th>Harness</th>
                    <th>Pass@1 Meter</th>
                    <th class="text-right tabular-nums">Pass@1</th>
                    <th class="text-right tabular-nums">Solved / Runs</th>
                    <th class="text-right tabular-nums">Median Latency</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={suiteV5Rows()}>
                    {(row, idx) => {
                      const name = String(row.harness ?? row.name ?? row.id ?? 'harness');
                      const isOmnia = name.toLowerCase().includes('omnia');
                      const pct = extractPassPct(row);
                      return (
                        <tr aria-selected={isOmnia}>
                          <td class="tabular-nums text-[var(--text-3)]">#{idx() + 1}</td>
                          <td class="font-medium text-[var(--text-1)]">
                            <span>{name}</span>
                            <Show when={isOmnia}>
                              <span class="ml-2 status status--accent">leader</span>
                            </Show>
                          </td>
                          <td class="min-w-[140px]">
                            <div class="meter">
                              <div
                                class={isOmnia ? 'meter__fill meter__fill--accent' : 'meter__fill'}
                                style={{ width: `${Math.min(100, Math.max(0, pct))}%` }}
                              />
                            </div>
                          </td>
                          <td class="text-right tabular-nums font-semibold text-[var(--text-1)]">
                            {pct.toFixed(1)}%
                          </td>
                          <td class="text-right tabular-nums text-[var(--text-2)]">
                            {String(row.solved ?? row.passed ?? '—')} / {String(row.runs ?? row.total ?? '—')}
                          </td>
                          <td class="text-right tabular-nums text-[var(--text-2)]">
                            {formatMs(Number(row.medianMs ?? row.median_ms ?? row.latencyMs ?? 0))}
                          </td>
                        </tr>
                      );
                    }}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </Show>

        {/* Public Suites */}
        <Show when={section() === 'public_9'}>
          <Show
            when={publicSuites().length > 0}
            fallback={<div class="card__body text-[13px] text-[var(--text-3)]">No public suite entries available.</div>}
          >
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th>Suite</th>
                    <th>Score Meter</th>
                    <th class="text-right tabular-nums">Pass@1</th>
                    <th class="text-right tabular-nums">Tasks</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={publicSuites()}>
                    {(s) => {
                      const pct = extractPassPct(s);
                      return (
                        <tr>
                          <td class="font-medium text-[var(--text-1)]">
                            {String(s.suite ?? s.name ?? 'Suite')}
                          </td>
                          <td class="min-w-[140px]">
                            <div class="meter">
                              <div
                                class="meter__fill meter__fill--accent"
                                style={{ width: `${Math.min(100, Math.max(0, pct))}%` }}
                              />
                            </div>
                          </td>
                          <td class="text-right tabular-nums font-semibold text-[var(--text-1)]">
                            {pct.toFixed(1)}%
                          </td>
                          <td class="text-right tabular-nums text-[var(--text-2)]">
                            {String(s.solved ?? s.passed ?? '—')} / {String(s.total ?? s.runs ?? '—')}
                          </td>
                        </tr>
                      );
                    }}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </Show>

        {/* All-51 Matrix */}
        <Show when={section() === 'models_51'}>
          <Show
            when={modelsCatalog().length > 0}
            fallback={<div class="card__body text-[13px] text-[var(--text-3)]">No model matrix entries available.</div>}
          >
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th>Model</th>
                    <th>Provider</th>
                    <th>Classification</th>
                    <th class="text-right tabular-nums">Pass@1</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={modelsCatalog()}>
                    {(m) => (
                      <tr>
                        <td class="font-mono text-[12px] text-[var(--text-1)]">
                          {String(m.model ?? m.id ?? m.name ?? 'model')}
                        </td>
                        <td class="text-[var(--text-2)]">{String(m.provider ?? '—')}</td>
                        <td>
                          <span class="chip">{String(m.classification ?? m.status ?? m.tier ?? '—')}</span>
                        </td>
                        <td class="text-right tabular-nums font-semibold text-[var(--text-1)]">
                          {extractPassPct(m).toFixed(1)}%
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </Show>

        {/* Effort Sweep */}
        <Show when={section() === 'effort_5'}>
          <Show
            when={effortSweepRows().length > 0}
            fallback={<div class="card__body text-[13px] text-[var(--text-3)]">No effort sweep entries available.</div>}
          >
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th>Effort</th>
                    <th>Pass@1 Meter</th>
                    <th class="text-right tabular-nums">Pass@1</th>
                    <th class="text-right tabular-nums">Solved / Runs</th>
                    <th class="text-right tabular-nums">Median Latency</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={effortSweepRows()}>
                    {(row) => {
                      const pct = extractPassPct(row);
                      return (
                        <tr>
                          <td class="font-semibold uppercase text-[var(--text-1)]">
                            <span class="chip chip--mono">{String(row.effort ?? row.level ?? 'effort')}</span>
                          </td>
                          <td class="min-w-[140px]">
                            <div class="meter">
                              <div
                                class="meter__fill meter__fill--accent"
                                style={{ width: `${Math.min(100, Math.max(0, pct))}%` }}
                              />
                            </div>
                          </td>
                          <td class="text-right tabular-nums font-semibold text-[var(--text-1)]">
                            {pct.toFixed(1)}%
                          </td>
                          <td class="text-right tabular-nums text-[var(--text-2)]">
                            {String(row.solved ?? row.passed ?? '—')} / {String(row.runs ?? row.total ?? '—')}
                          </td>
                          <td class="text-right tabular-nums text-[var(--text-2)]">
                            {formatMs(Number(row.medianMs ?? row.median_ms ?? 0))}
                          </td>
                        </tr>
                      );
                    }}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </Show>
      </div>
    </div>
  );
}
