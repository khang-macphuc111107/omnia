import { For, Show, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import {
  BookOpen,
  Check,
  ChevronLeft,
  ChevronRight,
  Cloud,
  Download,
  Edit3,
  Eye,
  FileText,
  Headphones,
  Maximize2,
  MessageSquareQuote,
  Mic,
  Minimize2,
  PanelLeft,
  Pause,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Send,
  Shuffle,
  Sliders,
  Square,
  Trash2,
  Upload,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-solid';
import { api, type NotebookLmStatus } from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { langPref } from '@/i18n';
import {
  flashNotice,
  openCitationSource,
  openQuoteBtw,
  openSourcePreview,
  privacyMask,
  setCommandPaletteOpen,
  setSidebarOpen,
} from '@/state/studio';
import type { EffortLevel } from '@/types';
import { handleRichMarkdownClick, renderRichMarkdown } from '@/utils/markdown';
import { downloadTextFile, maskText } from '@/utils/privacy';
import { CloudNotebookLmDrawer, CloudNotebookLmPill, type CloudDrawerTab } from './CloudNotebookLmDrawer';

const ARTIFACT_KINDS = [
  { kind: 'audio_overview', label: 'Audio Overview' },
  { kind: 'mind_map', label: 'Mind Map' },
  { kind: 'study_guide', label: 'Study Guide' },
  { kind: 'briefing', label: 'Briefing Doc' },
  { kind: 'timeline', label: 'Timeline' },
  { kind: 'faq', label: 'FAQ' },
  { kind: 'quiz', label: 'Quiz' },
  { kind: 'flashcards', label: 'Flashcards' },
  { kind: 'data_table', label: 'Data Table' },
  { kind: 'slide_deck', label: 'Slides' },
  { kind: 'infographic', label: 'Infographic' },
] as const;

const PODCAST_SPEEDS = [0.75, 1, 1.25, 1.5, 2] as const;
const OPTION_LETTERS = ['A', 'B', 'C', 'D', 'E', 'F'] as const;
const CHAT_SETTINGS_MAX_CHARS = 10_000;

interface DroppedFileEntry {
  file: File;
  relativePath: string;
}

interface FsEntryLike {
  isFile: boolean;
  isDirectory: boolean;
  name: string;
  file?: (cb: (f: File) => void, err?: (e: unknown) => void) => void;
  createReader?: () => { readEntries: (cb: (entries: FsEntryLike[]) => void, err?: (e: unknown) => void) => void };
}

function readAllDirectoryEntries(
  reader: NonNullable<FsEntryLike['createReader']> extends () => infer R ? R : never,
): Promise<FsEntryLike[]> {
  return new Promise((resolve) => {
    const all: FsEntryLike[] = [];
    const readBatch = () => {
      try {
        reader.readEntries(
          (batch) => {
            if (!batch || batch.length === 0) {
              resolve(all);
              return;
            }
            all.push(...batch);
            readBatch();
          },
          () => resolve(all),
        );
      } catch {
        resolve(all);
      }
    };
    readBatch();
  });
}

async function traverseFsEntry(entry: FsEntryLike, prefix: string, out: DroppedFileEntry[]): Promise<void> {
  if (entry.isFile && entry.file) {
    const file = await new Promise<File | null>((resolve) => {
      try {
        entry.file!((f) => resolve(f), () => resolve(null));
      } catch {
        resolve(null);
      }
    });
    if (file) out.push({ file, relativePath: prefix ? `${prefix}/${file.name}` : file.name });
    return;
  }
  if (entry.isDirectory && entry.createReader) {
    const nextPrefix = prefix ? `${prefix}/${entry.name}` : entry.name;
    const children = await readAllDirectoryEntries(entry.createReader());
    for (const child of children) await traverseFsEntry(child, nextPrefix, out);
  }
}

export async function collectDroppedFiles(dt: DataTransfer | null): Promise<DroppedFileEntry[]> {
  if (!dt) return [];
  const out: DroppedFileEntry[] = [];
  const items = dt.items ? Array.from(dt.items) : [];
  let usedEntries = false;
  for (const item of items) {
    const getEntry = (item as unknown as { webkitGetAsEntry?: () => FsEntryLike | null }).webkitGetAsEntry;
    if (typeof getEntry === 'function') {
      const entry = getEntry.call(item);
      if (entry) {
        usedEntries = true;
        await traverseFsEntry(entry, '', out);
      }
    }
  }
  if (!usedEntries && dt.files) {
    for (const file of Array.from(dt.files)) {
      const rel = (file as unknown as { webkitRelativePath?: string }).webkitRelativePath || file.name;
      out.push({ file, relativePath: rel });
    }
  }
  return out;
}

type MasteryRating = 'again' | 'hard' | 'good' | 'easy';

interface CitationEvidence {
  marker: string;
  sourceId: string;
  chunkIdx?: number;
  sourceTitle?: string;
  excerpt?: string;
}

interface QaTurnItem {
  q: string;
  a: string;
  citations: string[];
  evidence?: CitationEvidence[];
  groundedCount?: number;
}

interface FlashcardItem {
  idx: number;
  q: string;
  a: string;
  hint?: string;
  citations: string[];
}

interface QuizQuestionItem {
  id: string;
  number: number;
  question: string;
  options: string[];
  correctIndex: number;
  explanation: string;
  citations: string[];
}

interface MindMapNode {
  id: string;
  label: string;
  citations: string[];
  children: MindMapNode[];
}

interface PositionedMindNode {
  node: MindMapNode;
  x: number;
  y: number;
  w: number;
  h: number;
  depth: number;
  hasChildren: boolean;
  isCollapsed: boolean;
  childCount: number;
}

interface PositionedMindEdge {
  id: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

interface PodcastTurnItem {
  index: number;
  speaker: string;
  hostRole: 'A' | 'B';
  text: string;
  chapter?: string;
  citations: string[];
}

interface FaqEntryItem {
  question: string;
  answer: string;
  citations: string[];
}

interface TimelineEventItem {
  order: number;
  label: string;
  title: string;
  detail: string;
  citations: string[];
}

function asRecord(val: unknown): Record<string, unknown> | null {
  return val && typeof val === 'object' && !Array.isArray(val) ? (val as Record<string, unknown>) : null;
}

function normalizeArtifactKind(raw: unknown): string {
  const norm = String(raw ?? '').trim().toLowerCase().replace(/-/g, '_');
  if (norm === 'infographic_spec' || norm === 'infographicspec') return 'infographic';
  if (norm === 'mindmap') return 'mind_map';
  if (norm === 'audiooverview' || norm === 'audio' || norm === 'podcast') return 'audio_overview';
  if (norm === 'slidedeck' || norm === 'slides') return 'slide_deck';
  if (norm === 'datatable') return 'data_table';
  if (norm === 'studyguide') return 'study_guide';
  if (norm === 'briefing_doc') return 'briefing';
  if (norm === 'flashcard') return 'flashcards';
  return norm;
}

function getStructuredRoot(art: Record<string, unknown>): Record<string, unknown> {
  let base: Record<string, unknown> = {};
  if (typeof art.structured_json === 'string') {
    try {
      const rec = asRecord(JSON.parse(art.structured_json));
      if (rec) base = rec;
    } catch {
      base = {};
    }
  } else {
    const rec = asRecord(art.structured_json);
    if (rec) base = rec;
  }
  const payload = asRecord(base.parsed_payload);
  return payload ? { ...base, ...payload } : base;
}

function extractInlineCitationMarkers(text: string): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  const re = /\[([A-Za-z0-9_.-]+:\d+|[SG]\d{1,4}|\d{1,2})\](?!\()/g;
  let m: RegExpExecArray | null = re.exec(text);
  while (m) {
    if (!seen.has(m[0])) {
      seen.add(m[0]);
      out.push(m[0]);
    }
    m = re.exec(text);
  }
  return out;
}

function extractCitationList(obj: Record<string, unknown> | null, fallbackText = ''): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  const push = (raw: unknown) => {
    const s = String(raw ?? '').trim();
    if (!s || seen.has(s)) return;
    seen.add(s);
    out.push(s);
  };
  if (obj) {
    for (const key of ['citation_ids', 'citations']) {
      const arr = obj[key];
      if (Array.isArray(arr)) {
        for (const item of arr) {
          if (typeof item === 'string') push(item);
          else {
            const rec = asRecord(item);
            if (rec) push(rec.marker ?? rec.citation_marker ?? rec.source_id ?? rec.id);
          }
        }
      }
    }
    if (typeof obj.citation === 'string') push(obj.citation);
    if (out.length === 0 && typeof obj.source_id === 'string') push(obj.source_id);
  }
  if (out.length === 0 && fallbackText) {
    for (const marker of extractInlineCitationMarkers(fallbackText)) push(marker);
  }
  return out;
}

function extractSlides(art: Record<string, unknown>): string[] {
  const struct = getStructuredRoot(art);
  const rawSlides = Array.isArray(art.slides) ? art.slides : Array.isArray(struct.slides) ? struct.slides : null;
  if (rawSlides && rawSlides.length > 0) {
    return rawSlides.map((s, idx) => {
      if (typeof s === 'string') return s;
      const rec = asRecord(s);
      if (!rec) return String(s);
      const title = String(rec.title ?? `Slide ${idx + 1}`);
      const bullets = Array.isArray(rec.bullets) ? rec.bullets.map((b) => `- ${String(b)}`).join('\n') : '';
      const notes = rec.speaker_notes ? `\n\n> **Notes:** ${String(rec.speaker_notes)}` : '';
      return `## ${title}\n\n${bullets}${notes}`.trim();
    });
  }
  const md = String(art.content_markdown ?? art.body ?? art.content ?? '');
  const byRule = md.split(/\n---+\n/).map((s) => s.trim()).filter(Boolean);
  if (byRule.length > 1) return byRule;
  const byHeading = md.split(/(?=^##\s)/m).map((s) => s.trim()).filter(Boolean);
  return byHeading.length > 0 ? byHeading : [md || 'Slide deck generated'];
}

function extractFlashcards(art: Record<string, unknown>): FlashcardItem[] {
  const struct = getStructuredRoot(art);
  const rawCards = Array.isArray(struct.cards) ? struct.cards : Array.isArray(art.cards) ? art.cards : null;
  if (rawCards && rawCards.length > 0) {
    return rawCards.map((c, idx) => {
      const rec = asRecord(c) ?? {};
      const q = String(rec.front ?? rec.question ?? rec.prompt ?? `Card ${idx + 1}`);
      const a = String(rec.back ?? rec.answer ?? 'Review cited notebook passages.');
      return { idx, q, a, hint: rec.hint ? String(rec.hint) : undefined, citations: extractCitationList(rec, `${q} ${a}`) };
    });
  }
  const md = String(art.content_markdown ?? art.body ?? art.content ?? '');
  const cardBlocks = md.split(/(?=^###\s+Card\s+\d+)/mi).map((b) => b.trim()).filter(Boolean);
  const parsed: FlashcardItem[] = [];
  for (const block of cardBlocks) {
    const front = block.match(/(?:^|\n)[-*]?\s*\*\*Front:\*\*\s*(.+)/i)?.[1]?.trim();
    const back = block.match(/(?:^|\n)[-*]?\s*\*\*Back:\*\*\s*([\s\S]+?)(?=\n[-*]?\s*\*\*Hint:|\n###|$)/i)?.[1]?.trim();
    const hint = block.match(/(?:^|\n)[-*]?\s*\*\*Hint:\*\*\s*(.+)/i)?.[1]?.trim();
    if (front && back) parsed.push({ idx: parsed.length, q: front, a: back, hint, citations: extractInlineCitationMarkers(`${front} ${back}`) });
  }
  if (parsed.length > 0) return parsed;
  const blocks = md.split(/\n\s*\n/).map((b) => b.trim()).filter((b) => b && !b.startsWith('# '));
  const pairs: FlashcardItem[] = [];
  for (let i = 0; i < blocks.length; i += 2) {
    const q = blocks[i];
    const a = blocks[i + 1] ?? 'Review cited notebook source passages.';
    pairs.push({ idx: pairs.length, q, a, citations: extractInlineCitationMarkers(`${q} ${a}`) });
  }
  return pairs.length > 0 ? pairs : [{ idx: 0, q: 'Study Prompt', a: md || 'Flashcard generated', citations: [] }];
}

function parseQuizQuestions(art: Record<string, unknown>): QuizQuestionItem[] {
  const struct = getStructuredRoot(art);
  const rawQuestions = Array.isArray(struct.questions) ? struct.questions : Array.isArray(art.questions) ? art.questions : null;
  if (rawQuestions && rawQuestions.length > 0) {
    const out: QuizQuestionItem[] = [];
    for (let i = 0; i < rawQuestions.length; i++) {
      const rec = asRecord(rawQuestions[i]);
      if (!rec) continue;
      const question = String(rec.question ?? rec.prompt ?? rec.text ?? `Question ${i + 1}`).trim();
      const rawOpts = Array.isArray(rec.options) ? rec.options : Array.isArray(rec.choices) ? rec.choices : [];
      const options = rawOpts
        .map((o) => (typeof o === 'string' ? o.trim() : String(asRecord(o)?.text ?? asRecord(o)?.label ?? o).trim()))
        .filter(Boolean);
      if (options.length < 2) continue;
      let correctIndex = 0;
      if (typeof rec.correct_index === 'number') correctIndex = rec.correct_index;
      else if (typeof rec.correctIndex === 'number') correctIndex = rec.correctIndex;
      else if (typeof rec.correct_answer === 'string' || typeof rec.answer === 'string') {
        const ans = String(rec.correct_answer ?? rec.answer ?? '').trim();
        const li = OPTION_LETTERS.indexOf(ans.toUpperCase() as (typeof OPTION_LETTERS)[number]);
        if (li >= 0 && li < options.length) correctIndex = li;
        else {
          const mi = options.findIndex((o) => o.toLowerCase() === ans.toLowerCase());
          if (mi >= 0) correctIndex = mi;
        }
      }
      correctIndex = Math.max(0, Math.min(options.length - 1, correctIndex));
      out.push({
        id: String(rec.id ?? `q-${i + 1}`),
        number: Number(rec.question_number ?? i + 1),
        question,
        options,
        correctIndex,
        explanation: String(rec.explanation ?? rec.rationale ?? `Option ${OPTION_LETTERS[correctIndex] ?? correctIndex + 1} matches the cited source.`).trim(),
        citations: extractCitationList(rec, `${question} ${String(rec.explanation ?? '')}`),
      });
    }
    if (out.length > 0) return out;
  }

  const md = String(art.content_markdown ?? art.body ?? art.content ?? '');
  const sections = md.split(/(?=^###\s*(?:Question|Q)\s*\d+|^Q\d+[:.)]\s)/mi).map((s) => s.trim()).filter(Boolean);
  const results: QuizQuestionItem[] = [];
  for (const sec of sections) {
    const lines = sec.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
    const options: string[] = [];
    const promptLines: string[] = [];
    let correctIndex = 0;
    let explanation = '';
    for (const line of lines) {
      if (/^###\s*(?:Question|Q)\s*\d+/i.test(line)) continue;
      const optM = line.match(/^(?:[-*]\s*)?(?:\*\*)?([A-F])[).:]\s*(?:\*\*)?\s*(.+)$/);
      if (optM) {
        options.push(optM[2].trim());
        continue;
      }
      const ansM = line.match(/^>?\s*(?:\*\*)?Answer(?:\*\*)?:\s*(?:\*\*)?([A-F])(?:\*\*)?/i);
      if (ansM) {
        const idx = OPTION_LETTERS.indexOf(ansM[1].toUpperCase() as (typeof OPTION_LETTERS)[number]);
        if (idx >= 0) correctIndex = idx;
        continue;
      }
      const expM = line.match(/^>?\s*(?:\*\*)?Explanation(?:\*\*)?:\s*(.+)$/i);
      if (expM) {
        explanation = expM[1].trim();
        continue;
      }
      if (options.length === 0) promptLines.push(line.replace(/^Q\d+[:.)]\s*/i, ''));
    }
    if (options.length >= 2) {
      const clamped = Math.max(0, Math.min(options.length - 1, correctIndex));
      results.push({
        id: `q-md-${results.length + 1}`,
        number: results.length + 1,
        question: promptLines.join(' ').trim() || `Question ${results.length + 1}`,
        options,
        correctIndex: clamped,
        explanation: explanation || `Option ${OPTION_LETTERS[clamped] ?? clamped + 1} matches the cited passage.`,
        citations: extractInlineCitationMarkers(sec),
      });
    }
  }
  return results;
}

function buildMindNodeFromJson(raw: unknown, fallbackId: string): MindMapNode {
  if (typeof raw === 'string') {
    const label = raw.trim() || 'Branch';
    return { id: fallbackId, label, citations: extractInlineCitationMarkers(label), children: [] };
  }
  const rec = asRecord(raw) ?? {};
  const label = String(rec.label ?? rec.title ?? rec.name ?? rec.root ?? fallbackId).trim() || 'Topic';
  const id = String(rec.id ?? rec.node_id ?? fallbackId);
  const rawChildren = Array.isArray(rec.children) ? rec.children : Array.isArray(rec.branches) ? rec.branches : [];
  return {
    id,
    label,
    citations: extractCitationList(rec, label),
    children: rawChildren.map((ch, i) => buildMindNodeFromJson(ch, `${id}_${i}`)),
  };
}

function parseMermaidMindMap(code: string, fallbackTitle: string): MindMapNode | null {
  const lines = code.replace(/\r\n/g, '\n').split('\n');
  const first = lines.find((l) => l.trim().length > 0)?.trim() ?? '';
  if (/^mindmap\b/i.test(first)) {
    const stack: Array<{ indent: number; node: MindMapNode }> = [];
    let root: MindMapNode | null = null;
    let counter = 0;
    for (const rawLine of lines) {
      const trimmed = rawLine.trim();
      if (!trimmed || /^mindmap\b/i.test(trimmed) || trimmed.startsWith('%%')) continue;
      const indent = rawLine.replace(/\t/g, '  ').length - rawLine.replace(/\t/g, '  ').trimStart().length;
      const label = trimmed.replace(/^[\(\[\{"']+|[\)\]\}"']+$/g, '').trim() || 'Topic';
      const node: MindMapNode = { id: `mm_${counter++}`, label, citations: extractInlineCitationMarkers(label), children: [] };
      if (!root) {
        root = node;
        stack.push({ indent, node });
        continue;
      }
      while (stack.length > 1 && stack[stack.length - 1].indent >= indent) stack.pop();
      stack[stack.length - 1].node.children.push(node);
      stack.push({ indent, node });
    }
    return root;
  }
  const labels = new Map<string, string>();
  const childrenMap = new Map<string, string[]>();
  const inDegree = new Map<string, number>();
  const order: string[] = [];
  const ensureId = (id: string) => {
    if (!inDegree.has(id)) {
      inDegree.set(id, 0);
      order.push(id);
    }
  };
  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line || /^(?:flowchart|graph|subgraph|end|style|classDef)\b/i.test(line) || line.startsWith('%%')) continue;
    const edge = line.match(/^([A-Za-z0-9_.-]+)(?:\[[^\]]*\]|\([^)]*\))?\s*--+[->]*\s*(?:\|[^|]*\|\s*)?([A-Za-z0-9_.-]+)/);
    if (edge) {
      ensureId(edge[1]);
      ensureId(edge[2]);
      const list = childrenMap.get(edge[1]) ?? [];
      if (!list.includes(edge[2])) {
        list.push(edge[2]);
        childrenMap.set(edge[1], list);
        inDegree.set(edge[2], (inDegree.get(edge[2]) ?? 0) + 1);
      }
    }
    const declRe = /([A-Za-z0-9_.-]+)\s*(?:\["([^"]+)"\]|\[([^\]]+)\]|\(\(([^)]+)\)\)|\(([^)]+)\))/g;
    let m: RegExpExecArray | null = declRe.exec(line);
    while (m) {
      ensureId(m[1]);
      labels.set(m[1], (m[2] ?? m[3] ?? m[4] ?? m[5] ?? m[1]).trim());
      m = declRe.exec(line);
    }
  }
  if (order.length === 0) return null;
  const rootId = order.find((id) => id === 'root') ?? order.find((id) => (inDegree.get(id) ?? 0) === 0) ?? order[0];
  const visited = new Set<string>();
  const toTree = (id: string): MindMapNode => {
    visited.add(id);
    const label = labels.get(id) ?? (id === 'root' ? fallbackTitle : id);
    return {
      id,
      label,
      citations: extractInlineCitationMarkers(label),
      children: (childrenMap.get(id) ?? []).filter((cid) => !visited.has(cid)).map(toTree),
    };
  };
  return toTree(rootId);
}

function parseMindMapTree(art: Record<string, unknown>): MindMapNode {
  const title = String(art.title ?? 'Mind Map').trim() || 'Mind Map';
  const struct = getStructuredRoot(art);
  if (asRecord(struct.tree)) return buildMindNodeFromJson(struct.tree, 'root');
  if (asRecord(struct.root)) return buildMindNodeFromJson(struct.root, 'root');
  if (typeof struct.root === 'string' && Array.isArray(struct.branches)) {
    return {
      id: 'root',
      label: struct.root.trim() || title,
      citations: extractCitationList(struct, struct.root),
      children: struct.branches.map((b, i) => buildMindNodeFromJson(b, `b_${i}`)),
    };
  }
  if (Array.isArray(struct.nodes) && struct.nodes.length > 0) {
    return { id: 'root', label: title, citations: [], children: struct.nodes.map((n, i) => buildMindNodeFromJson(n, `n_${i}`)) };
  }
  const md = String(art.content_markdown ?? art.body ?? art.content ?? '');
  const fenced = md.match(/```mermaid\s*\n([\s\S]*?)```/i)?.[1];
  const fromMermaid = parseMermaidMindMap(typeof struct.mermaid === 'string' && struct.mermaid.trim() ? struct.mermaid : fenced ?? md, title);
  if (fromMermaid) return fromMermaid;
  const root: MindMapNode = { id: 'root', label: title, citations: [], children: [] };
  let active = root;
  let idx = 0;
  for (const line of md.split(/\r?\n/)) {
    const t = line.trim();
    if (!t || t.startsWith('# ')) continue;
    if (t.startsWith('## ')) {
      const label = t.replace(/^##+\s+/, '').trim();
      active = { id: `h_${idx++}`, label, citations: extractInlineCitationMarkers(label), children: [] };
      root.children.push(active);
    } else if (/^[-*]\s+/.test(t)) {
      const label = t.replace(/^[-*]\s+/, '').replace(/\*\*/g, '').trim();
      active.children.push({ id: `li_${idx++}`, label, citations: extractInlineCitationMarkers(label), children: [] });
    }
  }
  return root;
}

function layoutMindMap(root: MindMapNode, collapsedIds: Set<string>) {
  const NODE_W = 160;
  const NODE_H = 34;
  const X_GAP = 46;
  const Y_GAP = 14;
  const PAD = 22;
  const nodes: PositionedMindNode[] = [];
  const edges: PositionedMindEdge[] = [];

  const countLeaves = (n: MindMapNode): number => {
    if (n.children.length === 0 || collapsedIds.has(n.id)) return 1;
    return Math.max(1, n.children.reduce((acc, c) => acc + countLeaves(c), 0));
  };

  let maxX = PAD + NODE_W;
  let maxY = PAD + NODE_H;

  const place = (n: MindMapNode, depth: number, topSlot: number): { centerY: number; x: number } => {
    const isCollapsed = collapsedIds.has(n.id);
    const kids = isCollapsed ? [] : n.children;
    const x = PAD + depth * (NODE_W + X_GAP);
    let y: number;
    if (kids.length === 0) {
      y = PAD + topSlot * (NODE_H + Y_GAP);
    } else {
      let cursor = topSlot;
      const centers: Array<{ id: string; x: number; cy: number }> = [];
      for (const ch of kids) {
        const span = countLeaves(ch);
        const r = place(ch, depth + 1, cursor);
        centers.push({ id: ch.id, x: r.x, cy: r.centerY });
        cursor += span;
      }
      y = (centers[0].cy + centers[centers.length - 1].cy) / 2 - NODE_H / 2;
      const parentCy = y + NODE_H / 2;
      for (const cc of centers) {
        edges.push({ id: `${n.id}->${cc.id}`, x1: x + NODE_W, y1: parentCy, x2: cc.x, y2: cc.cy });
      }
    }
    nodes.push({ node: n, x, y, w: NODE_W, h: NODE_H, depth, hasChildren: n.children.length > 0, isCollapsed, childCount: n.children.length });
    if (x + NODE_W + PAD > maxX) maxX = x + NODE_W + PAD;
    if (y + NODE_H + PAD > maxY) maxY = y + NODE_H + PAD;
    return { centerY: y + NODE_H / 2, x };
  };

  place(root, 0, 0);
  return { nodes, edges, width: Math.max(380, Math.ceil(maxX)), height: Math.max(200, Math.ceil(maxY)) };
}

function findMindNodeById(node: MindMapNode, id: string): MindMapNode | null {
  if (node.id === id) return node;
  for (const c of node.children) {
    const found = findMindNodeById(c, id);
    if (found) return found;
  }
  return null;
}

function parsePodcastTurns(art: Record<string, unknown>): PodcastTurnItem[] {
  const struct = getStructuredRoot(art);
  const out: PodcastTurnItem[] = [];
  const inferRole = (speaker: string, idx: number): 'A' | 'B' =>
    /host b|maya|speaker b|speaker 2|\bb$/i.test(speaker) ? 'B' : /host a|alex|speaker a|speaker 1|\ba$/i.test(speaker) ? 'A' : idx % 2 === 0 ? 'A' : 'B';

  const pushTurn = (raw: unknown, chapter?: string) => {
    const rec = asRecord(raw);
    if (!rec) return;
    const text = String(rec.text ?? rec.line ?? rec.content ?? rec.utterance ?? '').trim();
    if (!text) return;
    const speaker = String(rec.speaker ?? rec.host ?? (out.length % 2 === 0 ? 'Host A' : 'Host B')).trim();
    out.push({ index: out.length, speaker, hostRole: inferRole(speaker, out.length), text, chapter, citations: extractCitationList(rec, text) });
  };

  const directTurns = Array.isArray(struct.turns) ? struct.turns : Array.isArray(art.turns) ? art.turns : null;
  if (directTurns && directTurns.length > 0) {
    for (const t of directTurns) pushTurn(t);
    if (out.length > 0) return out;
  }
  if (Array.isArray(struct.chapters)) {
    for (const ch of struct.chapters) {
      const rec = asRecord(ch);
      if (rec && Array.isArray(rec.turns)) {
        for (const t of rec.turns) pushTurn(t, rec.title ? String(rec.title) : undefined);
      }
    }
    if (out.length > 0) return out;
  }
  const md = String(art.content_markdown ?? art.body ?? art.content ?? '');
  let activeChapter: string | undefined;
  for (const rawLine of md.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    if (/^##+\s+/.test(line)) {
      activeChapter = line.replace(/^##+\s+/, '').trim();
      continue;
    }
    const m = line.match(/^(?:[-*]\s*)?(?:\*\*)?(Host\s*[AB]|Alex|Maya|Speaker\s*[12AB])(?:\*\*)?\s*:\s*(?:\*\*)?\s*(.+)$/i);
    if (m) {
      out.push({
        index: out.length,
        speaker: m[1].trim(),
        hostRole: inferRole(m[1], out.length),
        text: m[2].trim(),
        chapter: activeChapter,
        citations: extractInlineCitationMarkers(m[2]),
      });
    }
  }
  if (out.length > 0) return out;
  const paras = md.split(/\n\s*\n/).map((p) => p.replace(/^#+\s+/, '').trim()).filter((p) => p.length > 10 && !p.startsWith('```'));
  return paras.map((p, i) => ({
    index: i,
    speaker: i % 2 === 0 ? 'Host A' : 'Host B',
    hostRole: i % 2 === 0 ? 'A' : 'B',
    text: p,
    citations: extractInlineCitationMarkers(p),
  }));
}

function parseFaqEntries(art: Record<string, unknown>): FaqEntryItem[] {
  const struct = getStructuredRoot(art);
  if (!Array.isArray(struct.entries)) return [];
  return struct.entries
    .map((item) => {
      const rec = asRecord(item);
      if (!rec) return null;
      const question = String(rec.question ?? rec.q ?? '').trim();
      const answer = String(rec.answer ?? rec.a ?? '').trim();
      return question && answer ? { question, answer, citations: extractCitationList(rec, answer) } : null;
    })
    .filter((x): x is FaqEntryItem => x !== null);
}

function parseTimelineEvents(art: Record<string, unknown>): TimelineEventItem[] {
  const struct = getStructuredRoot(art);
  if (!Array.isArray(struct.events)) return [];
  return struct.events
    .map((item, idx) => {
      const rec = asRecord(item);
      if (!rec) return null;
      const title = String(rec.title ?? rec.heading ?? `Milestone ${idx + 1}`).trim();
      const detail = String(rec.detail ?? rec.summary ?? rec.description ?? '').trim();
      const label = String(rec.label ?? rec.date ?? `Step ${idx + 1}`).trim();
      return { order: Number(rec.order ?? idx + 1), label, title, detail, citations: extractCitationList(rec, `${title} ${detail}`) };
    })
    .filter((x): x is TimelineEventItem => x !== null);
}

function stripSpeechMarkers(text: string): string {
  return text
    .replace(/\[pause:\s*\d+\s*m?s\]/gi, ', ')
    .replace(/\[[A-Za-z0-9_.-]+:\d+\]/g, '')
    .replace(/\[(?:[SG]\d{1,4}|\d{1,2})\]/g, '')
    .replace(/\*\*/g, '')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/\s+/g, ' ')
    .trim();
}

function truncateSvg(text: string, max = 21): string {
  const clean = text.trim();
  return clean.length <= max ? clean : `${clean.slice(0, max - 1)}…`;
}

export function AtelierView() {
  const vi = () => langPref() === 'vi';
  const [mobilePane, setMobilePane] = createSignal<'sources' | 'chat' | 'studio'>('chat');
  const [sourceAddMode, setSourceAddMode] = createSignal<'drop' | 'paste' | 'url'>('drop');
  const [studioExpanded, setStudioExpanded] = createSignal(false);

  // Notebooks & Sources
  const [notebooks, setNotebooks] = createSignal<Array<Record<string, unknown>>>([]);
  const [activeNbId, setActiveNbId] = createSignal('');
  const [sources, setSources] = createSignal<Array<Record<string, unknown>>>([]);
  const [selectedSourceIds, setSelectedSourceIds] = createSignal<string[]>([]);
  const [artifacts, setArtifacts] = createSignal<Array<Record<string, unknown>>>([]);
  const [selectedArtifact, setSelectedArtifact] = createSignal<Record<string, unknown> | null>(null);
  const [artifactFocusPrompt, setArtifactFocusPrompt] = createSignal('');
  const [generatingKind, setGeneratingKind] = createSignal<string | null>(null);

  // Source Input State
  const [newSourceName, setNewSourceName] = createSignal('');
  const [newSourceText, setNewSourceText] = createSignal('');
  const [shareUrl, setShareUrl] = createSignal('');
  const [audioPath, setAudioPath] = createSignal('');
  const [isDropActive, setIsDropActive] = createSignal(false);
  const [uploadBusy, setUploadBusy] = createSignal(false);
  const [renamingNb, setRenamingNb] = createSignal(false);
  const [nbRenameInput, setNbRenameInput] = createSignal('');
  const [confirmDeleteNb, setConfirmDeleteNb] = createSignal(false);
  const [statusMsg, setStatusMsg] = createSignal('');

  // Grounded Chat State
  const [askPrompt, setAskPrompt] = createSignal('');
  const [askBusy, setAskBusy] = createSignal(false);
  const [effort, setEffort] = createSignal<EffortLevel>('max');
  const [qaHistory, setQaHistory] = createSignal<QaTurnItem[]>([]);
  const [selectionMenu, setSelectionMenu] = createSignal<{ text: string; x: number; y: number } | null>(null);

  // Artifact Interactive States
  const [slideIdx, setSlideIdx] = createSignal(0);
  const [flashcardIdx, setFlashcardIdx] = createSignal(0);
  const [flashcardFlip, setFlashcardFlip] = createSignal(false);
  const [flashcardOrder, setFlashcardOrder] = createSignal<number[]>([]);
  const [flashcardRatings, setFlashcardRatings] = createSignal<Record<number, MasteryRating>>({});
  const [showCardHint, setShowCardHint] = createSignal(false);
  const [quizAnswers, setQuizAnswers] = createSignal<Record<string, number>>({});
  const [mindZoom, setMindZoom] = createSignal(1);
  const [collapsedMindNodes, setCollapsedMindNodes] = createSignal<string[]>([]);
  const [selectedMindNodeId, setSelectedMindNodeId] = createSignal('root');
  const [mindRawMode, setMindRawMode] = createSignal(false);
  const [audioRate, setAudioRate] = createSignal(1);
  const [podcastState, setPodcastState] = createSignal<'stopped' | 'playing' | 'paused'>('stopped');
  const [activePodcastTurn, setActivePodcastTurn] = createSignal(0);
  const [podcastJoinPrompt, setPodcastJoinPrompt] = createSignal('');
  const [podcastJoinBusy, setPodcastJoinBusy] = createSignal(false);
  const [podcastJoinReply, setPodcastJoinReply] = createSignal<{ turnNum: number; q: string; a: string } | null>(null);
  const [audioMediaError, setAudioMediaError] = createSignal('');

  // Chat Settings Modal
  const [chatSettingsOpen, setChatSettingsOpen] = createSignal(false);
  const [chatSettingsLoading, setChatSettingsLoading] = createSignal(false);
  const [chatSettingsSaving, setChatSettingsSaving] = createSignal(false);
  const [chatSettingsMode, setChatSettingsMode] = createSignal<'default' | 'learning' | 'custom'>('default');
  const [chatSettingsLength, setChatSettingsLength] = createSignal<'default' | 'longer' | 'shorter'>('default');
  const [chatSettingsPrompt, setChatSettingsPrompt] = createSignal('');
  const [chatSettingsError, setChatSettingsError] = createSignal('');

  // Cloud NotebookLM Drawer
  const [cloudDrawerOpen, setCloudDrawerOpen] = createSignal(false);
  const [cloudDrawerTab, setCloudDrawerTab] = createSignal<CloudDrawerTab>('sync');
  const [cloudStatus, setCloudStatus] = createSignal<NotebookLmStatus | null>(null);
  const [cloudStatusLoading, setCloudStatusLoading] = createSignal(false);
  const [cloudStatusError, setCloudStatusError] = createSignal('');

  let audioElRef: HTMLAudioElement | undefined;
  let askInputRef: HTMLTextAreaElement | undefined;
  let dropFileInputRef: HTMLInputElement | undefined;
  let qaStreamRef: HTMLDivElement | undefined;
  let knownSourceIds = new Set<string>();
  let playbackToken = 0;
  let teleprompterTimer: ReturnType<typeof setTimeout> | null = null;
  const inlineCitationLookup = new Map<string, CitationEvidence>();

  const ttsSupported =
    typeof window !== 'undefined' && 'speechSynthesis' in window && typeof SpeechSynthesisUtterance !== 'undefined';

  const nbIdOf = (nb: Record<string, unknown>): string => String(nb.notebook_id ?? nb.id ?? '');
  const sourceIdOf = (s: Record<string, unknown>): string => String(s.source_id ?? s.id ?? '');
  const activeNotebookTitle = createMemo(() => {
    const found = notebooks().find((nb) => nbIdOf(nb) === activeNbId());
    return String(found?.title ?? activeNbId() ?? 'Atelier');
  });

  const refreshCloudStatus = async (profile?: string) => {
    setCloudStatusLoading(true);
    const res = await api.getCloudNotebookLmStatus(profile);
    setCloudStatusLoading(false);
    if (res.ok) {
      setCloudStatus(res.data);
      setCloudStatusError('');
    } else {
      setCloudStatusError(`Cloud status (${res.error.code}): ${res.error.message}`);
    }
  };

  const stopPodcastPlayback = (resetTurn = false) => {
    playbackToken += 1;
    if (teleprompterTimer) {
      clearTimeout(teleprompterTimer);
      teleprompterTimer = null;
    }
    if (ttsSupported) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // ignore
      }
    }
    if (audioElRef) {
      try {
        audioElRef.pause();
        if (resetTurn) audioElRef.currentTime = 0;
      } catch {
        // ignore
      }
    }
    setPodcastState('stopped');
    if (resetTurn) setActivePodcastTurn(0);
  };

  const resetArtifactState = (art: Record<string, unknown> | null) => {
    stopPodcastPlayback(true);
    setSlideIdx(0);
    setFlashcardIdx(0);
    setFlashcardFlip(false);
    setFlashcardRatings({});
    setShowCardHint(false);
    setQuizAnswers({});
    setMindZoom(1);
    setCollapsedMindNodes([]);
    setMindRawMode(false);
    setPodcastJoinReply(null);
    setAudioMediaError('');
    if (art) {
      setFlashcardOrder(extractFlashcards(art).map((c) => c.idx));
      setSelectedMindNodeId(parseMindMapTree(art).id);
    } else {
      setFlashcardOrder([]);
    }
  };

  const selectArtifactRecord = (art: Record<string, unknown>) => {
    setSelectedArtifact(art);
    resetArtifactState(art);
  };

  const refreshNotebookData = async (nbId: string, resetSelection = false) => {
    if (!nbId) return;
    const [srcRes, artRes] = await Promise.all([api.listSources(nbId), api.listArtifacts(nbId)]);
    if (srcRes.ok && Array.isArray(srcRes.data.sources)) {
      const nextSources = srcRes.data.sources;
      setSources(nextSources);
      const nextIds = nextSources.map(sourceIdOf).filter(Boolean);
      if (resetSelection) {
        const persisted = nextSources.filter((s) => s.checked !== false && s.is_checked !== false).map(sourceIdOf).filter(Boolean);
        setSelectedSourceIds(persisted.length > 0 || nextIds.length === 0 ? persisted : nextIds);
        knownSourceIds = new Set(nextIds);
      } else {
        const nextSet = new Set(nextIds);
        const kept = selectedSourceIds().filter((id) => nextSet.has(id));
        const added = nextIds.filter((id) => !knownSourceIds.has(id));
        setSelectedSourceIds([...kept, ...added]);
        knownSourceIds = nextSet;
      }
    }
    if (artRes.ok && Array.isArray(artRes.data.artifacts)) {
      setArtifacts(artRes.data.artifacts);
      if (resetSelection) selectArtifactRecord(artRes.data.artifacts[0] ?? null);
      else if (artRes.data.artifacts.length > 0 && !selectedArtifact()) selectArtifactRecord(artRes.data.artifacts[0]);
    }
  };

  const handleCloudLocalNotebookUpdated = async (updatedLocalId?: string) => {
    const listRes = await api.listNotebooks();
    if (listRes.ok && Array.isArray(listRes.data.notebooks)) setNotebooks(listRes.data.notebooks);
    const targetId = updatedLocalId || activeNbId();
    if (targetId) {
      if (targetId !== activeNbId()) {
        setActiveNbId(targetId);
        await refreshNotebookData(targetId, true);
      } else {
        await refreshNotebookData(targetId, false);
      }
    }
  };

  const selectedSourceSet = createMemo(() => new Set(selectedSourceIds()));
  const selectedArtifactKind = createMemo(() => (selectedArtifact() ? normalizeArtifactKind(selectedArtifact()!.kind) : ''));
  const activeSlides = createMemo(() => (selectedArtifact() ? extractSlides(selectedArtifact()!) : []));
  const activeCards = createMemo(() => (selectedArtifact() ? extractFlashcards(selectedArtifact()!) : []));
  const activeQuizQuestions = createMemo(() => (selectedArtifact() ? parseQuizQuestions(selectedArtifact()!) : []));
  const activeMindMapTree = createMemo(() => (selectedArtifact() ? parseMindMapTree(selectedArtifact()!) : null));
  const activePodcastTurns = createMemo(() => (selectedArtifact() ? parsePodcastTurns(selectedArtifact()!) : []));
  const activeFaqEntries = createMemo(() => (selectedArtifact() ? parseFaqEntries(selectedArtifact()!) : []));
  const activeTimelineEvents = createMemo(() => (selectedArtifact() ? parseTimelineEvents(selectedArtifact()!) : []));

  const orderedFlashcards = createMemo(() => {
    const cards = activeCards();
    const order = flashcardOrder();
    return order.length === cards.length ? order.map((i) => cards[i]).filter(Boolean) : cards;
  });
  const currentFlashcard = createMemo(() => {
    const list = orderedFlashcards();
    return list.length > 0 ? list[Math.max(0, Math.min(list.length - 1, flashcardIdx()))] : null;
  });
  const masteredFlashcards = createMemo(() =>
    Object.values(flashcardRatings()).filter((r) => r === 'good' || r === 'easy').length,
  );
  const quizScore = createMemo(() => {
    const qs = activeQuizQuestions();
    const ans = quizAnswers();
    let answered = 0;
    let correct = 0;
    for (const q of qs) {
      if (typeof ans[q.id] === 'number') {
        answered++;
        if (ans[q.id] === q.correctIndex) correct++;
      }
    }
    return { answered, correct, total: qs.length, pct: qs.length > 0 ? Math.round((correct / qs.length) * 100) : 0 };
  });
  const mindMapLayout = createMemo(() => {
    const tree = activeMindMapTree();
    return tree ? layoutMindMap(tree, new Set(collapsedMindNodes())) : null;
  });
  const selectedMindNode = createMemo(() => {
    const tree = activeMindMapTree();
    return tree ? findMindNodeById(tree, selectedMindNodeId()) ?? tree : null;
  });

  const resolveAudioUrl = (art: Record<string, unknown>): string => {
    const direct = art.audio_url ?? art.media_url ?? art.stream_url;
    if (typeof direct === 'string' && direct.trim()) return direct.trim();
    const mediaId = art.media_id ?? art.audio_media_id;
    return typeof mediaId === 'string' && mediaId.trim() ? `/api/notebooks/media/${encodeURIComponent(mediaId.trim())}` : '';
  };

  onMount(() => {
    void refreshCloudStatus();
    void (async () => {
      const res = await api.listNotebooks();
      if (res.ok && Array.isArray(res.data.notebooks) && res.data.notebooks.length > 0) {
        setNotebooks(res.data.notebooks);
        const id = nbIdOf(res.data.notebooks[0]);
        if (id) {
          setActiveNbId(id);
          await refreshNotebookData(id, true);
        }
      }
    })();

    const onRefreshSources = () => {
      if (activeNbId()) void refreshNotebookData(activeNbId(), false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === 'Escape') {
        if (cloudDrawerOpen()) return setCloudDrawerOpen(false);
        if (chatSettingsOpen()) return setChatSettingsOpen(false);
        if (selectionMenu()) return setSelectionMenu(null);
      }
    };
    window.addEventListener('omnia:atelier-refresh-sources', onRefreshSources);
    window.addEventListener('keydown', onKeyDown);
    onCleanup(() => {
      window.removeEventListener('omnia:atelier-refresh-sources', onRefreshSources);
      window.removeEventListener('keydown', onKeyDown);
      stopPodcastPlayback(false);
    });
  });

  const handleCreateNb = async () => {
    const res = await api.createNotebook(`Atelier ${notebooks().length + 1}`);
    if (res.ok && res.data.notebook) {
      const nb = res.data.notebook as Record<string, unknown>;
      setNotebooks([nb, ...notebooks()]);
      const id = nbIdOf(nb);
      if (id) {
        setActiveNbId(id);
        await refreshNotebookData(id, true);
      }
    } else if (!res.ok) {
      setStatusMsg(`Create failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const ensureNotebookId = async (): Promise<string> => {
    if (activeNbId()) return activeNbId();
    await handleCreateNb();
    return activeNbId();
  };

  const handleRenameNotebook = async () => {
    const nbId = activeNbId();
    const title = nbRenameInput().trim();
    setRenamingNb(false);
    if (!nbId || !title) return;
    let res = await api.safeJson<Record<string, unknown>>(`/api/notebooks/${encodeURIComponent(nbId)}/rename`, {
      method: 'PATCH',
      body: JSON.stringify({ title }),
    });
    if (!res.ok && (res.error.status === 404 || res.error.status === 405)) {
      res = await api.safeJson<Record<string, unknown>>('/api/notebooks/rename', {
        method: 'POST',
        body: JSON.stringify({ notebook_id: nbId, title }),
      });
    }
    if (res.ok) {
      setNotebooks(notebooks().map((nb) => (nbIdOf(nb) === nbId ? { ...nb, title } : nb)));
      flashNotice(`Renamed notebook to "${title}"`);
    }
  };

  const handleDeleteNotebook = async () => {
    const nbId = activeNbId();
    if (!nbId) return;
    if (!confirmDeleteNb()) {
      setConfirmDeleteNb(true);
      setTimeout(() => setConfirmDeleteNb(false), 4000);
      return;
    }
    setConfirmDeleteNb(false);
    let res = await api.safeJson<Record<string, unknown>>('/api/notebooks/delete', {
      method: 'POST',
      body: JSON.stringify({ notebook_id: nbId }),
    });
    if (!res.ok && (res.error.status === 404 || res.error.status === 405)) {
      res = await api.safeJson<Record<string, unknown>>(`/api/notebooks/${encodeURIComponent(nbId)}`, { method: 'DELETE' });
    }
    if (res.ok) {
      const rem = notebooks().filter((nb) => nbIdOf(nb) !== nbId);
      setNotebooks(rem);
      const nextId = rem[0] ? nbIdOf(rem[0]) : '';
      setActiveNbId(nextId);
      setSources([]);
      setArtifacts([]);
      setSelectedArtifact(null);
      if (nextId) await refreshNotebookData(nextId, true);
      flashNotice('Deleted notebook');
    }
  };

  const toggleSourceSelection = (sid: string) => {
    if (!sid) return;
    const cur = selectedSourceIds();
    const nextChecked = !cur.includes(sid);
    setSelectedSourceIds(nextChecked ? [...cur, sid] : cur.filter((id) => id !== sid));
    if (activeNbId()) {
      void api.safeJson(`/api/notebooks/${encodeURIComponent(activeNbId())}/sources/${encodeURIComponent(sid)}/checked`, {
        method: 'PATCH',
        body: JSON.stringify({ checked: nextChecked }),
      });
    }
  };

  const handleIngest = async () => {
    if (!newSourceName().trim() || !newSourceText().trim()) return;
    const nbId = await ensureNotebookId();
    if (!nbId) return;
    const res = await api.ingestSource(nbId, newSourceName().trim(), newSourceText());
    if (res.ok) {
      setNewSourceName('');
      setNewSourceText('');
      flashNotice('Source indexed into Atelier');
      await refreshNotebookData(nbId, false);
    } else {
      setStatusMsg(`Ingest error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleBatchUploadEntries = async (entries: DroppedFileEntry[]) => {
    if (entries.length === 0 || uploadBusy()) return;
    const nbId = await ensureNotebookId();
    if (!nbId) return;
    setUploadBusy(true);
    try {
      const filesPayload: Array<{ filename: string; relative_path: string; mime_type: string; content?: string; bytes_base64?: string }> = [];
      for (const entry of entries) {
        const mime = entry.file.type || 'text/plain';
        const isText =
          mime.startsWith('text/') ||
          /\.(md|txt|json|csv|tsv|rs|ts|tsx|js|jsx|py|toml|yaml|yml|xml|html|css|sql|sh|ps1|ipynb)$/i.test(entry.relativePath);
        if (isText && entry.file.size <= 4 * 1024 * 1024) {
          filesPayload.push({ filename: entry.relativePath, relative_path: entry.relativePath, mime_type: mime, content: await entry.file.text() });
        } else {
          const buf = new Uint8Array(await entry.file.arrayBuffer());
          let bin = '';
          for (let i = 0; i < buf.length; i++) bin += String.fromCharCode(buf[i]);
          filesPayload.push({ filename: entry.relativePath, relative_path: entry.relativePath, mime_type: mime || 'application/octet-stream', bytes_base64: btoa(bin) });
        }
      }
      const batchRes = await api.safeJson<Record<string, unknown>>(`/api/notebooks/${encodeURIComponent(nbId)}/ingest-batch`, {
        method: 'POST',
        body: JSON.stringify({ notebook_id: nbId, files: filesPayload }),
      });
      if (batchRes.ok) {
        flashNotice(`Ingested ${filesPayload.length} file(s)`);
        await refreshNotebookData(nbId, false);
        return;
      }
      let okCount = 0;
      for (const f of filesPayload) {
        if (typeof f.content === 'string') {
          const r = await api.ingestSource(nbId, f.filename, f.content);
          if (r.ok) okCount++;
        }
      }
      flashNotice(`Ingested ${okCount}/${filesPayload.length} file(s)`);
      await refreshNotebookData(nbId, false);
    } finally {
      setUploadBusy(false);
    }
  };

  const handleImportShare = async () => {
    if (!shareUrl().trim()) return;
    const nbId = await ensureNotebookId();
    if (!nbId) return;
    const res = await api.safeJson<Record<string, unknown>>('/api/notebooks/import-share', {
      method: 'POST',
      body: JSON.stringify({ notebook_id: nbId, share_url: shareUrl().trim() }),
    });
    if (res.ok) {
      const gate = String(res.data.state ?? res.data.status ?? '');
      if (gate === 'auth_required' || gate === 'captcha_blocked') {
        setStatusMsg(`Import halted honestly (${gate}) — never bypassing auth/CAPTCHA`);
      } else {
        setShareUrl('');
        flashNotice('Imported URL / share into notebook');
        await refreshNotebookData(nbId, false);
      }
    } else {
      setStatusMsg(`Import (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleTranscribe = async () => {
    if (!audioPath().trim()) return;
    const nbId = await ensureNotebookId();
    if (!nbId) return;
    const res = await api.transcribeAudio(nbId, audioPath().trim());
    if (res.ok) {
      setAudioPath('');
      flashNotice('Audio transcribed & indexed');
      await refreshNotebookData(nbId, false);
    } else {
      setStatusMsg(`Transcribe (${res.error.code}): ${res.error.message}`);
    }
  };

  const handlePreviewSource = async (
    s: Record<string, unknown>,
    highlight?: { marker?: string; chunkIdx?: number; excerpt?: string },
  ) => {
    const sid = sourceIdOf(s);
    const title = String(s.title || s.safe_filename || s.filename || sid || 'source.txt');
    const nbId = activeNbId();
    let content = String(s.excerpt ?? s.preview ?? '');
    let mimeType = String(s.mime_type ?? s.mimeType ?? '');
    if (nbId && sid) {
      const res = await api.getNotebookSourceContent(nbId, sid);
      if (res.ok) {
        const trimmed = res.text.trim();
        if (trimmed.startsWith('{')) {
          try {
            const parsed = JSON.parse(trimmed) as Record<string, unknown>;
            content = typeof parsed.content === 'string' ? parsed.content : res.text;
          } catch {
            content = res.text;
          }
        } else {
          content = res.text;
        }
        if (res.contentType && !res.contentType.includes('application/json')) mimeType = res.contentType;
      }
    }
    const base = content || `Source "${title}"`;
    const finalContent =
      highlight && (highlight.excerpt || highlight.marker)
        ? `> [!IMPORTANT] Cited Excerpt — ${highlight.marker || sid}\n> ${(highlight.excerpt || base.slice(0, 320)).replace(/\r?\n/g, '\n> ')}\n\n---\n\n${base}`
        : base;
    openSourcePreview({
      id: sid,
      name: title,
      kind: highlight ? 'markdown' : undefined,
      mimeType,
      sizeBytes: typeof s.size_bytes === 'number' ? s.size_bytes : undefined,
      sha256: s.sha256 ? String(s.sha256) : undefined,
      content: finalContent,
    });
  };

  const jumpToCitation = async (rawCitation: string, fallbackExcerpt?: string, knownEvidence?: CitationEvidence) => {
    const trimmed = rawCitation.trim();
    const cleaned = trimmed.replace(/^\[|\]$/g, '').trim();
    const lookedUp = knownEvidence ?? inlineCitationLookup.get(cleaned) ?? inlineCitationLookup.get(trimmed);
    const targetRef = lookedUp?.sourceId || cleaned;
    const colon = targetRef.match(/^([A-Za-z0-9_.-]+):(\d+)$/);
    const parsedSourceId = colon ? colon[1] : targetRef;
    const parsedChunkIdx = colon ? Number.parseInt(colon[2], 10) : lookedUp?.chunkIdx;

    const srcList = sources();
    let matched = srcList.find((s) => sourceIdOf(s) === parsedSourceId || String(s.remote_id ?? '') === parsedSourceId);
    if (!matched && parsedSourceId.length >= 4) matched = srcList.find((s) => sourceIdOf(s).startsWith(parsedSourceId));
    if (!matched) {
      const idxMatch = cleaned.match(/^[SG]?0*(\d+)$/i);
      if (idxMatch) {
        const oneBased = Number.parseInt(idxMatch[1], 10);
        if (oneBased >= 1 && oneBased <= srcList.length) matched = srcList[oneBased - 1];
      }
    }
    if (matched) {
      await handlePreviewSource(matched, {
        marker: trimmed.startsWith('[') ? trimmed : `[${cleaned}]`,
        chunkIdx: parsedChunkIdx,
        excerpt: lookedUp?.excerpt || fallbackExcerpt,
      });
      return;
    }
    if (/^[SG]\d{2,4}$/i.test(cleaned)) {
      openCitationSource(cleaned);
      return;
    }
    openSourcePreview({
      id: cleaned || 'citation',
      name: `Citation ${trimmed || cleaned}`,
      kind: 'markdown',
      content: `> [!NOTE] Reference \`${trimmed || cleaned}\`\n> ${lookedUp?.excerpt || fallbackExcerpt || 'No matching source found in this notebook.'}`,
    });
  };

  const preprocessCitations = (rawMd: string, evidenceList?: CitationEvidence[]): string => {
    const srcList = sources();
    const evMap = new Map<string, CitationEvidence>();
    for (const ev of evidenceList ?? []) {
      evMap.set(ev.marker, ev);
      evMap.set(ev.marker.replace(/^\[|\]$/g, ''), ev);
    }
    return rawMd.replace(/\[([A-Za-z0-9_.-]{3,}):(\d+)\](?!\()/g, (full, sid: string, chunkStr: string) => {
      const srcIdx = srcList.findIndex((s) => sourceIdOf(s) === sid);
      const chipId = srcIdx >= 0 ? `S${String(srcIdx + 1).padStart(3, '0')}` : `S${String(inlineCitationLookup.size + 1).padStart(3, '0')}`;
      const ev = evMap.get(full) ?? evMap.get(`${sid}:${chunkStr}`);
      inlineCitationLookup.set(chipId, {
        marker: full,
        sourceId: sid,
        chunkIdx: Number.parseInt(chunkStr, 10),
        sourceTitle: ev?.sourceTitle,
        excerpt: ev?.excerpt,
      });
      return `[${chipId}]`;
    });
  };

  const executeGroundedAsk = async (
    queryText: string,
    preset?: 'explain' | 'verify' | 'summarize' | 'code',
  ): Promise<{ ok: boolean; answer: string }> => {
    const nbId = await ensureNotebookId();
    if (!nbId) return { ok: false, answer: 'No active notebook' };
    const activeIds = selectedSourceIds();
    if (sources().length > 0 && activeIds.length === 0) {
      flashNotice('Select at least one source checkbox to run grounded Q&A');
      return { ok: false, answer: 'No sources selected' };
    }
    setAskBusy(true);
    const res = await api.safeJson<Record<string, unknown>>('/api/notebooks/ask', {
      method: 'POST',
      body: JSON.stringify({
        notebook_id: nbId,
        query: queryText,
        prompt: queryText,
        effort: effort(),
        preset,
        source_ids: activeIds,
        sourceIds: activeIds,
      }),
    });
    setAskBusy(false);

    if (res.ok) {
      const inner = (asRecord(res.data.result) ?? res.data) as Record<string, unknown>;
      const turnRec = asRecord(inner.turn);
      const packRec = asRecord(inner.pack);
      const answer = String(inner.answer ?? inner.response_markdown ?? turnRec?.response_markdown ?? 'Grounded response ready.');
      const evidence: CitationEvidence[] = [];
      for (const item of Array.isArray(packRec?.evidence) ? packRec.evidence : []) {
        const rec = asRecord(item);
        if (!rec) continue;
        const sid = String(rec.source_id ?? '');
        const cidx = typeof rec.chunk_idx === 'number' ? rec.chunk_idx : undefined;
        const marker = String(rec.citation_marker ?? (sid ? `[${sid}:${cidx ?? 0}]` : ''));
        if (marker && sid) {
          const ev: CitationEvidence = {
            marker,
            sourceId: sid,
            chunkIdx: cidx,
            sourceTitle: rec.source_title ? String(rec.source_title) : undefined,
            excerpt: rec.excerpt ? String(rec.excerpt) : undefined,
          };
          evidence.push(ev);
          inlineCitationLookup.set(marker.replace(/^\[|\]$/g, ''), ev);
        }
      }
      const rawCit = Array.isArray(inner.citations) ? inner.citations : Array.isArray(turnRec?.citations) ? turnRec.citations : [];
      const citations = rawCit
        .map((c) => (typeof c === 'string' ? c : String(asRecord(c)?.marker ?? asRecord(c)?.citation_marker ?? asRecord(c)?.source_id ?? '')))
        .filter(Boolean);
      setQaHistory([
        ...qaHistory(),
        {
          q: preset ? `[${preset.toUpperCase()}] ${queryText}` : queryText,
          a: answer,
          citations: citations.length > 0 ? citations : extractInlineCitationMarkers(answer),
          evidence,
          groundedCount: activeIds.length,
        },
      ]);
      return { ok: true, answer };
    }
    const errText = `Error (${res.error.code}): ${res.error.message}`;
    setQaHistory([...qaHistory(), { q: queryText, a: errText, citations: [], groundedCount: activeIds.length }]);
    return { ok: false, answer: errText };
  };

  const handleAsk = async (preset?: 'explain' | 'verify' | 'summarize' | 'code') => {
    const presetPrompts: Record<'explain' | 'verify' | 'summarize' | 'code', string> = {
      explain: 'Explain the key concepts across the selected grounded sources with inline citations.',
      verify: 'Verify factual claims and cross-check consistency across the selected sources with citations.',
      summarize: 'Summarize the selected notebook sources into a concise grounded executive brief with citations.',
      code: 'Extract concrete implementation patterns and code examples grounded in the selected sources.',
    };
    const q = askPrompt().trim() || (preset ? presetPrompts[preset] : '');
    if (!q || askBusy()) return;
    setAskPrompt('');
    await executeGroundedAsk(q, preset);
  };

  const handleGenerateArtifact = async (kind: string, label: string) => {
    const nbId = await ensureNotebookId();
    if (!nbId || generatingKind()) return;
    const activeIds = selectedSourceIds();
    if (sources().length > 0 && activeIds.length === 0) {
      flashNotice('Select at least one source before generating an artifact');
      return;
    }
    setGeneratingKind(kind);
    const res = await api.safeJson<Record<string, unknown>>('/api/notebooks/artifacts/generate', {
      method: 'POST',
      body: JSON.stringify({
        notebook_id: nbId,
        kind,
        title: label,
        focus_prompt: artifactFocusPrompt().trim() || undefined,
        source_ids: activeIds,
        sourceIds: activeIds,
      }),
    });
    setGeneratingKind(null);
    if (res.ok && res.data.artifact) {
      const art = res.data.artifact as Record<string, unknown>;
      setArtifacts([art, ...artifacts()]);
      selectArtifactRecord(art);
      setMobilePane('studio');
      flashNotice(`Generated ${label}`);
    } else if (!res.ok) {
      setStatusMsg(`Artifact error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleDeleteArtifact = async (art: Record<string, unknown>) => {
    const nbId = activeNbId();
    const aid = String(art.artifact_id ?? art.id ?? '');
    if (!nbId || !aid) return;
    const res = await api.safeJson<Record<string, unknown>>('/api/notebooks/artifacts/delete', {
      method: 'POST',
      body: JSON.stringify({ notebook_id: nbId, artifact_id: aid }),
    });
    if (res.ok) {
      const next = artifacts().filter((a) => String(a.artifact_id ?? a.id ?? '') !== aid);
      setArtifacts(next);
      if (selectedArtifact() && String(selectedArtifact()!.artifact_id ?? selectedArtifact()!.id ?? '') === aid) {
        selectArtifactRecord(next[0] ?? null);
      }
      flashNotice('Deleted artifact');
    }
  };

  // Podcast Playback
  const speakPodcastTurn = (idx: number) => {
    const turns = activePodcastTurns();
    if (turns.length === 0 || idx < 0 || idx >= turns.length) {
      stopPodcastPlayback(false);
      return;
    }
    playbackToken += 1;
    const myToken = playbackToken;
    if (teleprompterTimer) clearTimeout(teleprompterTimer);
    if (ttsSupported) {
      try {
        window.speechSynthesis.cancel();
      } catch {
        // ignore
      }
    }
    setActivePodcastTurn(idx);
    setPodcastState('playing');
    const turn = turns[idx];
    const spoken = stripSpeechMarkers(maskText(turn.text, privacyMask()));
    const advanceVisual = () => {
      const ms = Math.max(1600, Math.min(7000, Math.round((Math.max(4, spoken.split(/\s+/).length) * 320) / audioRate())));
      teleprompterTimer = setTimeout(() => {
        if (myToken !== playbackToken) return;
        if (idx + 1 < turns.length) speakPodcastTurn(idx + 1);
        else setPodcastState('stopped');
      }, ms);
    };
    if (!ttsSupported || !spoken) {
      advanceVisual();
      return;
    }
    try {
      const utter = new SpeechSynthesisUtterance(spoken);
      utter.rate = audioRate();
      utter.pitch = turn.hostRole === 'A' ? 0.94 : 1.12;
      utter.onend = () => {
        if (myToken !== playbackToken) return;
        if (idx + 1 < turns.length) speakPodcastTurn(idx + 1);
        else setPodcastState('stopped');
      };
      utter.onerror = () => {
        if (myToken === playbackToken) advanceVisual();
      };
      window.speechSynthesis.speak(utter);
    } catch {
      advanceVisual();
    }
  };

  const handlePodcastPlayPause = () => {
    const turns = activePodcastTurns();
    if (turns.length === 0) return;
    if (podcastState() === 'playing') {
      playbackToken += 1;
      if (teleprompterTimer) clearTimeout(teleprompterTimer);
      if (ttsSupported) {
        try {
          window.speechSynthesis.pause();
        } catch {
          // ignore
        }
      }
      setPodcastState('paused');
      return;
    }
    speakPodcastTurn(activePodcastTurn() >= turns.length ? 0 : activePodcastTurn());
  };

  const handleJoinPodcast = async () => {
    const q = podcastJoinPrompt().trim();
    if (!q || podcastJoinBusy()) return;
    if (podcastState() === 'playing') handlePodcastPlayPause();
    const turns = activePodcastTurns();
    const turn = turns[Math.max(0, Math.min(turns.length - 1, activePodcastTurn()))];
    setPodcastJoinBusy(true);
    setPodcastJoinPrompt('');
    const res = await executeGroundedAsk(
      turn ? `Interrupting Audio Overview at Turn #${turn.index + 1} (${turn.speaker}): ${q}` : q,
    );
    setPodcastJoinBusy(false);
    setPodcastJoinReply({ turnNum: (turn?.index ?? 0) + 1, q, a: res.answer });
  };

  const openChatSettingsModal = async () => {
    const nbId = await ensureNotebookId();
    if (!nbId) return;
    setChatSettingsOpen(true);
    setChatSettingsError('');
    setChatSettingsLoading(true);
    const res = await api.safeJson<Record<string, unknown>>(`/api/notebooks/${encodeURIComponent(nbId)}/chat-settings`);
    setChatSettingsLoading(false);
    if (res.ok) {
      const cfg = (asRecord(res.data.settings) ?? res.data) as Record<string, unknown>;
      const m = String(cfg.mode ?? 'default');
      const l = String(cfg.length ?? 'default');
      setChatSettingsMode(m === 'learning' || m === 'custom' ? m : 'default');
      setChatSettingsLength(l === 'longer' || l === 'shorter' ? l : 'default');
      setChatSettingsPrompt(String(cfg.customPrompt ?? cfg.custom_prompt ?? ''));
    }
  };

  const saveChatSettingsModal = async () => {
    const nbId = activeNbId();
    if (!nbId || chatSettingsSaving()) return;
    const p = chatSettingsPrompt().trim();
    if (p.length > CHAT_SETTINGS_MAX_CHARS) {
      setChatSettingsError(`Custom prompt exceeds ${CHAT_SETTINGS_MAX_CHARS.toLocaleString()} characters.`);
      return;
    }
    setChatSettingsSaving(true);
    const res = await api.safeJson<Record<string, unknown>>(`/api/notebooks/${encodeURIComponent(nbId)}/chat-settings`, {
      method: 'PUT',
      body: JSON.stringify({ mode: chatSettingsMode(), length: chatSettingsLength(), customPrompt: p, custom_prompt: p }),
    });
    setChatSettingsSaving(false);
    if (res.ok) {
      setChatSettingsOpen(false);
      flashNotice('Saved Notebook Chat Settings');
    } else {
      setChatSettingsError(`Save failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const inspectQaSelection = () => {
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) return setSelectionMenu(null);
    const text = sel.toString().trim();
    if (text.length < 3) return setSelectionMenu(null);
    const range = sel.getRangeAt(0);
    if (qaStreamRef && !qaStreamRef.contains(range.commonAncestorContainer)) return setSelectionMenu(null);
    const rect = range.getBoundingClientRect();
    setSelectionMenu({
      text: text.slice(0, 1200),
      x: Math.max(12, Math.min(window.innerWidth - 280, rect.left + rect.width / 2 - 120)),
      y: Math.max(12, rect.top - 42),
    });
  };

  const artifactLabel = (kind: string, fallback: string): string => {
    if (!vi()) return fallback;
    switch (kind) {
      case 'audio_overview':
        return 'Tổng quan âm thanh';
      case 'mind_map':
        return 'Sơ đồ tư duy';
      case 'study_guide':
        return 'Hướng dẫn học';
      case 'briefing':
        return 'Bản tóm lược';
      case 'timeline':
        return 'Dòng thời gian';
      case 'faq':
        return 'Hỏi đáp FAQ';
      case 'quiz':
        return 'Trắc nghiệm';
      case 'flashcards':
        return 'Thẻ ghi nhớ';
      case 'data_table':
        return 'Bảng dữ liệu';
      case 'slide_deck':
        return 'Bộ Slide';
      case 'infographic':
        return 'Infographic';
      default:
        return fallback;
    }
  };

  const mindNodeColors = (depth: number, selected: boolean) => {
    if (depth === 0) {
      return {
        fill: 'var(--viz-2)',
        stroke: selected ? 'var(--viz-1)' : 'var(--accent-line)',
        text: 'var(--on-accent)',
        accentBar: 'var(--viz-1)',
      };
    }
    if (depth === 1) {
      return {
        fill: 'var(--surface-3)',
        stroke: selected ? 'var(--accent)' : 'var(--viz-2)',
        text: 'var(--text-1)',
        accentBar: 'var(--viz-2)',
      };
    }
    if (depth === 2) {
      return {
        fill: 'var(--surface-2)',
        stroke: selected ? 'var(--accent)' : 'var(--viz-3)',
        text: 'var(--text-1)',
        accentBar: 'var(--viz-3)',
      };
    }
    return {
      fill: 'var(--surface-2)',
      stroke: selected ? 'var(--accent)' : depth === 3 ? 'var(--viz-4)' : 'var(--viz-5)',
      text: 'var(--text-2)',
      accentBar: depth === 3 ? 'var(--viz-4)' : 'var(--viz-5)',
    };
  };

  return (
    <div data-testid="atelier-view" class="h-full flex flex-col overflow-hidden bg-[var(--bg)] text-[var(--text-1)]">
      {/* PR#1 52px Topbar */}
      <header class="topbar">
        <div class="flex items-center gap-2.5 min-w-0">
          <button
            type="button"
            class="btn btn--ghost btn--sm btn--icon md:hidden shrink-0"
            aria-label={vi() ? 'Mở thanh điều hướng' : 'Open navigation'}
            onClick={() => setSidebarOpen(true)}
          >
            <PanelLeft class="w-4 h-4" />
          </button>

          <h1 class="topbar__title m-0 shrink-0">Atelier</h1>

          <div class="vr hidden sm:block" />

          <Show
            when={!renamingNb()}
            fallback={
              <div class="flex items-center gap-1">
                <input
                  type="text"
                  class="input !h-[var(--h-sm)] !w-44 text-[12px]"
                  value={nbRenameInput()}
                  onInput={(e) => setNbRenameInput(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || e.keyCode === 229) return;
                    if (e.key === 'Enter') void handleRenameNotebook();
                    if (e.key === 'Escape') setRenamingNb(false);
                  }}
                />
                <button
                  type="button"
                  class="btn btn--ghost btn--sm btn--icon"
                  title={vi() ? 'Lưu tên' : 'Save name'}
                  onClick={() => void handleRenameNotebook()}
                >
                  <Check class="w-3.5 h-3.5" />
                </button>
              </div>
            }
          >
            <select
              data-testid="atelier-notebook-select"
              aria-label={vi() ? 'Sổ tay đang hoạt động' : 'Active Notebook'}
              class="select !h-[var(--h-sm)] !w-auto max-w-[190px] text-[12.5px] font-medium"
              value={activeNbId()}
              onChange={(e) => {
                const next = e.currentTarget.value;
                setActiveNbId(next);
                void refreshNotebookData(next, true);
              }}
            >
              <Show when={notebooks().length === 0}>
                <option value="">{vi() ? 'Chưa có sổ tay' : 'No notebooks yet'}</option>
              </Show>
              <For each={notebooks()}>
                {(nb) => <option value={nbIdOf(nb)}>{String(nb.title ?? nbIdOf(nb))}</option>}
              </For>
            </select>
          </Show>

          <button
            type="button"
            class="btn btn--primary btn--sm shrink-0"
            title={vi() ? 'Tạo sổ tay mới' : 'New notebook'}
            onClick={() => void handleCreateNb()}
          >
            <Plus class="w-3.5 h-3.5" />
            <span class="hidden sm:inline">{vi() ? 'Sổ tay mới' : 'New notebook'}</span>
          </button>

          <Show when={activeNbId()}>
            <button
              type="button"
              class="btn btn--ghost btn--sm btn--icon hidden sm:inline-flex"
              title={vi() ? 'Đổi tên sổ tay' : 'Rename notebook'}
              onClick={() => {
                setNbRenameInput(activeNotebookTitle());
                setRenamingNb(true);
              }}
            >
              <Edit3 class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              class="btn btn--ghost btn--sm btn--icon hidden sm:inline-flex"
              title={
                confirmDeleteNb()
                  ? vi()
                    ? 'Nhấn lại để xác nhận xóa'
                    : 'Click again to confirm delete'
                  : vi()
                    ? 'Xóa sổ tay'
                    : 'Delete notebook'
              }
              onClick={() => void handleDeleteNotebook()}
            >
              <Trash2 class="w-3.5 h-3.5" classList={{ 'text-[var(--danger)]': confirmDeleteNb() }} />
            </button>
          </Show>

          <span class="chip chip--mono hidden xl:inline-flex">
            {selectedSourceIds().length}/{sources().length} {vi() ? 'nguồn' : 'grounded'}
          </span>
        </div>

        {/* Responsive Pane Switcher (< lg) */}
        <div class="lg:hidden seg">
          {(
            [
              ['sources', vi() ? 'Nguồn' : 'Sources'],
              ['chat', vi() ? 'Hỏi đáp' : 'Chat'],
              ['studio', 'Studio'],
            ] as const
          ).map(([id, label]) => (
            <button
              type="button"
              class="seg__item"
              aria-pressed={mobilePane() === id}
              onClick={() => setMobilePane(id)}
            >
              {label}
            </button>
          ))}
        </div>

        <div class="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            class="btn btn--ghost btn--sm btn--icon"
            title={vi() ? 'Cài đặt trò chuyện sổ tay' : 'Notebook Chat Settings'}
            onClick={() => void openChatSettingsModal()}
          >
            <Sliders class="w-3.5 h-3.5" />
          </button>
          <CloudNotebookLmPill
            status={cloudStatus()}
            loading={cloudStatusLoading()}
            drawerOpen={cloudDrawerOpen()}
            onOpenDrawer={(tab) => {
              if (tab) setCloudDrawerTab(tab);
              setCloudDrawerOpen(true);
            }}
            onRefreshStatus={() => void refreshCloudStatus()}
          />
          <button
            type="button"
            class="btn btn--ghost btn--sm hidden md:inline-flex"
            onClick={() => setCommandPaletteOpen(true)}
          >
            <span>{vi() ? 'Lệnh' : 'Commands'}</span>
            <kbd class="kbd">Ctrl K</kbd>
          </button>
        </div>
      </header>

      <Show when={statusMsg()}>
        <div class="px-4 py-1.5 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex items-center justify-between text-[12px] text-[var(--text-2)] shrink-0">
          <span class="truncate">{statusMsg()}</span>
          <button
            type="button"
            class="btn btn--ghost btn--sm btn--icon !h-5 !w-5"
            onClick={() => setStatusMsg('')}
          >
            <X class="w-3 h-3" />
          </button>
        </div>
      </Show>

      {/* PR#1 3-Column NotebookLM++ Studio */}
      <div class="flex-1 min-h-0 flex overflow-hidden">
        {/* LEFT COLUMN: SOURCES (260px --surface-1) */}
        <aside
          data-testid="atelier-sources-col"
          class="w-full lg:w-[260px] shrink-0 lg:border-r border-[var(--line-1)] flex flex-col overflow-hidden bg-[var(--surface-1)]"
          classList={{ 'hidden lg:flex': mobilePane() !== 'sources', flex: mobilePane() === 'sources' }}
        >
          <div class="px-3.5 py-3 border-b border-[var(--line-1)] space-y-2.5 shrink-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-1.5">
                <span class="text-[12.5px] font-semibold text-[var(--text-1)]">{vi() ? 'Nguồn' : 'Sources'}</span>
                <span class="chip chip--mono">{sources().length}</span>
              </div>
              <div class="seg">
                {(
                  [
                    ['drop', vi() ? 'Tệp' : 'File'],
                    ['paste', vi() ? 'Dán' : 'Paste'],
                    ['url', 'URL'],
                  ] as const
                ).map(([id, label]) => (
                  <button
                    type="button"
                    class="seg__item !h-6 !px-2 !text-[11px]"
                    aria-pressed={sourceAddMode() === id}
                    onClick={() => setSourceAddMode(id)}
                  >
                    {label}
                  </button>
                ))}
              </div>
            </div>

            <Show when={sourceAddMode() === 'drop'}>
              <div
                onDragOver={(e) => {
                  e.preventDefault();
                  setIsDropActive(true);
                }}
                onDragLeave={() => setIsDropActive(false)}
                onDrop={(e) => {
                  e.preventDefault();
                  setIsDropActive(false);
                  void collectDroppedFiles(e.dataTransfer).then((entries) => handleBatchUploadEntries(entries));
                }}
                onClick={() => dropFileInputRef?.click()}
                class="rounded-[var(--r-3)] border border-dashed px-3 py-3 text-center cursor-pointer transition-colors"
                style={{
                  'border-color': isDropActive() ? 'var(--accent-line)' : 'var(--line-2)',
                  'background-color': isDropActive() ? 'var(--accent-soft)' : 'var(--surface-2)',
                }}
              >
                <Upload class="w-4 h-4 mx-auto mb-1 text-[var(--accent-text)]" />
                <div class="text-[12px] text-[var(--text-2)]">
                  {uploadBusy()
                    ? vi()
                      ? 'Đang lập chỉ mục tệp...'
                      : 'Indexing files...'
                    : vi()
                      ? 'Kéo thả tệp/thư mục hoặc nhấn'
                      : 'Drop files/folders or click'}
                </div>
                <input
                  ref={dropFileInputRef}
                  type="file"
                  multiple
                  class="hidden"
                  onChange={(e) => {
                    const files = e.currentTarget.files;
                    if (files && files.length > 0) {
                      const entries = Array.from(files).map((file) => ({ file, relativePath: file.name }));
                      void handleBatchUploadEntries(entries);
                      e.currentTarget.value = '';
                    }
                  }}
                />
              </div>
            </Show>

            <Show when={sourceAddMode() === 'paste'}>
              <div class="space-y-1.5">
                <input
                  type="text"
                  class="input !h-[var(--h-sm)] text-[12px]"
                  placeholder={vi() ? 'Tiêu đề (vd: ghi-chu.md)' : 'Title (e.g. notes.md)'}
                  value={newSourceName()}
                  onInput={(e) => setNewSourceName(e.currentTarget.value)}
                />
                <textarea
                  rows={3}
                  class="textarea !min-h-[68px] !py-1.5 !px-2.5 text-[12px]"
                  placeholder={vi() ? 'Dán nội dung nguồn...' : 'Paste source text...'}
                  value={newSourceText()}
                  onInput={(e) => setNewSourceText(e.currentTarget.value)}
                />
                <button
                  type="button"
                  class="btn btn--primary btn--sm btn--block"
                  disabled={!newSourceName().trim() || !newSourceText().trim()}
                  onClick={() => void handleIngest()}
                >
                  {vi() ? 'Thêm nguồn' : 'Add Source'}
                </button>
              </div>
            </Show>

            <Show when={sourceAddMode() === 'url'}>
              <div class="space-y-1.5">
                <div class="flex gap-1">
                  <input
                    type="text"
                    class="input !h-[var(--h-sm)] text-[12px] flex-1"
                    placeholder={vi() ? 'Liên kết Gemini share / URL...' : 'Public Gemini share / URL...'}
                    value={shareUrl()}
                    onInput={(e) => setShareUrl(e.currentTarget.value)}
                  />
                  <button type="button" class="btn btn--sm" onClick={() => void handleImportShare()}>
                    {vi() ? 'Nhập' : 'Import'}
                  </button>
                </div>
                <div class="flex gap-1">
                  <input
                    type="text"
                    class="input !h-[var(--h-sm)] text-[12px] flex-1"
                    placeholder={vi() ? 'Đường dẫn âm thanh (Whisper)...' : 'Local audio path (Whisper)...'}
                    value={audioPath()}
                    onInput={(e) => setAudioPath(e.currentTarget.value)}
                  />
                  <button
                    type="button"
                    class="btn btn--sm btn--icon"
                    title={vi() ? 'Chuyển giọng nói thành văn bản' : 'Transcribe audio'}
                    onClick={() => void handleTranscribe()}
                  >
                    <Mic class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            </Show>

            <Show when={sources().length > 0}>
              <div class="flex items-center justify-between text-[11px] text-[var(--text-3)] pt-0.5">
                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    class="bg-transparent border-none p-0 text-inherit hover:text-[var(--text-1)] cursor-pointer"
                    onClick={() => setSelectedSourceIds(sources().map(sourceIdOf).filter(Boolean))}
                  >
                    {vi() ? 'Tất cả' : 'All'}
                  </button>
                  <button
                    type="button"
                    class="bg-transparent border-none p-0 text-inherit hover:text-[var(--text-1)] cursor-pointer"
                    onClick={() => setSelectedSourceIds([])}
                  >
                    {vi() ? 'Bỏ chọn' : 'None'}
                  </button>
                </div>
                <button
                  type="button"
                  class="bg-transparent border-none p-0 text-inherit hover:text-[var(--text-1)] cursor-pointer inline-flex items-center gap-1"
                  onClick={() => activeNbId() && void refreshNotebookData(activeNbId(), false)}
                >
                  <RefreshCw class="w-3 h-3" />
                  <span>{vi() ? 'Đồng bộ' : 'Sync'}</span>
                </button>
              </div>
            </Show>
          </div>

          {/* Grounded Source Checkbox List */}
          <div class="flex-1 min-h-0 overflow-y-auto px-2.5 py-2 space-y-1">
            <Show
              when={sources().length > 0}
              fallback={
                <div class="py-10 px-3 text-center space-y-2">
                  <div class="empty__icon mx-auto !w-9 !h-9">
                    <FileText class="w-4 h-4" />
                  </div>
                  <div class="text-[12px] text-[var(--text-3)]">
                    {vi()
                      ? 'Thêm tệp, dán ghi chú hoặc nhập URL để làm nền tảng cho sổ tay.'
                      : 'Add files, paste notes, or import a URL to ground your notebook.'}
                  </div>
                </div>
              }
            >
              <For each={sources()}>
                {(s) => {
                  const sid = () => sourceIdOf(s);
                  const title = () => String(s.title || s.safe_filename || s.filename || sid());
                  const checked = () => selectedSourceSet().has(sid());
                  return (
                    <div
                      class="py-2 px-2 rounded-[var(--r-2)] flex items-center gap-2 group transition-colors border border-transparent hover:bg-[var(--surface-3)]"
                      classList={{
                        'bg-[var(--surface-2)] !border-[var(--line-1)]': checked(),
                      }}
                    >
                      <input
                        type="checkbox"
                        aria-label={`Ground with ${title()}`}
                        checked={checked()}
                        onChange={() => toggleSourceSelection(sid())}
                        class="shrink-0 cursor-pointer accent-[var(--accent)]"
                      />
                      <button
                        type="button"
                        onClick={() => void handlePreviewSource(s)}
                        class="flex-1 min-w-0 text-left bg-transparent border-none p-0 cursor-pointer"
                        title={vi() ? 'Xem trước nguồn' : 'Preview source'}
                      >
                        <div class="text-[12.5px] font-medium text-[var(--text-1)] truncate">
                          {maskText(title(), privacyMask())}
                        </div>
                        <div class="text-[11px] font-mono text-[var(--text-3)] truncate">
                          {String(s.source_kind ?? s.kind ?? 'document')}
                        </div>
                      </button>
                      <button
                        type="button"
                        class="btn btn--ghost btn--sm btn--icon !h-6 !w-6 opacity-70 group-hover:opacity-100"
                        title={vi() ? 'Xem trước nguồn' : 'Preview source'}
                        onClick={() => void handlePreviewSource(s)}
                      >
                        <Eye class="w-3.5 h-3.5" />
                      </button>
                      <button
                        type="button"
                        class="btn btn--ghost btn--sm btn--icon !h-6 !w-6 opacity-70 group-hover:opacity-100"
                        title={vi() ? 'Xóa nguồn' : 'Delete source'}
                        onClick={() =>
                          activeNbId() &&
                          void api.deleteSource(activeNbId(), sid()).then(() => refreshNotebookData(activeNbId(), false))
                        }
                      >
                        <Trash2 class="w-3 h-3" />
                      </button>
                    </div>
                  );
                }}
              </For>
            </Show>
          </div>

          <div class="p-3 border-t border-[var(--line-1)] shrink-0">
            <button
              type="button"
              data-testid="atelier-open-cloud-drawer-btn"
              class="btn btn--block text-[12.5px]"
              onClick={() => {
                setCloudDrawerTab('sync');
                setCloudDrawerOpen(true);
              }}
            >
              <Cloud class="w-3.5 h-3.5 text-[var(--accent-text)]" />
              <span>Cloud NotebookLM</span>
            </button>
          </div>
        </aside>

        {/* CENTER COLUMN: GROUNDED CHAT & PR#1 COMPOSER */}
        <main
          data-testid="atelier-chat-col"
          class="flex-1 min-w-0 flex flex-col overflow-hidden bg-[var(--bg)]"
          classList={{ 'hidden lg:flex': mobilePane() !== 'chat', flex: mobilePane() === 'chat' }}
        >
          <div
            ref={qaStreamRef}
            onMouseUp={inspectQaSelection}
            class="flex-1 min-h-0 overflow-y-auto px-6 py-6"
          >
            <div class="max-w-[760px] mx-auto space-y-6">
              <Show
                when={qaHistory().length > 0}
                fallback={
                  <div class="py-16 text-center space-y-5">
                    <div class="empty__icon mx-auto">
                      <BookOpen class="w-5 h-5 text-[var(--accent-text)]" />
                    </div>
                    <div class="space-y-1.5">
                      <h2 class="text-[18px] font-semibold tracking-tight text-[var(--text-1)] m-0">
                        {vi() ? 'Hỏi đáp có căn cứ theo nguồn' : 'Grounded Notebook Chat'}
                      </h2>
                      <p class="text-[13px] text-[var(--text-3)] m-0 max-w-[480px] mx-auto">
                        {vi()
                          ? 'Đặt câu hỏi bám sát các nguồn đã chọn với trích dẫn '
                          : 'Ask questions grounded strictly in your checked sources with clickable '}
                        <code class="font-mono text-[var(--accent-text)]">[S###]</code>
                        {vi() ? ' có thể nhấp xem trực tiếp.' : ' citations.'}
                      </p>
                    </div>
                    <div class="flex flex-wrap justify-center gap-2 pt-1">
                      {(
                        [
                          ['summarize', vi() ? 'Tóm tắt nguồn' : 'Summarize sources'],
                          ['explain', vi() ? 'Giải thích khái niệm chính' : 'Explain key concepts'],
                          ['verify', vi() ? 'Kiểm chứng luận điểm' : 'Verify claims'],
                          ['code', vi() ? 'Trích xuất mẫu mã nguồn' : 'Extract code patterns'],
                        ] as const
                      ).map(([preset, label]) => (
                        <button
                          type="button"
                          class="btn"
                          disabled={askBusy()}
                          onClick={() => void handleAsk(preset)}
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>
                }
              >
                <For each={qaHistory()}>
                  {(turn) => {
                    const renderedHtml = createMemo(() =>
                      renderRichMarkdown(maskText(preprocessCitations(turn.a, turn.evidence), privacyMask())),
                    );
                    return (
                      <div class="space-y-3.5 pb-6 border-b border-[var(--line-1)] last:border-b-0">
                        {/* User Prompt Pill */}
                        <div class="flex justify-end">
                          <div class="max-w-[85%] rounded-[var(--r-3)] px-4 py-2.5 bg-[var(--surface-2)] border border-[var(--line-1)] text-[var(--text-1)] text-[14px] leading-relaxed shadow-[inset_0_1px_0_var(--highlight)]">
                            {maskText(turn.q, privacyMask())}
                          </div>
                        </div>

                        {/* Editorial Grounded Assistant Response */}
                        <div
                          class="om-prose"
                          innerHTML={renderedHtml()}
                          onClick={(e) =>
                            handleRichMarkdownClick(e, {
                              onCitationClick: (cid) => void jumpToCitation(cid),
                              onNotify: flashNotice,
                            })
                          }
                        />

                        {/* Citation Chips & Quote + BTW Action */}
                        <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
                          <div class="flex flex-wrap items-center gap-1.5">
                            <Show when={typeof turn.groundedCount === 'number'}>
                              <span class="chip chip--mono">
                                {turn.groundedCount} {vi() ? 'nguồn' : 'sources'}
                              </span>
                            </Show>
                            <For each={turn.citations.slice(0, 8)}>
                              {(cit) => (
                                <button
                                  type="button"
                                  class="chip chip--mono chip--accent cursor-pointer hover:brightness-110 transition"
                                  onClick={() => void jumpToCitation(cit)}
                                >
                                  {cit}
                                </button>
                              )}
                            </For>
                          </div>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm"
                            onClick={() =>
                              openQuoteBtw({
                                text: turn.a.slice(0, 800),
                                sourceLabel: activeNotebookTitle(),
                                surface: 'notebook',
                                notebookId: activeNbId(),
                              })
                            }
                          >
                            <MessageSquareQuote class="w-3.5 h-3.5" />
                            <span>{vi() ? 'Trích dẫn & BTW' : 'Quote & BTW'}</span>
                          </button>
                        </div>
                      </div>
                    );
                  }}
                </For>
              </Show>
            </div>
          </div>

          {/* PR#1 Composer with Warm Amber Focus Halo */}
          <div class="px-6 pb-5 pt-2 shrink-0">
            <div class="max-w-[760px] mx-auto composer">
              <div class="px-3.5 pt-3 pb-2">
                <textarea
                  ref={askInputRef}
                  data-testid="atelier-ask-input"
                  rows={2}
                  class="w-full bg-transparent border-none outline-none resize-none text-[14px] leading-relaxed text-[var(--text-1)] placeholder:text-[var(--text-3)]"
                  placeholder={
                    vi()
                      ? 'Hỏi trên các nguồn đã chọn... (Enter để gửi, Shift+Enter xuống dòng)'
                      : 'Ask across your grounded sources... (Enter to send, Shift+Enter for newline)'
                  }
                  value={askPrompt()}
                  onInput={(e) => setAskPrompt(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || e.keyCode === 229) return;
                    if (e.key === 'Enter' && !e.shiftKey) {
                      e.preventDefault();
                      void handleAsk();
                    }
                  }}
                />
              </div>
              <div class="composer__footer">
                <div class="flex items-center gap-2 text-[12px] text-[var(--text-3)]">
                  <select
                    aria-label={vi() ? 'Mức độ suy luận' : 'Reasoning effort'}
                    class="select !h-[var(--h-sm)] !w-auto text-[12px]"
                    value={effort()}
                    onChange={(e) => setEffort(e.currentTarget.value as EffortLevel)}
                  >
                    <option value="low">Low</option>
                    <option value="medium">Medium</option>
                    <option value="high">High</option>
                    <option value="xhigh">X-High</option>
                    <option value="max">Max</option>
                  </select>
                  <span class="chip chip--mono">
                    {selectedSourceIds().length} {vi() ? 'nguồn' : 'sources'}
                  </span>
                </div>
                <button
                  type="button"
                  data-testid="atelier-ask-send"
                  class="btn btn--primary btn--sm"
                  disabled={askBusy() || !askPrompt().trim()}
                  onClick={() => void handleAsk()}
                >
                  <Send class="w-3.5 h-3.5" />
                  <span>{askBusy() ? (vi() ? 'Đang suy luận...' : 'Thinking...') : vi() ? 'Hỏi' : 'Ask'}</span>
                </button>
              </div>
            </div>
          </div>
        </main>

        {/* RIGHT COLUMN: PR#1 340px STUDIO PANEL (11 ARTIFACTS) */}
        <aside
          data-testid="atelier-studio-col"
          class={`panel w-full shrink-0 overflow-hidden ${
            studioExpanded() ? 'lg:w-[540px]' : 'lg:w-[340px]'
          }`}
          classList={{ 'hidden lg:flex': mobilePane() !== 'studio', flex: mobilePane() === 'studio' }}
        >
          {/* Studio Generator Header + 11 Artifact Controls */}
          <div class="panel__section !py-3 !px-4 shrink-0">
            <div class="flex items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <span class="text-[13px] font-semibold text-[var(--text-1)]">Studio</span>
                <span class="chip chip--mono">11</span>
              </div>
              <button
                type="button"
                class="btn btn--ghost btn--sm btn--icon hidden lg:inline-flex"
                title={
                  studioExpanded()
                    ? vi()
                      ? 'Thu gọn khung xem Studio'
                      : 'Restore width'
                    : vi()
                      ? 'Mở rộng khung xem Studio'
                      : 'Expand Studio viewer'
                }
                onClick={() => setStudioExpanded((v) => !v)}
              >
                <Show when={studioExpanded()} fallback={<Maximize2 class="w-3.5 h-3.5" />}>
                  <Minimize2 class="w-3.5 h-3.5" />
                </Show>
              </button>
            </div>

            <input
              type="text"
              class="input !h-[var(--h-sm)] text-[12px]"
              placeholder={
                vi()
                  ? 'Gợi ý trọng tâm tùy chọn cho trình tạo học liệu...'
                  : 'Optional focus prompt for generator...'
              }
              value={artifactFocusPrompt()}
              onInput={(e) => setArtifactFocusPrompt(e.currentTarget.value)}
            />

            {/* 11 Studio Artifact Generators */}
            <div data-testid="atelier-studio-pills" class="flex flex-wrap gap-1.5">
              <For each={ARTIFACT_KINDS}>
                {(item) => {
                  const isGen = () => generatingKind() === item.kind;
                  return (
                    <button
                      type="button"
                      data-testid={`atelier-gen-${item.kind}`}
                      disabled={generatingKind() !== null}
                      onClick={() => void handleGenerateArtifact(item.kind, item.label)}
                      class={isGen() ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                    >
                      {isGen() ? (vi() ? 'Đang tạo…' : 'Generating…') : artifactLabel(item.kind, item.label)}
                    </button>
                  );
                }}
              </For>
            </div>
          </div>

          {/* Generated Artifacts Strip */}
          <Show when={artifacts().length > 0}>
            <div class="px-3.5 py-2 border-b border-[var(--line-1)] flex items-center gap-1.5 overflow-x-auto shrink-0 bg-[var(--surface-1)]">
              <For each={artifacts()}>
                {(art) => {
                  const aid = () => String(art.artifact_id ?? art.id ?? '');
                  const active = () =>
                    selectedArtifact() && String(selectedArtifact()!.artifact_id ?? selectedArtifact()!.id ?? '') === aid();
                  return (
                    <button
                      type="button"
                      onClick={() => selectArtifactRecord(art)}
                      class={active() ? 'chip chip--accent cursor-pointer' : 'chip cursor-pointer hover:text-[var(--text-1)]'}
                    >
                      {String(art.title ?? art.kind ?? 'Artifact')}
                    </button>
                  );
                }}
              </For>
            </div>
          </Show>

          {/* Artifact Viewer */}
          <div class="flex-1 min-h-0 overflow-y-auto px-4 py-4">
            <Show
              when={selectedArtifact()}
              fallback={
                <div class="card card--pad py-10 text-center space-y-2.5">
                  <div class="empty__icon mx-auto !w-10 !h-10">
                    <FileText class="w-4 h-4 text-[var(--accent-text)]" />
                  </div>
                  <p class="m-0 text-[12.5px] text-[var(--text-3)]">
                    {vi()
                      ? 'Chọn một trong 11 công cụ Studio ở trên để tạo học liệu từ nguồn của bạn.'
                      : 'Pick any of the 11 Studio generators above to create study artifacts from your sources.'}
                  </p>
                </div>
              }
            >
              {(art) => {
                const kind = () => selectedArtifactKind();
                const audioUrl = () => resolveAudioUrl(art());
                return (
                  <div class="card">
                    {/* Artifact Card Header */}
                    <div class="card__header">
                      <div class="min-w-0">
                        <div class="card__title truncate">{String(art().title ?? kind())}</div>
                        <div class="mt-0.5 flex items-center gap-1.5">
                          <span class="chip chip--mono chip--accent">{kind()}</span>
                        </div>
                      </div>
                      <div class="flex items-center gap-1 shrink-0">
                        <button
                          type="button"
                          class="btn btn--ghost btn--sm btn--icon"
                          title={vi() ? 'Xuất Markdown' : 'Export Markdown'}
                          onClick={() => {
                            const md = String(art().content_markdown ?? art().body ?? art().content ?? JSON.stringify(art(), null, 2));
                            downloadTextFile(`${kind()}.md`, maskText(md, privacyMask()), 'text/markdown;charset=utf-8');
                            flashNotice(`Exported ${kind()}.md`);
                          }}
                        >
                          <Download class="w-3.5 h-3.5" />
                        </button>
                        <button
                          type="button"
                          class="btn btn--ghost btn--sm btn--icon"
                          title={vi() ? 'Xóa học liệu' : 'Delete artifact'}
                          onClick={() => void handleDeleteArtifact(art())}
                        >
                          <Trash2 class="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>

                    <div class="card__body space-y-4">
                      {/* 1. INTERACTIVE SVG MIND MAP (PR#1 --viz-1..5 Warm Amber Ramp) */}
                      <Show when={kind() === 'mind_map'}>
                        <div class="space-y-3">
                          <div class="flex items-center justify-between gap-2">
                            <div class="flex items-center gap-1">
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm btn--icon"
                                title={vi() ? 'Thu nhỏ' : 'Zoom out'}
                                onClick={() => setMindZoom((z) => Math.max(0.5, Number((z - 0.15).toFixed(2))))}
                              >
                                <ZoomOut class="w-3.5 h-3.5" />
                              </button>
                              <span class="chip chip--mono">{Math.round(mindZoom() * 100)}%</span>
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm btn--icon"
                                title={vi() ? 'Phóng to' : 'Zoom in'}
                                onClick={() => setMindZoom((z) => Math.min(2, Number((z + 0.15).toFixed(2))))}
                              >
                                <ZoomIn class="w-3.5 h-3.5" />
                              </button>
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm btn--icon"
                                title={vi() ? 'Đặt lại góc nhìn' : 'Reset view'}
                                onClick={() => {
                                  setMindZoom(1);
                                  setCollapsedMindNodes([]);
                                }}
                              >
                                <RotateCcw class="w-3.5 h-3.5" />
                              </button>
                            </div>
                            <button type="button" class="btn btn--ghost btn--sm" onClick={() => setMindRawMode((v) => !v)}>
                              {mindRawMode() ? (vi() ? 'Đồ thị' : 'Graph') : 'Markdown'}
                            </button>
                          </div>

                          <Show
                            when={!mindRawMode() && mindMapLayout()}
                            fallback={
                              <div
                                class="om-prose text-[13px]"
                                innerHTML={renderRichMarkdown(maskText(String(art().content_markdown ?? art().content ?? ''), privacyMask()))}
                              />
                            }
                          >
                            {(layout) => (
                              <div class="space-y-3">
                                <div class="overflow-auto rounded-[var(--r-2)] border border-[var(--line-1)] bg-[var(--code-bg)] max-h-[380px]">
                                  <svg
                                    width={layout().width * mindZoom()}
                                    height={layout().height * mindZoom()}
                                    viewBox={`0 0 ${layout().width} ${layout().height}`}
                                    role="img"
                                    aria-label={vi() ? 'Sơ đồ tư duy tương tác' : 'Interactive Mind Map'}
                                  >
                                    <For each={layout().edges}>
                                      {(edge) => {
                                        const mx = (edge.x1 + edge.x2) / 2;
                                        const isRootEdge = edge.id.startsWith('root->');
                                        return (
                                          <path
                                            d={`M ${edge.x1} ${edge.y1} C ${mx} ${edge.y1}, ${mx} ${edge.y2}, ${edge.x2} ${edge.y2}`}
                                            fill="none"
                                            stroke={isRootEdge ? 'var(--viz-2)' : 'var(--viz-5)'}
                                            stroke-opacity={isRootEdge ? '0.8' : '0.65'}
                                            stroke-width={isRootEdge ? '1.75' : '1.3'}
                                          />
                                        );
                                      }}
                                    </For>
                                    <For each={layout().nodes}>
                                      {(item) => {
                                        const selected = () => selectedMindNodeId() === item.node.id;
                                        const palette = () => mindNodeColors(item.depth, selected());
                                        return (
                                          <g
                                            class="cursor-pointer"
                                            onClick={() => setSelectedMindNodeId(item.node.id)}
                                            onDblClick={() => {
                                              if (item.hasChildren) {
                                                const cur = collapsedMindNodes();
                                                setCollapsedMindNodes(
                                                  cur.includes(item.node.id)
                                                    ? cur.filter((x) => x !== item.node.id)
                                                    : [...cur, item.node.id],
                                                );
                                              }
                                            }}
                                          >
                                            <rect
                                              x={item.x}
                                              y={item.y}
                                              width={item.w}
                                              height={item.h}
                                              rx="7"
                                              fill={palette().fill}
                                              stroke={palette().stroke}
                                              stroke-width={selected() ? '2' : '1'}
                                            />
                                            <Show when={item.depth > 0}>
                                              <rect
                                                x={item.x + 1}
                                                y={item.y + 5}
                                                width="3"
                                                height={item.h - 10}
                                                rx="1.5"
                                                fill={palette().accentBar}
                                              />
                                            </Show>
                                            <text
                                              x={item.x + (item.depth > 0 ? 11 : 10)}
                                              y={item.y + 21}
                                              font-size="11.5"
                                              font-weight={item.depth === 0 ? '600' : '500'}
                                              fill={palette().text}
                                            >
                                              {truncateSvg(item.node.label)}
                                            </text>
                                            <Show when={item.hasChildren}>
                                              <circle
                                                cx={item.x + item.w - 11}
                                                cy={item.y + item.h / 2}
                                                r="7"
                                                fill={item.depth === 0 ? 'rgba(0,0,0,0.22)' : 'var(--surface-4)'}
                                                onClick={(e) => {
                                                  e.stopPropagation();
                                                  const cur = collapsedMindNodes();
                                                  setCollapsedMindNodes(
                                                    cur.includes(item.node.id)
                                                      ? cur.filter((x) => x !== item.node.id)
                                                      : [...cur, item.node.id],
                                                  );
                                                }}
                                              />
                                              <text
                                                x={item.x + item.w - 11}
                                                y={item.y + item.h / 2 + 3.5}
                                                font-size="10"
                                                text-anchor="middle"
                                                fill={item.depth === 0 ? 'var(--on-accent)' : 'var(--text-1)'}
                                              >
                                                {item.isCollapsed ? `+${item.childCount}` : '−'}
                                              </text>
                                            </Show>
                                          </g>
                                        );
                                      }}
                                    </For>
                                  </svg>
                                </div>
                                <Show when={selectedMindNode()}>
                                  {(node) => (
                                    <div class="pt-2 border-t border-[var(--line-1)] flex items-center justify-between gap-2 text-[12.5px]">
                                      <span class="truncate font-medium text-[var(--text-1)]">{node().label}</span>
                                      <button
                                        type="button"
                                        class="btn btn--primary btn--sm shrink-0"
                                        onClick={() => {
                                          setAskPrompt(`Explain "${node().label}" using the grounded sources with citations.`);
                                          setMobilePane('chat');
                                          askInputRef?.focus();
                                        }}
                                      >
                                        {vi() ? 'Hỏi nhánh này' : 'Ask topic'}
                                      </button>
                                    </div>
                                  )}
                                </Show>
                              </div>
                            )}
                          </Show>
                        </div>
                      </Show>

                      {/* 2. GRADED MCQ QUIZ */}
                      <Show when={kind() === 'quiz'}>
                        <div class="space-y-4">
                          <div class="flex items-center justify-between gap-2">
                            <span class="status status--accent font-mono tabular-nums">
                              {vi() ? 'Điểm' : 'Score'}: {quizScore().correct}/{quizScore().total} ({quizScore().pct}%)
                            </span>
                            <button type="button" class="btn btn--ghost btn--sm" onClick={() => setQuizAnswers({})}>
                              {vi() ? 'Làm lại' : 'Reset'}
                            </button>
                          </div>
                          <Show
                            when={activeQuizQuestions().length > 0}
                            fallback={
                              <div
                                class="om-prose text-[13px]"
                                innerHTML={renderRichMarkdown(maskText(String(art().content_markdown ?? art().content ?? ''), privacyMask()))}
                              />
                            }
                          >
                            <div class="divide-y divide-[var(--line-1)]">
                              <For each={activeQuizQuestions()}>
                                {(q) => {
                                  const picked = () => quizAnswers()[q.id];
                                  const answered = () => typeof picked() === 'number';
                                  return (
                                    <div class="py-3.5 first:pt-0 space-y-2.5">
                                      <div class="text-[13px] font-medium leading-snug text-[var(--text-1)]">
                                        {q.number}. {q.question}
                                      </div>
                                      <div class="space-y-1.5">
                                        <For each={q.options}>
                                          {(opt, idx) => {
                                            const isPicked = () => picked() === idx();
                                            const isCorrect = () => idx() === q.correctIndex;
                                            const borderColor = () => {
                                              if (!answered()) return 'var(--line-2)';
                                              if (isCorrect()) return 'var(--ok-line)';
                                              if (isPicked() && !isCorrect()) return 'var(--danger-line)';
                                              return 'var(--line-1)';
                                            };
                                            const bgColor = () => {
                                              if (!answered()) return 'var(--surface-1)';
                                              if (isCorrect()) return 'var(--ok-soft)';
                                              if (isPicked() && !isCorrect()) return 'var(--danger-soft)';
                                              return 'transparent';
                                            };
                                            return (
                                              <button
                                                type="button"
                                                onClick={() => setQuizAnswers({ ...quizAnswers(), [q.id]: idx() })}
                                                class="w-full text-left px-3 py-2 rounded-[var(--r-2)] border text-[12.5px] text-[var(--text-1)] hover:bg-[var(--surface-3)] cursor-pointer flex items-start gap-2 transition-colors"
                                                style={{ 'border-color': borderColor(), 'background-color': bgColor() }}
                                              >
                                                <span class="font-mono text-[11.5px] text-[var(--text-3)] shrink-0">
                                                  {OPTION_LETTERS[idx()] ?? idx() + 1}.
                                                </span>
                                                <span class="flex-1">{opt}</span>
                                              </button>
                                            );
                                          }}
                                        </For>
                                      </div>
                                      <Show when={answered()}>
                                        <div class="text-[12px] text-[var(--text-2)] pt-1 flex items-start gap-2">
                                          <span class={picked() === q.correctIndex ? 'status status--ok shrink-0' : 'status status--danger shrink-0'}>
                                            {picked() === q.correctIndex
                                              ? vi()
                                                ? 'Chính xác'
                                                : 'Correct'
                                              : vi()
                                                ? 'Chưa đúng'
                                                : 'Incorrect'}
                                          </span>
                                          <span>{q.explanation}</span>
                                        </div>
                                      </Show>
                                    </div>
                                  );
                                }}
                              </For>
                            </div>
                          </Show>
                        </div>
                      </Show>

                      {/* 3. CLICKABLE FLASHCARDS */}
                      <Show when={kind() === 'flashcards'}>
                        <div class="space-y-3">
                          <div class="flex items-center justify-between gap-2">
                            <span class="chip chip--mono">
                              {vi() ? 'Thẻ' : 'Card'} {orderedFlashcards().length > 0 ? flashcardIdx() + 1 : 0}/{orderedFlashcards().length} ·{' '}
                              {vi() ? 'Thuộc' : 'Mastered'} {masteredFlashcards()}
                            </span>
                            <button
                              type="button"
                              class="btn btn--ghost btn--sm"
                              onClick={() => {
                                const arr = Array.from({ length: activeCards().length }, (_, i) => i);
                                for (let i = arr.length - 1; i > 0; i--) {
                                  const j = Math.floor(Math.random() * (i + 1));
                                  [arr[i], arr[j]] = [arr[j], arr[i]];
                                }
                                setFlashcardOrder(arr);
                                setFlashcardIdx(0);
                                setFlashcardFlip(false);
                              }}
                            >
                              <Shuffle class="w-3 h-3" />
                              <span>{vi() ? 'Trộn' : 'Shuffle'}</span>
                            </button>
                          </div>

                          <Show when={orderedFlashcards().length > 0}>
                            <div class="meter">
                              <div
                                class="meter__fill meter__fill--accent"
                                style={{
                                  width: `${Math.round((masteredFlashcards() / Math.max(1, orderedFlashcards().length)) * 100)}%`,
                                }}
                              />
                            </div>
                          </Show>

                          <Show when={currentFlashcard()}>
                            {(card) => (
                              <div class="space-y-3">
                                <button
                                  type="button"
                                  data-testid="atelier-flashcard-surface"
                                  onClick={() => setFlashcardFlip((v) => !v)}
                                  class="card card--interactive w-full min-h-[168px] p-5 text-left cursor-pointer flex flex-col justify-between gap-3"
                                  style={{ 'background-color': 'var(--surface-3)' }}
                                >
                                  <span class="chip chip--accent self-start font-mono uppercase">
                                    {flashcardFlip()
                                      ? vi()
                                        ? 'Đáp án · Nhấn để lật'
                                        : 'Answer · Click to flip'
                                      : vi()
                                        ? 'Câu hỏi · Nhấn để lật'
                                        : 'Question · Click to flip'}
                                  </span>
                                  <div class="text-[14px] leading-relaxed text-[var(--text-1)]">
                                    {flashcardFlip() ? card().a : card().q}
                                  </div>
                                  <Show when={card().hint && !flashcardFlip()}>
                                    <div class="text-[12px] text-[var(--text-3)]">
                                      {showCardHint()
                                        ? `${vi() ? 'Gợi ý' : 'Hint'}: ${card().hint}`
                                        : vi()
                                          ? 'Có gợi ý'
                                          : 'Hint available'}
                                    </div>
                                  </Show>
                                </button>

                                <div class="flex items-center justify-between gap-2">
                                  <button
                                    type="button"
                                    class="btn btn--sm"
                                    disabled={flashcardIdx() <= 0}
                                    onClick={() => {
                                      setFlashcardIdx((i) => Math.max(0, i - 1));
                                      setFlashcardFlip(false);
                                      setShowCardHint(false);
                                    }}
                                  >
                                    <ChevronLeft class="w-3.5 h-3.5" />
                                    <span>{vi() ? 'Trước' : 'Prev'}</span>
                                  </button>
                                  <Show when={card().hint && !flashcardFlip()}>
                                    <button
                                      type="button"
                                      class="btn btn--ghost btn--sm"
                                      onClick={() => setShowCardHint((v) => !v)}
                                    >
                                      {showCardHint()
                                        ? vi()
                                          ? 'Ẩn gợi ý'
                                          : 'Hide Hint'
                                        : vi()
                                          ? 'Xem gợi ý'
                                          : 'Show Hint'}
                                    </button>
                                  </Show>
                                  <button
                                    type="button"
                                    class="btn btn--sm"
                                    disabled={flashcardIdx() >= orderedFlashcards().length - 1}
                                    onClick={() => {
                                      setFlashcardIdx((i) => Math.min(orderedFlashcards().length - 1, i + 1));
                                      setFlashcardFlip(false);
                                      setShowCardHint(false);
                                    }}
                                  >
                                    <span>{vi() ? 'Tiếp' : 'Next'}</span>
                                    <ChevronRight class="w-3.5 h-3.5" />
                                  </button>
                                </div>

                                <Show when={flashcardFlip()}>
                                  <div class="grid grid-cols-4 gap-1.5 pt-1">
                                    {(['again', 'hard', 'good', 'easy'] as const).map((rating) => (
                                      <button
                                        type="button"
                                        class={rating === 'good' || rating === 'easy' ? 'btn btn--primary btn--sm capitalize' : 'btn btn--sm capitalize'}
                                        onClick={() => {
                                          setFlashcardRatings({ ...flashcardRatings(), [card().idx]: rating });
                                          if (flashcardIdx() < orderedFlashcards().length - 1) setFlashcardIdx((i) => i + 1);
                                          setFlashcardFlip(false);
                                          setShowCardHint(false);
                                        }}
                                      >
                                        {rating}
                                      </button>
                                    ))}
                                  </div>
                                </Show>
                              </div>
                            )}
                          </Show>
                        </div>
                      </Show>

                      {/* 4. AUDIO OVERVIEW PLAYER */}
                      <Show when={kind() === 'audio_overview'}>
                        <div class="space-y-3">
                          <Show when={audioUrl()}>
                            <div class="space-y-1.5">
                              <audio
                                ref={audioElRef}
                                controls
                                preload="metadata"
                                src={audioUrl()}
                                class="w-full"
                                onError={() =>
                                  setAudioMediaError(
                                    vi()
                                      ? 'Luồng âm thanh trực tiếp chưa sẵn sàng; sử dụng đọc kịch bản bên dưới.'
                                      : 'Direct audio stream unavailable; using transcript playback below.',
                                  )
                                }
                              />
                              <Show when={audioMediaError()}>
                                <div class="banner banner--warn !py-2 !px-3 text-[11.5px]">{audioMediaError()}</div>
                              </Show>
                            </div>
                          </Show>

                          {/* 2-Host Interactive Transcript Player */}
                          <div class="flex flex-wrap items-center justify-between gap-2 pb-2.5 border-b border-[var(--line-1)]">
                            <div class="flex items-center gap-1.5">
                              <button type="button" class="btn btn--primary btn--sm" onClick={handlePodcastPlayPause}>
                                <Show when={podcastState() === 'playing'} fallback={<Play class="w-3.5 h-3.5" />}>
                                  <Pause class="w-3.5 h-3.5" />
                                </Show>
                                <span>
                                  {podcastState() === 'playing'
                                    ? vi()
                                      ? 'Tạm dừng'
                                      : 'Pause'
                                    : vi()
                                      ? 'Nghe'
                                      : 'Listen'}
                                </span>
                              </button>
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm btn--icon"
                                title={vi() ? 'Dừng' : 'Stop'}
                                onClick={() => stopPodcastPlayback(true)}
                              >
                                <Square class="w-3 h-3" />
                              </button>
                            </div>
                            <div class="seg">
                              <For each={PODCAST_SPEEDS}>
                                {(spd) => (
                                  <button
                                    type="button"
                                    class="seg__item !h-6 !px-1.5 !text-[11px] font-mono"
                                    aria-pressed={audioRate() === spd}
                                    onClick={() => {
                                      setAudioRate(spd);
                                      if (audioElRef) audioElRef.playbackRate = spd;
                                    }}
                                  >
                                    {spd}x
                                  </button>
                                )}
                              </For>
                            </div>
                          </div>

                          <div class="divide-y divide-[var(--line-1)] max-h-[260px] overflow-y-auto">
                            <For each={activePodcastTurns()}>
                              {(turn) => (
                                <button
                                  type="button"
                                  onClick={() => speakPodcastTurn(turn.index)}
                                  class="w-full text-left py-2.5 px-2 bg-transparent border-none cursor-pointer rounded-[var(--r-2)] hover:bg-[var(--surface-3)] transition-colors"
                                  style={{
                                    'background-color': activePodcastTurn() === turn.index ? 'var(--accent-soft)' : undefined,
                                  }}
                                >
                                  <div class="flex items-center gap-1.5 text-[11px] font-mono text-[var(--accent-text)] mb-0.5">
                                    <Headphones class="w-3 h-3" />
                                    <span>{turn.speaker}</span>
                                  </div>
                                  <div class="text-[12.5px] leading-relaxed text-[var(--text-1)]">
                                    {maskText(turn.text, privacyMask())}
                                  </div>
                                </button>
                              )}
                            </For>
                          </div>

                          {/* Join Podcast Interruption */}
                          <div class="pt-2.5 border-t border-[var(--line-1)] space-y-2">
                            <div class="flex gap-1.5">
                              <input
                                type="text"
                                class="input !h-[var(--h-sm)] text-[12px] flex-1"
                                placeholder={vi() ? 'Đặt câu hỏi xen ngang cho 2 host...' : 'Interrupt hosts with a question...'}
                                value={podcastJoinPrompt()}
                                onInput={(e) => setPodcastJoinPrompt(e.currentTarget.value)}
                                onKeyDown={(e) => {
                                  if (e.isComposing || e.keyCode === 229) return;
                                  if (e.key === 'Enter') void handleJoinPodcast();
                                }}
                              />
                              <button
                                type="button"
                                class="btn btn--sm"
                                disabled={podcastJoinBusy() || !podcastJoinPrompt().trim()}
                                onClick={() => void handleJoinPodcast()}
                              >
                                {vi() ? 'Tham gia' : 'Join'}
                              </button>
                            </div>
                            <Show when={podcastJoinReply()}>
                              {(rep) => (
                                <div class="text-[12px] text-[var(--text-2)] pl-3 border-l-2 border-[var(--accent)]">
                                  <div class="font-medium text-[var(--text-1)]">
                                    Turn #{rep().turnNum}: {rep().q}
                                  </div>
                                  <div class="mt-1">{rep().a}</div>
                                </div>
                              )}
                            </Show>
                          </div>
                        </div>
                      </Show>

                      {/* 5. SLIDE DECK */}
                      <Show when={kind() === 'slide_deck'}>
                        <div class="space-y-3">
                          <div class="flex items-center justify-between gap-2">
                            <span class="chip chip--mono">
                              Slide {activeSlides().length > 0 ? slideIdx() + 1 : 0}/{activeSlides().length}
                            </span>
                            <div class="flex items-center gap-1">
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm btn--icon"
                                disabled={slideIdx() <= 0}
                                onClick={() => setSlideIdx((i) => Math.max(0, i - 1))}
                              >
                                <ChevronLeft class="w-4 h-4" />
                              </button>
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm btn--icon"
                                disabled={slideIdx() >= activeSlides().length - 1}
                                onClick={() => setSlideIdx((i) => Math.min(activeSlides().length - 1, i + 1))}
                              >
                                <ChevronRight class="w-4 h-4" />
                              </button>
                            </div>
                          </div>
                          <div
                            class="p-4 rounded-[var(--r-2)] border border-[var(--line-1)] bg-[var(--bg)] om-prose text-[13px]"
                            innerHTML={renderRichMarkdown(maskText(activeSlides()[slideIdx()] ?? '', privacyMask()))}
                          />
                        </div>
                      </Show>

                      {/* 6. FAQ */}
                      <Show when={kind() === 'faq' && activeFaqEntries().length > 0}>
                        <div class="divide-y divide-[var(--line-1)]">
                          <For each={activeFaqEntries()}>
                            {(entry) => (
                              <details class="py-2.5 first:pt-0">
                                <summary class="text-[13px] font-medium cursor-pointer text-[var(--text-1)]">
                                  {entry.question}
                                </summary>
                                <p class="mt-2 mb-0 text-[12.5px] leading-relaxed text-[var(--text-2)]">{entry.answer}</p>
                              </details>
                            )}
                          </For>
                        </div>
                      </Show>

                      {/* 7. TIMELINE */}
                      <Show when={kind() === 'timeline' && activeTimelineEvents().length > 0}>
                        <ol class="list-none pl-4 border-l-2 border-[var(--accent-line)] space-y-4 m-0">
                          <For each={activeTimelineEvents()}>
                            {(ev) => (
                              <li class="space-y-0.5 relative">
                                <span
                                  class="dot absolute -left-[21px] top-1"
                                  style={{ 'background-color': 'var(--accent)' }}
                                />
                                <div class="text-[11px] font-mono text-[var(--accent-text)]">{ev.label}</div>
                                <div class="text-[13px] font-medium text-[var(--text-1)]">{ev.title}</div>
                                <Show when={ev.detail}>
                                  <div class="text-[12.5px] text-[var(--text-2)]">{ev.detail}</div>
                                </Show>
                              </li>
                            )}
                          </For>
                        </ol>
                      </Show>

                      {/* 8. EDITORIAL MARKDOWN / STRUCTURED FALLBACK (Study Guide, Briefing, Data Table, Infographic, etc.) */}
                      <Show
                        when={
                          !['mind_map', 'quiz', 'flashcards', 'audio_overview', 'slide_deck'].includes(kind()) &&
                          !(kind() === 'faq' && activeFaqEntries().length > 0) &&
                          !(kind() === 'timeline' && activeTimelineEvents().length > 0)
                        }
                      >
                        <Show
                          when={String(art().content_markdown ?? art().body ?? art().content ?? '').trim().length > 0}
                          fallback={<StructuredPayloadView data={getStructuredRoot(art())} compact />}
                        >
                          <div
                            class="om-prose text-[13px]"
                            innerHTML={renderRichMarkdown(
                              maskText(
                                preprocessCitations(String(art().content_markdown ?? art().body ?? art().content ?? '')),
                                privacyMask(),
                              ),
                            )}
                            onClick={(e) =>
                              handleRichMarkdownClick(e, {
                                onCitationClick: (cid) => void jumpToCitation(cid),
                                onNotify: flashNotice,
                              })
                            }
                          />
                        </Show>
                      </Show>
                    </div>
                  </div>
                );
              }}
            </Show>
          </div>
        </aside>
      </div>

      {/* Floating Text Selection Quote & BTW Popover */}
      <Show when={selectionMenu()}>
        {(sel) => (
          <div
            class="fixed z-40 popover px-1.5 py-1 flex items-center gap-1"
            style={{ left: `${sel().x}px`, top: `${sel().y}px` }}
          >
            <button
              type="button"
              class="btn btn--ghost btn--sm"
              onClick={() => {
                openQuoteBtw({
                  text: sel().text,
                  sourceLabel: activeNotebookTitle(),
                  surface: 'notebook',
                  notebookId: activeNbId(),
                });
                setSelectionMenu(null);
              }}
            >
              <MessageSquareQuote class="w-3.5 h-3.5" />
              <span>{vi() ? 'Trích dẫn & BTW' : 'Quote & BTW'}</span>
            </button>
            <button
              type="button"
              class="btn btn--ghost btn--sm"
              onClick={async () => {
                const nbId = await ensureNotebookId();
                const text = sel().text;
                setSelectionMenu(null);
                if (nbId) {
                  await api.ingestSource(nbId, `Note-${new Date().toISOString().slice(11, 19)}.md`, `> ${text}`);
                  await refreshNotebookData(nbId, false);
                  flashNotice('Saved excerpt as source');
                }
              }}
            >
              {vi() ? 'Lưu thành nguồn' : 'Save Source'}
            </button>
          </div>
        )}
      </Show>

      {/* Per-Notebook Chat Settings Dialog */}
      <Show when={chatSettingsOpen()}>
        <div
          class="fixed inset-0 z-50 bg-[var(--overlay)] flex items-center justify-center p-4"
          onClick={(e) => {
            if (e.target === e.currentTarget) setChatSettingsOpen(false);
          }}
        >
          <div class="dialog w-full max-w-[480px] p-5 space-y-4">
            <div class="flex items-center justify-between">
              <h2 class="text-[15px] font-semibold m-0 text-[var(--text-1)]">
                {vi() ? 'Cài đặt trò chuyện sổ tay' : 'Notebook Chat Settings'}
              </h2>
              <button
                type="button"
                class="btn btn--ghost btn--sm btn--icon"
                onClick={() => setChatSettingsOpen(false)}
              >
                <X class="w-4 h-4" />
              </button>
            </div>
            <Show
              when={!chatSettingsLoading()}
              fallback={
                <div class="py-4 text-[13px] text-[var(--text-3)]">
                  {vi() ? 'Đang tải cài đặt...' : 'Loading settings...'}
                </div>
              }
            >
              <div class="space-y-3">
                <div class="grid grid-cols-2 gap-3 text-[12px]">
                  <label class="space-y-1">
                    <span class="text-[var(--text-2)]">{vi() ? 'Phong cách mục tiêu' : 'Goal Style'}</span>
                    <select
                      class="select"
                      value={chatSettingsMode()}
                      onChange={(e) => setChatSettingsMode(e.currentTarget.value as 'default' | 'learning' | 'custom')}
                    >
                      <option value="default">{vi() ? 'Mặc định' : 'Default'}</option>
                      <option value="learning">{vi() ? 'Hướng dẫn học' : 'Learning Guide'}</option>
                      <option value="custom">{vi() ? 'Tùy chỉnh' : 'Custom'}</option>
                    </select>
                  </label>
                  <label class="space-y-1">
                    <span class="text-[var(--text-2)]">{vi() ? 'Độ dài phản hồi' : 'Response Length'}</span>
                    <select
                      class="select"
                      value={chatSettingsLength()}
                      onChange={(e) => setChatSettingsLength(e.currentTarget.value as 'default' | 'longer' | 'shorter')}
                    >
                      <option value="default">{vi() ? 'Mặc định' : 'Default'}</option>
                      <option value="longer">{vi() ? 'Chi tiết hơn' : 'Longer'}</option>
                      <option value="shorter">{vi() ? 'Ngắn gọn hơn' : 'Shorter'}</option>
                    </select>
                  </label>
                </div>
                <label class="block space-y-1 text-[12px]">
                  <span class="text-[var(--text-2)]">
                    {vi() ? 'Lời nhắc tùy chỉnh' : 'Custom Prompt'} ({chatSettingsPrompt().length}/{CHAT_SETTINGS_MAX_CHARS})
                  </span>
                  <textarea
                    rows={4}
                    class="textarea"
                    placeholder={
                      vi()
                        ? 'Tùy biến cách Atelier trả lời trong sổ tay này...'
                        : 'Tailor how Atelier responds for this notebook...'
                    }
                    value={chatSettingsPrompt()}
                    onInput={(e) => setChatSettingsPrompt(e.currentTarget.value)}
                  />
                </label>
                <Show when={chatSettingsError()}>
                  <div class="banner banner--danger !py-2 !px-3 text-[12px]">{chatSettingsError()}</div>
                </Show>
                <div class="flex justify-end gap-2">
                  <button type="button" class="btn btn--ghost" onClick={() => setChatSettingsOpen(false)}>
                    {vi() ? 'Hủy' : 'Cancel'}
                  </button>
                  <button
                    type="button"
                    class="btn btn--primary"
                    disabled={chatSettingsSaving()}
                    onClick={() => void saveChatSettingsModal()}
                  >
                    {chatSettingsSaving() ? (vi() ? 'Đang lưu...' : 'Saving...') : vi() ? 'Lưu' : 'Save'}
                  </button>
                </div>
              </div>
            </Show>
          </div>
        </div>
      </Show>

      {/* Cloud NotebookLM Slide-Over Drawer */}
      <CloudNotebookLmDrawer
        open={cloudDrawerOpen()}
        onClose={() => setCloudDrawerOpen(false)}
        initialTab={cloudDrawerTab()}
        status={cloudStatus()}
        statusLoading={cloudStatusLoading()}
        statusError={cloudStatusError()}
        onRefreshStatus={refreshCloudStatus}
        localNotebookId={activeNbId()}
        localNotebookTitle={activeNotebookTitle()}
        onLocalNotebookUpdated={handleCloudLocalNotebookUpdated}
        onStatusBanner={(msg) => setStatusMsg(msg)}
      />
    </div>
  );
}
