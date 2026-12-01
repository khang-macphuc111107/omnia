import { For, Show, createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import {
  ArrowUpDown,
  Binary,
  Download,
  FileArchive,
  FileText,
  Folder,
  Search,
  ShieldCheck,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-solid';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { flashNotice, privacyMask } from '@/state/studio';
import { sha256Hex } from '@/utils/crypto';
import { handleRichMarkdownClick, renderRichMarkdown } from '@/utils/markdown';
import { downloadTextFile, maskText } from '@/utils/privacy';
import { formatBytes } from '@/utils/stats';

export interface PreviewDocumentData {
  id?: string;
  name: string;
  kind?: string;
  mimeType?: string;
  sizeBytes?: number;
  sha256?: string;
  content?: string;
  mediaUrl?: string;
  sourceUrl?: string;
  rawBytes?: Uint8Array;
  base64Data?: string;
  sheets?: Array<{ name: string; headers: string[]; rows: string[][] }>;
  cells?: Array<{
    cell_type: string;
    execution_count?: number | null;
    source: string | string[];
    outputs?: Array<Record<string, unknown>>;
  }>;
  entries?: Array<{ path: string; size?: number; dir?: boolean }>;
  hexDump?: string;
}

function detectKind(doc: PreviewDocumentData): string {
  const raw = (doc.kind || '').toLowerCase();
  const ext = (doc.name.includes('.') ? doc.name.split('.').pop() || '' : '').toLowerCase();
  const mime = (doc.mimeType || '').toLowerCase();
  if (raw === 'pdf' || ext === 'pdf' || mime === 'application/pdf') return 'pdf';
  if (raw === 'image' || mime.startsWith('image/') || ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp'].includes(ext)) return 'image';
  if (raw === 'svg' || ext === 'svg') return 'svg';
  if (raw === 'audio' || mime.startsWith('audio/') || ['mp3', 'wav', 'ogg', 'm4a', 'flac'].includes(ext)) return 'audio';
  if (raw === 'video' || mime.startsWith('video/') || ['mp4', 'webm', 'mov', 'mkv'].includes(ext)) return 'video';
  if (raw === 'csv' || raw === 'tsv' || ext === 'csv' || ext === 'tsv' || doc.sheets?.length) return 'csv';
  if (raw === 'ipynb' || ext === 'ipynb' || doc.cells?.length) return 'ipynb';
  if (raw === 'archive' || ['zip', 'tar', 'gz', 'tgz', 'jar', 'apk', '7z'].includes(ext) || doc.entries?.length) return 'archive';
  if (raw === 'json' || ext === 'json' || mime.includes('json')) return 'json';
  if (raw === 'markdown' || ['md', 'mdx'].includes(ext)) return 'markdown';
  if (raw === 'binary' || doc.rawBytes || doc.hexDump || ['exe', 'dll', 'wasm', 'bin', 'sqlite', 'db'].includes(ext)) return 'binary';
  return 'text';
}

function parseCsv(text: string, sep: string): { headers: string[]; rows: string[][] } {
  const lines = text.split(/\r?\n/).filter((l) => l.trim().length > 0);
  if (lines.length === 0) return { headers: [], rows: [] };
  const splitRow = (line: string): string[] => {
    const out: string[] = [];
    let cur = '';
    let inQ = false;
    for (let i = 0; i < line.length; i++) {
      const ch = line[i];
      if (ch === '"') {
        if (inQ && line[i + 1] === '"') {
          cur += '"';
          i++;
        } else {
          inQ = !inQ;
        }
      } else if (ch === sep && !inQ) {
        out.push(cur);
        cur = '';
      } else {
        cur += ch;
      }
    }
    out.push(cur);
    return out;
  };
  return { headers: splitRow(lines[0]), rows: lines.slice(1).map(splitRow) };
}

function buildHexLines(bytes: Uint8Array, limit = 512): string[] {
  const slice = bytes.slice(0, limit);
  const lines: string[] = [];
  for (let off = 0; off < slice.length; off += 16) {
    const chunk = slice.slice(off, off + 16);
    const hex = Array.from(chunk)
      .map((b) => b.toString(16).padStart(2, '0'))
      .join(' ')
      .padEnd(47, ' ');
    const ascii = Array.from(chunk)
      .map((b) => (b >= 32 && b <= 126 ? String.fromCharCode(b) : '.'))
      .join('');
    lines.push(`${off.toString(16).padStart(8, '0')}  ${hex}  |${ascii}|`);
  }
  return lines;
}

export function SourcePreviewModal(props: { doc: PreviewDocumentData | null; onClose: () => void }) {
  const [search, setSearch] = createSignal('');
  const [zoom, setZoom] = createSignal(100);
  const [sortCol, setSortCol] = createSignal<number>(-1);
  const [sortAsc, setSortAsc] = createSignal(true);
  const [computedHash, setComputedHash] = createSignal<string>('');

  createEffect(() => {
    const d = props.doc;
    setSearch('');
    setZoom(100);
    setSortCol(-1);
    setComputedHash(d?.sha256 || '');
    if (d && !d.sha256 && d.content) {
      void sha256Hex(d.content).then((h) => setComputedHash(h));
    }
  });

  createEffect(() => {
    if (!props.doc) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') props.onClose();
    };
    window.addEventListener('keydown', onKey);
    onCleanup(() => window.removeEventListener('keydown', onKey));
  });

  const kind = createMemo(() => (props.doc ? detectKind(props.doc) : 'text'));

  const csvData = createMemo(() => {
    const d = props.doc;
    if (!d || kind() !== 'csv') return { headers: [] as string[], rows: [] as string[][] };
    if (d.sheets?.length) return { headers: d.sheets[0].headers, rows: d.sheets[0].rows };
    const sep = d.name.toLowerCase().endsWith('.tsv') ? '\t' : ',';
    return parseCsv(d.content || '', sep);
  });

  const filteredCsvRows = createMemo(() => {
    const q = search().trim().toLowerCase();
    let rows = csvData().rows.filter((r) => !q || r.some((c) => c.toLowerCase().includes(q)));
    const col = sortCol();
    if (col >= 0) {
      rows = [...rows].sort((a, b) => {
        const av = a[col] ?? '';
        const bv = b[col] ?? '';
        const cmp = av.localeCompare(bv, undefined, { numeric: true });
        return sortAsc() ? cmp : -cmp;
      });
    }
    return rows.slice(0, 200);
  });

  const parsedJson = createMemo(() => {
    const d = props.doc;
    if (!d || kind() !== 'json' || !d.content) return null;
    try {
      return JSON.parse(d.content);
    } catch {
      return null;
    }
  });

  const renderedMd = createMemo(() => {
    const d = props.doc;
    if (!d || kind() !== 'markdown') return '';
    return renderRichMarkdown(maskText(d.content || '', privacyMask()));
  });

  return (
    <Show when={props.doc}>
      {(doc) => (
        <div
          class="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/55"
          role="dialog"
          aria-modal="true"
          aria-label={doc().name}
          onClick={(e) => {
            if (e.target === e.currentTarget) props.onClose();
          }}
        >
          <div class="om-modal w-full max-w-[960px] h-[min(820px,88vh)] flex flex-col overflow-hidden">
            {/* Calm Header */}
            <div class="flex items-center justify-between gap-3 px-5 h-13 border-b border-[var(--border-hairline)] shrink-0">
              <div class="flex items-center gap-2.5 min-w-0">
                <FileText class="w-4 h-4 text-[var(--ink-secondary)] shrink-0" />
                <span class="text-[14px] font-medium text-[var(--ink-primary)] truncate">
                  {maskText(doc().name, privacyMask())}
                </span>
                <span class="text-[11.5px] font-mono text-[var(--ink-muted)] shrink-0">
                  {kind().toUpperCase()}
                  <Show when={doc().sizeBytes}> · {formatBytes(doc().sizeBytes || 0)}</Show>
                </span>
              </div>
              <div class="flex items-center gap-1.5 shrink-0">
                <Show when={kind() === 'image' || kind() === 'svg'}>
                  <button type="button" class="om-icon-btn" title="Zoom out" onClick={() => setZoom((z) => Math.max(40, z - 20))}>
                    <ZoomOut class="w-4 h-4" />
                  </button>
                  <span class="text-[12px] tabular-nums text-[var(--ink-secondary)] w-10 text-center">{zoom()}%</span>
                  <button type="button" class="om-icon-btn" title="Zoom in" onClick={() => setZoom((z) => Math.min(260, z + 20))}>
                    <ZoomIn class="w-4 h-4" />
                  </button>
                </Show>
                <Show when={doc().content}>
                  <button
                    type="button"
                    class="om-icon-btn"
                    title="Download"
                    onClick={() => {
                      downloadTextFile(doc().name, doc().content || '', doc().mimeType || 'text/plain');
                      flashNotice(`Downloaded ${doc().name}`);
                    }}
                  >
                    <Download class="w-4 h-4" />
                  </button>
                </Show>
                <button type="button" class="om-icon-btn" aria-label="Close preview" onClick={props.onClose}>
                  <X class="w-4 h-4" />
                </button>
              </div>
            </div>

            {/* Search bar for CSV / Archive */}
            <Show when={kind() === 'csv' || kind() === 'archive'}>
              <div class="px-5 py-2.5 border-b border-[var(--border-hairline)] flex items-center gap-2">
                <Search class="w-3.5 h-3.5 text-[var(--ink-muted)]" />
                <input
                  type="text"
                  value={search()}
                  onInput={(e) => setSearch(e.currentTarget.value)}
                  placeholder="Filter rows or entries..."
                  class="flex-1 bg-transparent border-none outline-none text-[13px] text-[var(--ink-primary)] placeholder:text-[var(--ink-muted)]"
                />
              </div>
            </Show>

            {/* Body */}
            <div class="flex-1 min-h-0 overflow-auto p-6">
              <Show when={kind() === 'image' && (doc().mediaUrl || doc().base64Data)}>
                <div class="flex items-center justify-center min-h-full">
                  <img
                    src={doc().mediaUrl || doc().base64Data}
                    alt={doc().name}
                    style={{ width: `${zoom()}%`, 'max-width': 'none' }}
                    class="rounded-lg border border-[var(--border-hairline)]"
                  />
                </div>
              </Show>

              <Show when={kind() === 'audio' && doc().mediaUrl}>
                <div class="py-8 flex flex-col items-center gap-4">
                  <audio controls src={doc().mediaUrl} class="w-full max-w-lg" />
                </div>
              </Show>

              <Show when={kind() === 'video' && doc().mediaUrl}>
                <div class="flex justify-center">
                  <video controls src={doc().mediaUrl} class="max-h-[65vh] rounded-lg border border-[var(--border-hairline)]" />
                </div>
              </Show>

              <Show when={kind() === 'pdf' && doc().mediaUrl}>
                <iframe
                  title={doc().name}
                  src={doc().mediaUrl}
                  class="w-full h-full min-h-[600px] rounded-lg border border-[var(--border-hairline)]"
                />
              </Show>

              <Show when={kind() === 'markdown'}>
                <div
                  class="om-prose max-w-[740px] mx-auto"
                  innerHTML={renderedMd()}
                  onClick={(e) => handleRichMarkdownClick(e)}
                />
              </Show>

              <Show when={kind() === 'json'}>
                <Show
                  when={parsedJson() !== null}
                  fallback={
                    <pre class="font-mono text-[12.5px] text-[var(--ink-primary)] whitespace-pre-wrap">
                      {maskText(doc().content || '', privacyMask())}
                    </pre>
                  }
                >
                  <StructuredPayloadView data={parsedJson()} />
                </Show>
              </Show>

              <Show when={kind() === 'csv'}>
                <div class="overflow-x-auto">
                  <table class="w-full border-collapse text-[12.5px]">
                    <thead>
                      <tr class="border-b border-[var(--border-control)]">
                        <For each={csvData().headers}>
                          {(h, idx) => (
                            <th class="text-left py-2 pr-4 font-medium text-[var(--ink-secondary)]">
                              <button
                                type="button"
                                class="inline-flex items-center gap-1 hover:text-[var(--ink-primary)] cursor-pointer bg-transparent border-none p-0 text-inherit font-inherit"
                                onClick={() => {
                                  if (sortCol() === idx()) setSortAsc((a) => !a);
                                  else {
                                    setSortCol(idx());
                                    setSortAsc(true);
                                  }
                                }}
                              >
                                <span>{h}</span>
                                <ArrowUpDown class="w-3 h-3 opacity-60" />
                              </button>
                            </th>
                          )}
                        </For>
                      </tr>
                    </thead>
                    <tbody class="divide-y divide-[var(--border-hairline)]">
                      <For each={filteredCsvRows()}>
                        {(row) => (
                          <tr>
                            <For each={row}>
                              {(cell) => <td class="py-2 pr-4 text-[var(--ink-primary)] tabular-nums">{cell}</td>}
                            </For>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </Show>

              <Show when={kind() === 'ipynb' && doc().cells?.length}>
                <div class="space-y-4 max-w-[780px] mx-auto">
                  <For each={doc().cells}>
                    {(cell, idx) => (
                      <div class="border-b border-[var(--border-hairline)] pb-4">
                        <div class="text-[11.5px] font-mono text-[var(--ink-muted)] mb-1.5">
                          [{cell.cell_type} · {cell.execution_count ?? idx() + 1}]
                        </div>
                        <pre class="p-3 rounded-lg bg-[var(--surface-code)] border border-[var(--border-hairline)] font-mono text-[12.5px] overflow-x-auto text-[var(--ink-primary)]">
                          {Array.isArray(cell.source) ? cell.source.join('') : cell.source}
                        </pre>
                      </div>
                    )}
                  </For>
                </div>
              </Show>

              <Show when={kind() === 'archive' && doc().entries?.length}>
                <div class="divide-y divide-[var(--border-hairline)]">
                  <For
                    each={(doc().entries || []).filter(
                      (en) => !search().trim() || en.path.toLowerCase().includes(search().trim().toLowerCase()),
                    )}
                  >
                    {(entry) => (
                      <div class="py-2 flex items-center justify-between gap-4 text-[13px]">
                        <div class="flex items-center gap-2 min-w-0">
                          <Show when={entry.dir} fallback={<FileArchive class="w-3.5 h-3.5 text-[var(--ink-muted)] shrink-0" />}>
                            <Folder class="w-3.5 h-3.5 text-[var(--ink-secondary)] shrink-0" />
                          </Show>
                          <span class="font-mono text-[12.5px] text-[var(--ink-primary)] truncate">{entry.path}</span>
                        </div>
                        <Show when={entry.size !== undefined}>
                          <span class="text-[12px] text-[var(--ink-muted)] tabular-nums">{formatBytes(entry.size || 0)}</span>
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </Show>

              <Show when={kind() === 'binary'}>
                <div class="space-y-2">
                  <div class="flex items-center gap-2 text-[12px] text-[var(--ink-secondary)]">
                    <Binary class="w-4 h-4" />
                    <span>Hex inspection (first 512 bytes)</span>
                  </div>
                  <pre class="p-4 rounded-lg bg-[var(--surface-code)] border border-[var(--border-hairline)] font-mono text-[12px] leading-relaxed overflow-x-auto text-[var(--ink-primary)]">
                    {doc().hexDump || (doc().rawBytes ? buildHexLines(doc().rawBytes!).join('\n') : '(No binary bytes loaded)')}
                  </pre>
                </div>
              </Show>

              <Show when={kind() === 'text' || kind() === 'svg'}>
                <pre class="p-4 rounded-lg bg-[var(--surface-code)] border border-[var(--border-hairline)] font-mono text-[12.5px] leading-relaxed overflow-x-auto whitespace-pre-wrap text-[var(--ink-primary)]">
                  {maskText(doc().content || '', privacyMask())}
                </pre>
              </Show>
            </div>

            {/* Quiet Provenance Footer */}
            <Show when={computedHash()}>
              <div class="px-5 py-2 border-t border-[var(--border-hairline)] flex items-center justify-between text-[11.5px] text-[var(--ink-muted)] font-mono shrink-0">
                <span class="inline-flex items-center gap-1.5 truncate">
                  <ShieldCheck class="w-3.5 h-3.5 text-[var(--status-ok)] shrink-0" />
                  <span>SHA-256 {computedHash().slice(0, 24)}…</span>
                </span>
                <Show when={doc().sourceUrl}>
                  <span class="truncate max-w-[40%]">{maskText(doc().sourceUrl || '', privacyMask())}</span>
                </Show>
              </div>
            </Show>
          </div>
        </div>
      )}
    </Show>
  );
}
