import { For, Show, createEffect, createMemo, createSignal, onMount } from 'solid-js';
import { api } from '@/api/client';
import {
  type GlobalRadarRegion,
  type SpeedtestProfile,
  type SpeedtestStreamMode,
  type TracerouteHop,
  studioV5,
} from '@/lib/studio';
import {
  dnsBenchTriggerSeq,
  liveSpeedtestWsEvent,
  privacyMask,
  speedtestTriggerSeq,
} from '@/state/studio';
import type { SpeedtestWaveformPoint } from '@/types';
import { maskSensitiveField, maskText } from '@/utils/privacy';
import { formatMbps, formatMs, sparklinePoints } from '@/utils/stats';

function normalizeWaveformPoint(w: Record<string, unknown>): SpeedtestWaveformPoint {
  const rawRtt = w.loadedRttMs ?? w.loaded_rtt_ms ?? w.rttMs ?? w.rtt_ms;
  return {
    tMs: Number(w.elapsedMs ?? w.elapsed_ms ?? w.tMs ?? w.t_ms ?? 0),
    phase: String(w.phase ?? 'download'),
    mbps: Number(w.mbps ?? 0),
    rttMs: rawRtt !== undefined && rawRtt !== null && Number.isFinite(Number(rawRtt)) ? Number(rawRtt) : undefined,
  };
}

function gradeColorClass(grade: string): string {
  const g = grade.toUpperCase();
  if (g === 'A+' || g === 'A') return 'text-[var(--status-ok)]';
  if (g === 'B') return 'text-[var(--accent-blue)]';
  if (g === 'C') return 'text-[var(--status-warn)]';
  if (g === 'D' || g === 'F') return 'text-[var(--status-err)]';
  return 'text-[var(--ink-secondary)]';
}

export function NetworkLabTab(props: { refreshSeq: number }) {
  const [identity, setIdentity] = createSignal<Record<string, unknown> | null>(null);
  const [dnsReport, setDnsReport] = createSignal<Record<string, unknown> | null>(null);
  const [proxyTls, setProxyTls] = createSignal<Record<string, unknown> | null>(null);
  const [speedtestResult, setSpeedtestResult] = createSignal<Record<string, unknown> | null>(null);
  const [history, setHistory] = createSignal<Array<Record<string, unknown>>>([]);
  const [activeRunId, setActiveRunId] = createSignal<string | null>(null);
  const [runningSpeedtest, setRunningSpeedtest] = createSignal(false);
  const [streamMode, setStreamMode] = createSignal<SpeedtestStreamMode>('multi');
  const [waveform, setWaveform] = createSignal<SpeedtestWaveformPoint[]>([]);
  const [livePhase, setLivePhase] = createSignal('idle');

  const [customDns, setCustomDns] = createSignal('');
  const [customTlsHost, setCustomTlsHost] = createSignal('');
  const [customTlsResult, setCustomTlsResult] = createSignal<Record<string, unknown> | null>(null);
  const [radarRegions, setRadarRegions] = createSignal<GlobalRadarRegion[]>([]);
  const [traceTarget, setTraceTarget] = createSignal('1.1.1.1');
  const [traceResult, setTraceResult] = createSignal<{
    target: string;
    reached: boolean;
    durationMs: number;
    hops: TracerouteHop[];
  } | null>(null);

  const [busyId, setBusyId] = createSignal(false);
  const [busyDns, setBusyDns] = createSignal(false);
  const [busyProxy, setBusyProxy] = createSignal(false);
  const [busyRadar, setBusyRadar] = createSignal(false);
  const [busyTrace, setBusyTrace] = createSignal(false);
  const [note, setNote] = createSignal('');

  let lastSpeedTrigger = speedtestTriggerSeq();
  let lastDnsTrigger = dnsBenchTriggerSeq();

  const loadOverview = async () => {
    const masked = privacyMask();
    const [ovRes, histRes] = await Promise.all([
      studioV5.getNetworkSnapshot({ privacyMask: masked, customDns: customDns() || undefined }),
      api.getSpeedtestHistory(12, masked),
    ]);
    if (ovRes.ok) {
      const d = ovRes.data;
      if (d.identity && typeof d.identity === 'object') setIdentity(d.identity as Record<string, unknown>);
      if (d.dns && typeof d.dns === 'object') setDnsReport(d.dns as Record<string, unknown>);
      if (d.proxyTls && typeof d.proxyTls === 'object') setProxyTls(d.proxyTls as Record<string, unknown>);
      const latest = d.latestSpeedtest ?? d.lastSpeedtest;
      if (latest && typeof latest === 'object') {
        const latestObj = latest as Record<string, unknown>;
        setSpeedtestResult(latestObj);
        if (Array.isArray(latestObj.waveform) && waveform().length === 0) {
          setWaveform((latestObj.waveform as Array<Record<string, unknown>>).map(normalizeWaveformPoint));
        }
      }
      setNote('');
    } else {
      setNote(`Network snapshot unavailable (${ovRes.error.code}): ${ovRes.error.message}`);
    }
    if (histRes.ok) {
      const runs = (histRes.data.runs ?? histRes.data.history ?? []) as Array<Record<string, unknown>>;
      if (Array.isArray(runs)) setHistory(runs);
    }
  };

  const handleRefreshIdentity = async () => {
    setBusyId(true);
    const res = await api.getNetworkIdentity(true, privacyMask());
    if (res.ok) {
      setIdentity((res.data.identity as Record<string, unknown>) ?? res.data);
      setNote('');
    } else {
      setNote(`Identity probe error (${res.error.code}): ${res.error.message}`);
    }
    setBusyId(false);
  };

  const handleRunDns = async () => {
    setBusyDns(true);
    const res = await studioV5.runDnsBenchmark({
      privacyMask: privacyMask(),
      customDns: customDns() || undefined,
    });
    if (res.ok) {
      setDnsReport((res.data.dns as Record<string, unknown>) ?? res.data);
      setNote('');
    } else {
      setNote(`DNS benchmark error (${res.error.code}): ${res.error.message}`);
    }
    setBusyDns(false);
  };

  const handleRefreshProxyTls = async () => {
    setBusyProxy(true);
    const res = await studioV5.probeProxyTls({
      force: true,
      privacyMask: privacyMask(),
    });
    if (res.ok) {
      setProxyTls((res.data.proxyTls as Record<string, unknown>) ?? res.data);
      setNote('');
    } else {
      setNote(`Proxy/TLS probe error (${res.error.code}): ${res.error.message}`);
    }
    setBusyProxy(false);
  };

  const handleCustomTlsProbe = async () => {
    const host = customTlsHost().trim();
    if (!host) return;
    const res = await studioV5.probeCustomTlsHost(host, privacyMask());
    if (res.ok) {
      setCustomTlsResult((res.data.probe ?? res.data.endpoint ?? res.data.tls ?? res.data) as Record<string, unknown>);
      setNote('');
    } else {
      setNote(`TLS probe error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleStartSpeedtest = async (profile: SpeedtestProfile) => {
    if (runningSpeedtest()) return;
    setRunningSpeedtest(true);
    setWaveform([]);
    setLivePhase(`starting (${profile})`);
    const res = await studioV5.startProSpeedtest({
      profile,
      streamMode: streamMode(),
      privacyMask: privacyMask(),
    });
    if (res.ok) {
      const rid = String(res.data.runId ?? res.data.run_id ?? `st-${Date.now()}`);
      setActiveRunId(rid);
      if (res.data.result && typeof res.data.result === 'object') {
        const resultObj = res.data.result as Record<string, unknown>;
        setSpeedtestResult(resultObj);
        if (Array.isArray(resultObj.waveform)) {
          setWaveform((resultObj.waveform as Array<Record<string, unknown>>).map(normalizeWaveformPoint));
        }
        setRunningSpeedtest(false);
        setLivePhase('complete');
        void loadOverview();
      }
    } else {
      setRunningSpeedtest(false);
      setLivePhase('error');
      setNote(`Speedtest error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleCancelSpeedtest = async () => {
    const rid = activeRunId();
    if (!rid) return;
    await api.cancelSpeedtest(rid);
    setRunningSpeedtest(false);
    setLivePhase('cancelled');
  };

  const handleRunRadar = async () => {
    setBusyRadar(true);
    const res = await studioV5.getGlobalLatencyRadar(privacyMask());
    if (res.ok) {
      const list = res.data.regions ?? res.data.probes ?? [];
      setRadarRegions(Array.isArray(list) ? list : []);
      setNote('');
    } else {
      setNote(`Radar error (${res.error.code}): ${res.error.message}`);
    }
    setBusyRadar(false);
  };

  const handleRunTraceroute = async () => {
    const target = traceTarget().trim();
    if (!target) return;
    setBusyTrace(true);
    const res = await studioV5.runBoundedTraceroute(target, 12, privacyMask());
    if (res.ok) {
      setTraceResult({
        target: String(res.data.target ?? target),
        reached: Boolean(res.data.reached ?? false),
        durationMs: Number(res.data.durationMs ?? res.data.duration_ms ?? 0),
        hops: Array.isArray(res.data.hops) ? res.data.hops : [],
      });
      setNote('');
    } else {
      setNote(`Traceroute error (${res.error.code}): ${res.error.message}`);
    }
    setBusyTrace(false);
  };

  onMount(() => void loadOverview());

  createEffect(() => {
    props.refreshSeq;
    privacyMask();
    void loadOverview();
  });

  createEffect(() => {
    const stSeq = speedtestTriggerSeq();
    if (stSeq > lastSpeedTrigger) {
      lastSpeedTrigger = stSeq;
      void handleStartSpeedtest('quick');
    }
  });

  createEffect(() => {
    const dSeq = dnsBenchTriggerSeq();
    if (dSeq > lastDnsTrigger) {
      lastDnsTrigger = dSeq;
      void handleRunDns();
    }
  });

  createEffect(() => {
    const ev = liveSpeedtestWsEvent();
    if (!ev) return;
    const p = ev.payload;
    if (ev.event === 'speedtest_sample' || ev.event === 'speedtest_progress') {
      const phase = String(p.phase ?? 'running');
      setLivePhase(phase);
      const sample = (p.sample && typeof p.sample === 'object' ? p.sample : {}) as Record<string, unknown>;
      const mbps = Number(p.currentMbps ?? sample.mbps ?? p.mbps ?? p.throughputMbps ?? 0);
      const rttRaw = p.currentRttMs ?? sample.loadedRttMs ?? sample.loaded_rtt_ms ?? p.rttMs;
      const rttMs = rttRaw !== undefined && rttRaw !== null ? Number(rttRaw) : undefined;
      setWaveform((prev) => [
        ...prev.slice(-119),
        {
          tMs: Number(sample.elapsedMs ?? sample.elapsed_ms ?? p.elapsedMs ?? p.tMs ?? Date.now()),
          phase,
          mbps,
          rttMs,
        },
      ]);
    } else if (ev.event === 'speedtest_complete') {
      const resObj = (p.result && typeof p.result === 'object' ? p.result : p) as Record<string, unknown>;
      setSpeedtestResult(resObj);
      if (Array.isArray(resObj.waveform)) {
        setWaveform((resObj.waveform as Array<Record<string, unknown>>).map(normalizeWaveformPoint));
      }
      setRunningSpeedtest(false);
      setLivePhase('complete');
      void loadOverview();
    } else if (ev.event === 'speedtest_cancelled') {
      setRunningSpeedtest(false);
      setLivePhase('cancelled');
    }
  });

  const dnsResolvers = createMemo(() => {
    const d = dnsReport();
    const list = d?.resolvers ?? d?.results ?? d?.benchmarks;
    return Array.isArray(list) ? (list as Array<Record<string, unknown>>) : [];
  });

  const tlsEndpoints = createMemo(() => {
    const p = proxyTls();
    const list = p?.endpoints ?? p?.tlsWaterfall ?? p?.waterfall;
    return Array.isArray(list) ? (list as Array<Record<string, unknown>>) : [];
  });

  const speedMetrics = createMemo(() => {
    const s = speedtestResult() ?? {};
    const dl = Number(s.downloadMbps ?? s.download_mbps ?? 0);
    const ul = Number(s.uploadMbps ?? s.upload_mbps ?? 0);
    const idlePing = Number(s.unloadedPingMs ?? s.unloaded_ping_ms ?? s.idleLatencyMs ?? 0);
    const loadedPing = Number(s.loadedPingMs ?? s.loaded_ping_ms ?? s.loadedLatencyMs ?? 0);
    const grade = String(s.bufferbloatGrade ?? s.bufferbloat_grade ?? '—');
    return { dl, ul, idlePing, loadedPing, grade };
  });

  const waveformSvgPoints = createMemo(() =>
    sparklinePoints(
      waveform().map((w) => w.mbps),
      680,
      110,
      6,
    ),
  );

  return (
    <div data-testid="obs-network-tab" class="space-y-5">
      <Show when={note()}>
        <div class="banner banner--warn">{maskText(note(), privacyMask())}</div>
      </Show>

      {/* 1. Identity & Interfaces Card */}
      <section class="card">
        <div class="card__header flex-wrap">
          <div>
            <h2 class="card__title">Identity &amp; Interfaces</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Egress IP, local gateway, active Wi-Fi/Ethernet link, and NAT posture.
            </p>
          </div>
          <button type="button" class="btn btn--sm" disabled={busyId()} onClick={() => void handleRefreshIdentity()}>
            {busyId() ? 'Probing…' : 'Probe Identity'}
          </button>
        </div>

        <div class="card__body grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
          <div class="card card--pad">
            <div class="text-[12px] text-[var(--text-3)]">Public IPv4</div>
            <div class="mt-1 font-mono text-[14px] font-semibold text-[var(--text-1)] tabular-nums">
              {maskSensitiveField(
                String(identity()?.publicIpv4 ?? identity()?.public_ipv4 ?? identity()?.egressIp ?? ''),
                privacyMask(),
              )}
            </div>
          </div>
          <div class="card card--pad">
            <div class="text-[12px] text-[var(--text-3)]">Local / Gateway</div>
            <div class="mt-1 font-mono text-[14px] font-semibold text-[var(--text-1)] tabular-nums">
              {maskSensitiveField(
                String(identity()?.localIp ?? identity()?.local_ip ?? identity()?.gateway ?? ''),
                privacyMask(),
              )}
            </div>
          </div>
          <div class="card card--pad">
            <div class="text-[12px] text-[var(--text-3)]">Wi-Fi SSID</div>
            <div class="mt-1 text-[14px] font-semibold text-[var(--text-1)] truncate">
              {maskSensitiveField(String(identity()?.ssid ?? identity()?.wifiSsid ?? ''), privacyMask())}
            </div>
          </div>
          <div class="card card--pad">
            <div class="text-[12px] text-[var(--text-3)]">ISP / ASN</div>
            <div class="mt-1 text-[14px] font-semibold text-[var(--text-1)] truncate">
              {maskText(String(identity()?.isp ?? identity()?.asn ?? '—'), privacyMask())}
            </div>
          </div>
        </div>
      </section>

      {/* 2. DNS Benchmark Card */}
      <section class="card">
        <div class="card__header flex-wrap">
          <div>
            <h2 class="card__title">DNS Benchmark</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Multi-resolver lookup latency across system and public DoH/UDP resolvers.
            </p>
          </div>
          <div class="flex items-center gap-2">
            <input
              type="text"
              placeholder="Custom DNS IP (optional)"
              value={customDns()}
              onInput={(e) => setCustomDns(e.currentTarget.value)}
              class="input w-48"
            />
            <button type="button" class="btn btn--sm" disabled={busyDns()} onClick={() => void handleRunDns()}>
              {busyDns() ? 'Running…' : 'Run DNS Benchmark'}
            </button>
          </div>
        </div>

        <Show
          when={dnsResolvers().length > 0}
          fallback={
            <div class="card__body text-[13px] text-[var(--text-3)]">
              Run DNS benchmark to compare resolver latency.
            </div>
          }
        >
          <div class="table-wrap">
            <table class="pr1-table">
              <thead>
                <tr>
                  <th>Resolver</th>
                  <th>Endpoint</th>
                  <th class="text-right tabular-nums">p50</th>
                  <th class="text-right tabular-nums">p95</th>
                  <th class="text-right">Status</th>
                </tr>
              </thead>
              <tbody>
                <For each={dnsResolvers()}>
                  {(r) => (
                    <tr>
                      <td class="font-medium text-[var(--text-1)]">
                        {String(r.name ?? r.label ?? r.resolver ?? 'Resolver')}
                      </td>
                      <td class="font-mono text-[12px] text-[var(--text-2)]">
                        {maskText(String(r.ip ?? r.server ?? r.endpoint ?? '—'), privacyMask())}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-1)]">
                        {formatMs(Number(r.p50Ms ?? r.medianMs ?? r.latencyMs ?? 0))}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-2)]">
                        {formatMs(Number(r.p95Ms ?? r.maxMs ?? 0))}
                      </td>
                      <td class="text-right">
                        <span class={r.ok === false ? 'status status--danger' : 'status status--ok'}>
                          {String(r.status ?? (r.ok === false ? 'error' : 'ok'))}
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

      {/* 3. Proxy & TLS Waterfall Card */}
      <section class="card">
        <div class="card__header flex-wrap">
          <div>
            <h2 class="card__title">Proxy &amp; TLS Waterfall</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              System proxy configuration and TLS handshake timing to model &amp; registry endpoints.
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <input
              type="text"
              placeholder="Probe host (e.g. api.github.com)"
              value={customTlsHost()}
              onInput={(e) => setCustomTlsHost(e.currentTarget.value)}
              class="input w-56"
            />
            <button type="button" class="btn btn--sm" onClick={() => void handleCustomTlsProbe()}>
              Probe Host
            </button>
            <button type="button" class="btn btn--sm" disabled={busyProxy()} onClick={() => void handleRefreshProxyTls()}>
              {busyProxy() ? 'Probing…' : 'Refresh Waterfall'}
            </button>
          </div>
        </div>

        <Show when={customTlsResult()}>
          <div class="px-4 py-2.5 border-b border-[var(--line-1)] text-[12.5px] flex flex-wrap gap-4">
            <span class="font-medium text-[var(--text-1)]">
              {maskText(String(customTlsResult()?.host ?? customTlsHost()), privacyMask())}
            </span>
            <span class="tabular-nums text-[var(--text-2)]">
              TLS: {formatMs(Number(customTlsResult()?.tlsMs ?? customTlsResult()?.handshakeMs ?? 0))}
            </span>
            <span class="chip chip--mono">
              {String(customTlsResult()?.protocol ?? customTlsResult()?.tlsVersion ?? 'TLS 1.3')}
            </span>
          </div>
        </Show>

        <Show
          when={tlsEndpoints().length > 0}
          fallback={
            <div class="card__body text-[13px] text-[var(--text-3)]">No TLS waterfall probes recorded yet.</div>
          }
        >
          <div class="table-wrap">
            <table class="pr1-table">
              <thead>
                <tr>
                  <th>Endpoint</th>
                  <th class="text-right tabular-nums">DNS</th>
                  <th class="text-right tabular-nums">TCP</th>
                  <th class="text-right tabular-nums">TLS</th>
                  <th class="text-right tabular-nums">Total</th>
                </tr>
              </thead>
              <tbody>
                <For each={tlsEndpoints().slice(0, 12)}>
                  {(ep) => (
                    <tr>
                      <td class="font-mono text-[12px] text-[var(--text-1)]">
                        {maskText(String(ep.label ?? ep.host ?? ep.url ?? 'endpoint'), privacyMask())}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-2)]">
                        {formatMs(Number(ep.dnsMs ?? ep.dns_ms ?? 0))}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-2)]">
                        {formatMs(Number(ep.tcpMs ?? ep.tcp_ms ?? 0))}
                      </td>
                      <td class="text-right tabular-nums text-[var(--text-2)]">
                        {formatMs(Number(ep.tlsMs ?? ep.tls_ms ?? 0))}
                      </td>
                      <td class="text-right tabular-nums font-semibold text-[var(--text-1)]">
                        {formatMs(Number(ep.totalMs ?? ep.total_ms ?? 0))}
                      </td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        </Show>
      </section>

      {/* 4. Pro Speedtest & Bufferbloat Card */}
      <section class="card">
        <div class="card__header flex-wrap">
          <div>
            <h2 class="card__title">Pro Speedtest &amp; Bufferbloat</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Cancellable multi-stream throughput and loaded latency grading ({livePhase()}).
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <div class="seg">
              <button
                type="button"
                class="seg__item"
                aria-pressed={streamMode() === 'multi'}
                onClick={() => setStreamMode('multi')}
              >
                Multi
              </button>
              <button
                type="button"
                class="seg__item"
                aria-pressed={streamMode() === 'single'}
                onClick={() => setStreamMode('single')}
              >
                Single
              </button>
            </div>
            <button
              type="button"
              data-testid="speedtest-start-btn"
              class="btn btn--primary"
              disabled={runningSpeedtest()}
              onClick={() => void handleStartSpeedtest('quick')}
            >
              {runningSpeedtest() ? 'Testing…' : 'Start Quick'}
            </button>
            <button
              type="button"
              class="btn"
              disabled={runningSpeedtest()}
              onClick={() => void handleStartSpeedtest('standard')}
            >
              Standard
            </button>
            <Show when={runningSpeedtest()}>
              <button
                type="button"
                data-testid="speedtest-stop-btn"
                class="btn btn--danger"
                onClick={() => void handleCancelSpeedtest()}
              >
                Stop
              </button>
            </Show>
          </div>
        </div>

        <div class="card__body space-y-4">
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div class="card card--pad">
              <div class="text-[12px] text-[var(--text-3)]">Download</div>
              <div class="mt-2 text-[22px] font-semibold tabular-nums text-[var(--text-1)] leading-none">
                {speedMetrics().dl > 0 ? `${speedMetrics().dl.toFixed(1)}` : '—'}
                <span class="text-[12.5px] font-normal text-[var(--text-3)] ml-1">Mbps</span>
              </div>
            </div>
            <div class="card card--pad">
              <div class="text-[12px] text-[var(--text-3)]">Upload</div>
              <div class="mt-2 text-[22px] font-semibold tabular-nums text-[var(--text-1)] leading-none">
                {speedMetrics().ul > 0 ? `${speedMetrics().ul.toFixed(1)}` : '—'}
                <span class="text-[12.5px] font-normal text-[var(--text-3)] ml-1">Mbps</span>
              </div>
            </div>
            <div class="card card--pad">
              <div class="text-[12px] text-[var(--text-3)]">Bufferbloat Grade</div>
              <div class="mt-2 flex items-baseline gap-3">
                <span class={`text-[22px] font-semibold leading-none ${gradeColorClass(speedMetrics().grade)}`}>
                  {speedMetrics().grade}
                </span>
                <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                  Idle {formatMs(speedMetrics().idlePing)} / Loaded {formatMs(speedMetrics().loadedPing)}
                </span>
              </div>
            </div>
          </div>

          <Show when={waveform().length > 1}>
            <div class="card card--pad">
              <svg viewBox="0 0 680 110" class="w-full h-28" role="img" aria-label="Speedtest throughput waveform">
                <line x1="0" y1="55" x2="680" y2="55" stroke="var(--line-1)" stroke-dasharray="3 3" />
                <polyline
                  fill="none"
                  stroke="var(--viz-2)"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  points={waveformSvgPoints()}
                />
              </svg>
            </div>
          </Show>

          <Show when={history().length > 0}>
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th>Run</th>
                    <th class="text-right tabular-nums">Download</th>
                    <th class="text-right tabular-nums">Upload</th>
                    <th class="text-right">Grade</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={history().slice(0, 6)}>
                    {(h) => (
                      <tr>
                        <td class="font-mono text-[var(--text-2)]">
                          {String(h.runId ?? h.id ?? 'run')}
                        </td>
                        <td class="text-right tabular-nums text-[var(--text-1)]">
                          {formatMbps(Number(h.downloadMbps ?? h.download_mbps ?? 0))}
                        </td>
                        <td class="text-right tabular-nums text-[var(--text-1)]">
                          {formatMbps(Number(h.uploadMbps ?? h.upload_mbps ?? 0))}
                        </td>
                        <td class={`text-right font-semibold ${gradeColorClass(String(h.bufferbloatGrade ?? '—'))}`}>
                          {String(h.bufferbloatGrade ?? h.bufferbloat_grade ?? '—')}
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </div>
      </section>

      {/* 5. Latency Radar & Traceroute Card */}
      <section class="card">
        <div class="card__header flex-wrap">
          <div>
            <h2 class="card__title">Latency Radar &amp; Traceroute</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Regional RTT probes and bounded 12-hop path inspection.
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <button type="button" class="btn btn--sm" disabled={busyRadar()} onClick={() => void handleRunRadar()}>
              {busyRadar() ? 'Probing…' : 'Probe Global Radar'}
            </button>
            <input
              type="text"
              value={traceTarget()}
              onInput={(e) => setTraceTarget(e.currentTarget.value)}
              placeholder="Target host or IP"
              class="input w-40"
            />
            <button type="button" class="btn btn--sm" disabled={busyTrace()} onClick={() => void handleRunTraceroute()}>
              {busyTrace() ? 'Tracing…' : 'Traceroute'}
            </button>
          </div>
        </div>

        <div class="card__body space-y-4">
          <Show when={radarRegions().length > 0}>
            <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5">
              <For each={radarRegions()}>
                {(reg) => (
                  <div class="card card--pad">
                    <div class="text-[12px] text-[var(--text-3)] truncate">
                      {String(reg.label ?? reg.region ?? reg.id ?? 'Region')}
                    </div>
                    <div class="mt-1 text-[16px] font-semibold tabular-nums text-[var(--text-1)]">
                      {formatMs(reg.rttMs ?? reg.rtt_ms ?? reg.p50Ms ?? reg.p50_ms)}
                    </div>
                  </div>
                )}
              </For>
            </div>
          </Show>

          <Show when={traceResult()}>
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th>Hop</th>
                    <th>Host / IP</th>
                    <th class="text-right tabular-nums">RTT</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={traceResult()?.hops ?? []}>
                    {(hop) => (
                      <tr>
                        <td class="tabular-nums text-[var(--text-3)]">{hop.hop}</td>
                        <td class="font-mono text-[var(--text-1)]">
                          {hop.timedOut
                            ? '* * *'
                            : maskText(String(hop.host ?? hop.ip ?? '—'), privacyMask())}
                        </td>
                        <td class="text-right tabular-nums text-[var(--text-2)]">
                          {hop.timedOut ? 'timeout' : formatMs(hop.rttMs ?? hop.rtt_ms)}
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </div>
      </section>
    </div>
  );
}
