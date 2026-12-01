import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUpRight,
  Brain,
  Check,
  ChevronRight,
  ChevronLeft,
  Code2,
  Compass,
  Copy,
  Edit3,
  FileCode2,
  Globe,
  History,
  LayoutPanelLeft,
  Loader2,
  MessageSquareQuote,
  Paperclip,
  RefreshCw,
  Sigma,
  Wrench,
} from 'lucide-solid';
import type { CanvasArtifact } from '@/components/chat/ArtifactCanvasDrawer';
import { DiffCard } from '@/components/chat/DiffCard';
import { BrandMark } from '@/components/common/BrandMark';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { fmtBytes, fmtTime, langPref } from '@/i18n';
import {
  editAndBranchMessage,
  flashNotice,
  isStreaming,
  messages,
  openCanvasArtifact,
  openCitationSource,
  openQuoteBtw,
  openRewindPreview,
  privacyMask,
  regenerateAssistantTurn,
  sendComposerMessage,
  switchMessageBranch,
} from '@/state/studio';
import type { ChatTurnMessage } from '@/types';
import { handleRichMarkdownClick, renderRichMarkdown } from '@/utils/markdown';
import { maskText } from '@/utils/privacy';

let mermaidModule: typeof import('mermaid').default | null = null;
let mermaidSeq = 0;

function extractCanvasArtifacts(content: string, msgId: string): CanvasArtifact[] {
  const results: CanvasArtifact[] = [];
  const fenceRe = /```([a-zA-Z0-9_+#.-]*)\r?\n([\s\S]*?)```/g;
  let match: RegExpExecArray | null;
  let idx = 0;
  while ((match = fenceRe.exec(content)) !== null) {
    const rawLang = (match[1] || 'text').toLowerCase();
    const body = match[2].trim();
    if (!body) continue;
    let kind: CanvasArtifact['kind'] | null = null;
    if (rawLang === 'html' || rawLang === 'htm') kind = 'html';
    else if (rawLang === 'svg' || (rawLang === 'xml' && body.includes('<svg'))) kind = 'svg';
    else if (rawLang === 'mermaid' || rawLang === 'mmd') kind = 'mermaid';
    else if (rawLang === 'csv' || rawLang === 'tsv') kind = 'csv';
    else if (rawLang === 'json' && body.length >= 24) kind = 'json';
    else if (rawLang === 'md' || rawLang === 'markdown') kind = 'markdown';
    else if (body.length >= 60) kind = 'code';

    if (kind) {
      idx++;
      results.push({
        id: `${msgId}-art-${idx}`,
        title: `${(rawLang || kind).toUpperCase()} Artifact #${idx}`,
        kind,
        language: rawLang || kind,
        content: body,
        sourceMsgId: msgId,
      });
    }
  }
  return results;
}

async function hydrateMermaidBlocks(container: HTMLElement): Promise<void> {
  const nodes = container.querySelectorAll<HTMLElement>('.omnia-mermaid[data-mermaid]');
  if (nodes.length === 0) return;
  if (!mermaidModule) {
    const mod = await import('mermaid');
    mermaidModule = mod.default;
    mermaidModule.initialize({
      startOnLoad: false,
      securityLevel: 'strict',
      theme: document.documentElement.getAttribute('data-theme') === 'alabaster' ? 'default' : 'dark',
    });
  }
  for (const el of nodes) {
    if (el.dataset.rendered === 'true') continue;
    const raw = decodeURIComponent(el.dataset.mermaid || '');
    if (!raw.trim()) continue;
    try {
      const id = `omnia-mmd-${++mermaidSeq}`;
      const { svg } = await mermaidModule.render(id, raw);
      el.innerHTML = svg;
      el.dataset.rendered = 'true';
    } catch {
      // Keep source fallback
    }
  }
}

function RichMessageBody(props: { content: string; streaming?: boolean }) {
  let bodyRef: HTMLDivElement | undefined;
  const html = createMemo(() => renderRichMarkdown(maskText(props.content, privacyMask())));

  createEffect(() => {
    html();
    if (bodyRef && !props.streaming) {
      void hydrateMermaidBlocks(bodyRef);
    }
  });

  return (
    <div
      ref={bodyRef}
      class={
        'om-prose ' +
        '[&_button.omnia-citation-chip]:inline-flex [&_button.omnia-citation-chip]:items-center [&_button.omnia-citation-chip]:px-1.5 [&_button.omnia-citation-chip]:mx-0.5 [&_button.omnia-citation-chip]:rounded-[4px] [&_button.omnia-citation-chip]:border [&_button.omnia-citation-chip]:border-[var(--accent-line)] [&_button.omnia-citation-chip]:bg-[var(--accent-soft)] [&_button.omnia-citation-chip]:text-[var(--accent-text)] [&_button.omnia-citation-chip]:font-mono [&_button.omnia-citation-chip]:text-[11px] [&_button.omnia-citation-chip]:leading-[1.45] [&_button.omnia-citation-chip]:cursor-pointer ' +
        '[&_.omnia-code-header]:flex [&_.omnia-code-header]:items-center [&_.omnia-code-header]:justify-between [&_.omnia-code-header]:h-[34px] [&_.omnia-code-header]:px-3 [&_.omnia-code-header]:border-b [&_.omnia-code-header]:border-[var(--line-1)] [&_.omnia-code-header]:bg-[var(--surface-1)] [&_.omnia-code-header]:text-[12px] [&_.omnia-code-header]:text-[var(--text-3)] ' +
        '[&_.omnia-code-tab]:px-2 [&_.omnia-code-tab]:py-0.5 [&_.omnia-code-tab]:rounded-[4px] [&_.omnia-code-tab]:text-[11.5px] [&_.omnia-code-tab]:text-[var(--text-2)] [&_.omnia-code-tab]:cursor-pointer [&_.omnia-code-tab.active]:bg-[var(--surface-3)] [&_.omnia-code-tab.active]:text-[var(--text-1)] ' +
        '[&_.omnia-code-btn]:px-2 [&_.omnia-code-btn]:py-0.5 [&_.omnia-code-btn]:rounded-[4px] [&_.omnia-code-btn]:text-[11.5px] [&_.omnia-code-btn]:text-[var(--text-2)] [&_.omnia-code-btn]:cursor-pointer [&_.omnia-code-btn:hover]:bg-[var(--surface-3)] [&_.omnia-code-btn:hover]:text-[var(--text-1)] ' +
        '[&_.omnia-math-copy-btn]:absolute [&_.omnia-math-copy-btn]:top-2 [&_.omnia-math-copy-btn]:right-2 [&_.omnia-math-copy-btn]:px-1.5 [&_.omnia-math-copy-btn]:py-0.5 [&_.omnia-math-copy-btn]:rounded-[4px] [&_.omnia-math-copy-btn]:border [&_.omnia-math-copy-btn]:border-[var(--line-2)] [&_.omnia-math-copy-btn]:bg-[var(--surface-2)] [&_.omnia-math-copy-btn]:text-[10.5px] [&_.omnia-math-copy-btn]:font-mono [&_.omnia-math-copy-btn]:text-[var(--text-3)] [&_.omnia-math-copy-btn]:cursor-pointer ' +
        '[&_.omnia-alert]:my-3 [&_.omnia-alert]:rounded-[10px] [&_.omnia-alert]:border [&_.omnia-alert]:border-[var(--line-2)] [&_.omnia-alert]:bg-[var(--surface-2)] [&_.omnia-alert]:px-3.5 [&_.omnia-alert]:py-2.5 [&_.omnia-alert-title]:text-[12px] [&_.omnia-alert-title]:font-semibold [&_.omnia-alert-title]:text-[var(--accent-text)] [&_.omnia-alert-title]:mb-1'
      }
      onClick={(e) =>
        handleRichMarkdownClick(e, {
          onCitationClick: openCitationSource,
          onNotify: flashNotice,
        })
      }
    >
      <div innerHTML={html()} />
      <Show when={props.streaming}>
        <span class="inline-block w-1.5 h-4 ml-1 align-middle rounded-sm bg-[var(--accent)] om-pulse" />
      </Show>
    </div>
  );
}

interface HomeStarter {
  id: string;
  labelEn: string;
  labelVi: string;
  prompt: string;
  icon: 'code' | 'globe' | 'compass' | 'sigma';
}

const HOME_STARTERS: HomeStarter[] = [
  {
    id: 'build',
    labelEn: 'Architect a full-stack Rust + SolidJS feature',
    labelVi: 'Thiết kế kiến trúc tính năng Rust + SolidJS',
    prompt:
      'Design an end-to-end architecture and implementation plan for a streaming local-first workspace indexer in Rust and SolidJS.',
    icon: 'code',
  },
  {
    id: 'research',
    labelEn: 'Run a cited deep research synthesis',
    labelVi: 'Nghiên cứu sâu và tổng hợp trích dẫn đa nguồn',
    prompt:
      '/research Compare modern Prefix KV-cache invalidation patterns and speculative decoding tradeoffs with citations.',
    icon: 'globe',
  },
  {
    id: 'audit',
    labelEn: 'Audit concurrency, SQLite WAL & edge cases',
    labelVi: 'Kiểm toán đồng thời, SQLite WAL & trường hợp biên',
    prompt:
      'Review our current workspace architecture for SQLite WAL lock contention, HTTP Origin checks, and async cancellation edge cases.',
    icon: 'compass',
  },
  {
    id: 'derive',
    labelEn: 'Derive math, physics, or KV-cache budgets',
    labelVi: 'Tính công thức toán, vật lý & ngân sách VRAM',
    prompt:
      'Derive the exact KV-cache memory footprint formula for GQA models at 128k context in FP16 vs FP8 with a worked numeric example.',
    icon: 'sigma',
  },
];

function StarterIcon(props: { kind: HomeStarter['icon'] }) {
  const cls = 'w-4 h-4 text-[var(--text-3)] group-hover:text-[var(--accent-text)] transition-colors shrink-0';
  return (
    <Show
      when={props.kind === 'code'}
      fallback={
        <Show
          when={props.kind === 'globe'}
          fallback={
            <Show when={props.kind === 'compass'} fallback={<Sigma class={cls} />}>
              <Compass class={cls} />
            </Show>
          }
        >
          <Globe class={cls} />
        </Show>
      }
    >
      <Code2 class={cls} />
    </Show>
  );
}

function TurnRow(props: { msg: ChatTurnMessage; index: number }) {
  const [thinkingOpen, setThinkingOpen] = createSignal(false);
  const [toolsOpen, setToolsOpen] = createSignal(false);
  const [copied, setCopied] = createSignal(false);
  const [editing, setEditing] = createSignal(false);
  const [editDraft, setEditDraft] = createSignal('');
  const [isComposingEdit, setIsComposingEdit] = createSignal(false);

  const isVi = () => langPref() === 'vi';

  const canvasArtifacts = createMemo(() =>
    props.msg.role === 'assistant' && !props.msg.streaming
      ? extractCanvasArtifacts(props.msg.content, props.msg.id)
      : [],
  );

  const branchCount = () => props.msg.branches?.length ?? 0;
  const activeBranchDisplay = () => (props.msg.activeBranchIdx ?? Math.max(0, branchCount() - 1)) + 1;

  const estimatedThinkTokens = createMemo(() =>
    props.msg.thinking ? Math.max(1, Math.ceil(props.msg.thinking.length / 4)) : 0,
  );

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(maskText(props.msg.content, privacyMask()));
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    } catch {
      flashNotice(isVi() ? 'Bảng nhớ tạm không khả dụng' : 'Clipboard unavailable');
    }
  };

  const handleQuoteBtw = () => {
    const sel = window.getSelection()?.toString().trim();
    const quoteText = sel && sel.length > 0 ? sel : props.msg.content.slice(0, 420);
    openQuoteBtw({
      text: quoteText,
      sourceLabel:
        props.msg.role === 'user'
          ? isVi()
            ? 'Prompt của bạn'
            : 'User prompt'
          : `${props.msg.model || 'Omnia'} · T${props.index}`,
      messageId: props.msg.id,
      surface: 'chat',
    });
  };

  const handleOpenInCanvas = () => {
    const detected = canvasArtifacts();
    if (detected.length > 0) {
      openCanvasArtifact(detected[0]);
      return;
    }
    openCanvasArtifact({
      id: `${props.msg.id}-md`,
      title: `Response T${props.index}`,
      kind: 'markdown',
      language: 'markdown',
      content: props.msg.content,
      sourceMsgId: props.msg.id,
    });
  };

  const handleStartEdit = () => {
    setEditDraft(props.msg.content);
    setEditing(true);
  };

  const handleSaveEdit = async () => {
    const next = editDraft().trim();
    setEditing(false);
    if (!next || next === props.msg.content.trim()) return;
    await editAndBranchMessage(props.index, next);
  };

  const userInitial = () => (isVi() ? 'B' : 'Y');

  return (
    <article
      data-turn-index={props.index}
      data-message-id={props.msg.id}
      data-message-role={props.msg.role}
      class="msg group flex flex-col gap-2 min-w-0 w-full"
    >
      <Show
        when={props.msg.role === 'user'}
        fallback={
          /* Assistant Message: PR#1 Editorial `.om-prose` + Warm Amber Diamond Avatar */
          <div class="flex flex-col gap-2.5 min-w-0">
            <div class="msg__head flex items-center justify-between gap-2 text-[13px]">
              <div class="flex items-center gap-2 min-w-0">
                <span
                  class="avatar avatar--accent grid place-items-center w-6 h-6 rounded-full bg-[var(--accent-soft)] text-[var(--accent-text)] shrink-0"
                  aria-hidden="true"
                >
                  <BrandMark size={13} />
                </span>
                <span class="msg__author font-semibold text-[var(--text-1)] truncate">
                  {props.msg.model || 'Omnia'}
                </span>
                <Show when={props.msg.effort}>
                  <span class="chip !h-[20px] !px-1.5 !text-[11px] capitalize">
                    {props.msg.effort}
                  </span>
                </Show>
                <time
                  class="msg__time text-[12px] text-[var(--text-3)] tabular-nums shrink-0"
                  datetime={new Date(props.msg.timestamp).toISOString()}
                >
                  {fmtTime(props.msg.timestamp)}
                </time>
              </div>
              <Show when={props.msg.durationMs}>
                <span class="font-mono text-[11.5px] text-[var(--text-3)] tabular-nums shrink-0">
                  {(props.msg.durationMs! / 1000).toFixed(1)}s
                </span>
              </Show>
            </div>

            {/* Collapsible Thinking Disclosure (<details>) */}
            <Show when={props.msg.thinking && props.msg.thinking.trim().length > 0}>
              <details
                open={thinkingOpen()}
                onToggle={(e) => setThinkingOpen(e.currentTarget.open)}
                class="rounded-[var(--r-3)] border border-[var(--line-1)] bg-[var(--surface-1)] overflow-hidden"
              >
                <summary class="flex items-center gap-2 h-9 px-3 text-[12.5px] font-medium text-[var(--text-2)] hover:text-[var(--text-1)] cursor-pointer select-none list-none [&::-webkit-details-marker]:hidden">
                  <ChevronRight
                    class="w-3.5 h-3.5 text-[var(--text-3)] transition-transform duration-150 shrink-0"
                    classList={{ 'rotate-90': thinkingOpen() }}
                  />
                  <Brain class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
                  <span>
                    {isVi() ? 'Đã suy luận' : 'Thought'}
                    {props.msg.thinkingDurationMs || props.msg.durationMs
                      ? ` · ${(((props.msg.thinkingDurationMs ?? props.msg.durationMs) || 0) / 1000).toFixed(1)}s`
                      : ''}
                  </span>
                  <span class="text-[11.5px] font-mono text-[var(--text-3)] tabular-nums ml-auto">
                    ~{estimatedThinkTokens()} tok
                  </span>
                </summary>
                <div class="px-3 pb-3 pt-1 border-t border-[var(--line-1)] text-[12.5px] text-[var(--text-2)] whitespace-pre-wrap leading-relaxed max-h-64 overflow-y-auto">
                  {maskText(props.msg.thinking!, privacyMask())}
                </div>
              </details>
            </Show>

            {/* Collapsible Tool-Call Disclosure + DiffCard */}
            <Show when={(props.msg.toolCalls ?? []).length > 0}>
              <details
                open={toolsOpen()}
                onToggle={(e) => setToolsOpen(e.currentTarget.open)}
                class="rounded-[var(--r-3)] border border-[var(--line-1)] bg-[var(--surface-1)] overflow-hidden"
              >
                <summary class="flex items-center gap-2 h-9 px-3 text-[12.5px] font-medium text-[var(--text-2)] hover:text-[var(--text-1)] cursor-pointer select-none list-none [&::-webkit-details-marker]:hidden">
                  <ChevronRight
                    class="w-3.5 h-3.5 text-[var(--text-3)] transition-transform duration-150 shrink-0"
                    classList={{ 'rotate-90': toolsOpen() }}
                  />
                  <Wrench class="w-3.5 h-3.5 text-[var(--text-3)] shrink-0" />
                  <span>
                    {props.msg.toolCalls!.length}{' '}
                    {isVi()
                      ? 'lệnh công cụ'
                      : props.msg.toolCalls!.length === 1
                        ? 'tool call'
                        : 'tool calls'}
                  </span>
                </summary>
                <div class="px-3 pb-3 pt-2 border-t border-[var(--line-1)] space-y-3">
                  <For each={props.msg.toolCalls}>
                    {(tc) => (
                      <div class="text-[12.5px]">
                        <div class="flex items-center justify-between gap-2">
                          <span class="inline-flex items-center gap-1.5 font-mono text-[12px] text-[var(--text-1)]">
                            <Show
                              when={tc.status === 'running'}
                              fallback={
                                tc.status === 'error' ? (
                                  <AlertTriangle class="w-3.5 h-3.5 text-[var(--danger)]" />
                                ) : (
                                  <Check class="w-3.5 h-3.5 text-[var(--ok)]" />
                                )
                              }
                            >
                              <Loader2 class="w-3.5 h-3.5 animate-spin text-[var(--accent-text)]" />
                            </Show>
                            <span>{tc.name}</span>
                          </span>
                          <Show when={tc.durationMs !== undefined}>
                            <span class="font-mono text-[11px] text-[var(--text-3)] tabular-nums">
                              {tc.durationMs}ms
                            </span>
                          </Show>
                        </div>
                        <Show when={tc.arguments}>
                          <div class="mt-1.5">
                            <StructuredPayloadView data={tc.arguments} compact />
                          </div>
                        </Show>
                        <Show when={tc.output}>
                          <div class="mt-1.5 max-h-48 overflow-auto">
                            <StructuredPayloadView data={tc.output} compact />
                          </div>
                        </Show>
                        <Show when={tc.diffPatch}>
                          <DiffCard patch={maskText(tc.diffPatch!, privacyMask())} path={tc.diffPath} />
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </details>
            </Show>

            {/* Cited Sources Strip */}
            <Show when={(props.msg.sources ?? []).length > 0}>
              <div class="flex flex-wrap gap-1.5">
                <For each={props.msg.sources}>
                  {(src) => (
                    <button
                      type="button"
                      onClick={() => openCitationSource(src.citationId)}
                      class="btn btn--sm !h-[26px]"
                    >
                      <span class="font-mono text-[11px] text-[var(--accent-text)]">[{src.citationId}]</span>
                      <span class="truncate max-w-[200px]">
                        {maskText(src.title || src.domain || src.url || src.citationId, privacyMask())}
                      </span>
                    </button>
                  )}
                </For>
              </div>
            </Show>

            <Show when={props.msg.error}>
              <div class="banner banner--danger text-[12.5px]">
                <AlertTriangle class="w-4 h-4 text-[var(--danger)] shrink-0 mt-0.5" />
                <span>{maskText(props.msg.error!, privacyMask())}</span>
              </div>
            </Show>

            {/* Borderless Editorial Markdown Body */}
            <RichMessageBody content={props.msg.content} streaming={props.msg.streaming} />

            {/* Auto-Detected Canvas Artifact Pills */}
            <Show when={canvasArtifacts().length > 0}>
              <div class="mt-1 flex flex-wrap gap-1.5">
                <For each={canvasArtifacts()}>
                  {(art) => (
                    <button
                      type="button"
                      onClick={() => openCanvasArtifact(art)}
                      class="btn btn--sm"
                    >
                      <FileCode2 class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                      <span>{art.title}</span>
                    </button>
                  )}
                </For>
              </div>
            </Show>

            {/* Related Follow-up Questions */}
            <Show when={(props.msg.relatedQuestions ?? []).length > 0}>
              <div class="mt-2 pt-3 border-t border-[var(--line-1)] space-y-0.5">
                <For each={props.msg.relatedQuestions}>
                  {(q) => (
                    <button
                      type="button"
                      onClick={() => void sendComposerMessage(q)}
                      class="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-[var(--r-2)] text-[13px] text-[var(--text-2)] hover:text-[var(--text-1)] hover:bg-[var(--surface-3)] text-left cursor-pointer transition-colors"
                    >
                      <span class="leading-snug">{q}</span>
                      <ArrowUpRight class="w-3.5 h-3.5 shrink-0 text-[var(--text-3)]" />
                    </button>
                  )}
                </For>
              </div>
            </Show>

            {/* Quiet Bottom Action Bar */}
            <Show when={!props.msg.streaming}>
              <div class="mt-1 flex flex-wrap items-center gap-1 text-[12px] text-[var(--text-3)] opacity-80 group-hover:opacity-100 focus-within:opacity-100 transition-opacity">
                <button
                  type="button"
                  onClick={() => void handleCopy()}
                  class="btn btn--ghost btn--sm"
                  title={isVi() ? 'Sao chép phản hồi' : 'Copy message'}
                >
                  <Show when={copied()} fallback={<Copy class="w-3 h-3" />}>
                    <Check class="w-3 h-3 text-[var(--ok)]" />
                  </Show>
                  <span>{copied() ? (isVi() ? 'Đã chép' : 'Copied') : (isVi() ? 'Chép' : 'Copy')}</span>
                </button>

                <Show when={branchCount() > 1}>
                  <div class="inline-flex items-center gap-0.5 px-1 text-[11.5px] tabular-nums text-[var(--text-2)]">
                    <button
                      type="button"
                      onClick={() => switchMessageBranch(props.index, -1)}
                      class="btn btn--ghost btn--icon btn--sm"
                      title={isVi() ? 'Nhánh trước' : 'Previous branch'}
                    >
                      <ChevronLeft class="w-3 h-3" />
                    </button>
                    <span>
                      {activeBranchDisplay()}/{branchCount()}
                    </span>
                    <button
                      type="button"
                      onClick={() => switchMessageBranch(props.index, 1)}
                      class="btn btn--ghost btn--icon btn--sm"
                      title={isVi() ? 'Nhánh sau' : 'Next branch'}
                    >
                      <ChevronRight class="w-3 h-3" />
                    </button>
                  </div>
                </Show>

                <button
                  type="button"
                  onClick={() => void regenerateAssistantTurn(props.index)}
                  class="btn btn--ghost btn--sm"
                  title={isVi() ? 'Tạo lại phản hồi' : 'Regenerate response'}
                >
                  <RefreshCw class="w-3 h-3" />
                  <span>{isVi() ? 'Tạo lại' : 'Regenerate'}</span>
                </button>

                <button
                  type="button"
                  onClick={handleQuoteBtw}
                  class="btn btn--ghost btn--sm"
                  title={isVi() ? 'Mở luồng Quote & BTW' : 'Open Quote & BTW side-thread'}
                >
                  <MessageSquareQuote class="w-3 h-3" />
                  <span>Quote &amp; BTW</span>
                </button>

                <button
                  type="button"
                  onClick={handleOpenInCanvas}
                  class="btn btn--ghost btn--sm"
                  title={isVi() ? 'Mở trong Artifact Canvas' : 'Open in Artifact Canvas'}
                >
                  <LayoutPanelLeft class="w-3 h-3" />
                  <span>{isVi() ? 'Mở Canvas' : 'Open in Canvas'}</span>
                </button>

                <button
                  type="button"
                  onClick={() => void openRewindPreview(props.msg.turnIdx ?? props.index)}
                  class="btn btn--ghost btn--sm"
                  title={isVi() ? 'Quay lại lượt này' : 'Rewind to this turn'}
                >
                  <History class="w-3 h-3" />
                  <span>{isVi() ? 'Quay lại' : 'Rewind'}</span>
                </button>
              </div>
            </Show>
          </div>
        }
      >
        {/* User Message: PR#1 `.msg` + `.msg__head` + `.msg__bubble` */}
        <div class="flex flex-col gap-2 min-w-0">
          <div class="msg__head flex items-center justify-between gap-2 text-[13px]">
            <div class="flex items-center gap-2 min-w-0">
              <span
                class="avatar grid place-items-center w-6 h-6 rounded-full bg-[var(--surface-4)] text-[var(--text-2)] text-[11px] font-semibold shrink-0"
                aria-hidden="true"
              >
                {userInitial()}
              </span>
              <span class="msg__author font-semibold text-[var(--text-1)]">
                {isVi() ? 'Bạn' : 'You'}
              </span>
              <time
                class="msg__time text-[12px] text-[var(--text-3)] tabular-nums"
                datetime={new Date(props.msg.timestamp).toISOString()}
              >
                {fmtTime(props.msg.timestamp)}
              </time>
            </div>
            <Show when={!editing()}>
              <div class="flex items-center gap-1 opacity-0 group-hover:opacity-100 focus-within:opacity-100 transition-opacity">
                <button
                  type="button"
                  onClick={handleStartEdit}
                  class="btn btn--ghost btn--sm"
                  title={isVi() ? 'Sửa & rẽ nhánh từ tin nhắn này' : 'Edit & branch from this message'}
                >
                  <Edit3 class="w-3 h-3" />
                  <span>{isVi() ? 'Sửa' : 'Edit'}</span>
                </button>
                <button
                  type="button"
                  onClick={() => void openRewindPreview(props.msg.turnIdx ?? props.index)}
                  class="btn btn--ghost btn--sm"
                  title={isVi() ? 'Quay lại lượt này' : 'Rewind to this turn'}
                >
                  <History class="w-3 h-3" />
                  <span>{isVi() ? 'Quay lại' : 'Rewind'}</span>
                </button>
              </div>
            </Show>
          </div>

          <Show
            when={!editing()}
            fallback={
              <div class="w-full rounded-[var(--r-4)] border border-[var(--line-2)] bg-[var(--surface-2)] p-3 space-y-2 shadow-[inset_0_1px_0_var(--highlight)]">
                <textarea
                  rows={3}
                  value={editDraft()}
                  onCompositionStart={() => setIsComposingEdit(true)}
                  onCompositionEnd={() => setIsComposingEdit(false)}
                  onInput={(e) => setEditDraft(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || isComposingEdit() || e.keyCode === 229 || e.key === 'Process') return;
                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                      e.preventDefault();
                      void handleSaveEdit();
                    } else if (e.key === 'Escape') {
                      setEditing(false);
                    }
                  }}
                  class="textarea text-[14px]"
                />
                <div class="flex items-center justify-end gap-1.5">
                  <button type="button" onClick={() => setEditing(false)} class="btn btn--ghost btn--sm">
                    {isVi() ? 'Hủy' : 'Cancel'}
                  </button>
                  <button type="button" onClick={() => void handleSaveEdit()} class="btn btn--primary btn--sm">
                    {isVi() ? 'Rẽ nhánh & Gửi' : 'Branch & Send'}
                  </button>
                </div>
              </div>
            }
          >
            <div class="msg__bubble px-4 py-3 rounded-[var(--r-4)] border border-[var(--line-1)] bg-[var(--surface-2)] shadow-[inset_0_1px_0_var(--highlight)] text-[var(--text-1)] text-[15px] leading-[1.65] whitespace-pre-wrap break-words">
              {maskText(props.msg.content, privacyMask())}

              <Show when={(props.msg.attachments ?? []).length > 0}>
                <div class="mt-2.5 pt-2.5 border-t border-[var(--line-1)] flex flex-wrap gap-2">
                  <For each={props.msg.attachments}>
                    {(att) => (
                      <span
                        class="inline-flex items-center gap-1.5 h-7 px-2.5 rounded-[var(--r-2)] border text-[12px]"
                        classList={{
                          'border-[var(--info-line)] bg-[var(--info-soft)] text-[var(--text-1)]':
                            att.placement === 'inline',
                          'border-[var(--line-2)] bg-[var(--surface-3)] text-[var(--text-1)]':
                            att.placement !== 'inline',
                        }}
                      >
                        <Paperclip
                          class="w-3 h-3 shrink-0"
                          classList={{
                            'text-[var(--info)]': att.placement === 'inline',
                            'text-[var(--text-3)]': att.placement !== 'inline',
                          }}
                        />
                        <span class="truncate max-w-[180px]">{att.name}</span>
                        <span class="font-mono text-[11px] text-[var(--text-3)] tabular-nums">
                          {fmtBytes(att.sizeBytes)}
                        </span>
                      </span>
                    )}
                  </For>
                </div>
              </Show>
            </div>
          </Show>
        </div>
      </Show>
    </article>
  );
}

export function Transcript() {
  let scrollRef: HTMLDivElement | undefined;
  const [atBottom, setAtBottom] = createSignal(true);
  const [selectionPill, setSelectionPill] = createSignal<{
    text: string;
    x: number;
    y: number;
    messageId?: string;
  } | null>(null);

  const isVi = () => langPref() === 'vi';

  const scrollToBottom = (smooth = false) => {
    if (!scrollRef) return;
    scrollRef.scrollTo({
      top: scrollRef.scrollHeight,
      behavior: smooth ? 'smooth' : 'auto',
    });
  };

  createEffect(() => {
    const len = messages.length;
    const lastContent = len > 0 ? messages[len - 1]?.content : '';
    const lastThink = len > 0 ? messages[len - 1]?.thinking : '';
    void lastContent;
    void lastThink;
    if (atBottom() && len > 0) {
      queueMicrotask(() => scrollToBottom(false));
    }
  });

  const handleScroll = () => {
    if (!scrollRef) return;
    const distance = scrollRef.scrollHeight - scrollRef.scrollTop - scrollRef.clientHeight;
    setAtBottom(distance < 72);
    if (selectionPill()) setSelectionPill(null);
  };

  const inspectTextSelection = () => {
    if (!scrollRef || typeof window === 'undefined') {
      setSelectionPill(null);
      return;
    }
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
      setSelectionPill(null);
      return;
    }
    const text = sel.toString().trim();
    if (text.length < 3) {
      setSelectionPill(null);
      return;
    }
    const range = sel.getRangeAt(0);
    const containerNode = range.commonAncestorContainer;
    if (!scrollRef.contains(containerNode)) {
      setSelectionPill(null);
      return;
    }
    const rect = range.getBoundingClientRect();
    if (!rect || (rect.width === 0 && rect.height === 0)) {
      setSelectionPill(null);
      return;
    }
    const anchorEl =
      containerNode.nodeType === Node.ELEMENT_NODE
        ? (containerNode as HTMLElement)
        : containerNode.parentElement;
    const msgId = anchorEl?.closest<HTMLElement>('[data-message-id]')?.dataset.messageId;
    setSelectionPill({
      text: text.slice(0, 600),
      x: Math.max(80, Math.min(window.innerWidth - 80, rect.left + rect.width / 2)),
      y: Math.max(52, rect.top - 40),
      messageId: msgId,
    });
  };

  onMount(() => {
    const onDocSelection = () => {
      const sel = window.getSelection();
      if (!sel || sel.isCollapsed || !sel.toString().trim()) {
        setSelectionPill(null);
      }
    };
    document.addEventListener('selectionchange', onDocSelection);
    onCleanup(() => document.removeEventListener('selectionchange', onDocSelection));
  });

  return (
    <div class="relative flex-1 min-h-0 flex flex-col overflow-hidden">
      <Show
        when={messages.length > 0}
        fallback={
          /* PR#1 Calm Centered Empty State + 4 Quiet Starters + 2 Action Pills */
          <div
            data-testid="chat-home-empty"
            class="flex-1 overflow-y-auto flex flex-col items-center justify-center px-6 py-10"
          >
            <div class="w-full max-w-[540px] flex flex-col items-center text-center">
              <div class="empty__icon mb-4 !text-[var(--accent-text)]">
                <BrandMark size={22} />
              </div>
              <h1
                class="text-[22px] sm:text-[24px] font-semibold tracking-[-0.015em] text-[var(--text-1)] mb-6"
                style={{ 'font-family': 'var(--font-display)' }}
              >
                {isVi() ? 'Hôm nay chúng ta xây gì?' : 'What shall we build today?'}
              </h1>

              <div class="w-full max-w-[500px] space-y-1 mb-5">
                <For each={HOME_STARTERS}>
                  {(starter) => (
                    <button
                      type="button"
                      onClick={() => void sendComposerMessage(starter.prompt)}
                      class="group w-full flex items-center gap-3 px-3.5 py-2.5 rounded-[var(--r-3)] text-[13.5px] text-[var(--text-2)] hover:text-[var(--text-1)] hover:bg-[var(--surface-3)] text-left cursor-pointer transition-colors"
                    >
                      <StarterIcon kind={starter.icon} />
                      <span class="leading-snug">
                        {isVi() ? starter.labelVi : starter.labelEn}
                      </span>
                    </button>
                  )}
                </For>
              </div>

              <div class="flex flex-wrap items-center justify-center gap-2">
                <button
                  type="button"
                  data-testid="empty-insert-formula-btn"
                  onClick={() => window.dispatchEvent(new CustomEvent('omnia:open-formula-popover'))}
                  class="btn"
                >
                  <Sigma class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                  <span>{isVi() ? 'Chèn công thức' : 'Insert formula'}</span>
                </button>
                <button
                  type="button"
                  data-testid="empty-attach-file-btn"
                  onClick={() => window.dispatchEvent(new CustomEvent('omnia:trigger-attach'))}
                  class="btn"
                >
                  <Paperclip class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Đính kèm tệp' : 'Attach file'}</span>
                </button>
              </div>
            </div>
          </div>
        }
      >
        <div
          ref={scrollRef}
          data-testid="chat-transcript-scroll"
          onScroll={handleScroll}
          onMouseUp={() => setTimeout(inspectTextSelection, 10)}
          onKeyUp={() => setTimeout(inspectTextSelection, 10)}
          class="flex-1 min-h-0 overflow-y-auto"
        >
          <div class="thread flex flex-col gap-6 w-full max-w-[800px] mx-auto px-5 sm:px-8 py-6">
            <For each={messages}>
              {(msg, idx) => <TurnRow msg={msg} index={idx()} />}
            </For>
          </div>
        </div>

        <Show when={!atBottom() || isStreaming()}>
          <Show when={!atBottom()}>
            <button
              type="button"
              onClick={() => {
                setAtBottom(true);
                scrollToBottom(true);
              }}
              class="popover absolute bottom-4 left-1/2 -translate-x-1/2 px-3 py-1.5 flex items-center gap-1.5 text-[12px] text-[var(--text-1)] hover:bg-[var(--surface-3)] cursor-pointer z-20"
            >
              <ArrowDown class="w-3.5 h-3.5 text-[var(--accent-text)]" />
              <span>{isVi() ? 'Cuộn xuống cuối' : 'Jump to latest'}</span>
            </button>
          </Show>
        </Show>
      </Show>

      {/* Floating Ask BTW pill on real text selection */}
      <Show when={selectionPill()}>
        {(pill) => (
          <button
            type="button"
            data-testid="floating-ask-btw"
            style={{
              position: 'fixed',
              left: `${pill().x}px`,
              top: `${pill().y}px`,
              transform: 'translateX(-50%)',
            }}
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => {
              const p = pill();
              setSelectionPill(null);
              openQuoteBtw({
                text: p.text,
                sourceLabel: isVi() ? 'Đoạn trích đã chọn' : 'Selected quote',
                messageId: p.messageId,
                surface: 'chat',
              });
            }}
            class="popover z-50 px-3 py-1.5 flex items-center gap-1.5 text-[12px] font-medium text-[var(--text-1)] hover:bg-[var(--surface-3)] cursor-pointer"
          >
            <MessageSquareQuote class="w-3.5 h-3.5 text-[var(--accent-text)]" />
            <span>Ask BTW</span>
          </button>
        )}
      </Show>
    </div>
  );
}
