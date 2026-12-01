import { Show, createEffect, createSignal, onCleanup } from 'solid-js';
import {
  BookOpen,
  Code2,
  Download,
  Eye,
  Globe,
  LayoutPanelLeft,
  ListOrdered,
  MessageSquare,
  MoreHorizontal,
  PanelLeft,
  PanelRight,
  Search,
  Settings,
} from 'lucide-solid';
import { langPref, t } from '@/i18n';
import {
  activeSessionId,
  auxPaneOpen,
  auxPaneTab,
  closeAuxPane,
  exportActiveSession,
  modelConfig,
  openAuxPane,
  openWorkbench,
  privacyMask,
  refreshResearchSources,
  refreshSteerQueue,
  sessions,
  setCommandPaletteOpen,
  setSidebarOpen,
  setTopMode,
  sidebarOpen,
  toggleCanvasDrawer,
  togglePrivacyMask,
  topMode,
  workbenchTab,
} from '@/state/studio';
import { maskText } from '@/utils/privacy';

export function CanvasHeader() {
  const [menuOpen, setMenuOpen] = createSignal(false);
  let menuRef: HTMLDivElement | undefined;
  const isVi = () => langPref() === 'vi';

  createEffect(() => {
    if (!menuOpen()) return;
    const onPointerDown = (e: PointerEvent) => {
      if (menuRef && !menuRef.contains(e.target as Node)) {
        setMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setMenuOpen(false);
      }
    };
    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    onCleanup(() => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    });
  });

  const activeThreadTitle = () => {
    const found = sessions.find((s) => s.id === activeSessionId());
    if (found?.title) return maskText(found.title, privacyMask());
    if (topMode() === 'ide') return 'IDE';
    if (topMode() === 'browser') return isVi() ? 'Trình duyệt' : 'Browser';
    return t('nav.chat');
  };

  const shortModel = () => modelConfig.mainModel.split('/').pop() || modelConfig.mainModel;

  return (
    <header data-testid="canvas-header" class="topbar select-none">
      {/* Left: Mobile Drawer Button + Active Session Title + Segmented Mode Switcher */}
      <div class="flex items-center gap-2.5 min-w-0">
        <button
          type="button"
          data-testid="mobile-sidebar-toggle"
          class="btn btn--ghost btn--icon btn--sm md:hidden shrink-0"
          aria-label={isVi() ? 'Mở thanh điều hướng' : 'Open navigation'}
          onClick={() => setSidebarOpen(!sidebarOpen())}
        >
          <PanelLeft class="w-4 h-4" strokeWidth={1.75} />
        </button>

        <h1 class="topbar__title m-0 hidden sm:block max-w-[240px]">
          {activeThreadTitle()}
        </h1>

        <div
          class="seg shrink-0"
          role="group"
          aria-label={isVi() ? 'Chế độ không gian làm việc' : 'Workspace mode'}
        >
          <button
            type="button"
            data-testid="mode-switch-chat"
            aria-label={t('mode.chat')}
            aria-pressed={topMode() === 'chat' && workbenchTab() === 'chat'}
            onClick={() => openWorkbench('chat')}
            class="seg__item"
          >
            <MessageSquare class="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
            <span class="hidden sm:inline">{t('mode.chat')}</span>
          </button>
          <button
            type="button"
            data-testid="mode-switch-ide"
            aria-label="IDE Code"
            aria-pressed={topMode() === 'ide'}
            onClick={() => setTopMode('ide')}
            class="seg__item"
          >
            <Code2 class="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
            <span class="hidden sm:inline">&lt;/&gt; Code</span>
          </button>
          <button
            type="button"
            data-testid="mode-switch-browser"
            aria-label={t('mode.browser')}
            aria-pressed={topMode() === 'browser'}
            onClick={() => setTopMode('browser')}
            class="seg__item"
          >
            <Globe class="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
            <span class="hidden sm:inline">{t('mode.browser')}</span>
          </button>
        </div>
      </div>

      {/* Right: Quiet Mono Chips + Commands [Ctrl K] + Inspector Toggle + More */}
      <div class="flex items-center gap-2 shrink-0 relative" ref={menuRef}>
        <span
          class="chip chip--mono hidden lg:inline-flex"
          title={modelConfig.mainModel}
        >
          {shortModel()}
        </span>
        <span class="chip chip--mono hidden lg:inline-flex">{modelConfig.mainEffort}</span>

        <span class="vr hidden md:block" aria-hidden="true" />

        <button
          type="button"
          data-testid="header-commands-btn"
          class="btn btn--ghost btn--sm hidden md:inline-flex"
          onClick={() => setCommandPaletteOpen(true)}
        >
          <Search class="w-3.5 h-3.5" strokeWidth={1.75} />
          <span>{isVi() ? 'Lệnh' : 'Commands'}</span>
          <span class="kbd">Ctrl K</span>
        </button>

        <button
          type="button"
          data-testid="header-auxpane-toggle"
          class="btn btn--ghost btn--icon btn--sm"
          aria-pressed={auxPaneOpen()}
          aria-label={t('aux.toggle')}
          title={t('aux.toggle')}
          onClick={() => {
            if (auxPaneOpen()) closeAuxPane();
            else openAuxPane(auxPaneTab() || 'details');
          }}
        >
          <PanelRight class="w-4 h-4" strokeWidth={1.75} />
        </button>

        <button
          type="button"
          data-testid="header-more-btn"
          class="btn btn--ghost btn--icon btn--sm"
          aria-haspopup="menu"
          aria-expanded={menuOpen()}
          aria-label={isVi() ? 'Thêm tác vụ' : 'More actions'}
          title={isVi() ? 'Thêm tác vụ' : 'More actions'}
          onClick={() => setMenuOpen(!menuOpen())}
        >
          <MoreHorizontal class="w-4 h-4" strokeWidth={1.75} />
        </button>

        <Show when={menuOpen()}>
          <div
            role="menu"
            data-testid="header-more-menu"
            class="popover absolute right-0 top-10 w-56 p-1.5 z-50 flex flex-col gap-0.5"
          >
            <button
              type="button"
              role="menuitem"
              data-testid="header-canvas-toggle"
              class="nav-item !h-8"
              onClick={() => {
                setMenuOpen(false);
                openWorkbench('chat');
                toggleCanvasDrawer();
              }}
            >
              <LayoutPanelLeft class="w-3.5 h-3.5 shrink-0" />
              <span>{isVi() ? 'Khung Tạo phẩm (Canvas)' : 'Artifact Canvas'}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              class="nav-item !h-8"
              onClick={() => {
                setMenuOpen(false);
                openWorkbench('chat');
                openAuxPane('research');
                void refreshResearchSources();
              }}
            >
              <BookOpen class="w-3.5 h-3.5 shrink-0" />
              <span>{isVi() ? 'Nguồn nghiên cứu' : 'Research Sources'}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              class="nav-item !h-8"
              onClick={() => {
                setMenuOpen(false);
                openWorkbench('chat');
                openAuxPane('steer');
                void refreshSteerQueue();
              }}
            >
              <ListOrdered class="w-3.5 h-3.5 shrink-0" />
              <span>{isVi() ? 'Hàng đợi điều hướng' : 'Steer Queue'}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              class="nav-item !h-8 justify-between"
              onClick={() => {
                setMenuOpen(false);
                togglePrivacyMask();
              }}
            >
              <span class="flex items-center gap-2.5">
                <Eye class="w-3.5 h-3.5 shrink-0" />
                <span>{isVi() ? 'Ẩn dữ liệu nhạy cảm' : 'Privacy Mask'}</span>
              </span>
              <span class="chip chip--mono !h-[18px] !px-1.5 text-[10.5px]">
                {privacyMask() ? 'ON' : 'OFF'}
              </span>
            </button>
            <div class="my-1 border-t border-[var(--line-1)]" />
            <button
              type="button"
              role="menuitem"
              class="nav-item !h-8"
              onClick={() => {
                setMenuOpen(false);
                exportActiveSession('markdown');
              }}
            >
              <Download class="w-3.5 h-3.5 shrink-0" />
              <span>{isVi() ? 'Xuất Markdown' : 'Export Markdown'}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              class="nav-item !h-8"
              onClick={() => {
                setMenuOpen(false);
                exportActiveSession('json');
              }}
            >
              <Download class="w-3.5 h-3.5 shrink-0" />
              <span>{isVi() ? 'Xuất JSON' : 'Export JSON'}</span>
            </button>
            <div class="my-1 border-t border-[var(--line-1)]" />
            <button
              type="button"
              role="menuitem"
              class="nav-item !h-8"
              onClick={() => {
                setMenuOpen(false);
                openWorkbench('settings');
              }}
            >
              <Settings class="w-3.5 h-3.5 shrink-0" />
              <span>{t('nav.settings')}</span>
            </button>
          </div>
        </Show>
      </div>
    </header>
  );
}
