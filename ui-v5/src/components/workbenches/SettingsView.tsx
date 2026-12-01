import { For, Show, createEffect, createSignal, onMount } from 'solid-js';
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Clock,
  Download,
  KeyRound,
  PanelLeft,
  RefreshCw,
  Trash2,
  WifiOff,
} from 'lucide-solid';
import { api } from '@/api/client';
import { fmtBytes, fmtNumber, langPref, setLangPref, t } from '@/i18n';
import {
  type DensityPref,
  applyContrastMode,
  applyDensityMode,
  applyMotionMode,
  applyProviderBaseUrl,
  applyTheme,
  applyWireDialect,
  contrastPref,
  densityPref,
  flashNotice,
  health,
  hydrateStudioStartup,
  messages,
  modelCatalog,
  modelConfig,
  motionPref,
  openObservabilityTab,
  openWorkbench,
  privacyMask,
  providerBaseUrl,
  sessions,
  setComposerDraft,
  setPrivacyMask,
  setSidebarOpen,
  themePref,
  updateDualModelConfig,
  wireDialect,
  wsConnected,
} from '@/state/studio';
import type { EffortLevel, ThemeId, WireDialect } from '@/types';
import { downloadTextFile } from '@/utils/privacy';

interface ThemeCardOption {
  id: ThemeId;
  labelVi: string;
  labelEn: string;
  sideBg: string;
  mainBg: string;
  dividerColor: string;
}

const THEME_CARDS: ThemeCardOption[] = [
  {
    id: 'obsidian',
    labelVi: 'Tối',
    labelEn: 'Dark',
    sideBg: '#131417',
    mainBg: '#0E0F11',
    dividerColor: '#2B2D33',
  },
  {
    id: 'alabaster',
    labelVi: 'Sáng',
    labelEn: 'Light',
    sideBg: '#EFEEEA',
    mainBg: '#F6F5F2',
    dividerColor: '#DAD7CF',
  },
  {
    id: 'system',
    labelVi: 'Theo hệ thống',
    labelEn: 'System',
    sideBg: '#131417',
    mainBg: '#F6F5F2',
    dividerColor: '#2B2D33',
  },
  {
    id: 'titanium',
    labelVi: 'Titanium',
    labelEn: 'Titanium',
    sideBg: '#181A20',
    mainBg: '#13151A',
    dividerColor: '#333845',
  },
  {
    id: 'blueprint',
    labelVi: 'Blueprint',
    labelEn: 'Blueprint',
    sideBg: '#0F1420',
    mainBg: '#0A0E16',
    dividerColor: '#2A3854',
  },
];

const WIRE_DIALECTS: Array<{ id: WireDialect; label: string }> = [
  { id: 'auto', label: 'Auto' },
  { id: 'chat', label: 'Chat Completions' },
  { id: 'responses', label: 'Responses API' },
  { id: 'messages', label: 'Anthropic Messages' },
  { id: 'gemini', label: 'Gemini GenerateContent' },
];

const EFFORT_LEVELS: EffortLevel[] = ['low', 'medium', 'high', 'xhigh', 'max'];

interface ShortcutRow {
  id: string;
  actionVi: string;
  actionEn: string;
  keys: string[];
  range?: boolean;
}

const SHORTCUTS: ShortcutRow[] = [
  {
    id: 'palette',
    actionVi: 'Mở bảng lệnh',
    actionEn: 'Open command palette',
    keys: ['Ctrl K'],
  },
  {
    id: 'sidebar',
    actionVi: 'Ẩn / hiện thanh bên',
    actionEn: 'Show / hide sidebar',
    keys: ['Ctrl B'],
  },
  {
    id: 'inspector',
    actionVi: 'Ẩn / hiện bảng chi tiết',
    actionEn: 'Show / hide details panel',
    keys: ['Ctrl .'],
  },
  {
    id: 'settings',
    actionVi: 'Mở cài đặt',
    actionEn: 'Open settings',
    keys: ['Ctrl ,'],
  },
  {
    id: 'views',
    actionVi: 'Chuyển màn hình',
    actionEn: 'Switch screen',
    keys: ['Alt 1', 'Alt 7'],
    range: true,
  },
  {
    id: 'send',
    actionVi: 'Gửi prompt',
    actionEn: 'Send prompt',
    keys: ['Ctrl Enter'],
  },
  {
    id: 'theme',
    actionVi: 'Đổi chủ đề',
    actionEn: 'Change theme',
    keys: ['Alt T'],
  },
  {
    id: 'privacy',
    actionVi: 'Bật / tắt mặt nạ riêng tư',
    actionEn: 'Toggle privacy mask',
    keys: ['P'],
  },
  {
    id: 'escape',
    actionVi: 'Đóng hộp thoại · huỷ dán (không đổi bản nháp)',
    actionEn: 'Close dialog / modal',
    keys: ['Esc'],
  },
];

export function SettingsView() {
  const tr = (vi: string, en: string) => (langPref() === 'vi' ? vi : en);

  const [baseUrlDraft, setBaseUrlDraft] = createSignal<string>(providerBaseUrl());
  const [rechecking, setRechecking] = createSignal<boolean>(false);
  const [refreshingModels, setRefreshingModels] = createSignal<boolean>(false);

  // Provider API Key Quick Editor (CredMan backed)
  const [credList, setCredList] = createSignal<
    Array<{ target: string; kind: string; label: string; masked_hint?: string; maskedHint?: string }>
  >([]);
  const [credTarget, setCredTarget] = createSignal<string>('htmustc-claude');
  const [credLabel, setCredLabel] = createSignal<string>('Anthropic / Claude API Key');
  const [credSecret, setCredSecret] = createSignal<string>('');
  const [credSaving, setCredSaving] = createSignal<boolean>(false);

  createEffect(() => {
    setBaseUrlDraft(providerBaseUrl());
  });

  const loadCreds = async () => {
    const res = await api.listCredentials(privacyMask());
    if (res.ok && Array.isArray(res.data.credentials)) {
      setCredList(res.data.credentials);
    }
  };

  onMount(() => {
    void loadCreds();
  });

  const handleRecheck = async () => {
    setRechecking(true);
    try {
      await hydrateStudioStartup(true);
      await loadCreds();
      flashNotice(tr('Đã kiểm tra lại trạng thái hệ thống.', 'Diagnostics refreshed.'));
    } finally {
      setRechecking(false);
    }
  };

  const handleRefreshModels = async () => {
    setRefreshingModels(true);
    try {
      await hydrateStudioStartup(true);
      await loadCreds();
      flashNotice(tr('Đã làm mới danh mục mô hình & nhà cung cấp.', 'Refreshed models & provider status.'));
    } finally {
      setRefreshingModels(false);
    }
  };

  const saveBaseUrl = () => {
    applyProviderBaseUrl(baseUrlDraft());
    flashNotice(tr('Đã cập nhật Base URL nhà cung cấp.', 'Provider Base URL updated.'));
  };

  const handleSaveCred = async () => {
    const target = credTarget().trim();
    const secret = credSecret().trim();
    if (!target || !secret) return;
    setCredSaving(true);
    try {
      const res = await api.saveCredential(target, 'api_key', credLabel().trim() || target, secret);
      if (res.ok) {
        setCredSecret('');
        await loadCreds();
        await hydrateStudioStartup(true);
        flashNotice(tr(`Đã lưu khóa ${target} vào Windows CredMan.`, `Saved ${target} key to Windows CredMan.`));
      } else {
        flashNotice(`${tr('Lỗi lưu khóa', 'Key save error')} (${res.error.code}): ${res.error.message}`);
      }
    } finally {
      setCredSaving(false);
    }
  };

  const handleExportLocalData = () => {
    const now = new Date();
    const pad = (n: number) => String(n).padStart(2, '0');
    const filename = `omnia-local-chat-${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}.json`;
    const payload = {
      app: 'omnia-studio',
      kind: 'local-chat',
      version: 1,
      exportedAt: now.toISOString(),
      preferences: {
        theme: themePref(),
        density: densityPref(),
        contrast: contrastPref(),
        motion: motionPref(),
        lang: langPref(),
        wireDialect: wireDialect(),
        privacyMask: privacyMask(),
      },
      sessions: sessions.map((s) => ({
        id: s.id,
        title: s.title,
        updatedAt: s.updated_at ?? null,
      })),
      activeMessagesCount: messages.length,
    };
    downloadTextFile(filename, JSON.stringify(payload, null, 2), 'application/json');
    flashNotice(tr(`Đã xuất dữ liệu cục bộ (${filename})`, `Local data exported (${filename})`));
  };

  const handleClearLocalData = () => {
    setComposerDraft('');
    try {
      if (typeof localStorage !== 'undefined') {
        const toRemove: string[] = [];
        for (let i = 0; i < localStorage.length; i += 1) {
          const k = localStorage.key(i);
          if (k && (k.startsWith('omnia.ui.chat.') || k.startsWith('omnia.studio.draft'))) {
            toRemove.push(k);
          }
        }
        for (const k of toRemove) {
          localStorage.removeItem(k);
        }
      }
    } catch {
      // ignore storage errors
    }
    flashNotice(tr('Đã xoá bản nháp và dữ liệu hội thoại cục bộ.', 'Cleared local chat drafts and cached records.'));
  };

  const isStudioOnline = () => Boolean(health.studioOnline ?? health.ok);

  return (
    <div
      data-testid="settings-view"
      class="h-full flex flex-col overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
    >
      {/* PR#1 52px Topbar */}
      <header class="topbar">
        <div class="flex items-center gap-3 min-w-0">
          <button
            type="button"
            class="btn btn--ghost btn--icon md:hidden"
            aria-label={tr('Mở thanh bên', 'Open sidebar')}
            onClick={() => setSidebarOpen(true)}
          >
            <PanelLeft class="w-4 h-4" />
          </button>
          <h1 class="topbar__title">{tr('Cài đặt', 'Settings')}</h1>
        </div>

        <button
          type="button"
          class="btn btn--ghost btn--sm"
          onClick={() => openWorkbench('chat')}
          title={tr('Quay lại Hội thoại (Esc)', 'Back to Chat (Esc)')}
        >
          <span>{tr('Hội thoại', 'Chat')}</span>
          <kbd class="kbd">Esc</kbd>
        </button>
      </header>

      {/* PR#1 Centered Single-Column Scrolling Stack (max-w-[820px], padding 24px 32px 48px, gap 20px) */}
      <div class="flex-1 min-h-0 overflow-y-auto">
        <div class="max-w-[820px] flex flex-col gap-5 pt-6 px-4 sm:px-8 pb-12">
          {/* =================================================================
              1. APPEARANCE (.card — PIXEL-FAITHFUL TO 08 & 09_pr1_settings)
              ================================================================= */}
          <section
            id="settings-appearance"
            data-testid="settings-appearance-section"
            class="card"
            aria-labelledby="settings-appearance-title"
          >
            <div class="card__header">
              <h2 class="card__title" id="settings-appearance-title">
                {tr('Giao diện', 'Appearance')}
              </h2>
            </div>

            <div class="card__body flex flex-col gap-5">
              {/* Theme Miniature Window-Preview Radio Cards (172px wide, 64px split preview, warm amber border & ✓) */}
              <div class="flex flex-col gap-1.5">
                <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" id="settings-theme-label">
                  {tr('Chủ đề', 'Theme')}
                </span>

                <div
                  class="flex flex-wrap gap-3"
                  role="radiogroup"
                  aria-labelledby="settings-theme-label"
                >
                  <For each={THEME_CARDS}>
                    {(card) => {
                      const checked = () => themePref() === card.id;
                      return (
                        <button
                          type="button"
                          role="radio"
                          data-theme-option={card.id}
                          aria-checked={checked()}
                          aria-pressed={checked()}
                          onClick={() => applyTheme(card.id)}
                          class="card card--interactive flex flex-col gap-2 w-[172px] max-w-full p-2 text-left text-[var(--text-1)] cursor-pointer"
                          style={{
                            'border-color': checked() ? 'var(--accent)' : undefined,
                            'box-shadow': checked() ? '0 0 0 1px var(--accent)' : undefined,
                          }}
                        >
                          {/* 64px Miniature Split Sidebar + Canvas Window Preview */}
                          <span
                            class="flex h-[64px] w-full rounded-[var(--r-2)] overflow-hidden border border-[var(--line-2)]"
                            aria-hidden="true"
                          >
                            <span
                              class="w-[34%] h-full"
                              style={{
                                background: card.sideBg,
                                'border-right': `1px solid ${card.dividerColor}`,
                              }}
                            />
                            <span
                              class="flex-1 h-full"
                              style={{
                                background: card.mainBg,
                              }}
                            />
                          </span>

                          {/* Label + Warm Amber Checkmark ✓ */}
                          <span class="flex items-center justify-between w-full">
                            <span class="text-[var(--fs-sm)] font-semibold">
                              {langPref() === 'vi' ? card.labelVi : card.labelEn}
                            </span>
                            <Show when={checked()}>
                              <Check class="w-4 h-4 text-[var(--accent-text)] shrink-0" />
                            </Show>
                          </span>
                        </button>
                      );
                    }}
                  </For>
                </div>
              </div>

              {/* Density Row */}
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-col gap-0.5 min-w-0 flex-1 basis-[240px]">
                  <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" id="settings-density-label">
                    {tr('Mật độ', 'Density')}
                  </span>
                  <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                    {tr('Gọn giảm chiều cao điều khiển xuống 28px.', 'Compact lowers control height to 28px.')}
                  </span>
                </div>

                <div class="seg" role="radiogroup" aria-labelledby="settings-density-label">
                  {(
                    [
                      { id: 'comfortable', labelVi: 'Thoải mái', labelEn: 'Comfortable' },
                      { id: 'compact', labelVi: 'Gọn', labelEn: 'Compact' },
                    ] as Array<{ id: DensityPref; labelVi: string; labelEn: string }>
                  ).map((d) => (
                    <button
                      type="button"
                      role="radio"
                      class="seg__item"
                      aria-checked={densityPref() === d.id}
                      aria-pressed={densityPref() === d.id}
                      onClick={() => applyDensityMode(d.id)}
                    >
                      {langPref() === 'vi' ? d.labelVi : d.labelEn}
                    </button>
                  ))}
                </div>
              </div>

              {/* High Contrast (WCAG AAA) Row */}
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-col gap-0.5 min-w-0 flex-1 basis-[240px]">
                  <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" id="settings-contrast-label">
                    {tr('Tương phản cao (WCAG AAA)', 'High contrast (WCAG AAA)')}
                  </span>
                  <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                    {tr(
                      'Nâng độ tương phản viền và chữ lên trên 7:1 theo chuẩn WCAG 2.2 AAA.',
                      'Elevates surface hairlines and text contrast above 7:1 for precision legibility.',
                    )}
                  </span>
                </div>

                <button
                  type="button"
                  role="switch"
                  aria-checked={contrastPref() === 'more'}
                  aria-labelledby="settings-contrast-label"
                  onClick={() => applyContrastMode(contrastPref() === 'more' ? 'default' : 'more')}
                  class="om-switch"
                >
                  <span class="om-switch-thumb" />
                </button>
              </div>

              {/* Reduce Motion Row */}
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-col gap-0.5 min-w-0 flex-1 basis-[240px]">
                  <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" id="settings-motion-label">
                    {tr('Giảm chuyển động', 'Reduce motion')}
                  </span>
                  <span class="text-[var(--fs-xs)] text-[var(--text-3)]" id="settings-motion-hint">
                    {tr(
                      'Bật để tắt hiệu ứng chuyển động; thiết lập giảm chuyển động của hệ điều hành luôn được tôn trọng.',
                      "Turn on to disable motion effects; the operating system's reduced-motion setting is always honoured.",
                    )}
                  </span>
                </div>

                <button
                  type="button"
                  role="switch"
                  aria-checked={motionPref() === 'reduced'}
                  aria-labelledby="settings-motion-label"
                  aria-describedby="settings-motion-hint"
                  onClick={() => applyMotionMode(motionPref() === 'reduced' ? 'system' : 'reduced')}
                  class="om-switch"
                >
                  <span class="om-switch-thumb" />
                </button>
              </div>
            </div>
          </section>

          {/* =================================================================
              2. LANGUAGE (.card — PIXEL-FAITHFUL TO 08 & 09_pr1_settings)
              ================================================================= */}
          <section id="settings-language" class="card" aria-labelledby="settings-language-title">
            <div class="card__header">
              <h2 class="card__title" id="settings-language-title">
                {tr('Ngôn ngữ', 'Language')}
              </h2>
            </div>

            <div class="card__body flex flex-wrap items-center justify-between gap-2">
              <span class="text-[var(--fs-xs)] text-[var(--text-3)] flex-1 basis-[260px]" id="settings-lang-hint">
                {tr(
                  'Áp dụng ngay, không tải lại trang. Nội dung phiên giữ nguyên ngôn ngữ gốc.',
                  'Applies immediately without reloading. Session content keeps its original language.',
                )}
              </span>

              <div
                class="seg"
                role="radiogroup"
                aria-label={tr('Ngôn ngữ giao diện', 'Interface language')}
                aria-describedby="settings-lang-hint"
              >
                <button
                  type="button"
                  role="radio"
                  lang="vi"
                  class="seg__item"
                  aria-checked={langPref() === 'vi'}
                  aria-pressed={langPref() === 'vi'}
                  onClick={() => setLangPref('vi')}
                >
                  Tiếng Việt
                </button>
                <button
                  type="button"
                  role="radio"
                  lang="en"
                  class="seg__item"
                  aria-checked={langPref() === 'en'}
                  aria-pressed={langPref() === 'en'}
                  onClick={() => setLangPref('en')}
                >
                  English
                </button>
              </div>
            </div>
          </section>

          {/* =================================================================
              3. MODELS & PROVIDERS (.card — ABSORBED FROM SUB IN PURE PR#1)
              ================================================================= */}
          <section id="settings-models" class="card" aria-labelledby="settings-models-title">
            <div class="card__header">
              <h2 class="card__title" id="settings-models-title">
                {tr('Mô hình & Nhà cung cấp', 'Models & Providers')}
              </h2>
              <button
                type="button"
                class="btn btn--primary btn--sm"
                disabled={refreshingModels()}
                onClick={() => void handleRefreshModels()}
              >
                <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': refreshingModels() }} />
                <span>{tr('Làm mới mô hình', 'Refresh Models')}</span>
              </button>
            </div>

            <div class="card__body flex flex-col gap-4">
              {/* Default Main Model + Effort */}
              <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div class="flex flex-col gap-1.5">
                  <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="settings-main-model">
                    {tr('Mô hình chính mặc định', 'Default Main Model')}
                  </label>
                  <select
                    id="settings-main-model"
                    aria-label="Default Main Model"
                    value={modelConfig.mainModel}
                    onChange={(e) => void updateDualModelConfig({ mainModel: e.currentTarget.value })}
                    class="select"
                  >
                    <For each={modelCatalog}>
                      {(m) => (
                        <option value={m.spec}>
                          {m.name} ({m.provider})
                        </option>
                      )}
                    </For>
                  </select>
                </div>

                <div class="flex flex-col gap-1.5">
                  <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]">
                    {tr('Mức suy luận chính (Effort)', 'Main Reasoning Effort')}
                  </span>
                  <div class="om-effort-track" role="group" aria-label="Main Reasoning Effort">
                    <For each={EFFORT_LEVELS}>
                      {(eff) => (
                        <button
                          type="button"
                          class="om-effort-stop"
                          aria-pressed={modelConfig.mainEffort === eff}
                          onClick={() => void updateDualModelConfig({ mainEffort: eff })}
                        >
                          {eff}
                        </button>
                      )}
                    </For>
                  </div>
                </div>
              </div>

              {/* Subagent Model + Effort */}
              <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div class="flex flex-col gap-1.5">
                  <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="settings-subagent-model">
                    {tr('Mô hình tác tử phụ (Subagent)', 'Subagent Model')}
                  </label>
                  <select
                    id="settings-subagent-model"
                    aria-label="Subagent Model"
                    value={modelConfig.subagentModel}
                    onChange={(e) => void updateDualModelConfig({ subagentModel: e.currentTarget.value })}
                    class="select"
                  >
                    <For each={modelCatalog}>
                      {(m) => (
                        <option value={m.spec}>
                          {m.name} ({m.provider})
                        </option>
                      )}
                    </For>
                  </select>
                </div>

                <div class="flex flex-col gap-1.5">
                  <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]">
                    {tr('Mức suy luận phụ (Subagent Effort)', 'Subagent Reasoning Effort')}
                  </span>
                  <div class="om-effort-track" role="group" aria-label="Subagent Reasoning Effort">
                    <For each={EFFORT_LEVELS}>
                      {(eff) => (
                        <button
                          type="button"
                          class="om-effort-stop"
                          aria-pressed={modelConfig.subagentEffort === eff}
                          onClick={() => void updateDualModelConfig({ subagentEffort: eff })}
                        >
                          {eff}
                        </button>
                      )}
                    </For>
                  </div>
                </div>
              </div>

              {/* Wire Dialect + Provider Base URL */}
              <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div class="flex flex-col gap-1.5">
                  <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="settings-wire-dialect">
                    {tr('Giao thức kết nối (Wire Dialect)', 'Wire Dialect')}
                  </label>
                  <select
                    id="settings-wire-dialect"
                    aria-label="Wire Dialect"
                    value={wireDialect()}
                    onChange={(e) => applyWireDialect(e.currentTarget.value as WireDialect)}
                    class="select"
                  >
                    <For each={WIRE_DIALECTS}>{(d) => <option value={d.id}>{d.label}</option>}</For>
                  </select>
                </div>

                <div class="flex flex-col gap-1.5">
                  <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="settings-provider-url">
                    {tr('Base URL nhà cung cấp', 'Provider Base URL')}
                  </label>
                  <div class="flex items-center gap-2">
                    <input
                      id="settings-provider-url"
                      type="url"
                      value={baseUrlDraft()}
                      onInput={(e) => setBaseUrlDraft(e.currentTarget.value)}
                      placeholder="https://api.example.com/v1"
                      aria-label="Provider Base URL"
                      class="input font-mono"
                    />
                    <button type="button" onClick={saveBaseUrl} class="btn shrink-0">
                      {t('common.save')}
                    </button>
                  </div>
                </div>
              </div>

              {/* Provider API Key Status & Windows CredMan Editor */}
              <div class="pt-3 border-t border-[var(--line-1)] flex flex-col gap-3">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]">
                      {tr('Khóa API Nhà cung cấp (Windows CredMan)', 'Provider API Keys (Windows CredMan)')}
                    </span>
                    <span class={health.providerConfigured ? 'status status--ok' : 'status status--warn'}>
                      {health.providerConfigured
                        ? tr('Đã cấu hình', 'Configured')
                        : tr('Chưa cấu hình', 'Not configured')}
                    </span>
                  </div>

                  <button
                    type="button"
                    onClick={() => openObservabilityTab('vault')}
                    class="btn btn--sm"
                  >
                    <KeyRound class="w-3.5 h-3.5" />
                    <span>{tr('Mở Kho khóa', 'Open Key Vault')}</span>
                  </button>
                </div>

                <Show when={credList().length > 0}>
                  <div class="flex flex-wrap items-center gap-1.5">
                    <For each={credList()}>
                      {(c) => (
                        <span class="chip chip--mono">
                          {c.target}: {c.maskedHint ?? c.masked_hint ?? '••••'}
                        </span>
                      )}
                    </For>
                  </div>
                </Show>

                <div class="grid grid-cols-1 sm:grid-cols-[160px_1fr_1fr_auto] gap-2">
                  <select
                    aria-label="Provider Target"
                    value={credTarget()}
                    onChange={(e) => setCredTarget(e.currentTarget.value)}
                    class="select font-mono"
                  >
                    <option value="htmustc-claude">htmustc-claude</option>
                    <option value="htmustc-openai">htmustc-openai</option>
                    <option value="htmustc-gemini">htmustc-gemini</option>
                    <option value="htmustc-codex">htmustc-codex</option>
                  </select>
                  <input
                    type="text"
                    value={credLabel()}
                    onInput={(e) => setCredLabel(e.currentTarget.value)}
                    placeholder={tr('Nhãn khóa...', 'Key label...')}
                    class="input"
                  />
                  <input
                    type="password"
                    value={credSecret()}
                    onInput={(e) => setCredSecret(e.currentTarget.value)}
                    placeholder={tr('Nhập khóa API lưu vào CredMan...', 'Paste API key for CredMan...')}
                    class="input font-mono"
                  />
                  <button
                    type="button"
                    class="btn btn--primary"
                    disabled={credSaving() || !credSecret().trim()}
                    onClick={() => void handleSaveCred()}
                  >
                    {tr('Lưu khóa', 'Save Key')}
                  </button>
                </div>
              </div>
            </div>
          </section>

          {/* =================================================================
              4. KEYBOARD SHORTCUTS (.card — EXACT PR#1 .pr1-table WITH .kbd)
              ================================================================= */}
          <section id="settings-keys" class="card" aria-labelledby="settings-keys-title">
            <div class="card__header">
              <h2 class="card__title" id="settings-keys-title">
                {tr('Phím tắt', 'Keyboard shortcuts')}
              </h2>
            </div>

            <div class="table-wrap">
              <table class="pr1-table">
                <caption class="sr-only">{tr('Phím tắt', 'Keyboard shortcuts')}</caption>
                <tbody>
                  <For each={SHORTCUTS}>
                    {(row) => (
                      <tr>
                        <th
                          scope="row"
                          class="font-normal text-left text-[var(--text-1)] py-3 px-3 border-b border-[var(--line-1)]"
                        >
                          {langPref() === 'vi' ? row.actionVi : row.actionEn}
                        </th>
                        <td class="text-right whitespace-nowrap py-3 px-3 border-b border-[var(--line-1)]">
                          <Show
                            when={row.range && row.keys.length === 2}
                            fallback={
                              <For each={row.keys}>
                                {(k) => <kbd class="kbd ml-1">{k}</kbd>}
                              </For>
                            }
                          >
                            <kbd class="kbd">{row.keys[0]}</kbd>
                            <span class="text-[var(--text-3)] mx-1">…</span>
                            <kbd class="kbd">{row.keys[1]}</kbd>
                          </Show>
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </section>

          {/* =================================================================
              5. DIAGNOSTICS (.card — PR#1 4-COLUMN KEY-VALUE GRID + RE-CHECK)
              ================================================================= */}
          <section id="settings-diag" class="card" aria-labelledby="settings-diag-title">
            <div class="card__header">
              <h2 class="card__title" id="settings-diag-title">
                {tr('Chẩn đoán', 'Diagnostics')}
              </h2>
              <button
                type="button"
                class="btn btn--sm"
                disabled={rechecking()}
                onClick={() => void handleRecheck()}
              >
                <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': rechecking() }} />
                <span>{rechecking() ? tr('Đang kiểm tra…', 'Checking…') : tr('Kiểm tra lại', 'Re-check')}</span>
              </button>
            </div>

            <div class="card__body flex flex-col gap-5" aria-busy={rechecking()}>
              <div class="flex flex-wrap items-center gap-2">
                <Show
                  when={isStudioOnline()}
                  fallback={
                    <span class="status status--warn">
                      <Clock class="w-3 h-3" />
                      <span>{tr('Đang kết nối…', 'Connecting…')}</span>
                    </span>
                  }
                >
                  <span class="status status--ok">
                    <CheckCircle2 class="w-3 h-3" />
                    <span>{tr('Đã kết nối', 'Connected')}</span>
                  </span>
                </Show>
                <span class="text-[var(--fs-xs)] text-[var(--text-3)]">GET /api/health</span>
              </div>

              <Show when={!isStudioOnline()}>
                <div class="banner banner--danger" role="alert">
                  <WifiOff class="w-4 h-4 shrink-0 mt-0.5 text-[var(--danger)]" />
                  <div class="flex flex-col gap-0.5">
                    <span class="font-semibold text-[var(--text-1)]">
                      {tr('Không kết nối được omnia-studio.exe', 'Cannot reach omnia-studio.exe')}
                    </span>
                    <span>
                      {tr(
                        'Các giá trị bên dưới là lần đọc cuối thành công hoặc cấu hình mặc định.',
                        'The values below are the last successful reading or default configuration.',
                      )}
                    </span>
                  </div>
                </div>
              </Show>

              {/* PR#1 4-Column Key-Value Grid (.settings-kv) */}
              <dl class="grid grid-cols-[max-content_minmax(0,1fr)] sm:grid-cols-[max-content_minmax(0,1fr)_max-content_minmax(0,1fr)] gap-x-4 gap-y-2 text-[var(--fs-sm)] m-0">
                <dt class="text-[var(--text-3)]">{tr('Máy chủ', 'Host')}</dt>
                <dd class="font-mono text-[var(--text-1)] m-0 break-all">
                  {typeof window !== 'undefined' ? window.location.host : '127.0.0.1:8787'}
                </dd>

                <dt class="text-[var(--text-3)]">Engine</dt>
                <dd class="text-[var(--text-1)] m-0">
                  {fmtNumber(health.crateCount ?? 18)} crates ·{' '}
                  {health.rustFiles != null ? `${fmtNumber(health.rustFiles)} Rust files` : 'Full Native Rust'}
                </dd>

                <dt class="text-[var(--text-3)]">{tr('Trình biên dịch', 'Compiler')}</dt>
                <dd class="font-mono text-[var(--text-1)] m-0">{health.compiler || 'rustc'}</dd>

                <dt class="text-[var(--text-3)]">{tr('Bộ nhớ làm việc', 'Working set')}</dt>
                <dd class="tabular-nums text-[var(--text-1)] m-0">{fmtBytes(health.workingSetBytes)}</dd>

                <dt class="text-[var(--text-3)]">Token budget</dt>
                <dd class="font-mono tabular-nums text-[var(--text-1)] m-0">
                  {health.tokenBudget === null ? 'null' : fmtNumber(health.tokenBudget)}
                </dd>

                <dt class="text-[var(--text-3)]">{tr('Cổng hoạt động', 'Active port')}</dt>
                <dd class="font-mono tabular-nums text-[var(--text-1)] m-0">
                  {health.activePort ?? (typeof window !== 'undefined' ? window.location.port || '8787' : '8787')} ·{' '}
                  {wsConnected() ? 'WS + HTTP' : 'HTTP'}
                </dd>

                <dt class="text-[var(--text-3)]">{tr('Nhánh Git', 'Git branch')}</dt>
                <dd class="font-mono text-[var(--text-1)] m-0">{health.branch || 'omnia-sota-harness'}</dd>

                <dt class="text-[var(--text-3)]">{tr('Nhà cung cấp', 'Providers')}</dt>
                <dd class="font-mono text-[var(--text-1)] m-0 truncate">
                  {(health.configuredProviders?.length ?? 0) > 0
                    ? (health.configuredProviders ?? []).join(', ')
                    : 'CredMan Vault'}
                </dd>
              </dl>
            </div>
          </section>

          {/* =================================================================
              6. LOCAL DATA & PRIVACY (.card — PRIVACY MASK + EXPORT + CLEAR)
              ================================================================= */}
          <section id="settings-local" class="card" aria-labelledby="settings-local-title">
            <div class="card__header">
              <h2 class="card__title" id="settings-local-title">
                {tr('Dữ liệu cục bộ & Quyền riêng tư', 'Local data & Privacy')}
              </h2>
            </div>

            <div class="card__body flex flex-col gap-5">
              {/* Privacy Mask Row */}
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-col gap-0.5 min-w-0 flex-1 basis-[240px]">
                  <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" id="settings-privacy-label">
                    {tr('Mặt nạ che dữ liệu nhạy cảm toàn cục', 'Global Privacy Redaction Mask')}
                  </span>
                  <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                    {tr(
                      'Tự động che địa chỉ IP, MAC, SSID, đường dẫn người dùng và gợi ý khóa trên toàn bộ giao diện & bản xuất.',
                      'Masks public/LAN IPs, MAC addresses, Wi-Fi SSIDs, OS user paths, and credential hints across UI views and exports.',
                    )}
                  </span>
                </div>

                <button
                  type="button"
                  role="switch"
                  data-testid="settings-privacy-mask-toggle"
                  aria-checked={privacyMask()}
                  aria-pressed={privacyMask()}
                  aria-labelledby="settings-privacy-label"
                  onClick={() => setPrivacyMask(!privacyMask())}
                  class="om-switch"
                >
                  <span class="om-switch-thumb" />
                </button>
              </div>

              {/* Local Data Summary & Actions */}
              <div class="pt-4 border-t border-[var(--line-1)] flex flex-col gap-3">
                <p class="text-[var(--fs-sm)] text-[var(--text-2)]">
                  {tr(
                    'Tin nhắn hội thoại và bản nháp được lưu cục bộ theo từng phiên và đồng bộ với SQLite của server. Không có dữ liệu nào bị gửi ngầm lên provider.',
                    'Chat messages and drafts are stored locally per session and synced with server SQLite. Nothing is sent to a provider without your prompt.',
                  )}
                </p>

                <div class="flex flex-wrap items-center gap-2">
                  <span class="chip tabular-nums" role="status">
                    {tr(
                      `${fmtNumber(sessions.length)} phiên · ${fmtNumber(messages.length)} tin nhắn`,
                      `${fmtNumber(sessions.length)} sessions · ${fmtNumber(messages.length)} messages`,
                    )}
                  </span>

                  <Show when={privacyMask()}>
                    <span class="status status--accent">
                      <AlertTriangle class="w-3 h-3" />
                      <span>{tr('Đang bật mặt nạ riêng tư', 'Privacy mask active')}</span>
                    </span>
                  </Show>

                  <span class="flex-1" />

                  <button type="button" class="btn btn--sm" onClick={handleExportLocalData}>
                    <Download class="w-3.5 h-3.5" />
                    <span>{tr('Xuất JSON', 'Export JSON')}</span>
                  </button>

                  <button type="button" class="btn btn--danger btn--sm" onClick={handleClearLocalData}>
                    <Trash2 class="w-3.5 h-3.5" />
                    <span>{tr('Xoá dữ liệu cục bộ', 'Clear local data')}</span>
                  </button>
                </div>
              </div>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
