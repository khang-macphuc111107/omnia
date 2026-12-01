import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import katex from 'katex';
import 'katex/contrib/mhchem';
import {
  AtSign,
  Bold,
  Brain,
  Check,
  ChevronDown,
  Code,
  Cpu,
  Database,
  Eye,
  FilePlus2,
  Globe,
  Heading,
  Italic,
  List,
  ListChecks,
  ListOrdered,
  Paperclip,
  Plus,
  Quote,
  Search,
  Send,
  Sigma,
  Sparkles,
  Square,
  Table,
  Terminal,
  Underline,
  Upload,
  X,
} from 'lucide-solid';
import { api } from '@/api/client';
import { fmtBytes, langPref } from '@/i18n';
import {
  abortActiveStream,
  activePersona,
  activePersonaId,
  activeSessionId,
  agentRunMode,
  attachments,
  composerCaret,
  composerDraft,
  enqueueAdditiveSteer,
  flashNotice,
  focusMode,
  handleSlashCommand,
  health,
  isStreaming,
  modelCatalog,
  modelConfig,
  modelPickerTriggerSeq,
  openWorkbench,
  pendingPasteChoice,
  privacyMask,
  ragScope,
  researchMode,
  selectStudioPersona,
  sendComposerMessage,
  setAgentRunMode,
  setAttachments,
  setComposerCaret,
  setComposerDraft,
  setFocusMode,
  setPendingPasteChoice,
  setRagScope,
  setResearchMode,
  setSteerDrawerOpen,
  setThinkMode,
  studioPersonas,
  thinkMode,
  updateDualModelConfig,
  workspaceTree,
} from '@/state/studio';
import type {
  AgentRunMode,
  AttachmentItem,
  ComposerTemplate,
  EffortLevel,
  FocusMode,
  ModelConfigEntry,
  RagScope,
  ResearchMode,
  ThinkMode,
} from '@/types';
import { detectEncryptedArchive, sha256Hex } from '@/utils/crypto';
import {
  LATEX_15_TEMPLATES,
  renderRichMarkdown,
  renderSemanticMathFallback,
} from '@/utils/markdown';
import { maskText } from '@/utils/privacy';

interface SlashCommandEntry {
  cmd: string;
  desc: string;
  immediate: boolean;
}

const SLASH_COMMANDS: SlashCommandEntry[] = [
  { cmd: '/super-plan', desc: 'Interactive planning + Spec-Oracle hydration', immediate: false },
  { cmd: '/super-run', desc: 'Autonomous Goal + Swarm 32-Cap + YOLO run', immediate: false },
  { cmd: '/model', desc: 'Select model or set active model spec', immediate: true },
  { cmd: '/effort', desc: 'Set reasoning effort: low | medium | high | xhigh | max', immediate: false },
  { cmd: '/mode', desc: 'Switch execution mode: solo | builder | chat', immediate: false },
  { cmd: '/focus', desc: 'Switch focus: solo | web | academic | code | rag | deep', immediate: false },
  { cmd: '/think', desc: 'Open Deep Think falsification & red-team lab', immediate: true },
  { cmd: '/research', desc: 'Run Deep Research & open Sources Ledger', immediate: false },
  { cmd: '/arena', desc: 'Open AI Studio Multi-Model Parallel Arena', immediate: true },
  { cmd: '/atelier', desc: 'Open Atelier Notebook & Research Studio', immediate: true },
  { cmd: '/swarm', desc: 'Open Peer-Mesh Swarm & Graphify explorer', immediate: true },
  { cmd: '/net', desc: 'Open network health & diagnostics', immediate: true },
  { cmd: '/speedtest', desc: 'Run on-demand speedtest & bufferbloat probe', immediate: true },
  { cmd: '/inspect', desc: 'Inspect binary, AST, or static artifact payload', immediate: false },
  { cmd: '/calc', desc: 'Deterministic scientific, VRAM & KV-cache math', immediate: false },
  { cmd: '/verify', desc: 'Run 7-gate deterministic verifiers', immediate: true },
  { cmd: '/learn', desc: 'Capture Auto-Learn lesson or open Lifecycle', immediate: true },
  { cmd: '/compact', desc: 'Compact active session context', immediate: true },
  { cmd: '/rewind', desc: 'Preview checkpoint diff before rewinding', immediate: true },
  { cmd: '/export', desc: 'Export session transcript (json | markdown | diagnostic)', immediate: true },
  { cmd: '/clear', desc: 'Clear current draft and staged attachments', immediate: true },
  { cmd: '/btw', desc: 'Open Quote & BTW side-thread drawer', immediate: true },
  { cmd: '/steer', desc: 'Queue additive steer without dropping tasks', immediate: false },
  { cmd: '/canvas', desc: 'Toggle Artifact Canvas drawer', immediate: true },
  { cmd: '/rag', desc: 'Open Local + Global Knowledge Vault', immediate: true },
  { cmd: '/memory', desc: 'Inspect Ebbinghaus & LSM memory blocks', immediate: true },
  { cmd: '/bridge', desc: 'Inspect Tri-Target bridge & MCP parity', immediate: true },
  { cmd: '/design', desc: 'Run WCAG 2.2 token design audit', immediate: true },
  { cmd: '/os', desc: 'Probe OS, GPU & desktop readiness', immediate: true },
  { cmd: '/router', desc: 'Inspect DynamicProviderRouter & circuit breakers', immediate: true },
  { cmd: '/theme', desc: 'Switch theme: obsidian | titanium | alabaster | blueprint', immediate: false },
  { cmd: '/help', desc: 'Open command palette & shortcuts', immediate: true },
];

const AT_MENTIONS: Array<{ token: string; desc: string }> = [
  { token: '@file', desc: 'Reference or attach a workspace file' },
  { token: '@symbol', desc: 'Reference a function, struct, or AST symbol' },
  { token: '@doc', desc: 'Reference a design doc, spec, or RFC' },
  { token: '@web', desc: 'Ground with live web search citations' },
  { token: '@skill', desc: 'Invoke a registered Omnia/Antigravity skill' },
  { token: '@thread', desc: 'Reference another session thread' },
];

const EFFORT_STOPS: Array<{ id: EffortLevel; label: string }> = [
  { id: 'low', label: 'Low' },
  { id: 'medium', label: 'Med' },
  { id: 'high', label: 'High' },
  { id: 'xhigh', label: 'XHigh' },
  { id: 'max', label: 'Max' },
];

const RUN_MODES: Array<{ id: AgentRunMode; label: string }> = [
  { id: 'solo', label: 'SOLO' },
  { id: 'builder', label: 'Builder' },
  { id: 'chat', label: 'Chat' },
];

const FOCUS_OPTIONS: Array<{ id: FocusMode; labelEn: string; labelVi: string }> = [
  { id: 'solo', labelEn: 'SOLO', labelVi: 'SOLO' },
  { id: 'web', labelEn: 'Web', labelVi: 'Web' },
  { id: 'academic', labelEn: 'Academic', labelVi: 'Học thuật' },
  { id: 'code', labelEn: 'Code', labelVi: 'Mã nguồn' },
  { id: 'rag', labelEn: 'RAG', labelVi: 'RAG' },
  { id: 'deep', labelEn: 'Deep', labelVi: 'Sâu' },
];

const VI_TEMPLATE_TITLES: Record<string, string> = {
  'math-euler': 'Đồng nhất thức Euler',
  'math-gaussian': 'Tích phân Gauss',
  'math-series': 'Chuỗi Basel',
  'math-matrix': 'Ma trận vuông 2×2',
  'math-bayes': 'Định lý Bayes',
  'phys-schrodinger': 'Phương trình Schrödinger',
  'phys-maxwell': 'Cảm ứng Maxwell–Faraday',
  'phys-ampere': 'Định luật Ampère–Maxwell',
  'phys-lorentz': 'Hệ số Lorentz',
  'phys-planck': 'Năng lượng photon Planck',
  'chem-haber': 'Cân bằng Haber–Bosch',
  'chem-nernst': 'Phương trình Nernst',
  'chem-gibbs': 'Năng lượng tự do Gibbs',
  'chem-acid': 'Phân li axit (Ka)',
  'chem-arrhenius': 'Phương trình Arrhenius',
};

const CATEGORY_VI: Record<string, string> = {
  All: 'Tất cả',
  Math: 'Toán',
  Physics: 'Vật lý',
  Chemistry: 'Hoá học',
};

function foldVietnamese(text: string): string {
  return text
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .toLowerCase();
}

function renderFormulaPreview(latex: string): string {
  try {
    if (typeof katex?.renderToString === 'function') {
      const rendered = katex.renderToString(latex, {
        displayMode: false,
        throwOnError: true,
        strict: false,
        trust: false,
      });
      if (rendered && !rendered.includes('katex-error')) {
        return rendered;
      }
    }
  } catch {
    // fallback below
  }
  return renderSemanticMathFallback(latex, false);
}

interface EditorState {
  value: string;
  start: number;
  end: number;
}

function clampEditorState(state: EditorState): EditorState {
  const len = state.value.length;
  const start = Math.max(0, Math.min(state.start, len));
  const end = Math.max(start, Math.min(state.end, len));
  return { value: state.value, start, end };
}

function wrapInlineSelection(state: EditorState, open: string, close = open): EditorState {
  const { value, start, end } = clampEditorState(state);
  const selected = value.slice(start, end);
  if (
    value.slice(Math.max(0, start - open.length), start) === open &&
    value.slice(end, end + close.length) === close
  ) {
    const next = value.slice(0, start - open.length) + selected + value.slice(end + close.length);
    return { value: next, start: start - open.length, end: end - open.length };
  }
  if (selected.length >= open.length + close.length && selected.startsWith(open) && selected.endsWith(close)) {
    const inner = selected.slice(open.length, selected.length - close.length);
    return { value: value.slice(0, start) + inner + value.slice(end), start, end: start + inner.length };
  }
  const next = value.slice(0, start) + open + selected + close + value.slice(end);
  return { value: next, start: start + open.length, end: start + open.length + selected.length };
}

const LINE_PREFIXES = {
  heading: /^#{1,6}[ \t]+/,
  bullet: /^[ \t]*[-*+][ \t]+(?!\[[ xX]\][ \t])/,
  numbered: /^[ \t]*\d{1,9}[.)][ \t]+/,
  task: /^[ \t]*[-*+][ \t]+\[[ xX]\][ \t]+/,
  quote: /^[ \t]*>[ \t]?/,
};

function toggleLinePrefixSelection(
  state: EditorState,
  kind: 'heading' | 'bullet' | 'numbered' | 'task' | 'quote',
): EditorState {
  const { value, start, end } = clampEditorState(state);
  const from = value.lastIndexOf('\n', start - 1) + 1;
  const probe = end > start && value[end - 1] === '\n' ? end - 1 : end;
  let to = value.indexOf('\n', probe);
  if (to < 0) to = value.length;

  const lines = value.slice(from, to).split('\n');
  const single = lines.length === 1;
  const touched = lines.filter((line) => single || line.trim() !== '');
  const pattern = LINE_PREFIXES[kind];

  let result: string[];
  if (kind === 'heading') {
    result = lines.map((line) => {
      if (!single && line.trim() === '') return line;
      const match = /^(#{1,6})[ \t]+/.exec(line);
      if (!match) return `## ${line}`;
      const level = match[1].length;
      if (level >= 3) return line.slice(match[0].length);
      return `${'#'.repeat(level + 1)} ${line.slice(match[0].length)}`;
    });
  } else {
    const allHave = touched.length > 0 && touched.every((line) => pattern.test(line));
    let number = 0;
    result = lines.map((line) => {
      if (!single && line.trim() === '') return line;
      if (allHave) return line.replace(pattern, '');
      const bare =
        kind === 'bullet' || kind === 'numbered' || kind === 'task'
          ? line.replace(LINE_PREFIXES.task, '').replace(LINE_PREFIXES.bullet, '').replace(LINE_PREFIXES.numbered, '')
          : line.replace(pattern, '');
      number += 1;
      if (kind === 'bullet') return `- ${bare}`;
      if (kind === 'numbered') return `${number}. ${bare}`;
      if (kind === 'task') return `- [ ] ${bare}`;
      return `> ${bare}`;
    });
  }

  const replaced = result.join('\n');
  const next = value.slice(0, from) + replaced + value.slice(to);
  if (start === end) {
    const caret = from + replaced.length;
    return { value: next, start: caret, end: caret };
  }
  return { value: next, start: from, end: from + replaced.length };
}

function insertBlockSelection(state: EditorState, block: string): EditorState {
  const { value, start, end } = clampEditorState(state);
  const before = value.slice(0, start);
  const after = value.slice(end);
  const lead = before === '' || before.endsWith('\n') ? '' : '\n';
  const trail = after === '' || after.startsWith('\n') ? '' : '\n';
  const inserted = `${lead}${block}${trail}`;
  const caret = start + lead.length + block.length;
  return { value: before + inserted + after, start: caret, end: caret };
}

function describeModel(m: ModelConfigEntry): string {
  const ctx = m.contextWindow
    ? m.contextWindow >= 1_000_000
      ? `${(m.contextWindow / 1_000_000).toFixed(0)}M context window`
      : `${Math.round(m.contextWindow / 1000)}K context`
    : 'Standard context';
  const lower = m.name.toLowerCase();
  if (lower.includes('opus') || lower.includes('carbon')) return `${ctx} · Most capable for ambitious work`;
  if (lower.includes('sonnet')) return `${ctx} · Balanced speed & precision`;
  if (lower.includes('flash') || lower.includes('luna')) return `${ctx} · Fast everyday iteration`;
  if (lower.includes('sol')) return `${ctx} · Deep reasoning & code synthesis`;
  return `${ctx} · ${m.provider}`;
}

type FormatKind =
  | 'heading'
  | 'bold'
  | 'italic'
  | 'underline'
  | 'code'
  | 'bullet'
  | 'numbered'
  | 'task'
  | 'table'
  | 'quote';

export function Composer(props: { centered?: boolean; compact?: boolean } = {}) {
  let rootRef: HTMLDivElement | undefined;
  let textareaRef: HTMLTextAreaElement | undefined;
  let fileInputRef: HTMLInputElement | undefined;
  let tplSearchRef: HTMLInputElement | undefined;

  const [isComposing, setIsComposing] = createSignal(false);
  const [previewOn, setPreviewOn] = createSignal(false);
  const [formulaPopoverOpen, setFormulaPopoverOpen] = createSignal(false);
  const [latexCat, setLatexCat] = createSignal<'All' | 'Math' | 'Physics' | 'Chemistry'>('All');
  const [latexQuery, setLatexQuery] = createSignal('');
  const [plusOpen, setPlusOpen] = createSignal(false);
  const [modelPopoverOpen, setModelPopoverOpen] = createSignal(false);
  const [modelScope, setModelScope] = createSignal<'main' | 'subagent'>('main');
  const [attachPlacement, setAttachPlacement] = createSignal<'tray' | 'inline'>('tray');
  const [dragActive, setDragActive] = createSignal(false);
  const [slashIndex, setSlashIndex] = createSignal(0);
  const [mentionIndex, setMentionIndex] = createSignal(0);

  const isVi = () => langPref() === 'vi';

  const closeAllPopovers = () => {
    setFormulaPopoverOpen(false);
    setPlusOpen(false);
    setModelPopoverOpen(false);
  };

  const autoResizeTextarea = () => {
    if (!textareaRef) return;
    textareaRef.style.height = 'auto';
    const maxH = typeof window !== 'undefined' ? Math.round(window.innerHeight * 0.34) : 260;
    const next = Math.max(68, Math.min(Math.max(140, maxH), textareaRef.scrollHeight + 2));
    textareaRef.style.height = `${next}px`;
  };

  createEffect(() => {
    composerDraft();
    queueMicrotask(autoResizeTextarea);
  });

  createEffect(() => {
    if (modelPickerTriggerSeq() > 0) {
      setFormulaPopoverOpen(false);
      setPlusOpen(false);
      setModelPopoverOpen(true);
    }
  });

  onMount(() => {
    const onDocClick = (e: MouseEvent) => {
      if (rootRef && !rootRef.contains(e.target as Node)) {
        closeAllPopovers();
      }
    };
    const onDocKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && (formulaPopoverOpen() || plusOpen() || modelPopoverOpen())) {
        closeAllPopovers();
      }
    };
    const onOpenFormulas = () => {
      setPlusOpen(false);
      setModelPopoverOpen(false);
      setFormulaPopoverOpen(true);
      requestAnimationFrame(() => tplSearchRef?.focus());
    };
    const onTriggerAttach = () => {
      fileInputRef?.click();
    };
    document.addEventListener('mousedown', onDocClick);
    document.addEventListener('keydown', onDocKey);
    window.addEventListener('omnia:open-formula-popover', onOpenFormulas);
    window.addEventListener('omnia:trigger-attach', onTriggerAttach);
    onCleanup(() => {
      document.removeEventListener('mousedown', onDocClick);
      document.removeEventListener('keydown', onDocKey);
      window.removeEventListener('omnia:open-formula-popover', onOpenFormulas);
      window.removeEventListener('omnia:trigger-attach', onTriggerAttach);
    });
  });

  // Slash command filtering
  const activeSlashQuery = createMemo(() => {
    const draft = composerDraft();
    if (!draft.startsWith('/')) return null;
    if (/\s/.test(draft)) return null;
    return draft.toLowerCase();
  });

  const filteredSlashCommands = createMemo(() => {
    const q = activeSlashQuery();
    if (q === null) return [];
    if (q === '/') return SLASH_COMMANDS;
    return SLASH_COMMANDS.filter(
      (c) => c.cmd.startsWith(q) || c.desc.toLowerCase().includes(q.slice(1)),
    );
  });

  // @Mention filtering
  const activeAtToken = createMemo(() => {
    const draft = composerDraft();
    const caret = Math.min(composerCaret(), draft.length);
    const before = draft.slice(0, caret);
    const match = /(^|\s)(@[a-zA-Z0-9_./-]*)$/.exec(before);
    if (!match) return null;
    const token = match[2];
    const start = caret - token.length;
    return { token, lower: token.toLowerCase(), start, end: caret };
  });

  const filteredMentions = createMemo(() => {
    const tok = activeAtToken();
    if (!tok) return [];
    const base = AT_MENTIONS.filter(
      (m) => m.token.startsWith(tok.lower) || m.desc.toLowerCase().includes(tok.lower.slice(1)),
    ).map((m) => ({
      insert: `${m.token} `,
      label: m.token,
      desc: m.desc,
    }));
    const fileQuery = tok.lower.replace(/^@file:?/, '').replace(/^@/, '');
    const files = workspaceTree
      .filter((entry) => entry.kind === 'file' && (!fileQuery || entry.relativePath.toLowerCase().includes(fileQuery)))
      .slice(0, 5)
      .map((entry) => ({
        insert: `@file:${entry.relativePath} `,
        label: entry.relativePath,
        desc: fmtBytes(entry.bytes),
      }));
    return [...base, ...files];
  });

  const activeModelEntry = createMemo(() => {
    const spec = modelScope() === 'main' ? modelConfig.mainModel : modelConfig.subagentModel;
    return modelCatalog.find((m) => m.spec === spec) ?? modelCatalog[0];
  });

  const activeEffort = () => (modelScope() === 'main' ? modelConfig.mainEffort : modelConfig.subagentEffort);

  const readinessState = createMemo(() => {
    if (!health.ok && !health.studioOnline) {
      return {
        label: isVi() ? 'Studio Ngoại tuyến' : 'Studio Offline',
        color: 'var(--warn)',
      };
    }
    if (health.runtimeReachable) {
      return {
        label: isVi() ? 'Runtime Sẵn sàng' : 'Runtime Ready',
        color: 'var(--ok)',
      };
    }
    if (health.providerConfigured) {
      return {
        label: isVi() ? 'Studio Sẵn sàng · Key OK' : 'Studio Ready · Key OK',
        color: 'var(--ok)',
      };
    }
    return {
      label: isVi() ? 'Studio Sẵn sàng' : 'Studio Ready',
      color: 'var(--accent)',
    };
  });

  const templateCategoryCounts = createMemo(() => {
    const counts: Record<'All' | 'Math' | 'Physics' | 'Chemistry', number> = {
      All: LATEX_15_TEMPLATES.length,
      Math: 0,
      Physics: 0,
      Chemistry: 0,
    };
    for (const tpl of LATEX_15_TEMPLATES) {
      counts[tpl.category] += 1;
    }
    return counts;
  });

  const filteredLatexTemplates = createMemo(() => {
    const cat = latexCat();
    const words = foldVietnamese(latexQuery()).split(/\s+/).filter(Boolean);
    return LATEX_15_TEMPLATES.filter((tpl) => {
      if (cat !== 'All' && tpl.category !== cat) return false;
      if (words.length === 0) return true;
      const haystack = foldVietnamese(
        [
          tpl.title,
          VI_TEMPLATE_TITLES[tpl.id] ?? '',
          tpl.category,
          CATEGORY_VI[tpl.category] ?? '',
          tpl.latex,
          tpl.preview,
          tpl.id,
        ].join(' '),
      );
      return words.every((w) => haystack.includes(w));
    });
  });

  const applyEditorState = (next: EditorState) => {
    setComposerDraft(next.value);
    setComposerCaret(next.end);
    requestAnimationFrame(() => {
      if (textareaRef) {
        textareaRef.focus();
        textareaRef.setSelectionRange(next.start, next.end);
      }
    });
  };

  const applyFormat = (kind: FormatKind) => {
    const value = composerDraft();
    const start = textareaRef ? (textareaRef.selectionStart ?? composerCaret()) : composerCaret();
    const end = textareaRef ? (textareaRef.selectionEnd ?? start) : start;
    const state: EditorState = { value, start, end };

    let next: EditorState;
    if (kind === 'bold') next = wrapInlineSelection(state, '**');
    else if (kind === 'italic') next = wrapInlineSelection(state, '*');
    else if (kind === 'underline') next = wrapInlineSelection(state, '__');
    else if (kind === 'code') next = wrapInlineSelection(state, '`');
    else if (kind === 'table') {
      const col = (n: number) => (isVi() ? `Cột ${n}` : `Column ${n}`);
      const snippet = [
        `| ${col(1)} | ${col(2)} | ${col(3)} |`,
        '| --- | --- | --- |',
        '|   |   |   |',
      ].join('\n');
      next = insertBlockSelection(state, snippet);
    } else {
      next = toggleLinePrefixSelection(state, kind);
    }
    applyEditorState(next);
  };

  const insertAtCaret = (snippet: string) => {
    const draft = composerDraft();
    const start = textareaRef ? (textareaRef.selectionStart ?? composerCaret()) : composerCaret();
    const end = textareaRef ? (textareaRef.selectionEnd ?? start) : start;
    const next = draft.slice(0, start) + snippet + draft.slice(end);
    const nextPos = start + snippet.length;
    applyEditorState({ value: next, start: nextPos, end: nextPos });
  };

  const insertTemplate = (tpl: ComposerTemplate) => {
    insertAtCaret(`$${tpl.latex}$`);
    setFormulaPopoverOpen(false);
    const label = isVi() ? (VI_TEMPLATE_TITLES[tpl.id] ?? tpl.title) : tpl.title;
    flashNotice(isVi() ? `Đã chèn mẫu: ${label}` : `Inserted template: ${label}`);
  };

  const applyMention = (insertText: string) => {
    const tok = activeAtToken();
    if (!tok) return;
    const draft = composerDraft();
    const next = draft.slice(0, tok.start) + insertText + draft.slice(tok.end);
    const nextPos = tok.start + insertText.length;
    setMentionIndex(0);
    applyEditorState({ value: next, start: nextPos, end: nextPos });
  };

  const attachBytes = async (
    name: string,
    mimeType: string,
    bytes: Uint8Array,
    placement: 'inline' | 'tray',
  ) => {
    const sha256 = await sha256Hex(bytes);
    const encryptedUnresolved = detectEncryptedArchive(name, bytes);
    const existing = attachments.find((a) => a.sha256 === sha256);
    if (existing) {
      if (placement === 'inline') {
        insertAtCaret(` @[${existing.name}](sha256:${existing.sha256.slice(0, 12)}) `);
      }
      return;
    }

    const id = `att-${sha256.slice(0, 12)}`;
    const item: AttachmentItem = {
      id,
      name,
      mimeType: mimeType || 'application/octet-stream',
      sizeBytes: bytes.byteLength,
      sha256,
      placement,
      encryptedUnresolved,
      status: encryptedUnresolved ? 'ENCRYPTED_UNRESOLVED' : 'ready',
    };
    setAttachments([...attachments, item]);

    if (placement === 'inline') {
      insertAtCaret(` @[${name}](sha256:${sha256.slice(0, 12)}) `);
    }

    let b64: string | undefined;
    if (!encryptedUnresolved && bytes.byteLength <= 1024 * 1024) {
      let binary = '';
      for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]);
      b64 = btoa(binary);
    }
    void api.uploadAttachment({
      sessionId: activeSessionId(),
      name,
      mimeType: item.mimeType,
      sizeBytes: item.sizeBytes,
      sha256,
      placement,
      bytesBase64: b64,
      encryptedUnresolved,
    });
  };

  const handleFiles = async (files: FileList | null, forcedPlacement?: 'inline' | 'tray') => {
    if (!files) return;
    const mode = forcedPlacement ?? attachPlacement();
    for (const file of Array.from(files)) {
      const buf = new Uint8Array(await file.arrayBuffer());
      await attachBytes(file.name, file.type, buf, mode);
    }
  };

  const removeAttachmentItem = (att: AttachmentItem) => {
    setAttachments(attachments.filter((a) => a.id !== att.id));
    const token = `@[${att.name}](sha256:${att.sha256.slice(0, 12)})`;
    const draft = composerDraft();
    if (draft.includes(token)) {
      const cleaned = draft.replaceAll(token, '').replace(/[ \t]{2,}/g, ' ').trim();
      setComposerDraft(cleaned);
    }
  };

  const handlePaste = async (e: ClipboardEvent) => {
    const items = e.clipboardData?.items;
    if (items) {
      for (const item of Array.from(items)) {
        if (item.kind === 'file') {
          const f = item.getAsFile();
          if (f) {
            e.preventDefault();
            const buf = new Uint8Array(await f.arrayBuffer());
            await attachBytes(f.name || `paste-${Date.now()}.bin`, f.type, buf, attachPlacement());
            return;
          }
        }
      }
    }
    const text = e.clipboardData?.getData('text/plain') || '';
    if (text.length > 4096) {
      e.preventDefault();
      const bytes = new TextEncoder().encode(text);
      const digest = await sha256Hex(bytes);
      setPendingPasteChoice({
        text,
        sha256: digest,
        sizeBytes: bytes.byteLength,
        name: `pasted-snippet-${digest.slice(0, 8)}.txt`,
      });
    }
  };

  const resolvePendingPaste = async (mode: 'inline' | 'tray' | 'cancel') => {
    const pending = pendingPasteChoice();
    setPendingPasteChoice(null);
    if (!pending || mode === 'cancel') return;
    if (mode === 'inline') {
      insertAtCaret(pending.text);
      return;
    }
    const bytes = new TextEncoder().encode(pending.text);
    await attachBytes(pending.name, 'text/plain', bytes, 'tray');
  };

  const executeLocalOrStudioSlash = async (rawText: string): Promise<boolean> => {
    const trimmed = rawText.trim();
    if (!trimmed.startsWith('/')) return false;
    const [cmdRaw, ...rest] = trimmed.split(/\s+/);
    const cmd = cmdRaw.toLowerCase();
    const arg = rest.join(' ').trim();

    if (cmd === '/atelier') {
      setComposerDraft('');
      openWorkbench('atelier');
      return true;
    }
    if (cmd === '/settings') {
      setComposerDraft('');
      openWorkbench('settings');
      return true;
    }
    if (cmd === '/super-plan') {
      setComposerDraft('');
      await api.safeJson('/api/v5/super/plan', {
        method: 'POST',
        body: JSON.stringify({
          goal: arg || 'Interactive /super-plan session',
          sessionId: activeSessionId(),
          autoProceed: 'off',
          tokenBudget: null,
        }),
      });
      if (arg) {
        await sendComposerMessage(`[/super-plan · autoProceed:off]\n${arg}`);
      } else {
        openWorkbench('lifecycle');
      }
      return true;
    }
    if (cmd === '/super-run' || cmd === '/boost') {
      setComposerDraft('');
      setAgentRunMode('solo');
      if (cmd === '/boost') {
        setFocusMode('deep');
        setResearchMode('deep');
        setThinkMode('deep');
      }
      await api.safeJson('/api/v5/super/run', {
        method: 'POST',
        body: JSON.stringify({
          goal: arg || `Autonomous ${cmd} execution`,
          sessionId: activeSessionId(),
          autoProceed: 'full',
          approvalMode: 'yolo',
          tokenBudget: null,
          boost: cmd === '/boost',
        }),
      });
      if (arg) {
        await sendComposerMessage(`[${cmd} · autoProceed:full · yolo · tokenBudget:null]\n${arg}`);
      } else {
        flashNotice(`${cmd} armed (YOLO · tokenBudget: NULL)`);
      }
      return true;
    }
    return handleSlashCommand(trimmed);
  };

  const applySlashSelection = async (entry: SlashCommandEntry) => {
    setSlashIndex(0);
    if (entry.immediate) {
      setComposerDraft('');
      await executeLocalOrStudioSlash(entry.cmd);
    } else {
      setComposerDraft(`${entry.cmd} `);
      requestAnimationFrame(() => textareaRef?.focus());
    }
  };

  const submitPrompt = async () => {
    const raw = composerDraft().trim();
    if (!raw && attachments.length === 0) return;
    closeAllPopovers();
    if (raw.startsWith('/')) {
      const handled = await executeLocalOrStudioSlash(raw);
      if (handled) return;
    }
    await sendComposerMessage();
  };

  const handleSteerWhileStreaming = async () => {
    const raw = composerDraft().trim();
    if (!raw) {
      setSteerDrawerOpen(true);
      return;
    }
    setComposerDraft('');
    await enqueueAdditiveSteer(raw, 'steer');
    setSteerDrawerOpen(true);
  };

  const handleTextareaKeyDown = (e: KeyboardEvent) => {
    // Vietnamese IME guard (VNI / Telex / Windows MSCTFIME)
    if (e.isComposing || isComposing() || e.keyCode === 229 || e.key === 'Process') {
      return;
    }

    const slashList = filteredSlashCommands();
    if (slashList.length > 0) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setSlashIndex((i) => (i + 1) % slashList.length);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        setSlashIndex((i) => (i - 1 + slashList.length) % slashList.length);
        return;
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault();
        const picked = slashList[Math.min(slashIndex(), slashList.length - 1)];
        if (picked) void applySlashSelection(picked);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        setComposerDraft('');
        return;
      }
    }

    const mentionList = filteredMentions();
    if (mentionList.length > 0) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setMentionIndex((i) => (i + 1) % mentionList.length);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        setMentionIndex((i) => (i - 1 + mentionList.length) % mentionList.length);
        return;
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault();
        const picked = mentionList[Math.min(mentionIndex(), mentionList.length - 1)];
        if (picked) applyMention(picked.insert);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        const tok = activeAtToken();
        if (tok) {
          const d = composerDraft();
          setComposerDraft(d.slice(0, tok.start) + d.slice(tok.end));
        }
        return;
      }
    }

    const mod = e.ctrlKey || e.metaKey;
    if (mod && !e.altKey && !e.shiftKey) {
      const lower = e.key.toLowerCase();
      if (lower === 'b') {
        e.preventDefault();
        applyFormat('bold');
        return;
      }
      if (lower === 'i') {
        e.preventDefault();
        applyFormat('italic');
        return;
      }
      if (lower === 'u') {
        e.preventDefault();
        applyFormat('underline');
        return;
      }
    }

    if ((mod && e.key === 'Enter') || (e.key === 'Enter' && !e.shiftKey && !e.altKey)) {
      e.preventDefault();
      void submitPrompt();
    }
  };

  const handleModelPopoverKeyDown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      setModelPopoverOpen(false);
      return;
    }
    const num = Number(e.key);
    if (num >= 1 && num <= 9 && num <= modelCatalog.length) {
      e.preventDefault();
      const chosen = modelCatalog[num - 1];
      if (chosen) {
        if (modelScope() === 'main') {
          void updateDualModelConfig({ mainModel: chosen.spec });
        } else {
          void updateDualModelConfig({ subagentModel: chosen.spec });
        }
        setModelPopoverOpen(false);
      }
    }
  };

  const canStop = () => isStreaming() && !composerDraft().trim();
  const canSend = () => composerDraft().trim().length > 0 || attachments.length > 0;
  const showPreview = () => previewOn() && composerDraft().trim() !== '';

  const previewHtml = createMemo(() =>
    showPreview() ? renderRichMarkdown(maskText(composerDraft(), privacyMask())) : '',
  );

  return (
    <div
      ref={rootRef}
      data-testid="chat-composer"
      class={`w-full max-w-[800px] mx-auto px-4 sm:px-6 pb-4 pt-1 shrink-0 ${props.centered ? 'mt-2' : ''}`}
    >
      {/* Hidden File Input */}
      <input
        ref={fileInputRef}
        type="file"
        multiple
        class="hidden"
        onChange={(e) => {
          void handleFiles(e.currentTarget.files);
          e.currentTarget.value = '';
        }}
      />

      {/* PR#1 Composer Container with Warm Amber Focus Halo */}
      <div
        onDragOver={(e) => {
          e.preventDefault();
          setDragActive(true);
        }}
        onDragLeave={() => setDragActive(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDragActive(false);
          const droppedOnTextarea =
            textareaRef !== undefined &&
            e.target instanceof Node &&
            textareaRef.contains(e.target);
          void handleFiles(e.dataTransfer?.files ?? null, droppedOnTextarea ? 'inline' : 'tray');
        }}
        data-drop={dragActive() ? 'true' : undefined}
        class="composer relative"
        classList={{
          '!border-[1.5px] !border-dashed !border-[var(--accent)] !shadow-[0_0_0_4px_var(--accent-soft)]':
            dragActive(),
        }}
      >
        {/* Drag-and-Drop Overlay */}
        <Show when={dragActive()}>
          <div
            aria-hidden="true"
            class="absolute inset-0 z-30 flex flex-col items-center justify-center gap-1 rounded-[inherit] bg-[var(--surface-2)] text-[var(--accent-text)] text-center pointer-events-none"
          >
            <Upload class="w-6 h-6" />
            <span class="text-[13px] font-semibold">
              {isVi() ? 'Thả tệp để đính kèm (SHA-256)' : 'Drop files to attach (SHA-256)'}
            </span>
            <span class="text-[11.5px] text-[var(--text-3)]">
              {isVi()
                ? 'Thả vào ô soạn để chèn tại con trỏ, hoặc ngoài ô soạn để thêm vào khay'
                : 'Drop on editor for inline @caret, or toolbar/footer for tray'}
            </span>
          </div>
        </Show>

        {/* PR#1 Formula Template Grid Popover */}
        <Show when={formulaPopoverOpen()}>
          <div
            data-testid="composer-formulas-popover"
            role="dialog"
            aria-label={isVi() ? 'Mẫu công thức' : 'Formula templates'}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                setFormulaPopoverOpen(false);
              }
            }}
            class="popover absolute left-0 right-0 bottom-[calc(100%+8px)] z-40 overflow-hidden"
          >
            <div class="flex flex-wrap items-center gap-2 p-3 border-b border-[var(--line-1)]">
              <div class="relative flex-1 min-w-[160px] flex items-center">
                <Search class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-2.5 pointer-events-none" />
                <input
                  ref={tplSearchRef}
                  type="search"
                  data-role="tpl-search"
                  value={latexQuery()}
                  onInput={(e) => setLatexQuery(e.currentTarget.value)}
                  placeholder={
                    isVi()
                      ? 'Tìm mẫu: tích phân, Maxwell, Gibbs…'
                      : 'Search templates: integral, Maxwell, Gibbs…'
                  }
                  aria-label={isVi() ? 'Tìm mẫu công thức' : 'Search formula templates'}
                  autocomplete="off"
                  class="input !pl-8"
                />
              </div>

              <div class="seg" role="tablist" aria-label={isVi() ? 'Nhóm mẫu' : 'Template groups'}>
                <For each={['All', 'Math', 'Physics', 'Chemistry'] as const}>
                  {(cat) => (
                    <button
                      type="button"
                      role="tab"
                      aria-selected={latexCat() === cat}
                      onClick={() => setLatexCat(cat)}
                      class="seg__item"
                    >
                      <span>{isVi() ? (CATEGORY_VI[cat] ?? cat) : cat}</span>
                      <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                        {templateCategoryCounts()[cat]}
                      </span>
                    </button>
                  )}
                </For>
              </div>

              <button
                type="button"
                onClick={() => setFormulaPopoverOpen(false)}
                class="btn btn--ghost btn--icon btn--sm"
                aria-label={isVi() ? 'Đóng mẫu công thức' : 'Close formula templates'}
              >
                <X class="w-3.5 h-3.5" />
              </button>
            </div>

            <Show
              when={filteredLatexTemplates().length > 0}
              fallback={
                <div class="p-6 text-center text-[13px] text-[var(--text-3)]">
                  {isVi()
                    ? `Không có mẫu khớp “${latexQuery()}”.`
                    : `No template matches “${latexQuery()}”.`}
                </div>
              }
            >
              <div class="tpl-grid" role="group" aria-label={isVi() ? 'Mẫu công thức' : 'Formula templates'}>
                <For each={filteredLatexTemplates()}>
                  {(tpl) => (
                    <button
                      type="button"
                      class="tpl-card"
                      title={tpl.preview}
                      onClick={() => insertTemplate(tpl)}
                    >
                      <span class="text-[12px] font-medium text-[var(--text-2)]">
                        {isVi() ? (VI_TEMPLATE_TITLES[tpl.id] ?? tpl.title) : tpl.title}
                      </span>
                      <span
                        class="text-[15px] text-[var(--text-1)] max-w-full overflow-x-auto"
                        style={{ 'font-family': 'var(--font-math)' }}
                        innerHTML={renderFormulaPreview(tpl.latex)}
                      />
                    </button>
                  )}
                </For>
              </div>
            </Show>
          </div>
        </Show>

        {/* Floating Slash Command Popover */}
        <Show when={filteredSlashCommands().length > 0}>
          <div
            data-testid="slash-command-popover"
            class="popover absolute bottom-[calc(100%+8px)] left-0 right-0 max-h-72 overflow-y-auto p-1.5 z-40"
          >
            <For each={filteredSlashCommands()}>
              {(entry, idx) => (
                <button
                  type="button"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    void applySlashSelection(entry);
                  }}
                  class="w-full flex items-center justify-between gap-3 px-2.5 py-1.5 rounded-[var(--r-2)] text-left cursor-pointer transition-colors"
                  classList={{
                    'bg-[var(--surface-4)] text-[var(--text-1)]': idx() === slashIndex(),
                    'text-[var(--text-2)] hover:bg-[var(--surface-3)]': idx() !== slashIndex(),
                  }}
                >
                  <div class="flex items-center gap-2 min-w-0">
                    <Terminal class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
                    <span class="font-mono text-[12.5px] font-medium text-[var(--text-1)] shrink-0">
                      {entry.cmd}
                    </span>
                    <span class="text-[12px] text-[var(--text-2)] truncate">{entry.desc}</span>
                  </div>
                  <Show when={entry.immediate}>
                    <span class="kbd shrink-0">Run</span>
                  </Show>
                </button>
              )}
            </For>
          </div>
        </Show>

        {/* Floating @Mention Popover */}
        <Show when={filteredMentions().length > 0 && filteredSlashCommands().length === 0}>
          <div
            data-testid="at-mention-popover"
            class="popover absolute bottom-[calc(100%+8px)] left-0 right-0 max-h-64 overflow-y-auto p-1.5 z-40"
          >
            <For each={filteredMentions()}>
              {(item, idx) => (
                <button
                  type="button"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    applyMention(item.insert);
                  }}
                  class="w-full flex items-center justify-between gap-3 px-2.5 py-1.5 rounded-[var(--r-2)] text-left cursor-pointer transition-colors"
                  classList={{
                    'bg-[var(--surface-4)] text-[var(--text-1)]': idx() === mentionIndex(),
                    'text-[var(--text-2)] hover:bg-[var(--surface-3)]': idx() !== mentionIndex(),
                  }}
                >
                  <div class="flex items-center gap-2 min-w-0">
                    <AtSign class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
                    <span class="font-mono text-[12.5px] text-[var(--text-1)] truncate">{item.label}</span>
                  </div>
                  <span class="text-[11.5px] text-[var(--text-3)] truncate">{item.desc}</span>
                </button>
              )}
            </For>
          </div>
        </Show>

        {/* PR#1 Top Formatting Toolbar (.composer__toolbar) */}
        <div
          class="composer__toolbar"
          role="toolbar"
          aria-label={isVi() ? 'Định dạng prompt' : 'Prompt formatting'}
        >
          <Show when={!props.compact}>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Tiêu đề' : 'Heading'}
            title={isVi() ? 'Tiêu đề (## / ###)' : 'Heading (## / ###)'}
            onClick={() => applyFormat('heading')}
          >
            <Heading class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'In đậm (Ctrl+B)' : 'Bold (Ctrl+B)'}
            title={isVi() ? 'In đậm (Ctrl+B)' : 'Bold (Ctrl+B)'}
            onClick={() => applyFormat('bold')}
          >
            <Bold class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'In nghiêng (Ctrl+I)' : 'Italic (Ctrl+I)'}
            title={isVi() ? 'In nghiêng (Ctrl+I)' : 'Italic (Ctrl+I)'}
            onClick={() => applyFormat('italic')}
          >
            <Italic class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Gạch chân (Ctrl+U)' : 'Underline (Ctrl+U)'}
            title={isVi() ? 'Gạch chân (Ctrl+U)' : 'Underline (Ctrl+U)'}
            onClick={() => applyFormat('underline')}
          >
            <Underline class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Mã nội dòng' : 'Inline code'}
            title={isVi() ? 'Mã nội dòng' : 'Inline code'}
            onClick={() => applyFormat('code')}
          >
            <Code class="w-3.5 h-3.5" />
          </button>

          <span class="vr" style={{ height: '16px', margin: '0 4px' }} />

          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Danh sách' : 'Bulleted list'}
            title={isVi() ? 'Danh sách' : 'Bulleted list'}
            onClick={() => applyFormat('bullet')}
          >
            <List class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Danh sách đánh số' : 'Numbered list'}
            title={isVi() ? 'Danh sách đánh số' : 'Numbered list'}
            onClick={() => applyFormat('numbered')}
          >
            <ListOrdered class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Danh sách việc cần làm' : 'Checklist'}
            title={isVi() ? 'Danh sách việc cần làm' : 'Checklist'}
            onClick={() => applyFormat('task')}
          >
            <ListChecks class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Bảng' : 'Table'}
            title={isVi() ? 'Chèn bảng Markdown' : 'Insert Markdown table'}
            onClick={() => applyFormat('table')}
          >
            <Table class="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--icon btn--sm"
            aria-label={isVi() ? 'Trích dẫn' : 'Quote'}
            title={isVi() ? 'Trích dẫn' : 'Quote'}
            onClick={() => applyFormat('quote')}
          >
            <Quote class="w-3.5 h-3.5" />
          </button>

          <span class="vr" style={{ height: '16px', margin: '0 4px' }} />
          </Show>

          <button
            type="button"
            data-testid="composer-formulas-btn"
            aria-expanded={formulaPopoverOpen()}
            aria-haspopup="dialog"
            onClick={() => {
              setPlusOpen(false);
              setModelPopoverOpen(false);
              const next = !formulaPopoverOpen();
              setFormulaPopoverOpen(next);
              if (next) requestAnimationFrame(() => tplSearchRef?.focus());
            }}
            class="btn btn--ghost btn--sm"
          >
            <Sigma class="w-3.5 h-3.5 text-[var(--accent-text)]" />
            <span>{isVi() ? 'Công thức' : 'Formulas'}</span>
          </button>

          <button
            type="button"
            data-testid="composer-attach-btn"
            onClick={() => fileInputRef?.click()}
            class="btn btn--ghost btn--sm"
            title={
              isVi()
                ? `Đính kèm tệp (chế độ: ${attachPlacement() === 'inline' ? 'Nội dòng @' : 'Khay'})`
                : `Attach file (mode: ${attachPlacement() === 'inline' ? 'Inline @caret' : 'Tray'})`
            }
          >
            <Paperclip class="w-3.5 h-3.5" />
            <span>{isVi() ? 'Đính kèm' : 'Attach'}</span>
          </button>

          <span class="flex-1" />

          <button
            type="button"
            data-testid="composer-preview-btn"
            aria-pressed={previewOn()}
            onClick={() => setPreviewOn((v) => !v)}
            class="btn btn--ghost btn--sm"
          >
            <Eye class="w-3.5 h-3.5" />
            <span>{isVi() ? 'Xem trước' : 'Preview'}</span>
          </button>
        </div>

        {/* Pending Paste Inline-vs-Tray Chooser */}
        <Show when={pendingPasteChoice()}>
          {(pending) => (
            <div class="mx-3 mt-2.5 px-3 py-2 rounded-[var(--r-3)] border border-[var(--line-2)] bg-[var(--surface-1)] flex flex-wrap items-center justify-between gap-2 text-[12px]">
              <span class="text-[var(--text-2)]">
                {isVi()
                  ? `Nội dung dán lớn (${fmtBytes(pending().sizeBytes)}) — đính kèm khay hay giữ nội dòng?`
                  : `Large paste (${fmtBytes(pending().sizeBytes)}) — attach to tray or keep inline?`}
              </span>
              <div class="flex items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => void resolvePendingPaste('inline')}
                  class="btn btn--sm"
                >
                  {isVi() ? 'Nội dòng' : 'Inline'}
                </button>
                <button
                  type="button"
                  onClick={() => void resolvePendingPaste('tray')}
                  class="btn btn--primary btn--sm"
                >
                  {isVi() ? 'Thêm vào khay' : 'Attach to Tray'}
                </button>
                <button
                  type="button"
                  onClick={() => void resolvePendingPaste('cancel')}
                  class="btn btn--ghost btn--icon btn--sm"
                  aria-label={isVi() ? 'Đóng' : 'Dismiss paste prompt'}
                >
                  <X class="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          )}
        </Show>

        {/* Vietnamese IME-Safe Clean Borderless Auto-Sizing Textarea */}
        <label class="sr-only" for="chat-composer-input">
          {isVi() ? 'Nội dung prompt' : 'Prompt content'}
        </label>
        <textarea
          id="chat-composer-input"
          ref={textareaRef}
          data-testid="composer-input"
          rows={2}
          value={composerDraft()}
          placeholder={
            isVi()
              ? 'Soạn prompt… hỗ trợ Markdown và LaTeX ($…$), / lệnh, @ ngữ cảnh'
              : 'Compose a prompt… Markdown and LaTeX ($…$) supported, / commands, @ context'
          }
          onCompositionStart={() => setIsComposing(true)}
          onCompositionEnd={(e) => {
            setIsComposing(false);
            setComposerDraft(e.currentTarget.value);
            setComposerCaret(e.currentTarget.selectionStart ?? e.currentTarget.value.length);
          }}
          onInput={(e) => {
            setComposerDraft(e.currentTarget.value);
            setComposerCaret(e.currentTarget.selectionStart ?? e.currentTarget.value.length);
            setSlashIndex(0);
            setMentionIndex(0);
            autoResizeTextarea();
          }}
          onSelect={(e) => setComposerCaret(e.currentTarget.selectionStart ?? 0)}
          onClick={(e) => setComposerCaret(e.currentTarget.selectionStart ?? 0)}
          onPaste={(e) => void handlePaste(e)}
          onKeyDown={handleTextareaKeyDown}
          class="composer__input block w-full min-h-[68px] max-h-[34vh] resize-none border-0 bg-transparent px-4 py-3 text-[15px] leading-[1.65] text-[var(--text-1)] placeholder:text-[var(--text-3)] outline-none"
        />

        {/* Live Markdown + LaTeX Preview Pane */}
        <Show when={showPreview()}>
          <div
            class="composer__preview om-prose max-h-[30vh] overflow-auto px-4 py-3 border-t border-dashed border-[var(--line-2)]"
            data-role="preview"
            aria-label={isVi() ? 'Xem trước' : 'Preview'}
            innerHTML={previewHtml()}
          />
        </Show>

        {/* Active Persona Chip + Attachment Tray */}
        <Show when={activePersona() || attachments.length > 0}>
          <div
            class="composer__tray flex flex-wrap items-center gap-2 px-3 pb-2.5"
            aria-label={isVi() ? 'Tệp đính kèm' : 'Attachments'}
          >
            <Show when={activePersona()}>
              {(persona) => (
                <span class="chip chip--accent !h-7 !px-2.5 gap-1.5">
                  <Sparkles class="w-3 h-3" />
                  <span>{persona().name}</span>
                  <button
                    type="button"
                    onClick={() => selectStudioPersona(null)}
                    class="hover:opacity-75 cursor-pointer"
                    aria-label={isVi() ? 'Gỡ Gem đang chọn' : 'Clear active Gem'}
                  >
                    <X class="w-3 h-3" />
                  </button>
                </span>
              )}
            </Show>

            <For each={attachments}>
              {(att) => (
                <div class="inline-flex items-center gap-2 max-w-[340px] h-8 pl-2.5 pr-1 rounded-[var(--r-2)] border border-[var(--line-2)] bg-[var(--surface-3)] text-[12px] text-[var(--text-1)]">
                  <Paperclip class="w-3.5 h-3.5 text-[var(--text-3)] shrink-0" />
                  <span class="truncate max-w-[140px]">{att.name}</span>
                  <span class="text-[var(--text-3)] tabular-nums shrink-0">{fmtBytes(att.sizeBytes)}</span>
                  <span class="chip !h-[20px] !px-1.5 !text-[11px]">
                    {att.placement === 'inline'
                      ? isVi()
                        ? 'Nội dòng'
                        : 'Inline'
                      : isVi()
                        ? 'Khay'
                        : 'Tray'}
                  </span>
                  <Show when={att.encryptedUnresolved}>
                    <span class="status status--warn !h-[20px] !px-1.5 !text-[10.5px]">ENCRYPTED</span>
                  </Show>
                  <button
                    type="button"
                    onClick={() => removeAttachmentItem(att)}
                    class="btn btn--ghost btn--icon btn--sm"
                    aria-label={isVi() ? `Gỡ ${att.name}` : `Remove ${att.name}`}
                  >
                    <X class="w-3 h-3" />
                  </button>
                </div>
              )}
            </For>
          </div>
        </Show>

        {/* PR#1 Bottom Footer (.composer__footer) */}
        <div class="composer__footer" data-role="footer">
          {/* Left: Model+Effort Picker, Compact Mode Segmented Control, Quiet + / Focus Menu */}
          <div class="flex flex-wrap items-center gap-1.5 min-w-0">
            {/* Model + 5-Stop Effort Selector */}
            <div class="relative">
              <button
                type="button"
                data-testid="composer-model-btn"
                aria-expanded={modelPopoverOpen()}
                aria-haspopup="dialog"
                onClick={() => {
                  setFormulaPopoverOpen(false);
                  setPlusOpen(false);
                  setModelPopoverOpen((v) => !v);
                }}
                class="btn btn--ghost btn--sm"
              >
                <Cpu class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
                <span class="truncate max-w-[150px] text-[var(--text-1)] font-medium">
                  {activeModelEntry()?.name ?? modelConfig.mainModel}
                </span>
                <span class="text-[var(--text-3)] capitalize">{activeEffort()}</span>
                <ChevronDown class="w-3.5 h-3.5 text-[var(--text-3)] shrink-0" />
              </button>

              <Show when={modelPopoverOpen()}>
                <div
                  data-testid="composer-model-effort-popover"
                  role="dialog"
                  aria-label={isVi() ? 'Chọn mô hình và mức suy luận' : 'Model and reasoning effort'}
                  tabIndex={-1}
                  onKeyDown={handleModelPopoverKeyDown}
                  class="popover absolute bottom-[calc(100%+76px)] left-0 w-[360px] max-w-[92vw] p-2.5 z-40 space-y-2.5 outline-none"
                >
                  {/* Scope Switcher (Main vs Subagent) */}
                  <div class="flex items-center justify-between gap-2 px-1">
                    <span class="text-[12px] font-medium text-[var(--text-2)]">
                      {isVi()
                        ? `Mô hình · ${modelScope() === 'main' ? 'phiên chính' : 'tác nhân phụ'}`
                        : `Model · ${modelScope() === 'main' ? 'this session' : 'subagents'}`}
                    </span>
                    <div class="seg">
                      <button
                        type="button"
                        aria-pressed={modelScope() === 'main'}
                        onClick={() => setModelScope('main')}
                        class="seg__item !h-6 !px-2 text-[11px]"
                      >
                        {isVi() ? 'Chính' : 'Main'}
                      </button>
                      <button
                        type="button"
                        aria-pressed={modelScope() === 'subagent'}
                        onClick={() => setModelScope('subagent')}
                        class="seg__item !h-6 !px-2 text-[11px]"
                      >
                        {isVi() ? 'Phụ' : 'Subagent'}
                      </button>
                    </div>
                  </div>

                  {/* PR#1 Warm Amber 5-Stop Effort Track */}
                  <div
                    class="om-effort-track"
                    role="group"
                    aria-label={isVi() ? 'Mức độ suy luận' : 'Reasoning effort'}
                  >
                    <For each={EFFORT_STOPS}>
                      {(stop) => (
                        <button
                          type="button"
                          aria-pressed={activeEffort() === stop.id}
                          onClick={() => {
                            if (modelScope() === 'main') {
                              void updateDualModelConfig({ mainEffort: stop.id });
                            } else {
                              void updateDualModelConfig({ subagentEffort: stop.id });
                            }
                          }}
                          class="om-effort-stop"
                        >
                          {stop.label}
                        </button>
                      )}
                    </For>
                  </div>

                  {/* Claude / OpenAI / Gemini Model Catalog */}
                  <div class="max-h-64 overflow-y-auto divide-y divide-[var(--line-1)]">
                    <For each={modelCatalog}>
                      {(entry, idx) => {
                        const selected = () =>
                          (modelScope() === 'main' ? modelConfig.mainModel : modelConfig.subagentModel) === entry.spec;
                        return (
                          <button
                            type="button"
                            onClick={() => {
                              if (modelScope() === 'main') {
                                void updateDualModelConfig({ mainModel: entry.spec });
                              } else {
                                void updateDualModelConfig({ subagentModel: entry.spec });
                              }
                              setModelPopoverOpen(false);
                            }}
                            class="w-full flex items-start justify-between gap-2 px-2.5 py-2 text-left rounded-[var(--r-2)] hover:bg-[var(--surface-3)] cursor-pointer transition-colors"
                          >
                            <div class="min-w-0">
                              <div class="text-[13px] font-medium text-[var(--text-1)] truncate">
                                {entry.name}
                              </div>
                              <div class="text-[11.5px] text-[var(--text-2)] truncate">
                                {describeModel(entry)}
                              </div>
                            </div>
                            <div class="flex items-center gap-2 shrink-0 pt-0.5">
                              <Show
                                when={selected()}
                                fallback={
                                  <Show when={idx() < 9}>
                                    <span class="kbd">{idx() + 1}</span>
                                  </Show>
                                }
                              >
                                <Check class="w-4 h-4 text-[var(--accent-text)]" />
                              </Show>
                            </div>
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </div>
              </Show>
            </div>

            {/* Compact Agent Mode Segmented Control (SOLO | Builder | Chat) */}
            <div class="seg" role="group" aria-label={isVi() ? 'Chế độ Agent' : 'Agent mode'}>
              <For each={RUN_MODES}>
                {(mode) => (
                  <button
                    type="button"
                    data-run-mode={mode.id}
                    aria-pressed={agentRunMode() === mode.id}
                    onClick={() => setAgentRunMode(mode.id)}
                    class="seg__item !h-[22px] !px-2 text-[11.5px]"
                  >
                    {mode.label}
                  </button>
                )}
              </For>
            </div>

            {/* Quiet + / Focus, Research, Deep Think & Personas Popover */}
            <div class="relative">
              <button
                type="button"
                data-testid="composer-plus-btn"
                aria-expanded={plusOpen()}
                aria-haspopup="dialog"
                aria-label={isVi() ? 'Chế độ tập trung, nghiên cứu & Gem' : 'Focus, Research, Think & Personas'}
                title={isVi() ? 'Tùy chọn tập trung, nghiên cứu & Gem' : 'Focus, Research, Think & Personas'}
                onClick={() => {
                  setFormulaPopoverOpen(false);
                  setModelPopoverOpen(false);
                  setPlusOpen((v) => !v);
                }}
                class="btn btn--ghost btn--icon btn--sm"
              >
                <Plus class="w-3.5 h-3.5" />
              </button>

              <Show when={plusOpen()}>
                <div
                  data-testid="composer-plus-popover"
                  role="dialog"
                  aria-label={isVi() ? 'Tùy chọn phiên' : 'Session options'}
                  onKeyDown={(e) => {
                    if (e.key === 'Escape') {
                      e.preventDefault();
                      setPlusOpen(false);
                    }
                  }}
                  class="popover absolute bottom-[calc(100%+8px)] left-0 w-[336px] max-w-[92vw] p-3 z-40 space-y-3"
                >
                  {/* Focus Mode Grid */}
                  <div class="space-y-1.5">
                    <div class="text-[11.5px] font-semibold text-[var(--text-3)]">
                      {isVi() ? 'Chế độ tập trung (Focus)' : 'Focus Mode'}
                    </div>
                    <div class="flex flex-wrap gap-1">
                      <For each={FOCUS_OPTIONS}>
                        {(opt) => (
                          <button
                            type="button"
                            aria-pressed={focusMode() === opt.id}
                            onClick={() => setFocusMode(opt.id)}
                            class="btn btn--sm !h-6 !px-2"
                            classList={{
                              '!border-[var(--accent-line)] !bg-[var(--accent-soft)] !text-[var(--accent-text)]':
                                focusMode() === opt.id,
                            }}
                          >
                            {isVi() ? opt.labelVi : opt.labelEn}
                          </button>
                        )}
                      </For>
                    </div>
                  </div>

                  {/* Deep Research / Deep Think / RAG Scope */}
                  <div class="pt-2 border-t border-[var(--line-1)] space-y-2">
                    <div class="flex items-center justify-between gap-2 text-[12px]">
                      <span class="flex items-center gap-1.5 text-[var(--text-2)]">
                        <Globe class="w-3.5 h-3.5 text-[var(--text-3)]" />
                        <span>Deep Research</span>
                      </span>
                      <select
                        value={researchMode()}
                        onChange={(e) => setResearchMode(e.currentTarget.value as ResearchMode)}
                        class="select !h-6 !w-auto !px-2 text-[11.5px]"
                      >
                        <option value="auto">Auto</option>
                        <option value="deep">Deep</option>
                        <option value="off">Off</option>
                      </select>
                    </div>

                    <div class="flex items-center justify-between gap-2 text-[12px]">
                      <span class="flex items-center gap-1.5 text-[var(--text-2)]">
                        <Brain class="w-3.5 h-3.5 text-[var(--text-3)]" />
                        <span>Deep Think</span>
                      </span>
                      <select
                        value={thinkMode()}
                        onChange={(e) => setThinkMode(e.currentTarget.value as ThinkMode)}
                        class="select !h-6 !w-auto !px-2 text-[11.5px]"
                      >
                        <option value="auto">Auto</option>
                        <option value="deep">Deep</option>
                        <option value="off">Off</option>
                      </select>
                    </div>

                    <div class="flex items-center justify-between gap-2 text-[12px]">
                      <span class="flex items-center gap-1.5 text-[var(--text-2)]">
                        <Database class="w-3.5 h-3.5 text-[var(--text-3)]" />
                        <span>RAG Scope</span>
                      </span>
                      <select
                        value={ragScope()}
                        onChange={(e) => setRagScope(e.currentTarget.value as RagScope)}
                        class="select !h-6 !w-auto !px-2 text-[11.5px]"
                      >
                        <option value="local_global">Local + Global</option>
                        <option value="local">Local Only</option>
                        <option value="off">Off</option>
                      </select>
                    </div>
                  </div>

                  {/* Gem / Persona Picker */}
                  <div class="pt-2 border-t border-[var(--line-1)] space-y-1">
                    <div class="flex items-center justify-between text-[11.5px] font-semibold text-[var(--text-3)]">
                      <span>{isVi() ? 'Nhân cách Gem' : 'Personas / Gems'}</span>
                      <Show when={activePersonaId()}>
                        <button
                          type="button"
                          onClick={() => selectStudioPersona(null)}
                          class="text-[var(--accent-text)] hover:underline cursor-pointer font-normal"
                        >
                          {isVi() ? 'Xóa chọn' : 'Clear'}
                        </button>
                      </Show>
                    </div>
                    <div class="max-h-36 overflow-y-auto space-y-0.5">
                      <For each={studioPersonas}>
                        {(p) => (
                          <button
                            type="button"
                            onClick={() => {
                              selectStudioPersona(p.id);
                              setPlusOpen(false);
                            }}
                            class="w-full flex items-start justify-between gap-2 px-2 py-1.5 rounded-[var(--r-2)] text-left hover:bg-[var(--surface-3)] cursor-pointer transition-colors"
                          >
                            <div class="min-w-0">
                              <div class="text-[12px] font-medium text-[var(--text-1)] truncate">
                                {p.name}
                              </div>
                              <div class="text-[11px] text-[var(--text-3)] truncate">{p.description}</div>
                            </div>
                            <Show when={activePersonaId() === p.id}>
                              <Check class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0 mt-0.5" />
                            </Show>
                          </button>
                        )}
                      </For>
                    </div>
                  </div>

                  {/* Attachment Placement & Additive Steer */}
                  <div class="pt-2 border-t border-[var(--line-1)] flex items-center justify-between gap-1.5">
                    <button
                      type="button"
                      onClick={() => {
                        setPlusOpen(false);
                        fileInputRef?.click();
                      }}
                      class="btn btn--sm flex-1 justify-start"
                    >
                      <FilePlus2 class="w-3.5 h-3.5" />
                      <span>{isVi() ? 'Đính kèm tệp' : 'Attach file'}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => setAttachPlacement((p) => (p === 'tray' ? 'inline' : 'tray'))}
                      class="btn btn--sm"
                      title={isVi() ? 'Đổi chế độ đặt tệp: Khay / Nội dòng @' : 'Toggle Tray vs Inline @caret'}
                    >
                      {attachPlacement() === 'inline'
                        ? isVi()
                          ? 'Nội dòng @'
                          : 'Inline @'
                        : isVi()
                          ? 'Khay'
                          : 'Tray'}
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setPlusOpen(false);
                        const draft = composerDraft().trim();
                        if (draft) {
                          setComposerDraft('');
                          void enqueueAdditiveSteer(draft, 'queue');
                        }
                        setSteerDrawerOpen(true);
                      }}
                      class="btn btn--sm"
                      title={isVi() ? 'Thêm vào hàng đợi Steer' : 'Queue additive steer'}
                    >
                      <ListOrdered class="w-3.5 h-3.5" />
                      <span>Steer</span>
                    </button>
                  </div>
                </div>
              </Show>
            </div>
          </div>

          {/* Right: Quiet Readiness Status + Warm Amber Primary Send / Stop Button */}
          <div class="flex items-center gap-2 shrink-0 ml-auto">
            <Show when={!props.compact}>
              <div class="hidden 2xl:inline-flex items-center gap-2 text-[12px] text-[var(--text-3)]">
                <span>Markdown · LaTeX</span>
                <span class="vr" style={{ height: '12px' }} />
              </div>
              <button
                type="button"
                onClick={() => openWorkbench('settings')}
                class="hidden lg:inline-flex items-center gap-1.5 text-[12px] text-[var(--text-2)] hover:text-[var(--text-1)] cursor-pointer transition-colors"
                title={isVi() ? 'Mở chẩn đoán Studio & Runtime' : 'Open Studio & Runtime diagnostics'}
              >
                <span
                  class="dot"
                  style={{ 'background-color': readinessState().color }}
                />
                <span>{readinessState().label}</span>
              </button>
            </Show>

            <Show when={isStreaming() && composerDraft().trim().length > 0}>
              <button
                type="button"
                onClick={() => void handleSteerWhileStreaming()}
                class="btn btn--ghost btn--sm"
                title={isVi() ? 'Xếp hàng chỉ dẫn bổ sung' : 'Queue additive steer without stopping current turn'}
              >
                {isVi() ? 'Điều hướng' : 'Steer'}
              </button>
            </Show>

            <Show
              when={canStop()}
              fallback={
                <button
                  type="button"
                  data-testid="composer-send-btn"
                  disabled={!canSend()}
                  onClick={() => void submitPrompt()}
                  title={isVi() ? 'Gửi (Enter hoặc Ctrl+Enter)' : 'Send (Enter or Ctrl+Enter)'}
                  class={props.compact ? 'btn btn--primary btn--sm' : 'btn btn--primary'}
                >
                  <Send class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Gửi' : 'Send'}</span>
                  <Show when={!props.compact}>
                    <span class="kbd">Ctrl ↵</span>
                  </Show>
                </button>
              }
            >
              <button
                type="button"
                data-testid="composer-stop-btn"
                onClick={() => abortActiveStream()}
                title={isVi() ? 'Dừng tạo phản hồi' : 'Stop generation'}
                class={props.compact ? 'btn btn--danger btn--sm' : 'btn btn--danger'}
              >
                <Square class="w-3.5 h-3.5 fill-current" />
                <span>{isVi() ? 'Dừng' : 'Stop'}</span>
              </button>
            </Show>
          </div>
        </div>
      </div>
    </div>
  );
}
