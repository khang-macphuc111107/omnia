import { For, Show, createEffect, createSignal } from 'solid-js';
import { ArrowUp, ArrowUpRight, BookPlus, MessageSquareQuote, Plus, Trash2, X } from 'lucide-solid';
import { api } from '@/api/client';
import { langPref } from '@/i18n';
import {
  activeBtwQuote,
  activeBtwThreadId,
  activeSessionId,
  btwDrawerOpen,
  btwThreads,
  closeAuxPane,
  flashNotice,
  modelConfig,
  privacyMask,
  setActiveBtwThreadId,
  setBtwDrawerOpen,
  setBtwThreads,
  setComposerDraft,
} from '@/state/studio';
import type { BtwThread } from '@/types';
import { handleRichMarkdownClick, renderRichMarkdown } from '@/utils/markdown';
import { maskText } from '@/utils/privacy';

export function QuoteBtwDrawer(props: { embedded?: boolean } = {}) {
  const [question, setQuestion] = createSignal('');
  const [isComposing, setIsComposing] = createSignal(false);
  const [loading, setLoading] = createSignal(false);
  const [statusNote, setStatusNote] = createSignal('');

  const isVi = () => langPref() === 'vi';
  const activeThread = () => btwThreads.find((t) => t.id === activeBtwThreadId()) ?? null;

  createEffect(() => {
    if (props.embedded || btwDrawerOpen()) {
      const q = activeBtwQuote();
      if (q) {
        const scopeId = q.surface === 'notebook' ? q.notebookId || 'nb-default' : activeSessionId();
        void api.listBtw(scopeId, q.surface).then((res) => {
          if (res.ok && Array.isArray(res.data.threads)) {
            setBtwThreads(res.data.threads);
          }
        });
      }
    }
  });

  const handleAsk = async () => {
    const qText = question().trim();
    const quote = activeBtwQuote();
    if (!qText || !quote || loading()) return;
    setLoading(true);
    setStatusNote('');
    setQuestion('');

    const currentThread = activeThread();
    if (currentThread) {
      const res = await api.appendBtw(
        currentThread.id,
        qText,
        modelConfig.subagentModel,
        modelConfig.subagentEffort,
      );
      if (res.ok && res.data.thread) {
        setBtwThreads(btwThreads.map((t) => (t.id === res.data.thread!.id ? res.data.thread! : t)));
      } else if (!res.ok) {
        setStatusNote(`${isVi() ? 'Hỏi tiếp' : 'Follow-up'} (${res.error.code}): ${res.error.message}`);
      }
    } else {
      const res = await api.askBtw({
        surface: quote.surface,
        session_id: quote.surface === 'chat' ? activeSessionId() : undefined,
        notebook_id: quote.surface === 'notebook' ? quote.notebookId : undefined,
        quote: {
          text: quote.text,
          source_label: quote.sourceLabel,
          message_id: quote.messageId,
        },
        question: qText,
        model: modelConfig.subagentModel,
        effort: modelConfig.subagentEffort,
      });

      if (res.ok && res.data.thread) {
        setBtwThreads([res.data.thread, ...btwThreads]);
        setActiveBtwThreadId(res.data.thread.id);
      } else {
        const localThread: BtwThread = {
          id: `btw-${Date.now()}`,
          surface: quote.surface,
          session_id: activeSessionId(),
          notebook_id: quote.notebookId,
          quote: { text: quote.text, source_label: quote.sourceLabel },
          messages: [
            { id: `bu-${Date.now()}`, role: 'user', content: qText },
            {
              id: `ba-${Date.now() + 1}`,
              role: 'assistant',
              content: res.ok
                ? String(res.data.answer ?? '')
                : `Side-thread note (${res.error.code}): ${res.error.message}`,
              model: modelConfig.subagentModel,
            },
          ],
        };
        setBtwThreads([localThread, ...btwThreads]);
        setActiveBtwThreadId(localThread.id);
      }
    }
    setLoading(false);
  };

  const handlePromoteToSource = async (thread: BtwThread) => {
    const title = `BTW: ${thread.quote.source_label || thread.quote.text.slice(0, 42)}`;
    const notebookId = thread.notebook_id || activeBtwQuote()?.notebookId;
    let res = await api.safeJson<Record<string, unknown>>(
      `/api/btw/${encodeURIComponent(thread.id)}/promote`,
      {
        method: 'POST',
        body: JSON.stringify({ btw_id: thread.id, notebook_id: notebookId, title }),
      },
    );
    if (!res.ok && (res.error.status === 404 || res.error.status === 405)) {
      res = await api.promoteBtw(thread.id, title);
    }
    if (!res.ok && notebookId) {
      const bodyMd = `> ${thread.quote.text}\n\n${thread.messages
        .map((m) => `**${m.role.toUpperCase()}**: ${m.content}`)
        .join('\n\n')}`;
      const fallback = await api.ingestSource(notebookId, `${title.replace(/[^a-zA-Z0-9._ -]/g, '_')}.md`, bodyMd);
      if (fallback.ok) {
        res = { ok: true, data: fallback.data as Record<string, unknown> };
      }
    }
    if (res.ok) {
      setBtwThreads(btwThreads.map((t) => (t.id === thread.id ? { ...t, promoted: true } : t)));
      if (typeof window !== 'undefined') {
        window.dispatchEvent(
          new CustomEvent('omnia:atelier-refresh-sources', { detail: { notebookId, btwId: thread.id } }),
        );
      }
      flashNotice(isVi() ? 'Đã lưu luồng BTW vào Nguồn sổ tay' : 'Promoted BTW thread to Notebook Source');
      setStatusNote('');
    } else {
      setStatusNote(`Promote (${res.error.code}): ${res.error.message}`);
    }
  };

  const handlePromoteToComposer = (thread: BtwThread) => {
    const summary = thread.messages.map((m) => `**${m.role.toUpperCase()}**: ${m.content}`).join('\n');
    setComposerDraft(`> ${thread.quote.text}\n\n[Promoted BTW]\n${summary}\n`);
    if (!props.embedded) setBtwDrawerOpen(false);
    flashNotice(isVi() ? 'Đã chèn luồng BTW vào ô soạn thảo' : 'Inserted BTW thread into Composer');
  };

  const handleDeleteThread = async (thread: BtwThread) => {
    let res = await api.safeJson<Record<string, unknown>>(`/api/btw/${encodeURIComponent(thread.id)}`, {
      method: 'DELETE',
    });
    if (!res.ok && (res.error.status === 404 || res.error.status === 405)) {
      res = await api.safeJson<Record<string, unknown>>('/api/btw/delete', {
        method: 'POST',
        body: JSON.stringify({ btw_id: thread.id, id: thread.id }),
      });
    }
    const next = btwThreads.filter((t) => t.id !== thread.id);
    setBtwThreads(next);
    if (activeBtwThreadId() === thread.id) {
      setActiveBtwThreadId(next[0]?.id ?? null);
    }
    flashNotice(
      res.ok
        ? isVi()
          ? 'Đã xóa luồng BTW'
          : 'Deleted BTW thread'
        : isVi()
          ? 'Đã gỡ luồng BTW'
          : 'Removed BTW thread',
    );
  };

  return (
    <Show when={props.embedded || btwDrawerOpen()}>
      <aside
        data-testid="quote-btw-drawer"
        class={
          props.embedded
            ? 'w-full h-full bg-[var(--bg)] flex flex-col min-h-0'
            : 'w-96 max-w-[92vw] shrink-0 h-full border-l border-[var(--line-1)] bg-[var(--surface-1)] flex flex-col min-h-0'
        }
      >
        <div class="h-[44px] px-3.5 border-b border-[var(--line-1)] flex items-center justify-between gap-2 shrink-0">
          <div class="flex items-center gap-2 min-w-0">
            <MessageSquareQuote class="w-4 h-4 text-[var(--accent-text)] shrink-0" />
            <span class="text-[13px] font-semibold text-[var(--text-1)] truncate">
              {isVi() ? 'Trích dẫn & BTW' : 'Quote & BTW'}
            </span>
          </div>
          <div class="flex items-center gap-1 shrink-0">
            <button
              type="button"
              class="btn btn--ghost btn--icon btn--sm"
              title={isVi() ? 'Mở luồng BTW mới' : 'Start fresh BTW thread'}
              onClick={() => setActiveBtwThreadId(null)}
            >
              <Plus class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              class="btn btn--ghost btn--icon btn--sm"
              aria-label={isVi() ? 'Đóng' : 'Close'}
              onClick={() => (props.embedded ? closeAuxPane() : setBtwDrawerOpen(false))}
            >
              <X class="w-3.5 h-3.5" />
            </button>
          </div>
        </div>

        <Show when={btwThreads.length > 0}>
          <div class="px-3.5 py-2 border-b border-[var(--line-1)] flex items-center gap-1.5 overflow-x-auto shrink-0">
            <div class="seg" role="tablist" aria-label={isVi() ? 'Danh sách luồng BTW' : 'BTW threads'}>
              <For each={btwThreads}>
                {(t, idx) => (
                  <button
                    type="button"
                    role="tab"
                    aria-selected={activeBtwThreadId() === t.id}
                    onClick={() => setActiveBtwThreadId(t.id)}
                    class="seg__item !h-6 !px-2 text-[11.5px] tabular-nums shrink-0"
                  >
                    #{idx() + 1} · {t.messages.length}
                  </button>
                )}
              </For>
            </div>
          </div>
        </Show>

        <Show when={activeBtwQuote()}>
          {(q) => (
            <div class="px-4 py-3 border-b border-[var(--line-1)] bg-[var(--surface-1)] shrink-0">
              <div class="text-[11px] font-medium text-[var(--text-3)] mb-1">
                {q().sourceLabel || (isVi() ? 'Đoạn trích đã chọn' : 'Selected quote')}
              </div>
              <blockquote class="text-[12.5px] text-[var(--text-2)] border-l-2 border-[var(--accent)] pl-2.5 line-clamp-4 leading-relaxed m-0">
                {maskText(q().text, privacyMask())}
              </blockquote>
            </div>
          )}
        </Show>

        <Show when={statusNote()}>
          <div class="px-4 py-2 border-b border-[var(--line-1)] bg-[var(--danger-soft)] text-[12px] text-[var(--danger)]">
            {statusNote()}
          </div>
        </Show>

        <div class="flex-1 overflow-y-auto px-4 py-3.5 space-y-4">
          <Show
            when={activeThread()}
            fallback={
              <div class="py-6 text-[13px] text-[var(--text-3)] leading-relaxed">
                {isVi()
                  ? 'Đặt câu hỏi phụ xoay quanh đoạn trích dẫn mà không làm gián đoạn mạch hội thoại chính.'
                  : 'Ask a focused side question about the quoted passage without interrupting the main conversation.'}
              </div>
            }
          >
            {(t) => (
              <>
                <div class="flex flex-wrap items-center justify-between gap-2 pb-2.5 border-b border-[var(--line-1)]">
                  <div class="flex items-center gap-1.5">
                    <span class="chip chip--mono">{t().id.slice(0, 10)}</span>
                    <Show when={t().promoted}>
                      <span class="status status--ok">{isVi() ? 'Đã lưu nguồn' : 'Promoted'}</span>
                    </Show>
                  </div>
                  <div class="flex items-center gap-1">
                    <button
                      type="button"
                      data-testid="btw-promote-source"
                      class="btn btn--ghost btn--sm"
                      title={isVi() ? 'Lưu thành Nguồn sổ tay' : 'Promote side-thread discovery to Notebook Source'}
                      onClick={() => void handlePromoteToSource(t())}
                    >
                      <BookPlus class="w-3.5 h-3.5 text-[var(--ok)]" />
                      <span>{isVi() ? 'Lưu nguồn' : 'Promote'}</span>
                    </button>
                    <button
                      type="button"
                      class="btn btn--ghost btn--sm"
                      title={isVi() ? 'Chèn tóm tắt vào ô soạn thảo chính' : 'Send summary to Main Composer'}
                      onClick={() => handlePromoteToComposer(t())}
                    >
                      <ArrowUpRight class="w-3.5 h-3.5" />
                      <span>{isVi() ? 'Ô soạn' : 'Composer'}</span>
                    </button>
                    <button
                      type="button"
                      data-testid="btw-delete-thread"
                      class="btn btn--ghost btn--icon btn--sm hover:text-[var(--danger)]"
                      title={isVi() ? 'Xóa luồng BTW' : 'Delete BTW side-thread'}
                      onClick={() => void handleDeleteThread(t())}
                    >
                      <Trash2 class="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>

                <div class="space-y-4">
                  <For each={t().messages}>
                    {(m) => (
                      <Show
                        when={m.role === 'user'}
                        fallback={
                          <div
                            class="om-prose text-[13.5px] leading-relaxed"
                            onClick={(e) => handleRichMarkdownClick(e, { onNotify: flashNotice })}
                            innerHTML={renderRichMarkdown(maskText(m.content, privacyMask()))}
                          />
                        }
                      >
                        <div class="flex justify-end">
                          <div class="max-w-[88%] px-3.5 py-2.5 rounded-[var(--r-4)] bg-[var(--surface-2)] border border-[var(--line-1)] shadow-[inset_0_1px_0_var(--highlight)] text-[var(--text-1)] text-[13px] leading-relaxed">
                            {maskText(m.content, privacyMask())}
                          </div>
                        </div>
                      </Show>
                    )}
                  </For>
                </div>
              </>
            )}
          </Show>
        </div>

        <div class="p-3 border-t border-[var(--line-1)] bg-[var(--surface-1)] shrink-0">
          <div class="flex items-center gap-2 rounded-[var(--r-3)] bg-[var(--surface-2)] border border-[var(--line-2)] shadow-[inset_0_1px_0_var(--highlight)] px-3 py-1.5 transition-colors focus-within:border-[var(--accent-line)] focus-within:shadow-[inset_0_1px_0_var(--highlight),0_0_0_1px_var(--accent-line)]">
            <input
              type="text"
              placeholder={
                activeBtwQuote()
                  ? isVi()
                    ? 'Đặt câu hỏi phụ BTW...'
                    : 'Ask a side question...'
                  : isVi()
                    ? 'Hãy chọn hoặc trích dẫn văn bản trước...'
                    : 'Select or quote text first...'
              }
              value={question()}
              onCompositionStart={() => setIsComposing(true)}
              onCompositionEnd={() => setIsComposing(false)}
              onInput={(e) => setQuestion(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.isComposing || isComposing() || e.keyCode === 229 || e.key === 'Process') return;
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void handleAsk();
                }
              }}
              class="flex-1 min-w-0 bg-transparent border-0 text-[13px] text-[var(--text-1)] placeholder:text-[var(--text-3)] outline-none"
            />
            <button
              type="button"
              disabled={loading() || !question().trim() || !activeBtwQuote()}
              onClick={() => void handleAsk()}
              class="btn btn--primary btn--icon btn--sm !rounded-full shrink-0"
              aria-label={isVi() ? 'Gửi câu hỏi BTW' : 'Send BTW question'}
            >
              <ArrowUp class="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      </aside>
    </Show>
  );
}
