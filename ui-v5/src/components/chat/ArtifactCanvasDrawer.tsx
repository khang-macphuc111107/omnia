import { For, Show, createEffect, createMemo, createSignal } from 'solid-js';
import {
  ArrowUp,
  ArrowUpDown,
  Check,
  Code2,
  Columns2,
  Copy,
  Download,
  Eye,
  GitCompare,
  Maximize2,
  Minimize2,
  RefreshCw,
  Save,
  Search,
  Table,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-solid';
import { langPref } from '@/i18n';
import { handleRichMarkdownClick, renderRichMarkdown } from '@/utils/markdown';
import { downloadTextFile } from '@/utils/privacy';

export interface CanvasArtifact {
  id: string;
  title: string;
  kind: 'html' | 'svg' | 'mermaid' | 'markdown' | 'code' | 'csv' | 'json';
  language?: string;
  content: string;
  versions?: Array<{ label: string; content: string; ts: number }>;
  sourceMsgId?: string;
}

interface ArtifactVersion {
  label: string;
  content: string;
  ts: number;
}

type DrawerTab = 'preview' | 'code' | 'split' | 'diff';

interface ParsedTableData {
  columns: string[];
  rows: string[][];
  error?: string;
  note?: string;
}

interface DiffLine {
  kind: 'same' | 'add' | 'del';
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

const OFFLINE_IFRAME_CSP =
  "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data: blob:;";

const CODE_LANG_EXT: Record<string, string> = {
  typescript: 'ts',
  ts: 'ts',
  tsx: 'tsx',
  javascript: 'js',
  js: 'js',
  jsx: 'jsx',
  python: 'py',
  py: 'py',
  rust: 'rs',
  rs: 'rs',
  css: 'css',
  html: 'html',
  svg: 'svg',
  json: 'json',
  csv: 'csv',
  sql: 'sql',
  bash: 'sh',
  sh: 'sh',
  powershell: 'ps1',
  ps1: 'ps1',
  yaml: 'yaml',
  yml: 'yml',
  toml: 'toml',
  go: 'go',
  java: 'java',
  cpp: 'cpp',
  c: 'c',
  markdown: 'md',
  md: 'md',
  mermaid: 'mmd',
};

let mermaidLib: typeof import('mermaid').default | null = null;
let canvasMermaidSeq = 0;

function readActiveThemeSurface(): { bg: string; fg: string } {
  if (typeof document === 'undefined') {
    return { bg: '#0E0F11', fg: '#EDEDEF' };
  }
  const cs = getComputedStyle(document.documentElement);
  return {
    bg: cs.getPropertyValue('--bg').trim() || '#0E0F11',
    fg: cs.getPropertyValue('--text-1').trim() || '#EDEDEF',
  };
}

function buildSandboxedHtmlDoc(raw: string): string {
  const cspMeta = `<meta http-equiv="Content-Security-Policy" content="${OFFLINE_IFRAME_CSP}">`;
  const trimmed = raw.trim();
  if (/<head[\s>]/i.test(trimmed)) {
    return trimmed.replace(/<head([^>]*)>/i, `<head$1>${cspMeta}`);
  }
  if (/<html[\s>]/i.test(trimmed)) {
    return trimmed.replace(/<html([^>]*)>/i, `<html$1><head><meta charset="utf-8">${cspMeta}</head>`);
  }
  const surface = readActiveThemeSurface();
  return [
    '<!doctype html>',
    '<html lang="en">',
    '<head>',
    '<meta charset="utf-8">',
    cspMeta,
    '<meta name="viewport" content="width=device-width,initial-scale=1">',
    `<style>*,*::before,*::after{box-sizing:border-box;}html,body{margin:0;padding:16px;background:${surface.bg};color:${surface.fg};font-family:"Segoe UI Variable Text","Be Vietnam Pro",system-ui,-apple-system,sans-serif;line-height:1.55;}</style>`,
    '</head>',
    '<body>',
    raw,
    '</body>',
    '</html>',
  ].join('\n');
}

function buildSandboxedSvgDoc(raw: string, zoomPct: number, lightCanvas: boolean): string {
  const cspMeta = `<meta http-equiv="Content-Security-Policy" content="${OFFLINE_IFRAME_CSP}">`;
  const surface = readActiveThemeSurface();
  const bg = lightCanvas ? '#FFFFFF' : surface.bg;
  const fg = lightCanvas ? '#17171A' : surface.fg;
  const scale = Math.max(0.25, Math.min(3, zoomPct / 100));
  return [
    '<!doctype html>',
    '<html lang="en">',
    '<head>',
    '<meta charset="utf-8">',
    cspMeta,
    `<style>html,body{margin:0;width:100%;height:100%;background:${bg};color:${fg};font-family:system-ui,sans-serif;overflow:auto;}#stage{min-width:100%;min-height:100%;display:flex;align-items:center;justify-content:center;padding:16px;box-sizing:border-box;}#zoom{transform:scale(${scale});transform-origin:center center;display:inline-flex;align-items:center;justify-content:center;}svg{max-width:100%;height:auto;display:block;}</style>`,
    '</head>',
    '<body>',
    `<div id="stage"><div id="zoom">${raw}</div></div>`,
    '</body>',
    '</html>',
  ].join('\n');
}

function detectDelimiter(text: string): string {
  const firstLine = text.split(/\r?\n/).find((l) => l.trim().length > 0) || '';
  const counts: Array<[string, number]> = [
    [',', (firstLine.match(/,/g) || []).length],
    ['\t', (firstLine.match(/\t/g) || []).length],
    [';', (firstLine.match(/;/g) || []).length],
  ];
  counts.sort((a, b) => b[1] - a[1]);
  return counts[0][1] > 0 ? counts[0][0] : ',';
}

function parseCsvToTable(raw: string): ParsedTableData {
  const clean = raw.replace(/^\uFEFF/, '').trim();
  if (!clean) return { columns: [], rows: [], note: 'Empty CSV artifact' };
  const delimiter = detectDelimiter(clean);
  const matrix: string[][] = [];
  let row: string[] = [];
  let cell = '';
  let inQuotes = false;

  for (let i = 0; i < clean.length; i++) {
    const ch = clean[i];
    if (inQuotes) {
      if (ch === '"') {
        if (clean[i + 1] === '"') {
          cell += '"';
          i++;
        } else {
          inQuotes = false;
        }
      } else {
        cell += ch;
      }
    } else if (ch === '"') {
      inQuotes = true;
    } else if (ch === delimiter) {
      row.push(cell.trim());
      cell = '';
    } else if (ch === '\r') {
      continue;
    } else if (ch === '\n') {
      row.push(cell.trim());
      if (row.some((c) => c.length > 0)) matrix.push(row);
      row = [];
      cell = '';
    } else {
      cell += ch;
    }
  }
  row.push(cell.trim());
  if (row.some((c) => c.length > 0)) matrix.push(row);

  if (matrix.length === 0) return { columns: [], rows: [], note: 'No rows detected' };
  const maxCols = matrix.reduce((acc, r) => Math.max(acc, r.length), 0);
  const header = matrix[0].map((c, idx) => c || `Col ${idx + 1}`);
  while (header.length < maxCols) header.push(`Col ${header.length + 1}`);
  const rows = matrix.slice(1).map((r) => {
    const copy = [...r];
    while (copy.length < maxCols) copy.push('');
    return copy;
  });
  return { columns: header, rows };
}

function stringifyCell(val: unknown): string {
  if (val === null || val === undefined) return '';
  if (typeof val === 'string') return val;
  if (typeof val === 'number' || typeof val === 'boolean') return String(val);
  try {
    return JSON.stringify(val);
  } catch {
    return String(val);
  }
}

function parseJsonToTable(raw: string): ParsedTableData {
  const clean = raw.trim();
  if (!clean) return { columns: [], rows: [], note: 'Empty JSON artifact' };
  let parsed: unknown;
  try {
    parsed = JSON.parse(clean);
  } catch (err) {
    return {
      columns: [],
      rows: [],
      error: err instanceof Error ? err.message : 'Invalid JSON syntax',
    };
  }

  let listCandidate: unknown[] | null = null;
  let sourceNote: string | undefined;

  if (Array.isArray(parsed)) {
    listCandidate = parsed;
  } else if (parsed && typeof parsed === 'object') {
    const rec = parsed as Record<string, unknown>;
    for (const key of ['rows', 'items', 'data', 'records', 'results', 'entries']) {
      if (Array.isArray(rec[key]) && (rec[key] as unknown[]).length > 0) {
        listCandidate = rec[key] as unknown[];
        sourceNote = `Array ".${key}"`;
        break;
      }
    }
    if (!listCandidate) {
      const entries = Object.entries(rec);
      return {
        columns: ['Key', 'Type', 'Value'],
        rows: entries.map(([k, v]) => [
          k,
          Array.isArray(v) ? `array(${v.length})` : v === null ? 'null' : typeof v,
          stringifyCell(v),
        ]),
      };
    }
  } else {
    return { columns: ['Value'], rows: [[stringifyCell(parsed)]] };
  }

  if (listCandidate.length === 0) {
    return { columns: ['Index', 'Value'], rows: [], note: 'Empty array' };
  }

  const hasObjects = listCandidate.some((item) => item !== null && typeof item === 'object' && !Array.isArray(item));
  if (!hasObjects) {
    return {
      columns: ['Index', 'Value'],
      rows: listCandidate.map((item, idx) => [String(idx), stringifyCell(item)]),
      note: sourceNote,
    };
  }

  const keySet: string[] = [];
  for (const item of listCandidate) {
    if (item && typeof item === 'object' && !Array.isArray(item)) {
      for (const k of Object.keys(item as Record<string, unknown>)) {
        if (!keySet.includes(k)) keySet.push(k);
      }
    }
  }
  const rows = listCandidate.map((item) => {
    const rec = item && typeof item === 'object' && !Array.isArray(item)
      ? (item as Record<string, unknown>)
      : { value: item };
    return keySet.map((k) => stringifyCell(rec[k]));
  });
  return { columns: keySet, rows, note: sourceNote };
}

function computeLineDiff(beforeText: string, afterText: string): { lines: DiffLine[]; added: number; removed: number } {
  const a = beforeText.replace(/\r\n/g, '\n').split('\n');
  const b = afterText.replace(/\r\n/g, '\n').split('\n');
  const m = a.length;
  const n = b.length;

  if (m * n > 160000) {
    const lines: DiffLine[] = [];
    let added = 0;
    let removed = 0;
    const maxLen = Math.max(m, n);
    for (let i = 0; i < maxLen; i++) {
      const av = i < m ? a[i] : undefined;
      const bv = i < n ? b[i] : undefined;
      if (av === bv && av !== undefined) {
        lines.push({ kind: 'same', oldLine: i + 1, newLine: i + 1, text: av });
      } else {
        if (av !== undefined) {
          lines.push({ kind: 'del', oldLine: i + 1, newLine: null, text: av });
          removed++;
        }
        if (bv !== undefined) {
          lines.push({ kind: 'add', oldLine: null, newLine: i + 1, text: bv });
          added++;
        }
      }
    }
    return { lines, added, removed };
  }

  const dp: Uint32Array[] = Array.from({ length: m + 1 }, () => new Uint32Array(n + 1));
  for (let i = m - 1; i >= 0; i--) {
    for (let j = n - 1; j >= 0; j--) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }

  const lines: DiffLine[] = [];
  let i = 0;
  let j = 0;
  let added = 0;
  let removed = 0;
  while (i < m && j < n) {
    if (a[i] === b[j]) {
      lines.push({ kind: 'same', oldLine: i + 1, newLine: j + 1, text: a[i] });
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      lines.push({ kind: 'del', oldLine: i + 1, newLine: null, text: a[i] });
      removed++;
      i++;
    } else {
      lines.push({ kind: 'add', oldLine: null, newLine: j + 1, text: b[j] });
      added++;
      j++;
    }
  }
  while (i < m) {
    lines.push({ kind: 'del', oldLine: i + 1, newLine: null, text: a[i] });
    removed++;
    i++;
  }
  while (j < n) {
    lines.push({ kind: 'add', oldLine: null, newLine: j + 1, text: b[j] });
    added++;
    j++;
  }
  return { lines, added, removed };
}

function downloadExtension(artifact: CanvasArtifact): string {
  if (artifact.kind === 'html') return 'html';
  if (artifact.kind === 'svg') return 'svg';
  if (artifact.kind === 'markdown') return 'md';
  if (artifact.kind === 'mermaid') return 'mmd';
  if (artifact.kind === 'csv') return 'csv';
  if (artifact.kind === 'json') return 'json';
  const lang = (artifact.language || '').trim().toLowerCase();
  return CODE_LANG_EXT[lang] || 'txt';
}

function downloadMime(ext: string): string {
  if (ext === 'html') return 'text/html;charset=utf-8';
  if (ext === 'svg') return 'image/svg+xml;charset=utf-8';
  if (ext === 'md') return 'text/markdown;charset=utf-8';
  if (ext === 'csv') return 'text/csv;charset=utf-8';
  if (ext === 'json') return 'application/json;charset=utf-8';
  return 'text/plain;charset=utf-8';
}

function sanitizeFilename(title: string): string {
  const slug = title
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 48);
  return slug || 'omnia-artifact';
}

async function hydrateCanvasMermaid(container: HTMLElement): Promise<void> {
  const nodes = container.querySelectorAll<HTMLElement>('.omnia-mermaid[data-mermaid]');
  if (nodes.length === 0) return;
  if (!mermaidLib) {
    const mod = await import('mermaid');
    mermaidLib = mod.default;
  }
  const light = typeof document !== 'undefined' && document.documentElement.getAttribute('data-theme') === 'alabaster';
  mermaidLib.initialize({
    startOnLoad: false,
    securityLevel: 'strict',
    theme: light ? 'default' : 'dark',
  });
  for (const el of nodes) {
    const raw = decodeURIComponent(el.dataset.mermaid || '');
    if (!raw.trim()) continue;
    try {
      const id = `omnia-canvas-mmd-${++canvasMermaidSeq}`;
      const { svg } = await mermaidLib.render(id, raw);
      el.innerHTML = svg;
      el.dataset.rendered = 'true';
    } catch {
      // Keep source fallback
    }
  }
}

export function ArtifactCanvasDrawer(props: {
  open: boolean;
  artifact: CanvasArtifact | null;
  onClose: () => void;
  onUpdateContent?: (next: string, label?: string) => void;
  onAskRefine?: (instruction: string, currentContent: string) => void;
  embedded?: boolean;
}) {
  const [activeTab, setActiveTab] = createSignal<DrawerTab>('preview');
  const [expanded, setExpanded] = createSignal(false);
  const [draft, setDraft] = createSignal('');
  const [selectedVersionIdx, setSelectedVersionIdx] = createSignal(0);
  const [diffBaseIdx, setDiffBaseIdx] = createSignal(0);
  const [localVersions, setLocalVersions] = createSignal<ArtifactVersion[]>([]);
  const [lastArtifactId, setLastArtifactId] = createSignal<string | null>(null);
  const [lastSyncedContent, setLastSyncedContent] = createSignal<string>('');
  const [refineInput, setRefineInput] = createSignal('');
  const [isComposing, setIsComposing] = createSignal(false);
  const [copied, setCopied] = createSignal(false);
  const [statusNote, setStatusNote] = createSignal('');
  const [iframeRefreshSeq, setIframeRefreshSeq] = createSignal(0);
  const [svgZoom, setSvgZoom] = createSignal(100);
  const [svgLightBg, setSvgLightBg] = createSignal(false);

  const [tableFilter, setTableFilter] = createSignal('');
  const [sortCol, setSortCol] = createSignal<number | null>(null);
  const [sortDir, setSortDir] = createSignal<'asc' | 'desc'>('asc');
  const [jsonViewMode, setJsonViewMode] = createSignal<'table' | 'formatted'>('table');

  let markdownHostRef: HTMLDivElement | undefined;
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;

  const isVi = () => langPref() === 'vi';

  const notify = (msg: string) => {
    setStatusNote(msg);
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => setStatusNote(''), 2200);
  };

  const versions = createMemo<ArtifactVersion[]>(() => {
    const art = props.artifact;
    if (!art) return [];
    const propVers = Array.isArray(art.versions) && art.versions.length > 0 ? art.versions : [];
    if (propVers.length > 0) {
      const merged = [...propVers];
      for (const lv of localVersions()) {
        if (!merged.some((v) => v.content === lv.content && v.label === lv.label)) {
          merged.push(lv);
        }
      }
      return merged;
    }
    const base: ArtifactVersion[] = [{ label: 'v1', content: art.content, ts: Date.now() }];
    for (const lv of localVersions()) {
      if (lv.content !== art.content) base.push(lv);
    }
    return base;
  });

  createEffect(() => {
    const art = props.artifact;
    if (!art) {
      setLastArtifactId(null);
      return;
    }
    const propVers = Array.isArray(art.versions) ? art.versions : [];
    if (art.id !== lastArtifactId()) {
      setLastArtifactId(art.id);
      setLocalVersions([]);
      setDraft(art.content);
      setLastSyncedContent(art.content);
      const latestIdx = Math.max(0, propVers.length - 1);
      setSelectedVersionIdx(latestIdx);
      setDiffBaseIdx(Math.max(0, latestIdx - 1));
      setTableFilter('');
      setSortCol(null);
      setSortDir('asc');
      setSvgZoom(100);
      setActiveTab('preview');
      return;
    }
    if (art.content !== lastSyncedContent()) {
      setDraft(art.content);
      setLastSyncedContent(art.content);
      const total = versions().length;
      const latestIdx = Math.max(0, total - 1);
      setSelectedVersionIdx(latestIdx);
      setDiffBaseIdx(Math.max(0, latestIdx - 1));
    }
  });

  const activeVersion = createMemo<ArtifactVersion | null>(() => {
    const list = versions();
    if (list.length === 0) return null;
    const idx = Math.max(0, Math.min(selectedVersionIdx(), list.length - 1));
    return list[idx];
  });

  const isDirty = createMemo(() => {
    const v = activeVersion();
    return v ? draft() !== v.content : false;
  });

  const selectVersion = (idx: number) => {
    const list = versions();
    if (idx < 0 || idx >= list.length) return;
    setSelectedVersionIdx(idx);
    setDraft(list[idx].content);
    setDiffBaseIdx(Math.max(0, idx - 1));
  };

  const commitManualVersion = () => {
    const art = props.artifact;
    if (!art) return;
    const current = draft();
    const label = `v${versions().length + 1}`;
    const nextVer: ArtifactVersion = { label, content: current, ts: Date.now() };
    setLocalVersions((prev) => [...prev, nextVer]);
    setLastSyncedContent(current);
    props.onUpdateContent?.(current, label);
    const nextIdx = versions().length - 1;
    setSelectedVersionIdx(Math.max(0, nextIdx));
    setDiffBaseIdx(Math.max(0, nextIdx - 1));
    notify(isVi() ? `Đã lưu ${label}` : `Saved ${label}`);
  };

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(draft());
      setCopied(true);
      notify(isVi() ? 'Đã sao chép tạo phẩm' : 'Copied artifact');
      setTimeout(() => setCopied(false), 1500);
    } catch {
      notify(isVi() ? 'Bảng nhớ tạm không khả dụng' : 'Clipboard unavailable');
    }
  };

  const handleDownload = () => {
    const art = props.artifact;
    if (!art) return;
    const ext = downloadExtension(art);
    const filename = `${sanitizeFilename(art.title)}.${ext}`;
    downloadTextFile(filename, draft(), downloadMime(ext));
    notify(isVi() ? `Đã lưu ${filename}` : `Saved ${filename}`);
  };

  const handleFormatJson = () => {
    try {
      const formatted = JSON.stringify(JSON.parse(draft()), null, 2);
      setDraft(formatted);
      notify(isVi() ? 'Đã định dạng JSON' : 'Formatted JSON');
    } catch (err) {
      notify(`JSON error: ${err instanceof Error ? err.message : 'invalid'}`);
    }
  };

  const handleRefineSubmit = () => {
    const inst = refineInput().trim();
    if (!inst) return;
    props.onAskRefine?.(inst, draft());
    setRefineInput('');
    notify(isVi() ? 'Đã gửi yêu cầu tinh chỉnh' : 'Sent refinement prompt');
  };

  const previewMarkdownHtml = createMemo(() => {
    const art = props.artifact;
    if (!art) return '';
    const text = draft();
    if (art.kind === 'markdown') return renderRichMarkdown(text);
    if (art.kind === 'mermaid') {
      const fenced = /^\s*(?:```|~~~)mermaid/i.test(text) ? text : `\`\`\`mermaid\n${text}\n\`\`\``;
      return renderRichMarkdown(fenced);
    }
    if (art.kind === 'code') {
      const lang = (art.language || 'text').replace(/[^a-z0-9_+#.-]/gi, '') || 'text';
      return renderRichMarkdown(`\`\`\`${lang}\n${text}\n\`\`\``);
    }
    return '';
  });

  createEffect(() => {
    const tab = activeTab();
    const html = previewMarkdownHtml();
    if (!html || (tab !== 'preview' && tab !== 'split')) return;
    if (markdownHostRef) {
      queueMicrotask(() => {
        if (markdownHostRef) void hydrateCanvasMermaid(markdownHostRef);
      });
    }
  });

  const sandboxedSrcDoc = createMemo(() => {
    const art = props.artifact;
    iframeRefreshSeq();
    if (!art) return '';
    if (art.kind === 'html') return buildSandboxedHtmlDoc(draft());
    if (art.kind === 'svg') return buildSandboxedSvgDoc(draft(), svgZoom(), svgLightBg());
    return '';
  });

  const parsedTable = createMemo<ParsedTableData>(() => {
    const art = props.artifact;
    if (!art) return { columns: [], rows: [] };
    if (art.kind === 'csv') return parseCsvToTable(draft());
    if (art.kind === 'json') return parseJsonToTable(draft());
    return { columns: [], rows: [] };
  });

  const filteredSortedRows = createMemo<string[][]>(() => {
    const data = parsedTable();
    const q = tableFilter().trim().toLowerCase();
    let rows = q
      ? data.rows.filter((r) => r.some((cell) => cell.toLowerCase().includes(q)))
      : [...data.rows];
    const col = sortCol();
    if (col !== null && col >= 0 && col < data.columns.length) {
      const dir = sortDir() === 'asc' ? 1 : -1;
      rows = [...rows].sort((a, b) => {
        const av = a[col] ?? '';
        const bv = b[col] ?? '';
        const an = Number(av);
        const bn = Number(bv);
        if (av !== '' && bv !== '' && Number.isFinite(an) && Number.isFinite(bn)) {
          return (an - bn) * dir;
        }
        return av.localeCompare(bv, undefined, { numeric: true, sensitivity: 'base' }) * dir;
      });
    }
    return rows;
  });

  const formattedJsonText = createMemo(() => {
    if (props.artifact?.kind !== 'json') return '';
    try {
      return JSON.stringify(JSON.parse(draft()), null, 2);
    } catch {
      return draft();
    }
  });

  const toggleColumnSort = (idx: number) => {
    if (sortCol() === idx) {
      setSortDir((d) => (d === 'asc' ? 'desc' : 'asc'));
    } else {
      setSortCol(idx);
      setSortDir('asc');
    }
  };

  const diffComputation = createMemo(() => {
    const list = versions();
    const safeBase = Math.max(0, Math.min(diffBaseIdx(), Math.max(0, list.length - 1)));
    const baseText = list[safeBase]?.content ?? '';
    const currText = draft();
    return computeLineDiff(baseText, currText);
  });

  const renderPreviewPane = () => {
    const art = props.artifact;
    if (!art) return null;

    if (art.kind === 'html' || art.kind === 'svg') {
      return (
        <div class="flex-1 min-h-0 min-w-0 flex flex-col overflow-hidden">
          <div class="px-3 py-1.5 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex items-center justify-between gap-2 text-[11.5px] text-[var(--text-3)]">
            <span class="chip !h-[20px] !text-[11px]">
              {isVi() ? 'Xem trước hộp cát (CSP)' : 'Sandboxed Preview'}
            </span>
            <div class="flex items-center gap-1">
              <Show when={art.kind === 'svg'}>
                <button
                  type="button"
                  class="btn btn--ghost btn--icon btn--sm"
                  title={isVi() ? 'Thu nhỏ' : 'Zoom out'}
                  onClick={() => setSvgZoom((z) => Math.max(50, z - 25))}
                >
                  <ZoomOut class="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  class="btn btn--ghost btn--sm font-mono tabular-nums"
                  onClick={() => setSvgZoom(100)}
                >
                  {svgZoom()}%
                </button>
                <button
                  type="button"
                  class="btn btn--ghost btn--icon btn--sm"
                  title={isVi() ? 'Phóng to' : 'Zoom in'}
                  onClick={() => setSvgZoom((z) => Math.min(250, z + 25))}
                >
                  <ZoomIn class="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  class="btn btn--ghost btn--sm"
                  onClick={() => setSvgLightBg((v) => !v)}
                >
                  {svgLightBg() ? (isVi() ? 'Nền tối' : 'Dark') : (isVi() ? 'Nền sáng' : 'Light')}
                </button>
              </Show>
              <button
                type="button"
                class="btn btn--ghost btn--icon btn--sm"
                title={isVi() ? 'Tải lại xem trước' : 'Reload preview'}
                onClick={() => setIframeRefreshSeq((n) => n + 1)}
              >
                <RefreshCw class="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
          <iframe
            data-testid="canvas-sandbox-iframe"
            title={`Sandboxed ${art.kind.toUpperCase()} preview: ${art.title}`}
            sandbox="allow-scripts"
            srcdoc={sandboxedSrcDoc()}
            class="flex-1 w-full min-h-[240px] border-0 bg-[var(--bg)]"
          />
        </div>
      );
    }

    if (art.kind === 'csv' || art.kind === 'json') {
      const table = parsedTable();
      return (
        <div class="flex-1 min-h-0 min-w-0 flex flex-col overflow-hidden">
          <div class="px-3 py-2 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex flex-wrap items-center justify-between gap-2">
            <div class="relative flex-1 min-w-[140px]">
              <Search class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                type="text"
                value={tableFilter()}
                onInput={(e) => setTableFilter(e.currentTarget.value)}
                placeholder={isVi() ? 'Lọc dòng...' : 'Filter rows...'}
                class="input !h-7 !pl-8 text-[12px]"
              />
            </div>
            <Show when={art.kind === 'json'}>
              <div class="seg">
                <button
                  type="button"
                  aria-pressed={jsonViewMode() === 'table'}
                  onClick={() => setJsonViewMode('table')}
                  class="seg__item !h-6 !px-2 text-[11.5px]"
                >
                  <Table class="w-3 h-3" />
                  <span>{isVi() ? 'Bảng' : 'Table'}</span>
                </button>
                <button
                  type="button"
                  aria-pressed={jsonViewMode() === 'formatted'}
                  onClick={() => setJsonViewMode('formatted')}
                  class="seg__item !h-6 !px-2 text-[11.5px]"
                >
                  <Code2 class="w-3 h-3" />
                  <span>JSON</span>
                </button>
              </div>
            </Show>
          </div>

          <Show
            when={!table.error}
            fallback={
              <div class="p-4 text-[12.5px] text-[var(--danger)]">
                {table.error}
              </div>
            }
          >
            <Show
              when={!(art.kind === 'json' && jsonViewMode() === 'formatted')}
              fallback={
                <pre class="flex-1 overflow-auto p-4 m-0 font-mono text-[12.5px] leading-relaxed text-[var(--text-1)] bg-[var(--code-bg)]">
                  {formattedJsonText()}
                </pre>
              }
            >
              <div class="table-wrap flex-1 overflow-auto">
                <table class="pr1-table">
                  <thead>
                    <tr>
                      <For each={table.columns}>
                        {(col, idx) => (
                          <th>
                            <button
                              type="button"
                              onClick={() => toggleColumnSort(idx())}
                              class="inline-flex items-center gap-1 hover:text-[var(--text-1)] cursor-pointer"
                            >
                              <span>{col}</span>
                              <ArrowUpDown class="w-3 h-3 opacity-60" />
                            </button>
                          </th>
                        )}
                      </For>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={filteredSortedRows().slice(0, 200)}>
                      {(row) => (
                        <tr>
                          <For each={row}>
                            {(cell) => (
                              <td class="text-[var(--text-1)] align-top tabular-nums">
                                {cell || '—'}
                              </td>
                            )}
                          </For>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </Show>
          </Show>
        </div>
      );
    }

    return (
      <div
        ref={markdownHostRef}
        class="flex-1 min-h-0 overflow-y-auto px-5 py-4 om-prose"
        onClick={(e) => handleRichMarkdownClick(e, { onNotify: notify })}
        innerHTML={previewMarkdownHtml()}
      />
    );
  };

  const renderCodeEditor = () => (
    <div class="flex-1 min-h-0 flex flex-col overflow-hidden bg-[var(--code-bg)]">
      <div class="px-3 py-1.5 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex items-center justify-between gap-2 text-[11.5px]">
        <span class="font-mono text-[var(--text-3)]">
          {props.artifact?.language || props.artifact?.kind} · {draft().split('\n').length}{' '}
          {isVi() ? 'dòng' : 'lines'}
          {isDirty() ? (isVi() ? ' · đã sửa' : ' · edited') : ''}
        </span>
        <div class="flex items-center gap-1.5">
          <Show when={props.artifact?.kind === 'json'}>
            <button type="button" onClick={handleFormatJson} class="btn btn--ghost btn--sm">
              {isVi() ? 'Định dạng' : 'Format'}
            </button>
          </Show>
          <Show when={isDirty()}>
            <button type="button" onClick={commitManualVersion} class="btn btn--primary btn--sm">
              <Save class="w-3 h-3" />
              <span>{isVi() ? 'Lưu phiên bản' : 'Save version'}</span>
            </button>
          </Show>
        </div>
      </div>
      <textarea
        value={draft()}
        onInput={(e) => setDraft(e.currentTarget.value)}
        spellcheck={false}
        class="flex-1 w-full resize-none border-0 bg-transparent p-4 font-mono text-[12.5px] leading-relaxed text-[var(--text-1)] outline-none"
      />
    </div>
  );

  const renderDiffPane = () => {
    const diff = diffComputation();
    const list = versions();
    return (
      <div class="flex-1 min-h-0 flex flex-col overflow-hidden bg-[var(--code-bg)]">
        <div class="px-3 py-1.5 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex items-center justify-between gap-2 text-[11.5px]">
          <div class="flex items-center gap-2">
            <span class="text-[var(--text-3)]">{isVi() ? 'So sánh' : 'Compare'}</span>
            <select
              value={diffBaseIdx()}
              onChange={(e) => setDiffBaseIdx(Number(e.currentTarget.value))}
              class="select !h-6 !w-auto !px-2 text-[11.5px]"
            >
              <For each={list}>
                {(v, idx) => <option value={idx()}>{v.label}</option>}
              </For>
            </select>
          </div>
          <span class="font-mono text-[11px] tabular-nums flex items-center gap-1.5">
            <span class="status status--ok !h-[18px] !px-1.5 !text-[11px]">+{diff.added}</span>
            <span class="status status--danger !h-[18px] !px-1.5 !text-[11px]">-{diff.removed}</span>
          </span>
        </div>
        <div class="flex-1 overflow-auto font-mono text-[12px] leading-relaxed divide-y divide-[var(--line-1)]">
          <For each={diff.lines}>
            {(line) => (
              <div
                class="flex items-start gap-2 px-3 py-0.5 whitespace-pre-wrap break-all"
                classList={{
                  'text-[var(--ok)] bg-[var(--ok-soft)]': line.kind === 'add',
                  'text-[var(--danger)] bg-[var(--danger-soft)]': line.kind === 'del',
                  'text-[var(--text-2)]': line.kind === 'same',
                }}
              >
                <span class="w-7 shrink-0 text-right text-[var(--text-3)] tabular-nums select-none">
                  {line.oldLine ?? ''}
                </span>
                <span class="w-7 shrink-0 text-right text-[var(--text-3)] tabular-nums select-none">
                  {line.newLine ?? ''}
                </span>
                <span class="w-3 shrink-0 select-none">
                  {line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' '}
                </span>
                <span class="flex-1 min-w-0">{line.text || ' '}</span>
              </div>
            )}
          </For>
        </div>
      </div>
    );
  };

  return (
    <Show when={props.open && props.artifact}>
      {(art) => (
        <aside
          data-testid="artifact-canvas-drawer"
          class={
            props.embedded
              ? 'w-full h-full bg-[var(--bg)] flex flex-col min-h-0'
              : `shrink-0 h-full border-l border-[var(--line-1)] bg-[var(--surface-1)] flex flex-col min-h-0 transition-[width] duration-150 ${
                  expanded() ? 'w-[740px] max-w-[94vw]' : 'w-[480px] max-w-[90vw]'
                }`
          }
        >
          {/* PR#1 Calm Header */}
          <div class="h-[44px] px-3.5 border-b border-[var(--line-1)] flex items-center justify-between gap-2 shrink-0">
            <div class="flex items-center gap-2 min-w-0">
              <span class="text-[13px] font-semibold text-[var(--text-1)] truncate">
                {art().title}
              </span>
              <Show when={versions().length > 1}>
                <select
                  aria-label={isVi() ? 'Phiên bản tạo phẩm' : 'Artifact version'}
                  value={selectedVersionIdx()}
                  onChange={(e) => selectVersion(Number(e.currentTarget.value))}
                  class="select !h-6 !w-auto !px-2 text-[11px] font-mono"
                >
                  <For each={versions()}>
                    {(v, idx) => <option value={idx()}>{v.label}</option>}
                  </For>
                </select>
              </Show>
            </div>
            <div class="flex items-center gap-0.5 shrink-0">
              <button
                type="button"
                onClick={() => void handleCopy()}
                class="btn btn--ghost btn--icon btn--sm"
                title={isVi() ? 'Sao chép mã nguồn tạo phẩm' : 'Copy artifact source'}
              >
                <Show when={copied()} fallback={<Copy class="w-3.5 h-3.5" />}>
                  <Check class="w-3.5 h-3.5 text-[var(--ok)]" />
                </Show>
              </button>
              <button
                type="button"
                onClick={handleDownload}
                class="btn btn--ghost btn--icon btn--sm"
                title={isVi() ? 'Tải xuống tạo phẩm' : 'Download artifact'}
              >
                <Download class="w-3.5 h-3.5" />
              </button>
              <Show when={!props.embedded}>
                <button
                  type="button"
                  onClick={() => setExpanded((v) => !v)}
                  class="btn btn--ghost btn--icon btn--sm"
                  title={
                    expanded()
                      ? isVi()
                        ? 'Khôi phục chiều rộng'
                        : 'Restore width'
                      : isVi()
                        ? 'Mở rộng khung'
                        : 'Expand drawer'
                  }
                >
                  <Show when={expanded()} fallback={<Maximize2 class="w-3.5 h-3.5" />}>
                    <Minimize2 class="w-3.5 h-3.5" />
                  </Show>
                </button>
              </Show>
              <button
                type="button"
                onClick={props.onClose}
                class="btn btn--ghost btn--icon btn--sm"
                aria-label={isVi() ? 'Đóng' : 'Close'}
              >
                <X class="w-3.5 h-3.5" />
              </button>
            </div>
          </div>

          {/* PR#1 Amber-Underlined View Tabs */}
          <div class="px-3.5 border-b border-[var(--line-1)] flex items-center justify-between gap-2 shrink-0">
            <div class="tabs !border-b-0 gap-2">
              <button
                type="button"
                role="tab"
                aria-selected={activeTab() === 'preview'}
                onClick={() => setActiveTab('preview')}
                class="tab !h-9 text-[12.5px]"
              >
                <Eye class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Xem trước' : 'Preview'}</span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab() === 'code'}
                onClick={() => setActiveTab('code')}
                class="tab !h-9 text-[12.5px]"
              >
                <Code2 class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Mã' : 'Code'}</span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab() === 'split'}
                onClick={() => setActiveTab('split')}
                class="tab !h-9 text-[12.5px]"
              >
                <Columns2 class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Chia đôi' : 'Split'}</span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab() === 'diff'}
                onClick={() => setActiveTab('diff')}
                class="tab !h-9 text-[12.5px]"
              >
                <GitCompare class="w-3.5 h-3.5" />
                <span>Diff</span>
              </button>
            </div>
            <Show when={statusNote()}>
              <span class="text-[11px] text-[var(--text-3)] truncate">{statusNote()}</span>
            </Show>
          </div>

          {/* Main Workspace */}
          <div class="flex-1 min-h-0 flex overflow-hidden">
            <Show when={activeTab() === 'preview'}>{renderPreviewPane()}</Show>
            <Show when={activeTab() === 'code'}>{renderCodeEditor()}</Show>
            <Show when={activeTab() === 'split'}>
              <div class="flex-1 min-h-0 grid grid-cols-2 divide-x divide-[var(--line-1)] overflow-hidden">
                {renderCodeEditor()}
                {renderPreviewPane()}
              </div>
            </Show>
            <Show when={activeTab() === 'diff'}>{renderDiffPane()}</Show>
          </div>

          {/* Inline Refine Input */}
          <Show when={props.onAskRefine}>
            <div class="p-3 border-t border-[var(--line-1)] bg-[var(--surface-1)] shrink-0">
              <div class="flex items-center gap-2 rounded-[var(--r-3)] bg-[var(--surface-2)] border border-[var(--line-2)] shadow-[inset_0_1px_0_var(--highlight)] px-3 py-1.5 transition-colors focus-within:border-[var(--accent-line)] focus-within:shadow-[inset_0_1px_0_var(--highlight),0_0_0_1px_var(--accent-line)]">
                <input
                  type="text"
                  value={refineInput()}
                  onCompositionStart={() => setIsComposing(true)}
                  onCompositionEnd={() => setIsComposing(false)}
                  onInput={(e) => setRefineInput(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || isComposing() || e.keyCode === 229 || e.key === 'Process') return;
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      handleRefineSubmit();
                    }
                  }}
                  placeholder={
                    isVi()
                      ? 'Tinh chỉnh tạo phẩm này (vd: thu gọn khoảng cách, thêm biểu đồ)...'
                      : 'Refine this artifact (e.g. tighten spacing, add dark chart)...'
                  }
                  class="flex-1 min-w-0 bg-transparent border-0 text-[12.5px] text-[var(--text-1)] placeholder:text-[var(--text-3)] outline-none"
                />
                <button
                  type="button"
                  disabled={!refineInput().trim()}
                  onClick={handleRefineSubmit}
                  class="btn btn--primary btn--icon btn--sm !rounded-full shrink-0"
                  aria-label={isVi() ? 'Gửi yêu cầu tinh chỉnh' : 'Send refinement'}
                >
                  <ArrowUp class="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          </Show>
        </aside>
      )}
    </Show>
  );
}
