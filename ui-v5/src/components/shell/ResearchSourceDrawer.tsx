import { For, Show, createEffect, createMemo, createSignal } from 'solid-js';
import {
  Activity,
  BookOpen,
  Download,
  Eye,
  ListChecks,
  MessageSquareQuote,
  Pin,
  Play,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  Table2,
  Trash2,
  X,
} from 'lucide-solid';
import { api } from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { langPref } from '@/i18n';
import {
  activeSessionId,
  flashNotice,
  focusedCitationId,
  openQuoteBtw,
  openSourcePreview,
  privacyMask,
  refreshResearchSources,
  researchDrawerOpen,
  researchProgress,
  researchSources,
  runPerplexityResearchAnswer,
  runQuickDeepResearch,
  setFocusedCitationId,
  setResearchDrawerOpen,
} from '@/state/studio';
import type { ResearchSourceRecord } from '@/types';
import { downloadTextFile, maskJson, maskText } from '@/utils/privacy';

type SourceFilterTab = 'all' | 'searched' | 'viewed' | 'extracted' | 'blocked';

export function ResearchSourceDrawer(props: { embedded?: boolean } = {}) {
  const [tab, setTab] = createSignal<SourceFilterTab>('all');
  const [queryInput, setQueryInput] = createSignal('');
  const [scope, setScope] = createSignal<'all' | 'web' | 'academic'>('all');
  const [fetchUrlInput, setFetchUrlInput] = createSignal('');
  const [tableColsInput, setTableColsInput] = createSignal('source,claim,grade');
  const [toolOutput, setToolOutput] = createSignal<Record<string, unknown> | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [planOpen, setPlanOpen] = createSignal(false);
  const [answerFocus, setAnswerFocus] = createSignal<'web' | 'academic' | 'code' | 'rag' | 'deep'>('deep');
  const [planSteps, setPlanSteps] = createSignal<string[]>([
    'Survey primary official specs, docs & recent benchmarks',
    'Cross-check local + global RAG vault for existing citations',
    'Synthesize structured comparison with inline [S###] citations',
  ]);
  const [newStepText, setNewStepText] = createSignal('');
  const isVi = () => langPref() === 'vi';

  createEffect(() => {
    if (props.embedded || researchDrawerOpen()) {
      void refreshResearchSources();
    }
  });

  const counts = createMemo(() => {
    let searched = 0;
    let viewed = 0;
    let extracted = 0;
    let blocked = 0;
    for (const s of researchSources) {
      const st = s.status.toLowerCase();
      if (st === 'searched') searched++;
      else if (st === 'viewed') viewed++;
      else if (st === 'extracted') extracted++;
      else if (st === 'blocked' || st === 'auth_required' || st === 'failed') blocked++;
    }
    return { all: researchSources.length, searched, viewed, extracted, blocked };
  });

  const filteredSources = createMemo(() => {
    const f = tab();
    const list = researchSources.filter((s) => {
      const st = s.status.toLowerCase();
      if (f === 'all') return true;
      if (f === 'blocked') return st === 'blocked' || st === 'auth_required' || st === 'failed';
      return st === f;
    });
    const foc = focusedCitationId();
    if (!foc) return list;
    return [...list].sort((a, b) => (a.citationId === foc ? -1 : b.citationId === foc ? 1 : 0));
  });

  const handleFetchUrl = async () => {
    const raw = fetchUrlInput().trim();
    if (!raw) return;
    setBusy(true);
    const res = await api.fetchResearchUrls([raw], 'local', queryInput().trim());
    if (res.ok) {
      setFetchUrlInput('');
      setToolOutput(res.data);
      await refreshResearchSources();
      flashNotice(
        isVi() ? 'Đã nạp & trích xuất URL vào Kho nghiên cứu' : 'Fetched & extracted URL into Research Vault',
      );
    } else {
      setToolOutput({ error: res.error.code, message: res.error.message });
      flashNotice(`Fetch note (${res.error.code}): ${res.error.message}`);
    }
    setBusy(false);
  };

  const handleExtractTable = async () => {
    const q = queryInput().trim() || 'summary';
    const cols = tableColsInput()
      .split(',')
      .map((c) => c.trim())
      .filter(Boolean);
    setBusy(true);
    const res = await api.extractResearchTable(q, cols.length ? cols : ['source', 'excerpt']);
    setToolOutput(res.ok ? res.data : { error: res.error.code, message: res.error.message });
    setBusy(false);
  };

  const handleGeneratePlan = () => {
    const q = queryInput().trim() || 'current topic';
    setPlanSteps([
      `Identify canonical primary documentation & specifications for "${q}"`,
      `Search peer-reviewed papers, benchmarks & trade-offs for "${q}"`,
      `Cross-verify against Local+Global RAG ledger and synthesize cited brief`,
    ]);
    setPlanOpen(true);
  };

  const handleRunMultiStepAnswer = async () => {
    const q = queryInput().trim() || planSteps()[0] || 'Omnia architecture overview';
    setBusy(true);
    await runPerplexityResearchAnswer(q, answerFocus(), planSteps().filter((s) => s.trim().length > 0));
    setBusy(false);
  };

  const handleExportDossier = async (fmt: 'markdown' | 'json') => {
    const res = await api.exportResearchDossier(fmt, activeSessionId());
    const ext = fmt === 'markdown' ? 'md' : 'json';
    const filename = `omnia-research-dossier-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-')}.${ext}`;
    if (res.ok && res.text.trim()) {
      downloadTextFile(filename, maskText(res.text, privacyMask()));
      flashNotice(isVi() ? `Đã xuất ${filename}` : `Exported ${filename}`);
    } else {
      const fallback = maskJson({ exportedAt: new Date().toISOString(), sources: [...researchSources] }, privacyMask());
      downloadTextFile(filename, JSON.stringify(fallback, null, 2));
      flashNotice(
        isVi() ? `Đã xuất sổ nguồn cục bộ (${filename})` : `Exported local research ledger (${filename})`,
      );
    }
  };

  const handlePin = async (src: ResearchSourceRecord, targetTier: 'global' | 'atelier') => {
    const res = await api.pinRagSource(src.citationId, targetTier);
    flashNotice(
      res.ok
        ? isVi()
          ? `Đã ghim [${src.citationId}] -> ${targetTier}`
          : `Pinned [${src.citationId}] -> ${targetTier}`
        : `Pin note (${res.error.code}): ${res.error.message}`,
    );
    await refreshResearchSources();
  };

  return (
    <Show when={props.embedded || researchDrawerOpen()}>
      <div
        data-testid="research-source-drawer"
        class={
          props.embedded
            ? 'flex-1 min-h-0 h-full bg-[var(--surface-1)] flex flex-col overflow-hidden'
            : 'panel w-[400px] max-w-[92vw] shrink-0 h-full overflow-hidden'
        }
      >
        <Show when={!props.embedded}>
          <div class="panel__header">
            <div class="min-w-0">
              <div class="text-[14px] font-semibold text-[var(--text-1)] truncate">
                {isVi() ? 'Sổ nguồn nghiên cứu' : 'Sources ledger'}
              </div>
              <div class="text-[11px] font-mono text-[var(--text-3)]">
                [S###] Local · [G###] Global RAG
              </div>
            </div>
            <div class="flex items-center gap-1 shrink-0">
              <button
                type="button"
                class="btn btn--ghost btn--icon btn--sm"
                title={isVi() ? 'Làm mới sổ nguồn' : 'Refresh Sources Ledger'}
                aria-label={isVi() ? 'Làm mới sổ nguồn' : 'Refresh Sources Ledger'}
                onClick={() => void refreshResearchSources()}
              >
                <RefreshCw class="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                class="btn btn--ghost btn--icon btn--sm"
                aria-label={isVi() ? 'Đóng sổ nguồn' : 'Close Sources Ledger'}
                onClick={() => setResearchDrawerOpen(false)}
              >
                <X class="w-4 h-4" />
              </button>
            </div>
          </div>
        </Show>

        {/* Live Research Progress */}
        <Show when={researchProgress.active || researchProgress.stage !== 'idle'}>
          <div class="px-4 py-2 border-b border-[var(--line-1)] bg-[var(--surface-2)] text-[11.5px] font-mono flex items-center justify-between gap-2">
            <span class="flex items-center gap-1.5 text-[var(--accent-text)] truncate">
              <Activity class="w-3.5 h-3.5 shrink-0" />
              <span>{researchProgress.stage}</span>
              <span class="text-[var(--text-2)] truncate">{researchProgress.detail}</span>
            </span>
            <span class="status status--ok tabular-nums shrink-0">
              S:{researchProgress.searchedCount} · E:{researchProgress.extractedCount}
            </span>
          </div>
        </Show>

        {/* Search, Fetch & Plan Controls */}
        <div class="panel__section text-[12.5px]">
          <div class="flex items-center gap-1.5">
            <input
              type="text"
              placeholder={
                isVi() ? 'Truy vấn nghiên cứu sâu (Web + arXiv + RAG)...' : 'Deep Research query (Web + arXiv + RAG)...'
              }
              value={queryInput()}
              onInput={(e) => setQueryInput(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                if (e.key === 'Enter') void runQuickDeepResearch(queryInput(), scope());
              }}
              class="input flex-1"
            />
            <div class="seg shrink-0">
              {(['all', 'web', 'academic'] as const).map((sc) => (
                <button
                  type="button"
                  aria-pressed={scope() === sc}
                  onClick={() => setScope(sc)}
                  class="seg__item !px-2 text-[11.5px] capitalize"
                >
                  {sc}
                </button>
              ))}
            </div>
            <button
              type="button"
              disabled={busy()}
              class="btn btn--primary btn--icon shrink-0"
              aria-label={isVi() ? 'Chạy truy vấn nghiên cứu' : 'Run research query'}
              onClick={() => void runQuickDeepResearch(queryInput(), scope())}
            >
              <Search class="w-3.5 h-3.5" />
            </button>
          </div>

          <div class="flex items-center gap-1.5">
            <input
              type="text"
              placeholder={
                isVi()
                  ? 'Nạp & trích xuất URL (https://example.com)...'
                  : 'Fetch & extract URL (https://example.com)...'
              }
              value={fetchUrlInput()}
              onInput={(e) => setFetchUrlInput(e.currentTarget.value)}
              class="input flex-1 font-mono text-[12px]"
            />
            <button
              type="button"
              disabled={busy()}
              class="btn btn--sm shrink-0"
              onClick={() => void handleFetchUrl()}
            >
              {isVi() ? 'Nạp URL' : 'Fetch'}
            </button>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-1.5">
            <div class="flex items-center gap-1.5 flex-1 min-w-[150px]">
              <input
                type="text"
                placeholder={isVi() ? 'Cột bảng (csv)' : 'Table columns (csv)'}
                value={tableColsInput()}
                onInput={(e) => setTableColsInput(e.currentTarget.value)}
                class="input !h-[var(--h-sm)] flex-1 min-w-0 font-mono text-[11.5px]"
              />
              <button
                type="button"
                disabled={busy()}
                class="btn btn--sm shrink-0"
                onClick={() => void handleExtractTable()}
              >
                <Table2 class="w-3 h-3" />
                <span>{isVi() ? 'Bảng' : 'Table'}</span>
              </button>
            </div>
            <div class="flex items-center gap-1">
              <button
                type="button"
                data-testid="research-plan-toggle"
                aria-pressed={planOpen()}
                class="btn btn--sm"
                onClick={() => setPlanOpen(!planOpen())}
              >
                <ListChecks class="w-3 h-3" />
                <span>
                  {isVi() ? 'Kế hoạch' : 'Plan'} ({planSteps().length})
                </span>
              </button>
              <button
                type="button"
                class="btn btn--sm"
                onClick={() => void handleExportDossier('markdown')}
              >
                <Download class="w-3 h-3" />
                <span>MD</span>
              </button>
              <button
                type="button"
                class="btn btn--sm"
                onClick={() => void handleExportDossier('json')}
              >
                JSON
              </button>
            </div>
          </div>

          <Show when={planOpen()}>
            <div data-testid="research-plan-editor" class="pt-2.5 border-t border-[var(--line-1)] space-y-2">
              <div class="flex items-center justify-between gap-2">
                <span class="text-[12px] font-semibold text-[var(--text-1)]">
                  {isVi() ? 'Kế hoạch nghiên cứu' : 'Research plan'}
                </span>
                <div class="flex items-center gap-1.5">
                  <div class="seg">
                    {(['deep', 'web', 'academic', 'code', 'rag'] as const).map((f) => (
                      <button
                        type="button"
                        aria-pressed={answerFocus() === f}
                        onClick={() => setAnswerFocus(f)}
                        class="seg__item !h-5 !px-1.5 text-[11px] capitalize"
                      >
                        {f}
                      </button>
                    ))}
                  </div>
                  <button type="button" class="btn btn--ghost btn--sm" onClick={handleGeneratePlan}>
                    Auto
                  </button>
                </div>
              </div>
              <div class="space-y-1 max-h-32 overflow-y-auto">
                <For each={planSteps()}>
                  {(step, idx) => (
                    <div class="flex items-center gap-1.5">
                      <span class="font-mono text-[11px] text-[var(--text-3)] shrink-0">{idx() + 1}.</span>
                      <input
                        type="text"
                        value={step}
                        onInput={(e) => {
                          const next = [...planSteps()];
                          next[idx()] = e.currentTarget.value;
                          setPlanSteps(next);
                        }}
                        class="input !h-[var(--h-sm)] flex-1 min-w-0 text-[12px]"
                      />
                      <button
                        type="button"
                        class="btn btn--ghost btn--icon btn--sm text-[var(--text-3)] hover:text-[var(--danger)] shrink-0"
                        title={isVi() ? 'Xóa bước' : 'Remove step'}
                        aria-label={isVi() ? 'Xóa bước' : 'Remove step'}
                        onClick={() => setPlanSteps(planSteps().filter((_, i) => i !== idx()))}
                      >
                        <Trash2 class="w-3 h-3" />
                      </button>
                    </div>
                  )}
                </For>
              </div>
              <div class="flex items-center gap-1.5">
                <input
                  type="text"
                  placeholder={isVi() ? 'Thêm truy vấn con...' : 'Add custom sub-query...'}
                  value={newStepText()}
                  onInput={(e) => setNewStepText(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                    if (e.key === 'Enter' && newStepText().trim()) {
                      setPlanSteps([...planSteps(), newStepText().trim()]);
                      setNewStepText('');
                    }
                  }}
                  class="input !h-[var(--h-sm)] flex-1 min-w-0 text-[12px]"
                />
                <button
                  type="button"
                  class="btn btn--sm shrink-0"
                  aria-label={isVi() ? 'Thêm bước' : 'Add step'}
                  onClick={() => {
                    if (!newStepText().trim()) return;
                    setPlanSteps([...planSteps(), newStepText().trim()]);
                    setNewStepText('');
                  }}
                >
                  <Plus class="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  data-testid="run-research-answer-btn"
                  disabled={busy()}
                  class="btn btn--primary btn--sm shrink-0"
                  onClick={() => void handleRunMultiStepAnswer()}
                >
                  <Play class="w-3 h-3" />
                  <span>{isVi() ? 'Tổng hợp' : 'Answer'}</span>
                </button>
              </div>
            </div>
          </Show>
        </div>

        {/* Filter Tabs */}
        <div class="tabs px-3 !gap-1 shrink-0" role="tablist" aria-label={isVi() ? 'Lọc nguồn' : 'Filter sources'}>
          {(
            [
              { id: 'all', label: `${isVi() ? 'Tất cả' : 'All'} (${counts().all})` },
              { id: 'searched', label: `${isVi() ? 'Đã tìm' : 'Searched'} (${counts().searched})` },
              { id: 'viewed', label: `${isVi() ? 'Đã xem' : 'Viewed'} (${counts().viewed})` },
              { id: 'extracted', label: `${isVi() ? 'Đã trích' : 'Extracted'} (${counts().extracted})` },
              { id: 'blocked', label: `${isVi() ? 'Bị chặn' : 'Blocked'} (${counts().blocked})` },
            ] as const
          ).map((item) => (
            <button
              type="button"
              role="tab"
              aria-selected={tab() === item.id}
              onClick={() => setTab(item.id)}
              class="tab !h-9 !px-2 text-[12px]"
            >
              {item.label}
            </button>
          ))}
        </div>

        {/* Source Cards List */}
        <div class="flex-1 overflow-y-auto p-4 flex flex-col gap-2.5">
          <Show
            when={filteredSources().length > 0}
            fallback={
              <div class="py-8 text-[12.5px] text-[var(--text-3)] text-center leading-relaxed">
                {isVi()
                  ? 'Chưa có nguồn nào trong bộ lọc này. Hãy chạy truy vấn ở trên hoặc nhấp vào trích dẫn [S###].'
                  : 'No research sources in this filter yet. Run a query above or click an inline [S###] citation.'}
              </div>
            }
          >
            <For each={filteredSources()}>
              {(src) => {
                const isFocused = () => focusedCitationId() === src.citationId;
                const isBlocked = () => ['blocked', 'auth_required', 'failed'].includes(src.status.toLowerCase());
                return (
                  <div
                    class="card p-3 flex flex-col gap-1.5 text-[12.5px]"
                    classList={{
                      '!border-[var(--accent-line)] bg-[var(--surface-3)]': isFocused(),
                    }}
                  >
                    <div class="flex items-center justify-between gap-2 font-mono text-[11px]">
                      <div class="flex items-center gap-1.5 min-w-0">
                        <span
                          class={
                            src.citationId.startsWith('G')
                              ? 'chip chip--mono status--ok'
                              : 'chip chip--accent chip--mono'
                          }
                        >
                          [{src.citationId}]
                        </span>
                        <span class="chip">{src.status}</span>
                        <Show when={src.evidenceGrade}>
                          <span class="chip chip--mono">{src.evidenceGrade}</span>
                        </Show>
                      </div>
                      <Show when={isFocused()}>
                        <button
                          type="button"
                          class="btn btn--ghost btn--sm !h-6 text-[11px]"
                          onClick={() => setFocusedCitationId(null)}
                        >
                          {isVi() ? 'Bỏ chọn' : 'Clear focus'}
                        </button>
                      </Show>
                    </div>

                    <div class="font-medium text-[var(--text-1)] line-clamp-2">
                      {maskText(src.title || src.domain || src.url || src.citationId, privacyMask())}
                    </div>

                    <Show when={src.canonicalUrl || src.url}>
                      <div class="text-[11px] font-mono text-[var(--text-3)] truncate">
                        {maskText(src.canonicalUrl || src.url, privacyMask())}
                      </div>
                    </Show>

                    <Show when={isBlocked() && src.blockedReason}>
                      <div class="status status--danger text-[11.5px] font-mono">
                        <ShieldAlert class="w-3.5 h-3.5 shrink-0" />
                        <span>
                          {src.blockedReason} ({isVi() ? 'không vượt cổng' : 'non-bypass enforced'})
                        </span>
                      </div>
                    </Show>

                    <Show when={src.excerpt}>
                      <div class="text-[12px] text-[var(--text-2)] line-clamp-3 leading-relaxed">
                        {maskText(src.excerpt!, privacyMask())}
                      </div>
                    </Show>

                    <div class="flex flex-wrap items-center justify-between gap-1 pt-1">
                      <div class="flex items-center gap-1">
                        <button
                          type="button"
                          class="btn btn--ghost btn--sm !h-6 text-[11.5px]"
                          onClick={() =>
                            openSourcePreview({
                              id: src.citationId,
                              name: `${src.citationId}-${(src.title || 'source').slice(0, 28)}.md`,
                              kind: 'markdown',
                              sha256: src.sha256,
                              sourceUrl: src.canonicalUrl || src.url,
                              content:
                                src.content ||
                                `# ${src.title || src.citationId}\n\n- URL: ${src.canonicalUrl || src.url}\n- Status: ${src.status}\n- Grade: ${src.evidenceGrade || 'OBSERVED'}\n\n${src.excerpt || ''}`,
                            })
                          }
                        >
                          <Eye class="w-3 h-3" />
                          <span>{isVi() ? 'Xem' : 'Preview'}</span>
                        </button>
                        <button
                          type="button"
                          class="btn btn--ghost btn--sm !h-6 text-[11.5px]"
                          onClick={() => void handlePin(src, 'global')}
                        >
                          <Pin class="w-3 h-3" />
                          <span>Global</span>
                        </button>
                        <button
                          type="button"
                          class="btn btn--ghost btn--sm !h-6 text-[11.5px]"
                          onClick={() => void handlePin(src, 'atelier')}
                        >
                          <BookOpen class="w-3 h-3" />
                          <span>Atelier</span>
                        </button>
                      </div>
                      <button
                        type="button"
                        class="btn btn--ghost btn--sm !h-6 text-[11.5px]"
                        onClick={() =>
                          openQuoteBtw({
                            text: src.excerpt || src.title || src.url,
                            sourceLabel: `[${src.citationId}] ${src.title || src.domain || 'Source'}`,
                            surface: 'chat',
                          })
                        }
                      >
                        <MessageSquareQuote class="w-3 h-3" />
                        <span>BTW</span>
                      </button>
                    </div>
                  </div>
                );
              }}
            </For>
          </Show>

          <Show when={toolOutput()}>
            <div class="pt-2">
              <StructuredPayloadView
                data={toolOutput()}
                title={isVi() ? 'Kết quả trích xuất / bảng gần nhất' : 'Latest research / table receipt'}
                compact
              />
            </div>
          </Show>
        </div>
      </div>
    </Show>
  );
}
