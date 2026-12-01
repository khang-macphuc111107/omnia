import { For, Show, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import {
  BookOpen,
  Download,
  Edit3,
  GitFork,
  MessageSquare,
  Monitor,
  Moon,
  Network,
  PanelLeft,
  Plus,
  Scale,
  Search,
  Settings,
  Sparkles,
  Sun,
  Trash2,
} from 'lucide-solid';
import { api } from '@/api/client';
import { BrandMark } from '@/components/common/BrandMark';
import { fmtRelative, langPref, setLangPref, t } from '@/i18n';
import {
  activeSessionId,
  applyTheme,
  flashNotice,
  health,
  modelConfig,
  openObservabilityTab,
  openWorkbench,
  privacyMask,
  selectAndLoadSession,
  sessions,
  setSessions,
  setSidebarOpen,
  setSidebarRail,
  sidebarRail,
  themePref,
  topMode,
  workbenchTab,
  workspaceRoot,
  wsConnected,
} from '@/state/studio';
import type { SessionRecord, ThemeId } from '@/types';
import { maskText } from '@/utils/privacy';

const WIDE_BREAKPOINT_PX = 1100;
const THEME_CYCLE: ThemeId[] = ['obsidian', 'alabaster', 'titanium', 'blueprint', 'system'];

function foldSearch(text: string): string {
  return text
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .toLowerCase();
}

export function SessionSidebar(props: { forceExpanded?: boolean } = {}) {
  const [renamingId, setRenamingId] = createSignal<string | null>(null);
  const [renameText, setRenameText] = createSignal('');
  const [sessionFilter, setSessionFilter] = createSignal('');
  const [isBelowWide, setIsBelowWide] = createSignal(
    typeof window !== 'undefined' ? window.innerWidth < WIDE_BREAKPOINT_PX : false,
  );
  const isVi = () => langPref() === 'vi';

  onMount(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    const mq = window.matchMedia(`(max-width: ${WIDE_BREAKPOINT_PX - 1}px)`);
    setIsBelowWide(mq.matches);
    const onChange = (ev: MediaQueryListEvent) => setIsBelowWide(ev.matches);
    mq.addEventListener('change', onChange);
    onCleanup(() => mq.removeEventListener('change', onChange));
  });

  const isRail = () => !props.forceExpanded && (sidebarRail() || isBelowWide());

  const closeIfMobileOrDrawer = () => {
    if (typeof window !== 'undefined' && window.innerWidth < WIDE_BREAKPOINT_PX) {
      setSidebarOpen(false);
    }
  };

  const handleCollapseOrClose = () => {
    if (props.forceExpanded || isBelowWide()) {
      setSidebarOpen(false);
    } else {
      setSidebarRail(true);
    }
  };

  const handleExpand = () => {
    if (isBelowWide()) {
      setSidebarOpen(true);
    } else {
      setSidebarRail(false);
    }
  };

  const cycleTheme = () => {
    const idx = THEME_CYCLE.indexOf(themePref());
    const next = THEME_CYCLE[(idx + 1) % THEME_CYCLE.length];
    applyTheme(next);
  };

  const sessionList = createMemo<SessionRecord[]>(() => {
    const ws = workspaceRoot() || undefined;
    if (sessions.length > 0) return sessions;
    return [
      {
        id: activeSessionId(),
        title: isVi() ? 'Phiên làm việc hiện tại' : 'Current workspace session',
        kind: ws ? 'project' : 'standalone',
        workspace: ws,
        model: modelConfig.mainModel,
      },
    ];
  });

  const filteredSessions = createMemo(() => {
    const needle = foldSearch(sessionFilter().trim());
    if (!needle) return sessionList();
    return sessionList().filter((s) =>
      foldSearch(`${s.title || ''} ${s.model || ''} ${s.id} ${s.project_name || ''}`).includes(needle),
    );
  });

  const handleCreate = async () => {
    const title = `${isVi() ? 'Phiên' : 'Session'} ${new Date().toLocaleTimeString('en-US', { hour12: false, hour: '2-digit', minute: '2-digit' })}`;
    const ws = workspaceRoot() || undefined;
    const res = await api.createSession(title, ws);
    if (res.ok && res.data.session) {
      setSessions([res.data.session, ...sessions]);
      await selectAndLoadSession(res.data.session.id);
      openWorkbench('chat');
      flashNotice(isVi() ? `Đã tạo phiên "${title}"` : `Created session "${title}"`);
    } else {
      const local: SessionRecord = {
        id: `session-${Date.now()}`,
        title,
        workspace: ws,
        kind: ws ? 'project' : 'standalone',
        model: modelConfig.mainModel,
        created_at: Date.now(),
      };
      setSessions([local, ...sessions]);
      await selectAndLoadSession(local.id);
      openWorkbench('chat');
      if (!res.ok) {
        flashNotice(isVi() ? `Phiên cục bộ (${res.error.code})` : `Local session fallback (${res.error.code})`);
      }
    }
    closeIfMobileOrDrawer();
  };

  const commitRename = async (id: string) => {
    const next = renameText().trim();
    setRenamingId(null);
    if (!next) return;
    setSessions((s) => s.id === id, 'title', next);
    const res = await api.renameSession(id, next);
    if (!res.ok) flashNotice(`Rename error (${res.error.code}): ${res.error.message}`);
  };

  const handleFork = async (s: SessionRecord) => {
    const res = await api.forkSession(s.id);
    if (res.ok && res.data.session) {
      setSessions([res.data.session, ...sessions]);
      await selectAndLoadSession(res.data.session.id);
      openWorkbench('chat');
      flashNotice(isVi() ? `Đã phân nhánh "${s.title}"` : `Forked "${s.title}"`);
    } else if (!res.ok) {
      flashNotice(`Fork failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleDelete = async (id: string) => {
    setSessions(sessions.filter((s) => s.id !== id));
    const res = await api.deleteSession(id);
    if (!res.ok) flashNotice(`Delete error (${res.error.code}): ${res.error.message}`);
  };

  const hostLabel = () => {
    if (typeof window !== 'undefined' && window.location.host) {
      return maskText(window.location.host, privacyMask());
    }
    return '127.0.0.1';
  };

  const connState = () => {
    if (health.studioOnline && (health.runtimeReachable || wsConnected())) return 'online';
    if (health.studioOnline) return 'online';
    return 'connecting';
  };

  const connText = () => {
    if (connState() === 'online') {
      return isVi() ? 'Đã kết nối' : 'Connected';
    }
    return isVi() ? 'Đang kết nối' : 'Connecting';
  };

  const coreNav = createMemo(() => [
    {
      id: 'chat',
      label: isVi() ? 'Trò chuyện' : 'Chat',
      shortcut: '1',
      icon: MessageSquare,
      active: () => topMode() === 'chat' && workbenchTab() === 'chat',
      onClick: () => {
        openWorkbench('chat');
        closeIfMobileOrDrawer();
      },
    },
    {
      id: 'agents',
      label: isVi() ? 'Tác tử' : 'Agents',
      shortcut: '2',
      icon: Network,
      active: () => topMode() === 'chat' && (workbenchTab() === 'swarm' || workbenchTab() === 'lifecycle'),
      onClick: () => {
        openWorkbench('swarm');
        closeIfMobileOrDrawer();
      },
    },
    {
      id: 'routing',
      label: isVi() ? 'Định tuyến' : 'Routing',
      shortcut: '3',
      icon: GitFork,
      active: () => topMode() === 'chat' && (workbenchTab() === 'observability' || workbenchTab() === 'benchmarks'),
      onClick: () => {
        openObservabilityTab('router');
        closeIfMobileOrDrawer();
      },
    },
    {
      id: 'knowledge',
      label: isVi() ? 'Tri thức' : 'Knowledge',
      shortcut: '4',
      icon: BookOpen,
      active: () => topMode() === 'chat' && workbenchTab() === 'knowledge',
      onClick: () => {
        openWorkbench('knowledge');
        closeIfMobileOrDrawer();
      },
    },
  ]);

  const studioNav = createMemo(() => [
    {
      id: 'atelier',
      label: 'Atelier',
      shortcut: '5',
      icon: Sparkles,
      active: () => topMode() === 'chat' && workbenchTab() === 'atelier',
      onClick: () => {
        openWorkbench('atelier');
        closeIfMobileOrDrawer();
      },
    },
    {
      id: 'arena',
      label: 'Arena',
      shortcut: '6',
      icon: Scale,
      active: () => topMode() === 'chat' && workbenchTab() === 'arena',
      onClick: () => {
        openWorkbench('arena');
        closeIfMobileOrDrawer();
      },
    },
    {
      id: 'omnidrive',
      label: 'OmniDrive',
      shortcut: '7',
      icon: Download,
      active: () => topMode() === 'chat' && workbenchTab() === 'omnidrive',
      onClick: () => {
        openWorkbench('omnidrive');
        closeIfMobileOrDrawer();
      },
    },
  ]);

  const themeIcon = () => {
    const tPref = themePref();
    if (tPref === 'alabaster') return <Sun class="w-3.5 h-3.5" strokeWidth={1.75} />;
    if (tPref === 'system') return <Monitor class="w-3.5 h-3.5" strokeWidth={1.75} />;
    return <Moon class="w-3.5 h-3.5" strokeWidth={1.75} />;
  };

  return (
    <aside
      data-testid="session-sidebar"
      aria-label={isVi() ? 'Thanh bên điều hướng và phiên' : 'Sessions and navigation'}
      class={isRail() ? 'sidebar sidebar--rail select-none' : 'sidebar select-none'}
    >
      {/* Header: BrandMark + Collapse / Rail Expand */}
      <Show
        when={!isRail()}
        fallback={
          <div class="flex flex-col items-center gap-2 shrink-0 w-full">
            <button
              type="button"
              data-testid="sidebar-expand-btn"
              class="btn btn--ghost btn--icon"
              aria-label={isVi() ? 'Mở rộng thanh bên' : 'Expand sidebar'}
              title={isVi() ? 'Mở rộng thanh bên (Ctrl+B)' : 'Expand sidebar (Ctrl+B)'}
              onClick={handleExpand}
            >
              <PanelLeft class="w-4 h-4" strokeWidth={1.75} />
            </button>
          </div>
        }
      >
        <div class="flex items-center justify-between gap-2 shrink-0">
          <button
            type="button"
            class="brand"
            aria-label="Omnia Studio"
            onClick={() => {
              openWorkbench('chat');
              closeIfMobileOrDrawer();
            }}
          >
            <BrandMark size={16} framed />
            <span>Omnia</span>
            <span class="brand__tag">Studio</span>
          </button>

          <button
            type="button"
            data-testid="sidebar-collapse-btn"
            class="btn btn--ghost btn--icon btn--sm shrink-0"
            title={isVi() ? 'Thu gọn thanh bên (Ctrl+B)' : 'Collapse sidebar (Ctrl+B)'}
            aria-label={isVi() ? 'Thu gọn thanh bên' : 'Collapse sidebar'}
            onClick={handleCollapseOrClose}
          >
            <PanelLeft class="w-4 h-4" strokeWidth={1.75} />
          </button>
        </div>
      </Show>

      {/* Primary Action: + New session */}
      <Show
        when={!isRail()}
        fallback={
          <button
            type="button"
            data-testid="sidebar-new-thread"
            class="btn btn--icon w-10 shrink-0"
            title={isVi() ? 'Phiên mới' : 'New session'}
            aria-label={isVi() ? 'Phiên mới' : 'New session'}
            onClick={() => void handleCreate()}
          >
            <Plus class="w-4 h-4" strokeWidth={1.8} />
          </button>
        }
      >
        <button
          type="button"
          data-testid="sidebar-new-thread"
          class="btn btn--block btn--start shrink-0"
          title={isVi() ? 'Phiên mới' : 'New session'}
          onClick={() => void handleCreate()}
        >
          <Plus class="w-4 h-4 shrink-0" strokeWidth={1.8} />
          <span>{isVi() ? 'Phiên mới' : 'New session'}</span>
        </button>
      </Show>

      {/* Primary Navigation */}
      <nav
        class="flex flex-col gap-0.5 shrink-0 w-full"
        classList={{ 'items-center': isRail() }}
        aria-label={isVi() ? 'Điều hướng chính' : 'Main navigation'}
      >
        <For each={coreNav()}>
          {(item) => {
            const Icon = item.icon;
            const active = () => item.active();
            return (
              <button
                type="button"
                data-testid={`sidebar-nav-${item.id}`}
                aria-current={active() ? 'page' : undefined}
                data-active={active() ? 'true' : 'false'}
                title={`${item.label} (Alt+${item.shortcut})`}
                class={isRail() ? 'nav-item justify-center !w-10 !px-0' : 'nav-item'}
                onClick={item.onClick}
              >
                <Icon class="w-4 h-4 shrink-0" strokeWidth={1.75} />
                <Show when={!isRail()}>
                  <span class="truncate">{item.label}</span>
                  <span class="kbd">Alt {item.shortcut}</span>
                </Show>
              </button>
            );
          }}
        </For>

        <div class="my-1 border-t border-[var(--line-1)] w-full" role="separator" />

        <For each={studioNav()}>
          {(item) => {
            const Icon = item.icon;
            const active = () => item.active();
            return (
              <button
                type="button"
                data-testid={`sidebar-nav-${item.id}`}
                aria-current={active() ? 'page' : undefined}
                data-active={active() ? 'true' : 'false'}
                title={`${item.label} (Alt+${item.shortcut})`}
                class={isRail() ? 'nav-item justify-center !w-10 !px-0' : 'nav-item'}
                onClick={item.onClick}
              >
                <Icon class="w-4 h-4 shrink-0" strokeWidth={1.75} />
                <Show when={!isRail()}>
                  <span class="truncate">{item.label}</span>
                  <span class="kbd">Alt {item.shortcut}</span>
                </Show>
              </button>
            );
          }}
        </For>
      </nav>

      {/* Recent Sessions Section */}
      <Show when={!isRail()}>
        <section class="flex-1 min-h-0 flex flex-col gap-2" aria-labelledby="omnia-recent">
          <div class="flex items-center justify-between px-2 shrink-0">
            <h2
              id="omnia-recent"
              class="text-[12px] font-semibold text-[var(--text-3)] tracking-[0.01em] m-0"
            >
              {isVi() ? 'Phiên gần đây' : 'Recent sessions'}
            </h2>
            <span class="text-[12px] text-[var(--text-3)] tabular-nums">{filteredSessions().length}</span>
          </div>

          <div class="relative flex items-center min-w-0 shrink-0">
            <Search
              class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-2.5 pointer-events-none"
              strokeWidth={1.75}
            />
            <input
              type="search"
              data-testid="sidebar-session-filter"
              value={sessionFilter()}
              onInput={(e) => setSessionFilter(e.currentTarget.value)}
              placeholder={isVi() ? 'Lọc phiên...' : 'Filter loaded sessions'}
              aria-label={isVi() ? 'Lọc phiên' : 'Filter loaded sessions'}
              class="input !pl-8 text-[12.5px]"
            />
          </div>

          <div class="flex-1 min-h-0 overflow-y-auto flex flex-col gap-0.5 pr-0.5">
            <Show
              when={filteredSessions().length > 0}
              fallback={
                <p class="text-[12px] text-[var(--text-3)] px-2 py-1 m-0">
                  {sessionFilter().trim()
                    ? isVi()
                      ? 'Không có phiên nào khớp.'
                      : 'No matching sessions.'
                    : isVi()
                      ? 'Chưa có phiên nào.'
                      : 'No sessions yet.'}
                </p>
              }
            >
              <For each={filteredSessions()}>
                {(s) => {
                  const isActive = () => activeSessionId() === s.id;
                  const shortModel = () => (s.model || modelConfig.mainModel).split('/').pop() || '—';
                  const relTime = () => {
                    const ts = s.updated_at ?? s.created_at;
                    return ts ? fmtRelative(ts) : '—';
                  };
                  return (
                    <div
                      data-session-id={s.id}
                      data-active={isActive() ? 'true' : 'false'}
                      aria-current={isActive() ? 'true' : undefined}
                      class="session-item group"
                      onClick={() => {
                        openWorkbench('chat');
                        void selectAndLoadSession(s.id);
                        closeIfMobileOrDrawer();
                      }}
                    >
                      <div class="flex items-center justify-between gap-1.5 w-full min-w-0">
                        <div class="min-w-0 flex-1">
                          <Show
                            when={renamingId() === s.id}
                            fallback={
                              <div class="text-[13px] font-medium truncate leading-snug text-[var(--text-1)]">
                                {maskText(s.title || s.id, privacyMask())}
                              </div>
                            }
                          >
                            <input
                              type="text"
                              value={renameText()}
                              onInput={(e) => setRenameText(e.currentTarget.value)}
                              onKeyDown={(e) => {
                                if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                                if (e.key === 'Enter') void commitRename(s.id);
                                if (e.key === 'Escape') setRenamingId(null);
                              }}
                              onBlur={() => void commitRename(s.id)}
                              onClick={(e) => e.stopPropagation()}
                              class="input !h-6 !px-1.5 text-[12.5px]"
                              autofocus
                            />
                          </Show>
                        </div>

                        <div
                          class="hidden group-hover:flex items-center gap-0.5 shrink-0"
                          onClick={(e) => e.stopPropagation()}
                        >
                          <button
                            type="button"
                            class="btn btn--ghost btn--icon !w-5 !h-5 text-[var(--text-3)] hover:text-[var(--text-1)]"
                            title={isVi() ? 'Đổi tên phiên' : 'Rename session'}
                            aria-label={isVi() ? 'Đổi tên phiên' : 'Rename session'}
                            onClick={() => {
                              setRenamingId(s.id);
                              setRenameText(s.title);
                            }}
                          >
                            <Edit3 class="w-3 h-3" />
                          </button>
                          <button
                            type="button"
                            class="btn btn--ghost btn--icon !w-5 !h-5 text-[var(--text-3)] hover:text-[var(--text-1)]"
                            title={isVi() ? 'Nhân bản nhánh phiên' : 'Fork session'}
                            aria-label={isVi() ? 'Nhân bản nhánh phiên' : 'Fork session'}
                            onClick={() => void handleFork(s)}
                          >
                            <GitFork class="w-3 h-3" />
                          </button>
                          <button
                            type="button"
                            class="btn btn--ghost btn--icon !w-5 !h-5 text-[var(--text-3)] hover:text-[var(--danger)]"
                            title={isVi() ? 'Xóa phiên' : 'Delete session'}
                            aria-label={isVi() ? 'Xóa phiên' : 'Delete session'}
                            onClick={() => void handleDelete(s.id)}
                          >
                            <Trash2 class="w-3 h-3" />
                          </button>
                        </div>
                      </div>

                      <div class="text-[12px] text-[var(--text-3)] truncate tabular-nums">
                        {shortModel()} · {relTime()}
                      </div>
                    </div>
                  );
                }}
              </For>
            </Show>
          </div>
        </section>
      </Show>

      {/* Footer: Settings + Connection + Theme + Lang */}
      <div class="sidebar__footer w-full" classList={{ 'items-center': isRail() }}>
        <button
          type="button"
          data-testid="sidebar-footer-settings"
          aria-current={topMode() === 'chat' && workbenchTab() === 'settings' ? 'page' : undefined}
          data-active={topMode() === 'chat' && workbenchTab() === 'settings' ? 'true' : 'false'}
          title={`${t('nav.settings')} (Ctrl+,)`}
          class={isRail() ? 'nav-item justify-center !w-10 !px-0' : 'nav-item'}
          onClick={() => {
            openWorkbench('settings');
            closeIfMobileOrDrawer();
          }}
        >
          <Settings class="w-4 h-4 shrink-0" strokeWidth={1.75} />
          <Show when={!isRail()}>
            <span class="truncate">{t('nav.settings')}</span>
            <span class="kbd">Ctrl ,</span>
          </Show>
        </button>

        <Show
          when={!isRail()}
          fallback={
            <div class="flex flex-col items-center gap-2 pt-1">
              <span
                class={connState() === 'online' ? 'conn' : 'conn conn--connecting'}
                role="status"
                title={`${connText()} · ${hostLabel()}`}
              >
                <span class="conn__dot" />
              </span>
              <button
                type="button"
                data-testid="sidebar-theme-toggle"
                class="btn btn--ghost btn--icon btn--sm"
                title={isVi() ? 'Đổi chủ đề (Alt+T)' : 'Cycle theme (Alt+T)'}
                aria-label={isVi() ? 'Đổi chủ đề' : 'Cycle theme'}
                onClick={cycleTheme}
              >
                {themeIcon()}
              </button>
            </div>
          }
        >
          <div class="flex items-center justify-between gap-1 px-1.5 pt-0.5">
            <span
              class={connState() === 'online' ? 'conn min-w-0' : 'conn conn--connecting min-w-0'}
              role="status"
              title={`${connText()} · ${hostLabel()}`}
            >
              <span class="conn__dot" />
              <span class="truncate">
                {connText()} · {hostLabel()}
              </span>
            </span>

            <div class="flex items-center gap-0.5 shrink-0">
              <button
                type="button"
                data-testid="sidebar-lang-toggle"
                class="btn btn--ghost btn--sm font-mono !px-1.5 text-[11px]"
                title={isVi() ? 'Switch to English' : 'Chuyển sang Tiếng Việt'}
                aria-label={isVi() ? 'Switch to English' : 'Chuyển sang Tiếng Việt'}
                onClick={() => setLangPref(isVi() ? 'en' : 'vi')}
              >
                {isVi() ? 'VI' : 'EN'}
              </button>
              <button
                type="button"
                data-testid="sidebar-theme-toggle"
                class="btn btn--ghost btn--icon btn--sm"
                title={isVi() ? 'Đổi chủ đề (Alt+T)' : 'Cycle theme (Alt+T)'}
                aria-label={isVi() ? 'Đổi chủ đề' : 'Cycle theme'}
                onClick={cycleTheme}
              >
                {themeIcon()}
              </button>
            </div>
          </div>
        </Show>
      </div>
    </aside>
  );
}
