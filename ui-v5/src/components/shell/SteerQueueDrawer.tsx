import { For, Show, createEffect, createSignal } from 'solid-js';
import { CheckCircle2, Plus, RefreshCw, ShieldCheck, X, Zap } from 'lucide-solid';
import { api } from '@/api/client';
import { langPref } from '@/i18n';
import {
  activeSessionId,
  enqueueAdditiveSteer,
  flashNotice,
  privacyMask,
  refreshSteerQueue,
  setSteerDrawerOpen,
  steerDrawerOpen,
  steerQueue,
} from '@/state/studio';
import { maskText } from '@/utils/privacy';

export function SteerQueueDrawer(props: { embedded?: boolean } = {}) {
  const [draft, setDraft] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  const [statusMsg, setStatusMsg] = createSignal('');
  const isVi = () => langPref() === 'vi';

  createEffect(() => {
    if (props.embedded || steerDrawerOpen()) {
      void refreshSteerQueue();
    }
  });

  const handleEnqueue = async (mode: 'queue' | 'steer') => {
    const text = draft().trim();
    if (!text) return;
    setBusy(true);
    await enqueueAdditiveSteer(text, mode);
    setDraft('');
    setStatusMsg(
      isVi()
        ? `Đã xếp hàng (${mode} · token_budget: null)`
        : `Queued via ${mode} (ADDITIVE_INTAKE · token_budget: null)`,
    );
    setBusy(false);
  };

  const handleMarkDone = async (id: string) => {
    const res = await api.updateSteerStatus(id, 'done');
    if (res.ok) {
      setStatusMsg(isVi() ? `Đã đánh dấu hoàn tất ${id.slice(0, 10)}` : `Marked ${id.slice(0, 10)} done`);
      await refreshSteerQueue();
    } else {
      setStatusMsg(`Status update note (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleReconcile = async () => {
    setBusy(true);
    const res = await api.reconcileSteer(activeSessionId());
    if (res.ok) {
      setStatusMsg(
        String(
          res.data.summary ??
            (isVi()
              ? 'Đã đối soát hàng đợi điều hướng với tác vụ hiện tại'
              : 'Steer queue reconciled with active deliverables'),
        ),
      );
      flashNotice(isVi() ? 'Đã đối soát hàng đợi điều hướng' : 'Steer queue reconciled');
      await refreshSteerQueue();
    } else {
      setStatusMsg(`Reconcile note (${res.error.code}): ${res.error.message}`);
    }
    setBusy(false);
  };

  return (
    <Show when={props.embedded || steerDrawerOpen()}>
      <div
        data-testid="steer-queue-drawer"
        class={
          props.embedded
            ? 'flex-1 min-h-0 h-full bg-[var(--surface-1)] flex flex-col overflow-hidden'
            : 'panel w-96 max-w-[92vw] shrink-0 h-full overflow-hidden'
        }
      >
        <Show when={!props.embedded}>
          <div class="panel__header">
            <span class="text-[14px] font-semibold text-[var(--text-1)] truncate">
              {isVi() ? 'Hàng đợi điều hướng' : 'Steer queue'}
            </span>
            <div class="flex items-center gap-1 shrink-0">
              <button
                type="button"
                class="btn btn--ghost btn--icon btn--sm"
                title={isVi() ? 'Làm mới hàng đợi' : 'Refresh Steer Queue'}
                aria-label={isVi() ? 'Làm mới hàng đợi' : 'Refresh Steer Queue'}
                onClick={() => void refreshSteerQueue()}
              >
                <RefreshCw class="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                class="btn btn--ghost btn--icon btn--sm"
                aria-label={isVi() ? 'Đóng hàng đợi điều hướng' : 'Close Steer Queue'}
                onClick={() => setSteerDrawerOpen(false)}
              >
                <X class="w-4 h-4" />
              </button>
            </div>
          </div>
        </Show>

        <div class="panel__section !py-2.5 !flex-row items-center justify-between text-[12px]">
          <span class="chip chip--mono">token_budget = null</span>
          <div class="flex items-center gap-1.5">
            <button
              type="button"
              class="btn btn--ghost btn--icon btn--sm"
              title={isVi() ? 'Làm mới hàng đợi' : 'Refresh Steer Queue'}
              aria-label={isVi() ? 'Làm mới hàng đợi' : 'Refresh Steer Queue'}
              onClick={() => void refreshSteerQueue()}
            >
              <RefreshCw class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              disabled={busy()}
              class="btn btn--sm"
              onClick={() => void handleReconcile()}
            >
              <ShieldCheck class="w-3.5 h-3.5" />
              <span>{isVi() ? 'Đối soát' : 'Reconcile'}</span>
            </button>
          </div>
        </div>

        <Show when={statusMsg()}>
          <div class="px-4 py-2 border-b border-[var(--line-1)] text-[11.5px] font-mono text-[var(--accent-text)] bg-[var(--surface-2)]">
            {statusMsg()}
          </div>
        </Show>

        <div class="flex-1 overflow-y-auto p-4 flex flex-col gap-2.5">
          <Show
            when={steerQueue.length > 0}
            fallback={
              <div class="py-8 text-[12.5px] text-[var(--text-3)] text-center leading-relaxed">
                {isVi()
                  ? 'Chưa có chỉ thị điều hướng nào. Thêm chỉ thị bổ sung bên dưới mà không ngắt công việc đang chạy.'
                  : 'New instructions are queued without cancelling current work. Add follow-up prompts below.'}
              </div>
            }
          >
            <For each={steerQueue}>
              {(item, idx) => (
                <div class="card p-3 flex flex-col gap-2 text-[12.5px]">
                  <div class="flex items-center justify-between gap-2 text-[11.5px]">
                    <span class="font-mono text-[var(--text-3)]">
                      #{idx() + 1} · {item.mode}
                    </span>
                    <span
                      class={
                        item.status === 'done' || item.status === 'reconciled'
                          ? 'status status--ok'
                          : 'status status--accent'
                      }
                    >
                      {item.status}
                    </span>
                  </div>
                  <div class="text-[var(--text-1)] whitespace-pre-wrap break-words leading-snug">
                    {maskText(item.prompt, privacyMask())}
                  </div>
                  <div class="flex items-center justify-between text-[11.5px] font-mono text-[var(--text-3)] pt-0.5">
                    <span>budget: null</span>
                    <Show when={item.status !== 'done'}>
                      <button
                        type="button"
                        class="btn btn--ghost btn--sm !h-6 text-[11.5px]"
                        onClick={() => void handleMarkDone(item.id)}
                      >
                        <CheckCircle2 class="w-3 h-3 text-[var(--ok)]" />
                        <span>{isVi() ? 'Hoàn tất' : 'Complete'}</span>
                      </button>
                    </Show>
                  </div>
                </div>
              )}
            </For>
          </Show>
        </div>

        <div class="panel__section !border-b-0 border-t border-[var(--line-1)]">
          <textarea
            rows={2}
            placeholder={
              isVi()
                ? 'Thêm chỉ thị bổ sung (không làm rơi tác vụ dở dang)...'
                : 'Append additive steer prompt (never drops unfinished work)...'
            }
            value={draft()}
            onInput={(e) => setDraft(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
              if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                e.preventDefault();
                void handleEnqueue('queue');
              }
            }}
            class="textarea text-[12.5px] resize-none"
          />
          <div class="flex items-center gap-2">
            <button
              type="button"
              disabled={busy() || !draft().trim()}
              class="btn btn--primary flex-1"
              onClick={() => void handleEnqueue('queue')}
            >
              <Plus class="w-3.5 h-3.5" />
              <span>{isVi() ? 'Thêm vào hàng đợi' : 'Add to queue'}</span>
            </button>
            <button
              type="button"
              disabled={busy() || !draft().trim()}
              class="btn"
              onClick={() => void handleEnqueue('steer')}
            >
              <Zap class="w-3.5 h-3.5 text-[var(--accent-text)]" />
              <span>{isVi() ? 'Điều hướng ngay' : 'Steer now'}</span>
            </button>
          </div>
        </div>
      </div>
    </Show>
  );
}
