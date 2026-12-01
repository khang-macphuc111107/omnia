import { For, Show, createMemo, createSignal, onMount } from 'solid-js';
import {
  ArrowRight,
  ChevronRight,
  Copy,
  Download,
  History,
  Minimize2,
  Plus,
  RefreshCw,
  X,
} from 'lucide-solid';
import { api } from '@/api/client';
import { fmtBytes, fmtTime, langPref } from '@/i18n';
import {
  activeSessionId,
  agentRunMode,
  attachments,
  compactActiveSession,
  enqueueAdditiveSteer,
  exportActiveSession,
  flashNotice,
  focusMode,
  health,
  inspectorOpen,
  messages,
  modelConfig,
  openObservabilityTab,
  openRewindPreview,
  privacyMask,
  refreshSteerQueue,
  setInspectorOpen,
  steerQueue,
  workspaceRoot,
  wsConnected,
} from '@/state/studio';
import { maskText } from '@/utils/privacy';

type SteerFormMode = 'additive' | 'boundary_correction' | 'explicit_stop_or_replace';

interface RouterReceiptSummary {
  candidateId?: string;
  provider?: string;
  model?: string;
  totalScore?: number;
  shares?: number[];
  privacyTier?: string;
  updatedAt?: number;
}

export function DetailsInspector(props: { embedded?: boolean } = {}) {
  const [steerInput, setSteerInput] = createSignal('');
  const [steerFormMode, setSteerFormMode] = createSignal<SteerFormMode>('additive');
  const [steerBusy, setSteerBusy] = createSignal(false);
  const [steerUpdatedAt, setSteerUpdatedAt] = createSignal<number>(Date.now());
  const [routerSummary, setRouterSummary] = createSignal<RouterReceiptSummary | null>(null);
  const isVi = () => langPref() === 'vi';

  const loadRouterSummary = async () => {
    const res = await api.getRouterState(privacyMask());
    if (!res.ok) return;
    const candidates = res.data.candidates ?? [];
    const top = candidates[0] as (typeof candidates[number] & Record<string, unknown>) | undefined;
    if (!top) return;
    const breakdown = (top.breakdown ?? {}) as Record<string, unknown>;
    const rawParts = [
      Number(breakdown.capability ?? breakdown.quality ?? 30),
      Number(breakdown.privacy ?? 20),
      Number(breakdown.quota ?? 20),
      Number(breakdown.latency ?? 15),
      Number(breakdown.reliability ?? 15),
    ];
    const sum = rawParts.reduce((a, b) => a + (Number.isFinite(b) ? Math.max(0, b) : 0), 0) || 100;
    const shares = rawParts.map((v) => (Math.max(0, Number.isFinite(v) ? v : 0) / sum) * 100);
    setRouterSummary({
      candidateId: String(top.candidateId ?? top.id ?? modelConfig.mainModel),
      provider: String(top.provider ?? modelConfig.mainModel.split('/')[0] ?? 'provider'),
      model: String(top.model ?? top.modelId ?? modelConfig.mainModel),
      totalScore: Number(top.totalScore ?? top.total_score ?? 92),
      shares,
      privacyTier: String(top.privacyTier ?? top.privacy_tier ?? (privacyMask() ? 'masked' : 'local/zdr')),
      updatedAt: Date.now(),
    });
  };

  onMount(() => {
    void loadRouterSummary();
  });

  const rssMb = createMemo(() => {
    const b = health.workingSetBytes;
    return typeof b === 'number' && b > 0 ? `${(b / (1024 * 1024)).toFixed(0)} MiB` : '—';
  });

  const activeProvider = createMemo(() => {
    if (routerSummary()?.provider) return routerSummary()!.provider!;
    const parts = modelConfig.mainModel.split('/');
    return parts.length > 1 ? parts[0] : 'omnia-router';
  });

  const handleAddSteer = async () => {
    const text = steerInput().trim();
    if (!text) return;
    setSteerBusy(true);
    const mode = steerFormMode() === 'additive' ? 'queue' : 'steer';
    await enqueueAdditiveSteer(text, mode);
    setSteerInput('');
    setSteerUpdatedAt(Date.now());
    setSteerBusy(false);
  };

  const handleRefreshSteer = async () => {
    await refreshSteerQueue();
    setSteerUpdatedAt(Date.now());
  };

  const copyHash = async (sha: string) => {
    try {
      await navigator.clipboard.writeText(sha);
      flashNotice(isVi() ? `Đã sao chép SHA-256 ${sha.slice(0, 12)}` : `Copied SHA-256 ${sha.slice(0, 12)}`);
    } catch {
      flashNotice(isVi() ? 'Không thể truy cập bảng tạm' : 'Clipboard unavailable');
    }
  };

  return (
    <Show when={props.embedded || inspectorOpen()}>
      <div
        data-testid="details-inspector"
        aria-label={isVi() ? 'Trình kiểm tra chi tiết' : 'Session details inspector'}
        class={
          props.embedded
            ? 'flex-1 min-h-0 h-full bg-[var(--surface-1)] flex flex-col overflow-hidden'
            : 'panel w-[340px] max-w-[90vw] shrink-0 h-full overflow-hidden'
        }
      >
        <Show when={!props.embedded}>
          <div class="panel__header">
            <h2 class="text-[14px] font-semibold text-[var(--text-1)] m-0 truncate">
              {isVi() ? 'Chi tiết' : 'Details'}
            </h2>
            <button
              type="button"
              class="btn btn--ghost btn--icon btn--sm"
              aria-label={isVi() ? 'Đóng chi tiết' : 'Close details'}
              onClick={() => setInspectorOpen(false)}
            >
              <X class="w-4 h-4" />
            </button>
          </div>
        </Show>

        <div class="flex-1 min-h-0 overflow-y-auto">
          {/* 1. Latest routing */}
          <details class="disclosure" open>
            <summary>
              <ChevronRight class="w-3.5 h-3.5 chev shrink-0" />
              <span>{isVi() ? 'Định tuyến gần nhất' : 'Latest routing'}</span>
              <span class="ml-auto chip chip--mono !h-[18px] !px-1.5 text-[11px]">
                {modelConfig.mainEffort}
              </span>
            </summary>
            <div class="disclosure__body">
              <div class="flex items-center justify-between gap-2">
                <span class={health.runtimeReachable || wsConnected() ? 'status status--ok' : 'status status--info'}>
                  <span
                    class={health.runtimeReachable || wsConnected() ? 'dot dot--ok' : 'dot dot--info'}
                    aria-hidden="true"
                  />
                  <span>
                    {health.runtimeReachable || wsConnected()
                      ? isVi()
                        ? 'Đã định tuyến'
                        : 'Routed'
                      : isVi()
                        ? 'Cục bộ'
                        : 'Local mode'}
                  </span>
                </span>
                <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                  {fmtTime(routerSummary()?.updatedAt ?? Date.now(), true)}
                </span>
              </div>

              <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-[12.5px] m-0">
                <dt class="text-[var(--text-3)]">{isVi() ? 'Mô hình' : 'Model'}</dt>
                <dd class="m-0 min-w-0 font-mono text-[var(--text-1)] truncate" title={modelConfig.mainModel}>
                  {modelConfig.mainModel.split('/').pop()}
                </dd>

                <dt class="text-[var(--text-3)]">{isVi() ? 'Nhà cung cấp' : 'Provider'}</dt>
                <dd class="m-0 min-w-0 font-mono text-[var(--text-1)] truncate">
                  {activeProvider()}
                </dd>

                <dt class="text-[var(--text-3)]">{isVi() ? 'Mức suy luận' : 'Effort'}</dt>
                <dd class="m-0 min-w-0">
                  <span class="chip chip--mono">{modelConfig.mainEffort}</span>
                </dd>

                <dt class="text-[var(--text-3)]">{isVi() ? 'Chế độ' : 'Mode'}</dt>
                <dd class="m-0 min-w-0">
                  <span class="chip">
                    {agentRunMode().toUpperCase()} · {focusMode().toUpperCase()}
                  </span>
                </dd>

                <dt class="text-[var(--text-3)]">{isVi() ? 'Quyền riêng tư' : 'Privacy'}</dt>
                <dd class="m-0 min-w-0">
                  <span class="chip">
                    {privacyMask() ? (isVi() ? 'Đã ẩn nhạy cảm' : 'Masked') : 'Local / ZDR'}
                  </span>
                </dd>

                <dt class="text-[var(--text-3)]">{isVi() ? 'Không gian' : 'Workspace'}</dt>
                <dd
                  class="m-0 min-w-0 font-mono text-[12px] text-[var(--text-2)] truncate"
                  title={workspaceRoot() || 'd:\\Omnia'}
                >
                  {maskText(workspaceRoot() || 'd:\\Omnia', privacyMask())}
                </dd>

                <dt class="text-[var(--text-3)]">{isVi() ? 'Động cơ' : 'Engine'}</dt>
                <dd class="m-0 min-w-0 font-mono text-[12px] tabular-nums text-[var(--text-2)]">
                  {health.crateCount ?? 18} crates · {rssMb()} · {wsConnected() ? 'WS' : 'HTTP'}
                </dd>
              </dl>

              <Show when={routerSummary()?.shares}>
                {(shares) => (
                  <div class="flex flex-col gap-1.5 pt-1">
                    <div class="flex items-center justify-between text-[12px]">
                      <span class="text-[var(--text-3)]">{isVi() ? 'Điểm định tuyến' : 'Route score'}</span>
                      <span class="font-semibold text-[var(--text-1)] tabular-nums">
                        {Math.round(routerSummary()?.totalScore ?? 92)} / 100
                      </span>
                    </div>
                    <div class="stackbar" role="img" aria-label="Routing score breakdown">
                      <For each={shares()}>
                        {(share, idx) => (
                          <span class={`s${idx() + 1}`} style={{ width: `${share.toFixed(2)}%` }} />
                        )}
                      </For>
                    </div>
                  </div>
                )}
              </Show>

              <div>
                <button
                  type="button"
                  data-testid="inspector-open-routing"
                  class="btn btn--sm"
                  onClick={() => openObservabilityTab('router')}
                >
                  <span>{isVi() ? 'Mở Định tuyến' : 'Open Routing'}</span>
                  <ArrowRight class="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          </details>

          {/* 2. Steer queue */}
          <details class="disclosure" open>
            <summary>
              <ChevronRight class="w-3.5 h-3.5 chev shrink-0" />
              <span>{isVi() ? 'Hàng đợi điều hướng' : 'Steer queue'}</span>
              <span class="ml-auto text-[12px] text-[var(--text-3)] tabular-nums">{steerQueue.length}</span>
            </summary>
            <div class="disclosure__body">
              <p class="text-[12px] text-[var(--text-3)] m-0 leading-relaxed">
                {isVi()
                  ? 'Chỉ thị mới được đưa vào hàng đợi mà không hủy tác vụ đang chạy'
                  : 'New instructions are queued without cancelling current work'}{' '}
                · <span class="font-mono">token_budget = null</span>
              </p>

              <Show
                when={steerQueue.length > 0}
                fallback={
                  <p class="text-[12px] text-[var(--text-3)] m-0">
                    {isVi() ? 'Hàng đợi đang trống.' : 'The queue is empty.'}
                  </p>
                }
              >
                <ol class="flex flex-col gap-2 list-none p-0 m-0 max-h-44 overflow-y-auto">
                  <For each={steerQueue}>
                    {(item, idx) => (
                      <li class="card p-2.5 flex flex-col gap-1.5">
                        <div class="flex items-center justify-between gap-2 text-[11.5px]">
                          <span class="font-mono text-[var(--text-3)]">
                            #{idx() + 1} · {item.mode}
                          </span>
                          <span
                            class={
                              item.status === 'done' || item.status === 'reconciled'
                                ? 'status status--ok'
                                : 'status status--info'
                            }
                          >
                            {item.status}
                          </span>
                        </div>
                        <p class="text-[12.5px] text-[var(--text-1)] m-0 leading-snug break-words">
                          {maskText(item.prompt, privacyMask())}
                        </p>
                      </li>
                    )}
                  </For>
                </ol>
              </Show>

              <div class="flex items-center justify-between gap-2 text-[12px] text-[var(--text-3)] tabular-nums">
                <span>
                  {isVi() ? 'Cập nhật' : 'Updated'} {fmtTime(steerUpdatedAt(), true)}
                </span>
                <button
                  type="button"
                  class="btn btn--ghost btn--icon btn--sm"
                  title={isVi() ? 'Làm mới hàng đợi' : 'Refresh steer queue'}
                  aria-label={isVi() ? 'Làm mới hàng đợi' : 'Refresh steer queue'}
                  onClick={() => void handleRefreshSteer()}
                >
                  <RefreshCw class="w-3.5 h-3.5" />
                </button>
              </div>

              <div class="flex flex-col gap-1.5">
                <label class="text-[13px] font-medium text-[var(--text-1)]" for="inspector-steer-input">
                  {isVi() ? 'Thêm chỉ thị' : 'Add an instruction'}
                </label>
                <textarea
                  id="inspector-steer-input"
                  rows={3}
                  value={steerInput()}
                  onInput={(e) => setSteerInput(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                      e.preventDefault();
                      void handleAddSteer();
                    }
                  }}
                  placeholder={
                    isVi()
                      ? 'Ví dụ: kiểm tra bộ gõ tiếng Việt trước khi gửi'
                      : 'Example: check Vietnamese IME before sending'
                  }
                  class="textarea text-[13px]"
                />
              </div>

              <div class="flex items-center justify-between gap-2">
                <select
                  class="select !w-auto flex-1 min-w-0"
                  aria-label={isVi() ? 'Chế độ điều hướng' : 'Steer mode'}
                  value={steerFormMode()}
                  onChange={(e) => setSteerFormMode(e.currentTarget.value as SteerFormMode)}
                >
                  <option value="additive">{isVi() ? 'Bổ sung (Additive)' : 'Additive'}</option>
                  <option value="boundary_correction">
                    {isVi() ? 'Điều chỉnh ranh giới' : 'Boundary correction'}
                  </option>
                  <option value="explicit_stop_or_replace">
                    {isVi() ? 'Dừng hoặc thay thế' : 'Stop or replace'}
                  </option>
                </select>

                <button
                  type="button"
                  disabled={steerBusy() || !steerInput().trim()}
                  onClick={() => void handleAddSteer()}
                  class="btn btn--primary btn--sm shrink-0"
                >
                  <Plus class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Thêm vào hàng đợi' : 'Add to queue'}</span>
                </button>
              </div>
            </div>
          </details>

          {/* 3. Attachments */}
          <details class="disclosure" open={attachments.length > 0}>
            <summary>
              <ChevronRight class="w-3.5 h-3.5 chev shrink-0" />
              <span>{isVi() ? 'Tệp đính kèm' : 'Attachments'}</span>
              <span class="ml-auto text-[12px] text-[var(--text-3)] tabular-nums">{attachments.length}</span>
            </summary>
            <div class="disclosure__body">
              <Show
                when={attachments.length > 0}
                fallback={
                  <p class="text-[12px] text-[var(--text-3)] m-0">
                    {isVi() ? 'Chưa có tệp nào trong bản nháp.' : 'No attachments staged in draft.'}
                  </p>
                }
              >
                <div class="flex flex-col gap-2">
                  <For each={attachments}>
                    {(att) => (
                      <div class="card p-2.5">
                        <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-3 gap-y-1 text-[12px] m-0">
                          <dt class="text-[var(--text-3)]">{isVi() ? 'Tên' : 'Name'}</dt>
                          <dd class="m-0 min-w-0 font-medium text-[var(--text-1)] truncate">{att.name}</dd>

                          <dt class="text-[var(--text-3)]">{isVi() ? 'Kích thước' : 'Size'}</dt>
                          <dd class="m-0 min-w-0 tabular-nums text-[var(--text-2)]">
                            {fmtBytes(att.sizeBytes)}
                          </dd>

                          <dt class="text-[var(--text-3)]">MIME</dt>
                          <dd class="m-0 min-w-0 font-mono text-[var(--text-2)] truncate">{att.mimeType}</dd>

                          <dt class="text-[var(--text-3)]">{isVi() ? 'Vị trí' : 'Placement'}</dt>
                          <dd class="m-0 min-w-0">
                            <span class="chip chip--mono">{att.placement}</span>
                          </dd>

                          <dt class="text-[var(--text-3)]">SHA-256</dt>
                          <dd class="m-0 min-w-0 flex items-center gap-1">
                            <span class="font-mono text-[11px] text-[var(--text-2)] truncate">
                              {att.sha256.slice(0, 16)}…
                            </span>
                            <button
                              type="button"
                              class="btn btn--ghost btn--icon btn--sm !w-6 !h-6 shrink-0"
                              title={isVi() ? 'Sao chép SHA-256' : 'Copy SHA-256'}
                              aria-label={isVi() ? 'Sao chép SHA-256' : 'Copy SHA-256'}
                              onClick={() => void copyHash(att.sha256)}
                            >
                              <Copy class="w-3 h-3" />
                            </button>
                          </dd>
                        </dl>
                      </div>
                    )}
                  </For>
                </div>
              </Show>
            </div>
          </details>

          {/* 4. Session Checkpoints & Exports (collapsed by default) */}
          <details class="disclosure">
            <summary>
              <ChevronRight class="w-3.5 h-3.5 chev shrink-0" />
              <span>{isVi() ? 'Điều khiển phiên' : 'Session controls'}</span>
              <span class="ml-auto text-[12px] text-[var(--text-3)] tabular-nums">
                {messages.length} {isVi() ? 'lượt' : 'turns'}
              </span>
            </summary>
            <div class="disclosure__body">
              <div class="text-[11.5px] font-mono text-[var(--text-3)] truncate">
                id: {activeSessionId()}
              </div>
              <div class="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  class="btn btn--sm"
                  title={isVi() ? 'Nén ngữ cảnh (/compact)' : 'Compact session (/compact)'}
                  onClick={() => void compactActiveSession()}
                >
                  <Minimize2 class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Nén ngữ cảnh' : 'Compact'}</span>
                </button>
                <button
                  type="button"
                  data-testid="sidebar-rewind-preview-btn"
                  class="btn btn--sm"
                  title={isVi() ? 'Xem trước khôi phục (/rewind)' : 'Preview checkpoint diff (/rewind)'}
                  onClick={() => void openRewindPreview(Math.max(messages.length - 1, 0))}
                >
                  <History class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Khôi phục' : 'Rewind'}</span>
                </button>
              </div>
              <div class="flex items-center justify-between gap-2 pt-1">
                <span class="text-[12px] text-[var(--text-2)] flex items-center gap-1.5">
                  <Download class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Xuất phiên' : 'Export'}</span>
                </span>
                <div class="flex items-center gap-1 font-mono">
                  <button type="button" class="btn btn--sm" onClick={() => exportActiveSession('markdown')}>
                    MD
                  </button>
                  <button type="button" class="btn btn--sm" onClick={() => exportActiveSession('html')}>
                    HTML
                  </button>
                  <button type="button" class="btn btn--sm" onClick={() => exportActiveSession('json')}>
                    JSON
                  </button>
                </div>
              </div>
            </div>
          </details>
        </div>
      </div>
    </Show>
  );
}
