import { Show, onCleanup, onMount } from 'solid-js';
import { BrowserWorkbench } from '@/components/browser/BrowserWorkbench';
import { Composer } from '@/components/chat/Composer';
import { Transcript } from '@/components/chat/Transcript';
import { SourcePreviewModal } from '@/components/common/SourcePreviewModal';
import { IdeWorkbench } from '@/components/ide/IdeWorkbench';
import { AuxPaneHost } from '@/components/shell/AuxPaneHost';
import { CanvasHeader } from '@/components/shell/CanvasHeader';
import { CommandPalette } from '@/components/shell/CommandPalette';
import { RewindPreviewModal } from '@/components/shell/RewindPreviewModal';
import { SessionSidebar } from '@/components/shell/SessionSidebar';
import { AIStudioArenaView } from '@/components/workbenches/AIStudioArenaView';
import { AtelierView } from '@/components/workbenches/AtelierView';
import { KnowledgeExtensionsView } from '@/components/workbenches/KnowledgeExtensionsView';
import { MissionLifecycleView } from '@/components/workbenches/MissionLifecycleView';
import { ObservatoryView } from '@/components/workbenches/ObservatoryView';
import { OmniDriveView } from '@/components/workbenches/OmniDriveView';
import { SettingsView } from '@/components/workbenches/SettingsView';
import { SwarmView } from '@/components/workbenches/SwarmView';
import {
  activePreviewDoc,
  applyContrastMode,
  applyDensityMode,
  applyMotionMode,
  applyTheme,
  auxPaneOpen,
  auxPaneTab,
  closeAuxPane,
  commandPaletteOpen,
  contrastPref,
  densityPref,
  globalNotice,
  hydrateStudioStartup,
  motionPref,
  openAuxPane,
  openObservabilityTab,
  openWorkbench,
  privacyMask,
  rewindPreview,
  setActivePreviewDoc,
  setCommandPaletteOpen,
  setRewindPreview,
  setSidebarOpen,
  setSidebarRail,
  sidebarOpen,
  sidebarRail,
  themePref,
  toggleContrastMode,
  togglePrivacyMask,
  toggleReducedMotion,
  topMode,
  workbenchTab,
} from '@/state/studio';
import type { ThemeId } from '@/types';

const THEME_CYCLE: ThemeId[] = ['obsidian', 'alabaster', 'titanium', 'blueprint', 'system'];
const WIDE_BREAKPOINT_PX = 1100;

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName.toLowerCase();
  if (tag === 'input' || tag === 'textarea' || tag === 'select') return true;
  if (target.isContentEditable) return true;
  if (target.closest('.cm-editor') || target.closest('.xterm')) return true;
  return false;
}

/**
 * Vietnamese IME (VNI / Telex / Windows MSCTFIME) guard:
 * never intercept global shortcuts while an IME composition session is active.
 */
function isImeComposing(e: KeyboardEvent): boolean {
  return e.isComposing || e.keyCode === 229 || e.key === 'Process';
}

export function App() {
  onMount(() => {
    applyTheme(themePref());
    applyDensityMode(densityPref());
    applyContrastMode(contrastPref());
    applyMotionMode(motionPref());
    void hydrateStudioStartup();

    const onKey = (e: KeyboardEvent) => {
      if (isImeComposing(e)) return;

      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCommandPaletteOpen(!commandPaletteOpen());
        return;
      }

      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'b' && !isEditableElement(e.target)) {
        e.preventDefault();
        if (typeof window !== 'undefined' && window.innerWidth >= WIDE_BREAKPOINT_PX) {
          setSidebarOpen(true);
          setSidebarRail(!sidebarRail());
        } else {
          setSidebarOpen(!sidebarOpen());
        }
        return;
      }

      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key === '.') {
        e.preventDefault();
        if (auxPaneOpen()) {
          closeAuxPane();
        } else {
          openAuxPane(auxPaneTab());
        }
        return;
      }

      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key === ',') {
        e.preventDefault();
        setCommandPaletteOpen(false);
        openWorkbench(workbenchTab() === 'settings' ? 'chat' : 'settings');
        return;
      }

      if (!e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && e.key === 'Escape') {
        if (commandPaletteOpen()) {
          e.preventDefault();
          setCommandPaletteOpen(false);
          return;
        }
        if (activePreviewDoc()) {
          e.preventDefault();
          setActivePreviewDoc(null);
          return;
        }
        if (rewindPreview()) {
          e.preventDefault();
          setRewindPreview(null);
          return;
        }
        if (typeof window !== 'undefined' && window.innerWidth < WIDE_BREAKPOINT_PX && sidebarOpen()) {
          e.preventDefault();
          setSidebarOpen(false);
          return;
        }
        if (workbenchTab() === 'settings' && !isEditableElement(e.target)) {
          e.preventDefault();
          openWorkbench('chat');
          return;
        }
      }

      if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && e.key.toLowerCase() === 't' && !commandPaletteOpen()) {
        e.preventDefault();
        const idx = THEME_CYCLE.indexOf(themePref());
        applyTheme(THEME_CYCLE[(idx + 1) % THEME_CYCLE.length]);
        return;
      }

      if (e.altKey && e.shiftKey && !e.ctrlKey && !e.metaKey) {
        const lower = e.key.toLowerCase();
        if (lower === 'c') {
          e.preventDefault();
          toggleContrastMode();
          return;
        }
        if (lower === 'm') {
          e.preventDefault();
          toggleReducedMotion();
          return;
        }
      }

      if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && !commandPaletteOpen()) {
        const digit = e.key;
        if (digit === '1') {
          e.preventDefault();
          openWorkbench('chat');
          return;
        }
        if (digit === '2') {
          e.preventDefault();
          openWorkbench('swarm');
          return;
        }
        if (digit === '3') {
          e.preventDefault();
          openObservabilityTab('router');
          return;
        }
        if (digit === '4') {
          e.preventDefault();
          openWorkbench('knowledge');
          return;
        }
        if (digit === '5') {
          e.preventDefault();
          openWorkbench('atelier');
          return;
        }
        if (digit === '6') {
          e.preventDefault();
          openWorkbench('arena');
          return;
        }
        if (digit === '7') {
          e.preventDefault();
          openWorkbench('omnidrive');
          return;
        }
        if (digit === '8') {
          e.preventDefault();
          openWorkbench('lifecycle');
          return;
        }
      }

      if (
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        e.key.toLowerCase() === 'p' &&
        !commandPaletteOpen() &&
        !isEditableElement(e.target)
      ) {
        e.preventDefault();
        togglePrivacyMask();
      }
    };

    window.addEventListener('keydown', onKey);
    const mq =
      typeof window !== 'undefined' && typeof window.matchMedia === 'function'
        ? window.matchMedia(`(max-width: ${WIDE_BREAKPOINT_PX - 1}px)`)
        : null;
    if (mq?.matches) {
      setSidebarOpen(false);
    }
    const onMqChange = (ev: MediaQueryListEvent) => {
      setSidebarOpen(!ev.matches);
    };
    mq?.addEventListener('change', onMqChange);
    onCleanup(() => {
      window.removeEventListener('keydown', onKey);
      mq?.removeEventListener('change', onMqChange);
    });
  });

  const showCanvasHeader = () => topMode() !== 'chat' || workbenchTab() === 'chat';

  return (
    <div
      class="shell relative"
      data-privacy-masked={privacyMask() ? 'true' : 'false'}
      data-contrast={contrastPref()}
      data-motion={motionPref()}
      data-density={densityPref()}
      data-sidebar={sidebarRail() ? 'rail' : 'expanded'}
    >
      {/* Unified PR#1 Desktop/Tablet Sidebar (>= 768px: expanded 256px on >=1100px, rail 60px on 768..1099px or when collapsed) */}
      <div class="hidden md:flex h-full shrink-0">
        <SessionSidebar />
      </div>

      {/* Slide-Over Sidebar Drawer (< 1100px when toggled open via mobile button, rail expand, or Ctrl+B) */}
      <Show when={sidebarOpen()}>
        <div class="min-[1100px]:hidden fixed inset-0 z-40 flex">
          <div
            class="fixed inset-0 bg-[var(--overlay)]"
            aria-hidden="true"
            onClick={() => setSidebarOpen(false)}
          />
          <div class="relative z-10 flex h-full shadow-[var(--shadow-dialog)]">
            <SessionSidebar forceExpanded={true} />
          </div>
        </div>
      </Show>

      {/* Main Column */}
      <main class="flex-1 min-w-0 h-full flex flex-col overflow-hidden relative bg-[var(--bg)]">
        <Show when={showCanvasHeader()}>
          <CanvasHeader />
        </Show>

        <Show when={topMode() === 'ide'}>
          <IdeWorkbench />
        </Show>

        <Show when={topMode() === 'browser'}>
          <BrowserWorkbench />
        </Show>

        <Show when={topMode() === 'chat'}>
          <Show when={workbenchTab() === 'chat'}>
            <div class="flex-1 min-h-0 flex overflow-hidden">
              <div class="flex-1 min-w-0 flex flex-col overflow-hidden">
                <Transcript />
                <Composer />
              </div>
              <AuxPaneHost />
            </div>
          </Show>
          <Show when={workbenchTab() === 'arena'}>
            <AIStudioArenaView />
          </Show>
          <Show when={workbenchTab() === 'atelier'}>
            <AtelierView />
          </Show>
          <Show when={workbenchTab() === 'swarm'}>
            <SwarmView />
          </Show>
          <Show when={workbenchTab() === 'observability' || workbenchTab() === 'benchmarks'}>
            <ObservatoryView />
          </Show>
          <Show when={workbenchTab() === 'knowledge'}>
            <KnowledgeExtensionsView />
          </Show>
          <Show when={workbenchTab() === 'omnidrive'}>
            <OmniDriveView />
          </Show>
          <Show when={workbenchTab() === 'lifecycle'}>
            <MissionLifecycleView />
          </Show>
          <Show when={workbenchTab() === 'settings'}>
            <SettingsView />
          </Show>
        </Show>

        {/* PR#1 Toast Notice */}
        <Show when={globalNotice()}>
          {(msg) => (
            <div
              role="status"
              aria-live="polite"
              data-testid="global-toast"
              class="fixed right-4 bottom-4 z-[60] flex items-center gap-2.5 max-w-[min(420px,calc(100vw-32px))] px-4 py-3 rounded-[var(--r-3)] bg-[var(--surface-pop)] text-[var(--text-1)] text-[13px] border border-[var(--line-2)] shadow-[var(--shadow-pop)] pointer-events-none"
              style={{ animation: 'omnia-toast-in var(--dur-3) var(--ease-out) both' }}
            >
              <span class="dot dot--ok" aria-hidden="true" />
              <span class="min-w-0 break-words">{msg()}</span>
            </div>
          )}
        </Show>
      </main>

      <CommandPalette />
      <RewindPreviewModal />
      <SourcePreviewModal doc={activePreviewDoc()} onClose={() => setActivePreviewDoc(null)} />
    </div>
  );
}
