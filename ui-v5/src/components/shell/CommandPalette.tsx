import { For, Show, createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import { Calculator, Command, Contrast, Copy, Search, Sparkles } from 'lucide-solid';
import {
  type CalcEvalResponse,
  type OmniSearchResultItem,
  type OmniSearchSourceCounts,
  studioV5,
} from '@/lib/studio';
import {
  activeSessionId,
  applyTheme,
  commandPaletteOpen,
  compactActiveSession,
  composerDraft,
  contrastPref,
  exportActiveSession,
  flashNotice,
  messages,
  modelCatalog,
  modelConfig,
  motionPref,
  openObservabilityTab,
  openQuoteBtw,
  openRewindPreview,
  openWorkbench,
  privacyMask,
  refreshResearchSources,
  researchDrawerOpen,
  researchSources,
  selectAndLoadSession,
  selectStudioPersona,
  sessions,
  setCommandPaletteOpen,
  setComposerDraft,
  setResearchDrawerOpen,
  setSteerDrawerOpen,
  setTopMode,
  steerDrawerOpen,
  studioPersonas,
  toggleCanvasDrawer,
  toggleContrastMode,
  togglePrivacyMask,
  toggleReducedMotion,
  topMode,
  triggerDnsBenchmark,
  triggerQuickSpeedtest,
  triggerV5Export,
  updateDualModelConfig,
  workbenchTab,
  workspaceTree,
} from '@/state/studio';
import type { CommandAction } from '@/types';
import { LATEX_15_TEMPLATES } from '@/utils/markdown';

export type PaletteScopeId =
  | 'all'
  | 'commands'
  | 'chats'
  | 'workbenches'
  | 'messages'
  | 'files'
  | 'memory'
  | 'skills'
  | 'library'
  | 'providers'
  | 'models';

export interface PaletteScopeDef {
  id: PaletteScopeId;
  label: string;
  prefix: string;
  hint: string;
}

/**
 * 11-Scope Power-User Command Palette with 10 single-character power prefixes
 * (`> @ # ? ~ % & ! : ^`) plus `All` default scope.
 */
export const PALETTE_SCOPES: PaletteScopeDef[] = [
  { id: 'all', label: 'All', prefix: '', hint: 'Search across all 11 Omnia scopes' },
  { id: 'commands', label: 'Commands', prefix: '>', hint: 'Modes, session actions, accessibility & hotkeys' },
  { id: 'chats', label: 'Chats', prefix: '@', hint: 'Jump directly to SQLite conversation sessions' },
  { id: 'workbenches', label: 'Workbenches', prefix: '#', hint: 'Switch Chat, Arena, Atelier, OmniDrive, Swarm, Lifecycle' },
  { id: 'messages', label: 'Messages', prefix: '?', hint: 'Search turns inside the active conversation' },
  { id: 'files', label: 'Files', prefix: '~', hint: 'Jump to loaded workspace files in IDE mode' },
  { id: 'memory', label: 'Memory', prefix: '%', hint: 'Memory Vault, Persistent RAG & Deep Research sources' },
  { id: 'skills', label: 'Skills', prefix: '&', hint: '1,001-Skill Vault, Bilingual DAG & Gems/Personas' },
  { id: 'library', label: 'Library', prefix: '!', hint: 'LaTeX templates, Canvas drawer & session/observatory exports' },
  { id: 'providers', label: 'Providers', prefix: ':', hint: 'Observatory, Capability Matrix, Router Lab, DNS & Speedtest' },
  { id: 'models', label: 'Models', prefix: '^', hint: 'Switch active frontier model & WCAG themes' },
];

const PREFIX_TO_SCOPE = new Map<string, PaletteScopeId>(
  PALETTE_SCOPES.filter((s) => s.prefix).map((s) => [s.prefix, s.id]),
);

export interface ScopedCommandAction extends CommandAction {
  scope: Exclude<PaletteScopeId, 'all'>;
}

/**
 * Parse optional leading single-char scope prefix (`> @ # ? ~ % & ! : ^`).
 * Explicit prefix in query overrides the manual chip scope; otherwise falls back to manual scope.
 */
export function parseScopedQuery(
  rawQuery: string,
  manualScope: PaletteScopeId,
): { scope: PaletteScopeId; term: string; fromPrefix: boolean } {
  const trimmedStart = rawQuery.trimStart();
  if (trimmedStart.length > 0) {
    const first = trimmedStart[0];
    const matched = PREFIX_TO_SCOPE.get(first);
    if (matched) {
      return {
        scope: matched,
        term: trimmedStart.slice(1).trim(),
        fromPrefix: true,
      };
    }
  }
  return { scope: manualScope, term: rawQuery.trim(), fromPrefix: false };
}

/**
 * Contiguous substring match in title, group, or keywords ALWAYS ranks strictly above
 * non-contiguous subsequence matches, even at the end of a long keyword list.
 */
export function scoreCommandMatch(action: CommandAction, query: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 100;

  const title = action.title.toLowerCase();
  const group = action.group.toLowerCase();
  const keywords = action.keywords.toLowerCase();

  // Contiguous matches (tier >= 1000)
  const titleIdx = title.indexOf(q);
  if (titleIdx === 0) return 3000;
  if (titleIdx > 0) return 2400 - Math.min(titleIdx, 200);
  if (group.includes(q)) return 1800;
  const kwIdx = keywords.indexOf(q);
  if (kwIdx >= 0) return 1500 - Math.min(kwIdx, 400);

  // Non-contiguous subsequence match (strictly below 1000)
  const haystack = `${title} ${group} ${keywords}`;
  let qi = 0;
  for (let i = 0; i < haystack.length && qi < q.length; i++) {
    if (haystack[i] === q[qi]) qi++;
  }
  if (qi === q.length) return 400;
  return -1;
}

type PaletteProceedLevel = 'off' | 'standard' | 'full';

const CALC_FN_PREFIX_RE =
  /^(?:vram|kv_cache|bw_time|sin|cos|tan|asin|acos|atan|sinh|cosh|tanh|ln|log|log2|log10|exp|sqrt|cbrt|abs|floor|ceil|round|sign|gcd|lcm|fact|comb|perm|min|max|sum|mean|median|std|var|clamp|lerp|shannon_entropy|diff|deriv|integrate)\s*\(/i;
const CALC_RADIX_RE =
  /^0[xbo][0-9a-f_]+(?:\s*(?:<<|>>|[&|^+\-*/%]|xor|to\s+(?:hex|bin|oct|dec))\s*.+)?$/i;
const CALC_UNIT_CONV_RE =
  /^-?\d[\d_.,]*\s*[a-zA-Z/%°]+\s+(?:in|to)\s+[a-zA-Z/%°]+$/i;
const CALC_ARITH_CHARS_RE = /^[\d\s_.()+\-*/^%&|<>!~a-zA-Z,;=]+$/;

function extractPaletteCalcExpr(rawQuery: string, fromPrefix: boolean): string | null {
  const trimmed = rawQuery.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('=')) {
    const body = trimmed.slice(1).trim();
    return body.length > 0 ? body : null;
  }
  if (fromPrefix || trimmed.startsWith('/')) return null;
  if (CALC_FN_PREFIX_RE.test(trimmed)) return trimmed;
  if (CALC_RADIX_RE.test(trimmed)) return trimmed;
  if (CALC_UNIT_CONV_RE.test(trimmed)) return trimmed;
  if (
    CALC_ARITH_CHARS_RE.test(trimmed) &&
    /\d/.test(trimmed) &&
    /[+\-*/^%&|<>!]/.test(trimmed) &&
    !trimmed.includes('://') &&
    !trimmed.includes('\\')
  ) {
    return trimmed;
  }
  return null;
}

async function palettePostJson(
  url: string,
  body?: Record<string, unknown>,
  method: 'GET' | 'POST' = 'POST',
): Promise<{ ok: true; data: Record<string, unknown> } | { ok: false; message: string }> {
  try {
    const res = await fetch(url, {
      method,
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/json',
      },
      body: method === 'POST' ? JSON.stringify(body ?? {}) : undefined,
    });
    const text = await res.text();
    let data: Record<string, unknown> = {};
    if (text.trim()) {
      try {
        const parsed = JSON.parse(text);
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
          data = parsed as Record<string, unknown>;
        }
      } catch {
        data = { raw: text };
      }
    }
    if (!res.ok) {
      return { ok: false, message: String(data.message ?? data.error ?? `HTTP ${res.status}`) };
    }
    return { ok: true, data };
  } catch (err) {
    return { ok: false, message: err instanceof Error ? err.message : 'Network error' };
  }
}

export function CommandPalette() {
  const [query, setQuery] = createSignal('');
  const [manualScope, setManualScope] = createSignal<PaletteScopeId>('all');
  const [selectedIndex, setSelectedIndex] = createSignal(0);
  const [proceedPolicy, setProceedPolicy] = createSignal<PaletteProceedLevel>('standard');
  const [calcResult, setCalcResult] = createSignal<CalcEvalResponse | null>(null);
  const [calcBusy, setCalcBusy] = createSignal(false);
  const [calcCopied, setCalcCopied] = createSignal(false);
  const [omniResults, setOmniResults] = createSignal<OmniSearchResultItem[]>([]);
  const [omniSources, setOmniSources] = createSignal<OmniSearchSourceCounts | null>(null);
  const [omniLatencyMs, setOmniLatencyMs] = createSignal<number | null>(null);
  const [omniDecayEnabled, setOmniDecayEnabled] = createSignal(false);
  const [omniBusy, setOmniBusy] = createSignal(false);
  let inputRef: HTMLInputElement | undefined;
  let calcTimer: ReturnType<typeof setTimeout> | undefined;
  let calcReqSeq = 0;
  let omniTimer: ReturnType<typeof setTimeout> | undefined;
  let omniReqSeq = 0;

  onCleanup(() => {
    if (calcTimer !== undefined) clearTimeout(calcTimer);
    if (omniTimer !== undefined) clearTimeout(omniTimer);
  });

  const parsedQuery = createMemo(() => parseScopedQuery(query(), manualScope()));
  const calcExpr = createMemo(() => extractPaletteCalcExpr(query(), parsedQuery().fromPrefix));
  const activeScopeDef = createMemo(
    () => PALETTE_SCOPES.find((s) => s.id === parsedQuery().scope) ?? PALETTE_SCOPES[0],
  );

  const cycleScope = (delta: number) => {
    const curScope = parsedQuery().scope;
    const idx = PALETTE_SCOPES.findIndex((s) => s.id === curScope);
    const nextIdx = (idx + delta + PALETTE_SCOPES.length) % PALETTE_SCOPES.length;
    const next = PALETTE_SCOPES[nextIdx];
    setManualScope(next.id);
    if (parsedQuery().fromPrefix) {
      const stripped = parsedQuery().term;
      setQuery(next.prefix ? `${next.prefix} ${stripped}`.trimEnd() : stripped);
    }
    setSelectedIndex(0);
  };

  const selectScopeChip = (scopeId: PaletteScopeId) => {
    setManualScope(scopeId);
    if (parsedQuery().fromPrefix) {
      setQuery(parsedQuery().term);
    }
    setSelectedIndex(0);
    inputRef?.focus();
  };

  const allCommands = createMemo<ScopedCommandAction[]>(() => {
    const base: ScopedCommandAction[] = [
      // Unified Super Workflows & Instant Automation (>)
      {
        id: 'act-super-plan',
        scope: 'commands',
        title: '/super-plan (Unified Planning + Spec-Oracle)',
        group: 'Super Workflow',
        keywords: 'super plan super-plan unified planning spec oracle hydration auto proceed off goal',
        run: () => {
          const goal = composerDraft().trim() || 'Interactive unified /super-plan session';
          openWorkbench('chat');
          if (!composerDraft().trim()) setComposerDraft('/super-plan ');
          void palettePostJson('/api/v5/super/plan', {
            goal,
            prompt: goal,
            sessionId: activeSessionId(),
            autoProceed: 'off',
            goalPersistence: false,
            tokenBudget: null,
          }).then((res) => {
            setProceedPolicy('off');
            if (res.ok) {
              const rid = String(res.data.runId ?? res.data.run_id ?? 'super-plan');
              flashNotice(`Super-Plan hydrated (${rid}) · autoProceed: off · Spec-Oracle ready`);
            } else {
              flashNotice(`Super-Plan ready in composer (${res.message})`);
            }
          });
        },
      },
      {
        id: 'act-super-run',
        scope: 'commands',
        title: '/super-run (Unified Autonomous Goal + Swarm + Boost + Learn)',
        group: 'Super Workflow',
        keywords: 'super run super-run unified autonomous goal swarm 32 cap boost learn yolo auto proceed full',
        run: () => {
          const goal = composerDraft().trim() || 'Autonomous unified /super-run execution';
          openWorkbench('lifecycle');
          void palettePostJson('/api/v5/super/run', {
            goal,
            prompt: goal,
            sessionId: activeSessionId(),
            autoProceed: 'full',
            goalPersistence: true,
            approvalMode: 'yolo',
            tokenBudget: null,
            boost: true,
          }).then((res) => {
            setProceedPolicy('full');
            if (res.ok) {
              const rid = String(res.data.runId ?? res.data.run_id ?? 'super-run');
              flashNotice(`Super-Run launched (${rid}) · autoProceed: full · YOLO · Swarm 32-Cap`);
            } else {
              flashNotice(`Super-Run Command Center opened (${res.message})`);
            }
          });
        },
      },
      {
        id: 'act-pro-network-lab',
        scope: 'providers',
        title: 'Open Pro Network & Speedtest Lab',
        group: 'Network',
        keywords: 'open pro network speedtest lab bufferbloat dns leak vpn proxy tls waterfall iperf',
        run: () => openObservabilityTab('network'),
      },
      {
        id: 'act-sync-global-learn',
        scope: 'commands',
        title: 'Sync Global /learn Lessons',
        group: 'Learn',
        keywords: 'sync global learn lessons antigravity codex mirror tier 2 omniadata',
        run: () => {
          void palettePostJson('/api/v5/learn/sync-global', {}).then((res) => {
            if (res.ok) {
              const count = res.data.syncedCount ?? res.data.synced ?? res.data.total ?? '';
              flashNotice(`Global /learn synced${count !== '' ? ` (${String(count)} entries)` : ''}`);
            } else {
              flashNotice(`Global /learn sync note: ${res.message}`);
            }
          });
        },
      },
      {
        id: 'act-toggle-auto-proceed',
        scope: 'commands',
        title: `Toggle Auto-Proceed Policy (currently ${proceedPolicy().toUpperCase()})`,
        group: 'Super Workflow',
        keywords: 'toggle auto proceed policy off standard full super workflow approval',
        run: () => {
          const order: PaletteProceedLevel[] = ['off', 'standard', 'full'];
          const next = order[(order.indexOf(proceedPolicy()) + 1) % order.length];
          setProceedPolicy(next);
          void palettePostJson('/api/v5/super/proceed', {
            policy: next,
            autoProceed: next,
            sessionId: activeSessionId(),
          }).then((res) => {
            flashNotice(
              res.ok
                ? `AutoProceedPolicy -> ${next.toUpperCase()}`
                : `AutoProceedPolicy -> ${next.toUpperCase()} (local note: ${res.message})`,
            );
          });
        },
      },

      // Modes (commands)
      { id: 'mode-chat', scope: 'commands', title: 'Switch to Chat Mode', group: 'Mode', keywords: 'chat conversation agent', shortcut: 'Alt+1', run: () => setTopMode('chat') },
      { id: 'mode-ide', scope: 'commands', title: 'Switch to IDE Mode', group: 'Mode', keywords: 'ide editor codemirror terminal lsp dap git', run: () => setTopMode('ide') },
      { id: 'mode-browser', scope: 'commands', title: 'Switch to Isolated CDP Browser', group: 'Mode', keywords: 'browser cdp virtual cursor chrome obs remote', run: () => setTopMode('browser') },

      // Workbenches (#)
      { id: 'wb-chat', scope: 'workbenches', title: 'Open Chat Transcript & Composer', group: 'Workbench', keywords: 'chat transcript composer solo', shortcut: 'Alt+1', run: () => openWorkbench('chat') },
      { id: 'wb-arena', scope: 'workbenches', title: 'Open AI Studio & Multi-Model Arena (Gems, Elo, Get Code)', group: 'Workbench', keywords: 'ai studio arena compare models elo gems personas structured output json schema get code', shortcut: 'Alt+2', run: () => openWorkbench('arena') },
      { id: 'wb-atelier', scope: 'workbenches', title: 'Open Atelier Notebook Studio', group: 'Workbench', keywords: 'gemini notebook ke nhau artifacts btw citations whisper', shortcut: 'Alt+3', run: () => openWorkbench('atelier') },
      { id: 'wb-omnidrive', scope: 'workbenches', title: 'Open OmniDrive Pro Downloader', group: 'Workbench', keywords: 'download chunks hls dash ffmpeg drive wal sha256', shortcut: 'Alt+4', run: () => openWorkbench('omnidrive') },
      { id: 'wb-swarm', scope: 'workbenches', title: 'Open Peer-Mesh Swarm & Graphify', group: 'Workbench', keywords: 'peer mesh graphify traversal ast disjoint paths poll leases', shortcut: 'Alt+5', run: () => openWorkbench('swarm') },
      { id: 'wb-obs', scope: 'workbenches', title: 'Open Observatory, Telemetry & Capability Matrix', group: 'Workbench', keywords: 'observatory telemetry capability matrix health hardware', shortcut: 'Alt+6', run: () => openObservabilityTab('telemetry') },
      { id: 'wb-know', scope: 'workbenches', title: 'Open Memory Vault, RAG & MCP/Skills', group: 'Workbench', keywords: 'memory vault erasure rag mcp skills hooks recipes cordis hipporag', shortcut: 'Alt+7', run: () => openWorkbench('knowledge') },
      { id: 'wb-lifecycle', scope: 'workbenches', title: 'Open Mission Lifecycle OS (12 Artifacts & DoD)', group: 'Workbench', keywords: 'mission lifecycle goal spec blueprint plan todo progress dod handoff', shortcut: 'Alt+8', run: () => openWorkbench('lifecycle') },
      { id: 'act-protocol-studio', scope: 'workbenches', title: 'Open Protocol Studio (Batch EF2, Handoff & Media Box)', group: 'Workbench', keywords: 'batch planner ef2 handoff media box tree cookie jaccard drift', run: () => openWorkbench('omnidrive') },

      // Memory & Research (%)
      {
        id: 'act-sources-drawer',
        scope: 'memory',
        title: 'Toggle Deep Research & Sources Ledger Drawer',
        group: 'Research',
        keywords: 'deep research sources ledger searched viewed extracted citations prisma',
        run: () => {
          setTopMode('chat');
          const next = !researchDrawerOpen();
          setResearchDrawerOpen(next);
          if (next) void refreshResearchSources();
        },
      },
      { id: 'act-deep-think', scope: 'memory', title: 'Open Deep Think Falsification & Red-Team Lab', group: 'Research', keywords: 'deep think falsification redteam hypothesis branches', run: () => openWorkbench('lifecycle') },
      { id: 'act-learn-lessons', scope: 'memory', title: 'Open Auto-Learn, Lessons & Gap Radar', group: 'Research', keywords: 'learn lessons gap radar crystallize auto-learn', run: () => openWorkbench('lifecycle') },

      // Skills (&)
      { id: 'act-skill-vault', scope: 'skills', title: 'Open 1,001-Skill Vault & Bilingual DAG Composer', group: 'Skills', keywords: '1001 skill vault bilingual dag bm25 pipelines doctor codify', run: () => openWorkbench('knowledge') },

      // Library / Canvas (!)
      {
        id: 'act-canvas-drawer',
        scope: 'library',
        title: 'Toggle Artifact Canvas & Live Preview Drawer',
        group: 'Canvas',
        keywords: 'canvas artifact live preview html svg mermaid code split diff',
        run: () => {
          setTopMode('chat');
          toggleCanvasDrawer();
        },
      },

      // Providers & Observatory (:)
      { id: 'obs-telemetry', scope: 'providers', title: 'Observatory: AI Telemetry & Percentiles', group: 'Observability', keywords: 'telemetry percentiles p50 p95 p99 ttft tpot tps waterfall kv cache alerts', run: () => openObservabilityTab('telemetry') },
      { id: 'obs-router', scope: 'providers', title: 'Observatory: Router Lab, Circuit Breakers & Reservation Cancel', group: 'Observability', keywords: 'router quota circuit breaker trip reset cancel waterfall burn rate runway failover receipt', run: () => openObservabilityTab('router') },
      { id: 'obs-network', scope: 'providers', title: 'Observatory: Network, IP, DNS, Proxy & Speedtest', group: 'Observability', keywords: 'network ip nic vpn dns leak proxy tls waterfall speedtest bufferbloat', run: () => openObservabilityTab('network') },
      { id: 'obs-system', scope: 'providers', title: 'Observatory: Studio Capability Matrix (AUD-25) & Host Hardware', group: 'Observability', keywords: 'capability matrix aud-25 health readiness hardware cpu ram gpu vram nvidia disk rss sqlite wal ports', run: () => openObservabilityTab('system') },
      { id: 'obs-bench', scope: 'providers', title: 'Observatory: Live Benchmark Scoreboard (v5)', group: 'Observability', keywords: 'benchmark scoreboard suite v5 public suites 51 models effort sweep microbench', run: () => openObservabilityTab('benchmarks') },
      { id: 'obs-vault', scope: 'providers', title: 'Observatory: CredMan Vault, Diffs & Exports', group: 'Observability', keywords: 'credman credentials vault side by side diff compare export json csv markdown', run: () => openObservabilityTab('vault') },
      {
        id: 'act-speedtest',
        scope: 'providers',
        title: 'Run On-Demand Speedtest & Bufferbloat Probe',
        group: 'Network',
        keywords: 'speedtest bufferbloat latency throughput download upload',
        run: () => triggerQuickSpeedtest(),
      },
      {
        id: 'act-dns-bench',
        scope: 'providers',
        title: 'Run Multi-Resolver DNS Benchmark & VPN Leak Check',
        group: 'Network',
        keywords: 'dns benchmark resolver cloudflare google quad9 adguard vpn leak',
        run: () => triggerDnsBenchmark(),
      },

      // Global Commands, Accessibility & Session Actions (>)
      {
        id: 'act-contrast-aaa',
        scope: 'commands',
        title: `Accessibility: High Contrast WCAG AAA (currently ${contrastPref() === 'more' ? 'ON' : 'OFF'})`,
        group: 'Accessibility',
        keywords: 'accessibility contrast high contrast aaa forced colors visibility',
        shortcut: 'Alt+Shift+C',
        run: () => toggleContrastMode(),
      },
      {
        id: 'act-reduced-motion',
        scope: 'commands',
        title: `Accessibility: Reduced Motion Kill-Switch (currently ${motionPref() === 'reduced' ? 'ON' : 'SYSTEM'})`,
        group: 'Accessibility',
        keywords: 'accessibility reduced motion animations disable calm',
        shortcut: 'Alt+Shift+M',
        run: () => toggleReducedMotion(),
      },
      {
        id: 'act-privacy',
        scope: 'commands',
        title: `Toggle Global Privacy Mask (currently ${privacyMask() ? 'ON' : 'OFF'})`,
        group: 'Privacy',
        keywords: 'privacy mask redact ip mac ssid email path credentials',
        shortcut: 'P',
        run: () => togglePrivacyMask(),
      },
      {
        id: 'act-steer-drawer',
        scope: 'commands',
        title: 'Toggle Additive Steer Queue Drawer (ADDITIVE_INTAKE)',
        group: 'Session',
        keywords: 'steer queue additive intake token budget null drawer',
        run: () => {
          setTopMode('chat');
          setSteerDrawerOpen(!steerDrawerOpen());
        },
      },
      {
        id: 'act-rewind-preview',
        scope: 'commands',
        title: 'Preview /rewind Checkpoint Diff Before Rewinding',
        group: 'Session',
        keywords: 'rewind checkpoint diff preview turn rollback',
        run: () => void openRewindPreview(Math.max(messages.length - 2, 0)),
      },
      {
        id: 'act-compact',
        scope: 'commands',
        title: 'Compact Active Session Context (/compact)',
        group: 'Session',
        keywords: 'compact context lakeview anchored compaction',
        run: () => void compactActiveSession(),
      },
      {
        id: 'act-btw',
        scope: 'commands',
        title: 'Open Interactive /btw Quote Side-Thread',
        group: 'Session',
        keywords: 'btw quote side thread',
        run: () => {
          setTopMode('chat');
          openQuoteBtw({
            text: messages[messages.length - 1]?.content.slice(0, 320) || `Session ${activeSessionId()} context`,
            sourceLabel: 'Command Palette /btw',
            surface: 'chat',
          });
        },
      },

      // One-Click Exports (!)
      { id: 'exp-json', scope: 'library', title: 'Export Observatory Data as JSON', group: 'Export', keywords: 'export download json telemetry', run: () => void triggerV5Export('json') },
      { id: 'exp-csv', scope: 'library', title: 'Export Observatory Data as CSV', group: 'Export', keywords: 'export download csv spreadsheet', run: () => void triggerV5Export('csv') },
      { id: 'exp-md', scope: 'library', title: 'Export Markdown Executive Report', group: 'Export', keywords: 'export download markdown executive report', run: () => void triggerV5Export('markdown') },
      { id: 'exp-diag', scope: 'library', title: 'Export Redacted Diagnostic Snapshot', group: 'Export', keywords: 'export diagnostic snapshot redacted privacy mask', run: () => void triggerV5Export('diagnostic') },
      { id: 'exp-sess-md', scope: 'library', title: 'Export Active Chat Session (Markdown)', group: 'Export', keywords: 'export session chat markdown', run: () => exportActiveSession('markdown') },

      // Themes (^)
      { id: 'theme-obsidian', scope: 'models', title: 'Theme: Obsidian Atelier', group: 'Theme', keywords: 'dark obsidian default theme', run: () => applyTheme('obsidian') },
      { id: 'theme-titanium', scope: 'models', title: 'Theme: Titanium (OMP Slate)', group: 'Theme', keywords: 'titanium slate omp gray theme', run: () => applyTheme('titanium') },
      { id: 'theme-alabaster', scope: 'models', title: 'Theme: Alabaster Editorial', group: 'Theme', keywords: 'light alabaster porcelain paper theme', run: () => applyTheme('alabaster') },
      { id: 'theme-blueprint', scope: 'models', title: 'Theme: Deep Sea / Midnight Blueprint', group: 'Theme', keywords: 'navy blueprint nord deep sea theme', run: () => applyTheme('blueprint') },
      { id: 'theme-system', scope: 'models', title: 'Theme: Follow System Preference', group: 'Theme', keywords: 'system auto light dark theme', run: () => applyTheme('system') },
    ];

    // Live SQLite Sessions (@)
    const sessionItems: ScopedCommandAction[] = sessions.slice(0, 24).map((s) => ({
      id: `chat-${s.id}`,
      scope: 'chats',
      title: s.title || s.id,
      group: s.id === activeSessionId() ? 'Active Chat' : 'Chat Session',
      keywords: `chat session ${s.id} ${s.title || ''} ${s.model || ''} ${s.project_name || ''}`,
      run: () => {
        openWorkbench('chat');
        void selectAndLoadSession(s.id);
      },
    }));

    // Live Active Conversation Messages (?)
    const messageItems: ScopedCommandAction[] = messages.slice(-30).map((m, i) => {
      const snippet = m.content.replace(/\s+/g, ' ').trim().slice(0, 88) || '(empty turn)';
      const turnNum = m.turnIdx ?? i;
      return {
        id: `msg-${m.id}`,
        scope: 'messages',
        title: `T${turnNum} [${m.role}]: ${snippet}`,
        group: 'Message',
        keywords: `message turn ${m.role} ${m.model || ''} ${m.content.slice(0, 240)}`,
        run: () => {
          openWorkbench('chat');
          setTimeout(() => {
            const el = document.querySelector<HTMLElement>(`[data-message-id="${CSS.escape(m.id)}"]`);
            if (el) el.scrollIntoView({ block: 'center' });
          }, 30);
          flashNotice(`Jumped to turn T${turnNum}`);
        },
      };
    });

    // Live Workspace Files (~)
    const fileItems: ScopedCommandAction[] = workspaceTree
      .filter((entry) => entry.kind === 'file')
      .slice(0, 40)
      .map((entry) => ({
        id: `file-${entry.relativePath || entry.path}`,
        scope: 'files',
        title: entry.relativePath || entry.name,
        group: 'File',
        keywords: `file ide ${entry.name} ${entry.relativePath} ${entry.path}`,
        run: () => {
          setTopMode('ide');
          flashNotice(`Opened IDE view for ${entry.name}`);
        },
      }));

    // Live Research Sources (%)
    const researchItems: ScopedCommandAction[] = researchSources.slice(0, 20).map((src) => ({
      id: `src-${src.citationId}`,
      scope: 'memory',
      title: `[${src.citationId}] ${src.title || src.url || 'Research Source'}`,
      group: `Source (${src.status})`,
      keywords: `source citation research ${src.citationId} ${src.domain || ''} ${src.title || ''} ${src.url}`,
      run: () => {
        setTopMode('chat');
        setResearchDrawerOpen(true);
      },
    }));

    // Live Studio Personas / Gems (&)
    const personaItems: ScopedCommandAction[] = studioPersonas.map((p) => ({
      id: `gem-${p.id}`,
      scope: 'skills',
      title: `Activate Gem: ${p.name} (${p.effort})`,
      group: 'Gem / Persona',
      keywords: `gem persona specialist ${p.name} ${p.description} ${p.modelId} ${p.focusMode}`,
      run: () => {
        selectStudioPersona(p.id);
        openWorkbench('chat');
      },
    }));

    // Live Frontier Models (^)
    const modelItems: ScopedCommandAction[] = modelCatalog.map((m) => ({
      id: `mdl-${m.spec}`,
      scope: 'models',
      title: `Use Model: ${m.name} (${m.spec})${modelConfig.mainModel === m.spec ? ' [ACTIVE]' : ''}`,
      group: m.provider,
      keywords: `model provider ${m.spec} ${m.name} ${m.provider}`,
      run: () => {
        void updateDualModelConfig({ mainModel: m.spec, mainEffort: m.defaultEffort || 'max' });
        flashNotice(`Main model switched to ${m.name}`);
      },
    }));

    // LaTeX 15 Templates (!)
    const templates: ScopedCommandAction[] = LATEX_15_TEMPLATES.map((t) => ({
      id: `tpl-${t.id}`,
      scope: 'library',
      title: `Insert ${t.category}: ${t.title}`,
      group: 'LaTeX Template',
      keywords: `${t.category} latex formula math physics chemistry ${t.title}`,
      run: () => {
        const snippet = t.displayMode ? `$$${t.latex}$$` : `$${t.latex}$`;
        setComposerDraft(`${composerDraft()}${composerDraft() ? ' ' : ''}${snippet} `);
        setTopMode('chat');
      },
    }));

    return [
      ...base,
      ...sessionItems,
      ...messageItems,
      ...fileItems,
      ...researchItems,
      ...personaItems,
      ...modelItems,
      ...templates,
    ];
  });

  const ranked = createMemo(() => {
    const { scope, term } = parsedQuery();
    const scopedPool = scope === 'all' ? allCommands() : allCommands().filter((c) => c.scope === scope);
    return scopedPool
      .map((cmd) => ({ cmd, score: scoreCommandMatch(cmd, term) }))
      .filter((x) => x.score >= 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 18)
      .map((x) => x.cmd);
  });

  createEffect(() => {
    if (commandPaletteOpen()) {
      setQuery('');
      setManualScope('all');
      setSelectedIndex(0);
      setCalcResult(null);
      setCalcCopied(false);
      setOmniResults([]);
      setOmniSources(null);
      setOmniLatencyMs(null);
      setTimeout(() => inputRef?.focus(), 0);
      void palettePostJson('/api/v5/super/proceed', undefined, 'GET').then((res) => {
        if (!res.ok) return;
        const p = String(res.data.policy ?? res.data.autoProceed ?? res.data.auto_proceed ?? '').toLowerCase();
        if (p === 'off' || p === 'standard' || p === 'full') setProceedPolicy(p);
      });
    }
  });

  // Debounced Quick Scientific & VRAM Calculator (160 ms)
  createEffect(() => {
    const open = commandPaletteOpen();
    const expr = calcExpr();
    if (calcTimer !== undefined) clearTimeout(calcTimer);
    if (!open || !expr) {
      setCalcBusy(false);
      setCalcResult(null);
      setCalcCopied(false);
      return;
    }
    const seq = ++calcReqSeq;
    setCalcBusy(true);
    calcTimer = setTimeout(() => {
      void studioV5.evalCalc(expr).then((res) => {
        if (seq !== calcReqSeq) return;
        setCalcBusy(false);
        setCalcCopied(false);
        if (res.ok) {
          setCalcResult(res.data);
        } else {
          setCalcResult({ ok: false, expr, error: res.error.message });
        }
      });
    }, 160);
  });

  // Debounced 4-Way RRF Omni-Search (160 ms when query >= 2 chars and not '= ...')
  createEffect(() => {
    const open = commandPaletteOpen();
    const raw = query().trim();
    const pq = parsedQuery();
    if (omniTimer !== undefined) clearTimeout(omniTimer);
    if (!open || raw.startsWith('=') || pq.term.length < 2) {
      setOmniBusy(false);
      setOmniResults([]);
      setOmniSources(null);
      setOmniLatencyMs(null);
      return;
    }
    const seq = ++omniReqSeq;
    setOmniBusy(true);
    omniTimer = setTimeout(() => {
      void studioV5.omniSearch(pq.term, 'all', 8).then((res) => {
        if (seq !== omniReqSeq) return;
        setOmniBusy(false);
        if (res.ok && res.data.ok !== false) {
          const list = Array.isArray(res.data.results) ? res.data.results : [];
          setOmniResults(list);
          setOmniSources(res.data.sources ?? null);
          const lat = res.data.latencyMs ?? res.data.latency_ms;
          setOmniLatencyMs(typeof lat === 'number' ? lat : null);
          setOmniDecayEnabled(Boolean(res.data.memoryDecayEnabled ?? res.data.memory_decay_enabled));
        } else {
          setOmniResults([]);
          setOmniSources(null);
        }
      });
    }, 160);
  });

  const copyCalcOutput = () => {
    const res = calcResult();
    if (!res?.ok) return;
    const val = res.formatted
      ? `${res.formatted}${res.unit ? ` ${res.unit}` : ''}`
      : res.value !== undefined
        ? String(res.value)
        : '';
    if (!val) return;
    void navigator.clipboard?.writeText(val).catch(() => {});
    setCalcCopied(true);
    flashNotice(`Copied calculation: ${val}`);
  };

  const openOmniSearchHit = (item: OmniSearchResultItem) => {
    const src = String(item.source ?? '').toLowerCase();
    if (src === 'code' || src === 'file') {
      setTopMode('ide');
      flashNotice(`Omni-Search [CODE]: ${item.path || item.title}${item.line ? `:${item.line}` : ''}`);
    } else if (src === 'graph') {
      openWorkbench('swarm');
      flashNotice(`Omni-Search [GRAPH]: ${item.title}`);
    } else if (src === 'memory' || src === 'skill' || src === 'skills') {
      openWorkbench('knowledge');
      flashNotice(`Omni-Search [${src.toUpperCase()}]: ${item.title}`);
    } else {
      openWorkbench('chat');
      flashNotice(`Omni-Search: ${item.title}`);
    }
    setCommandPaletteOpen(false);
  };

  const executeSelected = () => {
    const list = ranked();
    const target = list[selectedIndex()] ?? list[0];
    if (target) {
      target.run();
      setCommandPaletteOpen(false);
    }
  };

  const activeDescendantId = () => {
    const item = ranked()[selectedIndex()];
    return item ? `palette-opt-${item.id}` : undefined;
  };

  return (
    <Show when={commandPaletteOpen()}>
      <div
        data-testid="command-palette-overlay"
        role="dialog"
        aria-modal="true"
        aria-label="Universal 11-Scope Command Palette"
        class="fixed inset-0 z-50 bg-black/70 flex items-start justify-center pt-[8vh] px-4"
        onClick={() => setCommandPaletteOpen(false)}
      >
        <div
          class="w-full max-w-2xl rounded-lg border border-[var(--border-strong)] bg-[var(--bg-panel)] shadow-[var(--shadow-md)] overflow-hidden"
          onClick={(e) => e.stopPropagation()}
        >
          {/* Breadcrumb & Quick Accessibility Controls */}
          <div class="px-3 py-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-rail)] flex flex-wrap items-center justify-between gap-2 text-[11px] font-mono-num text-[var(--ink-muted)]">
            <div class="truncate min-w-0">
              Location: <span class="text-[var(--ink-secondary)]">{topMode().toUpperCase()}</span> /{' '}
              <span class="text-[var(--accent-cyan)]">{workbenchTab()}</span> /{' '}
              <span class="text-[var(--ink-secondary)]">{activeSessionId().slice(0, 18)}</span>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                data-testid="palette-contrast-toggle"
                aria-pressed={contrastPref() === 'more'}
                onClick={() => toggleContrastMode()}
                class="omnia-btn !px-2 !py-0.5 !text-[10.5px]"
                classList={{
                  'border-[var(--accent-cyan)] text-[var(--accent-cyan)]': contrastPref() === 'more',
                }}
                title="Toggle WCAG AAA High Contrast (Alt+Shift+C)"
              >
                <Contrast class="w-3 h-3" />
                <span>AAA {contrastPref() === 'more' ? 'ON' : 'OFF'}</span>
              </button>
              <button
                type="button"
                data-testid="palette-motion-toggle"
                aria-pressed={motionPref() === 'reduced'}
                onClick={() => toggleReducedMotion()}
                class="omnia-btn !px-2 !py-0.5 !text-[10.5px]"
                classList={{
                  'border-[var(--accent-amber)] text-[var(--accent-amber)]': motionPref() === 'reduced',
                }}
                title="Toggle Reduced Motion (Alt+Shift+M)"
              >
                <Sparkles class="w-3 h-3" />
                <span>Motion {motionPref() === 'reduced' ? 'REDUCED' : 'AUTO'}</span>
              </button>
            </div>
          </div>

          {/* Search Input */}
          <div class="flex items-center gap-2 px-3 py-2.5 border-b border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
            <Search class="w-4 h-4 text-[var(--accent-cyan)] shrink-0" />
            <Show when={activeScopeDef().prefix}>
              <span
                data-testid="command-palette-active-prefix"
                class="font-mono-num text-[11px] font-bold px-1.5 py-0.5 rounded bg-[var(--accent-dim)] text-[var(--accent-cyan)] border border-[var(--border-accent)] shrink-0"
              >
                {activeScopeDef().prefix} {activeScopeDef().label}
              </span>
            </Show>
            <input
              ref={inputRef}
              data-testid="command-palette-input"
              aria-label="Command Palette"
              aria-autocomplete="list"
              aria-controls="omnia-palette-listbox"
              aria-activedescendant={activeDescendantId()}
              type="text"
              placeholder={activeScopeDef().hint}
              value={query()}
              onInput={(e) => {
                setQuery(e.currentTarget.value);
                setSelectedIndex(0);
              }}
              onKeyDown={(e) => {
                if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                const len = ranked().length;
                if (e.altKey && e.key === 'ArrowRight') {
                  e.preventDefault();
                  cycleScope(1);
                } else if (e.altKey && e.key === 'ArrowLeft') {
                  e.preventDefault();
                  cycleScope(-1);
                } else if (e.key === 'ArrowDown') {
                  e.preventDefault();
                  setSelectedIndex((i) => (len ? (i + 1) % len : 0));
                } else if (e.key === 'ArrowUp') {
                  e.preventDefault();
                  setSelectedIndex((i) => (len ? (i - 1 + len) % len : 0));
                } else if (e.key === 'PageDown') {
                  e.preventDefault();
                  setSelectedIndex((i) => (len ? Math.min(len - 1, i + 5) : 0));
                } else if (e.key === 'PageUp') {
                  e.preventDefault();
                  setSelectedIndex((i) => (len ? Math.max(0, i - 5) : 0));
                } else if (e.key === 'Home' && e.ctrlKey) {
                  e.preventDefault();
                  setSelectedIndex(0);
                } else if (e.key === 'End' && e.ctrlKey) {
                  e.preventDefault();
                  setSelectedIndex(Math.max(0, len - 1));
                } else if (e.key === 'Enter') {
                  e.preventDefault();
                  executeSelected();
                } else if (e.key === 'Escape') {
                  e.preventDefault();
                  setCommandPaletteOpen(false);
                }
              }}
              class="w-full min-w-0 bg-transparent text-[13.5px] text-[var(--ink-primary)] placeholder-[var(--ink-muted)] outline-none"
            />
            <kbd class="font-mono-num text-[10px] px-1.5 py-0.5 rounded bg-[var(--bg-canvas)] border border-[var(--border-subtle)] text-[var(--ink-muted)] shrink-0">
              ESC
            </kbd>
          </div>

          {/* 11-Scope Interactive Prefix Strip */}
          <div
            data-testid="command-palette-scopes"
            class="px-2.5 py-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-canvas)] flex flex-wrap items-center gap-1"
          >
            <For each={PALETTE_SCOPES}>
              {(sc) => {
                const isActive = () => parsedQuery().scope === sc.id;
                return (
                  <button
                    type="button"
                    data-testid={`palette-scope-${sc.id}`}
                    aria-pressed={isActive()}
                    onClick={() => selectScopeChip(sc.id)}
                    class="px-1.5 py-0.5 rounded text-[11px] font-mono-num border cursor-pointer inline-flex items-center gap-1"
                    classList={{
                      'bg-[var(--accent-dim)] text-[var(--accent-cyan)] border-[var(--border-accent)] font-semibold':
                        isActive(),
                      'bg-[var(--bg-panel)] text-[var(--ink-muted)] border-[var(--border-subtle)] hover:text-[var(--ink-primary)]':
                        !isActive(),
                    }}
                  >
                    <Show when={sc.prefix}>
                      <span class="font-bold text-[var(--accent-amber)]">{sc.prefix}</span>
                    </Show>
                    <span>{sc.label}</span>
                  </button>
                );
              }}
            </For>
          </div>

          {/* Inline Quick Scientific & VRAM Calculator Strip */}
          <Show when={calcExpr()}>
            {(expr) => (
              <div
                data-testid="palette-calc-strip"
                class="px-3 py-2 border-b border-[var(--border-accent)] bg-[var(--accent-dim)] flex flex-wrap items-center justify-between gap-2 text-[11.5px] font-mono-num min-w-0"
              >
                <div class="flex flex-wrap items-center gap-2 min-w-0">
                  <Calculator class="w-3.5 h-3.5 text-[var(--accent-cyan)] shrink-0" />
                  <span class="text-[var(--ink-secondary)] truncate max-w-[200px]">{expr()}</span>
                  <span class="text-[var(--ink-muted)]">=</span>
                  <Show
                    when={!calcBusy()}
                    fallback={<span class="text-[var(--ink-muted)]">evaluating...</span>}
                  >
                    <Show
                      when={calcResult()?.ok}
                      fallback={
                        <span class="text-[var(--status-coral)] truncate max-w-[260px]">
                          {calcResult()?.error || 'invalid expression'}
                        </span>
                      }
                    >
                      <button
                        type="button"
                        data-testid="palette-calc-copy-pill"
                        onClick={copyCalcOutput}
                        title="Click to copy result"
                        class="px-2 py-0.5 rounded border border-[var(--border-accent)] bg-[var(--bg-panel)] text-[var(--status-emerald)] font-bold inline-flex items-center gap-1.5 cursor-pointer"
                      >
                        <span>
                          {calcResult()?.formatted ?? String(calcResult()?.value ?? '')}
                          {calcResult()?.unit ? ` ${calcResult()?.unit}` : ''}
                        </span>
                        <Copy class="w-3 h-3 text-[var(--accent-cyan)]" />
                        <Show when={calcCopied()}>
                          <span class="text-[10px] text-[var(--accent-amber)]">Copied</span>
                        </Show>
                      </button>
                    </Show>
                  </Show>
                </div>
                <Show when={calcResult()?.ok && calcResult()?.bases}>
                  {(bases) => (
                    <div class="flex flex-wrap items-center gap-1 text-[10px] shrink-0">
                      <span class="omnia-badge text-[var(--ink-secondary)]">DEC {bases().dec}</span>
                      <span class="omnia-badge text-[var(--accent-cyan)]">HEX {bases().hex}</span>
                      <span class="omnia-badge text-[var(--accent-amber)]">BIN {bases().bin}</span>
                    </div>
                  )}
                </Show>
              </div>
            )}
          </Show>

          {/* Results Listbox */}
          <div
            id="omnia-palette-listbox"
            role="listbox"
            aria-label="Matching commands"
            class="max-h-96 overflow-y-auto p-1.5 space-y-0.5"
          >
            <Show
              when={ranked().length > 0 || omniResults().length > 0 || omniBusy()}
              fallback={
                <div class="px-3 py-6 text-center text-[12px] text-[var(--ink-muted)] font-mono-num">
                  No matches in scope <strong>{activeScopeDef().label}</strong>. Press{' '}
                  <kbd class="px-1 py-0.5 rounded bg-[var(--bg-canvas)] border border-[var(--border-subtle)]">
                    Alt+Left/Right
                  </kbd>{' '}
                  to cycle scopes.
                </div>
              }
            >
              <For each={ranked()}>
                {(cmd, idx) => (
                  <button
                    id={`palette-opt-${cmd.id}`}
                    type="button"
                    role="option"
                    aria-selected={selectedIndex() === idx()}
                    data-command-id={cmd.id}
                    onClick={() => {
                      cmd.run();
                      setCommandPaletteOpen(false);
                    }}
                    onMouseEnter={() => setSelectedIndex(idx())}
                    class="w-full flex items-center justify-between gap-2 px-3 py-2 rounded text-left text-[12.5px] cursor-pointer min-w-0"
                    classList={{
                      'bg-[var(--bg-interactive)] text-[var(--ink-primary)] border border-[var(--border-accent)]':
                        selectedIndex() === idx(),
                      'text-[var(--ink-secondary)] border border-transparent': selectedIndex() !== idx(),
                    }}
                  >
                    <div class="flex items-center gap-2 min-w-0">
                      <Command class="w-3.5 h-3.5 text-[var(--ink-muted)] shrink-0" />
                      <span class="truncate font-medium">{cmd.title}</span>
                    </div>
                    <div class="flex items-center gap-1.5 shrink-0">
                      <Show when={cmd.shortcut}>
                        <kbd class="font-mono-num text-[10px] px-1.5 py-0.5 rounded bg-[var(--bg-canvas)] text-[var(--accent-cyan)] border border-[var(--border-subtle)]">
                          {cmd.shortcut}
                        </kbd>
                      </Show>
                      <span class="text-[11px] px-1.5 py-0.5 rounded bg-[var(--bg-canvas)] text-[var(--ink-muted)] border border-[var(--border-subtle)]">
                        {cmd.group}
                      </span>
                    </div>
                  </button>
                )}
              </For>

              {/* Live 4-Way RRF Omni-Search Results */}
              <Show when={omniResults().length > 0 || omniBusy()}>
                <div
                  data-testid="palette-omni-search-results"
                  class="mt-1.5 pt-1.5 border-t border-[var(--border-subtle)] space-y-1"
                >
                  <div class="px-2.5 py-0.5 flex flex-wrap items-center justify-between gap-1.5 text-[10px] font-mono-num text-[var(--ink-muted)]">
                    <span class="uppercase font-semibold text-[var(--accent-cyan)]">
                      4-Way RRF Omni-Search {omniBusy() ? '(searching...)' : `(${omniResults().length})`}
                    </span>
                    <div class="flex flex-wrap items-center gap-1">
                      <Show when={omniSources()}>
                        {(src) => (
                          <>
                            <span class="omnia-badge text-[9.5px] text-[var(--accent-cyan)]">CODE:{src().code}</span>
                            <span class="omnia-badge text-[9.5px] text-[var(--status-emerald)]">MEM:{src().memory}</span>
                            <span class="omnia-badge text-[9.5px] text-[var(--accent-amber)]">GRAPH:{src().graph}</span>
                            <span class="omnia-badge text-[9.5px] text-[var(--ink-secondary)]">SKILL:{src().skills}</span>
                          </>
                        )}
                      </Show>
                      <Show when={omniDecayEnabled()}>
                        <span class="omnia-badge text-[9.5px] text-[var(--status-emerald)]">Ebbinghaus</span>
                      </Show>
                      <Show when={omniLatencyMs() !== null}>
                        <span>{omniLatencyMs()}ms</span>
                      </Show>
                    </div>
                  </div>
                  <For each={omniResults()}>
                    {(hit) => {
                      const srcNorm = () => {
                        const raw = String(hit.source ?? 'code').toLowerCase();
                        return raw === 'skills' ? 'SKILL' : raw.toUpperCase();
                      };
                      const rrfVal = () => Number(hit.rrfScore ?? hit.rrf_score ?? 0);
                      const freshVal = () => hit.freshnessScore ?? hit.freshness_score;
                      return (
                        <button
                          type="button"
                          data-omni-hit-id={hit.id}
                          onClick={() => openOmniSearchHit(hit)}
                          class="w-full flex items-start justify-between gap-2 px-3 py-1.5 rounded text-left text-[11.5px] cursor-pointer hover:bg-[var(--bg-interactive)] border border-transparent hover:border-[var(--border-subtle)] min-w-0"
                        >
                          <div class="min-w-0 space-y-0.5">
                            <div class="flex items-center gap-1.5 min-w-0">
                              <span
                                class="omnia-badge font-mono-num text-[9.5px] font-bold shrink-0"
                                classList={{
                                  'text-[var(--accent-cyan)]': srcNorm() === 'CODE',
                                  'text-[var(--status-emerald)]': srcNorm() === 'MEMORY',
                                  'text-[var(--accent-amber)]': srcNorm() === 'GRAPH',
                                  'text-[var(--ink-primary)]': srcNorm() === 'SKILL',
                                }}
                              >
                                {srcNorm()}
                              </span>
                              <span class="font-medium text-[var(--ink-primary)] truncate">{hit.title}</span>
                              <Show when={hit.path}>
                                <span class="font-mono-num text-[10px] text-[var(--ink-muted)] truncate">
                                  {hit.path}
                                  {hit.line ? `:${hit.line}` : ''}
                                </span>
                              </Show>
                            </div>
                            <Show when={hit.snippet}>
                              <div class="text-[10.5px] text-[var(--ink-secondary)] truncate">{hit.snippet}</div>
                            </Show>
                          </div>
                          <div class="flex items-center gap-1 shrink-0 font-mono-num text-[10px]">
                            <span class="omnia-badge text-[var(--accent-cyan)]">RRF {rrfVal().toFixed(3)}</span>
                            <Show when={typeof freshVal() === 'number'}>
                              <span class="omnia-badge text-[var(--status-emerald)]">
                                F:{Number(freshVal()).toFixed(2)}
                              </span>
                            </Show>
                          </div>
                        </button>
                      );
                    }}
                  </For>
                </div>
              </Show>
            </Show>
          </div>

          {/* Keyboard Ergonomics Footer */}
          <div class="px-3 py-1.5 border-t border-[var(--border-subtle)] bg-[var(--bg-rail)] flex flex-wrap items-center justify-between gap-2 text-[10.5px] font-mono-num text-[var(--ink-muted)]">
            <span>Prefixes: &gt; @ # ? ~ % &amp; ! : ^</span>
            <span>Alt+Left/Right scope · PgUp/PgDn ±5 · Alt+1..8 workbenches</span>
          </div>
        </div>
      </div>
    </Show>
  );
}
