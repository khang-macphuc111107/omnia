import { For, Show, createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import {
  Activity,
  BookOpen,
  Calculator,
  Command,
  Compass,
  Contrast,
  Copy,
  Cpu,
  Download,
  FileText,
  GitFork,
  MessageSquare,
  Network,
  PanelLeft,
  PanelRight,
  Scale,
  Search,
  Settings,
  Shield,
  Sigma,
  Sparkles,
  Sun,
} from 'lucide-solid';
import { langPref } from '@/i18n';
import {
  type CalcEvalResponse,
  type OmniSearchResultItem,
  type OmniSearchSourceCounts,
  studioV5,
} from '@/lib/studio';
import {
  activeSessionId,
  applyTheme,
  auxPaneOpen,
  closeAuxPane,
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
  openAuxPane,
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
  setSidebarRail,
  setSteerDrawerOpen,
  setTopMode,
  sidebarRail,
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
  labelVi: string;
  prefix: string;
  hint: string;
  hintVi: string;
}

export const PALETTE_SCOPES: PaletteScopeDef[] = [
  { id: 'all', label: 'All', labelVi: 'Tất cả', prefix: '', hint: 'Type a command or screen name...', hintVi: 'Nhập lệnh hoặc tên màn hình...' },
  { id: 'commands', label: 'Commands', labelVi: 'Lệnh', prefix: '>', hint: 'Modes, session actions, accessibility & hotkeys', hintVi: 'Chế độ, phiên, trợ năng & phím tắt' },
  { id: 'chats', label: 'Chats', labelVi: 'Phiên', prefix: '@', hint: 'Jump directly to conversation threads', hintVi: 'Chuyển nhanh tới phiên trò chuyện' },
  { id: 'workbenches', label: 'Workbenches', labelVi: 'Không gian', prefix: '#', hint: 'Switch Chat, Agents, Routing, Knowledge, Atelier, Arena, OmniDrive', hintVi: 'Chuyển đổi các màn hình làm việc' },
  { id: 'messages', label: 'Messages', labelVi: 'Tin nhắn', prefix: '?', hint: 'Search turns inside the active conversation', hintVi: 'Tìm lượt hội thoại trong phiên hiện tại' },
  { id: 'files', label: 'Files', labelVi: 'Tệp', prefix: '~', hint: 'Jump to loaded workspace files in IDE mode', hintVi: 'Mở tệp trong không gian IDE' },
  { id: 'memory', label: 'Memory', labelVi: 'Bộ nhớ', prefix: '%', hint: 'Memory Vault, Persistent RAG & Deep Research sources', hintVi: 'Kho bộ nhớ, RAG & nguồn nghiên cứu' },
  { id: 'skills', label: 'Skills', labelVi: 'Kỹ năng', prefix: '&', hint: '1,001-Skill Vault, Bilingual DAG & Gems/Personas', hintVi: 'Kho 1.001 kỹ năng & Gems/Personas' },
  { id: 'library', label: 'Library', labelVi: 'Thư viện', prefix: '!', hint: 'LaTeX templates, Canvas drawer & exports', hintVi: 'Mẫu LaTeX, Canvas & xuất dữ liệu' },
  { id: 'providers', label: 'Providers', labelVi: 'Định tuyến', prefix: ':', hint: 'Routing, Telemetry, Network Lab & Benchmarks', hintVi: 'Định tuyến, đo đạc, mạng & điểm chuẩn' },
  { id: 'models', label: 'Models', labelVi: 'Mô hình', prefix: '^', hint: 'Switch active frontier model & themes', hintVi: 'Đổi mô hình & chủ đề giao diện' },
];

const PREFIX_TO_SCOPE = new Map<string, PaletteScopeId>(
  PALETTE_SCOPES.filter((s) => s.prefix).map((s) => [s.prefix, s.id]),
);

export interface ScopedCommandAction extends CommandAction {
  scope: Exclude<PaletteScopeId, 'all'>;
  iconKind?:
    | 'chat'
    | 'agents'
    | 'routing'
    | 'knowledge'
    | 'atelier'
    | 'arena'
    | 'omnidrive'
    | 'lifecycle'
    | 'settings'
    | 'inspector'
    | 'sidebar'
    | 'sigma'
    | 'theme'
    | 'privacy'
    | 'file'
    | 'model'
    | 'command';
}

function foldForMatch(text: string): string {
  return text
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .toLowerCase();
}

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

export function scoreCommandMatch(action: CommandAction, query: string): number {
  const q = foldForMatch(query).trim();
  if (!q) return 100;

  const title = foldForMatch(action.title);
  const group = foldForMatch(action.group);
  const keywords = foldForMatch(action.keywords);

  const titleIdx = title.indexOf(q);
  if (titleIdx === 0) return 3000;
  if (titleIdx > 0) return 2400 - Math.min(titleIdx, 200);
  if (group.includes(q)) return 1800;
  const kwIdx = keywords.indexOf(q);
  if (kwIdx >= 0) return 1500 - Math.min(kwIdx, 400);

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

function CommandIcon(props: { kind?: ScopedCommandAction['iconKind']; selected: boolean }) {
  const cls = () =>
    props.selected ? 'w-4 h-4 shrink-0 text-[var(--accent-text)]' : 'w-4 h-4 shrink-0 text-[var(--text-3)]';
  switch (props.kind) {
    case 'chat':
      return <MessageSquare class={cls()} strokeWidth={1.75} />;
    case 'agents':
      return <Network class={cls()} strokeWidth={1.75} />;
    case 'routing':
      return <GitFork class={cls()} strokeWidth={1.75} />;
    case 'knowledge':
      return <BookOpen class={cls()} strokeWidth={1.75} />;
    case 'atelier':
      return <Sparkles class={cls()} strokeWidth={1.75} />;
    case 'arena':
      return <Scale class={cls()} strokeWidth={1.75} />;
    case 'omnidrive':
      return <Download class={cls()} strokeWidth={1.75} />;
    case 'lifecycle':
      return <Compass class={cls()} strokeWidth={1.75} />;
    case 'settings':
      return <Settings class={cls()} strokeWidth={1.75} />;
    case 'inspector':
      return <PanelRight class={cls()} strokeWidth={1.75} />;
    case 'sidebar':
      return <PanelLeft class={cls()} strokeWidth={1.75} />;
    case 'sigma':
      return <Sigma class={cls()} strokeWidth={1.75} />;
    case 'theme':
      return <Sun class={cls()} strokeWidth={1.75} />;
    case 'privacy':
      return <Shield class={cls()} strokeWidth={1.75} />;
    case 'file':
      return <FileText class={cls()} strokeWidth={1.75} />;
    case 'model':
      return <Cpu class={cls()} strokeWidth={1.75} />;
    default:
      return <Command class={cls()} strokeWidth={1.75} />;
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
  const isVi = () => langPref() === 'vi';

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
    const vi = isVi();
    const gSession = vi ? 'Phiên & Điều khiển' : 'Session';
    const gNav = vi ? 'Điều hướng' : 'Navigation';
    const gSuper = 'Super Workflow';
    const gObs = vi ? 'Định tuyến & Đài quan sát' : 'Routing & Observatory';
    const gRes = vi ? 'Nghiên cứu & Tri thức' : 'Research & Knowledge';
    const gA11y = vi ? 'Trợ năng & Quyền riêng tư' : 'Accessibility & Privacy';
    const gExp = vi ? 'Xuất dữ liệu' : 'Export';
    const gTheme = vi ? 'Chủ đề' : 'Theme';

    const base: ScopedCommandAction[] = [
      {
        id: 'act-details-drawer',
        scope: 'commands',
        iconKind: 'inspector',
        title: vi ? 'Bật / tắt bảng chi tiết' : 'Toggle details panel',
        group: gSession,
        keywords: 'details inspector auxpane split chi tiet',
        shortcut: 'Ctrl .',
        run: () => {
          openWorkbench('chat');
          if (auxPaneOpen()) closeAuxPane();
          else openAuxPane('details');
        },
      },
      {
        id: 'act-toggle-sidebar',
        scope: 'commands',
        iconKind: 'sidebar',
        title: vi ? 'Thu gọn / mở rộng thanh bên' : 'Toggle sidebar rail',
        group: gSession,
        keywords: 'sidebar rail thanh ben collapse expand',
        shortcut: 'Ctrl B',
        run: () => setSidebarRail(!sidebarRail()),
      },
      {
        id: 'act-steer-drawer',
        scope: 'commands',
        iconKind: 'command',
        title: vi ? 'Mở hàng đợi điều hướng (Steer Queue)' : 'Toggle steer queue pane',
        group: gSession,
        keywords: 'steer queue additive intake token budget null hang doi dieu huong',
        run: () => {
          openWorkbench('chat');
          setSteerDrawerOpen(!steerDrawerOpen());
        },
      },
      {
        id: 'act-rewind-preview',
        scope: 'commands',
        iconKind: 'command',
        title: vi ? 'Xem trước khôi phục checkpoint (/rewind)' : 'Preview /rewind checkpoint diff',
        group: gSession,
        keywords: 'rewind checkpoint diff preview turn rollback khoi phuc',
        run: () => void openRewindPreview(Math.max(messages.length - 2, 0)),
      },
      {
        id: 'act-compact',
        scope: 'commands',
        iconKind: 'command',
        title: vi ? 'Nén ngữ cảnh phiên (/compact)' : 'Compact active session context (/compact)',
        group: gSession,
        keywords: 'compact context lakeview anchored compaction nen ngu canh',
        run: () => void compactActiveSession(),
      },
      {
        id: 'act-btw',
        scope: 'commands',
        iconKind: 'chat',
        title: vi ? 'Mở luồng phụ /btw' : 'Open /btw quote side-thread',
        group: gSession,
        keywords: 'btw quote side thread luong phu',
        run: () => {
          openWorkbench('chat');
          openQuoteBtw({
            text: messages[messages.length - 1]?.content.slice(0, 320) || `Session ${activeSessionId()} context`,
            sourceLabel: 'Command Palette /btw',
            surface: 'chat',
          });
        },
      },

      { id: 'wb-chat', scope: 'workbenches', iconKind: 'chat', title: vi ? 'Mở Trò chuyện (Chat)' : 'Open Chat', group: gNav, keywords: 'chat transcript composer solo tro chuyen', shortcut: 'Alt 1', run: () => openWorkbench('chat') },
      { id: 'wb-swarm', scope: 'workbenches', iconKind: 'agents', title: vi ? 'Mở Tác tử (Agents & Peer Mesh)' : 'Open Agents (Peer-Mesh & Graphify)', group: gNav, keywords: 'agents peer mesh graphify traversal ast tac tu', shortcut: 'Alt 2', run: () => openWorkbench('swarm') },
      { id: 'obs-router', scope: 'providers', iconKind: 'routing', title: vi ? 'Mở Định tuyến (Routing Lab)' : 'Open Routing & Quota Lab', group: gNav, keywords: 'routing router quota circuit breaker dinh tuyen', shortcut: 'Alt 3', run: () => openObservabilityTab('router') },
      { id: 'wb-know', scope: 'workbenches', iconKind: 'knowledge', title: vi ? 'Mở Tri thức (Knowledge & Skills)' : 'Open Knowledge, Memory & Skills', group: gNav, keywords: 'knowledge memory vault rag mcp skills tri thuc', shortcut: 'Alt 4', run: () => openWorkbench('knowledge') },
      { id: 'wb-atelier', scope: 'workbenches', iconKind: 'atelier', title: vi ? 'Mở Atelier Notebook Studio' : 'Open Atelier Notebook Studio', group: gNav, keywords: 'gemini notebook atelier artifacts btw citations so tay', shortcut: 'Alt 5', run: () => openWorkbench('atelier') },
      { id: 'wb-arena', scope: 'workbenches', iconKind: 'arena', title: vi ? 'Mở AI Studio Arena' : 'Open AI Studio Arena', group: gNav, keywords: 'ai studio arena compare models elo gems personas', shortcut: 'Alt 6', run: () => openWorkbench('arena') },
      { id: 'wb-omnidrive', scope: 'workbenches', iconKind: 'omnidrive', title: vi ? 'Mở OmniDrive Pro' : 'Open OmniDrive Pro Downloader', group: gNav, keywords: 'download chunks hls dash ffmpeg drive wal sha256', shortcut: 'Alt 7', run: () => openWorkbench('omnidrive') },
      { id: 'wb-lifecycle', scope: 'workbenches', iconKind: 'lifecycle', title: vi ? 'Mở Vòng đời Nhiệm vụ (Lifecycle)' : 'Open Mission Lifecycle OS', group: gNav, keywords: 'mission lifecycle goal spec blueprint plan todo dod handoff', shortcut: 'Alt 8', run: () => openWorkbench('lifecycle') },
      { id: 'wb-settings', scope: 'workbenches', iconKind: 'settings', title: vi ? 'Mở Cài đặt (Settings)' : 'Open Settings', group: gNav, keywords: 'settings appearance language models privacy diagnostics cai dat', shortcut: 'Ctrl ,', run: () => openWorkbench('settings') },

      { id: 'mode-chat', scope: 'commands', iconKind: 'chat', title: vi ? 'Chuyển sang chế độ Chat' : 'Switch to Chat Mode', group: 'Mode', keywords: 'chat conversation agent', run: () => setTopMode('chat') },
      { id: 'mode-ide', scope: 'commands', iconKind: 'command', title: vi ? 'Chuyển sang chế độ IDE (</> Code)' : 'Switch to IDE Mode (</> Code)', group: 'Mode', keywords: 'ide editor codemirror terminal lsp dap git', run: () => setTopMode('ide') },
      { id: 'mode-browser', scope: 'commands', iconKind: 'command', title: vi ? 'Chuyển sang Trình duyệt CDP cô lập' : 'Switch to Isolated CDP Browser', group: 'Mode', keywords: 'browser cdp virtual cursor chrome obs remote trinh duyet', run: () => setTopMode('browser') },

      {
        id: 'act-super-plan',
        scope: 'commands',
        iconKind: 'lifecycle',
        title: '/super-plan (Unified Planning + Spec-Oracle)',
        group: gSuper,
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
              flashNotice(`Super-Plan hydrated (${rid}) · autoProceed: off`);
            } else {
              flashNotice(`Super-Plan ready in composer (${res.message})`);
            }
          });
        },
      },
      {
        id: 'act-super-run',
        scope: 'commands',
        iconKind: 'lifecycle',
        title: '/super-run (Autonomous Goal + Swarm + Boost + Learn)',
        group: gSuper,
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
              flashNotice(`Super-Run launched (${rid}) · autoProceed: full`);
            } else {
              flashNotice(`Mission Lifecycle opened (${res.message})`);
            }
          });
        },
      },
      {
        id: 'act-toggle-auto-proceed',
        scope: 'commands',
        iconKind: 'command',
        title: `Auto-Proceed Policy (${proceedPolicy()})`,
        group: gSuper,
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
                ? `AutoProceedPolicy -> ${next}`
                : `AutoProceedPolicy -> ${next} (${res.message})`,
            );
          });
        },
      },
      {
        id: 'act-sync-global-learn',
        scope: 'commands',
        iconKind: 'knowledge',
        title: vi ? 'Đồng bộ bài học /learn toàn cục' : 'Sync Global /learn Lessons',
        group: gSuper,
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
        id: 'act-sources-drawer',
        scope: 'memory',
        iconKind: 'knowledge',
        title: vi ? 'Bật / tắt Sổ nguồn Nghiên cứu sâu' : 'Toggle Deep Research & Sources Ledger',
        group: gRes,
        keywords: 'deep research sources ledger searched viewed extracted citations prisma',
        run: () => {
          openWorkbench('chat');
          const next = !researchDrawerOpen();
          setResearchDrawerOpen(next);
          if (next) void refreshResearchSources();
        },
      },
      { id: 'act-deep-think', scope: 'memory', iconKind: 'lifecycle', title: vi ? 'Mở Deep Think & Kiểm chứng' : 'Open Deep Think & Falsification Lab', group: gRes, keywords: 'deep think falsification redteam hypothesis branches', run: () => openWorkbench('lifecycle') },
      { id: 'act-skill-vault', scope: 'skills', iconKind: 'knowledge', title: vi ? 'Mở Kho 1.001 Kỹ năng & MCP' : 'Open 1,001-Skill Vault & MCP Extensions', group: gRes, keywords: '1001 skill vault bilingual dag bm25 pipelines doctor codify', run: () => openWorkbench('knowledge') },
      {
        id: 'act-canvas-drawer',
        scope: 'library',
        iconKind: 'inspector',
        title: vi ? 'Bật / tắt Khung Tạo phẩm (Artifact Canvas)' : 'Toggle Artifact Canvas Split',
        group: gRes,
        keywords: 'canvas artifact live preview html svg mermaid code split diff',
        run: () => {
          openWorkbench('chat');
          toggleCanvasDrawer();
        },
      },

      { id: 'obs-telemetry', scope: 'providers', iconKind: 'routing', title: vi ? 'Đài quan sát: Telemetry & Phân vị' : 'Telemetry & Latency Percentiles', group: gObs, keywords: 'telemetry percentiles p50 p95 p99 ttft tpot tps waterfall kv cache alerts', run: () => openObservabilityTab('telemetry') },
      { id: 'obs-network', scope: 'providers', iconKind: 'routing', title: vi ? 'Đài quan sát: Mạng & Speedtest' : 'Network & Speedtest Lab', group: gObs, keywords: 'network ip nic vpn dns leak proxy tls waterfall speedtest bufferbloat', run: () => openObservabilityTab('network') },
      { id: 'obs-system', scope: 'providers', iconKind: 'routing', title: vi ? 'Đài quan sát: Phần cứng & Công cụ' : 'Hardware, Continuity & Tools', group: gObs, keywords: 'capability matrix aud-25 health readiness hardware cpu ram gpu vram nvidia disk rss sqlite wal ports', run: () => openObservabilityTab('system') },
      { id: 'obs-bench', scope: 'providers', iconKind: 'routing', title: vi ? 'Đài quan sát: Bảng điểm Benchmark v5' : 'Benchmark Scoreboard (v5)', group: gObs, keywords: 'benchmark scoreboard suite v5 public suites 51 models effort sweep microbench', run: () => openObservabilityTab('benchmarks') },
      { id: 'obs-vault', scope: 'providers', iconKind: 'routing', title: vi ? 'Đài quan sát: Kho khóa & Xuất dữ liệu' : 'Vault & Exports', group: gObs, keywords: 'credman credentials vault diff compare export json csv markdown', run: () => openObservabilityTab('vault') },
      { id: 'act-speedtest', scope: 'providers', iconKind: 'routing', title: vi ? 'Chạy đo tốc độ mạng & Bufferbloat' : 'Run Speedtest & Bufferbloat Probe', group: gObs, keywords: 'speedtest bufferbloat latency throughput download upload', run: () => triggerQuickSpeedtest() },
      { id: 'act-dns-bench', scope: 'providers', iconKind: 'routing', title: vi ? 'Chạy kiểm tra DNS đa máy chủ' : 'Run Multi-Resolver DNS Benchmark', group: gObs, keywords: 'dns benchmark resolver cloudflare google quad9 adguard vpn leak', run: () => triggerDnsBenchmark() },

      {
        id: 'act-contrast-aaa',
        scope: 'commands',
        iconKind: 'privacy',
        title: `${vi ? 'Tương phản cao WCAG AAA' : 'High Contrast WCAG AAA'} (${contrastPref() === 'more' ? 'ON' : 'OFF'})`,
        group: gA11y,
        keywords: 'accessibility contrast high contrast aaa forced colors visibility',
        shortcut: 'Alt Shift C',
        run: () => toggleContrastMode(),
      },
      {
        id: 'act-reduced-motion',
        scope: 'commands',
        iconKind: 'privacy',
        title: `${vi ? 'Giảm chuyển động' : 'Reduced Motion'} (${motionPref() === 'reduced' ? 'ON' : 'System'})`,
        group: gA11y,
        keywords: 'accessibility reduced motion animations disable calm',
        shortcut: 'Alt Shift M',
        run: () => toggleReducedMotion(),
      },
      {
        id: 'act-privacy',
        scope: 'commands',
        iconKind: 'privacy',
        title: `${vi ? 'Ẩn dữ liệu nhạy cảm' : 'Toggle Privacy Mask'} (${privacyMask() ? 'ON' : 'OFF'})`,
        group: gA11y,
        keywords: 'privacy mask redact ip mac ssid email path credentials',
        shortcut: 'P',
        run: () => togglePrivacyMask(),
      },

      { id: 'exp-json', scope: 'library', iconKind: 'omnidrive', title: vi ? 'Xuất dữ liệu Đài quan sát (JSON)' : 'Export Observatory Data as JSON', group: gExp, keywords: 'export download json telemetry', run: () => void triggerV5Export('json') },
      { id: 'exp-csv', scope: 'library', iconKind: 'omnidrive', title: vi ? 'Xuất dữ liệu Đài quan sát (CSV)' : 'Export Observatory Data as CSV', group: gExp, keywords: 'export download csv spreadsheet', run: () => void triggerV5Export('csv') },
      { id: 'exp-md', scope: 'library', iconKind: 'omnidrive', title: vi ? 'Xuất báo cáo Markdown' : 'Export Markdown Executive Report', group: gExp, keywords: 'export download markdown executive report', run: () => void triggerV5Export('markdown') },
      { id: 'exp-diag', scope: 'library', iconKind: 'omnidrive', title: vi ? 'Xuất bản chẩn đoán đã ẩn nhạy cảm' : 'Export Redacted Diagnostic Snapshot', group: gExp, keywords: 'export diagnostic snapshot redacted privacy mask', run: () => void triggerV5Export('diagnostic') },
      { id: 'exp-sess-md', scope: 'library', iconKind: 'omnidrive', title: vi ? 'Xuất phiên hiện tại (Markdown)' : 'Export Active Session (Markdown)', group: gExp, keywords: 'export session chat markdown', run: () => exportActiveSession('markdown') },

      { id: 'theme-obsidian', scope: 'models', iconKind: 'theme', title: `${vi ? 'Chủ đề' : 'Theme'}: Obsidian (${vi ? 'Tối' : 'Dark'})`, group: gTheme, keywords: 'dark obsidian default theme toi', run: () => applyTheme('obsidian') },
      { id: 'theme-alabaster', scope: 'models', iconKind: 'theme', title: `${vi ? 'Chủ đề' : 'Theme'}: Alabaster (${vi ? 'Sáng' : 'Light'})`, group: gTheme, keywords: 'light alabaster paper theme sang', run: () => applyTheme('alabaster') },
      { id: 'theme-titanium', scope: 'models', iconKind: 'theme', title: `${vi ? 'Chủ đề' : 'Theme'}: Titanium`, group: gTheme, keywords: 'titanium slate gray theme', run: () => applyTheme('titanium') },
      { id: 'theme-blueprint', scope: 'models', iconKind: 'theme', title: `${vi ? 'Chủ đề' : 'Theme'}: Blueprint`, group: gTheme, keywords: 'navy blueprint theme', run: () => applyTheme('blueprint') },
      { id: 'theme-system', scope: 'models', iconKind: 'theme', title: `${vi ? 'Chủ đề' : 'Theme'}: System`, group: gTheme, keywords: 'system auto light dark theme he thong', run: () => applyTheme('system') },
    ];

    const sessionItems: ScopedCommandAction[] = sessions.slice(0, 24).map((s) => ({
      id: `chat-${s.id}`,
      scope: 'chats',
      iconKind: 'chat',
      title: s.title || s.id,
      group: s.id === activeSessionId() ? (vi ? 'Phiên hiện tại' : 'Active session') : vi ? 'Phiên gần đây' : 'Recent sessions',
      keywords: `chat session ${s.id} ${s.title || ''} ${s.model || ''} ${s.project_name || ''}`,
      run: () => {
        openWorkbench('chat');
        void selectAndLoadSession(s.id);
      },
    }));

    const messageItems: ScopedCommandAction[] = messages.slice(-30).map((m, i) => {
      const snippet = m.content.replace(/\s+/g, ' ').trim().slice(0, 88) || '(empty turn)';
      const turnNum = m.turnIdx ?? i;
      return {
        id: `msg-${m.id}`,
        scope: 'messages',
        iconKind: 'chat',
        title: `T${turnNum} [${m.role}]: ${snippet}`,
        group: vi ? 'Tin nhắn' : 'Messages',
        keywords: `message turn ${m.role} ${m.model || ''} ${m.content.slice(0, 240)}`,
        run: () => {
          openWorkbench('chat');
          setTimeout(() => {
            const el = document.querySelector<HTMLElement>(`[data-message-id="${CSS.escape(m.id)}"]`);
            if (el) el.scrollIntoView({ block: 'center' });
          }, 30);
          flashNotice(vi ? `Đã chuyển tới lượt T${turnNum}` : `Jumped to turn T${turnNum}`);
        },
      };
    });

    const fileItems: ScopedCommandAction[] = workspaceTree
      .filter((entry) => entry.kind === 'file')
      .slice(0, 40)
      .map((entry) => ({
        id: `file-${entry.relativePath || entry.path}`,
        scope: 'files',
        iconKind: 'file',
        title: entry.relativePath || entry.name,
        group: vi ? 'Tệp không gian' : 'Workspace files',
        keywords: `file ide ${entry.name} ${entry.relativePath} ${entry.path}`,
        run: () => {
          setTopMode('ide');
          flashNotice(`Opened IDE view for ${entry.name}`);
        },
      }));

    const researchItems: ScopedCommandAction[] = researchSources.slice(0, 20).map((src) => ({
      id: `src-${src.citationId}`,
      scope: 'memory',
      iconKind: 'knowledge',
      title: `[${src.citationId}] ${src.title || src.url || 'Research Source'}`,
      group: `Source (${src.status})`,
      keywords: `source citation research ${src.citationId} ${src.domain || ''} ${src.title || ''} ${src.url}`,
      run: () => {
        openWorkbench('chat');
        setResearchDrawerOpen(true);
      },
    }));

    const personaItems: ScopedCommandAction[] = studioPersonas.map((p) => ({
      id: `gem-${p.id}`,
      scope: 'skills',
      iconKind: 'atelier',
      title: `Gem: ${p.name} (${p.effort})`,
      group: 'Gems & Personas',
      keywords: `gem persona specialist ${p.name} ${p.description} ${p.modelId} ${p.focusMode}`,
      run: () => {
        selectStudioPersona(p.id);
        openWorkbench('chat');
      },
    }));

    const modelItems: ScopedCommandAction[] = modelCatalog.map((m) => ({
      id: `mdl-${m.spec}`,
      scope: 'models',
      iconKind: 'model',
      title: `${vi ? 'Dùng mô hình' : 'Use model'}: ${m.name}${modelConfig.mainModel === m.spec ? (vi ? ' (đang chọn)' : ' (active)') : ''}`,
      group: m.provider,
      keywords: `model provider ${m.spec} ${m.name} ${m.provider}`,
      run: () => {
        void updateDualModelConfig({ mainModel: m.spec, mainEffort: m.defaultEffort || 'max' });
        flashNotice(`${vi ? 'Đã chuyển mô hình' : 'Main model switched to'} ${m.name}`);
      },
    }));

    const templates: ScopedCommandAction[] = LATEX_15_TEMPLATES.map((tpl) => ({
      id: `tpl-${tpl.id}`,
      scope: 'library',
      iconKind: 'sigma',
      title: `${vi ? 'Chèn công thức' : 'Insert template'}: ${tpl.title}`,
      group: 'LaTeX',
      keywords: `${tpl.category} latex formula math physics chemistry ${tpl.title}`,
      run: () => {
        const snippet = tpl.displayMode ? `$$${tpl.latex}$$` : `$${tpl.latex}$`;
        setComposerDraft(`${composerDraft()}${composerDraft() ? ' ' : ''}${snippet} `);
        openWorkbench('chat');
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
    const matched = scopedPool
      .map((cmd) => ({ cmd, score: scoreCommandMatch(cmd, term) }))
      .filter((x) => x.score >= 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 18)
      .map((x) => x.cmd);

    // Keep group order stable: group by first appearance in ranked list (matches PR#1 palette.js)
    const groups = new Map<string, ScopedCommandAction[]>();
    for (const cmd of matched) {
      const g = cmd.group || 'App';
      const arr = groups.get(g);
      if (arr) arr.push(cmd);
      else groups.set(g, [cmd]);
    }
    return Array.from(groups.values()).flat();
  });

  const groupedEntries = createMemo(() => {
    const list = ranked();
    const out: Array<
      | { kind: 'group'; label: string }
      | { kind: 'item'; cmd: ScopedCommandAction; flatIndex: number }
    > = [];
    let lastGroup = '';
    list.forEach((cmd, idx) => {
      if (cmd.group !== lastGroup) {
        out.push({ kind: 'group', label: cmd.group });
        lastGroup = cmd.group;
      }
      out.push({ kind: 'item', cmd, flatIndex: idx });
    });
    return out;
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
    flashNotice(`${isVi() ? 'Đã sao chép kết quả' : 'Copied calculation'}: ${val}`);
  };

  const openOmniSearchHit = (item: OmniSearchResultItem) => {
    const src = String(item.source ?? '').toLowerCase();
    if (src === 'code' || src === 'file') {
      setTopMode('ide');
      flashNotice(`Omni-Search [Code]: ${item.path || item.title}${item.line ? `:${item.line}` : ''}`);
    } else if (src === 'graph') {
      openWorkbench('swarm');
      flashNotice(`Omni-Search [Graph]: ${item.title}`);
    } else if (src === 'memory' || src === 'skill' || src === 'skills') {
      openWorkbench('knowledge');
      flashNotice(`Omni-Search [${src}]: ${item.title}`);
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
        aria-label={isVi() ? 'Bảng lệnh' : 'Command Palette'}
        class="fixed inset-0 z-50 flex items-start justify-center pt-[12vh] px-4 pb-4 bg-[var(--overlay)]"
        style={{ animation: 'omnia-fade-in var(--dur-2) var(--ease-out) both' }}
        onClick={() => setCommandPaletteOpen(false)}
      >
        <div
          class="palette w-full max-w-[640px] overflow-hidden flex flex-col"
          onClick={(e) => e.stopPropagation()}
        >
          {/* 52px PR#1 Search Bar */}
          <div class="h-[52px] px-4 border-b border-[var(--line-1)] flex items-center gap-3 text-[var(--text-3)] shrink-0">
            <Search class="w-4 h-4 shrink-0" strokeWidth={1.75} />
            <Show when={activeScopeDef().prefix}>
              <span
                data-testid="command-palette-active-prefix"
                class="chip chip--accent chip--mono shrink-0"
              >
                {activeScopeDef().prefix} {isVi() ? activeScopeDef().labelVi : activeScopeDef().label}
              </span>
            </Show>
            <input
              ref={inputRef}
              data-testid="command-palette-input"
              role="combobox"
              aria-expanded="true"
              aria-label={isVi() ? 'Bảng lệnh' : 'Command Palette'}
              aria-autocomplete="list"
              aria-controls="omnia-palette-listbox"
              aria-activedescendant={activeDescendantId()}
              type="text"
              autocomplete="off"
              spellcheck={false}
              placeholder={
                parsedQuery().scope === 'all' && !parsedQuery().fromPrefix
                  ? isVi()
                    ? 'Nhập lệnh, màn hình, phiên, =tính toán...'
                    : 'Type a command or screen name...'
                  : isVi()
                    ? activeScopeDef().hintVi
                    : activeScopeDef().hint
              }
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
              class="palette__input flex-1 min-w-0 h-full bg-transparent border-0 text-[15px] text-[var(--text-1)] placeholder:text-[var(--text-3)] outline-none focus:outline-none focus-visible:outline-none"
            />
            <span class="kbd shrink-0">Esc</span>
          </div>

          {/* 11-Scope Prefix Strip + Quick Accessibility Pills */}
          <div
            data-testid="command-palette-scopes"
            class="px-3 py-1.5 border-b border-[var(--line-1)] flex flex-wrap items-center justify-between gap-1.5 bg-[var(--surface-1)]"
          >
            <div class="flex flex-wrap items-center gap-1 min-w-0">
              <For each={PALETTE_SCOPES}>
                {(sc) => {
                  const isActive = () => parsedQuery().scope === sc.id;
                  return (
                    <button
                      type="button"
                      data-testid={`palette-scope-${sc.id}`}
                      aria-pressed={isActive()}
                      onClick={() => selectScopeChip(sc.id)}
                      class="h-6 px-2 rounded-[var(--r-1)] text-[11.5px] border-0 cursor-pointer inline-flex items-center gap-1 transition-colors"
                      classList={{
                        'bg-[var(--surface-4)] text-[var(--text-1)] font-medium': isActive(),
                        'bg-transparent text-[var(--text-3)] hover:bg-[var(--surface-3)] hover:text-[var(--text-1)]':
                          !isActive(),
                      }}
                    >
                      <Show when={sc.prefix}>
                        <span class="font-mono text-[var(--accent-text)]">{sc.prefix}</span>
                      </Show>
                      <span>{isVi() ? sc.labelVi : sc.label}</span>
                    </button>
                  );
                }}
              </For>
            </div>

            <div class="flex items-center gap-1 shrink-0">
              <button
                type="button"
                data-testid="palette-contrast-toggle"
                aria-pressed={contrastPref() === 'more'}
                onClick={() => toggleContrastMode()}
                class="btn btn--ghost btn--sm !h-6 !px-1.5 text-[11px]"
                title="WCAG AAA (Alt+Shift+C)"
              >
                <Contrast class="w-3 h-3" />
                <span>AAA</span>
              </button>
              <button
                type="button"
                data-testid="palette-motion-toggle"
                aria-pressed={motionPref() === 'reduced'}
                onClick={() => toggleReducedMotion()}
                class="btn btn--ghost btn--sm !h-6 !px-1.5 text-[11px]"
                title="Motion (Alt+Shift+M)"
              >
                <Activity class="w-3 h-3" />
                <span>{motionPref() === 'reduced' ? '0ms' : 'Motion'}</span>
              </button>
            </div>
          </div>

          {/* Inline Scientific & VRAM Calculator Strip */}
          <Show when={calcExpr()}>
            {(expr) => (
              <div
                data-testid="palette-calc-strip"
                class="px-4 py-2.5 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex flex-wrap items-center justify-between gap-2 text-[12px] font-mono min-w-0"
              >
                <div class="flex flex-wrap items-center gap-2 min-w-0">
                  <Calculator class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
                  <span class="text-[var(--text-2)] truncate max-w-[200px]">{expr()}</span>
                  <span class="text-[var(--text-3)]">=</span>
                  <Show when={!calcBusy()} fallback={<span class="text-[var(--text-3)]">…</span>}>
                    <Show
                      when={calcResult()?.ok}
                      fallback={
                        <span class="text-[var(--danger)] truncate max-w-[260px]">
                          {calcResult()?.error || 'invalid expression'}
                        </span>
                      }
                    >
                      <button
                        type="button"
                        data-testid="palette-calc-copy-pill"
                        onClick={copyCalcOutput}
                        title={isVi() ? 'Nhấp để sao chép kết quả' : 'Click to copy result'}
                        class="btn btn--sm !h-6 text-[var(--ok)]"
                      >
                        <span>
                          {calcResult()?.formatted ?? String(calcResult()?.value ?? '')}
                          {calcResult()?.unit ? ` ${calcResult()?.unit}` : ''}
                        </span>
                        <Copy class="w-3 h-3 text-[var(--text-3)]" />
                        <Show when={calcCopied()}>
                          <span class="text-[10.5px] text-[var(--accent-text)]">
                            {isVi() ? 'Đã chép' : 'Copied'}
                          </span>
                        </Show>
                      </button>
                    </Show>
                  </Show>
                </div>
                <Show when={calcResult()?.ok && calcResult()?.bases}>
                  {(bases) => (
                    <div class="flex flex-wrap items-center gap-2 text-[11px] text-[var(--text-2)] shrink-0">
                      <span>DEC {bases().dec}</span>
                      <span>HEX {bases().hex}</span>
                      <span>BIN {bases().bin}</span>
                    </div>
                  )}
                </Show>
              </div>
            )}
          </Show>

          {/* Grouped Results Listbox */}
          <div
            id="omnia-palette-listbox"
            role="listbox"
            aria-label={isVi() ? 'Các lệnh khớp' : 'Matching commands'}
            class="max-h-[380px] overflow-y-auto p-1.5"
          >
            <Show
              when={ranked().length > 0 || omniResults().length > 0 || omniBusy()}
              fallback={
                <div class="px-4 py-8 text-center text-[13px] text-[var(--text-3)]">
                  {isVi() ? 'Không có kết quả trong' : 'No matches in'}{' '}
                  <span class="text-[var(--text-2)]">
                    {isVi() ? activeScopeDef().labelVi : activeScopeDef().label}
                  </span>
                  . <span class="kbd">Alt ←/→</span> {isVi() ? 'để đổi phạm vi.' : 'to switch scope.'}
                </div>
              }
            >
              <For each={groupedEntries()}>
                {(entry) =>
                  entry.kind === 'group' ? (
                    <div
                      class="px-2.5 pt-2.5 pb-1 text-[12px] font-semibold text-[var(--text-3)]"
                      role="presentation"
                    >
                      {entry.label}
                    </div>
                  ) : (
                    <button
                      id={`palette-opt-${entry.cmd.id}`}
                      type="button"
                      role="option"
                      aria-selected={selectedIndex() === entry.flatIndex}
                      data-command-id={entry.cmd.id}
                      onClick={() => {
                        entry.cmd.run();
                        setCommandPaletteOpen(false);
                      }}
                      onMouseEnter={() => setSelectedIndex(entry.flatIndex)}
                      class="w-full h-[38px] px-2.5 rounded-[var(--r-2)] border-0 flex items-center gap-3 text-left text-[13px] cursor-pointer min-w-0 transition-colors"
                      classList={{
                        'bg-[var(--surface-4)] text-[var(--text-1)]': selectedIndex() === entry.flatIndex,
                        'bg-transparent text-[var(--text-1)] hover:bg-[var(--surface-3)]':
                          selectedIndex() !== entry.flatIndex,
                      }}
                    >
                      <CommandIcon kind={entry.cmd.iconKind} selected={selectedIndex() === entry.flatIndex} />
                      <span class="truncate flex-1 font-medium">{entry.cmd.title}</span>
                      <Show when={entry.cmd.shortcut}>
                        <span class="kbd ml-auto shrink-0">{entry.cmd.shortcut}</span>
                      </Show>
                    </button>
                  )
                }
              </For>

              {/* Live 4-Way RRF Omni-Search Results */}
              <Show when={omniResults().length > 0 || omniBusy()}>
                <div
                  data-testid="palette-omni-search-results"
                  class="mt-2 pt-2 border-t border-[var(--line-1)] space-y-1"
                >
                  <div class="px-2.5 py-1 flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--text-3)]">
                    <span class="font-semibold text-[var(--text-2)]">
                      Omni-Search (4-Way RRF) {omniBusy() ? '· …' : `· ${omniResults().length}`}
                    </span>
                    <div class="flex flex-wrap items-center gap-2 font-mono tabular-nums">
                      <Show when={omniSources()}>
                        {(src) => (
                          <span>
                            Code {src().code} · Mem {src().memory} · Graph {src().graph} · Skill {src().skills}
                          </span>
                        )}
                      </Show>
                      <Show when={omniDecayEnabled()}>
                        <span class="text-[var(--ok)]">Ebbinghaus</span>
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
                        return raw === 'skills' ? 'Skill' : raw.charAt(0).toUpperCase() + raw.slice(1);
                      };
                      const rrfVal = () => Number(hit.rrfScore ?? hit.rrf_score ?? 0);
                      const freshVal = () => hit.freshnessScore ?? hit.freshness_score;
                      return (
                        <button
                          type="button"
                          data-omni-hit-id={hit.id}
                          onClick={() => openOmniSearchHit(hit)}
                          class="w-full flex items-start justify-between gap-3 px-2.5 py-2 rounded-[var(--r-2)] border-0 bg-transparent text-left text-[12.5px] cursor-pointer hover:bg-[var(--surface-3)] min-w-0"
                        >
                          <div class="min-w-0 space-y-0.5">
                            <div class="flex items-center gap-2 min-w-0">
                              <span class="chip chip--accent chip--mono !h-[18px] !px-1.5 text-[10.5px] shrink-0">
                                {srcNorm()}
                              </span>
                              <span class="font-medium text-[var(--text-1)] truncate">{hit.title}</span>
                              <Show when={hit.path}>
                                <span class="font-mono text-[11px] text-[var(--text-3)] truncate">
                                  {hit.path}
                                  {hit.line ? `:${hit.line}` : ''}
                                </span>
                              </Show>
                            </div>
                            <Show when={hit.snippet}>
                              <div class="text-[11.5px] text-[var(--text-2)] truncate">{hit.snippet}</div>
                            </Show>
                          </div>
                          <div class="flex items-center gap-2 shrink-0 font-mono text-[11px] tabular-nums text-[var(--text-3)]">
                            <span>RRF {rrfVal().toFixed(3)}</span>
                            <Show when={typeof freshVal() === 'number'}>
                              <span>F:{Number(freshVal()).toFixed(2)}</span>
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

          {/* PR#1 Bottom Legend */}
          <div class="px-4 py-2 border-t border-[var(--line-1)] flex flex-wrap items-center justify-between gap-3 text-[12px] text-[var(--text-3)] bg-[var(--surface-1)]">
            <div class="flex flex-wrap items-center gap-3">
              <span class="inline-flex items-center gap-1">
                <span class="kbd">↑</span>
                <span class="kbd">↓</span>
                <span>{isVi() ? 'di chuyển' : 'move'}</span>
              </span>
              <span class="inline-flex items-center gap-1">
                <span class="kbd">Enter</span>
                <span>{isVi() ? 'chạy' : 'run'}</span>
              </span>
              <span class="inline-flex items-center gap-1">
                <span class="kbd">Esc</span>
                <span>{isVi() ? 'đóng' : 'close'}</span>
              </span>
            </div>
            <span class="font-mono text-[11px]">
              {isVi() ? 'Tiền tố' : 'Prefixes'}: &gt; @ # ? ~ % &amp; ! : ^
            </span>
          </div>
        </div>
      </div>
    </Show>
  );
}
