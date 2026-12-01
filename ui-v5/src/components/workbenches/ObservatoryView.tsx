import { For, Show, createEffect, createMemo, createSignal } from 'solid-js';
import { PanelLeft, RefreshCw, Shield } from 'lucide-solid';
import { BenchmarksTab } from '@/components/workbenches/obs/BenchmarksTab';
import { HardwareToolsTab } from '@/components/workbenches/obs/HardwareToolsTab';
import { NetworkLabTab } from '@/components/workbenches/obs/NetworkLabTab';
import { RouterLabTab } from '@/components/workbenches/obs/RouterLabTab';
import { TelemetryTab } from '@/components/workbenches/obs/TelemetryTab';
import { VaultExportsTab } from '@/components/workbenches/obs/VaultExportsTab';
import {
  langPref,
  obsSubTab,
  privacyMask,
  setCommandPaletteOpen,
  setObsSubTab,
  setSidebarOpen,
  setWorkbenchTab,
  workbenchTab,
} from '@/state/studio';
import type { ObservabilitySubTab } from '@/types';

const OBS_TABS: Array<{ id: ObservabilitySubTab; labelEn: string; labelVi: string }> = [
  { id: 'router', labelEn: 'Routing', labelVi: 'Định tuyến' },
  { id: 'telemetry', labelEn: 'Telemetry', labelVi: 'Đo kiểm' },
  { id: 'network', labelEn: 'Network', labelVi: 'Mạng' },
  { id: 'system', labelEn: 'Tools', labelVi: 'Công cụ' },
  { id: 'benchmarks', labelEn: 'Benchmarks', labelVi: 'Điểm chuẩn' },
  { id: 'vault', labelEn: 'Vault', labelVi: 'Kho' },
];

export function ObservatoryView() {
  const [refreshSeq, setRefreshSeq] = createSignal(0);
  const [updatedAt, setUpdatedAt] = createSignal<string>(
    new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false }),
  );

  const isVi = () => langPref() === 'vi';

  const activeTab = createMemo<ObservabilitySubTab>(() =>
    workbenchTab() === 'benchmarks' ? 'benchmarks' : obsSubTab(),
  );

  createEffect(() => {
    if (workbenchTab() === 'benchmarks' && obsSubTab() !== 'benchmarks') {
      setObsSubTab('benchmarks');
    }
  });

  const selectTab = (id: ObservabilitySubTab) => {
    if (workbenchTab() === 'benchmarks' && id !== 'benchmarks') {
      setWorkbenchTab('observability');
    }
    setObsSubTab(id);
  };

  const triggerRefresh = () => {
    setRefreshSeq((n) => n + 1);
    setUpdatedAt(
      new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false }),
    );
  };

  return (
    <div
      data-testid="observatory-view"
      class="h-full w-full flex flex-col min-w-0 min-h-0 overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
    >
      {/* PR#1 Canonical 52px Topbar */}
      <header class="topbar">
        <div class="flex items-center gap-3 min-w-0 flex-1">
          <button
            type="button"
            class="om-icon-btn md:hidden shrink-0"
            aria-label={isVi() ? 'Mở thanh bên' : 'Open sidebar'}
            title={isVi() ? 'Mở thanh bên' : 'Open sidebar'}
            onClick={() => setSidebarOpen(true)}
          >
            <PanelLeft class="w-4 h-4" />
          </button>

          <h1 class="topbar__title shrink-0">{isVi() ? 'Định tuyến' : 'Routing'}</h1>

          <span class="hidden 2xl:inline text-[12px] text-[var(--text-3)] truncate">
            {isVi()
              ? 'Bộ định tuyến provider tất định · receipt đã ẩn bí mật'
              : 'Deterministic provider router · secret-free receipts'}
          </span>

          <nav
            class="tabs border-b-0 self-stretch items-stretch ml-1"
            role="tablist"
            aria-label={isVi() ? 'Các mục Định tuyến & Đài quan sát' : 'Routing & Observatory sections'}
          >
            <For each={OBS_TABS}>
              {(tab) => (
                <button
                  type="button"
                  role="tab"
                  data-testid={`obs-tab-${tab.id}`}
                  aria-selected={activeTab() === tab.id}
                  class="tab h-auto !px-2.5"
                  onClick={() => selectTab(tab.id)}
                >
                  {isVi() ? tab.labelVi : tab.labelEn}
                </button>
              )}
            </For>
          </nav>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <Show when={privacyMask()}>
            <span class="status status--accent">
              <Shield class="w-3 h-3" />
              <span>{isVi() ? 'Ẩn riêng tư BẬT' : 'Privacy Mask ON'}</span>
            </span>
          </Show>

          <span class="hidden 2xl:inline text-[12px] text-[var(--text-3)] whitespace-nowrap tabular-nums">
            {isVi()
              ? `Tự cập nhật mỗi 15 giây · Cập nhật lúc ${updatedAt()}`
              : `Auto-refresh every 15 seconds · Updated at ${updatedAt()}`}
          </span>

          <button
            type="button"
            data-testid="obs-refresh-btn"
            class="btn btn--ghost btn--icon"
            aria-label={isVi() ? 'Làm mới trạng thái router' : 'Refresh router state'}
            title={isVi() ? 'Làm mới trạng thái router' : 'Refresh router state'}
            onClick={triggerRefresh}
          >
            <RefreshCw class="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            class="btn btn--ghost btn--sm hidden md:inline-flex"
            onClick={() => setCommandPaletteOpen(true)}
            title={isVi() ? 'Bảng lệnh (Ctrl+K)' : 'Command palette (Ctrl+K)'}
          >
            <span>{isVi() ? 'Lệnh' : 'Commands'}</span>
            <span class="kbd">Ctrl K</span>
          </button>
        </div>
      </header>

      {/* Body: 2-column split on Router tab; scrollable page container on other tabs */}
      <Show
        when={activeTab() === 'router'}
        fallback={
          <main class="flex-1 min-h-0 overflow-y-auto px-6 py-5">
            <div class="max-w-[1240px] mx-auto pb-8">
              <Show when={activeTab() === 'telemetry'}>
                <TelemetryTab refreshSeq={refreshSeq()} />
              </Show>
              <Show when={activeTab() === 'network'}>
                <NetworkLabTab refreshSeq={refreshSeq()} />
              </Show>
              <Show when={activeTab() === 'system'}>
                <HardwareToolsTab refreshSeq={refreshSeq()} />
              </Show>
              <Show when={activeTab() === 'benchmarks'}>
                <BenchmarksTab refreshSeq={refreshSeq()} />
              </Show>
              <Show when={activeTab() === 'vault'}>
                <VaultExportsTab refreshSeq={refreshSeq()} />
              </Show>
            </div>
          </main>
        }
      >
        <div class="flex-1 min-h-0 min-w-0 flex overflow-hidden">
          <RouterLabTab refreshSeq={refreshSeq()} />
        </div>
      </Show>
    </div>
  );
}
