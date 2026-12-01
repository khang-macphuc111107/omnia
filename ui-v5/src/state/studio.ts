import { createSignal } from 'solid-js';
import { createStore } from 'solid-js/store';
import { api } from '@/api/client';
import { langPref, setLangPref } from '@/i18n';
import { studioV5 } from '@/lib/studio';
import type {
  AgentRunMode,
  AttachmentItem,
  AuxPaneTab,
  BrowserSessionState,
  BtwThread,
  ChatBranchVariant,
  ChatTurnMessage,
  DualScopeModelConfig,
  EffortLevel,
  FocusMode,
  HealthSnapshot,
  ModelConfigEntry,
  ObservabilitySubTab,
  OpenEditorTab,
  RagScope,
  ResearchMode,
  ResearchProgressState,
  ResearchSourceRecord,
  RewindPreviewState,
  SessionRecord,
  SmartAlert,
  SteerQueueEntry,
  StudioPersona,
  ThemeId,
  ThinkMode,
  TopMode,
  WireDialect,
  WorkbenchTab,
  WorkspaceEntry,
} from '@/types';
import type { PreviewDocumentData } from '@/components/common/SourcePreviewModal';
import type { CanvasArtifact } from '@/components/chat/ArtifactCanvasDrawer';
import { downloadTextFile, maskJson, maskText } from '@/utils/privacy';

export { langPref, setLangPref };

// Global Shell state — `topMode` starts on `'chat'` and is NEVER mutated by async startup hydration
export const [topMode, setTopModeSignal] = createSignal<TopMode>('chat');
export const [workbenchTab, setWorkbenchTab] = createSignal<WorkbenchTab>('chat');
export const [obsSubTab, setObsSubTab] = createSignal<ObservabilitySubTab>('router');
export const [sidebarOpen, setSidebarOpen] = createSignal<boolean>(true);
export const [sidebarRail, setSidebarRail] = createSignal<boolean>(false);
export const [ideChatDrawerOpen, setIdeChatDrawerOpen] = createSignal<boolean>(true);
export const [browserChatDrawerOpen, setBrowserChatDrawerOpen] = createSignal<boolean>(true);
export const [commandPaletteOpen, setCommandPaletteOpen] = createSignal<boolean>(false);

// Unified Right AuxPane state (single docked split hosting Artifact | Details | Research | Steer | BTW)
const AUX_WIDTH_MIN = 300;
const AUX_WIDTH_MAX = 960;
const clampAuxWidth = (w: number): number => Math.max(AUX_WIDTH_MIN, Math.min(AUX_WIDTH_MAX, Math.round(w)));
const storedAuxWidth = (() => {
  try {
    if (typeof localStorage !== 'undefined') {
      const raw = Number(localStorage.getItem('omnia.studio.auxPaneWidth'));
      if (Number.isFinite(raw) && raw >= AUX_WIDTH_MIN) return clampAuxWidth(raw);
    }
  } catch {
    // ignore storage errors
  }
  return 400;
})();

export const [auxPaneOpen, setAuxPaneOpen] = createSignal<boolean>(false);
export const [auxPaneTab, setAuxPaneTab] = createSignal<AuxPaneTab>('details');
const [auxPaneWidthSignal, setAuxPaneWidthSignal] = createSignal<number>(storedAuxWidth);
export const auxPaneWidth = auxPaneWidthSignal;

export function setAuxPaneWidth(next: number | ((prev: number) => number)): void {
  const val = clampAuxWidth(typeof next === 'function' ? next(auxPaneWidthSignal()) : next);
  setAuxPaneWidthSignal(val);
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('omnia.studio.auxPaneWidth', String(val));
    }
  } catch {
    // ignore storage errors
  }
}

export function openAuxPane(tab: AuxPaneTab): void {
  setAuxPaneTab(tab);
  setAuxPaneOpen(true);
}

export function closeAuxPane(): void {
  setAuxPaneOpen(false);
}

function makeAuxDrawerAccessors(tab: AuxPaneTab) {
  const isOpen = (): boolean => auxPaneOpen() && auxPaneTab() === tab;
  const setOpen = (next: boolean | ((prev: boolean) => boolean)): void => {
    const val = typeof next === 'function' ? next(isOpen()) : next;
    if (val) {
      openAuxPane(tab);
    } else if (auxPaneTab() === tab) {
      setAuxPaneOpen(false);
    }
  };
  return [isOpen, setOpen] as const;
}

export const [inspectorOpen, setInspectorOpen] = makeAuxDrawerAccessors('details');
export const [btwDrawerOpen, setBtwDrawerOpen] = makeAuxDrawerAccessors('btw');
export const [steerDrawerOpen, setSteerDrawerOpen] = makeAuxDrawerAccessors('steer');
export const [researchDrawerOpen, setResearchDrawerOpen] = makeAuxDrawerAccessors('research');
export const [canvasDrawerOpen, setCanvasDrawerOpen] = makeAuxDrawerAccessors('artifact');

export const [activeCanvasArtifact, setActiveCanvasArtifact] = createSignal<CanvasArtifact | null>(null);
export const [focusedCitationId, setFocusedCitationId] = createSignal<string | null>(null);
export const [activePreviewDoc, setActivePreviewDoc] = createSignal<PreviewDocumentData | null>(null);
export const [wsConnected, setWsConnected] = createSignal<boolean>(false);

// Default-ON Steer #18-#23 Adaptive Intelligence & Focus Mode Toggles
export const [focusMode, setFocusMode] = createSignal<FocusMode>('solo');
export const [researchMode, setResearchMode] = createSignal<ResearchMode>('auto');
export const [thinkMode, setThinkMode] = createSignal<ThinkMode>('auto');
export const [ragScope, setRagScope] = createSignal<RagScope>('local_global');

export const DEFAULT_STUDIO_PERSONAS: StudioPersona[] = [
  {
    id: 'gem-principal-architect',
    name: 'Principal Architect',
    icon: 'compass',
    description: 'Systems architecture, tradeoffs, Rust/Win32 performance, and zero-regression reviews.',
    modelId: 'htmustc-claude/claude-opus-5-5',
    effort: 'max',
    temperature: 0.3,
    topP: 0.95,
    systemPrompt: 'Act as a Principal Systems Architect. Prioritize invariants, clean interfaces, concrete complexity tradeoffs, and verifiable acceptance checks.',
    focusMode: 'solo',
  },
  {
    id: 'gem-deep-researcher',
    name: 'Deep Researcher',
    icon: 'globe',
    description: 'Perplexity + Gemini Deep Research synthesis with strict [S###] inline citations and evidence grading.',
    modelId: 'htmustc-gemini/gemini-4-carbon',
    effort: 'max',
    temperature: 0.2,
    topP: 0.9,
    systemPrompt: 'Act as a rigorous research synthesizer. Cite every non-trivial claim with [S###]/[G###], separate observed facts from inferences, and flag blocked sources honestly.',
    focusMode: 'deep',
  },
  {
    id: 'gem-code-reviewer',
    name: 'Code Reviewer',
    icon: 'shield',
    description: 'Security, concurrency, SQLite WAL, and edge-case bug hunting with crisp unified diffs.',
    modelId: 'htmustc-openai/gpt-6.2-sol',
    effort: 'max',
    temperature: 0.1,
    topP: 0.9,
    systemPrompt: 'Act as an adversarial senior code reviewer. Hunt for race conditions, injection/framing bugs, resource leaks, and silent regressions with exact file:line citations.',
    focusMode: 'code',
  },
  {
    id: 'gem-math-proof-lab',
    name: 'Math & Proof Lab',
    icon: 'sigma',
    description: 'Formal derivations, counterexamples, and clean KaTeX LaTeX notation.',
    modelId: 'htmustc-claude/claude-sonnet-5-5',
    effort: 'max',
    temperature: 0.15,
    topP: 0.9,
    systemPrompt: 'Act as a mathematical physicist and formal verifier. Derive results step-by-step using clean LaTeX ($$...$$), state assumptions explicitly, and test edge cases.',
    focusMode: 'academic',
  },
];

export const [studioPersonas, setStudioPersonas] = createStore<StudioPersona[]>(DEFAULT_STUDIO_PERSONAS);
export const [activePersonaId, setActivePersonaId] = createSignal<string | null>(null);

export function activePersona(): StudioPersona | null {
  const id = activePersonaId();
  if (!id) return null;
  return studioPersonas.find((p) => p.id === id) ?? null;
}

export function selectStudioPersona(id: string | null): void {
  setActivePersonaId(id);
  if (!id) {
    flashNotice('Cleared active Gem / Persona');
    return;
  }
  const p = studioPersonas.find((x) => x.id === id);
  if (p) {
    setFocusMode(p.focusMode);
    if (p.modelId) setModelConfig('mainModel', p.modelId);
    if (p.effort) setModelConfig('mainEffort', p.effort);
    flashNotice(`Activated Gem: ${p.name} (${p.effort})`);
  }
}

export async function refreshStudioPersonas(): Promise<void> {
  const res = await api.listStudioPersonas();
  if (res.ok) {
    const raw = (res.data.personas ?? res.data.items ?? []) as Array<Record<string, unknown>>;
    if (Array.isArray(raw) && raw.length > 0) {
      setStudioPersonas(
        raw.map((p, idx) => ({
          id: String(p.id ?? `gem-${idx}`),
          name: String(p.name ?? 'Omnia Gem'),
          icon: String(p.icon ?? 'sparkles'),
          description: String(p.description ?? ''),
          modelId: String(p.modelId ?? p.model_id ?? modelConfig.mainModel),
          effort: (String(p.effort ?? 'max') as EffortLevel),
          temperature: Number(p.temperature ?? 0.3),
          topP: Number(p.topP ?? p.top_p ?? 0.95),
          systemPrompt: String(p.systemPrompt ?? p.system_prompt ?? ''),
          focusMode: (String(p.focusMode ?? p.focus_mode ?? 'solo') as FocusMode),
          pinnedFiles: Array.isArray(p.pinnedFiles ?? p.pinned_files)
            ? ((p.pinnedFiles ?? p.pinned_files) as unknown[]).map(String)
            : [],
        })),
      );
    }
  }
}

export function openCanvasArtifact(art: CanvasArtifact): void {
  const withVersion: CanvasArtifact = {
    ...art,
    versions:
      art.versions && art.versions.length > 0
        ? art.versions
        : [{ label: 'v1', content: art.content, ts: Date.now() }],
  };
  setActiveCanvasArtifact(withVersion);
  setCanvasDrawerOpen(true);
}

export function toggleCanvasDrawer(): void {
  if (canvasDrawerOpen()) {
    setCanvasDrawerOpen(false);
    return;
  }
  if (!activeCanvasArtifact()) {
    openCanvasArtifact({
      id: 'canvas-starter',
      title: 'Omnia Live Canvas Playground',
      kind: 'html',
      language: 'html',
      content:
        '<div style="font-family:system-ui,sans-serif;padding:16px"><h3>Omnia Live Artifact Canvas</h3><p>Edit HTML, SVG, Mermaid, Code, CSV, or JSON live with Split &amp; Diff views.</p></div>',
    });
    return;
  }
  setCanvasDrawerOpen(true);
}

export function updateCanvasArtifactContent(content: string, label?: string): void {
  const cur = activeCanvasArtifact();
  if (!cur) return;
  const prevVersions = cur.versions ?? [{ label: 'v1', content: cur.content, ts: Date.now() }];
  const nextLabel = label || `v${prevVersions.length + 1}`;
  setActiveCanvasArtifact({
    ...cur,
    content,
    versions: [...prevVersions, { label: nextLabel, content, ts: Date.now() }],
  });
}

export function refineCanvasArtifact(instruction: string, currentContent: string): void {
  const cur = activeCanvasArtifact();
  const title = cur?.title || 'Artifact';
  const kind = cur?.kind || 'code';
  const prompt = `Refine ${kind} artifact "${title}" with this instruction: ${instruction}\n\n\`\`\`${cur?.language || kind}\n${currentContent}\n\`\`\``;
  setTopMode('chat');
  setWorkbenchTab('chat');
  void sendComposerMessage(prompt);
}
export const [researchSources, setResearchSources] = createStore<ResearchSourceRecord[]>([]);
export const [researchProgress, setResearchProgress] = createStore<ResearchProgressState>({
  active: false,
  stage: 'idle',
  detail: '',
  searchedCount: 0,
  extractedCount: 0,
});
export const [lifecycleRefreshSeq, setLifecycleRefreshSeq] = createSignal<number>(0);
export const [modelPickerTriggerSeq, setModelPickerTriggerSeq] = createSignal<number>(0);
export const [speedtestTriggerSeq, setSpeedtestTriggerSeq] = createSignal<number>(0);
export const [dnsBenchTriggerSeq, setDnsBenchTriggerSeq] = createSignal<number>(0);
export const [globalNotice, setGlobalNotice] = createSignal<string>('');

const storedPrivacy =
  typeof localStorage !== 'undefined' && localStorage.getItem('omnia.studio.privacyMask') === 'true';
export const [privacyMask, setPrivacyMaskSignal] = createSignal<boolean>(storedPrivacy);

export function setPrivacyMask(enabled: boolean): void {
  setPrivacyMaskSignal(enabled);
  try {
    localStorage.setItem('omnia.studio.privacyMask', String(enabled));
  } catch {
    // ignore storage quota errors
  }
  flashNotice(enabled ? 'Privacy Mask ON (IPs/MACs/SSIDs/paths masked)' : 'Privacy Mask OFF');
}

export function togglePrivacyMask(): void {
  setPrivacyMask(!privacyMask());
}

let noticeTimer: ReturnType<typeof setTimeout> | null = null;
export function flashNotice(msg: string, durationMs = 2800): void {
  setGlobalNotice(msg);
  if (noticeTimer) clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => setGlobalNotice(''), durationMs);
}

const storedTheme =
  (typeof localStorage !== 'undefined' && (localStorage.getItem('omnia.studio.theme') as ThemeId)) || 'obsidian';
export const [themePref, setThemePrefSignal] = createSignal<ThemeId>(storedTheme);

export type ContrastPref = 'default' | 'more';
export type MotionPref = 'system' | 'reduced';
export type DensityPref = 'comfortable' | 'compact';

const storedDensity: DensityPref =
  typeof localStorage !== 'undefined' && localStorage.getItem('omnia.studio.density') === 'compact'
    ? 'compact'
    : 'comfortable';
export const [densityPref, setDensityPrefSignal] = createSignal<DensityPref>(storedDensity);

export function applyDensityMode(mode: DensityPref): void {
  setDensityPrefSignal(mode);
  if (typeof document !== 'undefined') {
    document.documentElement.setAttribute('data-density', mode);
  }
  try {
    localStorage.setItem('omnia.studio.density', mode);
  } catch {
    // ignore storage quota errors
  }
}

const storedContrast: ContrastPref =
  typeof localStorage !== 'undefined' && localStorage.getItem('omnia.studio.contrast') === 'more'
    ? 'more'
    : 'default';
export const [contrastPref, setContrastPrefSignal] = createSignal<ContrastPref>(storedContrast);

const storedMotion: MotionPref =
  typeof localStorage !== 'undefined' && localStorage.getItem('omnia.studio.motion') === 'reduced'
    ? 'reduced'
    : 'system';
export const [motionPref, setMotionPrefSignal] = createSignal<MotionPref>(storedMotion);

export function applyContrastMode(mode: ContrastPref): void {
  setContrastPrefSignal(mode);
  if (typeof document !== 'undefined') {
    if (mode === 'more') {
      document.documentElement.setAttribute('data-contrast', 'more');
    } else {
      document.documentElement.removeAttribute('data-contrast');
    }
  }
  try {
    localStorage.setItem('omnia.studio.contrast', mode);
  } catch {
    // ignore storage quota errors
  }
}

export function toggleContrastMode(): void {
  const next: ContrastPref = contrastPref() === 'more' ? 'default' : 'more';
  applyContrastMode(next);
  flashNotice(next === 'more' ? 'High Contrast (WCAG AAA) ON' : 'High Contrast (WCAG AAA) OFF');
}

export function applyMotionMode(mode: MotionPref): void {
  setMotionPrefSignal(mode);
  if (typeof document !== 'undefined') {
    if (mode === 'reduced') {
      document.documentElement.setAttribute('data-motion', 'reduced');
    } else {
      document.documentElement.removeAttribute('data-motion');
    }
  }
  try {
    localStorage.setItem('omnia.studio.motion', mode);
  } catch {
    // ignore storage quota errors
  }
}

export function toggleReducedMotion(): void {
  const next: MotionPref = motionPref() === 'reduced' ? 'system' : 'reduced';
  applyMotionMode(next);
  flashNotice(next === 'reduced' ? 'Reduced Motion ON (animations paused)' : 'Reduced Motion: Follow System');
}

export function isReducedMotionActive(): boolean {
  if (motionPref() === 'reduced') return true;
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

interface WebView2HostWindow extends Window {
  chrome?: {
    webview?: {
      postMessage?: (message: unknown) => void;
    };
  };
}

export function applyTheme(pref: ThemeId): void {
  setThemePrefSignal(pref);
  let resolved = pref;
  if (pref === 'system') {
    resolved =
      typeof window !== 'undefined' && window.matchMedia('(prefers-color-scheme: light)').matches
        ? 'alabaster'
        : 'obsidian';
  }
  if (typeof document !== 'undefined') {
    document.documentElement.setAttribute('data-theme', resolved);
    document.documentElement.setAttribute('data-theme-pref', pref);
    document.documentElement.style.colorScheme = resolved === 'alabaster' ? 'light' : 'dark';
    const computedRailBg = getComputedStyle(document.documentElement).getPropertyValue('--bg-rail').trim();
    document.documentElement.style.backgroundColor = computedRailBg || 'var(--bg-rail)';
  }
  if (typeof window !== 'undefined') {
    (window as WebView2HostWindow).chrome?.webview?.postMessage?.({
      type: 'omnia:theme-sync',
      theme: resolved,
    });
  }
  try {
    localStorage.setItem('omnia.studio.theme', pref);
  } catch {
    // ignore storage quota errors
  }
}

const storedWireDialect =
  (typeof localStorage !== 'undefined' && (localStorage.getItem('omnia.studio.wireDialect') as WireDialect)) || 'auto';
export const [wireDialect, setWireDialectSignal] = createSignal<WireDialect>(storedWireDialect);

export function applyWireDialect(dialect: WireDialect): void {
  setWireDialectSignal(dialect);
  try {
    localStorage.setItem('omnia.studio.wireDialect', dialect);
  } catch {
    // ignore storage quota errors
  }
}

const storedProviderBaseUrl =
  (typeof localStorage !== 'undefined' && localStorage.getItem('omnia.studio.baseUrl')) || '';
export const [providerBaseUrl, setProviderBaseUrlSignal] = createSignal<string>(storedProviderBaseUrl);

export function applyProviderBaseUrl(url: string): void {
  const clean = url.trim();
  setProviderBaseUrlSignal(clean);
  try {
    localStorage.setItem('omnia.studio.baseUrl', clean);
  } catch {
    // ignore storage quota errors
  }
}

export function setTopMode(mode: TopMode): void {
  setTopModeSignal(mode);
}

export function openWorkbench(tab: WorkbenchTab): void {
  setTopModeSignal('chat');
  setWorkbenchTab(tab);
  if (tab === 'benchmarks') {
    setObsSubTab('benchmarks');
  }
}

export function openObservabilityTab(subTab: ObservabilitySubTab): void {
  setTopModeSignal('chat');
  setWorkbenchTab(subTab === 'benchmarks' ? 'benchmarks' : 'observability');
  setObsSubTab(subTab);
}

export function triggerQuickSpeedtest(): void {
  openObservabilityTab('network');
  setSpeedtestTriggerSeq((n) => n + 1);
}

export function triggerDnsBenchmark(): void {
  openObservabilityTab('network');
  setDnsBenchTriggerSeq((n) => n + 1);
}

// Live Health & Telemetry
export const [health, setHealth] = createStore<HealthSnapshot>({
  ok: false,
  studioOnline: false,
  runtimeReachable: false,
  providerConfigured: false,
  configuredProviders: [],
  crateCount: null,
  rustFiles: null,
  workingSetBytes: null,
  compiler: 'rustc',
  branch: 'omnia-sota-harness',
  tokenBudget: null,
  runtimeOnline: false,
});

// Live WS feeds for Network Speedtest & Smart Alerts
export const [smartAlerts, setSmartAlerts] = createStore<SmartAlert[]>([]);
export const [liveSpeedtestWsEvent, setLiveSpeedtestWsEvent] = createSignal<{
  event: string;
  payload: Record<string, unknown>;
  seq: number;
} | null>(null);
let speedtestWsSeq = 0;

// Unified SQLite Sessions
export const [sessions, setSessions] = createStore<SessionRecord[]>([]);
export const [activeSessionId, setActiveSessionId] = createSignal<string>('session-default');
export const [rewindPreview, setRewindPreview] = createSignal<RewindPreviewState | null>(null);

// Chat & Agent Streaming State
export const [agentRunMode, setAgentRunMode] = createSignal<AgentRunMode>('solo');
export const [messages, setMessages] = createStore<ChatTurnMessage[]>([]);
export const [isStreaming, setIsStreaming] = createSignal<boolean>(false);
export const [steerQueue, setSteerQueue] = createStore<SteerQueueEntry[]>([]);
export const [composerDraft, setComposerDraft] = createSignal<string>('');
export const [composerCaret, setComposerCaret] = createSignal<number>(0);
export const [attachments, setAttachments] = createStore<AttachmentItem[]>([]);
export const [pendingPasteChoice, setPendingPasteChoice] = createSignal<{
  text: string;
  sha256: string;
  sizeBytes: number;
  name: string;
} | null>(null);

const ALL_FIVE_EFFORTS: EffortLevel[] = ['low', 'medium', 'high', 'xhigh', 'max'];

// Dual-Scope Main vs Subagent Model + Effort (Steer #16 aligned: 5 effort levels, default max)
export const DEFAULT_MODEL_CATALOG: ModelConfigEntry[] = [
  {
    spec: 'htmustc-claude/claude-sonnet-5-5',
    name: 'Claude Sonnet 5.5',
    provider: 'htmustc-claude',
    efforts: ALL_FIVE_EFFORTS,
    defaultEffort: 'max',
    contextWindow: 200000,
  },
  {
    spec: 'htmustc-claude/claude-opus-5-5',
    name: 'Claude Opus 5.5',
    provider: 'htmustc-claude',
    efforts: ALL_FIVE_EFFORTS,
    defaultEffort: 'max',
    contextWindow: 200000,
  },
  {
    spec: 'htmustc-openai/gpt-6.2-sol',
    name: 'GPT-6.2 Sol',
    provider: 'htmustc-openai',
    efforts: ALL_FIVE_EFFORTS,
    defaultEffort: 'max',
    contextWindow: 400000,
  },
  {
    spec: 'htmustc-openai/gpt-6-luna',
    name: 'GPT-6 Luna',
    provider: 'htmustc-openai',
    efforts: ALL_FIVE_EFFORTS,
    defaultEffort: 'max',
    contextWindow: 400000,
  },
  {
    spec: 'htmustc-gemini/gemini-4-carbon',
    name: 'Gemini 4 Carbon',
    provider: 'htmustc-gemini',
    efforts: ALL_FIVE_EFFORTS,
    defaultEffort: 'max',
    contextWindow: 1000000,
  },
  {
    spec: 'htmustc-gemini/gemini-3.8-flash',
    name: 'Gemini 3.8 Flash',
    provider: 'htmustc-gemini',
    efforts: ALL_FIVE_EFFORTS,
    defaultEffort: 'medium',
    contextWindow: 1000000,
  },
];

export const [modelCatalog, setModelCatalog] = createStore<ModelConfigEntry[]>(DEFAULT_MODEL_CATALOG);
export const [modelConfig, setModelConfig] = createStore<DualScopeModelConfig>({
  mainModel: 'htmustc-claude/claude-sonnet-5-5',
  mainEffort: 'max',
  subagentModel: 'htmustc-gemini/gemini-3.8-flash',
  subagentEffort: 'high',
});

export async function updateDualModelConfig(patch: Partial<DualScopeModelConfig>): Promise<void> {
  const next: DualScopeModelConfig = { ...modelConfig, ...patch };
  setModelConfig(next);
  const res = await api.saveModelsConfig(next);
  if (!res.ok) {
    flashNotice(`Model config save note (${res.error.code}): ${res.error.message}`);
  }
}

// Unified Quote + BTW Side-Thread State
export const [btwThreads, setBtwThreads] = createStore<BtwThread[]>([]);
export const [activeBtwQuote, setActiveBtwQuote] = createSignal<{
  text: string;
  sourceLabel?: string;
  messageId?: string;
  surface: 'chat' | 'notebook';
  notebookId?: string;
} | null>(null);
export const [activeBtwThreadId, setActiveBtwThreadId] = createSignal<string | null>(null);

export function openQuoteBtw(quote: {
  text: string;
  sourceLabel?: string;
  messageId?: string;
  surface?: 'chat' | 'notebook';
  notebookId?: string;
}): void {
  setActiveBtwQuote({
    text: quote.text,
    sourceLabel: quote.sourceLabel,
    messageId: quote.messageId,
    surface: quote.surface ?? 'chat',
    notebookId: quote.notebookId,
  });
  setActiveBtwThreadId(null);
  setBtwDrawerOpen(true);
}

// IDE Workspace & Multi-Tab CodeMirror State
export const [workspaceRoot, setWorkspaceRoot] = createSignal<string>('');
export const [workspaceTree, setWorkspaceTree] = createStore<WorkspaceEntry[]>([]);
export const [openTabs, setOpenTabs] = createStore<OpenEditorTab[]>([]);
export const [activeTabPath, setActiveTabPath] = createSignal<string | null>(null);
export const [ideGitStatus, setIdeGitStatus] = createSignal<Record<string, unknown>>({});

// Browser CDP Isolated Session State
export const [browserState, setBrowserState] = createStore<BrowserSessionState>({
  active: false,
  url: 'https://example.com',
  cursorX: 0,
  cursorY: 0,
  manualControl: false,
  consoleLogs: [],
});

let currentStreamController: AbortController | null = null;

export function abortActiveStream(): void {
  if (currentStreamController) {
    currentStreamController.abort();
    currentStreamController = null;
  }
  setIsStreaming(false);
  const sid = activeSessionId();
  void api.stopChat(sid);
  void fetch('/api/router/cancel', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      sessionId: sid,
      session_id: sid,
      cancelAllActive: false,
      note: 'chat_stream_aborted',
    }),
  }).catch(() => {
    // non-fatal best-effort reservation cancel (AUD-24)
  });
}

export function openSourcePreview(doc: PreviewDocumentData): void {
  setActivePreviewDoc(doc);
}

export async function refreshResearchSources(): Promise<void> {
  const res = await api.listResearchSources('');
  if (res.ok) {
    const raw = (res.data.sources ?? res.data.items ?? []) as Array<Record<string, unknown>>;
    if (Array.isArray(raw)) {
      setResearchSources(
        raw.map((s, idx) => ({
          citationId: String(s.citationId ?? s.citation_id ?? s.id ?? `S${String(idx + 1).padStart(3, '0')}`),
          tier: String(s.tier ?? 'local'),
          status: String(s.status ?? 'extracted'),
          url: String(s.url ?? s.sourceUrl ?? ''),
          canonicalUrl: s.canonicalUrl ? String(s.canonicalUrl) : undefined,
          title: s.title ? String(s.title) : undefined,
          domain: s.domain ? String(s.domain) : undefined,
          httpStatus: typeof s.httpStatus === 'number' ? s.httpStatus : null,
          sha256: s.sha256 ? String(s.sha256) : undefined,
          excerpt: s.excerpt ? String(s.excerpt) : s.snippet ? String(s.snippet) : undefined,
          content: s.content ? String(s.content) : undefined,
          evidenceGrade: s.evidenceGrade ? String(s.evidenceGrade) : s.grade ? String(s.grade) : undefined,
          blockedReason: s.blockedReason ? String(s.blockedReason) : undefined,
          observedAtMs: typeof s.observedAtMs === 'number' ? s.observedAtMs : undefined,
        })),
      );
    }
  }
}

export function openCitationSource(citationId: string): void {
  setFocusedCitationId(citationId);
  setResearchDrawerOpen(true);
  void refreshResearchSources();
}

export async function runQuickDeepResearch(query: string, scope: 'web' | 'academic' | 'all' = 'all'): Promise<void> {
  const clean = query.trim();
  if (!clean) {
    setResearchDrawerOpen(true);
    void refreshResearchSources();
    return;
  }
  setResearchDrawerOpen(true);
  setResearchProgress({ active: true, stage: 'searching', detail: clean, searchedCount: 0, extractedCount: 0 });
  const res = await api.runResearchSearch(clean, scope, true, 8);
  await refreshResearchSources();
  if (res.ok) {
    const ledger = (res.data.ledger ?? {}) as Record<string, unknown>;
    setResearchProgress({
      active: false,
      stage: 'complete',
      detail: `Indexed query "${clean.slice(0, 48)}"`,
      searchedCount: Number(ledger.searched ?? researchSources.length),
      extractedCount: Number(ledger.extracted ?? 0),
    });
    flashNotice(`Deep Research updated Sources Ledger (${researchSources.length} sources)`);
  } else {
    setResearchProgress({ active: false, stage: 'error', detail: res.error.message, searchedCount: 0, extractedCount: 0 });
    flashNotice(`Research note (${res.error.code}): ${res.error.message}`);
  }
}

export async function runPerplexityResearchAnswer(
  query: string,
  focus: 'web' | 'academic' | 'code' | 'rag' | 'deep' = 'web',
  planSteps?: string[],
): Promise<void> {
  const clean = query.trim();
  if (!clean) return;
  const startedAt = Date.now();
  setTopMode('chat');
  setWorkbenchTab('chat');
  setResearchProgress({ active: true, stage: `answering:${focus}`, detail: clean, searchedCount: 0, extractedCount: 0 });

  const userMsg: ChatTurnMessage = {
    id: `u-${Date.now()}`,
    role: 'user',
    content: clean,
    mode: agentRunMode(),
    model: modelConfig.mainModel,
    effort: modelConfig.mainEffort,
    timestamp: Date.now(),
    turnIdx: messages.length,
  };
  const assistantId = `a-${Date.now() + 1}`;
  const assistantMsg: ChatTurnMessage = {
    id: assistantId,
    role: 'assistant',
    content: '',
    model: `Perplexity-Engine (${focus})`,
    effort: modelConfig.mainEffort,
    mode: agentRunMode(),
    timestamp: Date.now() + 1,
    turnIdx: messages.length + 1,
    streaming: true,
  };
  setMessages([...messages, userMsg, assistantMsg]);

  const res = await api.runResearchAnswer({
    query: clean,
    focus,
    planSteps: planSteps && planSteps.length > 0 ? planSteps : undefined,
  });
  await refreshResearchSources();

  const idx = messages.findIndex((m) => m.id === assistantId);
  if (res.ok) {
    const d = res.data;
    const answerMd = String(d.answer_markdown ?? d.answerMarkdown ?? d.answer ?? 'Research answer synthesized.');
    const rawSources = (d.sources ?? []) as Array<Record<string, unknown>>;
    const normSources: ResearchSourceRecord[] = Array.isArray(rawSources)
      ? rawSources.map((s, i) => ({
          citationId: String(s.citationId ?? s.citation_id ?? s.id ?? `S${String(i + 1).padStart(3, '0')}`),
          tier: String(s.tier ?? 'web'),
          status: String(s.status ?? 'extracted'),
          url: String(s.url ?? s.canonicalUrl ?? ''),
          canonicalUrl: s.canonicalUrl ? String(s.canonicalUrl) : undefined,
          title: s.title ? String(s.title) : undefined,
          domain: s.domain ? String(s.domain) : undefined,
          excerpt: s.excerpt ? String(s.excerpt) : s.snippet ? String(s.snippet) : undefined,
          content: s.content ? String(s.content) : undefined,
          evidenceGrade: s.evidenceGrade ? String(s.evidenceGrade) : undefined,
          blockedReason: s.blockedReason ? String(s.blockedReason) : undefined,
        }))
      : [];
    const citations = Array.isArray(d.citations)
      ? d.citations.map(String)
      : normSources.map((s) => s.citationId);
    const related = Array.isArray(d.related_questions ?? d.relatedQuestions)
      ? ((d.related_questions ?? d.relatedQuestions) as unknown[]).map(String)
      : [];
    const elapsed = Date.now() - startedAt;
    if (idx !== -1) {
      setMessages(idx, {
        ...messages[idx],
        content: answerMd,
        sources: normSources,
        citations,
        relatedQuestions: related,
        durationMs: elapsed,
        estimatedTokens: Math.max(1, Math.ceil(answerMd.length / 4)),
        streaming: false,
      });
    }
    setResearchProgress({
      active: false,
      stage: 'complete',
      detail: `${normSources.length} sources synthesized (${focus})`,
      searchedCount: normSources.length,
      extractedCount: normSources.filter((s) => s.status === 'extracted').length,
    });
    flashNotice(`Research Answer ready (${normSources.length} sources · ${related.length} follow-ups)`);
  } else {
    if (idx !== -1) {
      setMessages(idx, {
        ...messages[idx],
        error: `Research answer (${res.error.code}): ${res.error.message}`,
        streaming: false,
      });
    }
    setResearchProgress({ active: false, stage: 'error', detail: res.error.message, searchedCount: 0, extractedCount: 0 });
  }
}

export async function editAndBranchMessage(msgIdx: number, nextContent: string): Promise<void> {
  const clean = nextContent.trim();
  const target = messages[msgIdx];
  if (!target || !clean) return;
  const existingBranches: ChatBranchVariant[] =
    target.branches && target.branches.length > 0
      ? [...target.branches]
      : [
          {
            id: `${target.id}-v1`,
            content: target.content,
            thinking: target.thinking,
            model: target.model,
            effort: target.effort,
            createdAt: target.timestamp,
          },
        ];
  const newBranch: ChatBranchVariant = {
    id: `${target.id}-v${existingBranches.length + 1}`,
    content: clean,
    model: target.model,
    effort: target.effort,
    createdAt: Date.now(),
  };
  const allBranches = [...existingBranches, newBranch];
  setMessages(msgIdx, {
    ...target,
    content: clean,
    branches: allBranches,
    activeBranchIdx: allBranches.length - 1,
  });
  void api.createSessionBranch(activeSessionId(), {
    parentMsgId: target.id,
    role: target.role,
    content: clean,
    modelId: target.model,
    effort: target.effort,
  });
  flashNotice(`Branched turn T${msgIdx} (${allBranches.length}/${allBranches.length})`);
  if (target.role === 'user') {
    await sendComposerMessage(clean);
  }
}

export async function regenerateAssistantTurn(msgIdx: number): Promise<void> {
  const target = messages[msgIdx];
  if (!target || target.role !== 'assistant') return;
  let userPrompt = '';
  for (let i = msgIdx - 1; i >= 0; i--) {
    if (messages[i]?.role === 'user') {
      userPrompt = messages[i].content;
      break;
    }
  }
  if (!userPrompt) {
    flashNotice('No preceding user prompt found to regenerate');
    return;
  }
  const existingBranches: ChatBranchVariant[] =
    target.branches && target.branches.length > 0
      ? [...target.branches]
      : [
          {
            id: `${target.id}-v1`,
            content: target.content,
            thinking: target.thinking,
            model: target.model,
            effort: target.effort,
            createdAt: target.timestamp,
            toolCalls: target.toolCalls,
            citations: target.citations,
            relatedQuestions: target.relatedQuestions,
          },
        ];
  setMessages(msgIdx, {
    ...target,
    branches: existingBranches,
    activeBranchIdx: existingBranches.length - 1,
  });
  void api.createSessionBranch(activeSessionId(), {
    parentMsgId: target.id,
    role: 'assistant',
    content: target.content,
    modelId: target.model,
    effort: target.effort,
    thinkingText: target.thinking,
  });
  flashNotice(`Saved branch ${existingBranches.length} & regenerating response...`);
  await sendComposerMessage(userPrompt);
}

export function switchMessageBranch(msgIdx: number, delta: number): void {
  const target = messages[msgIdx];
  if (!target || !target.branches || target.branches.length <= 1) return;
  const cur = target.activeBranchIdx ?? target.branches.length - 1;
  const next = (cur + delta + target.branches.length) % target.branches.length;
  const variant = target.branches[next];
  setMessages(msgIdx, {
    ...target,
    content: variant.content,
    thinking: variant.thinking ?? target.thinking,
    model: variant.model ?? target.model,
    effort: variant.effort ?? target.effort,
    activeBranchIdx: next,
  });
}

export async function refreshSteerQueue(): Promise<void> {
  const res = await api.listSteerQueue();
  if (res.ok) {
    const raw = (res.data.items ?? res.data.queue ?? res.data.entries) as Array<Record<string, unknown>> | undefined;
    if (Array.isArray(raw)) {
      setSteerQueue(
        raw.map((item, idx) => ({
          id: String(item.id ?? item.itemId ?? `steer-${idx}`),
          prompt: String(item.prompt ?? item.text ?? item.message ?? ''),
          mode: (String(item.mode ?? 'ADDITIVE_INTAKE') as SteerQueueEntry['mode']),
          status: (String(item.status ?? 'queued') as SteerQueueEntry['status']),
          createdAt: Number(item.createdAtMs ?? item.created_at_ms ?? item.createdAt ?? Date.now()),
          tokenBudget: null,
        })),
      );
    }
  }
}

export async function refreshSmartAlerts(): Promise<void> {
  const res = await api.getSmartAlerts(privacyMask());
  if (res.ok) {
    const list = (res.data.alerts ?? res.data.items) as Array<Record<string, unknown>> | undefined;
    if (Array.isArray(list)) {
      setSmartAlerts(
        list.map((a, idx) => ({
          id: String(a.id ?? `alert-${idx}`),
          severity: (a.severity === 'critical' || a.severity === 'warning' ? a.severity : 'info') as SmartAlert['severity'],
          category: String(a.category ?? 'telemetry'),
          title: String(a.title ?? a.code ?? 'System Notice'),
          detail: String(a.detail ?? a.message ?? ''),
          targetTab: (a.targetTab as ObservabilitySubTab | undefined) ?? 'telemetry',
          recordedAtMs: Number(a.recordedAtMs ?? Date.now()),
        })),
      );
    }
  }
}

export async function selectAndLoadSession(sessionId: string): Promise<void> {
  setActiveSessionId(sessionId);
  const res = await api.getSessionMessages(sessionId);
  if (res.ok && Array.isArray(res.data.messages)) {
    const loaded: ChatTurnMessage[] = res.data.messages.map((m, i) => ({
      id: String(m.id ?? `msg-${i}`),
      role: m.role === 'user' || m.role === 'assistant' || m.role === 'system' ? m.role : 'assistant',
      content: String(m.content ?? ''),
      thinking: m.thinking ? String(m.thinking) : undefined,
      model: m.model ? String(m.model) : undefined,
      effort: (m.effort as EffortLevel | undefined) ?? undefined,
      timestamp: Number(m.created_at ?? m.timestamp ?? Date.now()),
      turnIdx: Number(m.turn_idx ?? i),
      citations: Array.isArray(m.citations) ? m.citations.map(String) : undefined,
    }));
    setMessages(loaded);
  }
}

export async function openRewindPreview(targetTurn: number): Promise<void> {
  const sid = activeSessionId();
  const clamped = Math.max(0, Math.min(targetTurn, Math.max(messages.length - 1, 0)));
  const res = await api.previewRewind(sid, clamped);
  if (res.ok) {
    const d = res.data;
    const files = Array.isArray(d.affectedFiles ?? d.affected_files)
      ? ((d.affectedFiles ?? d.affected_files) as unknown[]).map(String)
      : [];
    setRewindPreview({
      sessionId: sid,
      targetTurn: clamped,
      totalTurns: messages.length,
      turnsToDrop: Number(d.turnsToDrop ?? d.turns_to_drop ?? Math.max(0, messages.length - clamped - 1)),
      affectedFiles: files,
      diffPatch: String(d.diffPatch ?? d.diff_patch ?? d.patch ?? ''),
      summary: String(
        d.summary ?? d.note ?? `Rewind session ${sid} to turn T${clamped} (${Math.max(0, messages.length - clamped - 1)} turns truncated).`,
      ),
      checkpointHash: d.checkpointHash ? String(d.checkpointHash) : undefined,
    });
  } else {
    const dropped = messages.slice(clamped + 1);
    const localPatch = dropped
      .map((m, idx) => `--- turn/T${clamped + 1 + idx} (${m.role})\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-${m.content.slice(0, 140).replace(/\r?\n/g, ' ')}`)
      .join('\n');
    setRewindPreview({
      sessionId: sid,
      targetTurn: clamped,
      totalTurns: messages.length,
      turnsToDrop: dropped.length,
      affectedFiles: [],
      diffPatch: localPatch,
      summary: `Preview generated locally (${res.error.code}): rewinding to T${clamped} drops ${dropped.length} subsequent turn(s).`,
    });
  }
}

export async function confirmRewindExecution(): Promise<void> {
  const preview = rewindPreview();
  if (!preview) return;
  const res = await api.rewindSession(preview.sessionId, preview.targetTurn);
  setRewindPreview(null);
  if (res.ok) {
    await selectAndLoadSession(preview.sessionId);
    flashNotice(`Rewound session to turn T${preview.targetTurn}`);
  } else {
    flashNotice(`Rewind failed (${res.error.code}): ${res.error.message}`);
  }
}

export async function compactActiveSession(): Promise<void> {
  const res = await api.compactSession(activeSessionId());
  if (res.ok) {
    flashNotice(String(res.data.summary ?? res.data.message ?? 'Lakeview anchored compaction completed'));
    await selectAndLoadSession(activeSessionId());
  } else {
    flashNotice(`Compact failed (${res.error.code}): ${res.error.message}`);
  }
}

export function exportActiveSession(format: 'json' | 'markdown' | 'html'): void {
  const masked = privacyMask();
  const payload = maskJson(
    {
      exportedAt: new Date().toISOString(),
      privacyMask: masked,
      sessionId: activeSessionId(),
      modelConfig: { ...modelConfig },
      messages: messages.map((m) => ({
        role: m.role,
        content: m.content,
        model: m.model,
        effort: m.effort,
        timestamp: m.timestamp,
      })),
    },
    masked,
  );
  if (format === 'json') {
    downloadTextFile(`omnia-session-${activeSessionId()}.json`, JSON.stringify(payload, null, 2), 'application/json;charset=utf-8');
  } else if (format === 'html') {
    const esc = (s: string) =>
      s.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
    const cs = typeof document !== 'undefined' ? getComputedStyle(document.documentElement) : null;
    const bgCode = cs?.getPropertyValue('--bg-code').trim() || 'Canvas';
    const bgPanel = cs?.getPropertyValue('--bg-panel').trim() || 'Canvas';
    const inkPrimary = cs?.getPropertyValue('--ink-primary').trim() || 'CanvasText';
    const borderStrong = cs?.getPropertyValue('--border-strong').trim() || 'GrayText';
    const html = [
      '<!doctype html><html lang="en"><head><meta charset="utf-8">',
      `<title>Omnia Session ${esc(maskText(activeSessionId(), masked))}</title>`,
      `<style>body{font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;padding:0 1rem;background:${bgCode};color:${inkPrimary};line-height:1.6}article{border:1px solid ${borderStrong};border-radius:8px;padding:1rem;margin:1rem 0;background:${bgPanel}}h1{font-size:1.3rem}.turn-body{white-space:pre-wrap;font-family:inherit;margin-top:0.5rem}</style></head><body>`,
      `<h1>Omnia Session Export (${esc(maskText(activeSessionId(), masked))})</h1>`,
      `<p>Exported: ${esc(payload.exportedAt)} · Privacy Mask: ${masked ? 'ON' : 'OFF'} · Model: ${esc(modelConfig.mainModel)}</p>`,
      ...payload.messages.map(
        (m, i) => `<article><strong>Turn ${i} — ${esc(m.role.toUpperCase())}</strong><div class="turn-body">${esc(m.content)}</div></article>`,
      ),
      '</body></html>',
    ].join('\n');
    downloadTextFile(`omnia-session-${activeSessionId()}.html`, html, 'text/html;charset=utf-8');
  } else {
    const md = [
      `# Omnia Session Export (${maskText(activeSessionId(), masked)})`,
      `- Exported: ${payload.exportedAt}`,
      `- Privacy Mask: ${masked ? 'ON' : 'OFF'}`,
      `- Main Model: ${modelConfig.mainModel} [${modelConfig.mainEffort}]`,
      '',
      ...payload.messages.map((m, i) => `## Turn ${i} — ${m.role.toUpperCase()}\n\n${m.content}\n`),
    ].join('\n');
    downloadTextFile(`omnia-session-${activeSessionId()}.md`, md, 'text/markdown;charset=utf-8');
  }
  flashNotice(`Exported session (${format.toUpperCase()}, mask=${masked ? 'ON' : 'OFF'})`);
}

export async function triggerV5Export(format: 'json' | 'csv' | 'markdown' | 'diagnostic'): Promise<void> {
  const masked = privacyMask();
  const res = await api.fetchExport(format, masked, '24h');
  const ext = format === 'csv' ? 'csv' : format === 'markdown' ? 'md' : 'json';
  const mime =
    format === 'csv'
      ? 'text/csv;charset=utf-8'
      : format === 'markdown'
        ? 'text/markdown;charset=utf-8'
        : 'application/json;charset=utf-8';
  const filename = `omnia-observatory-${format}-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-')}.${ext}`;

  if (res.ok && res.text.trim().length > 0) {
    const body = masked ? maskText(res.text, true) : res.text;
    downloadTextFile(filename, body, mime);
    flashNotice(`Downloaded ${format.toUpperCase()} export (Privacy Mask ${masked ? 'ON' : 'OFF'})`);
    return;
  }

  // Deterministic client-side fallback when offline or endpoint unavailable
  const snapshot = maskJson(
    {
      exportedAt: new Date().toISOString(),
      format,
      privacyMask: masked,
      health: { ...health },
      modelConfig: { ...modelConfig },
      alerts: [...smartAlerts],
      sessionId: activeSessionId(),
      messageCount: messages.length,
    },
    masked,
  );
  if (format === 'csv') {
    const csv = [
      'metric,value',
      `exported_at,${snapshot.exportedAt}`,
      `privacy_mask,${masked}`,
      `crates,${snapshot.health.crateCount ?? ''}`,
      `working_set_bytes,${snapshot.health.workingSetBytes ?? ''}`,
      `main_model,${snapshot.modelConfig.mainModel}`,
      `main_effort,${snapshot.modelConfig.mainEffort}`,
      `alerts_count,${snapshot.alerts.length}`,
    ].join('\n');
    downloadTextFile(filename, csv, mime);
  } else if (format === 'markdown') {
    const md = [
      '# Omnia Studio Executive Report',
      `- Generated: ${snapshot.exportedAt}`,
      `- Privacy Mask: ${masked ? 'ON' : 'OFF'}`,
      `- Branch: ${snapshot.health.branch ?? 'omnia-sota-harness'}`,
      `- Main Model: ${snapshot.modelConfig.mainModel} (${snapshot.modelConfig.mainEffort})`,
      `- Active Alerts: ${snapshot.alerts.length}`,
    ].join('\n');
    downloadTextFile(filename, md, mime);
  } else {
    downloadTextFile(filename, JSON.stringify(snapshot, null, 2), mime);
  }
  flashNotice(`Exported local ${format.toUpperCase()} snapshot (Privacy Mask ${masked ? 'ON' : 'OFF'})`);
}

/**
 * Execute Studio slash commands locally when typed in the Composer so zero commands are dead.
 * Returns `true` when handled locally (caller should NOT dispatch as raw chat text).
 */
export async function handleSlashCommand(rawPrompt: string): Promise<boolean> {
  const trimmed = rawPrompt.trim();
  if (!trimmed.startsWith('/')) return false;
  const [cmdRaw, ...rest] = trimmed.split(/\s+/);
  const cmd = cmdRaw.toLowerCase();
  const arg = rest.join(' ').trim();

  if (cmd === '/clear') {
    setComposerDraft('');
    setAttachments([]);
    flashNotice('Cleared draft and staged attachments');
    return true;
  }
  if (cmd === '/model') {
    setComposerDraft('');
    if (arg) {
      const lower = arg.toLowerCase();
      const hit = modelCatalog.find(
        (m) =>
          m.spec.toLowerCase() === lower ||
          m.name.toLowerCase() === lower ||
          m.spec.toLowerCase().endsWith(`/${lower}`) ||
          m.spec.toLowerCase().includes(lower),
      );
      const chosen = hit?.spec ?? arg;
      void updateDualModelConfig({ mainModel: chosen });
      flashNotice(`Main model -> ${chosen}`);
    } else {
      setModelPickerTriggerSeq((n) => n + 1);
    }
    return true;
  }
  if (cmd === '/wire') {
    setComposerDraft('');
    const w = arg.toLowerCase();
    if (!w) {
      flashNotice(`Wire dialect: ${wireDialect()} (auto | chat | responses | messages | gemini)`);
    } else if (w === 'auto' || w === 'chat' || w === 'responses' || w === 'messages' || w === 'gemini') {
      applyWireDialect(w);
      flashNotice(`Wire dialect -> ${w}`);
    } else {
      flashNotice('Usage: /wire <auto|chat|responses|messages|gemini>');
    }
    return true;
  }
  if (cmd === '/effort' || cmd === '/thinking') {
    setComposerDraft('');
    const e = arg.toLowerCase();
    if (!e) {
      flashNotice(`Reasoning effort: ${modelConfig.mainEffort} (low | medium | high | xhigh | max)`);
      return true;
    }
    const mapped: EffortLevel | null =
      e === 'auto'
        ? 'max'
        : e === 'none' || e === 'off'
          ? 'low'
          : e === 'low' || e === 'medium' || e === 'high' || e === 'xhigh' || e === 'max'
            ? (e as EffortLevel)
            : null;
    if (mapped) {
      void updateDualModelConfig({ mainEffort: mapped });
      flashNotice(`Reasoning effort -> ${mapped}`);
    } else {
      flashNotice('Usage: /effort <auto|none|low|medium|high|xhigh|max>');
    }
    return true;
  }
  if (cmd === '/mode') {
    setComposerDraft('');
    const m = arg.toLowerCase();
    if (!m) {
      flashNotice(`Agent run mode: ${agentRunMode().toUpperCase()} (solo | builder | chat)`);
      return true;
    }
    if (['yolo', 'turbo', 'full-access', 'full', 'unrestricted', 'auto', 'auto-approve', 'solo'].includes(m)) {
      setAgentRunMode('solo');
      flashNotice('Agent run mode -> SOLO (YOLO · Full Access)');
    } else if (['write', 'builder', 'accept-edits', 'edit'].includes(m)) {
      setAgentRunMode('builder');
      flashNotice('Agent run mode -> Builder (Accept Edits)');
    } else if (['plan', 'read-only', 'always-ask', 'chat', 'ask'].includes(m)) {
      setAgentRunMode('chat');
      flashNotice('Agent run mode -> Chat (Read-Only / Q&A)');
    } else {
      flashNotice('Usage: /mode <yolo|solo|builder|write|chat|plan|always-ask>');
    }
    return true;
  }
  if (cmd === '/cd') {
    setComposerDraft('');
    if (!arg) {
      flashNotice(`Workspace: ${maskText(workspaceRoot() || 'default', privacyMask())}`);
      return true;
    }
    const res = await api.safeJson<{ activeWorkspace?: string }>('/api/v5/super/switch', {
      method: 'POST',
      body: JSON.stringify({ workspace: arg, cwd: arg }),
    });
    if (res.ok) {
      const nextWs = String(res.data.activeWorkspace ?? arg);
      setWorkspaceRoot(nextWs);
      const treeRes = await api.getWorkspaceTree('');
      if (treeRes.ok && Array.isArray(treeRes.data.entries)) {
        setWorkspaceTree(treeRes.data.entries);
      }
      flashNotice(`Workspace -> ${maskText(nextWs, privacyMask())}`);
    } else {
      flashNotice(`Workspace switch failed (${res.error.code}): ${res.error.message}`);
    }
    return true;
  }
  if (cmd === '/key') {
    setComposerDraft('');
    if (!arg) {
      openWorkbench('settings');
      flashNotice('Usage: /key [provider] <secret> (or configure in Settings -> Models & Providers)');
      return true;
    }
    const parts = arg.split(/\s+/);
    const target = parts.length >= 2 ? `omnia:provider:${parts[0]}` : 'omnia:cli_api_key';
    const secret = parts.length >= 2 ? parts.slice(1).join(' ') : parts[0];
    const res = await api.saveCredential(target, 'api_key', 'Omnia Studio Key', secret);
    if (res.ok) {
      flashNotice(`Saved masked credential (${target}) to Win32 CredMan`);
    } else {
      flashNotice(`Save key failed (${res.error.code}): ${res.error.message}`);
    }
    return true;
  }
  if (cmd === '/base-url') {
    setComposerDraft('');
    if (!arg) {
      flashNotice(`Provider Base URL: ${providerBaseUrl() || 'default'}`);
      return true;
    }
    applyProviderBaseUrl(arg);
    const res = await api.saveCredential('omnia:provider_base_url', 'base_url', 'Provider Base URL', arg);
    flashNotice(
      res.ok
        ? `Provider Base URL -> ${maskText(arg, privacyMask())}`
        : `Provider Base URL set locally -> ${maskText(arg, privacyMask())}`,
    );
    return true;
  }
  if (cmd === '/creds') {
    setComposerDraft('');
    const res = await api.listCredentials(privacyMask());
    openWorkbench('settings');
    if (res.ok) {
      const count = Array.isArray(res.data.credentials) ? res.data.credentials.length : 0;
      flashNotice(`Win32 CredMan vault: ${count} masked credential(s)`);
    } else {
      flashNotice(`Credentials probe (${res.error.code}): ${res.error.message}`);
    }
    return true;
  }
  if (cmd === '/creds-del') {
    setComposerDraft('');
    if (!arg) {
      flashNotice('Usage: /creds-del <target>');
      return true;
    }
    const res = await api.deleteCredential(arg);
    if (res.ok) {
      flashNotice(`Deleted credential "${arg}" from Win32 CredMan`);
    } else {
      flashNotice(`Delete credential failed (${res.error.code}): ${res.error.message}`);
    }
    return true;
  }
  if (cmd === '/router') {
    setComposerDraft('');
    const tokens = arg.split(/\s+/).filter(Boolean);
    const sub = tokens[0]?.toLowerCase() ?? '';
    if (sub === 'trip' && tokens[1]) {
      const res = await api.tripRouterCandidate(tokens[1]);
      openObservabilityTab('router');
      flashNotice(res.ok ? `Tripped router circuit "${tokens[1]}"` : `Trip failed: ${res.error.message}`);
    } else if (sub === 'reset' && tokens[1]) {
      const res = await api.resetRouterCandidate(tokens[1]);
      openObservabilityTab('router');
      flashNotice(res.ok ? `Reset router circuit "${tokens[1]}"` : `Reset failed: ${res.error.message}`);
    } else {
      openObservabilityTab('router');
      const res = await api.getRouterState(privacyMask());
      if (res.ok) {
        const count = Array.isArray(res.data.candidates) ? res.data.candidates.length : 0;
        flashNotice(`Router Lab: ${count} candidate(s) loaded`);
      }
    }
    return true;
  }
  if (cmd === '/cache') {
    setComposerDraft('');
    openObservabilityTab('telemetry');
    const res = await api.getAgentCache(activeSessionId());
    if (res.ok) {
      const stats = (res.data.cacheStats ?? res.data) as Record<string, unknown>;
      const hitPct = Number(stats.cache_hit_pct ?? stats.cacheHitPct ?? stats.hitRate ?? 0);
      flashNotice(`Prefix-0 KV Cache hit: ${hitPct.toFixed(1)}%`);
    } else {
      flashNotice(`Opened Telemetry & Prefix-0 Cache (${res.error.code})`);
    }
    return true;
  }
  if (cmd === '/memory') {
    setComposerDraft('');
    openWorkbench('knowledge');
    if (arg) {
      const res = await api.recallMemory(arg, 8);
      if (res.ok) {
        const hits = Array.isArray(res.data.results ?? res.data.entries)
          ? ((res.data.results ?? res.data.entries) as unknown[]).length
          : 0;
        flashNotice(`Memory recall "${arg.slice(0, 32)}": ${hits} match(es)`);
      }
    } else {
      void studioV5.getMemoryHealth();
      flashNotice('Opened Knowledge & Memory Vault');
    }
    return true;
  }
  if (cmd === '/profile') {
    setComposerDraft('');
    if (arg.toLowerCase() === 'reset') {
      const res = await studioV5.resetSuperProfile();
      openWorkbench('lifecycle');
      flashNotice(res.ok ? 'Reset Standing User DNA profile' : `Profile reset note: ${res.error.message}`);
    } else {
      const res = await studioV5.superProfile();
      openWorkbench('lifecycle');
      flashNotice(res.ok ? 'Loaded Standing User DNA profile' : `Profile note: ${res.error.message}`);
    }
    return true;
  }
  if (cmd === '/inspect') {
    setComposerDraft('');
    openObservabilityTab('system');
    if (arg && arg.toLowerCase() !== 'formats') {
      const res = await studioV5.inspectArtifact({ path: arg });
      flashNotice(
        res.ok
          ? `Inspected ${arg}: ${String(res.data.format ?? res.data.detectedFormat ?? 'done')}`
          : `Inspect note (${res.error.code}): ${res.error.message}`,
      );
    } else {
      const res = await studioV5.inspectFormats();
      flashNotice(
        res.ok
          ? `Static Inspector ready (${res.data.count ?? res.data.formats?.length ?? 0} formats)`
          : 'Opened Static Artifact Inspector',
      );
    }
    return true;
  }
  if (cmd === '/calc') {
    setComposerDraft('');
    if (arg) {
      const res = await studioV5.evalCalc(arg);
      if (res.ok) {
        const val = String(res.data.formatted ?? res.data.result ?? res.data.value ?? '');
        flashNotice(`${arg} = ${val || 'evaluated'}`);
      } else {
        setCommandPaletteOpen(true);
        flashNotice(`OmniCalc note (${res.error.code}): ${res.error.message}`);
      }
    } else {
      setCommandPaletteOpen(true);
      flashNotice('OmniCalc ready in Command Palette (Ctrl+K)');
    }
    return true;
  }
  if (cmd === '/search') {
    setComposerDraft('');
    if (arg) {
      const res = await studioV5.omniSearch(arg, 'all', 8);
      openWorkbench('knowledge');
      if (res.ok) {
        flashNotice(`Omni-Search "${arg.slice(0, 32)}": ${res.data.totalHits ?? res.data.results?.length ?? 0} hit(s)`);
      } else {
        flashNotice(`Omni-Search note (${res.error.code}): ${res.error.message}`);
      }
    } else {
      setCommandPaletteOpen(true);
      flashNotice('4-Way RRF Omni-Search ready (Ctrl+K)');
    }
    return true;
  }
  if (cmd === '/os') {
    setComposerDraft('');
    openObservabilityTab('system');
    const res = await studioV5.getOsSnapshot();
    flashNotice(res.ok ? 'OS & Computer-Use readiness snapshot refreshed' : `OS probe (${res.error.code})`);
    return true;
  }
  if (cmd === '/design') {
    setComposerDraft('');
    openObservabilityTab('system');
    const targetPath = arg || 'ui-v5/src/styles/tokens.css';
    const res = await studioV5.auditDesignTokens({ path: targetPath });
    flashNotice(res.ok ? `WCAG Design Audit complete (${targetPath})` : `Design audit (${res.error.code})`);
    return true;
  }
  if (cmd === '/bridge') {
    setComposerDraft('');
    openObservabilityTab('system');
    const res = await studioV5.getTriTargetBridge();
    if (res.ok) {
      const score = res.data.report?.parityScore ?? res.data.report?.parity_score;
      flashNotice(
        typeof score === 'number'
          ? `Tri-Target Bridge parity: ${score.toFixed(0)}%`
          : 'Tri-Target Bridge parity matrix refreshed',
      );
    } else {
      flashNotice(`Tri-Target Bridge (${res.error.code})`);
    }
    return true;
  }
  if (cmd === '/notebook') {
    setComposerDraft('');
    openWorkbench('atelier');
    void api.getCloudNotebookLmStatus();
    flashNotice('Opened Atelier Notebook & Cloud NotebookLM Studio');
    return true;
  }
  if (cmd === '/verify') {
    setComposerDraft('');
    openObservabilityTab('system');
    const res = await studioV5.runDeterministicVerify({ path: arg || undefined });
    if (res.ok && res.data.report) {
      const r = res.data.report;
      flashNotice(`7-Gate Verify: ${r.passedChecks ?? r.passed_checks ?? 0}/${r.totalChecks ?? r.total_checks ?? 7} passed`);
    } else {
      flashNotice('Opened Continuity & 7-Gate Deterministic Verifiers');
    }
    return true;
  }
  if (cmd === '/context') {
    setComposerDraft('');
    openObservabilityTab('system');
    const res = await studioV5.getContextStatus();
    if (res.ok && res.data.status) {
      const s = res.data.status;
      flashNotice(
        `Context Kernel: head v${s.headVersion ?? s.head_version ?? 0} · ${s.lsmBlockCount ?? s.lsm_block_count ?? 0} LSM blocks`,
      );
    } else {
      flashNotice('Opened LSM Context Memory Kernel');
    }
    return true;
  }
  if (cmd === '/hydrate') {
    setComposerDraft('');
    openObservabilityTab('system');
    const res = await studioV5.hydrateContextSession();
    flashNotice(res.ok ? 'Cold-Start <= 2.5 KB Resume Brief hydrated' : `Hydrate (${res.error.code})`);
    return true;
  }
  if (cmd === '/help') {
    setComposerDraft('');
    setCommandPaletteOpen(true);
    flashNotice('Commands: /model /wire /effort /mode /cd /key /base-url /creds /router /cache /memory /theme /exit (Ctrl+K)');
    return true;
  }
  if (cmd === '/theme') {
    setComposerDraft('');
    const tName = arg.toLowerCase();
    if (!tName) {
      flashNotice(`Theme: ${themePref()} (obsidian | alabaster | titanium | blueprint | system)`);
    } else if (
      tName === 'obsidian' ||
      tName === 'alabaster' ||
      tName === 'titanium' ||
      tName === 'blueprint' ||
      tName === 'system'
    ) {
      applyTheme(tName);
      flashNotice(`Theme -> ${tName}`);
    } else {
      flashNotice('Usage: /theme <obsidian|alabaster|titanium|blueprint|system>');
    }
    return true;
  }
  if (cmd === '/exit' || cmd === '/quit') {
    setComposerDraft('');
    closeAuxPane();
    setCommandPaletteOpen(false);
    setActivePreviewDoc(null);
    setRewindPreview(null);
    flashNotice('Closed active drawers & cleared draft');
    return true;
  }
  if (cmd === '/benchmarks' || cmd === '/bench') {
    setComposerDraft('');
    openObservabilityTab('benchmarks');
    return true;
  }
  if (cmd === '/swarm') {
    openWorkbench('swarm');
    setComposerDraft('');
    return true;
  }
  if (cmd === '/obs' || cmd === '/status' || cmd === '/telemetry') {
    openObservabilityTab('telemetry');
    setComposerDraft('');
    return true;
  }
  if (cmd === '/net' || cmd === '/network') {
    openObservabilityTab('network');
    setComposerDraft('');
    return true;
  }
  if (cmd === '/speedtest') {
    triggerQuickSpeedtest();
    setComposerDraft('');
    return true;
  }
  if (cmd === '/privacy') {
    togglePrivacyMask();
    setComposerDraft('');
    return true;
  }
  if (cmd === '/compact') {
    setComposerDraft('');
    await compactActiveSession();
    return true;
  }
  if (cmd === '/fork') {
    setComposerDraft('');
    const res = await api.forkSession(activeSessionId());
    if (res.ok && res.data.session) {
      setSessions([res.data.session, ...sessions]);
      await selectAndLoadSession(res.data.session.id);
      flashNotice(`Forked session -> ${res.data.session.title}`);
    } else if (!res.ok) {
      flashNotice(`Fork failed (${res.error.code}): ${res.error.message}`);
    }
    return true;
  }
  if (cmd === '/rewind') {
    setComposerDraft('');
    const parsedTurn = arg ? Number.parseInt(arg, 10) : Math.max(messages.length - 2, 0);
    await openRewindPreview(Number.isFinite(parsedTurn) ? parsedTurn : 0);
    return true;
  }
  if (cmd === '/btw') {
    setComposerDraft('');
    openQuoteBtw({
      text: arg || messages[messages.length - 1]?.content.slice(0, 280) || 'Current conversation context',
      sourceLabel: 'Slash /btw',
      surface: 'chat',
    });
    return true;
  }
  if (cmd === '/steer' || cmd === '/queue') {
    setComposerDraft('');
    if (arg) {
      await enqueueAdditiveSteer(arg, cmd === '/queue' ? 'queue' : 'steer');
    }
    setSteerDrawerOpen(true);
    return true;
  }
  if (cmd === '/export') {
    setComposerDraft('');
    const fmt = (arg === 'csv' || arg === 'markdown' || arg === 'diagnostic' ? arg : 'json') as
      | 'json'
      | 'csv'
      | 'markdown'
      | 'diagnostic';
    await triggerV5Export(fmt);
    return true;
  }
  if (cmd === '/research') {
    setComposerDraft('');
    await runQuickDeepResearch(arg);
    return true;
  }
  if (cmd === '/sources') {
    setComposerDraft('');
    setResearchDrawerOpen(true);
    void refreshResearchSources();
    return true;
  }
  if (cmd === '/rag') {
    setComposerDraft('');
    openWorkbench('knowledge');
    return true;
  }
  if (
    cmd === '/think' ||
    cmd === '/goal' ||
    cmd === '/spec' ||
    cmd === '/blueprint' ||
    cmd === '/plan' ||
    cmd === '/todo' ||
    cmd === '/progress' ||
    cmd === '/dod' ||
    cmd === '/handoff' ||
    cmd === '/learn' ||
    cmd === '/lessons'
  ) {
    setComposerDraft('');
    openWorkbench('lifecycle');
    return true;
  }
  if (cmd === '/skills') {
    setComposerDraft('');
    openWorkbench('knowledge');
    return true;
  }
  if (cmd === '/arena') {
    setComposerDraft('');
    openWorkbench('arena');
    return true;
  }
  if (cmd === '/canvas') {
    setComposerDraft('');
    toggleCanvasDrawer();
    return true;
  }
  if (cmd === '/focus') {
    setComposerDraft('');
    const f = arg.toLowerCase();
    if (f === 'solo' || f === 'web' || f === 'academic' || f === 'code' || f === 'rag' || f === 'deep') {
      setFocusMode(f);
      flashNotice(`Focus mode set to ${f.toUpperCase()}`);
    } else {
      flashNotice('Usage: /focus solo|web|academic|code|rag|deep');
    }
    return true;
  }
  if (cmd === '/persona') {
    setComposerDraft('');
    if (!arg || arg === 'none' || arg === 'clear') {
      selectStudioPersona(null);
    } else {
      const hit = studioPersonas.find((p) => p.name.toLowerCase().includes(arg.toLowerCase()) || p.id === arg);
      if (hit) selectStudioPersona(hit.id);
      else flashNotice(`No Gem matched "${arg}"`);
    }
    return true;
  }
  return false;
}

export async function enqueueAdditiveSteer(prompt: string, mode: 'steer' | 'queue' = 'queue'): Promise<void> {
  const clean = prompt.trim();
  if (!clean) return;
  const entry: SteerQueueEntry = {
    id: `steer-${Date.now()}`,
    prompt: clean,
    mode: mode === 'steer' ? 'steer' : 'ADDITIVE_INTAKE',
    status: 'queued',
    createdAt: Date.now(),
    tokenBudget: null,
  };
  setSteerQueue(steerQueue.length, entry);
  const res = await api.steerChat(activeSessionId(), clean, mode);
  if (!res.ok) {
    await api.enqueueSteer(clean, 'ADDITIVE_INTAKE');
  }
  await refreshSteerQueue();
  flashNotice(`Enqueued ADDITIVE_INTAKE (${mode}, token_budget: NULL)`);
}

export async function sendComposerMessage(overridePrompt?: string): Promise<void> {
  const prompt = (overridePrompt ?? composerDraft()).trim();
  if (!prompt && attachments.length === 0) return;

  if (!overridePrompt && /^btw:\s*/i.test(prompt)) {
    const q = prompt.replace(/^btw:\s*/i, '').trim();
    setComposerDraft('');
    openQuoteBtw({
      text: q || messages[messages.length - 1]?.content.slice(0, 280) || 'Current context',
      sourceLabel: 'Quick btw:',
      surface: 'chat',
    });
    return;
  }

  if (!overridePrompt && (await handleSlashCommand(prompt))) {
    return;
  }

  // Perplexity Web / Academic Focus Mode routes straight to the Answer Engine
  if (!overridePrompt && !isStreaming() && (focusMode() === 'web' || focusMode() === 'academic')) {
    setComposerDraft('');
    await runPerplexityResearchAnswer(prompt, focusMode() as 'web' | 'academic');
    return;
  }

  // If currently streaming, enqueue strictly as ADDITIVE_INTAKE Steer without dropping active stream
  if (isStreaming()) {
    await enqueueAdditiveSteer(prompt, 'steer');
    if (!overridePrompt) setComposerDraft('');
    return;
  }

  const userMsg: ChatTurnMessage = {
    id: `u-${Date.now()}`,
    role: 'user',
    content: prompt,
    mode: agentRunMode(),
    model: modelConfig.mainModel,
    effort: modelConfig.mainEffort,
    timestamp: Date.now(),
    turnIdx: messages.length,
    attachments: [...attachments],
  };

  const assistantId = `a-${Date.now() + 1}`;
  const assistantMsg: ChatTurnMessage = {
    id: assistantId,
    role: 'assistant',
    content: '',
    thinking: '',
    model: modelConfig.mainModel,
    effort: modelConfig.mainEffort,
    mode: agentRunMode(),
    timestamp: Date.now() + 1,
    turnIdx: messages.length + 1,
    toolCalls: [],
    streaming: true,
  };

  setMessages([...messages, userMsg, assistantMsg]);
  if (!overridePrompt) {
    setComposerDraft('');
    setAttachments([]);
  }
  setIsStreaming(true);

  const controller = new AbortController();
  currentStreamController = controller;

  const updateAssistant = (fn: (m: ChatTurnMessage) => ChatTurnMessage) => {
    const idx = messages.findIndex((m) => m.id === assistantId);
    if (idx !== -1) {
      setMessages(idx, fn(messages[idx]));
    }
  };

  const persona = activePersona();
  const streamStartedAt = Date.now();
  try {
    await api.streamChatTurn(
      {
        session_id: activeSessionId(),
        prompt,
        model: modelConfig.mainModel,
        effort: modelConfig.mainEffort,
        subagent_model: modelConfig.subagentModel,
        subagent_effort: modelConfig.subagentEffort,
        mode: agentRunMode(),
        approval_mode: agentRunMode() === 'solo' ? 'yolo' : agentRunMode() === 'builder' ? 'write' : 'plan',
        focus_mode: focusMode(),
        system_prompt: persona?.systemPrompt,
        persona_id: persona?.id,
        research_mode: researchMode(),
        think_mode: thinkMode(),
        rag_scope: ragScope(),
        attachments: (userMsg.attachments ?? []).map((a) => ({
          id: a.id,
          name: a.name,
          sha256: a.sha256,
          placement: a.placement,
        })),
        token_budget: null,
      },
      (eventType, data) => {
        if (
          eventType === 'delta' ||
          eventType === 'text_delta' ||
          eventType === 'assistant_delta' ||
          eventType === 'delta_batch' ||
          eventType === 'TEXT_MESSAGE_CONTENT' ||
          eventType === 'message'
        ) {
          const textDelta = String(data.text_delta ?? data.textDelta ?? data.delta ?? data.content ?? '');
          const thinkDelta = String(data.thinking_delta ?? data.thinkingDelta ?? '');
          updateAssistant((prev) => ({
            ...prev,
            content: prev.content + textDelta,
            thinking: (prev.thinking ?? '') + thinkDelta,
          }));
        } else if (eventType === 'tool_start' || eventType === 'TOOL_CALL_START') {
          const callId = String(data.tool_call_id ?? data.toolCallId ?? data.id ?? `tc-${Date.now()}`);
          updateAssistant((prev) => ({
            ...prev,
            toolCalls: [
              ...(prev.toolCalls ?? []),
              {
                id: callId,
                name: String(data.tool_name ?? data.toolName ?? data.name ?? 'tool'),
                status: 'running',
                arguments: typeof data.arguments === 'string' ? data.arguments : JSON.stringify(data.arguments ?? {}),
              },
            ],
          }));
        } else if (eventType === 'tool_end' || eventType === 'TOOL_CALL_END') {
          const callId = String(data.tool_call_id ?? data.toolCallId ?? data.id ?? '');
          updateAssistant((prev) => ({
            ...prev,
            toolCalls: (prev.toolCalls ?? []).map((tc) =>
              tc.id === callId || (!callId && tc.status === 'running')
                ? {
                    ...tc,
                    status: data.is_error || data.isError ? 'error' : 'completed',
                    output: String(data.output ?? ''),
                    durationMs: Number(data.duration_ms ?? data.durationMs ?? 0),
                    diffPatch: data.diff_patch || data.diffPatch ? String(data.diff_patch ?? data.diffPatch) : tc.diffPatch,
                    diffPath: data.diff_path || data.diffPath ? String(data.diff_path ?? data.diffPath) : tc.diffPath,
                  }
                : tc,
            ),
          }));
        } else if (eventType === 'metrics') {
          updateAssistant((prev) => ({
            ...prev,
            tokensPerSec: Number(data.tokens_per_second ?? data.tokensPerSecond ?? prev.tokensPerSec ?? 0),
            costUsd: Number(data.total_cost_usd ?? data.totalCostUsd ?? prev.costUsd ?? 0),
            kvCacheHitRate: Number(data.kv_cache_hit_rate ?? data.kvCacheHitRate ?? prev.kvCacheHitRate ?? 0),
          }));
        } else if (eventType === 'error') {
          updateAssistant((prev) => ({
            ...prev,
            streaming: false,
            error: String(data.message ?? data.error ?? 'Stream error'),
          }));
        } else if (
          eventType === 'prompt_result' ||
          eventType === 'turn_finished' ||
          eventType === 'session_aborted' ||
          eventType === 'complete' ||
          eventType === 'done' ||
          eventType === 'RUN_FINISHED'
        ) {
          const finalContent = data.assistantText
            ? String(data.assistantText)
            : data.response
              ? String(data.response)
              : undefined;
          const errObj = data.error as { message?: string } | undefined;
          updateAssistant((prev) => ({
            ...prev,
            content: prev.content || finalContent || '',
            tokensPerSec: Number(data.tokensPerSecond ?? prev.tokensPerSec ?? 0),
            costUsd: Number(data.totalCostUsd ?? prev.costUsd ?? 0),
            error: errObj?.message ? String(errObj.message) : prev.error,
            streaming: false,
          }));
        }
      },
      controller.signal,
    );
  } catch (err) {
    if ((err as Error)?.name !== 'AbortError') {
      updateAssistant((prev) => ({
        ...prev,
        streaming: false,
        error: err instanceof Error ? err.message : 'Studio request failed',
      }));
    } else {
      updateAssistant((prev) => ({ ...prev, streaming: false }));
    }
  } finally {
    const elapsedMs = Date.now() - streamStartedAt;
    setIsStreaming(false);
    currentStreamController = null;
    updateAssistant((prev) => ({
      ...prev,
      durationMs: prev.durationMs ?? elapsedMs,
      estimatedTokens:
        prev.estimatedTokens ?? Math.max(1, Math.ceil((prev.content.length + (prev.thinking?.length ?? 0)) / 4)),
      streaming: false,
    }));
  }
}

let startupInitialized = false;
let wsInitialized = false;
export async function hydrateStudioStartup(force = false): Promise<void> {
  if (startupInitialized && !force) return;
  startupInitialized = true;

  // Startup hydration NEVER calls setTopMode — preserves user's selected mode/workbench.
  // Fetch health first so standalone mode (runtimeReachable=false) never fires spurious 503 probes to /api/models.
  const [healthRes, sessionsRes, cfgRes] = await Promise.all([
    api.getHealth(),
    api.listSessions(),
    api.getModelsConfig(),
  ]);

  const parsedRuntimeReachable = healthRes.ok
    ? Boolean(
        healthRes.data.runtimeReachable ??
          healthRes.data.runtimeOnline ??
          healthRes.data.rustRuntime === 'configured',
      )
    : false;
  const modelsRes = parsedRuntimeReachable
    ? await api.getModels()
    : ({ ok: false, status: 0, error: { code: 'runtime_offline', message: 'Runtime disabled' } } as const);

  if (healthRes.ok) {
    const d = healthRes.data;
    const studioOnline = Boolean(d.studioOnline ?? d.ok ?? true);
    const runtimeReachable = Boolean(d.runtimeReachable ?? d.runtimeOnline ?? d.rustRuntime === 'configured');
    const configuredProviders = Array.isArray(d.configuredProviders) ? d.configuredProviders.map(String) : [];
    const providerConfigured = Boolean(d.providerConfigured === true || configuredProviders.length > 0);
    setHealth({
      ok: Boolean(d.ok ?? true),
      studioOnline,
      runtimeReachable,
      providerConfigured,
      configuredProviders,
      service: typeof d.service === 'string' ? d.service : 'omnia-studio',
      crateCount: typeof d.crateCount === 'number' ? d.crateCount : null,
      rustFiles: typeof d.rustFiles === 'number' ? d.rustFiles : null,
      workingSetBytes: typeof d.workingSetBytes === 'number' ? d.workingSetBytes : null,
      compiler: typeof d.compiler === 'string' ? d.compiler : 'rustc',
      branch: typeof d.branch === 'string' ? d.branch : 'omnia-sota-harness',
      tokenBudget: null,
      runtimeOnline: runtimeReachable,
    });
  }

  if (sessionsRes.ok) {
    const raw = sessionsRes.data.sessions ?? sessionsRes.data.items ?? [];
    if (Array.isArray(raw) && raw.length > 0) {
      setSessions(raw);
      if (!activeSessionId() || activeSessionId() === 'session-default') {
        setActiveSessionId(raw[0].id);
      }
    }
  }

  if (modelsRes.ok && Array.isArray(modelsRes.data.models) && modelsRes.data.models.length > 0) {
    setModelCatalog(
      modelsRes.data.models.map((m) => ({
        ...m,
        efforts: m.efforts?.length ? m.efforts : ALL_FIVE_EFFORTS,
        defaultEffort: m.defaultEffort ?? 'max',
      })),
    );
  }

  if (cfgRes.ok) {
    if (cfgRes.data.config) {
      setModelConfig(cfgRes.data.config);
    } else if (Array.isArray(cfgRes.data.roles)) {
      const mainRole = cfgRes.data.roles.find((r) => (r.scope ?? r.role) === 'main');
      const subRole = cfgRes.data.roles.find((r) => (r.scope ?? r.role) === 'subagent');
      if (mainRole?.modelId) {
        setModelConfig('mainModel', mainRole.modelId);
        if (mainRole.effort) setModelConfig('mainEffort', mainRole.effort as EffortLevel);
      }
      if (subRole?.modelId) {
        setModelConfig('subagentModel', subRole.modelId);
        if (subRole.effort) setModelConfig('subagentEffort', subRole.effort as EffortLevel);
      }
    }
    if (Array.isArray(cfgRes.data.providers)) {
      const discovered: ModelConfigEntry[] = [];
      for (const p of cfgRes.data.providers) {
        const pid = String(p.providerId ?? 'provider');
        for (const m of p.models ?? []) {
          const id = String(m.id ?? '');
          if (!id) continue;
          discovered.push({
            spec: id.includes('/') ? id : `${pid}/${id}`,
            name: String(m.name ?? id),
            provider: pid,
            efforts: ALL_FIVE_EFFORTS,
            defaultEffort: 'max',
            contextWindow: Number(m.contextWindow ?? 200000),
          });
        }
      }
      if (discovered.length > 0 && (!modelsRes || !modelsRes.ok || !modelsRes.data.models?.length)) {
        setModelCatalog(discovered);
      }
    }
  }

  // Hydrate Steer Queue, Smart Alerts, and Studio Personas passively in background
  void refreshSteerQueue();
  void refreshSmartAlerts();
  void refreshStudioPersonas();

  // Subscribe to multiplexed /ws updates without changing topMode
  if (wsInitialized) return;
  wsInitialized = true;
  api.connectMultiplexedWs(
    (msg) => {
      if (msg.channel === 'browser' && msg.payload && typeof msg.payload === 'object') {
        const p = msg.payload as Record<string, unknown>;
        if (typeof p.screenshot_base64 === 'string') setBrowserState('screenshotBase64', p.screenshot_base64);
        if (typeof p.cursor_x === 'number') setBrowserState('cursorX', p.cursor_x);
        if (typeof p.cursor_y === 'number') setBrowserState('cursorY', p.cursor_y);
        if (typeof p.cursor_label === 'string') setBrowserState('cursorLabel', p.cursor_label);
        if (typeof p.url === 'string') setBrowserState('url', p.url);
      } else if (msg.channel === 'network' && msg.payload && typeof msg.payload === 'object') {
        setLiveSpeedtestWsEvent({
          event: msg.event,
          payload: msg.payload as Record<string, unknown>,
          seq: ++speedtestWsSeq,
        });
      } else if (msg.channel === 'alerts' && msg.payload && typeof msg.payload === 'object') {
        const p = msg.payload as Record<string, unknown>;
        if (Array.isArray(p.alerts)) {
          setSmartAlerts(p.alerts as SmartAlert[]);
        } else if (p.title || p.code) {
          const nextAlert: SmartAlert = {
            id: String(p.id ?? `ws-alert-${Date.now()}`),
            severity: (p.severity === 'critical' || p.severity === 'warning' ? p.severity : 'info'),
            category: String(p.category ?? 'system'),
            title: String(p.title ?? p.code),
            detail: String(p.detail ?? p.message ?? ''),
            recordedAtMs: Date.now(),
          };
          setSmartAlerts((prev) => [nextAlert, ...prev.slice(0, 19)]);
        }
      } else if (msg.channel === 'research' && msg.payload && typeof msg.payload === 'object') {
        const p = msg.payload as Record<string, unknown>;
        setResearchProgress({
          active: msg.event !== 'research_complete' && msg.event !== 'error',
          stage: String(p.stage ?? msg.event ?? 'research'),
          detail: String(p.detail ?? p.query ?? ''),
          searchedCount: Number(p.searched ?? p.searchedCount ?? researchProgress.searchedCount),
          extractedCount: Number(p.extracted ?? p.extractedCount ?? researchProgress.extractedCount),
        });
        if (msg.event === 'research_complete' || msg.event === 'source_ingested') {
          void refreshResearchSources();
        }
      } else if (msg.channel === 'think' || msg.channel === 'lifecycle') {
        setLifecycleRefreshSeq((n) => n + 1);
      }
    },
    () => {
      // Binary PTY output handled directly inside IdeWorkbench terminal listeners
    },
    setWsConnected,
  );
}
