import { For, Show } from 'solid-js';
import { AlertTriangle, FileDiff, History, X } from 'lucide-solid';
import { DiffCard } from '@/components/chat/DiffCard';
import { langPref } from '@/i18n';
import { confirmRewindExecution, privacyMask, rewindPreview, setRewindPreview } from '@/state/studio';
import { maskText } from '@/utils/privacy';

export function RewindPreviewModal() {
  const isVi = () => langPref() === 'vi';

  return (
    <Show when={rewindPreview()}>
      {(preview) => (
        <div
          data-testid="rewind-preview-modal"
          role="dialog"
          aria-modal="true"
          aria-label={
            isVi()
              ? `Xem trước khôi phục điểm kiểm tra lượt T${preview().targetTurn}`
              : `Checkpoint rewind preview for turn T${preview().targetTurn}`
          }
          class="fixed inset-0 z-50 grid place-items-start justify-center pt-[10vh] px-4 pb-4 bg-[var(--overlay)]"
          style={{ animation: 'omnia-fade-in var(--dur-2) var(--ease-out) both' }}
          onClick={() => setRewindPreview(null)}
        >
          <div
            class="dialog w-full max-w-2xl overflow-hidden flex flex-col max-h-[82vh]"
            onClick={(e) => e.stopPropagation()}
          >
            <div class="h-[52px] px-5 border-b border-[var(--line-1)] flex items-center justify-between shrink-0">
              <div class="flex items-center gap-2.5 text-[15px] font-semibold text-[var(--text-1)]">
                <History class="w-4 h-4 text-[var(--accent-text)]" />
                <span>
                  {isVi() ? 'Khôi phục điểm kiểm tra' : 'Rewind checkpoint'} · T{preview().targetTurn}
                </span>
              </div>
              <button
                type="button"
                class="btn btn--ghost btn--icon btn--sm"
                aria-label={isVi() ? 'Đóng xem trước khôi phục' : 'Close rewind preview'}
                onClick={() => setRewindPreview(null)}
              >
                <X class="w-4 h-4" />
              </button>
            </div>

            <div class="p-5 overflow-y-auto space-y-4 text-[13px]">
              <div class="banner banner--warn items-start">
                <AlertTriangle class="w-4 h-4 text-[var(--warn)] shrink-0 mt-0.5" />
                <div class="space-y-1 min-w-0">
                  <div class="font-semibold text-[var(--text-1)]">
                    {maskText(preview().summary, privacyMask())}
                  </div>
                  <div class="text-[12px] font-mono tabular-nums text-[var(--text-2)]">
                    {isVi() ? 'Số lượt bị cắt' : 'Turns dropped'}: {preview().turnsToDrop} ·{' '}
                    {isVi() ? 'Tổng số lượt' : 'Total turns'}: {preview().totalTurns}
                    <Show when={preview().checkpointHash}>
                      {' · '}BLAKE3:{preview().checkpointHash!.slice(0, 12)}
                    </Show>
                  </div>
                </div>
              </div>

              <Show when={preview().affectedFiles.length > 0}>
                <div class="space-y-2">
                  <div class="text-[12px] font-semibold text-[var(--text-2)] flex items-center gap-1.5">
                    <FileDiff class="w-3.5 h-3.5" />
                    <span>
                      {isVi() ? 'Tệp bị ảnh hưởng' : 'Affected workspace files'} ({preview().affectedFiles.length})
                    </span>
                  </div>
                  <div class="flex flex-wrap gap-1.5">
                    <For each={preview().affectedFiles}>
                      {(f) => (
                        <span class="chip chip--mono">{maskText(f, privacyMask())}</span>
                      )}
                    </For>
                  </div>
                </div>
              </Show>

              <Show
                when={preview().diffPatch.trim().length > 0}
                fallback={
                  <div class="card card--pad text-[12.5px] text-[var(--text-3)] font-mono">
                    {isVi()
                      ? `Không có thay đổi tệp tại ranh giới này; chỉ các lượt hội thoại sau T${preview().targetTurn} được cắt bỏ.`
                      : `No file patch hunks recorded for this checkpoint boundary; only conversation turns after T${preview().targetTurn} will be truncated.`}
                  </div>
                }
              >
                <DiffCard
                  patch={maskText(preview().diffPatch, privacyMask())}
                  path={`checkpoint-T${preview().targetTurn}.patch`}
                />
              </Show>
            </div>

            <div class="px-5 py-3 border-t border-[var(--line-1)] flex items-center justify-end gap-2 shrink-0 bg-[var(--surface-1)]">
              <button type="button" class="btn" onClick={() => setRewindPreview(null)}>
                {isVi() ? 'Hủy' : 'Cancel'}
              </button>
              <button
                type="button"
                data-testid="confirm-rewind-btn"
                class="btn btn--danger"
                onClick={() => void confirmRewindExecution()}
              >
                <History class="w-3.5 h-3.5" />
                <span>
                  {isVi() ? `Xác nhận khôi phục về T${preview().targetTurn}` : `Confirm rewind to T${preview().targetTurn}`}
                </span>
              </button>
            </div>
          </div>
        </div>
      )}
    </Show>
  );
}
