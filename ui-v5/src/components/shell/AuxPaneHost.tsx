import { For, Show, createMemo, createSignal, onCleanup } from 'solid-js';
import { X } from 'lucide-solid';
import { ArtifactCanvasDrawer } from '@/components/chat/ArtifactCanvasDrawer';
import { QuoteBtwDrawer } from '@/components/chat/QuoteBtwDrawer';
import { DetailsInspector } from '@/components/shell/DetailsInspector';
import { ResearchSourceDrawer } from '@/components/shell/ResearchSourceDrawer';
import { SteerQueueDrawer } from '@/components/shell/SteerQueueDrawer';
import { langPref, t } from '@/i18n';
import {
  activeCanvasArtifact,
  auxPaneOpen,
  auxPaneTab,
  auxPaneWidth,
  btwThreads,
  closeAuxPane,
  openAuxPane,
  refineCanvasArtifact,
  researchSources,
  setAuxPaneWidth,
  steerQueue,
  updateCanvasArtifactContent,
} from '@/state/studio';
import type { AuxPaneTab } from '@/types';

const AUX_MIN_WIDTH = 300;

function getMaxAuxWidth(): number {
  if (typeof window === 'undefined') return 960;
  return Math.max(AUX_MIN_WIDTH, Math.min(960, Math.floor(window.innerWidth * 0.6)));
}

export function AuxPaneHost() {
  const [dragging, setDragging] = createSignal(false);
  let activeCleanup: (() => void) | null = null;
  const isVi = () => langPref() === 'vi';

  onCleanup(() => {
    activeCleanup?.();
    activeCleanup = null;
  });

  const clampedWidth = createMemo(() => {
    const maxW = getMaxAuxWidth();
    return Math.max(AUX_MIN_WIDTH, Math.min(maxW, auxPaneWidth()));
  });

  const handlePointerDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const startX = e.clientX;
    const startWidth = clampedWidth();
    setDragging(true);

    const onMove = (ev: PointerEvent) => {
      const delta = startX - ev.clientX;
      const maxW = getMaxAuxWidth();
      setAuxPaneWidth(Math.max(AUX_MIN_WIDTH, Math.min(maxW, startWidth + delta)));
    };

    const cleanup = () => {
      setDragging(false);
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', cleanup);
      window.removeEventListener('pointercancel', cleanup);
      activeCleanup = null;
    };

    activeCleanup?.();
    activeCleanup = cleanup;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', cleanup);
    window.addEventListener('pointercancel', cleanup);
  };

  const handleSashKeyDown = (e: KeyboardEvent) => {
    const maxW = getMaxAuxWidth();
    const step = e.shiftKey ? 64 : 24;
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      setAuxPaneWidth(Math.min(maxW, clampedWidth() + step));
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      setAuxPaneWidth(Math.max(AUX_MIN_WIDTH, clampedWidth() - step));
    } else if (e.key === 'Home') {
      e.preventDefault();
      setAuxPaneWidth(AUX_MIN_WIDTH);
    } else if (e.key === 'End') {
      e.preventDefault();
      setAuxPaneWidth(maxW);
    }
  };

  const tabs = createMemo<Array<{ id: AuxPaneTab; label: string; count?: string | number }>>(() => {
    const art = activeCanvasArtifact();
    const artVersions = art?.versions?.length ?? 0;
    return [
      { id: 'details', label: t('aux.details') },
      {
        id: 'artifact',
        label: t('aux.artifact'),
        count: art ? (artVersions > 1 ? `v${artVersions}` : undefined) : undefined,
      },
      {
        id: 'research',
        label: t('aux.research'),
        count: researchSources.length > 0 ? researchSources.length : undefined,
      },
      {
        id: 'steer',
        label: t('aux.steer'),
        count: steerQueue.length > 0 ? steerQueue.length : undefined,
      },
      {
        id: 'btw',
        label: t('aux.btw'),
        count: btwThreads.length > 0 ? btwThreads.length : undefined,
      },
    ];
  });

  return (
    <Show when={auxPaneOpen()}>
      {/* Mobile / Narrow Scrim (< 1024px) */}
      <div
        class="hidden max-lg:block fixed inset-0 z-30 bg-[var(--overlay)]"
        aria-hidden="true"
        onClick={() => closeAuxPane()}
      />

      {/* Resizable Sash (.om-sash) */}
      <div
        role="separator"
        tabIndex={0}
        aria-orientation="vertical"
        aria-label={isVi() ? 'Thay đổi kích thước khung chi tiết' : 'Resize details pane'}
        aria-valuemin={AUX_MIN_WIDTH}
        aria-valuemax={getMaxAuxWidth()}
        aria-valuenow={clampedWidth()}
        data-dragging={dragging() ? 'true' : 'false'}
        onPointerDown={handlePointerDown}
        onKeyDown={handleSashKeyDown}
        class="om-sash max-lg:hidden"
        title={isVi() ? 'Kéo hoặc dùng phím ←/→ để đổi kích thước' : 'Drag or use Left/Right keys to resize'}
      />

      <aside
        data-testid="aux-pane-host"
        aria-label={isVi() ? 'Bảng chi tiết' : 'Details panel'}
        style={{ width: `${clampedWidth()}px`, 'max-width': '60vw' }}
        class="panel shrink-0 min-w-[300px] h-full overflow-hidden select-none max-lg:fixed max-lg:inset-y-0 max-lg:right-0 max-lg:z-40 max-lg:max-w-[92vw] max-lg:shadow-[var(--shadow-dialog)]"
      >
        {/* PR#1 52px .panel__header with .tabs amber underline + close button */}
        <div class="panel__header !px-2.5">
          <div
            role="tablist"
            aria-label={isVi() ? 'Thẻ chi tiết' : 'Details panel tabs'}
            data-testid="auxpane-tabs"
            class="tabs border-b-0 flex-1 min-w-0 !gap-1"
          >
            <For each={tabs()}>
              {(tab) => {
                const active = () => auxPaneTab() === tab.id;
                return (
                  <button
                    type="button"
                    role="tab"
                    aria-selected={active()}
                    data-aux-tab={tab.id}
                    onClick={() => openAuxPane(tab.id)}
                    class="tab !h-[52px] !px-2 text-[12.5px]"
                  >
                    <span>{tab.label}</span>
                    <Show when={tab.count !== undefined}>
                      <span class="text-[11px] tabular-nums text-[var(--text-3)]">{tab.count}</span>
                    </Show>
                  </button>
                );
              }}
            </For>
          </div>

          <button
            type="button"
            data-testid="auxpane-close-btn"
            class="btn btn--ghost btn--icon btn--sm shrink-0"
            aria-label={isVi() ? 'Đóng bảng chi tiết' : 'Close details panel'}
            title={isVi() ? 'Đóng bảng chi tiết (Ctrl+.)' : 'Close details panel (Ctrl+.)'}
            onClick={() => closeAuxPane()}
          >
            <X class="w-4 h-4" strokeWidth={1.75} />
          </button>
        </div>

        {/* Active Auxiliary Surface */}
        <div class="flex-1 min-h-0 flex flex-col overflow-hidden">
          <Show when={auxPaneTab() === 'details'}>
            <DetailsInspector embedded={true} />
          </Show>
          <Show when={auxPaneTab() === 'artifact'}>
            <ArtifactCanvasDrawer
              open={true}
              artifact={activeCanvasArtifact()}
              onClose={closeAuxPane}
              onUpdateContent={updateCanvasArtifactContent}
              onAskRefine={refineCanvasArtifact}
              embedded={true}
            />
          </Show>
          <Show when={auxPaneTab() === 'research'}>
            <ResearchSourceDrawer embedded={true} />
          </Show>
          <Show when={auxPaneTab() === 'steer'}>
            <SteerQueueDrawer embedded={true} />
          </Show>
          <Show when={auxPaneTab() === 'btw'}>
            <QuoteBtwDrawer embedded={true} />
          </Show>
        </div>
      </aside>
    </Show>
  );
}
