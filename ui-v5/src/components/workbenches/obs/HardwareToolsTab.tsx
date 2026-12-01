import { For, Show, createEffect, createMemo, createSignal, onMount } from 'solid-js';
import { ChevronDown, ChevronRight } from 'lucide-solid';
import { api } from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { studioV5 } from '@/lib/studio';
import { health, privacyMask } from '@/state/studio';
import { maskJson, maskText } from '@/utils/privacy';
import { formatBytes } from '@/utils/stats';

function DisclosureSection(props: {
  id: string;
  title: string;
  subtitle: string;
  defaultOpen?: boolean;
  children: any;
}) {
  const [open, setOpen] = createSignal(Boolean(props.defaultOpen));
  return (
    <section data-testid={`hw-section-${props.id}`} class="card">
      <button
        type="button"
        aria-expanded={open()}
        class="card__header w-full text-left cursor-pointer bg-transparent border-0"
        style={{ 'border-bottom': open() ? '1px solid var(--line-1)' : '0' }}
        onClick={() => setOpen((v) => !v)}
      >
        <div>
          <h2 class="card__title">{props.title}</h2>
          <p class="text-[12px] text-[var(--text-3)] m-0">{props.subtitle}</p>
        </div>
        <span class="text-[var(--text-3)] shrink-0">
          <Show when={open()} fallback={<ChevronRight class="w-4 h-4" />}>
            <ChevronDown class="w-4 h-4" />
          </Show>
        </span>
      </button>
      <Show when={open()}>
        <div class="card__body space-y-4">{props.children}</div>
      </Show>
    </section>
  );
}

export function HardwareToolsTab(props: { refreshSeq: number }) {
  // 1. Host Hardware, Disks, WAL & Ports
  const [snapshot, setSnapshot] = createSignal<Record<string, unknown> | null>(null);
  const [nvidia, setNvidia] = createSignal<Record<string, unknown> | null>(null);
  const [hostBusy, setHostBusy] = createSignal(false);

  // 2. LSM Continuity Kernel
  const [ctxStatus, setCtxStatus] = createSignal<Record<string, unknown> | null>(null);
  const [ctxBrief, setCtxBrief] = createSignal<Record<string, unknown> | null>(null);
  const [ctxQuery, setCtxQuery] = createSignal('');
  const [ctxSearchResult, setCtxSearchResult] = createSignal<Record<string, unknown> | null>(null);
  const [compressLabel, setCompressLabel] = createSignal('');
  const [compressText, setCompressText] = createSignal('');
  const [compressResult, setCompressResult] = createSignal<Record<string, unknown> | null>(null);

  // 3. Static Binary & Entropy Inspector
  const [inspectPath, setInspectPath] = createSignal('D:\\OmniaData\\build\\omnia-rust-native-release\\omnia.exe');
  const [inspectInlineName, setInspectInlineName] = createSignal('');
  const [inspectInlineText, setInspectInlineText] = createSignal('');
  const [inspectReport, setInspectReport] = createSignal<Record<string, unknown> | null>(null);
  const [inspectBusy, setInspectBusy] = createSignal(false);

  // 4. Calc, Verifier, Bridge, OS Snapshot, Design Audit
  const [calcExpr, setCalcExpr] = createSignal('16 GiB in MB');
  const [calcResult, setCalcResult] = createSignal<Record<string, unknown> | null>(null);
  const [verifyPath, setVerifyPath] = createSignal('docs/workspace/GOAL.md');
  const [verifyResult, setVerifyResult] = createSignal<Record<string, unknown> | null>(null);
  const [bridgeResult, setBridgeResult] = createSignal<Record<string, unknown> | null>(null);
  const [osSnapResult, setOsSnapResult] = createSignal<Record<string, unknown> | null>(null);
  const [designPath, setDesignPath] = createSignal('ui-v5/src/styles/tokens.css');
  const [designResult, setDesignResult] = createSignal<Record<string, unknown> | null>(null);
  const [toolNote, setToolNote] = createSignal('');

  const loadHostAndContext = async () => {
    setHostBusy(true);
    const [sysRes, nvRes, ctxRes] = await Promise.all([
      api.getSystemSnapshot(privacyMask()),
      health.runtimeReachable ? api.getNvidiaHardware() : Promise.resolve(null),
      studioV5.getContextStatus(),
    ]);
    if (sysRes.ok) setSnapshot(sysRes.data);
    if (nvRes?.ok) setNvidia(nvRes.data);
    if (ctxRes.ok) {
      setCtxStatus((ctxRes.data.status as Record<string, unknown>) ?? ctxRes.data);
    }
    setHostBusy(false);
  };

  onMount(() => void loadHostAndContext());

  createEffect(() => {
    props.refreshSeq;
    privacyMask();
    void loadHostAndContext();
  });

  const hostObj = createMemo(() => {
    const s = snapshot() ?? {};
    return (s.host && typeof s.host === 'object' ? s.host : s) as Record<string, unknown>;
  });

  const hwObj = createMemo(() => {
    const h = hostObj();
    return (h.hardware && typeof h.hardware === 'object' ? h.hardware : h) as Record<string, unknown>;
  });

  const ramSummary = createMemo(() => {
    const h = hostObj();
    const hw = hwObj();
    const total = Number(hw.total_ram_bytes ?? hw.totalRamBytes ?? h.totalMemoryBytes ?? h.total_memory_bytes ?? 0);
    const avail = Number(hw.available_ram_bytes ?? hw.availableRamBytes ?? h.availableMemoryBytes ?? h.available_memory_bytes ?? 0);
    const used = Math.max(0, total - avail);
    const pct = total > 0 ? Math.round((used / total) * 100) : 0;
    return { total, used, pct };
  });

  const disks = createMemo(() => {
    const d = hostObj().disks ?? snapshot()?.disks;
    return Array.isArray(d) ? (d as Array<Record<string, unknown>>) : [];
  });

  const walFiles = createMemo(() => {
    const s = snapshot();
    const sq = s?.sqlite && typeof s.sqlite === 'object' ? (s.sqlite as Record<string, unknown>) : null;
    const w = sq?.files ?? s?.sqliteWal ?? s?.walFiles ?? s?.sqlite_wal;
    return Array.isArray(w) ? (w as Array<Record<string, unknown>>) : [];
  });

  const ports = createMemo(() => {
    const p = hostObj().listeningPorts ?? hostObj().listening_ports ?? snapshot()?.listeningPorts;
    return Array.isArray(p) ? (p as Array<Record<string, unknown>>) : [];
  });

  const handleHydrate = async () => {
    const res = await studioV5.hydrateContextSession();
    if (res.ok) {
      setCtxBrief((res.data.brief as Record<string, unknown>) ?? res.data);
      setToolNote('');
    } else {
      setToolNote(`Hydrate error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleCtxSearch = async () => {
    const q = ctxQuery().trim();
    if (!q) return;
    const res = await studioV5.searchContextBlocks(q, 12);
    if (res.ok) {
      setCtxSearchResult((res.data.result as Record<string, unknown>) ?? res.data);
      setToolNote('');
    } else {
      setToolNote(`Context search error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleCompress = async () => {
    if (!compressText().trim()) return;
    const res = await studioV5.compressContextBlock({
      label: compressLabel().trim() || 'studio-note',
      rawText: compressText(),
      tier: 'L1_CAPTURE',
    });
    if (res.ok) {
      setCompressResult((res.data.block as Record<string, unknown>) ?? res.data);
      setCompressLabel('');
      setCompressText('');
      void loadHostAndContext();
    } else {
      setToolNote(`Compress error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleInspect = async () => {
    setInspectBusy(true);
    const inline = inspectInlineText().trim();
    const res = await studioV5.inspectArtifact(
      inline
        ? { inlineName: inspectInlineName().trim() || 'inline-snippet.txt', inlineText: inline }
        : { path: inspectPath().trim() },
    );
    if (res.ok) {
      setInspectReport((res.data.report as Record<string, unknown>) ?? (res.data as Record<string, unknown>));
      setToolNote('');
    } else {
      setToolNote(`Inspect error (${res.error.code}): ${res.error.message}`);
    }
    setInspectBusy(false);
  };

  const handleEvalCalc = async () => {
    if (!calcExpr().trim()) return;
    const res = await studioV5.evalCalc(calcExpr().trim());
    if (res.ok) setCalcResult(res.data as Record<string, unknown>);
    else setToolNote(`Calc error (${res.error.code}): ${res.error.message}`);
  };

  const handleVerify = async () => {
    const res = await studioV5.runDeterministicVerify({ path: verifyPath().trim() || undefined });
    if (res.ok) setVerifyResult((res.data.report as Record<string, unknown>) ?? res.data);
    else setToolNote(`Verify error (${res.error.code}): ${res.error.message}`);
  };

  const handleBridge = async () => {
    const res = await studioV5.getTriTargetBridge();
    if (res.ok) setBridgeResult((res.data.report as Record<string, unknown>) ?? res.data);
    else setToolNote(`Bridge error (${res.error.code}): ${res.error.message}`);
  };

  const handleOsSnap = async () => {
    const res = await studioV5.getOsSnapshot();
    if (res.ok) setOsSnapResult((res.data.snapshot as Record<string, unknown>) ?? res.data);
    else setToolNote(`OS probe error (${res.error.code}): ${res.error.message}`);
  };

  const handleDesignAudit = async () => {
    const res = await studioV5.auditDesignTokens({ path: designPath().trim() || undefined });
    if (res.ok) setDesignResult((res.data.report as Record<string, unknown>) ?? res.data);
    else setToolNote(`Design audit error (${res.error.code}): ${res.error.message}`);
  };

  return (
    <div data-testid="obs-system-tab" class="space-y-4">
      <Show when={toolNote()}>
        <div class="banner banner--warn">{maskText(toolNote(), privacyMask())}</div>
      </Show>

      {/* 1. Host Hardware, Disks, WAL & Ports */}
      <DisclosureSection
        id="host"
        title="Host Hardware, Disks, WAL & Ports"
        subtitle="CPU, memory, GPU/VRAM, storage volumes, SQLite WAL files, and active listening ports."
        defaultOpen
      >
        <div class="flex justify-end">
          <button type="button" class="btn btn--sm" disabled={hostBusy()} onClick={() => void loadHostAndContext()}>
            {hostBusy() ? 'Refreshing…' : 'Refresh Hardware'}
          </button>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div class="card card--pad">
            <div class="text-[12px] text-[var(--text-3)]">CPU</div>
            <div class="mt-1 text-[14px] font-semibold text-[var(--text-1)] truncate">
              {String(hostObj().cpuModel ?? hostObj().cpu_model ?? hostObj().cpuBrand ?? 'Windows x64 Host')}
            </div>
            <div class="mt-1 text-[12px] text-[var(--text-3)] tabular-nums">
              {String(hwObj().logical_cpus ?? hwObj().logicalCpus ?? hostObj().logicalCores ?? '—')} logical cores
            </div>
          </div>

          <div class="card card--pad space-y-1.5">
            <div class="text-[12px] text-[var(--text-3)]">System Memory</div>
            <div class="text-[14px] font-semibold text-[var(--text-1)] tabular-nums">
              {formatBytes(ramSummary().used)} / {formatBytes(ramSummary().total)}
            </div>
            <div class="meter">
              <div class="meter__fill meter__fill--accent" style={{ width: `${ramSummary().pct}%` }} />
            </div>
            <div class="text-[12px] text-[var(--text-3)] tabular-nums">{ramSummary().pct}% used</div>
          </div>

          <div class="card card--pad">
            <div class="text-[12px] text-[var(--text-3)]">GPU / VRAM</div>
            <div class="mt-1 text-[14px] font-semibold text-[var(--text-1)] truncate">
              {String(nvidia()?.name ?? nvidia()?.gpuName ?? hostObj().gpuModel ?? 'WDDM / DirectX')}
            </div>
            <div class="mt-1 text-[12px] text-[var(--text-3)] tabular-nums">
              {String(hwObj().total_vram_mb ?? hwObj().totalVramMb ?? nvidia()?.vramMb ?? '—')} MB VRAM
            </div>
          </div>
        </div>

        <Show when={disks().length > 0}>
          <StructuredPayloadView title="Disks" data={maskJson(disks(), privacyMask())} compact />
        </Show>
        <Show when={walFiles().length > 0}>
          <StructuredPayloadView title="SQLite WAL Files" data={maskJson(walFiles(), privacyMask())} compact />
        </Show>
        <Show when={ports().length > 0}>
          <StructuredPayloadView title="Listening Ports" data={maskJson(ports(), privacyMask())} compact />
        </Show>
      </DisclosureSection>

      {/* 2. LSM Continuity Kernel */}
      <DisclosureSection
        id="continuity"
        title="LSM Continuity Kernel"
        subtitle="Inspect context blocks, hydrate a <=2.5 KB resume brief, search exact needles, or compress notes."
      >
        <div class="flex flex-wrap items-center gap-2">
          <button type="button" class="btn btn--primary" onClick={() => void handleHydrate()}>
            Hydrate Resume Brief
          </button>
          <input
            type="text"
            placeholder="Search LSM blocks…"
            value={ctxQuery()}
            onInput={(e) => setCtxQuery(e.currentTarget.value)}
            class="input w-64"
          />
          <button type="button" class="btn" onClick={() => void handleCtxSearch()}>
            Search
          </button>
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
          <input
            type="text"
            placeholder="Block label"
            value={compressLabel()}
            onInput={(e) => setCompressLabel(e.currentTarget.value)}
            class="input"
          />
          <input
            type="text"
            placeholder="Raw text to compress into L1_CAPTURE"
            value={compressText()}
            onInput={(e) => setCompressText(e.currentTarget.value)}
            class="input sm:col-span-2"
          />
        </div>
        <div>
          <button type="button" class="btn" onClick={() => void handleCompress()}>
            Compress Block
          </button>
        </div>

        <Show when={ctxStatus()}>
          <StructuredPayloadView title="Kernel Status" data={maskJson(ctxStatus(), privacyMask())} compact />
        </Show>
        <Show when={ctxBrief()}>
          <StructuredPayloadView title="Hydration Brief" data={maskJson(ctxBrief(), privacyMask())} compact />
        </Show>
        <Show when={ctxSearchResult()}>
          <StructuredPayloadView title="Search Hits" data={maskJson(ctxSearchResult(), privacyMask())} compact />
        </Show>
        <Show when={compressResult()}>
          <StructuredPayloadView title="Compressed Block" data={maskJson(compressResult(), privacyMask())} compact />
        </Show>
      </DisclosureSection>

      {/* 3. Static Binary & Entropy Inspector */}
      <DisclosureSection
        id="inspector"
        title="Static Binary & Entropy Inspector"
        subtitle="Inspect PE/ELF/Mach-O/WASM/GGUF/ZIP/SQLite artifacts and Shannon entropy without execution."
      >
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
          <input
            type="text"
            placeholder="Artifact file path"
            value={inspectPath()}
            onInput={(e) => setInspectPath(e.currentTarget.value)}
            class="input sm:col-span-2"
          />
          <button type="button" class="btn btn--primary" disabled={inspectBusy()} onClick={() => void handleInspect()}>
            {inspectBusy() ? 'Inspecting…' : 'Inspect Artifact'}
          </button>
        </div>
        <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
          <input
            type="text"
            placeholder="Optional inline filename"
            value={inspectInlineName()}
            onInput={(e) => setInspectInlineName(e.currentTarget.value)}
            class="input"
          />
          <input
            type="text"
            placeholder="Optional inline text snippet (overrides path when non-empty)"
            value={inspectInlineText()}
            onInput={(e) => setInspectInlineText(e.currentTarget.value)}
            class="input sm:col-span-2"
          />
        </div>
        <Show when={inspectReport()}>
          <StructuredPayloadView title="Inspection Report" data={maskJson(inspectReport(), privacyMask())} compact />
        </Show>
      </DisclosureSection>

      {/* 4. Deterministic Calc, 7-Gate Verifier & Tri-Target Bridge */}
      <DisclosureSection
        id="utilities"
        title="Deterministic Calc, 7-Gate Verifier & Tri-Target Bridge"
        subtitle="Run deterministic math/VRAM/KV-cache calculations, 7-gate file verification, OS probe, and WCAG token audit."
      >
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <div class="flex gap-2">
            <input
              type="text"
              value={calcExpr()}
              onInput={(e) => setCalcExpr(e.currentTarget.value)}
              placeholder="e.g. kv_cache(32, 32, 128, 8192, 2)"
              class="input"
            />
            <button type="button" class="btn shrink-0" onClick={() => void handleEvalCalc()}>
              Eval Calc
            </button>
          </div>

          <div class="flex gap-2">
            <input
              type="text"
              value={verifyPath()}
              onInput={(e) => setVerifyPath(e.currentTarget.value)}
              placeholder="Path to verify"
              class="input"
            />
            <button type="button" class="btn shrink-0" onClick={() => void handleVerify()}>
              Run 7-Gate Verify
            </button>
          </div>

          <div class="flex gap-2">
            <input
              type="text"
              value={designPath()}
              onInput={(e) => setDesignPath(e.currentTarget.value)}
              placeholder="CSS/token path for WCAG audit"
              class="input"
            />
            <button type="button" class="btn shrink-0" onClick={() => void handleDesignAudit()}>
              Audit Tokens
            </button>
          </div>

          <div class="flex gap-2">
            <button type="button" class="btn" onClick={() => void handleBridge()}>
              Tri-Target Bridge
            </button>
            <button type="button" class="btn" onClick={() => void handleOsSnap()}>
              OS Snapshot
            </button>
          </div>
        </div>

        <Show when={calcResult()}>
          <StructuredPayloadView title="Calc Result" data={maskJson(calcResult(), privacyMask())} compact />
        </Show>
        <Show when={verifyResult()}>
          <StructuredPayloadView title="7-Gate Verification" data={maskJson(verifyResult(), privacyMask())} compact />
        </Show>
        <Show when={designResult()}>
          <StructuredPayloadView title="WCAG Design Audit" data={maskJson(designResult(), privacyMask())} compact />
        </Show>
        <Show when={bridgeResult()}>
          <StructuredPayloadView title="Tri-Target Bridge" data={maskJson(bridgeResult(), privacyMask())} compact />
        </Show>
        <Show when={osSnapResult()}>
          <StructuredPayloadView title="OS Snapshot" data={maskJson(osSnapResult(), privacyMask())} compact />
        </Show>
      </DisclosureSection>
    </div>
  );
}
