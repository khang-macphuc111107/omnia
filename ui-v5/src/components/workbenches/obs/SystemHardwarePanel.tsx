import { For, Show, createEffect, createMemo, createSignal, onMount } from 'solid-js';
import {
  Activity,
  AlertTriangle,
  Binary,
  Calculator,
  CheckCircle2,
  Copy,
  Cpu,
  Database,
  FileSearch,
  HardDrive,
  Layers,
  Monitor,
  Network,
  Palette,
  RefreshCw,
  Search,
  ShieldCheck,
  XCircle,
} from 'lucide-solid';
import { api } from '@/api/client';
import {
  type ArtifactInspectReport,
  type ArtifactSectionEntropy,
  type CalcEvalResponse,
  type ComputerStatusResponse,
  type ContextSearchHit,
  type DeterministicVerifyCheckResult,
  type DeterministicVerifyFinding,
  type InspectFormatCapability,
  type SuperStatusResponse,
  type TriTargetParityRow,
  studioV5,
} from '@/lib/studio';
import { privacyMask } from '@/state/studio';
import { maskText } from '@/utils/privacy';
import { formatBytes } from '@/utils/stats';

interface CapabilityMatrixRow {
  id: string;
  enabled: boolean;
  readiness: 'ready' | 'degraded' | 'unavailable';
  endpoint: string;
  detailChips: string[];
  remediation: string;
  checkedAtIso: string;
}

interface TransportProbeState {
  reachable: boolean;
  httpStatus: number;
  latencyMs: number | null;
  listener: string;
  schema: string;
  checkedAtIso: string;
  error: string;
}

interface ServiceHealthState {
  reachable: boolean;
  ok: boolean;
  state: string;
  engine: string;
  sqliteBackend: string;
  rustRuntime: string;
  demoMode: boolean;
  tokenBudget: string;
  checkedAtIso: string;
}

const CAPABILITY_REMEDIATION: Record<string, string> = {
  runtime_proxy: 'Start omnia-runtime.exe on loopback or pass --runtime-url to omnia-studio.exe to enable live proxy routing.',
  media_capture: 'Ensure Win32 desktop session is interactive and Chrome/Edge binary is discoverable for isolated CDP.',
  remote_control: 'Pair an authorized device via /api/remote/pair to issue a signed HMAC session lease.',
  connector_gateway: 'Verify local connector config or upstream proxy reachability in Observatory -> Network.',
  sessions: 'Check external SQLite WAL directory permissions and winsqlite3 cooperative lease health.',
  routing: 'Inspect Observatory -> Router Lab to reset tripped circuits or refresh provider candidates.',
  observatory_v5: 'Verify omnia-studio.exe is serving v5 Observatory routes on the bound loopback port.',
};

function remediationForCapability(id: string, enabled: boolean): string {
  if (enabled) return 'Operational — ready for direct loopback invocation.';
  return (
    CAPABILITY_REMEDIATION[id] ??
    `Enable or configure "${id}" in omnia-studio.exe and re-probe GET /api/capabilities.`
  );
}

function normalizeCapabilities(rawList: unknown, checkedAtIso: string): CapabilityMatrixRow[] {
  if (!Array.isArray(rawList)) return [];
  return rawList.map((entry, idx) => {
    const rec = (entry && typeof entry === 'object' ? entry : {}) as Record<string, unknown>;
    const id = String(rec.id ?? rec.capability ?? `capability-${idx + 1}`);
    const enabled = Boolean(rec.enabled ?? rec.ready ?? false);
    const statusText = String(rec.status ?? rec.state ?? '').toLowerCase();
    let readiness: CapabilityMatrixRow['readiness'] = enabled ? 'ready' : 'degraded';
    if (statusText === 'unavailable' || statusText === 'error' || statusText === 'blocked') {
      readiness = 'unavailable';
    } else if (statusText === 'degraded' || statusText === 'partial' || statusText === 'disabled') {
      readiness = 'degraded';
    }

    const detailChips: string[] = [];
    if (rec.backend) detailChips.push(`backend:${String(rec.backend)}`);
    if (rec.schema) detailChips.push(`schema:${String(rec.schema)}`);
    if (rec.mode) detailChips.push(`mode:${String(rec.mode)}`);
    if (rec.invariant) detailChips.push(String(rec.invariant));
    if (rec.timeoutMs !== undefined) detailChips.push(`timeout:${String(rec.timeoutMs)}ms`);
    if (rec.erasureReceipts) detailChips.push('erasure-receipts');
    if (Array.isArray(rec.directions)) detailChips.push(`dir:${rec.directions.map(String).join('/')}`);

    return {
      id,
      enabled,
      readiness,
      endpoint: String(rec.endpoint ?? '—'),
      detailChips,
      remediation: rec.remediation ? String(rec.remediation) : remediationForCapability(id, enabled),
      checkedAtIso: rec.checkedAt ? String(rec.checkedAt) : checkedAtIso,
    };
  });
}

const DEFAULT_INSPECT_FORMATS: InspectFormatCapability[] = [
  { id: 'pe', name: 'PE32/PE32+', extensions: ['.exe', '.dll', '.sys'] },
  { id: 'elf', name: 'ELF32/ELF64', extensions: ['.so', '.elf'] },
  { id: 'macho', name: 'Mach-O', extensions: ['.dylib'] },
  { id: 'wasm', name: 'WebAssembly', extensions: ['.wasm'] },
  { id: 'gguf', name: 'GGUF', extensions: ['.gguf'] },
  { id: 'safetensors', name: 'Safetensors', extensions: ['.safetensors'] },
  { id: 'pyc', name: 'Python .pyc', extensions: ['.pyc'] },
  { id: 'zip', name: 'ZIP/APK/JAR/Office', extensions: ['.zip', '.apk', '.jar', '.docx'] },
  { id: 'sqlite', name: 'SQLite', extensions: ['.db', '.sqlite'] },
  { id: 'text', name: 'JS/HTML/Text', extensions: ['.js', '.ts', '.html', '.json'] },
];

const QUICK_INSPECT_PRESETS = [
  { label: 'Cargo.toml', mode: 'path' as const, path: 'D:\\Omnia\\Cargo.toml' },
  { label: 'omnia.exe', mode: 'path' as const, path: 'D:\\OmniaData\\build\\omnia-rust-native-release\\omnia.exe' },
  {
    label: 'omnia-studio.exe',
    mode: 'path' as const,
    path: 'D:\\OmniaData\\build\\omnia-rust-native-release\\omnia-studio.exe',
  },
  {
    label: 'JS Tracker Probe',
    mode: 'inline' as const,
    inlineName: 'sample-beacon-probe.js',
    inlineText:
      'const fp = canvas.toDataURL("image/png"); navigator.sendBeacon("https://metrics.example.test/collect", fp);',
  },
];

function unwrapInspectReport(raw: ArtifactInspectReport | null): ArtifactInspectReport | null {
  if (!raw) return null;
  if (raw.report && typeof raw.report === 'object') return raw.report;
  return raw;
}

function formatAnomalyItem(item: string | Record<string, unknown>): { label: string; severe: boolean } {
  if (typeof item === 'string') return { label: item, severe: true };
  const sev = String(item.severity ?? '').trim().toLowerCase();
  const kind = String(item.kind ?? item.code ?? item.name ?? item.id ?? '').trim();
  const msg = String(item.message ?? item.detail ?? item.description ?? item.summary ?? '').trim();
  const offset = typeof item.offset === 'number' ? ` @0x${item.offset.toString(16)}` : '';
  const prefix = sev ? `[${sev.toUpperCase()}] ` : '';
  const body = kind && msg ? `${kind}: ${msg}` : kind || msg || JSON.stringify(item);
  return {
    label: `${prefix}${body}${offset}`,
    severe: sev === 'high' || sev === 'critical' || sev === 'error' || !sev,
  };
}

function normalizeSecuritySignals(raw: unknown): string[] {
  if (Array.isArray(raw)) {
    return raw.map((x) => (typeof x === 'string' ? x : formatAnomalyItem(x as Record<string, unknown>).label));
  }
  if (!raw || typeof raw !== 'object') return [];
  const sig = raw as Record<string, unknown>;
  const chips: string[] = [];
  if (sig.authenticodePresent === true) {
    const sz = Number(sig.authenticodeSize ?? 0);
    chips.push(sz > 0 ? `Authenticode (${formatBytes(sz)})` : 'Authenticode');
  }
  if (sig.nxCompat === true) chips.push('NX/DEP');
  if (sig.nxCompat === false) chips.push('NO-NX');
  if (sig.dynamicBaseAslr === true) chips.push('ASLR');
  if (sig.dynamicBaseAslr === false) chips.push('NO-ASLR');
  if (sig.highEntropyVa === true) chips.push('High-Entropy VA');
  if (sig.controlFlowGuard === true) chips.push('CFG');
  if (sig.tlsDirPresent === true) chips.push('TLS Directory');
  if (sig.loadConfigPresent === true) chips.push('LoadConfig');
  if (sig.notePresent === true) chips.push('ELF Note');
  if (Array.isArray(sig.details)) {
    for (const d of sig.details) {
      const text = String(d ?? '').trim();
      if (text && !chips.includes(text)) chips.push(text);
    }
  }
  return chips;
}

function normalizeArchiveSample(raw: unknown): string[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((entry) => {
    if (typeof entry === 'string') return entry;
    if (entry && typeof entry === 'object') {
      const e = entry as Record<string, unknown>;
      const name = String(e.name ?? 'entry');
      const comp = Number(e.compressedSize ?? e.compressed_size ?? 0);
      const uncomp = Number(e.uncompressedSize ?? e.uncompressed_size ?? 0);
      const ratio = Number(e.ratio ?? 0);
      if (uncomp > 0 || comp > 0) {
        return `${name} (${formatBytes(comp)} -> ${formatBytes(uncomp)}${ratio > 0 ? `, ${ratio.toFixed(1)}x` : ''})`;
      }
      return name;
    }
    return String(entry);
  });
}

const CALC_PRESETS = [
  '16 GiB in MB',
  'vram(7, 4, 8, 15)',
  'kv_cache(32, 32, 128, 8192, 2)',
  '1 Gbps in MB/s',
  '100 C in F',
] as const;

const VERIFY_CHECK_FILTERS = [
  'all',
  'preservation',
  'contrast',
  'tokens',
  'secrets',
  'skill-doctor',
  'slop',
  'hygiene',
] as const;

type VerifyCheckFilter = (typeof VERIFY_CHECK_FILTERS)[number];

interface CalcTapeEntry {
  expr: string;
  formatted: string;
  unit: string;
  tsIso: string;
}

export function SystemHardwarePanel(props: { refreshSeq: number }) {
  const [snapshot, setSnapshot] = createSignal<Record<string, unknown> | null>(null);
  const [nvidia, setNvidia] = createSignal<Record<string, unknown> | null>(null);
  const [computerStatus, setComputerStatus] = createSignal<ComputerStatusResponse | null>(null);
  const [superStatus, setSuperStatus] = createSignal<SuperStatusResponse | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [note, setNote] = createSignal('');

  // Steer #29 Static Artifact & Entropy Inspector state (/api/v5/inspect/{formats,artifact})
  const [inspectFormats, setInspectFormats] = createSignal<InspectFormatCapability[]>(DEFAULT_INSPECT_FORMATS);
  const [inspectMode, setInspectMode] = createSignal<'path' | 'inline'>('path');
  const [inspectPath, setInspectPath] = createSignal('D:\\OmniaData\\build\\omnia-rust-native-release\\omnia.exe');
  const [inspectMaxBytes, setInspectMaxBytes] = createSignal(33554432);
  const [inlineName, setInlineName] = createSignal('probe-snippet.js');
  const [inlineText, setInlineText] = createSignal('');
  const [inspectBusy, setInspectBusy] = createSignal(false);
  const [inspectError, setInspectError] = createSignal('');
  const [inspectReport, setInspectReport] = createSignal<ArtifactInspectReport | null>(null);

  // Steer #30 Scientific & Systems Calculator Card state (/api/v5/calc/eval)
  const [calcExprInput, setCalcExprInput] = createSignal('16 GiB in MB');
  const [calcBusy, setCalcBusy] = createSignal(false);
  const [calcResult, setCalcResult] = createSignal<CalcEvalResponse | null>(null);
  const [calcTape, setCalcTape] = createSignal<CalcTapeEntry[]>([]);
  const [calcCopied, setCalcCopied] = createSignal(false);

  // Steer #30 OS/Desktop Readiness & WCAG 2.2 Design Auditor state (/api/v5/os/snapshot, /api/v5/design/audit)
  const [osSnapshot, setOsSnapshot] = createSignal<Record<string, unknown> | null>(null);
  const [designMode, setDesignMode] = createSignal<'path' | 'inline'>('path');
  const [designPath, setDesignPath] = createSignal('ui/styles/tokens.css');
  const [designInlineText, setDesignInlineText] = createSignal('');
  const [designBusy, setDesignBusy] = createSignal(false);
  const [designError, setDesignError] = createSignal('');
  const [designReport, setDesignReport] = createSignal<Record<string, unknown> | null>(null);

  // Steer #31 Tri-Target Unified Bridge & 7-Gate Deterministic Verifiers state
  const [triBridge, setTriBridge] = createSignal<Record<string, unknown> | null>(null);
  const [verifyPath, setVerifyPath] = createSignal('docs/workspace/GOAL.md');
  const [verifyCheckFilter, setVerifyCheckFilter] = createSignal<VerifyCheckFilter>('all');
  const [verifyBusy, setVerifyBusy] = createSignal(false);
  const [verifyError, setVerifyError] = createSignal('');
  const [verifyReport, setVerifyReport] = createSignal<Record<string, unknown> | null>(null);

  // Steer #32 Long-Horizon Continuity, LSM Context-Memory Kernel & Hydrator state
  const [contextStatus, setContextStatus] = createSignal<Record<string, unknown> | null>(null);
  const [hydrateBrief, setHydrateBrief] = createSignal<Record<string, unknown> | null>(null);
  const [hydrateBusy, setHydrateBusy] = createSignal(false);
  const [hydrateCopied, setHydrateCopied] = createSignal(false);
  const [hydrateError, setHydrateError] = createSignal('');
  const [ctxSearchQuery, setCtxSearchQuery] = createSignal('');
  const [ctxSearchBusy, setCtxSearchBusy] = createSignal(false);
  const [ctxSearchError, setCtxSearchError] = createSignal('');
  const [ctxSearchHits, setCtxSearchHits] = createSignal<ContextSearchHit[]>([]);
  const [ctxSearchTotal, setCtxSearchTotal] = createSignal<number | null>(null);
  const [compressDrawerOpen, setCompressDrawerOpen] = createSignal(false);
  const [compressLabel, setCompressLabel] = createSignal('');
  const [compressTier, setCompressTier] = createSignal('L1_CAPTURE');
  const [compressCrushMode, setCompressCrushMode] = createSignal('auto');
  const [compressTags, setCompressTags] = createSignal('continuity,note');
  const [compressRawText, setCompressRawText] = createSignal('');
  const [compressBusy, setCompressBusy] = createSignal(false);
  const [compressMsg, setCompressMsg] = createSignal('');

  // AUD-25 Studio Capability Matrix state (Transport Reachability vs Service Health vs Capabilities)
  const [capRows, setCapRows] = createSignal<CapabilityMatrixRow[]>([]);
  const [capFilter, setCapFilter] = createSignal<'all' | 'ready' | 'attention'>('all');
  const [capSearch, setCapSearch] = createSignal('');
  const [transportProbe, setTransportProbe] = createSignal<TransportProbeState>({
    reachable: false,
    httpStatus: 0,
    latencyMs: null,
    listener: typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:8787',
    schema: 'omnia.capabilities.v1',
    checkedAtIso: '',
    error: '',
  });
  const [serviceHealth, setServiceHealth] = createSignal<ServiceHealthState>({
    reachable: false,
    ok: false,
    state: 'probing',
    engine: 'Omnia Full Native Rust',
    sqliteBackend: 'winsqlite3.dll',
    rustRuntime: 'unknown',
    demoMode: false,
    tokenBudget: 'NULL (unbounded)',
    checkedAtIso: '',
  });

  const probeCapabilitiesAndHealth = async () => {
    const t0 = performance.now();
    const checkedAtIso = new Date().toISOString();
    const [capFetch, healthRes] = await Promise.all([
      fetch('/api/capabilities')
        .then(async (res) => {
          const latencyMs = Math.round(performance.now() - t0);
          const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
          return { ok: res.ok, status: res.status, latencyMs, data, error: res.ok ? '' : res.statusText };
        })
        .catch((err) => ({
          ok: false,
          status: 0,
          latencyMs: Math.round(performance.now() - t0),
          data: {} as Record<string, unknown>,
          error: err instanceof Error ? err.message : 'Loopback transport unreachable',
        })),
      api.getHealth(),
    ]);

    setTransportProbe({
      reachable: capFetch.ok,
      httpStatus: capFetch.status,
      latencyMs: capFetch.latencyMs,
      listener: String(
        capFetch.data.listener ?? (typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:8787'),
      ),
      schema: String(capFetch.data.schema ?? 'omnia.capabilities.v1'),
      checkedAtIso,
      error: capFetch.error,
    });

    if (capFetch.ok) {
      setCapRows(normalizeCapabilities(capFetch.data.capabilities, checkedAtIso));
    } else {
      setCapRows([]);
    }

    if (healthRes.ok) {
      const h = healthRes.data;
      setServiceHealth({
        reachable: true,
        ok: Boolean(h.ok ?? true),
        state: String(h.state ?? (h.ok ? 'online' : 'degraded')),
        engine: String(h.engine ?? 'Omnia Full Native Rust'),
        sqliteBackend: String(h.sqliteBackend ?? 'winsqlite3.dll'),
        rustRuntime: String(h.rustRuntime ?? (h.runtimeOnline ? 'configured' : 'unconfigured')),
        demoMode: Boolean(h.demoMode ?? false),
        tokenBudget: h.tokenBudget === null || h.tokenBudget === undefined ? 'NULL (unbounded)' : String(h.tokenBudget),
        checkedAtIso,
      });
    } else {
      setServiceHealth({
        reachable: false,
        ok: false,
        state: `unreachable (${healthRes.error.code})`,
        engine: 'Unknown',
        sqliteBackend: 'Unknown',
        rustRuntime: 'unreachable',
        demoMode: false,
        tokenBudget: 'NULL (unbounded)',
        checkedAtIso,
      });
    }
  };

  const loadSystem = async () => {
    setLoading(true);
    const [sysRes, nvRes, compRes, supRes, fmtRes, osRes, bridgeRes, ctxRes] = await Promise.all([
      api.getSystemSnapshot(privacyMask()),
      api.getNvidiaHardware(),
      studioV5.getComputerStatus(),
      studioV5.getSuperStatus(),
      studioV5.inspectFormats(),
      studioV5.getOsSnapshot(),
      studioV5.getTriTargetBridge(),
      studioV5.getContextStatus(),
      probeCapabilitiesAndHealth(),
    ]);
    if (sysRes.ok) {
      setSnapshot(sysRes.data);
      setNote('');
    } else {
      setNote(`Host snapshot note (${sysRes.error.code}): ${sysRes.error.message}`);
    }
    if (nvRes.ok) setNvidia(nvRes.data);
    if (compRes.ok) setComputerStatus(compRes.data);
    if (supRes.ok) setSuperStatus(supRes.data);
    if (fmtRes.ok && Array.isArray(fmtRes.data.formats) && fmtRes.data.formats.length > 0) {
      setInspectFormats(fmtRes.data.formats);
    }
    if (osRes.ok) {
      const unwrapped =
        osRes.data.snapshot && typeof osRes.data.snapshot === 'object'
          ? (osRes.data.snapshot as Record<string, unknown>)
          : (osRes.data as Record<string, unknown>);
      setOsSnapshot(unwrapped);
    }
    if (bridgeRes.ok) {
      const unwrapped =
        bridgeRes.data.report && typeof bridgeRes.data.report === 'object'
          ? (bridgeRes.data.report as Record<string, unknown>)
          : (bridgeRes.data as Record<string, unknown>);
      setTriBridge(unwrapped);
    }
    if (ctxRes.ok) {
      const unwrapped =
        ctxRes.data.status && typeof ctxRes.data.status === 'object'
          ? (ctxRes.data.status as Record<string, unknown>)
          : (ctxRes.data as Record<string, unknown>);
      setContextStatus(unwrapped);
    }
    setLoading(false);
  };

  const refreshContextStatusOnly = async () => {
    const ctxRes = await studioV5.getContextStatus();
    if (ctxRes.ok) {
      const unwrapped =
        ctxRes.data.status && typeof ctxRes.data.status === 'object'
          ? (ctxRes.data.status as Record<string, unknown>)
          : (ctxRes.data as Record<string, unknown>);
      setContextStatus(unwrapped);
    }
  };

  const runHydrateSession = async () => {
    if (hydrateBusy()) return;
    setHydrateBusy(true);
    setHydrateError('');
    setHydrateCopied(false);
    const res = await studioV5.hydrateContextSession();
    setHydrateBusy(false);
    if (res.ok) {
      const brief =
        res.data.brief && typeof res.data.brief === 'object'
          ? (res.data.brief as Record<string, unknown>)
          : (res.data as Record<string, unknown>);
      setHydrateBrief(brief);
      void refreshContextStatusOnly();
    } else {
      setHydrateError(`Hydrate failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const runContextSearch = async () => {
    if (ctxSearchBusy()) return;
    const q = ctxSearchQuery().trim();
    if (!q) {
      setCtxSearchHits([]);
      setCtxSearchTotal(null);
      return;
    }
    setCtxSearchBusy(true);
    setCtxSearchError('');
    const res = await studioV5.searchContextBlocks(q, 12);
    setCtxSearchBusy(false);
    if (res.ok) {
      const payload =
        res.data.result && typeof res.data.result === 'object'
          ? (res.data.result as Record<string, unknown>)
          : (res.data as Record<string, unknown>);
      const rawHits = payload.hits;
      const hits: ContextSearchHit[] = Array.isArray(rawHits) ? (rawHits as ContextSearchHit[]) : [];
      setCtxSearchHits(hits);
      const total = Number(payload.totalHits ?? payload.total_hits ?? hits.length) || hits.length;
      setCtxSearchTotal(total);
    } else {
      setCtxSearchError(`Context search failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const runCompressContextNote = async () => {
    if (compressBusy()) return;
    const label = compressLabel().trim() || 'session-note';
    const rawText = compressRawText().trim();
    if (!rawText) {
      setCompressMsg('Enter raw text or log content to compress into the LSM context store.');
      return;
    }
    const tags = compressTags()
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    setCompressBusy(true);
    setCompressMsg('');
    const res = await studioV5.compressContextBlock({
      label,
      rawText,
      tier: compressTier(),
      tags,
      crushMode: compressCrushMode(),
    });
    setCompressBusy(false);
    if (res.ok) {
      const blk = (res.data.block && typeof res.data.block === 'object' ? res.data.block : res.data) as Record<
        string,
        unknown
      >;
      const id = String(blk.id ?? blk.blockId ?? blk.block_id ?? 'm00001');
      const sha = String(blk.sha256 ?? '').slice(0, 12);
      setCompressMsg(`Compressed -> ${id}${sha ? ` (sha256:${sha})` : ''} into ${compressTier()}`);
      setCompressLabel('');
      setCompressRawText('');
      void refreshContextStatusOnly();
    } else {
      setCompressMsg(`Compress failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const normalizedContextStatus = createMemo(() => {
    const s = contextStatus();
    const tiers = ((s?.tierCounts ?? s?.tier_counts ?? {}) as Record<string, unknown>);
    const l0 = Number(tiers.L0_RAW ?? tiers.l0Raw ?? tiers.l0_raw ?? 0) || 0;
    const l1 = Number(tiers.L1_CAPTURE ?? tiers.l1Capture ?? tiers.l1_capture ?? 0) || 0;
    const l2 = Number(tiers.L2_DISTILL ?? tiers.l2Distill ?? tiers.l2_distill ?? 0) || 0;
    const l3 = Number(tiers.L3_CONDENSE ?? tiers.l3Condense ?? tiers.l3_condense ?? 0) || 0;
    const tasks = ((s?.taskCounts ?? s?.task_counts ?? {}) as Record<string, unknown>);
    const pending = Number(tasks.pending ?? tasks.ready ?? 0) || 0;
    const inProgress = Number(tasks.in_progress ?? tasks.inProgress ?? tasks.claimed ?? 0) || 0;
    const verified = Number(tasks.verified ?? 0) || 0;
    const blocked = Number(tasks.blocked ?? 0) || 0;
    const rawBytes = Number(s?.totalRawBytes ?? s?.total_raw_bytes ?? 0) || 0;
    const compBytes = Number(s?.totalCompressedBytes ?? s?.total_compressed_bytes ?? 0) || 0;
    const ratioRaw = Number(s?.compressionRatio ?? s?.compression_ratio ?? NaN);
    const ratio = Number.isFinite(ratioRaw)
      ? ratioRaw
      : compBytes > 0
        ? rawBytes / compBytes
        : 1.0;
    return {
      loaded: Boolean(s),
      headVersion: Number(s?.headVersion ?? s?.head_version ?? 0) || 0,
      blockCount: Number(s?.lsmBlockCount ?? s?.lsm_block_count ?? l0 + l1 + l2 + l3) || 0,
      l0,
      l1,
      l2,
      l3,
      rawBytes,
      compBytes,
      ratio,
      pending,
      inProgress,
      verified,
      blocked,
      activeDecisions: Number(s?.activeDecisions ?? s?.active_decisions ?? 0) || 0,
      prefix0Invariant: (s?.prefix0Invariant ?? s?.prefix0_invariant) !== false,
    };
  });

  const normalizedHydrate = createMemo(() => {
    const b = hydrateBrief();
    if (!b) return null;
    const markdown = String(b.briefMarkdown ?? b.brief_markdown ?? '');
    const maxBytes = Number(b.maxBriefBytes ?? b.max_brief_bytes ?? 2560) || 2560;
    const bytes =
      Number(b.briefBytes ?? b.brief_bytes ?? new TextEncoder().encode(markdown).length) || 0;
    return {
      markdown,
      bytes,
      maxBytes,
      headVersion: Number(b.headVersion ?? b.head_version ?? 0) || 0,
      blockCount: Number(b.lsmBlockCount ?? b.lsm_block_count ?? 0) || 0,
      ratio: Number(b.compressionRatio ?? b.compression_ratio ?? 1) || 1,
      prefix0Invariant: (b.prefix0Invariant ?? b.prefix0_invariant) !== false,
    };
  });

  const runSevenGateVerify = async (overridePath?: string, overrideCheck?: VerifyCheckFilter) => {
    if (verifyBusy()) return;
    const target = (overridePath ?? verifyPath()).trim();
    const activeFilter = overrideCheck ?? verifyCheckFilter();
    if (!target) {
      setVerifyError('Enter a workspace file or folder path to verify.');
      return;
    }
    setVerifyBusy(true);
    setVerifyError('');
    const res = await studioV5.runDeterministicVerify({
      path: target,
      checks: activeFilter === 'all' ? ['all'] : [activeFilter],
    });
    setVerifyBusy(false);
    if (res.ok) {
      const rep =
        res.data.report && typeof res.data.report === 'object'
          ? (res.data.report as Record<string, unknown>)
          : (res.data as Record<string, unknown>);
      setVerifyReport(rep);
    } else {
      setVerifyError(`7-Gate Verify failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const normalizedTriBridge = createMemo(() => {
    const b = triBridge();
    if (!b) return null;
    const parityScore = Math.max(0, Math.min(100, Number(b.parityScore ?? b.parity_score ?? 0) || 0));
    const omnia = (b.omnia && typeof b.omnia === 'object' ? b.omnia : {}) as Record<string, unknown>;
    const agyFast = (
      b.agyFast && typeof b.agyFast === 'object'
        ? b.agyFast
        : b.agy_fast && typeof b.agy_fast === 'object'
          ? b.agy_fast
          : {}
    ) as Record<string, unknown>;
    const antigravity = (
      b.antigravity && typeof b.antigravity === 'object' ? b.antigravity : {}
    ) as Record<string, unknown>;
    const rawMatrix = b.parityMatrix ?? b.parity_matrix;
    const matrix: Array<{
      capability: string;
      omnia: boolean;
      agyFast: boolean;
      antigravity: boolean;
      notes: string;
    }> = Array.isArray(rawMatrix)
      ? (rawMatrix as TriTargetParityRow[]).map((row) => ({
          capability: String(row.capability ?? 'capability'),
          omnia: Boolean(row.omnia),
          agyFast: Boolean(row.agyFast ?? row.agy_fast),
          antigravity: Boolean(row.antigravity),
          notes: String(row.notes ?? ''),
        }))
      : [];
    const gaps = Array.isArray(b.gaps) ? b.gaps.map(String) : [];
    const recommendations = Array.isArray(b.recommendations) ? b.recommendations.map(String) : [];
    const rawOmMcp = omnia.mcpTools ?? omnia.mcp_tools;
    const omniaMcp = Array.isArray(rawOmMcp)
      ? rawOmMcp.length
      : Number(omnia.mcpToolCount ?? omnia.mcp_tool_count ?? 14) || 14;
    const agyFastVer = String(agyFast.version ?? '0.28');
    const agyFastHooks = Number(agyFast.hookCount ?? agyFast.hook_count ?? 6) || 6;
    const agyFastMcp = Number(agyFast.mcpToolCount ?? agyFast.mcp_tool_count ?? 11) || 11;
    const agyEnabled = Number(antigravity.enabledPlugins ?? antigravity.enabled_plugins ?? 0) || 0;
    const agyDisabled = Number(antigravity.disabledPlugins ?? antigravity.disabled_plugins ?? 0) || 0;
    const agyPlugins =
      Number(antigravity.pluginsTotal ?? antigravity.plugins_total ?? antigravity.pluginCount ?? 0) ||
      (agyEnabled + agyDisabled > 0 ? agyEnabled + agyDisabled : 25);
    const agyGlobalSkills =
      Number(antigravity.globalSkillsCount ?? antigravity.global_skills_count ?? 25) || 25;
    return {
      parityScore,
      matrix,
      gaps,
      recommendations,
      omniaBadge: `Omnia v5.5 · ${omniaMcp} MCP`,
      agyFastBadge: `agy-fast v${agyFastVer.replace(/^v/i, '')} · ${agyFastMcp} MCP · ${agyFastHooks} Hooks`,
      agyBadge: `Antigravity · ${agyPlugins} Plugins · ${agyGlobalSkills} Global Skills`,
    };
  });

  const normalizedVerify = createMemo(() => {
    const r = verifyReport();
    if (!r) return null;
    const resultsRaw = r.results;
    const results: DeterministicVerifyCheckResult[] = Array.isArray(resultsRaw)
      ? (resultsRaw as DeterministicVerifyCheckResult[]).map((x) => ({
          check: String(x.check ?? 'check'),
          passed: Boolean(x.passed),
          count: Number(x.count ?? 0) || 0,
          summary: String(x.summary ?? ''),
        }))
      : [];
    const findingsRaw = r.findings;
    const findings: DeterministicVerifyFinding[] = Array.isArray(findingsRaw)
      ? (findingsRaw as DeterministicVerifyFinding[]).map((f) => ({
          check: String(f.check ?? 'check'),
          severity: String(f.severity ?? 'warn'),
          file: String(f.file ?? ''),
          line: typeof f.line === 'number' ? f.line : null,
          message: String(f.message ?? ''),
        }))
      : [];
    return {
      status: String(r.status ?? (r.passed ? 'pass' : 'fail')),
      targetLabel: String(r.targetLabel ?? r.target_label ?? verifyPath()),
      filesScanned: Number(r.filesScanned ?? r.files_scanned ?? 0) || 0,
      passed: Boolean(r.passed),
      totalChecks: Number(r.totalChecks ?? r.total_checks ?? results.length) || results.length,
      passedChecks:
        Number(r.passedChecks ?? r.passed_checks ?? results.filter((x) => x.passed).length) || 0,
      failedChecks:
        Number(r.failedChecks ?? r.failed_checks ?? results.filter((x) => !x.passed).length) || 0,
      results,
      findings,
    };
  });

  const runCalcEvaluation = async (overrideExpr?: string) => {
    if (calcBusy()) return;
    const expr = (overrideExpr ?? calcExprInput()).trim();
    if (!expr) return;
    setCalcBusy(true);
    setCalcCopied(false);
    const res = await studioV5.evalCalc(expr);
    setCalcBusy(false);
    if (res.ok) {
      setCalcResult(res.data);
      if (res.data.ok) {
        const formatted = res.data.formatted ?? String(res.data.value ?? '');
        const unit = res.data.unit ? String(res.data.unit) : '';
        setCalcTape((prev) => [
          { expr, formatted, unit, tsIso: new Date().toISOString().slice(11, 19) },
          ...prev.filter((e) => e.expr !== expr).slice(0, 5),
        ]);
      }
    } else {
      setCalcResult({ ok: false, expr, error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const runDesignAudit = async (overridePath?: string) => {
    if (designBusy()) return;
    const mode = overridePath ? 'path' : designMode();
    const targetPath = (overridePath ?? designPath()).trim();
    const content = designInlineText();
    if (mode === 'path' && !targetPath) {
      setDesignError('Enter a workspace CSS or JSON token path.');
      return;
    }
    if (mode === 'inline' && !content.trim()) {
      setDesignError('Paste CSS custom properties or JSON design tokens to audit.');
      return;
    }
    setDesignBusy(true);
    setDesignError('');
    const res = await studioV5.auditDesignTokens(
      mode === 'path'
        ? { path: targetPath }
        : { name: 'inline-tokens.css', content },
    );
    setDesignBusy(false);
    if (res.ok) {
      const raw = res.data;
      const rep =
        raw.report && typeof raw.report === 'object'
          ? (raw.report as Record<string, unknown>)
          : (raw as Record<string, unknown>);
      setDesignReport(rep);
    } else {
      setDesignError(`Design audit failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const normalizedOs = createMemo(() => {
    const s = osSnapshot();
    if (!s) return null;
    const shellsRaw = s.shellCapabilities ?? s.shell_capabilities;
    const shells = Array.isArray(shellsRaw)
      ? (shellsRaw as Array<Record<string, unknown>>).map((x) => ({
          tool: String(x.tool ?? x.name ?? 'tool'),
          available: Boolean(x.available),
        }))
      : [];
    const browsersRaw = s.browserEnginesDetected ?? s.browser_engines_detected;
    const browsers = Array.isArray(browsersRaw)
      ? (browsersRaw as Array<Record<string, unknown>>).map((x) => ({
          id: String(x.id ?? x.name ?? 'browser'),
          name: String(x.name ?? x.id ?? 'Browser'),
          installed: Boolean(x.installed),
        }))
      : [];
    const cu = (s.computerUseReadiness ?? s.computer_use_readiness ?? {}) as Record<string, unknown>;
    const guardsRaw = cu.safetyBoundaries ?? cu.safety_boundaries;
    const safetyGuards = Array.isArray(guardsRaw) ? guardsRaw.map(String) : [];
    const hints = (s.memoryAndRuntimeHints ?? s.memory_and_runtime_hints ?? {}) as Record<string, unknown>;
    return {
      osName: String(s.osName ?? s.os_name ?? 'windows'),
      osFamily: String(s.osFamily ?? s.os_family ?? 'windows'),
      osArch: String(s.osArch ?? s.os_arch ?? 'x86_64'),
      cores: Number(s.cpuLogicalCores ?? s.cpu_logical_cores ?? 0) || 0,
      pageSize: Number(s.pageSizeBytes ?? s.page_size_bytes ?? 4096) || 4096,
      driveKind: String(s.cwdDriveKind ?? s.cwd_drive_kind ?? 'fixed'),
      backend: String(cu.waylandOrWin32Backend ?? cu.wayland_or_win32_backend ?? 'win32_dwm_mica'),
      uia: Boolean(cu.uiaServerAvailable ?? cu.uia_server_available),
      webview2: Boolean(cu.webview2RuntimePresent ?? cu.webview2_runtime_present),
      conpty: Boolean(cu.conptySupported ?? cu.conpty_supported),
      dpiManifest: Boolean(cu.dpiAwareManifestPresent ?? cu.dpi_aware_manifest_present),
      targetLayoutSafe: Boolean(hints.targetLayoutSafe ?? hints.target_layout_safe ?? true),
      shells,
      browsers,
      safetyGuards,
    };
  });

  const normalizedDesign = createMemo(() => {
    const r = designReport();
    if (!r) return null;
    const score = Math.max(0, Math.min(100, Number(r.designScore ?? r.design_score ?? 0) || 0));
    const pairsRaw = r.contrastPairs ?? r.contrast_pairs;
    const pairs = Array.isArray(pairsRaw)
      ? (pairsRaw as Array<Record<string, unknown>>)
          .map((p) => ({
            scope: String(p.scope ?? ':root'),
            fg: String(p.foregroundToken ?? p.foreground_token ?? 'fg'),
            bg: String(p.backgroundToken ?? p.background_token ?? 'bg'),
            fgHex: String(p.foregroundHex ?? p.foreground_hex ?? '#FFFFFF'),
            bgHex: String(p.backgroundHex ?? p.background_hex ?? '#000000'),
            ratio: Number(p.contrastRatio ?? p.contrast_ratio ?? 0) || 0,
            grade: String(p.wcagGrade ?? p.wcag_grade ?? 'FAIL'),
            passesAa: Boolean(p.passesAa ?? p.passes_aa),
            passesAaa: Boolean(p.passesAaa ?? p.passes_aaa),
          }))
          .sort((a, b) => a.ratio - b.ratio)
      : [];
    const cdnRaw = r.externalCdnUrls ?? r.external_cdn_urls;
    const cdnUrls = Array.isArray(cdnRaw) ? cdnRaw.map(String) : [];
    const recsRaw = r.recommendations;
    const recommendations = Array.isArray(recsRaw) ? recsRaw.map(String) : [];
    const worstRaw = r.worstContrastRatio ?? r.worst_contrast_ratio;
    return {
      sourceName: String(r.sourceName ?? r.source_name ?? 'tokens'),
      tokensParsed: Number(r.tokensParsed ?? r.tokens_parsed ?? 0) || 0,
      aaaCount: Number(r.aaaCount ?? r.aaa_count ?? 0) || 0,
      aaCount: Number(r.aaCount ?? r.aa_count ?? 0) || 0,
      aaLargeUiCount: Number(r.aaLargeUiCount ?? r.aa_large_ui_count ?? 0) || 0,
      failCount: Number(r.failCount ?? r.fail_count ?? 0) || 0,
      worstRatio: typeof worstRaw === 'number' ? worstRaw : null,
      blurFilterCount: Number(r.backdropFilterCount ?? r.backdrop_filter_count ?? 0) || 0,
      cdnUrls,
      reducedMotion: Boolean(r.a11yReducedMotionSupported ?? r.a11y_reduced_motion_supported),
      focusVisible: Boolean(r.a11yFocusVisibleSupported ?? r.a11y_focus_visible_supported),
      score,
      pairs,
      recommendations,
    };
  });

  const runArtifactInspection = async (override?: {
    mode: 'path' | 'inline';
    path?: string;
    inlineName?: string;
    inlineText?: string;
  }) => {
    if (inspectBusy()) return;
    const mode = override?.mode ?? inspectMode();
    const targetPath = (override?.path ?? inspectPath()).trim();
    const targetInlineName = (override?.inlineName ?? inlineName()).trim() || 'inline-probe.txt';
    const targetInlineText = override?.inlineText ?? inlineText();

    if (mode === 'path' && !targetPath) {
      setInspectError('Enter a local file path to inspect.');
      return;
    }
    if (mode === 'inline' && !targetInlineText.trim()) {
      setInspectError('Paste text, JS, HTML, or JSON content to inspect.');
      return;
    }

    setInspectBusy(true);
    setInspectError('');
    const res = await studioV5.inspectArtifact(
      mode === 'path'
        ? { path: targetPath, maxBytes: inspectMaxBytes() }
        : { inlineName: targetInlineName, inlineText: targetInlineText, maxBytes: inspectMaxBytes() },
    );
    setInspectBusy(false);
    if (res.ok) {
      setInspectReport(unwrapInspectReport(res.data));
    } else {
      setInspectError(`Inspect failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const normalizedInspect = createMemo(() => {
    const r = inspectReport();
    if (!r) return null;
    const overallEntropy = Number(r.overallEntropy ?? r.overall_entropy ?? 0);
    const packedSuspected = Boolean(r.packedSuspected ?? r.packed_suspected ?? overallEntropy >= 7.2);
    const rawSections: ArtifactSectionEntropy[] = Array.isArray(r.sections) ? r.sections : [];
    const chartSections =
      rawSections.length > 0
        ? rawSections.slice(0, 14).map((sec, idx) => {
            const ent = Math.max(0, Math.min(8, Number(sec.entropy ?? 0)));
            return {
              name: String(sec.name ?? `sec_${idx}`),
              entropy: ent,
              packed: Boolean(sec.packedSuspected ?? sec.packed_suspected ?? ent >= 7.2),
              rawSize: Number(sec.rawSize ?? sec.raw_size ?? 0),
              virtualSize: Number(sec.virtualSize ?? sec.virtual_size ?? 0),
            };
          })
        : [
            {
              name: 'overall',
              entropy: Math.max(0, Math.min(8, overallEntropy)),
              packed: packedSuspected,
              rawSize: Number(r.byteSize ?? r.byte_size ?? 0),
              virtualSize: Number(r.byteSize ?? r.byte_size ?? 0),
            },
          ];

    const rawArchiveCount = Number(r.archiveEntryCount ?? r.archive_entry_count ?? 0);
    return {
      status: String(r.status ?? 'success'),
      summary: String(r.summary ?? ''),
      format: String(r.format ?? 'unknown'),
      fileName: String(r.fileName ?? r.file_name ?? 'artifact'),
      byteSize: Number(r.byteSize ?? r.byte_size ?? 0),
      sha256: String(r.sha256 ?? ''),
      overallEntropy,
      packedSuspected,
      arch: r.arch ? String(r.arch) : '',
      chartSections,
      imports: Array.isArray(r.imports) ? r.imports.map(String) : [],
      delayLoadImports: Array.isArray(r.delayLoadImports ?? r.delay_load_imports)
        ? ((r.delayLoadImports ?? r.delay_load_imports) as unknown[]).map(String)
        : [],
      exportsCount: Number(r.exportsCount ?? r.exports_count ?? 0) || 0,
      exportDllName: r.exportDllName ? String(r.exportDllName) : '',
      securitySignals: normalizeSecuritySignals(r.securitySignals ?? r.security_signals),
      archiveEntryCount: rawArchiveCount > 0 ? rawArchiveCount : null,
      archiveSample: normalizeArchiveSample(r.archiveSample ?? r.archive_sample),
      modelMeta: (r.modelMeta ?? r.model_meta ?? null) as Record<string, unknown> | null,
      anomalies: Array.isArray(r.anomalies)
        ? (r.anomalies as Array<string | Record<string, unknown>>).map(formatAnomalyItem)
        : [],
      nextActions: Array.isArray(r.nextActions ?? r.next_actions)
        ? ((r.nextActions ?? r.next_actions) as unknown[]).map(String)
        : [],
      unknowns: Array.isArray(r.unknowns) ? r.unknowns.map(String) : [],
    };
  });

  onMount(() => {
    void loadSystem();
  });

  createEffect(() => {
    props.refreshSeq;
    privacyMask();
    void loadSystem();
  });

  const filteredCapabilities = createMemo(() => {
    const q = capSearch().trim().toLowerCase();
    const flt = capFilter();
    return capRows().filter((row) => {
      if (flt === 'ready' && row.readiness !== 'ready') return false;
      if (flt === 'attention' && row.readiness === 'ready') return false;
      if (!q) return true;
      return (
        row.id.toLowerCase().includes(q) ||
        row.endpoint.toLowerCase().includes(q) ||
        row.remediation.toLowerCase().includes(q) ||
        row.detailChips.some((c) => c.toLowerCase().includes(q))
      );
    });
  });

  const readyCapCount = createMemo(() => capRows().filter((c) => c.readiness === 'ready').length);
  const attentionCapCount = createMemo(() => capRows().filter((c) => c.readiness !== 'ready').length);

  const host = createMemo(() => {
    const s = snapshot() ?? {};
    return ((s.host && typeof s.host === 'object' ? s.host : s) as Record<string, unknown>);
  });

  const hardware = createMemo(() => {
    const h = host();
    return ((h.hardware && typeof h.hardware === 'object' ? h.hardware : h) as Record<string, unknown>);
  });

  const ramMetrics = createMemo(() => {
    const h = host();
    const hw = hardware();
    const total = Number(
      hw.total_ram_bytes ?? hw.totalRamBytes ?? h.totalMemoryBytes ?? h.total_memory_bytes ?? 0,
    );
    const avail = Number(
      hw.available_ram_bytes ?? hw.availableRamBytes ?? h.availableMemoryBytes ?? h.available_memory_bytes ?? NaN,
    );
    const explicitUsed = Number(h.usedMemoryBytes ?? h.used_memory_bytes ?? NaN);
    const used = Number.isFinite(explicitUsed)
      ? explicitUsed
      : Number.isFinite(avail) && total > 0
        ? Math.max(0, total - avail)
        : 0;
    const pct = total > 0 ? Math.min(100, Math.max(0, (used / total) * 100)) : 0;
    return { total, used, avail: Number.isFinite(avail) ? avail : Math.max(0, total - used), pct };
  });

  const cpuCores = createMemo(() => {
    const h = host();
    const hw = hardware();
    return hw.logical_cpus ?? hw.logicalCpus ?? h.logicalCores ?? h.logical_cores ?? null;
  });

  const vramMb = createMemo(() => {
    const h = host();
    const hw = hardware();
    const nv = nvidia() ?? {};
    const raw = hw.total_vram_mb ?? hw.totalVramMb ?? h.vramMb ?? h.vram_mb ?? nv.vramMb ?? nv.totalVramMb;
    return raw !== undefined && raw !== null ? Number(raw) : null;
  });

  const disks = createMemo(() => {
    const d = host().disks ?? snapshot()?.disks;
    return Array.isArray(d) ? (d as Array<Record<string, unknown>>) : [];
  });

  const processes = createMemo(() => {
    const p = host().omniaProcesses ?? host().omnia_processes ?? snapshot()?.omniaProcesses;
    return Array.isArray(p) ? (p as Array<Record<string, unknown>>) : [];
  });

  const walFiles = createMemo(() => {
    const s = snapshot();
    const sq = s?.sqlite && typeof s.sqlite === 'object' ? (s.sqlite as Record<string, unknown>) : null;
    const w = sq?.files ?? s?.sqliteWal ?? s?.walFiles ?? s?.sqlite_wal;
    return Array.isArray(w) ? (w as Array<Record<string, unknown>>) : [];
  });

  const ports = createMemo(() => {
    const p = host().listeningPorts ?? host().listening_ports ?? snapshot()?.listeningPorts;
    return Array.isArray(p) ? (p as Array<Record<string, unknown>>) : [];
  });

  return (
    <div data-testid="obs-system-panel" class="space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="font-bold text-[13.5px] flex items-center gap-2">
          <Cpu class="w-4 h-4 text-[var(--accent-cyan)]" />
          <span>Studio Capability Matrix (AUD-25), Host Hardware, SQLite WAL &amp; Ports</span>
        </div>
        <button type="button" disabled={loading()} class="omnia-btn text-[11px]" onClick={() => void loadSystem()}>
          <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': loading() }} />
          <span>Refresh Matrix &amp; Host</span>
        </button>
      </div>

      {/* AUD-25 Dedicated Studio Capability Matrix (Transport Reachability vs Service Health vs Per-Capability Readiness) */}
      <section data-testid="studio-capability-matrix" class="omnia-surface-panel rounded-lg p-4 space-y-3 min-w-0">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2 font-bold text-[13px] text-[var(--ink-primary)]">
            <ShieldCheck class="w-4 h-4 text-[var(--status-emerald)] shrink-0" />
            <span>Studio Capability Matrix</span>
            <span class="omnia-badge font-mono-num text-[var(--accent-cyan)]">{transportProbe().schema}</span>
          </div>
          <div class="flex flex-wrap items-center gap-1.5 text-[11px] font-mono-num">
            <span class="omnia-badge text-[var(--status-emerald)]">
              Ready {readyCapCount()}/{capRows().length}
            </span>
            <Show when={attentionCapCount() > 0}>
              <span class="omnia-badge text-[var(--accent-amber)]">Attention {attentionCapCount()}</span>
            </Show>
            <Show when={transportProbe().checkedAtIso}>
              <span class="text-[var(--ink-muted)]">Probed {transportProbe().checkedAtIso.slice(11, 19)} UTC</span>
            </Show>
          </div>
        </div>

        {/* Separated Plane 1 (Transport Reachability) vs Plane 2 (Service Health) */}
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3 text-[11.5px] font-mono-num">
          <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-1.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <span class="text-[var(--ink-muted)] uppercase text-[10.5px] font-semibold">
                1. Transport Reachability (GET /api/capabilities)
              </span>
              <span
                class="omnia-badge"
                classList={{
                  'text-[var(--status-emerald)]': transportProbe().reachable,
                  'text-[var(--status-coral)]': !transportProbe().reachable,
                }}
              >
                {transportProbe().reachable ? `HTTP ${transportProbe().httpStatus} REACHABLE` : 'UNREACHABLE'}
              </span>
            </div>
            <div class="text-[var(--ink-primary)] truncate">
              Listener: <strong>{maskText(transportProbe().listener, privacyMask())}</strong>
            </div>
            <div class="flex flex-wrap items-center gap-2 text-[var(--ink-secondary)]">
              <span>RTT: {transportProbe().latencyMs !== null ? `${transportProbe().latencyMs}ms` : '—'}</span>
              <span>·</span>
              <span>Timestamp: {transportProbe().checkedAtIso || '—'}</span>
            </div>
            <Show when={transportProbe().error}>
              <div class="text-[var(--status-coral)]">
                Remediation: Start omnia-studio.exe on loopback and verify bound Host/Origin port ({transportProbe().error}).
              </div>
            </Show>
          </div>

          <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-1.5 min-w-0">
            <div class="flex items-center justify-between gap-2">
              <span class="text-[var(--ink-muted)] uppercase text-[10.5px] font-semibold">
                2. Service Health (GET /api/health)
              </span>
              <span
                class="omnia-badge"
                classList={{
                  'text-[var(--status-emerald)]': serviceHealth().reachable && serviceHealth().ok,
                  'text-[var(--accent-amber)]': serviceHealth().reachable && !serviceHealth().ok,
                  'text-[var(--status-coral)]': !serviceHealth().reachable,
                }}
              >
                <Activity class="w-3 h-3" />
                <span>{serviceHealth().state.toUpperCase()}</span>
              </span>
            </div>
            <div class="text-[var(--ink-primary)] truncate">
              {serviceHealth().engine} · SQLite: <strong>{serviceHealth().sqliteBackend}</strong>
            </div>
            <div class="flex flex-wrap items-center gap-2 text-[var(--ink-secondary)]">
              <span>Runtime Proxy: {serviceHealth().rustRuntime}</span>
              <span>·</span>
              <span>Demo Mode: {serviceHealth().demoMode ? 'true' : 'false'}</span>
              <span>·</span>
              <span>Token Budget: {serviceHealth().tokenBudget}</span>
            </div>
          </div>
        </div>

        {/* Plane 3: Per-Capability Readiness Table with Search, Facet Filter, Timestamps & Remediation */}
        <div class="space-y-2 min-w-0">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-1.5 flex-1 min-w-[200px]">
              <Search class="w-3.5 h-3.5 text-[var(--ink-muted)] shrink-0" />
              <input
                type="text"
                aria-label="Filter capabilities"
                value={capSearch()}
                onInput={(e) => setCapSearch(e.currentTarget.value)}
                placeholder="Filter capabilities by id, endpoint, schema, or remediation..."
                class="w-full max-w-md bg-[var(--bg-canvas)] border border-[var(--border-subtle)] rounded px-2 py-1 text-[11.5px] font-mono-num text-[var(--ink-primary)]"
              />
            </div>
            <div class="omp-segmented text-[11px]">
              <button type="button" aria-pressed={capFilter() === 'all'} onClick={() => setCapFilter('all')}>
                All ({capRows().length})
              </button>
              <button type="button" aria-pressed={capFilter() === 'ready'} onClick={() => setCapFilter('ready')}>
                Ready ({readyCapCount()})
              </button>
              <button
                type="button"
                aria-pressed={capFilter() === 'attention'}
                onClick={() => setCapFilter('attention')}
              >
                Needs Attention ({attentionCapCount()})
              </button>
            </div>
          </div>

          <Show
            when={filteredCapabilities().length > 0}
            fallback={
              <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] text-[11.5px] font-mono-num text-[var(--ink-muted)]">
                {capRows().length === 0
                  ? 'No capability entries loaded. Verify GET /api/capabilities is reachable on the active Studio listener.'
                  : 'No capabilities match the current filter.'}
              </div>
            }
          >
            <div class="overflow-x-auto rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)]">
              <table class="w-full text-left border-collapse text-[11.5px] font-mono-num">
                <thead>
                  <tr class="border-b border-[var(--border-subtle)] bg-[var(--bg-rail)] text-[var(--ink-muted)]">
                    <th class="py-1.5 px-2.5">Capability</th>
                    <th class="py-1.5 px-2.5">Readiness</th>
                    <th class="py-1.5 px-2.5">Endpoint &amp; Contract</th>
                    <th class="py-1.5 px-2.5">Checked</th>
                    <th class="py-1.5 px-2.5">Remediation / Status Note</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-[var(--border-subtle)]">
                  <For each={filteredCapabilities()}>
                    {(cap) => (
                      <tr class="hover:bg-[var(--bg-elevated)]">
                        <td class="py-1.5 px-2.5 font-semibold text-[var(--ink-primary)] whitespace-nowrap">
                          {cap.id}
                        </td>
                        <td class="py-1.5 px-2.5 whitespace-nowrap">
                          <span
                            class="omnia-badge"
                            classList={{
                              'text-[var(--status-emerald)]': cap.readiness === 'ready',
                              'text-[var(--accent-amber)]': cap.readiness === 'degraded',
                              'text-[var(--status-coral)]': cap.readiness === 'unavailable',
                            }}
                          >
                            <Show when={cap.readiness === 'ready'}>
                              <CheckCircle2 class="w-3 h-3" />
                            </Show>
                            <Show when={cap.readiness === 'degraded'}>
                              <AlertTriangle class="w-3 h-3" />
                            </Show>
                            <Show when={cap.readiness === 'unavailable'}>
                              <XCircle class="w-3 h-3" />
                            </Show>
                            <span>{cap.readiness.toUpperCase()}</span>
                          </span>
                        </td>
                        <td class="py-1.5 px-2.5">
                          <div class="text-[var(--accent-cyan)]">{cap.endpoint}</div>
                          <Show when={cap.detailChips.length > 0}>
                            <div class="flex flex-wrap gap-1 mt-0.5">
                              <For each={cap.detailChips}>
                                {(chip) => <span class="text-[10px] text-[var(--ink-muted)]">[{chip}]</span>}
                              </For>
                            </div>
                          </Show>
                        </td>
                        <td class="py-1.5 px-2.5 text-[var(--ink-muted)] whitespace-nowrap">
                          {cap.checkedAtIso ? cap.checkedAtIso.slice(11, 19) : '—'}
                        </td>
                        <td class="py-1.5 px-2.5 text-[var(--ink-secondary)] min-w-[200px]">{cap.remediation}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </div>
      </section>

      {/* Native Computer Use (omnia-computer · 21 tools) & Super Engine Bridge */}
      <Show when={computerStatus() || superStatus()}>
        <div
          data-testid="system-computer-super-bridge"
          class="grid grid-cols-1 md:grid-cols-2 gap-3 text-[11.5px] font-mono-num"
        >
          <div class="omnia-surface-panel rounded-lg p-3 space-y-1">
            <div class="flex items-center justify-between gap-2">
              <span class="font-semibold text-[var(--ink-primary)]">Native Computer Use (omnia-computer)</span>
              <span
                class="omnia-badge text-[10px]"
                classList={{
                  'text-[var(--status-emerald)]': Boolean(computerStatus()?.available ?? computerStatus()?.ok),
                  'text-[var(--accent-amber)]': !Boolean(computerStatus()?.available ?? computerStatus()?.ok),
                }}
              >
                {computerStatus()?.killSwitchEngaged
                  ? 'KILL-SWITCH'
                  : computerStatus()?.unrestrictedDefault
                    ? 'YOLO DEFAULT'
                    : String(computerStatus()?.policy ?? 'READY')}
              </span>
            </div>
            <div class="text-[var(--ink-secondary)]">
              Tools: <strong>{String(computerStatus()?.toolCount ?? (Array.isArray(computerStatus()?.tools) ? computerStatus()!.tools!.length : 21))}</strong> · UIA:{' '}
              {computerStatus()?.uiaReady === false ? 'off' : 'ready'} · OCR:{' '}
              {computerStatus()?.ocrReady === false ? 'off' : 'ready'} · DPI:{' '}
              {computerStatus()?.dpiAware === false ? 'std' : 'per-monitor v2'}
            </div>
          </div>

          <div class="omnia-surface-panel rounded-lg p-3 space-y-1">
            <div class="flex items-center justify-between gap-2">
              <span class="font-semibold text-[var(--ink-primary)]">Unified Super Engine (/super-plan &amp; /super-run)</span>
              <span class="omnia-badge text-[10px] text-[var(--accent-cyan)]">
                {String(superStatus()?.mode ?? 'idle').toUpperCase()}
              </span>
            </div>
            <div class="text-[var(--ink-secondary)]">
              Auto-Proceed: <strong>{String(superStatus()?.autoProceed ?? superStatus()?.auto_proceed ?? 'off')}</strong> ·
              Goal Persist: <strong>{superStatus()?.goalPersistence ?? superStatus()?.goal_persistence ? 'ON' : 'OFF'}</strong> ·
              Audit Streak: <strong>{String(superStatus()?.auditStreak ?? superStatus()?.audit_streak ?? 0)}</strong> ·
              Budget: <strong>{superStatus()?.tokenBudget === null || superStatus()?.tokenBudget === undefined ? 'NULL' : String(superStatus()?.tokenBudget)}</strong>
            </div>
          </div>
        </div>
      </Show>

      {/* Steer #29 Static Binary, Package, Model & Entropy/Anomaly Inspector */}
      <section
        data-testid="artifact-inspector-card"
        class="omnia-surface-panel rounded-lg p-4 space-y-3 border-[var(--border-accent)] min-w-0"
      >
        <div class="flex flex-wrap items-center justify-between gap-2 min-w-0">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <Binary class="w-4 h-4 text-[var(--accent-cyan)] shrink-0" />
            <span class="font-bold text-[13px] text-[var(--ink-primary)]">
              Static Binary, Package, Model &amp; Entropy/Anomaly Inspector
            </span>
            <span class="omnia-badge font-mono-num text-[10px] text-[var(--accent-cyan)]">
              Pure-Rust Offline · {inspectFormats().length} Formats
            </span>
          </div>
          <div class="omp-segmented text-[11px] shrink-0">
            <button
              type="button"
              aria-pressed={inspectMode() === 'path'}
              onClick={() => setInspectMode('path')}
            >
              File Path
            </button>
            <button
              type="button"
              aria-pressed={inspectMode() === 'inline'}
              onClick={() => setInspectMode('inline')}
            >
              Inline Snippet
            </button>
          </div>
        </div>

        {/* Supported Formats Strip */}
        <div class="flex flex-wrap items-center gap-1 text-[10px] font-mono-num">
          <For each={inspectFormats()}>
            {(fmt) => (
              <span
                class="omnia-badge text-[var(--ink-secondary)]"
                title={fmt.magic ? `Magic: ${fmt.magic}` : undefined}
              >
                {String(fmt.label ?? fmt.name ?? fmt.format ?? fmt.id ?? 'format')}
              </span>
            )}
          </For>
        </div>

        {/* Quick-Inspect Preset Buttons */}
        <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
          <span class="font-mono-num text-[10.5px] text-[var(--ink-muted)]">Quick Inspect:</span>
          <For each={QUICK_INSPECT_PRESETS}>
            {(preset) => (
              <button
                type="button"
                disabled={inspectBusy()}
                class="omnia-btn px-2 py-0.5 text-[10.5px] font-mono-num"
                onClick={() => {
                  if (preset.mode === 'path') {
                    setInspectMode('path');
                    setInspectPath(preset.path);
                    void runArtifactInspection({ mode: 'path', path: preset.path });
                  } else {
                    setInspectMode('inline');
                    setInlineName(preset.inlineName);
                    setInlineText(preset.inlineText);
                    void runArtifactInspection({
                      mode: 'inline',
                      inlineName: preset.inlineName,
                      inlineText: preset.inlineText,
                    });
                  }
                }}
              >
                <FileSearch class="w-3 h-3 text-[var(--accent-cyan)]" />
                <span>{preset.label}</span>
              </button>
            )}
          </For>
        </div>

        {/* Path or Inline Input Controls */}
        <Show
          when={inspectMode() === 'path'}
          fallback={
            <div class="space-y-2 min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <input
                  type="text"
                  data-testid="artifact-inspect-inline-name"
                  aria-label="Inline artifact filename"
                  value={inlineName()}
                  onInput={(e) => setInlineName(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                  }}
                  placeholder="probe-snippet.js"
                  class="w-56 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2.5 py-1 text-[11.5px] font-mono-num text-[var(--ink-primary)]"
                />
                <button
                  type="button"
                  data-testid="artifact-inspect-submit-btn"
                  disabled={inspectBusy()}
                  class="omnia-btn omnia-btn-primary text-[11.5px]"
                  onClick={() => void runArtifactInspection()}
                >
                  <FileSearch class="w-3.5 h-3.5" />
                  <span>{inspectBusy() ? 'Inspecting...' : 'Inspect Snippet'}</span>
                </button>
              </div>
              <textarea
                rows={3}
                data-testid="artifact-inspect-inline-text"
                aria-label="Inline text or script to inspect"
                value={inlineText()}
                onInput={(e) => setInlineText(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                  if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                    e.preventDefault();
                    void runArtifactInspection();
                  }
                }}
                placeholder="Paste JS/HTML/JSON/text to scan static trackers, canvas/WebGL fingerprinting, and Shannon entropy..."
                class="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2.5 py-1.5 text-[11.5px] font-mono-num text-[var(--ink-primary)]"
              />
            </div>
          }
        >
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <input
              type="text"
              data-testid="artifact-inspect-path-input"
              aria-label="Artifact file path"
              value={inspectPath()}
              onInput={(e) => setInspectPath(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void runArtifactInspection();
                }
              }}
              placeholder="D:\OmniaData\build\omnia-rust-native-release\omnia.exe"
              class="flex-1 min-w-[220px] rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2.5 py-1.5 text-[11.5px] font-mono-num text-[var(--ink-primary)]"
            />
            <select
              aria-label="Max inspection bytes"
              value={String(inspectMaxBytes())}
              onChange={(e) => setInspectMaxBytes(Number(e.currentTarget.value) || 33554432)}
              class="rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2 py-1.5 text-[11px] font-mono-num text-[var(--ink-primary)]"
            >
              <option value={4194304}>Max 4 MiB</option>
              <option value={16777216}>Max 16 MiB</option>
              <option value={33554432}>Max 32 MiB</option>
            </select>
            <button
              type="button"
              data-testid="artifact-inspect-submit-btn"
              disabled={inspectBusy()}
              class="omnia-btn omnia-btn-primary text-[11.5px] shrink-0"
              onClick={() => void runArtifactInspection()}
            >
              <FileSearch class="w-3.5 h-3.5" />
              <span>{inspectBusy() ? 'Inspecting...' : 'Inspect Artifact'}</span>
            </button>
          </div>
        </Show>

        <Show when={inspectError()}>
          <div class="px-3 py-1.5 rounded border border-[var(--status-coral)] bg-[var(--status-coral-dim)] text-[11.5px] font-mono-num text-[var(--status-coral)]">
            {maskText(inspectError(), privacyMask())}
          </div>
        </Show>

        {/* Inspection Report Output */}
        <Show when={normalizedInspect()}>
          {(rep) => {
            const chartHeight = () => Math.max(44, rep().chartSections.length * 24 + 28);
            const barMaxWidth = 320;
            const labelCol = 112;
            const thresholdX = labelCol + (7.2 / 8.0) * barMaxWidth;
            return (
              <div
                data-testid="artifact-inspect-report"
                class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-3 text-[11.5px] font-mono-num min-w-0"
              >
                {/* Header Badges + SHA-256 */}
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                    <span
                      class="omnia-badge uppercase font-bold"
                      classList={{
                        'text-[var(--status-emerald)]': rep().status === 'success' && !rep().packedSuspected,
                        'text-[var(--accent-amber)]': rep().status !== 'success' || rep().packedSuspected,
                      }}
                    >
                      {rep().status}
                    </span>
                    <span class="omnia-badge text-[var(--accent-cyan)]">{rep().format}</span>
                    <Show when={rep().arch}>
                      <span class="omnia-badge text-[var(--ink-secondary)]">{rep().arch}</span>
                    </Show>
                    <span class="omnia-badge text-[var(--ink-secondary)]">{formatBytes(rep().byteSize)}</span>
                    <span
                      class="omnia-badge"
                      classList={{
                        'text-[var(--status-coral)] border-[var(--status-coral)] font-bold': rep().packedSuspected,
                        'text-[var(--status-emerald)]': !rep().packedSuspected,
                      }}
                    >
                      Entropy: {rep().overallEntropy.toFixed(2)} / 8.00
                      {rep().packedSuspected ? ' · PACKED SUSPECTED (>=7.2)' : ''}
                    </span>
                    <Show when={rep().exportsCount > 0}>
                      <span class="omnia-badge text-[var(--ink-secondary)]">
                        Exports: {rep().exportsCount}
                        {rep().exportDllName ? ` (${rep().exportDllName})` : ''}
                      </span>
                    </Show>
                    <Show when={rep().archiveEntryCount !== null}>
                      <span class="omnia-badge text-[var(--ink-secondary)]">
                        Archive Entries: {String(rep().archiveEntryCount)}
                      </span>
                    </Show>
                  </div>
                  <span class="text-[var(--ink-primary)] font-semibold truncate">
                    {maskText(rep().fileName, privacyMask())}
                  </span>
                </div>

                <Show when={rep().sha256}>
                  <div
                    data-testid="artifact-inspect-sha256"
                    class="px-2.5 py-1 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)] text-[10.5px] text-[var(--ink-secondary)] break-all"
                  >
                    SHA-256: <strong class="text-[var(--ink-primary)]">{rep().sha256}</strong>
                  </div>
                </Show>

                <Show when={rep().summary}>
                  <div class="text-[var(--ink-secondary)] leading-relaxed">
                    {maskText(rep().summary, privacyMask())}
                  </div>
                </Show>

                {/* Pure-SVG Per-Section Shannon Entropy Bars (0.0..8.0, Packed >= 7.2 Highlight) */}
                <div class="space-y-1.5 min-w-0">
                  <div class="flex flex-wrap items-center justify-between gap-2 text-[10.5px] text-[var(--ink-muted)]">
                    <span class="uppercase font-semibold">
                      Per-Section Shannon Entropy (0.0 .. 8.0 bits · Packed Threshold = 7.2)
                    </span>
                    <span>{rep().chartSections.length} section(s)</span>
                  </div>
                  <div class="overflow-x-auto rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] p-2">
                    <svg
                      data-testid="artifact-entropy-svg"
                      role="img"
                      aria-label="Per-section Shannon entropy bar chart from 0.0 to 8.0 bits"
                      viewBox={`0 0 560 ${chartHeight()}`}
                      class="w-full max-w-[680px] h-auto block"
                    >
                      {/* Scale Gridlines: 0, 4, 6, 7.2 (packed), 8 */}
                      {[0, 4, 6, 8].map((tick) => {
                        const x = labelCol + (tick / 8.0) * barMaxWidth;
                        return (
                          <g>
                            <line
                              x1={x}
                              y1={14}
                              x2={x}
                              y2={chartHeight() - 10}
                              stroke="var(--border-subtle)"
                              stroke-width="1"
                            />
                            <text
                              x={x}
                              y={10}
                              text-anchor="middle"
                              fill="var(--ink-muted)"
                              font-size="9"
                            >
                              {tick.toFixed(1)}
                            </text>
                          </g>
                        );
                      })}
                      <line
                        x1={thresholdX}
                        y1={14}
                        x2={thresholdX}
                        y2={chartHeight() - 10}
                        stroke="var(--status-coral)"
                        stroke-width="1.5"
                        stroke-dasharray="3 2"
                      />
                      <text
                        x={thresholdX}
                        y={10}
                        text-anchor="middle"
                        fill="var(--status-coral)"
                        font-size="9"
                        font-weight="700"
                      >
                        7.2
                      </text>

                      <For each={rep().chartSections}>
                        {(sec, idx) => {
                          const y = 20 + idx() * 24;
                          const w = Math.max(2, (sec.entropy / 8.0) * barMaxWidth);
                          const fill = sec.packed
                            ? 'var(--status-coral)'
                            : sec.entropy >= 6.2
                              ? 'var(--accent-amber)'
                              : 'var(--accent-cyan)';
                          return (
                            <g>
                              <text
                                x={labelCol - 6}
                                y={y + 11}
                                text-anchor="end"
                                fill="var(--ink-primary)"
                                font-size="10.5"
                              >
                                {sec.name.slice(0, 14)}
                              </text>
                              <rect
                                x={labelCol}
                                y={y}
                                width={barMaxWidth}
                                height={14}
                                rx={2}
                                fill="var(--bg-canvas)"
                                stroke="var(--border-subtle)"
                                stroke-width="1"
                              />
                              <rect
                                x={labelCol}
                                y={y}
                                width={w}
                                height={14}
                                rx={2}
                                fill={fill}
                                stroke="currentColor"
                                stroke-opacity="0.25"
                                stroke-width="0.75"
                              />
                              <text
                                x={labelCol + barMaxWidth + 8}
                                y={y + 11}
                                fill={sec.packed ? 'var(--status-coral)' : 'var(--ink-secondary)'}
                                font-size="10"
                                font-weight={sec.packed ? '700' : '400'}
                              >
                                {sec.entropy.toFixed(2)} {sec.packed ? 'PACKED' : formatBytes(sec.rawSize)}
                              </text>
                            </g>
                          );
                        }}
                      </For>
                    </svg>
                  </div>
                </div>

                {/* Imports & Delay-Load DLL Chips */}
                <Show when={rep().imports.length > 0 || rep().delayLoadImports.length > 0}>
                  <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
                    <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1.5">
                      <div class="text-[10.5px] uppercase font-semibold text-[var(--ink-muted)]">
                        Standard Imports ({rep().imports.length})
                      </div>
                      <div class="flex flex-wrap gap-1 max-h-28 overflow-y-auto">
                        <For each={rep().imports.slice(0, 40)}>
                          {(dll) => <span class="omnia-badge text-[10px] text-[var(--accent-cyan)]">{dll}</span>}
                        </For>
                      </div>
                    </div>
                    <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1.5">
                      <div class="text-[10.5px] uppercase font-semibold text-[var(--ink-muted)]">
                        Delay-Load Imports ({rep().delayLoadImports.length})
                      </div>
                      <Show
                        when={rep().delayLoadImports.length > 0}
                        fallback={<div class="text-[10.5px] text-[var(--ink-muted)]">None detected.</div>}
                      >
                        <div class="flex flex-wrap gap-1 max-h-28 overflow-y-auto">
                          <For each={rep().delayLoadImports.slice(0, 30)}>
                            {(dll) => (
                              <span
                                class="omnia-badge text-[10px]"
                                classList={{
                                  'text-[var(--status-coral)] border-[var(--status-coral)] font-bold':
                                    dll.toLowerCase() === 'ws2_32.dll',
                                  'text-[var(--accent-amber)]': dll.toLowerCase() !== 'ws2_32.dll',
                                }}
                              >
                                {dll}
                              </span>
                            )}
                          </For>
                        </div>
                      </Show>
                    </div>
                  </div>
                </Show>

                {/* Security Signals, Anomalies & Model/Archive Metadata */}
                <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
                  <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1.5">
                    <div class="text-[10.5px] uppercase font-semibold text-[var(--ink-muted)]">
                      Security Signals ({rep().securitySignals.length})
                    </div>
                    <Show
                      when={rep().securitySignals.length > 0}
                      fallback={<div class="text-[10.5px] text-[var(--ink-muted)]">No extra security directory flags.</div>}
                    >
                      <div class="flex flex-wrap gap-1">
                        <For each={rep().securitySignals}>
                          {(sig) => (
                            <span class="omnia-badge text-[10px] text-[var(--status-emerald)]">
                              {maskText(sig, privacyMask())}
                            </span>
                          )}
                        </For>
                      </div>
                    </Show>
                  </div>

                  <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1.5">
                    <div class="text-[10.5px] uppercase font-semibold text-[var(--ink-muted)]">
                      Static Trackers &amp; Anomalies ({rep().anomalies.length})
                    </div>
                    <Show
                      when={rep().anomalies.length > 0}
                      fallback={<div class="text-[10.5px] text-[var(--status-emerald)]">0 static anomalies detected.</div>}
                    >
                      <div class="flex flex-wrap gap-1">
                        <For each={rep().anomalies}>
                          {(anom) => (
                            <span
                              class="omnia-badge text-[10px]"
                              classList={{
                                'text-[var(--status-coral)] border-[var(--status-coral)]': anom.severe,
                                'text-[var(--accent-amber)] border-[var(--accent-amber)]': !anom.severe,
                              }}
                            >
                              {maskText(anom.label, privacyMask())}
                            </span>
                          )}
                        </For>
                      </div>
                    </Show>
                  </div>
                </div>

                <Show when={rep().modelMeta && Object.keys(rep().modelMeta!).length > 0}>
                  <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1">
                    <div class="text-[10.5px] uppercase font-semibold text-[var(--ink-muted)]">Model Metadata</div>
                    <div class="flex flex-wrap gap-1.5">
                      <For each={Object.entries(rep().modelMeta!).filter(([, v]) => v !== null && v !== undefined)}>
                        {([k, v]) => (
                          <span class="omnia-badge text-[10px] text-[var(--accent-cyan)]">
                            {k}:{' '}
                            {Array.isArray(v)
                              ? v.length > 6
                                ? `${v.slice(0, 6).map(String).join(', ')} (+${v.length - 6})`
                                : v.map(String).join(', ') || '0'
                              : String(v)}
                          </span>
                        )}
                      </For>
                    </div>
                  </div>
                </Show>

                <Show when={rep().archiveSample.length > 0}>
                  <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1">
                    <div class="text-[10.5px] uppercase font-semibold text-[var(--ink-muted)]">
                      Archive Inventory Sample ({rep().archiveSample.length})
                    </div>
                    <div class="flex flex-wrap gap-1 max-h-24 overflow-y-auto">
                      <For each={rep().archiveSample.slice(0, 24)}>
                        {(entry) => (
                          <span class="omnia-badge text-[10px] text-[var(--ink-secondary)]">
                            {maskText(entry, privacyMask())}
                          </span>
                        )}
                      </For>
                    </div>
                  </div>
                </Show>

                {/* Structured Next Actions & Unknowns */}
                <Show when={rep().nextActions.length > 0 || rep().unknowns.length > 0}>
                  <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
                    <Show when={rep().nextActions.length > 0}>
                      <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1">
                        <div class="text-[10.5px] uppercase font-semibold text-[var(--accent-cyan)]">
                          Next Actions ({rep().nextActions.length})
                        </div>
                        <ul class="list-disc pl-4 space-y-0.5 text-[11px] text-[var(--ink-secondary)]">
                          <For each={rep().nextActions}>
                            {(act) => <li>{maskText(act, privacyMask())}</li>}
                          </For>
                        </ul>
                      </div>
                    </Show>
                    <Show when={rep().unknowns.length > 0}>
                      <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1">
                        <div class="text-[10.5px] uppercase font-semibold text-[var(--accent-amber)]">
                          Unknowns / Limits ({rep().unknowns.length})
                        </div>
                        <ul class="list-disc pl-4 space-y-0.5 text-[11px] text-[var(--ink-muted)]">
                          <For each={rep().unknowns}>
                            {(unk) => <li>{maskText(unk, privacyMask())}</li>}
                          </For>
                        </ul>
                      </div>
                    </Show>
                  </div>
                </Show>
              </div>
            );
          }}
        </Show>
      </section>

      <Show when={note()}>
        <div class="px-3 py-1.5 rounded border border-[var(--accent-amber)] bg-[var(--accent-amber-dim)] text-[11.5px] font-mono-num text-[var(--accent-amber)]">
          {note()}
        </div>
      </Show>

      {/* CPU / RAM / GPU Cards */}
      <div class="grid grid-cols-1 md:grid-cols-3 gap-3 text-[12px] font-mono-num">
        <div class="omnia-surface-panel rounded-lg p-3.5 space-y-1.5">
          <div class="text-[11px] text-[var(--ink-muted)] flex items-center justify-between">
            <span>CPU &amp; Load</span>
            <Show when={hardware().tier}>
              <span class="omnia-badge text-[10px] text-[var(--accent-cyan)]">{String(hardware().tier)}</span>
            </Show>
          </div>
          <div class="font-bold text-[13.5px] text-[var(--ink-primary)] truncate">
            {String(host().cpuModel ?? host().cpu_model ?? host().cpuBrand ?? 'Windows x64 Host')}
          </div>
          <div class="text-[11.5px] text-[var(--accent-cyan)]">
            Cores: {cpuCores() !== null ? String(cpuCores()) : '—'} · Load:{' '}
            {host().cpuLoadPct !== undefined && host().cpuLoadPct !== null
              ? `${Number(host().cpuLoadPct).toFixed(1)}%`
              : host().cpu_load_pct !== undefined && host().cpu_load_pct !== null
                ? `${Number(host().cpu_load_pct).toFixed(1)}%`
                : '—'}
          </div>
        </div>

        <div class="omnia-surface-panel rounded-lg p-3.5 space-y-1.5">
          <div class="text-[11px] text-[var(--ink-muted)] flex items-center justify-between">
            <span>System Memory (RAM)</span>
            <span>{ramMetrics().pct.toFixed(0)}%</span>
          </div>
          <div class="font-bold text-[13.5px] text-[var(--ink-primary)]">
            {formatBytes(ramMetrics().used)} / {formatBytes(ramMetrics().total)}
          </div>
          <div class="w-full h-2 rounded bg-[var(--bg-canvas)] border border-[var(--border-subtle)] overflow-hidden">
            <div
              class="h-full bg-[var(--accent-cyan)]"
              style={{
                width: `${ramMetrics().pct}%`,
              }}
            />
          </div>
        </div>

        <div class="omnia-surface-panel rounded-lg p-3.5 space-y-1.5">
          <div class="text-[11px] text-[var(--ink-muted)]">GPU / VRAM (NVIDIA / WDDM)</div>
          <div class="font-bold text-[13.5px] text-[var(--ink-primary)] truncate">
            {String(
              host().gpuName ??
                host().gpu_name ??
                (nvidia()?.gpu as Record<string, unknown> | undefined)?.name ??
                nvidia()?.gpuName ??
                nvidia()?.name ??
                (vramMb() ? 'Discrete / WDDM GPU' : 'Integrated / Probed'),
            )}
          </div>
          <div class="text-[11.5px] text-[var(--status-emerald)]">
            VRAM: {vramMb() !== null ? `${vramMb()} MiB` : '—'}
            <Show when={hardware().usable_aux_vram_mb !== undefined}>
              {' · '}Aux safe: {String(hardware().usable_aux_vram_mb)} MiB
            </Show>
          </div>
        </div>
      </div>

      {/* Disks C: / D: + Omnia Processes */}
      <div class="grid grid-cols-1 xl:grid-cols-2 gap-4">
        <div class="omnia-surface-panel rounded-lg p-4 space-y-2.5">
          <div class="font-bold text-[12.5px] flex items-center gap-2">
            <HardDrive class="w-4 h-4 text-[var(--accent-amber)]" />
            <span>Storage Volumes (C: / D:)</span>
          </div>
          <Show
            when={disks().length > 0}
            fallback={<div class="text-[11.5px] font-mono-num text-[var(--ink-muted)]">No volume metrics returned yet.</div>}
          >
            <div class="space-y-2 text-[11.5px] font-mono-num">
              <For each={disks()}>
                {(dk) => {
                  const total = Math.max(1, Number(dk.totalBytes ?? dk.total_bytes ?? 1));
                  const free = Number(dk.freeBytes ?? dk.free_bytes ?? 0);
                  const usedPct = Math.max(0, Math.min(100, ((total - free) / total) * 100));
                  return (
                    <div class="p-2.5 rounded bg-[var(--bg-canvas)] border border-[var(--border-subtle)] space-y-1">
                      <div class="flex justify-between">
                        <span class="font-bold text-[var(--ink-primary)]">{String(dk.mount ?? dk.drive ?? 'Drive')}</span>
                        <span class={usedPct > 90 ? 'text-[var(--status-coral)]' : 'text-[var(--status-emerald)]'}>
                          {formatBytes(free)} free / {formatBytes(total)} ({usedPct.toFixed(1)}% used)
                        </span>
                      </div>
                      <div class="w-full h-2 rounded bg-[var(--bg-panel)] overflow-hidden">
                        <div
                          class="h-full"
                          style={{
                            width: `${usedPct}%`,
                            'background-color': usedPct > 90 ? 'var(--status-coral)' : 'var(--accent-amber)',
                          }}
                        />
                      </div>
                    </div>
                  );
                }}
              </For>
            </div>
          </Show>
        </div>

        <div class="omnia-surface-panel rounded-lg p-4 space-y-2.5">
          <div class="font-bold text-[12.5px] flex items-center gap-2">
            <Cpu class="w-4 h-4 text-[var(--status-emerald)]" />
            <span>Active `omnia-*` Process RSS ({processes().length})</span>
          </div>
          <div class="overflow-x-auto">
            <table class="w-full text-left border-collapse text-[11.5px] font-mono-num">
              <thead>
                <tr class="border-b border-[var(--border-subtle)] text-[var(--ink-muted)]">
                  <th class="py-1 pr-3">Process</th>
                  <th class="py-1 pr-3">PID</th>
                  <th class="py-1">Working Set RSS</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-[var(--border-subtle)]">
                <For each={processes()}>
                  {(p) => (
                    <tr>
                      <td class="py-1.5 pr-3 text-[var(--ink-primary)]">{String(p.name ?? 'omnia')}</td>
                      <td class="py-1.5 pr-3 text-[var(--ink-muted)]">{String(p.pid ?? '—')}</td>
                      <td class="py-1.5 text-[var(--status-emerald)]">
                        {formatBytes(Number(p.rssBytes ?? p.rss_bytes ?? p.workingSetBytes ?? 0))}
                      </td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        </div>
      </div>

      {/* SQLite WAL Sizes + Listening Local Ports */}
      <div class="grid grid-cols-1 xl:grid-cols-2 gap-4">
        <div class="omnia-surface-panel rounded-lg p-4 space-y-2">
          <div class="font-bold text-[12.5px] flex items-center gap-2">
            <Database class="w-4 h-4 text-[var(--accent-cyan)]" />
            <span>SQLite WAL Store Footprint ({walFiles().length})</span>
          </div>
          <div class="space-y-1 text-[11.5px] font-mono-num max-h-52 overflow-y-auto">
            <Show
              when={walFiles().length > 0}
              fallback={<div class="text-[var(--ink-muted)]">WAL inventory loads when external SQLite stores are active.</div>}
            >
              <For each={walFiles()}>
                {(w) => (
                  <div class="px-2.5 py-1.5 rounded bg-[var(--bg-canvas)] border border-[var(--border-subtle)] flex justify-between gap-2">
                    <span class="truncate">{maskText(String(w.name ?? w.path ?? 'db'), privacyMask())}</span>
                    <span class="text-[var(--accent-cyan)] shrink-0">
                      DB {formatBytes(Number(w.dbBytes ?? w.sizeBytes ?? 0))} · WAL {formatBytes(Number(w.walBytes ?? 0))}
                    </span>
                  </div>
                )}
              </For>
            </Show>
          </div>
        </div>

        <div class="omnia-surface-panel rounded-lg p-4 space-y-2">
          <div class="font-bold text-[12.5px] flex items-center gap-2">
            <Network class="w-4 h-4 text-[var(--accent-amber)]" />
            <span>Local Listening Dev Ports ({ports().length})</span>
          </div>
          <div class="space-y-1 text-[11.5px] font-mono-num max-h-52 overflow-y-auto">
            <Show
              when={ports().length > 0}
              fallback={<div class="text-[var(--ink-muted)]">No listening port rows returned.</div>}
            >
              <For each={ports().slice(0, 30)}>
                {(pt) => (
                  <div class="px-2.5 py-1.5 rounded bg-[var(--bg-canvas)] border border-[var(--border-subtle)] flex justify-between gap-2">
                    <span>
                      {maskText(String(pt.bindAddr ?? pt.bind_addr ?? pt.localAddress ?? pt.local_address ?? '127.0.0.1'), privacyMask())}:
                      <strong class="text-[var(--accent-cyan)]">{String(pt.port ?? pt.localPort ?? '')}</strong>
                    </span>
                    <span class="text-[var(--ink-muted)]">
                      {String(pt.processName ?? pt.process_name ?? pt.process ?? 'pid')} ({String(pt.pid ?? '—')})
                    </span>
                  </div>
                )}
              </For>
            </Show>
          </div>
        </div>
      </div>

      {/* Steer #30: Scientific & Systems Calculator Card */}
      <section
        data-testid="omnia-calc-card"
        class="omnia-surface-panel rounded-lg p-4 space-y-3 border-[var(--border-accent)] min-w-0"
      >
        <div class="flex flex-wrap items-center justify-between gap-2 min-w-0">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <Calculator class="w-4 h-4 text-[var(--accent-cyan)] shrink-0" />
            <span class="font-bold text-[13px] text-[var(--ink-primary)]">
              Scientific, Unit, Bitwise &amp; VRAM Calculator
            </span>
            <span class="omnia-badge font-mono-num text-[10px] text-[var(--accent-cyan)]">
              POST /api/v5/calc/eval · Pure-Rust Deterministic
            </span>
          </div>
          <Show when={calcTape().length > 0}>
            <span class="font-mono-num text-[10.5px] text-[var(--ink-muted)]">
              Tape: {calcTape().length}/6
            </span>
          </Show>
        </div>

        {/* 5 One-Click Systems & LLM Presets */}
        <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
          <span class="font-mono-num text-[10.5px] text-[var(--ink-muted)]">Presets:</span>
          <For each={CALC_PRESETS}>
            {(preset) => (
              <button
                type="button"
                disabled={calcBusy()}
                class="omnia-btn px-2 py-0.5 text-[10.5px] font-mono-num"
                onClick={() => {
                  setCalcExprInput(preset);
                  void runCalcEvaluation(preset);
                }}
              >
                {preset}
              </button>
            )}
          </For>
        </div>

        <div class="flex flex-wrap items-center gap-2 min-w-0">
          <input
            type="text"
            data-testid="omnia-calc-input"
            aria-label="Calculator expression"
            value={calcExprInput()}
            onInput={(e) => setCalcExprInput(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
              if (e.key === 'Enter') {
                e.preventDefault();
                void runCalcEvaluation();
              }
            }}
            placeholder="16 GiB in MB · vram(7, 4, 8, 15) · 0xFF << 4"
            class="flex-1 min-w-[220px] rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2.5 py-1.5 text-[12px] font-mono-num text-[var(--ink-primary)]"
          />
          <button
            type="button"
            data-testid="omnia-calc-eval-btn"
            disabled={calcBusy()}
            class="omnia-btn omnia-btn-primary text-[11.5px] shrink-0"
            onClick={() => void runCalcEvaluation()}
          >
            <Calculator class="w-3.5 h-3.5" />
            <span>{calcBusy() ? 'Evaluating...' : 'Evaluate'}</span>
          </button>
        </div>

        <Show when={calcResult()}>
          {(res) => (
            <div
              data-testid="omnia-calc-output"
              class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-2 text-[11.5px] font-mono-num min-w-0"
            >
              <Show
                when={res().ok}
                fallback={
                  <div class="text-[var(--status-coral)]">
                    Error: {res().error || 'Could not evaluate expression'}
                  </div>
                }
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-baseline gap-2 min-w-0">
                    <span class="text-[var(--ink-muted)] truncate">{res().expr} =</span>
                    <span class="text-[15px] font-bold text-[var(--status-emerald)]">
                      {res().formatted ?? String(res().value ?? '')}
                      {res().unit ? ` ${res().unit}` : ''}
                    </span>
                  </div>
                  <button
                    type="button"
                    class="omnia-btn px-2 py-0.5 text-[10.5px]"
                    onClick={() => {
                      const txt = `${res().formatted ?? String(res().value ?? '')}${res().unit ? ` ${res().unit}` : ''}`;
                      void navigator.clipboard?.writeText(txt).catch(() => {});
                      setCalcCopied(true);
                    }}
                  >
                    <Copy class="w-3 h-3" />
                    <span>{calcCopied() ? 'Copied' : 'Copy'}</span>
                  </button>
                </div>

                <Show when={res().bases}>
                  {(bases) => (
                    <div
                      data-testid="omnia-calc-bases"
                      class="grid grid-cols-2 sm:grid-cols-4 gap-1.5 text-[10.5px]"
                    >
                      <div class="px-2 py-1 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)] truncate">
                        <span class="text-[var(--ink-muted)] mr-1">DEC</span>
                        <strong class="text-[var(--ink-primary)]">{bases().dec}</strong>
                      </div>
                      <div class="px-2 py-1 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)] truncate">
                        <span class="text-[var(--ink-muted)] mr-1">HEX</span>
                        <strong class="text-[var(--accent-cyan)]">{bases().hex}</strong>
                      </div>
                      <div class="px-2 py-1 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)] truncate">
                        <span class="text-[var(--ink-muted)] mr-1">BIN</span>
                        <strong class="text-[var(--accent-amber)]">{bases().bin}</strong>
                      </div>
                      <div class="px-2 py-1 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)] truncate">
                        <span class="text-[var(--ink-muted)] mr-1">OCT</span>
                        <strong class="text-[var(--status-emerald)]">{bases().oct}</strong>
                      </div>
                    </div>
                  )}
                </Show>

                <Show when={Array.isArray(res().steps) && res().steps!.length > 0}>
                  <div class="flex flex-wrap gap-1.5 text-[10px]">
                    <For each={res().steps}>
                      {(st) => (
                        <span class="omnia-badge text-[var(--ink-secondary)]">
                          {st.label}: {st.value}
                        </span>
                      )}
                    </For>
                  </div>
                </Show>
              </Show>
            </div>
          )}
        </Show>

        {/* History Tape (last 6 evaluations) */}
        <Show when={calcTape().length > 0}>
          <div data-testid="omnia-calc-tape" class="space-y-1 text-[11px] font-mono-num">
            <div class="text-[10px] uppercase font-semibold text-[var(--ink-muted)]">Recent Tape (last 6)</div>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-1.5">
              <For each={calcTape()}>
                {(entry) => (
                  <button
                    type="button"
                    onClick={() => {
                      setCalcExprInput(entry.expr);
                      void runCalcEvaluation(entry.expr);
                    }}
                    class="px-2.5 py-1 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] hover:border-[var(--border-accent)] flex items-center justify-between gap-2 text-left cursor-pointer min-w-0"
                  >
                    <span class="truncate text-[var(--ink-secondary)]">{entry.expr}</span>
                    <span class="shrink-0 text-[var(--status-emerald)] font-semibold">
                      = {entry.formatted}
                      {entry.unit ? ` ${entry.unit}` : ''}
                    </span>
                  </button>
                )}
              </For>
            </div>
          </div>
        </Show>
      </section>

      {/* Steer #30: OS / Desktop Readiness & WCAG 2.2 Design Auditor Card */}
      <section
        data-testid="omnia-os-design-card"
        class="omnia-surface-panel rounded-lg p-4 space-y-4 border-[var(--border-accent)] min-w-0"
      >
        <div class="flex flex-wrap items-center justify-between gap-2 min-w-0">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <Monitor class="w-4 h-4 text-[var(--status-emerald)] shrink-0" />
            <span class="font-bold text-[13px] text-[var(--ink-primary)]">
              OS / Desktop Readiness &amp; WCAG 2.2 Design Auditor
            </span>
            <span class="omnia-badge font-mono-num text-[10px] text-[var(--status-emerald)]">
              Read-Only · Zero OAuth/Cookie Reads
            </span>
          </div>
        </div>

        <div class="grid grid-cols-1 xl:grid-cols-2 gap-4 min-w-0">
          {/* Left: OS / Desktop / Browser / Computer-Use Readiness */}
          <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-2.5 text-[11.5px] font-mono-num min-w-0">
            <div class="font-semibold text-[12px] text-[var(--ink-primary)] flex items-center justify-between gap-2">
              <span>OS, Browser Engines &amp; Computer-Use Safety Posture</span>
              <span class="omnia-badge text-[10px] text-[var(--accent-cyan)]">GET /api/v5/os/snapshot</span>
            </div>
            <Show
              when={normalizedOs()}
              fallback={
                <div class="text-[var(--ink-muted)]">
                  OS snapshot loads when omnia-studio.exe serves /api/v5/os/snapshot.
                </div>
              }
            >
              {(os) => (
                <div class="space-y-2.5 min-w-0">
                  <div class="flex flex-wrap gap-1.5 text-[10.5px]">
                    <span class="omnia-badge text-[var(--ink-primary)]">
                      {os().osName} / {os().osArch}
                    </span>
                    <span class="omnia-badge text-[var(--accent-cyan)]">{os().cores} logical cores</span>
                    <span class="omnia-badge text-[var(--ink-secondary)]">Backend: {os().backend}</span>
                    <span class="omnia-badge text-[var(--ink-secondary)]">Drive: {os().driveKind}</span>
                    <span
                      class="omnia-badge"
                      classList={{
                        'text-[var(--status-emerald)]': os().targetLayoutSafe,
                        'text-[var(--status-coral)]': !os().targetLayoutSafe,
                      }}
                    >
                      Target Isolation: {os().targetLayoutSafe ? 'SAFE' : 'WARN'}
                    </span>
                  </div>

                  <div class="space-y-1">
                    <div class="text-[10px] uppercase text-[var(--ink-muted)]">
                      Browser Engines ({os().browsers.filter((b) => b.installed).length}/{os().browsers.length})
                    </div>
                    <div class="flex flex-wrap gap-1">
                      <For each={os().browsers}>
                        {(b) => (
                          <span
                            class="omnia-badge text-[10px]"
                            classList={{
                              'text-[var(--status-emerald)]': b.installed,
                              'text-[var(--ink-muted)]': !b.installed,
                            }}
                          >
                            {b.name}: {b.installed ? 'FOUND' : 'ABSENT'}
                          </span>
                        )}
                      </For>
                    </div>
                  </div>

                  <div class="space-y-1">
                    <div class="text-[10px] uppercase text-[var(--ink-muted)]">
                      CLI Toolchain ({os().shells.filter((t) => t.available).length}/{os().shells.length})
                    </div>
                    <div class="flex flex-wrap gap-1">
                      <For each={os().shells}>
                        {(sh) => (
                          <span
                            class="omnia-badge text-[10px]"
                            classList={{
                              'text-[var(--accent-cyan)]': sh.available,
                              'text-[var(--ink-muted)]': !sh.available,
                            }}
                          >
                            {sh.tool} {sh.available ? 'OK' : '—'}
                          </span>
                        )}
                      </For>
                    </div>
                  </div>

                  <div class="space-y-1">
                    <div class="text-[10px] uppercase text-[var(--ink-muted)]">
                      Desktop &amp; Computer-Use Safety Guards
                    </div>
                    <div class="flex flex-wrap gap-1">
                      <span class="omnia-badge text-[10px] text-[var(--status-emerald)]">
                        UIA: {os().uia ? 'READY' : 'OFF'}
                      </span>
                      <span class="omnia-badge text-[10px] text-[var(--status-emerald)]">
                        WebView2: {os().webview2 ? 'READY' : 'OFF'}
                      </span>
                      <span class="omnia-badge text-[10px] text-[var(--status-emerald)]">
                        ConPTY: {os().conpty ? 'READY' : 'OFF'}
                      </span>
                      <span class="omnia-badge text-[10px] text-[var(--accent-cyan)]">
                        DPI Manifest: {os().dpiManifest ? 'YES' : 'NO'}
                      </span>
                      <For each={os().safetyGuards}>
                        {(guard) => (
                          <span class="omnia-badge text-[10px] text-[var(--accent-amber)] border-[var(--accent-amber)]">
                            {guard}
                          </span>
                        )}
                      </For>
                    </div>
                  </div>
                </div>
              )}
            </Show>
          </div>

          {/* Right: Live WCAG 2.2 Design Token Auditor */}
          <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-2.5 text-[11.5px] font-mono-num min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-semibold text-[12px] text-[var(--ink-primary)] flex items-center gap-1.5">
                <Palette class="w-3.5 h-3.5 text-[var(--accent-amber)]" />
                <span>WCAG 2.2 Design Token Auditor</span>
              </span>
              <div class="omp-segmented text-[10.5px]">
                <button
                  type="button"
                  aria-pressed={designMode() === 'path'}
                  onClick={() => setDesignMode('path')}
                >
                  File Path
                </button>
                <button
                  type="button"
                  aria-pressed={designMode() === 'inline'}
                  onClick={() => setDesignMode('inline')}
                >
                  Inline CSS/JSON
                </button>
              </div>
            </div>

            <Show
              when={designMode() === 'path'}
              fallback={
                <div class="space-y-1.5">
                  <textarea
                    rows={3}
                    data-testid="omnia-design-inline-input"
                    aria-label="Inline CSS or JSON design tokens"
                    value={designInlineText()}
                    onInput={(e) => setDesignInlineText(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                      if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                        e.preventDefault();
                        void runDesignAudit();
                      }
                    }}
                    placeholder=":root { --bg-canvas: #0c0e14; --ink-primary: #f1f5f9; }"
                    class="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-1.5 text-[11px] text-[var(--ink-primary)]"
                  />
                  <button
                    type="button"
                    data-testid="omnia-design-audit-run"
                    disabled={designBusy()}
                    class="omnia-btn omnia-btn-primary text-[11px]"
                    onClick={() => void runDesignAudit()}
                  >
                    <span>{designBusy() ? 'Auditing...' : 'Run Audit'}</span>
                  </button>
                </div>
              }
            >
              <div class="space-y-1.5">
                <div class="flex flex-wrap items-center gap-1.5">
                  <input
                    type="text"
                    data-testid="omnia-design-path-input"
                    aria-label="Design token stylesheet path"
                    value={designPath()}
                    onInput={(e) => setDesignPath(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        void runDesignAudit();
                      }
                    }}
                    class="flex-1 min-w-[160px] rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-1 text-[11px] text-[var(--ink-primary)]"
                  />
                  <button
                    type="button"
                    data-testid="omnia-design-audit-run"
                    disabled={designBusy()}
                    class="omnia-btn omnia-btn-primary text-[11px] shrink-0"
                    onClick={() => void runDesignAudit()}
                  >
                    <span>{designBusy() ? 'Auditing...' : 'Run Audit'}</span>
                  </button>
                </div>
                <div class="flex flex-wrap gap-1 text-[10px]">
                  <button
                    type="button"
                    class="omnia-btn px-1.5 py-0.5 text-[10px]"
                    onClick={() => {
                      setDesignPath('ui/styles/tokens.css');
                      void runDesignAudit('ui/styles/tokens.css');
                    }}
                  >
                    ui/styles/tokens.css
                  </button>
                  <button
                    type="button"
                    class="omnia-btn px-1.5 py-0.5 text-[10px]"
                    onClick={() => {
                      setDesignPath('ui-v5/src/styles/tokens.css');
                      void runDesignAudit('ui-v5/src/styles/tokens.css');
                    }}
                  >
                    ui-v5/src/styles/tokens.css
                  </button>
                </div>
              </div>
            </Show>

            <Show when={designError()}>
              <div class="px-2.5 py-1 rounded border border-[var(--status-coral)] bg-[var(--status-coral-dim)] text-[10.5px] text-[var(--status-coral)]">
                {maskText(designError(), privacyMask())}
              </div>
            </Show>

            <Show when={normalizedDesign()}>
              {(rep) => {
                const radius = 26;
                const circumference = 2 * Math.PI * radius;
                const dashOffset = () => circumference * (1 - rep().score / 100);
                const gaugeStroke = () =>
                  rep().score >= 85
                    ? 'var(--status-emerald)'
                    : rep().score >= 60
                      ? 'var(--accent-amber)'
                      : 'var(--status-coral)';
                return (
                  <div data-testid="omnia-design-audit-report" class="space-y-2.5 pt-1 min-w-0">
                    <div class="flex flex-wrap items-center gap-3">
                      {/* Pure-SVG Design Score Gauge (0..100) */}
                      <svg
                        data-testid="omnia-design-score-svg"
                        role="img"
                        aria-label={`WCAG design score ${rep().score} out of 100`}
                        viewBox="0 0 68 68"
                        class="w-16 h-16 shrink-0"
                      >
                        <circle
                          cx="34"
                          cy="34"
                          r={radius}
                          fill="none"
                          stroke="var(--border-subtle)"
                          stroke-width="6"
                        />
                        <circle
                          cx="34"
                          cy="34"
                          r={radius}
                          fill="none"
                          stroke={gaugeStroke()}
                          stroke-width="6"
                          stroke-linecap="round"
                          stroke-dasharray={String(circumference)}
                          stroke-dashoffset={String(dashOffset())}
                          transform="rotate(-90 34 34)"
                        />
                        <text
                          x="34"
                          y="37"
                          text-anchor="middle"
                          fill="var(--ink-primary)"
                          font-size="14"
                          font-weight="700"
                        >
                          {rep().score}
                        </text>
                        <text
                          x="34"
                          y="49"
                          text-anchor="middle"
                          fill="var(--ink-muted)"
                          font-size="8"
                        >
                          /100
                        </text>
                      </svg>

                      <div class="flex-1 min-w-0 flex flex-wrap gap-1.5 text-[10px]">
                        <span class="omnia-badge text-[var(--ink-primary)]">Tokens: {rep().tokensParsed}</span>
                        <span class="omnia-badge text-[var(--status-emerald)]">AAA: {rep().aaaCount}</span>
                        <span class="omnia-badge text-[var(--accent-cyan)]">AA: {rep().aaCount}</span>
                        <span
                          class="omnia-badge"
                          classList={{
                            'text-[var(--status-coral)] border-[var(--status-coral)] font-bold': rep().failCount > 0,
                            'text-[var(--status-emerald)]': rep().failCount === 0,
                          }}
                        >
                          FAIL: {rep().failCount}
                        </span>
                        <Show when={rep().worstRatio !== null}>
                          <span class="omnia-badge text-[var(--ink-secondary)]">
                            Worst: {rep().worstRatio!.toFixed(2)}:1
                          </span>
                        </Show>
                        <span
                          class="omnia-badge"
                          classList={{
                            'text-[var(--status-coral)] border-[var(--status-coral)]': rep().blurFilterCount > 0,
                            'text-[var(--status-emerald)]': rep().blurFilterCount === 0,
                          }}
                        >
                          Blur-Filter Warn: {rep().blurFilterCount}
                        </span>
                        <span
                          class="omnia-badge"
                          classList={{
                            'text-[var(--status-coral)] border-[var(--status-coral)]': rep().cdnUrls.length > 0,
                            'text-[var(--status-emerald)]': rep().cdnUrls.length === 0,
                          }}
                        >
                          CDN Warn: {rep().cdnUrls.length}
                        </span>
                        <span class="omnia-badge text-[var(--ink-secondary)]">
                          Reduced-Motion: {rep().reducedMotion ? 'YES' : 'NO'}
                        </span>
                        <span class="omnia-badge text-[var(--ink-secondary)]">
                          Focus-Visible: {rep().focusVisible ? 'YES' : 'NO'}
                        </span>
                      </div>
                    </div>

                    <Show when={rep().pairs.length > 0}>
                      <div class="flex flex-wrap gap-1 max-h-28 overflow-y-auto text-[10px]">
                        <For each={rep().pairs.slice(0, 12)}>
                          {(pair) => (
                            <span
                              class="omnia-badge inline-flex items-center gap-1"
                              classList={{
                                'text-[var(--status-emerald)]': pair.passesAaa,
                                'text-[var(--accent-cyan)]': !pair.passesAaa && pair.passesAa,
                                'text-[var(--status-coral)] border-[var(--status-coral)]': !pair.passesAa,
                              }}
                              title={`${pair.scope}: ${pair.fg} (${pair.fgHex}) on ${pair.bg} (${pair.bgHex})`}
                            >
                              <span
                                class="inline-block w-2.5 h-2.5 rounded-sm border border-[var(--border-strong)]"
                                style={{ 'background-color': pair.bgHex }}
                              />
                              <span
                                class="inline-block w-2.5 h-2.5 rounded-sm border border-[var(--border-strong)]"
                                style={{ 'background-color': pair.fgHex }}
                              />
                              <span>
                                {pair.fg} · {pair.ratio.toFixed(1)}:1 {pair.grade}
                              </span>
                            </span>
                          )}
                        </For>
                      </div>
                    </Show>

                    <Show when={rep().recommendations.length > 0}>
                      <ul class="list-disc pl-4 space-y-0.5 text-[10.5px] text-[var(--ink-secondary)]">
                        <For each={rep().recommendations.slice(0, 4)}>
                          {(rec) => <li>{maskText(rec, privacyMask())}</li>}
                        </For>
                      </ul>
                    </Show>
                  </div>
                );
              }}
            </Show>
          </div>
        </div>
      </section>

      {/* Steer #31: Tri-Target Unified Bridge & 7-Gate Deterministic Verifier Card */}
      <section
        data-testid="omnia-tri-bridge-card"
        class="omnia-surface-panel rounded-lg p-4 space-y-4 border-[var(--border-accent)] min-w-0"
      >
        {/* Header with Live Parity Score Ring Gauge (0..100) + 3 Pillar Badges */}
        <div class="flex flex-wrap items-center justify-between gap-3 min-w-0">
          <div class="flex items-center gap-3 min-w-0">
            {(() => {
              const score = () => normalizedTriBridge()?.parityScore ?? 0;
              const radius = 24;
              const circumference = 2 * Math.PI * radius;
              const dashOffset = () => circumference * (1 - score() / 100);
              const strokeColor = () =>
                score() >= 85
                  ? 'var(--status-emerald)'
                  : score() >= 60
                    ? 'var(--accent-amber)'
                    : 'var(--status-coral)';
              return (
                <svg
                  data-testid="omnia-tri-parity-svg"
                  role="img"
                  aria-label={`Tri-Target Parity Score ${score()} out of 100`}
                  viewBox="0 0 64 64"
                  class="w-14 h-14 shrink-0"
                >
                  <circle
                    cx="32"
                    cy="32"
                    r={radius}
                    fill="none"
                    stroke="var(--border-subtle)"
                    stroke-width="6"
                  />
                  <circle
                    cx="32"
                    cy="32"
                    r={radius}
                    fill="none"
                    stroke={strokeColor()}
                    stroke-width="6"
                    stroke-linecap="round"
                    stroke-dasharray={String(circumference)}
                    stroke-dashoffset={String(dashOffset())}
                    transform="rotate(-90 32 32)"
                  />
                  <text
                    x="32"
                    y="35"
                    text-anchor="middle"
                    fill="var(--ink-primary)"
                    font-size="13"
                    font-weight="700"
                  >
                    {score()}
                  </text>
                  <text
                    x="32"
                    y="46"
                    text-anchor="middle"
                    fill="var(--ink-muted)"
                    font-size="7.5"
                  >
                    PARITY
                  </text>
                </svg>
              );
            })()}

            <div class="space-y-1 min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <Layers class="w-4 h-4 text-[var(--accent-cyan)] shrink-0" />
                <span class="font-bold text-[13px] text-[var(--ink-primary)]">
                  Tri-Target Unified Bridge &amp; 7-Gate Deterministic Verifiers
                </span>
              </div>
              <div class="flex flex-wrap items-center gap-1.5 text-[10.5px] font-mono-num">
                <span class="omnia-badge text-[var(--accent-cyan)]">
                  {normalizedTriBridge()?.omniaBadge ?? 'Omnia v5.5 · 14 MCP'}
                </span>
                <span class="omnia-badge text-[var(--status-emerald)]">
                  {normalizedTriBridge()?.agyFastBadge ?? 'agy-fast v0.28 · 11 MCP · 6 Hooks'}
                </span>
                <span class="omnia-badge text-[var(--accent-amber)]">
                  {normalizedTriBridge()?.agyBadge ?? 'Antigravity · 25 Plugins · 25 Global Skills'}
                </span>
              </div>
            </div>
          </div>

          <button
            type="button"
            disabled={loading()}
            class="omnia-btn text-[11px] shrink-0"
            onClick={() => void loadSystem()}
          >
            <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': loading() }} />
            <span>Probe Bridge</span>
          </button>
        </div>

        {/* 12-Row 3x3 Capability Cross-Parity Matrix */}
        <div class="space-y-2 min-w-0">
          <div class="flex flex-wrap items-center justify-between gap-2 text-[11px] font-mono-num text-[var(--ink-muted)]">
            <span class="uppercase font-semibold">
              12-Row 3x3 Capability Cross-Parity Matrix (GET /api/v5/bridge/tri-target)
            </span>
            <span>{normalizedTriBridge()?.matrix.length ?? 0} capabilities</span>
          </div>

          <Show
            when={(normalizedTriBridge()?.matrix.length ?? 0) > 0}
            fallback={
              <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] text-[11.5px] font-mono-num text-[var(--ink-muted)]">
                Tri-Target parity matrix loads automatically from GET /api/v5/bridge/tri-target when omnia-studio.exe is online.
              </div>
            }
          >
            <div
              data-testid="omnia-tri-parity-matrix"
              class="overflow-x-auto rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)]"
            >
              <table class="w-full text-left border-collapse text-[11px] font-mono-num">
                <thead>
                  <tr class="border-b border-[var(--border-subtle)] bg-[var(--bg-rail)] text-[var(--ink-muted)]">
                    <th class="py-1.5 px-2.5">Capability</th>
                    <th class="py-1.5 px-2 text-center">Omnia</th>
                    <th class="py-1.5 px-2 text-center">agy-fast</th>
                    <th class="py-1.5 px-2 text-center">agy</th>
                    <th class="py-1.5 px-2.5">Notes</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-[var(--border-subtle)]">
                  <For each={normalizedTriBridge()!.matrix}>
                    {(row) => (
                      <tr class="hover:bg-[var(--bg-elevated)]">
                        <td class="py-1 px-2.5 font-semibold text-[var(--ink-primary)] whitespace-nowrap">
                          {row.capability}
                        </td>
                        <td class="py-1 px-2 text-center">
                          <span
                            class="omnia-badge text-[10px]"
                            classList={{
                              'text-[var(--status-emerald)]': row.omnia,
                              'text-[var(--ink-muted)]': !row.omnia,
                            }}
                          >
                            {row.omnia ? '✓' : '—'}
                          </span>
                        </td>
                        <td class="py-1 px-2 text-center">
                          <span
                            class="omnia-badge text-[10px]"
                            classList={{
                              'text-[var(--status-emerald)]': row.agyFast,
                              'text-[var(--ink-muted)]': !row.agyFast,
                            }}
                          >
                            {row.agyFast ? '✓' : '—'}
                          </span>
                        </td>
                        <td class="py-1 px-2 text-center">
                          <span
                            class="omnia-badge text-[10px]"
                            classList={{
                              'text-[var(--status-emerald)]': row.antigravity,
                              'text-[var(--ink-muted)]': !row.antigravity,
                            }}
                          >
                            {row.antigravity ? '✓' : '—'}
                          </span>
                        </td>
                        <td class="py-1 px-2.5 text-[var(--ink-secondary)] min-w-[180px]">
                          {maskText(row.notes, privacyMask())}
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>

          <Show
            when={
              (normalizedTriBridge()?.gaps.length ?? 0) > 0 ||
              (normalizedTriBridge()?.recommendations.length ?? 0) > 0
            }
          >
            <div class="grid grid-cols-1 md:grid-cols-2 gap-2 text-[10.5px] font-mono-num">
              <Show when={(normalizedTriBridge()?.gaps.length ?? 0) > 0}>
                <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-1">
                  <div class="uppercase font-semibold text-[var(--accent-amber)]">
                    Detected Gaps ({normalizedTriBridge()!.gaps.length})
                  </div>
                  <ul class="list-disc pl-4 space-y-0.5 text-[var(--ink-secondary)]">
                    <For each={normalizedTriBridge()!.gaps.slice(0, 5)}>
                      {(gap) => <li>{maskText(gap, privacyMask())}</li>}
                    </For>
                  </ul>
                </div>
              </Show>
              <Show when={(normalizedTriBridge()?.recommendations.length ?? 0) > 0}>
                <div class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-1">
                  <div class="uppercase font-semibold text-[var(--accent-cyan)]">
                    Bridge Recommendations ({normalizedTriBridge()!.recommendations.length})
                  </div>
                  <ul class="list-disc pl-4 space-y-0.5 text-[var(--ink-secondary)]">
                    <For each={normalizedTriBridge()!.recommendations.slice(0, 5)}>
                      {(rec) => <li>{maskText(rec, privacyMask())}</li>}
                    </For>
                  </ul>
                </div>
              </Show>
            </div>
          </Show>
        </div>

        {/* Interactive 7-Gate Deterministic Verifier Strip (POST /api/v5/verify) */}
        <div
          data-testid="omnia-7gate-verifier"
          class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-2.5 text-[11.5px] font-mono-num min-w-0"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-semibold text-[12px] text-[var(--ink-primary)] flex items-center gap-1.5">
              <ShieldCheck class="w-3.5 h-3.5 text-[var(--status-emerald)]" />
              <span>7-Gate Deterministic Verifier (POST /api/v5/verify)</span>
            </span>
            <div class="flex flex-wrap gap-1 text-[10px]">
              <button
                type="button"
                class="omnia-btn px-1.5 py-0.5 text-[10px]"
                onClick={() => {
                  setVerifyPath('docs/workspace/GOAL.md');
                  void runSevenGateVerify('docs/workspace/GOAL.md');
                }}
              >
                docs/workspace/GOAL.md
              </button>
              <button
                type="button"
                class="omnia-btn px-1.5 py-0.5 text-[10px]"
                onClick={() => {
                  setVerifyPath('.agents/skills/user-standing-profile');
                  void runSevenGateVerify('.agents/skills/user-standing-profile');
                }}
              >
                .agents/skills/user-standing-profile
              </button>
            </div>
          </div>

          {/* Check-Filter Pills */}
          <div class="flex flex-wrap items-center gap-1 text-[10.5px]">
            <For each={VERIFY_CHECK_FILTERS}>
              {(chk) => {
                const active = () => verifyCheckFilter() === chk;
                return (
                  <button
                    type="button"
                    data-verify-check={chk}
                    aria-pressed={active()}
                    onClick={() => setVerifyCheckFilter(chk)}
                    class="px-2 py-0.5 rounded border cursor-pointer"
                    classList={{
                      'border-[var(--border-accent)] bg-[var(--accent-dim)] text-[var(--accent-cyan)] font-semibold':
                        active(),
                      'border-[var(--border-subtle)] bg-[var(--bg-panel)] text-[var(--ink-secondary)] hover:text-[var(--ink-primary)]':
                        !active(),
                    }}
                  >
                    {chk}
                  </button>
                );
              }}
            </For>
          </div>

          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <input
              type="text"
              data-testid="omnia-7gate-path-input"
              aria-label="Deterministic verifier target path"
              value={verifyPath()}
              onInput={(e) => setVerifyPath(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void runSevenGateVerify();
                }
              }}
              placeholder="docs/workspace/GOAL.md or .agents/skills/user-standing-profile"
              class="flex-1 min-w-[200px] rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[11.5px] text-[var(--ink-primary)]"
            />
            <button
              type="button"
              data-testid="omnia-7gate-run-btn"
              disabled={verifyBusy()}
              class="omnia-btn omnia-btn-primary text-[11.5px] shrink-0"
              onClick={() => void runSevenGateVerify()}
            >
              <ShieldCheck class="w-3.5 h-3.5" />
              <span>{verifyBusy() ? 'Verifying...' : 'Run 7-Gate Verify'}</span>
            </button>
          </div>

          <Show when={verifyError()}>
            <div class="px-2.5 py-1 rounded border border-[var(--status-coral)] bg-[var(--status-coral-dim)] text-[10.5px] text-[var(--status-coral)]">
              {maskText(verifyError(), privacyMask())}
            </div>
          </Show>

          <Show when={normalizedVerify()}>
            {(rep) => (
              <div data-testid="omnia-7gate-report" class="space-y-2 pt-1 min-w-0">
                <div class="flex flex-wrap items-center gap-1.5 text-[10.5px]">
                  <span
                    data-testid="omnia-7gate-pass-badge"
                    class="omnia-badge font-bold uppercase"
                    classList={{
                      'text-[var(--status-emerald)] border-[var(--status-emerald)]': rep().passed,
                      'text-[var(--status-coral)] border-[var(--status-coral)]': !rep().passed,
                    }}
                  >
                    {rep().passed ? 'PASS' : 'FAIL'}
                  </span>
                  <span class="omnia-badge text-[var(--accent-cyan)]">
                    Gates: {rep().passedChecks}/{rep().totalChecks}
                  </span>
                  <span class="omnia-badge text-[var(--ink-secondary)]">
                    Files: {rep().filesScanned}
                  </span>
                  <span class="omnia-badge text-[var(--ink-secondary)]">
                    Findings: {rep().findings.length}
                  </span>
                  <span class="text-[var(--ink-muted)] truncate">
                    {maskText(rep().targetLabel, privacyMask())}
                  </span>
                </div>

                <Show when={rep().results.length > 0}>
                  <div class="flex flex-wrap gap-1 text-[10px]">
                    <For each={rep().results}>
                      {(gate) => (
                        <span
                          class="omnia-badge"
                          classList={{
                            'text-[var(--status-emerald)]': gate.passed,
                            'text-[var(--status-coral)] border-[var(--status-coral)]': !gate.passed,
                          }}
                          title={gate.summary || undefined}
                        >
                          {gate.check}: {gate.passed ? 'PASS' : `FAIL (${gate.count ?? 1})`}
                        </span>
                      )}
                    </For>
                  </div>
                </Show>

                <Show
                  when={rep().findings.length > 0}
                  fallback={
                    <div class="text-[10.5px] text-[var(--status-emerald)]">
                      0 findings across {rep().filesScanned} scanned file(s).
                    </div>
                  }
                >
                  <div class="space-y-1 max-h-40 overflow-y-auto text-[10.5px]">
                    <For each={rep().findings.slice(0, 30)}>
                      {(f) => (
                        <div class="px-2 py-1 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] flex flex-wrap items-center justify-between gap-2">
                          <div class="min-w-0 flex items-center gap-1.5">
                            <span
                              class="omnia-badge text-[9.5px] uppercase shrink-0"
                              classList={{
                                'text-[var(--status-coral)] border-[var(--status-coral)]':
                                  f.severity.toLowerCase() === 'error' || f.severity.toLowerCase() === 'high',
                                'text-[var(--accent-amber)]':
                                  f.severity.toLowerCase() !== 'error' && f.severity.toLowerCase() !== 'high',
                              }}
                            >
                              {f.check} · {f.severity}
                            </span>
                            <span class="text-[var(--ink-primary)] truncate">
                              {maskText(f.message, privacyMask())}
                            </span>
                          </div>
                          <span class="text-[10px] text-[var(--ink-muted)] shrink-0">
                            {maskText(f.file, privacyMask())}
                            {f.line ? `:${f.line}` : ''}
                          </span>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
              </div>
            )}
          </Show>
        </div>
      </section>

      {/* Steer #32: Long-Horizon Continuity, LSM Context-Memory Kernel & <= 2.5 KB Hydrator Card */}
      <section
        data-testid="omnia-continuity-kernel-card"
        class="omnia-surface-panel rounded-lg p-4 space-y-4 border-[var(--border-accent)] min-w-0"
      >
        <div class="flex flex-wrap items-center justify-between gap-2 min-w-0">
          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <Database class="w-4 h-4 text-[var(--accent-cyan)] shrink-0" />
            <span class="font-bold text-[13px] text-[var(--ink-primary)]">
              Long-Horizon Continuity, 4-Layer LSM Context Kernel &amp; Session Hydrator
            </span>
            <span
              class="omnia-badge font-mono-num text-[10px]"
              classList={{
                'text-[var(--status-emerald)]': normalizedContextStatus().prefix0Invariant,
                'text-[var(--accent-amber)]': !normalizedContextStatus().prefix0Invariant,
              }}
            >
              Prefix-0 Invariant: {normalizedContextStatus().prefix0Invariant ? 'LOCKED' : 'CHECK'}
            </span>
            <span class="omnia-badge font-mono-num text-[10px] text-[var(--accent-cyan)]">
              CAS v{normalizedContextStatus().headVersion}
            </span>
            <span class="omnia-badge font-mono-num text-[10px] text-[var(--accent-amber)]">
              Ratio {normalizedContextStatus().ratio.toFixed(2)}x
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-1.5 shrink-0">
            <button
              type="button"
              data-testid="omnia-ctx-compress-toggle"
              aria-expanded={compressDrawerOpen()}
              class="omnia-btn text-[11px]"
              onClick={() => setCompressDrawerOpen(!compressDrawerOpen())}
            >
              <Layers class="w-3.5 h-3.5 text-[var(--accent-amber)]" />
              <span>{compressDrawerOpen() ? 'Hide Compress Note' : 'Compress Note'}</span>
            </button>
            <button
              type="button"
              data-testid="omnia-ctx-hydrate-btn"
              disabled={hydrateBusy()}
              class="omnia-btn omnia-btn-primary text-[11px]"
              onClick={() => void runHydrateSession()}
            >
              <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': hydrateBusy() }} />
              <span>{hydrateBusy() ? 'Hydrating...' : 'Hydrate Session (<= 2.5 KB)'}</span>
            </button>
          </div>
        </div>

        {/* Live CAS Task Graph Counters + Pure-SVG LSM Tier Breakdown Bar (L0/L1/L2/L3) */}
        <div class="grid grid-cols-1 xl:grid-cols-2 gap-3 text-[11.5px] font-mono-num min-w-0">
          <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-2 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2 text-[10.5px]">
              <span class="uppercase font-semibold text-[var(--ink-muted)]">
                LSM Context-Memory Tiers (L0 / L1 / L2 / L3)
              </span>
              <span class="text-[var(--ink-secondary)]">
                {normalizedContextStatus().blockCount} blocks · {formatBytes(normalizedContextStatus().compBytes)} /{' '}
                {formatBytes(normalizedContextStatus().rawBytes)}
              </span>
            </div>

            {(() => {
              const st = () => normalizedContextStatus();
              const total = () => Math.max(1, st().l0 + st().l1 + st().l2 + st().l3);
              const barW = 420;
              const segs = () => {
                const counts = [
                  { id: 'L0_RAW', label: 'L0', count: st().l0, fill: 'var(--accent-cyan)' },
                  { id: 'L1_CAPTURE', label: 'L1', count: st().l1, fill: 'var(--status-emerald)' },
                  { id: 'L2_DISTILL', label: 'L2', count: st().l2, fill: 'var(--accent-amber)' },
                  { id: 'L3_CONDENSE', label: 'L3', count: st().l3, fill: 'var(--ink-secondary)' },
                ];
                let cursor = 0;
                return counts.map((c) => {
                  const w = st().l0 + st().l1 + st().l2 + st().l3 > 0 ? (c.count / total()) * barW : 0;
                  const seg = { ...c, x: cursor, w };
                  cursor += w;
                  return seg;
                });
              };
              return (
                <div class="space-y-1.5">
                  <svg
                    data-testid="omnia-lsm-tier-svg"
                    role="img"
                    aria-label="LSM Context-Memory tier distribution across L0, L1, L2, and L3"
                    viewBox="0 0 420 20"
                    class="w-full h-5 block rounded overflow-hidden"
                  >
                    <rect
                      x="0"
                      y="2"
                      width={barW}
                      height="16"
                      rx="3"
                      fill="var(--bg-panel)"
                      stroke="var(--border-subtle)"
                      stroke-width="1"
                    />
                    <For each={segs()}>
                      {(seg) => (
                        <Show when={seg.w > 0}>
                          <rect
                            x={seg.x}
                            y="2"
                            width={Math.max(3, seg.w)}
                            height="16"
                            fill={seg.fill}
                            stroke="var(--bg-canvas)"
                            stroke-width="1"
                          />
                        </Show>
                      )}
                    </For>
                  </svg>
                  <div class="flex flex-wrap gap-1.5 text-[10px]">
                    <span class="omnia-badge text-[var(--accent-cyan)]">L0_RAW: {st().l0}</span>
                    <span class="omnia-badge text-[var(--status-emerald)]">L1_CAPTURE: {st().l1}</span>
                    <span class="omnia-badge text-[var(--accent-amber)]">L2_DISTILL: {st().l2}</span>
                    <span class="omnia-badge text-[var(--ink-secondary)]">L3_CONDENSE: {st().l3}</span>
                  </div>
                </div>
              );
            })()}
          </div>

          <div class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-2 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2 text-[10.5px]">
              <span class="uppercase font-semibold text-[var(--ink-muted)]">
                CAS-Leased Task Graph &amp; Bi-Temporal Decisions
              </span>
              <span class="text-[var(--accent-cyan)]">headVersion: {normalizedContextStatus().headVersion}</span>
            </div>
            <div class="grid grid-cols-2 sm:grid-cols-5 gap-1.5 text-[10.5px]">
              <div class="p-2 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)]">
                <div class="text-[9.5px] text-[var(--ink-muted)]">READY</div>
                <div class="font-bold text-[13px] text-[var(--accent-cyan)]">{normalizedContextStatus().pending}</div>
              </div>
              <div class="p-2 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)]">
                <div class="text-[9.5px] text-[var(--ink-muted)]">CLAIMED</div>
                <div class="font-bold text-[13px] text-[var(--accent-amber)]">{normalizedContextStatus().inProgress}</div>
              </div>
              <div class="p-2 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)]">
                <div class="text-[9.5px] text-[var(--ink-muted)]">VERIFIED</div>
                <div class="font-bold text-[13px] text-[var(--status-emerald)]">{normalizedContextStatus().verified}</div>
              </div>
              <div class="p-2 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)]">
                <div class="text-[9.5px] text-[var(--ink-muted)]">BLOCKED</div>
                <div class="font-bold text-[13px] text-[var(--status-coral)]">{normalizedContextStatus().blocked}</div>
              </div>
              <div class="p-2 rounded bg-[var(--bg-panel)] border border-[var(--border-subtle)]">
                <div class="text-[9.5px] text-[var(--ink-muted)]">DECISIONS</div>
                <div class="font-bold text-[13px] text-[var(--ink-primary)]">{normalizedContextStatus().activeDecisions}</div>
              </div>
            </div>
          </div>
        </div>

        {/* Quick Compress Note Drawer */}
        <Show when={compressDrawerOpen()}>
          <div
            data-testid="omnia-ctx-compress-drawer"
            class="p-3 rounded border border-[var(--border-accent)] bg-[var(--bg-canvas)] space-y-2 text-[11.5px] font-mono-num min-w-0"
          >
            <div class="font-semibold text-[12px] text-[var(--ink-primary)]">
              Compress Note into Reversible SHA-256 LSM Store (POST /api/v5/context/compress)
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-4 gap-2">
              <input
                type="text"
                data-testid="omnia-ctx-compress-label"
                aria-label="Context block label"
                value={compressLabel()}
                onInput={(e) => setCompressLabel(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                }}
                placeholder="label (e.g. wave3-receipt)"
                class="rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-1 text-[11px] text-[var(--ink-primary)]"
              />
              <select
                aria-label="LSM tier"
                value={compressTier()}
                onChange={(e) => setCompressTier(e.currentTarget.value)}
                class="rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-1 text-[11px] text-[var(--ink-primary)]"
              >
                <option value="L0_RAW">L0_RAW</option>
                <option value="L1_CAPTURE">L1_CAPTURE</option>
                <option value="L2_DISTILL">L2_DISTILL</option>
                <option value="L3_CONDENSE">L3_CONDENSE</option>
              </select>
              <select
                aria-label="Crush mode"
                value={compressCrushMode()}
                onChange={(e) => setCompressCrushMode(e.currentTarget.value)}
                class="rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-1 text-[11px] text-[var(--ink-primary)]"
              >
                <option value="auto">crush: auto</option>
                <option value="json-fold">crush: json-fold</option>
                <option value="code-trim">crush: code-trim</option>
                <option value="log-select">crush: log-select</option>
              </select>
              <input
                type="text"
                aria-label="Comma-separated tags"
                value={compressTags()}
                onInput={(e) => setCompressTags(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                }}
                placeholder="tags (comma-separated)"
                class="rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2 py-1 text-[11px] text-[var(--ink-primary)]"
              />
            </div>
            <textarea
              rows={3}
              data-testid="omnia-ctx-compress-raw"
              aria-label="Raw note or log payload"
              value={compressRawText()}
              onInput={(e) => setCompressRawText(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                  e.preventDefault();
                  void runCompressContextNote();
                }
              }}
              placeholder="Paste architecture decisions, command receipts, commit SHAs, or error logs (exact anchors extracted automatically)..."
              class="w-full rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[11px] text-[var(--ink-primary)]"
            />
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="text-[10.5px] text-[var(--accent-cyan)]">
                {compressMsg() ? maskText(compressMsg(), privacyMask()) : 'Exact SHA-256 reversible raw storage.'}
              </span>
              <button
                type="button"
                data-testid="omnia-ctx-compress-submit"
                disabled={compressBusy()}
                class="omnia-btn omnia-btn-primary text-[11px]"
                onClick={() => void runCompressContextNote()}
              >
                <span>{compressBusy() ? 'Compressing...' : 'Compress & Store'}</span>
              </button>
            </div>
          </div>
        </Show>

        {/* Cold-Start Resume Brief Output (<= 2560 B) */}
        <Show when={hydrateError()}>
          <div class="px-3 py-1.5 rounded border border-[var(--status-coral)] bg-[var(--status-coral-dim)] text-[11px] font-mono-num text-[var(--status-coral)]">
            {maskText(hydrateError(), privacyMask())}
          </div>
        </Show>

        <Show when={normalizedHydrate()}>
          {(brief) => (
            <div
              data-testid="omnia-ctx-hydrate-brief"
              class="p-3 rounded border border-[var(--status-emerald)] bg-[var(--bg-canvas)] space-y-2 text-[11.5px] font-mono-num min-w-0"
            >
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="font-semibold text-[var(--status-emerald)]">Cold-Start Resume Brief</span>
                  <span
                    class="omnia-badge text-[10px]"
                    classList={{
                      'text-[var(--status-emerald)]': brief().bytes <= brief().maxBytes,
                      'text-[var(--status-coral)] border-[var(--status-coral)]': brief().bytes > brief().maxBytes,
                    }}
                  >
                    {brief().bytes} / {brief().maxBytes} B
                  </span>
                  <span class="omnia-badge text-[10px] text-[var(--accent-cyan)]">
                    CAS v{brief().headVersion} · {brief().blockCount} blocks
                  </span>
                </div>
                <button
                  type="button"
                  data-testid="omnia-ctx-copy-brief"
                  class="omnia-btn px-2 py-0.5 text-[10.5px]"
                  onClick={() => {
                    void navigator.clipboard?.writeText(brief().markdown).catch(() => {});
                    setHydrateCopied(true);
                  }}
                >
                  <Copy class="w-3 h-3 text-[var(--accent-cyan)]" />
                  <span>{hydrateCopied() ? 'Copied Brief!' : 'Copy for New Session'}</span>
                </button>
              </div>
              <pre class="p-2.5 rounded border border-[var(--border-subtle)] bg-[var(--bg-code)] text-[10.5px] max-h-56 overflow-auto whitespace-pre-wrap m-0">
                {maskText(brief().markdown, privacyMask())}
              </pre>
            </div>
          )}
        </Show>

        {/* Hybrid Semantic + Exact-Needle Context Search */}
        <div
          data-testid="omnia-ctx-search"
          class="p-3 rounded border border-[var(--border-subtle)] bg-[var(--bg-canvas)] space-y-2 text-[11.5px] font-mono-num min-w-0"
        >
          <div class="flex flex-wrap items-center justify-between gap-2 text-[11px]">
            <span class="font-semibold text-[var(--ink-primary)] flex items-center gap-1.5">
              <Search class="w-3.5 h-3.5 text-[var(--accent-cyan)]" />
              <span>Hybrid Semantic + Exact-Needle Context Search (POST /api/v5/context/search)</span>
            </span>
            <Show when={ctxSearchTotal() !== null}>
              <span class="text-[10.5px] text-[var(--ink-muted)]">{ctxSearchTotal()} hit(s)</span>
            </Show>
          </div>

          <div class="flex flex-wrap items-center gap-2 min-w-0">
            <input
              type="text"
              data-testid="omnia-ctx-search-input"
              aria-label="Search LSM context blocks"
              value={ctxSearchQuery()}
              onInput={(e) => setCtxSearchQuery(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void runContextSearch();
                }
              }}
              placeholder="Search exact commit SHA, error code, DOD-ID, file path, or concept..."
              class="flex-1 min-w-[200px] rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] px-2.5 py-1.5 text-[11.5px] text-[var(--ink-primary)]"
            />
            <button
              type="button"
              data-testid="omnia-ctx-search-btn"
              disabled={ctxSearchBusy()}
              class="omnia-btn text-[11.5px] shrink-0"
              onClick={() => void runContextSearch()}
            >
              <Search class="w-3.5 h-3.5" />
              <span>{ctxSearchBusy() ? 'Searching...' : 'Search Blocks'}</span>
            </button>
          </div>

          <Show when={ctxSearchError()}>
            <div class="px-2.5 py-1 rounded border border-[var(--status-coral)] bg-[var(--status-coral-dim)] text-[10.5px] text-[var(--status-coral)]">
              {maskText(ctxSearchError(), privacyMask())}
            </div>
          </Show>

          <Show when={ctxSearchHits().length > 0}>
            <div class="space-y-1.5 max-h-48 overflow-y-auto text-[10.5px]">
              <For each={ctxSearchHits()}>
                {(hit) => {
                  const id = () => String(hit.blockId ?? hit.block_id ?? hit.id ?? 'block');
                  const mk = () => String(hit.matchKind ?? hit.match_kind ?? 'summary').toLowerCase();
                  const anchors = () => {
                    const raw = hit.matchedAnchors ?? hit.matched_anchors;
                    return Array.isArray(raw) ? raw.map(String) : [];
                  };
                  return (
                    <div class="p-2 rounded border border-[var(--border-subtle)] bg-[var(--bg-panel)] space-y-1">
                      <div class="flex flex-wrap items-center justify-between gap-1.5">
                        <div class="flex flex-wrap items-center gap-1.5">
                          <span class="omnia-badge text-[10px] text-[var(--ink-primary)] font-bold">{id()}</span>
                          <span class="omnia-badge text-[10px] text-[var(--ink-secondary)]">
                            {String(hit.tier ?? 'L1_CAPTURE')}
                          </span>
                          <span
                            class="omnia-badge text-[9.5px] uppercase font-bold"
                            classList={{
                              'text-[var(--status-emerald)] border-[var(--status-emerald)]': mk() === 'exact_needle',
                              'text-[var(--accent-amber)] border-[var(--accent-amber)]': mk() === 'anchor',
                              'text-[var(--accent-cyan)]': mk() !== 'exact_needle' && mk() !== 'anchor',
                            }}
                          >
                            {mk()}
                          </span>
                        </div>
                        <Show when={typeof hit.score === 'number'}>
                          <span class="text-[10px] text-[var(--accent-cyan)]">
                            score {Number(hit.score).toFixed(3)}
                          </span>
                        </Show>
                      </div>
                      <Show when={hit.summary}>
                        <div class="text-[var(--ink-secondary)] leading-snug">
                          {maskText(String(hit.summary), privacyMask())}
                        </div>
                      </Show>
                      <Show when={anchors().length > 0}>
                        <div class="flex flex-wrap gap-1">
                          <For each={anchors().slice(0, 8)}>
                            {(anc) => (
                              <span class="omnia-badge text-[9.5px] text-[var(--accent-amber)]">
                                {maskText(anc, privacyMask())}
                              </span>
                            )}
                          </For>
                        </div>
                      </Show>
                    </div>
                  );
                }}
              </For>
            </div>
          </Show>
        </div>
      </section>
    </div>
  );
}
