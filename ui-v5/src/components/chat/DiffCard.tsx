import { For, Show, createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import { Check, Copy, MessageSquarePlus, Send, Trash2 } from 'lucide-solid';
import { FileDiff, parsePatchFiles } from '@pierre/diffs';
import { langPref } from '@/i18n';
import { composerDraft, flashNotice, setComposerDraft, themePref } from '@/state/studio';

interface AnnotatedDiffLine {
  index: number;
  raw: string;
  kind: 'add' | 'del' | 'hunk' | 'meta' | 'ctx';
  oldLine: number | null;
  newLine: number | null;
  anchor: string;
}

interface InlineDiffComment {
  id: string;
  lineIndex: number;
  anchor: string;
  lineText: string;
  comment: string;
}

function parseAnnotatedPatchLines(patch: string): AnnotatedDiffLine[] {
  const lines = patch.split(/\r?\n/);
  const out: AnnotatedDiffLine[] = [];
  let oldNum = 0;
  let newNum = 0;
  let inHunk = false;

  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i];
    const hunkMatch = /^@@\s+-(\d+)(?:,\d+)?\s+\+(\d+)(?:,\d+)?\s+@@/.exec(raw);
    if (hunkMatch) {
      oldNum = Number(hunkMatch[1]);
      newNum = Number(hunkMatch[2]);
      inHunk = true;
      out.push({
        index: i,
        raw,
        kind: 'hunk',
        oldLine: null,
        newLine: null,
        anchor: `Hunk -${oldNum}/+${newNum}`,
      });
      continue;
    }
    if (raw.startsWith('+++') || raw.startsWith('---') || raw.startsWith('diff ') || raw.startsWith('index ')) {
      out.push({ index: i, raw, kind: 'meta', oldLine: null, newLine: null, anchor: `L${i + 1}` });
      continue;
    }
    if (raw.startsWith('+')) {
      const n = inHunk ? newNum++ : i + 1;
      out.push({ index: i, raw, kind: 'add', oldLine: null, newLine: n, anchor: `+L${n}` });
      continue;
    }
    if (raw.startsWith('-')) {
      const o = inHunk ? oldNum++ : i + 1;
      out.push({ index: i, raw, kind: 'del', oldLine: o, newLine: null, anchor: `-L${o}` });
      continue;
    }
    const o = inHunk ? oldNum++ : null;
    const n = inHunk ? newNum++ : i + 1;
    out.push({ index: i, raw, kind: 'ctx', oldLine: o, newLine: n, anchor: `L${n ?? i + 1}` });
  }
  return out;
}

function resolveDiffTheme(pref: string): 'github-light' | 'github-dark' {
  if (pref === 'alabaster') return 'github-light';
  if (pref === 'system' && typeof window !== 'undefined') {
    if (window.matchMedia('(prefers-color-scheme: light)').matches) return 'github-light';
  }
  return 'github-dark';
}

export function DiffCard(props: { patch: string; path?: string }) {
  let hostRef: HTMLDivElement | undefined;
  const [fallbackMode, setFallbackMode] = createSignal(false);
  const [reviewMode, setReviewMode] = createSignal(false);
  const [activeLineIdx, setActiveLineIdx] = createSignal<number | null>(null);
  const [draftComment, setDraftComment] = createSignal('');
  const [isComposingNote, setIsComposingNote] = createSignal(false);
  const [comments, setComments] = createSignal<InlineDiffComment[]>([]);
  const [copied, setCopied] = createSignal(false);

  const isVi = () => langPref() === 'vi';

  const annotatedLines = createMemo(() => parseAnnotatedPatchLines(props.patch || ''));
  const diffStats = createMemo(() => {
    let added = 0;
    let removed = 0;
    for (const line of annotatedLines()) {
      if (line.kind === 'add') added += 1;
      else if (line.kind === 'del') removed += 1;
    }
    return { added, removed };
  });

  const showInteractiveLines = () => fallbackMode() || reviewMode();

  const commentsForLine = (lineIndex: number) =>
    comments().filter((c) => c.lineIndex === lineIndex);

  const addLineComment = (line: AnnotatedDiffLine) => {
    const body = draftComment().trim();
    if (!body) return;
    const entry: InlineDiffComment = {
      id: `dc-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      lineIndex: line.index,
      anchor: line.anchor,
      lineText: line.raw,
      comment: body,
    };
    setComments((prev) => [...prev, entry]);
    setDraftComment('');
    setActiveLineIdx(null);
  };

  const removeComment = (id: string) => {
    setComments((prev) => prev.filter((c) => c.id !== id));
  };

  const sendCommentsToComposer = () => {
    const list = comments();
    if (list.length === 0) return;
    const targetPath = props.path || 'patch diff';
    const block = [
      `Diff review comments for \`${targetPath}\`:`,
      ...list.map((c) => {
        const snippet = c.lineText.trim().slice(0, 120);
        return `- [${c.anchor}] \`${snippet || '(blank line)'}\`: ${c.comment}`;
      }),
    ].join('\n');
    const existing = composerDraft().trim();
    setComposerDraft(existing ? `${existing}\n\n${block}\n` : `${block}\n`);
    flashNotice(
      isVi()
        ? `Đã thêm ${list.length} ghi chú diff vào ô soạn thảo`
        : `Added ${list.length} diff review note${list.length === 1 ? '' : 's'} to Composer`,
    );
  };

  const handleCopyPatch = async () => {
    try {
      await navigator.clipboard.writeText(props.patch || '');
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    } catch {
      flashNotice(isVi() ? 'Không thể truy cập bảng nhớ tạm' : 'Clipboard unavailable');
    }
  };

  createEffect(() => {
    const patch = props.patch;
    const theme = themePref();
    if (!hostRef || !patch) return;

    let instance: FileDiff | null = null;
    try {
      const parsed = parsePatchFiles(patch);
      const firstFile = parsed?.[0]?.files?.[0];
      if (!firstFile) {
        setFallbackMode(true);
        return;
      }
      setFallbackMode(false);
      hostRef.innerHTML = '';
      instance = new FileDiff({
        theme: resolveDiffTheme(theme),
        diffStyle: 'unified',
        overflow: 'wrap',
        disableFileHeader: true,
      });
      instance.render({
        fileDiff: firstFile,
        fileContainer: hostRef,
      });
    } catch {
      setFallbackMode(true);
    }

    onCleanup(() => {
      try {
        instance?.cleanUp();
      } catch {
        // ignore cleanup errors
      }
    });
  });

  return (
    <div
      data-testid="diff-card"
      class="card mt-2.5 overflow-hidden bg-[var(--code-bg)] border-[var(--line-1)]"
    >
      <div class="flex flex-wrap items-center justify-between gap-2 px-3 py-1.5 border-b border-[var(--line-1)] bg-[var(--surface-1)] text-[12px] text-[var(--text-2)]">
        <div class="flex items-center gap-2 min-w-0">
          <span class="font-mono text-[12px] font-medium text-[var(--text-1)] truncate">
            {props.path || 'patch.diff'}
          </span>
          <span class="font-mono text-[11px] tabular-nums shrink-0 flex items-center gap-1.5">
            <span class="status status--ok !h-[18px] !px-1.5 !text-[11px]">+{diffStats().added}</span>
            <span class="status status--danger !h-[18px] !px-1.5 !text-[11px]">-{diffStats().removed}</span>
          </span>
        </div>
        <div class="flex items-center gap-1 shrink-0">
          <button
            type="button"
            data-testid="diff-inline-review-toggle"
            aria-pressed={showInteractiveLines()}
            onClick={() => setReviewMode((v) => !v)}
            class="btn btn--ghost btn--sm"
            title={isVi() ? 'Nhấp vào dòng diff để thêm ghi chú' : 'Click any diff line to attach an inline review note'}
          >
            <MessageSquarePlus class="w-3.5 h-3.5" />
            <span>
              {isVi() ? 'Ghi chú' : 'Note'}
              {comments().length > 0 ? ` (${comments().length})` : ''}
            </span>
          </button>
          <Show when={comments().length > 0}>
            <button
              type="button"
              data-testid="diff-send-comments-btn"
              onClick={sendCommentsToComposer}
              class="btn btn--primary btn--sm"
              title={isVi() ? 'Gửi ghi chú diff sang ô soạn thảo' : 'Send inline diff comments to Composer'}
            >
              <Send class="w-3 h-3" />
              <span>{isVi() ? `Gửi ${comments().length}` : `Send ${comments().length}`}</span>
            </button>
          </Show>
          <button
            type="button"
            onClick={() => void handleCopyPatch()}
            class="btn btn--ghost btn--sm"
            title={isVi() ? 'Sao chép raw diff' : 'Copy raw diff'}
          >
            <Show when={copied()} fallback={<Copy class="w-3 h-3" />}>
              <Check class="w-3 h-3 text-[var(--ok)]" />
            </Show>
            <span>{copied() ? (isVi() ? 'Đã chép' : 'Copied') : (isVi() ? 'Chép' : 'Copy')}</span>
          </button>
        </div>
      </div>

      <div
        ref={hostRef}
        class="overflow-x-auto bg-[var(--code-bg)]"
        style={{ 'font-family': 'var(--font-mono)', 'font-size': '12.5px', 'line-height': '1.65' }}
        classList={{ hidden: showInteractiveLines() }}
      />

      <Show when={showInteractiveLines()}>
        <div
          data-testid="diff-interactive-lines"
          class="font-mono overflow-x-auto divide-y divide-[var(--line-1)] bg-[var(--code-bg)]"
          style={{ 'font-size': '12.5px', 'line-height': '1.65' }}
        >
          <For each={annotatedLines()}>
            {(line) => {
              const lineComments = () => commentsForLine(line.index);
              const isCommenting = () => activeLineIdx() === line.index;
              const isCommentable = line.kind !== 'meta';
              return (
                <div>
                  <div
                    role={isCommentable ? 'button' : undefined}
                    tabIndex={isCommentable ? 0 : undefined}
                    onClick={() => {
                      if (!isCommentable) return;
                      if (activeLineIdx() === line.index) {
                        setActiveLineIdx(null);
                      } else {
                        setActiveLineIdx(line.index);
                        setDraftComment('');
                      }
                    }}
                    onKeyDown={(e) => {
                      if (!isCommentable) return;
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        setActiveLineIdx(activeLineIdx() === line.index ? null : line.index);
                      }
                    }}
                    class="group flex items-start gap-2 px-2.5 py-0.5 whitespace-pre-wrap break-all transition-colors"
                    classList={{
                      'cursor-pointer hover:bg-[var(--surface-3)]': isCommentable,
                      'text-[var(--ok)] bg-[var(--ok-soft)]': line.kind === 'add',
                      'text-[var(--danger)] bg-[var(--danger-soft)]': line.kind === 'del',
                      'text-[var(--accent-text)] bg-[var(--surface-1)]': line.kind === 'hunk',
                      'text-[var(--text-3)]': line.kind === 'meta',
                      'text-[var(--text-2)]': line.kind === 'ctx',
                    }}
                  >
                    <span class="w-8 shrink-0 text-right select-none text-[11px] text-[var(--text-3)] tabular-nums">
                      {line.oldLine ?? ''}
                    </span>
                    <span class="w-8 shrink-0 text-right select-none text-[11px] text-[var(--text-3)] tabular-nums">
                      {line.newLine ?? ''}
                    </span>
                    <span class="w-3.5 shrink-0 select-none text-[11px] text-[var(--text-3)] opacity-0 group-hover:opacity-100">
                      {isCommentable ? '+' : ''}
                    </span>
                    <span class="flex-1 min-w-0">{line.raw || ' '}</span>
                    <Show when={lineComments().length > 0}>
                      <span class="chip chip--accent !h-[18px] !px-1.5 !text-[10.5px] shrink-0 tabular-nums">
                        {lineComments().length} {isVi() ? 'ghi chú' : lineComments().length === 1 ? 'note' : 'notes'}
                      </span>
                    </Show>
                  </div>

                  <Show when={lineComments().length > 0}>
                    <div class="px-8 py-2 space-y-1.5 bg-[var(--surface-1)] border-t border-[var(--line-1)] font-sans">
                      <For each={lineComments()}>
                        {(c) => (
                          <div class="card flex items-start justify-between gap-2 px-2.5 py-1.5 border-[var(--line-2)] text-[12px]">
                            <div class="min-w-0">
                              <span class="chip chip--mono chip--accent !h-[18px] !px-1.5 !text-[10.5px] mr-1.5">
                                {c.anchor}
                              </span>
                              <span class="text-[var(--text-1)] whitespace-pre-wrap break-words">
                                {c.comment}
                              </span>
                            </div>
                            <button
                              type="button"
                              onClick={() => removeComment(c.id)}
                              class="btn btn--ghost btn--icon btn--sm text-[var(--text-3)] hover:text-[var(--danger)] shrink-0"
                              title={isVi() ? 'Xóa ghi chú' : 'Remove inline note'}
                            >
                              <Trash2 class="w-3 h-3" />
                            </button>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>

                  <Show when={isCommenting()}>
                    <div class="px-8 py-2.5 bg-[var(--surface-1)] border-t border-[var(--line-2)] flex flex-col gap-2 font-sans">
                      <div class="text-[11.5px] text-[var(--text-2)]">
                        {isVi() ? 'Ghi chú tại' : 'Note on'}{' '}
                        <span class="chip chip--mono !h-[18px] !px-1.5">{line.anchor}</span>
                      </div>
                      <textarea
                        rows={2}
                        value={draftComment()}
                        placeholder={
                          isVi()
                            ? 'Viết nhận xét cho dòng này (Ctrl+Enter để lưu)...'
                            : 'Write an inline review comment (Ctrl+Enter to save)...'
                        }
                        onCompositionStart={() => setIsComposingNote(true)}
                        onCompositionEnd={() => setIsComposingNote(false)}
                        onInput={(e) => setDraftComment(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (e.isComposing || isComposingNote() || e.keyCode === 229 || e.key === 'Process') {
                            return;
                          }
                          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                            e.preventDefault();
                            addLineComment(line);
                          } else if (e.key === 'Escape') {
                            setActiveLineIdx(null);
                          }
                        }}
                        class="textarea text-[12.5px] !min-h-[56px] py-1.5"
                      />
                      <div class="flex items-center justify-end gap-1.5">
                        <button
                          type="button"
                          class="btn btn--ghost btn--sm"
                          onClick={() => setActiveLineIdx(null)}
                        >
                          {isVi() ? 'Hủy' : 'Cancel'}
                        </button>
                        <button
                          type="button"
                          class="btn btn--primary btn--sm"
                          onClick={() => addLineComment(line)}
                        >
                          {isVi() ? 'Lưu ghi chú' : 'Save note'}
                        </button>
                      </div>
                    </div>
                  </Show>
                </div>
              );
            }}
          </For>
        </div>
      </Show>
    </div>
  );
}
