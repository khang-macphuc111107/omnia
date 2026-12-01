import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import {
  Bug,
  Check,
  ChevronDown,
  ChevronRight,
  Columns,
  FileCode2,
  Folder,
  FolderOpen,
  GitBranch,
  GitCompare,
  GitGraph,
  ListTree,
  Maximize2,
  MessageSquare,
  Minimize2,
  PanelBottom,
  PanelLeft,
  PanelRight,
  Play,
  Plus,
  RefreshCw,
  Save,
  Search,
  Square,
  Terminal as TerminalIcon,
  X,
} from 'lucide-solid';
import { EditorState } from '@codemirror/state';
import { EditorView, highlightActiveLine, keymap, lineNumbers } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { defaultHighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { rust } from '@codemirror/lang-rust';
import { javascript } from '@codemirror/lang-javascript';
import { python } from '@codemirror/lang-python';
import { json as jsonLang } from '@codemirror/lang-json';
import { markdown } from '@codemirror/lang-markdown';
import { html as htmlLang } from '@codemirror/lang-html';
import { css as cssLang } from '@codemirror/lang-css';
import { oneDark } from '@codemirror/theme-one-dark';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { WebglAddon } from '@xterm/addon-webgl';
import { api } from '@/api/client';
import { Composer } from '@/components/chat/Composer';
import { DiffCard } from '@/components/chat/DiffCard';
import { Transcript } from '@/components/chat/Transcript';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import {
  activeTabPath,
  flashNotice,
  ideChatDrawerOpen,
  ideGitStatus,
  langPref,
  openTabs,
  privacyMask,
  setActiveTabPath,
  setIdeChatDrawerOpen,
  setIdeGitStatus,
  setOpenTabs,
  setWorkspaceRoot,
  setWorkspaceTree,
  themePref,
  workspaceRoot,
  workspaceTree,
} from '@/state/studio';
import type { OpenEditorTab, WorkspaceEntry } from '@/types';
import { renderRichMarkdown } from '@/utils/markdown';
import { maskText } from '@/utils/privacy';

type LeftSideSection = 'files' | 'tools';

const bi = (en: string, vi: string) => (langPref() === 'vi' ? vi : en);

function langExtensionForPath(filePath: string) {
  const lower = filePath.toLowerCase();
  if (lower.endsWith('.rs')) return rust();
  if (lower.endsWith('.ts') || lower.endsWith('.tsx')) return javascript({ typescript: true, jsx: true });
  if (lower.endsWith('.js') || lower.endsWith('.jsx')) return javascript({ jsx: true });
  if (lower.endsWith('.py')) return python();
  if (lower.endsWith('.json')) return jsonLang();
  if (lower.endsWith('.md')) return markdown();
  if (lower.endsWith('.html')) return htmlLang();
  if (lower.endsWith('.css')) return cssLang();
  return [];
}

function terminalThemeForPref(pref: string) {
  const isLight = pref === 'alabaster' || pref === 'light';
  const fallbackBg = isLight ? '#FAF9F6' : '#0E0F11';
  const fallbackFg = isLight ? '#17171A' : '#EDEDEF';
  const fallbackCursor = isLight ? '#8F5000' : '#F2A93B';
  const fallbackCursorAccent = isLight ? '#FFFFFF' : '#1B1203';
  const fallbackSelection = isLight ? 'rgba(143, 80, 0, 0.18)' : 'rgba(242, 169, 59, 0.22)';

  if (typeof document === 'undefined') {
    return {
      background: fallbackBg,
      foreground: fallbackFg,
      cursor: fallbackCursor,
      cursorAccent: fallbackCursorAccent,
      selectionBackground: fallbackSelection,
    };
  }
  const cs = getComputedStyle(document.documentElement);
  return {
    background: cs.getPropertyValue('--code-bg').trim() || cs.getPropertyValue('--bg').trim() || fallbackBg,
    foreground: cs.getPropertyValue('--text-1').trim() || fallbackFg,
    cursor: cs.getPropertyValue('--accent').trim() || fallbackCursor,
    cursorAccent: cs.getPropertyValue('--on-accent').trim() || fallbackCursorAccent,
    selectionBackground: fallbackSelection,
  };
}

export function IdeWorkbench() {
  const [leftOpen, setLeftOpen] = createSignal(true);
  const [leftSection, setLeftSection] = createSignal<LeftSideSection>('files');
  const [searchQuery, setSearchQuery] = createSignal('');
  const [collapsedDirs, setCollapsedDirs] = createSignal<Set<string>>(new Set());
  const [diffMode, setDiffMode] = createSignal(false);
  const [previewSplit, setPreviewSplit] = createSignal(false);
  const [terminalOpen, setTerminalOpen] = createSignal(true);
  const [terminalDock, setTerminalDock] = createSignal<'right' | 'bottom'>('bottom');
  const [terminalExpanded, setTerminalExpanded] = createSignal(false);
  const [commitPopoverOpen, setCommitPopoverOpen] = createSignal(false);

  const [gitDiffPatch, setGitDiffPatch] = createSignal('');
  const [lspData, setLspData] = createSignal<Record<string, unknown>>({});
  const [graphJumpData, setGraphJumpData] = createSignal<Record<string, unknown> | null>(null);
  const [dapSessions, setDapSessions] = createSignal<Array<Record<string, unknown>>>([]);
  const [dapAdapter, setDapAdapter] = createSignal('lldb');
  const [dapProgram, setDapProgram] = createSignal('');
  const [dapStatus, setDapStatus] = createSignal('');
  const [termTabs, setTermTabs] = createSignal<Array<{ id: string; label: string }>>([]);
  const [activeTermId, setActiveTermId] = createSignal<string | null>(null);
  const [saveNote, setSaveNote] = createSignal('');
  const [cursorLine, setCursorLine] = createSignal(1);
  const [gitWorktrees, setGitWorktrees] = createSignal<
    Array<{
      path: string;
      head?: string;
      branch?: string;
      bare?: boolean;
      detached?: boolean;
      locked?: boolean;
      prunable?: boolean;
    }>
  >([]);
  const [commitMessage, setCommitMessage] = createSignal('');
  const [commitStageAll, setCommitStageAll] = createSignal(true);
  const [commitBusy, setCommitBusy] = createSignal(false);
  const [gitActionNote, setGitActionNote] = createSignal('');

  let editorHostRef: HTMLDivElement | undefined;
  let editorView: EditorView | null = null;
  let termHostRef: HTMLDivElement | undefined;
  let xtermInstance: Terminal | null = null;
  let fitAddon: FitAddon | null = null;
  let wsHandle: ReturnType<typeof api.connectMultiplexedWs> | null = null;

  const activeTab = () => openTabs.find((t) => t.path === activeTabPath()) ?? null;

  const refreshExplorer = async () => {
    const [treeRes, gitRes, dapRes, wtRes] = await Promise.all([
      api.getWorkspaceTree('', 3),
      api.getGitStatus(),
      api.listDapSessions(),
      api.safeJson<{
        ok?: boolean;
        isGitRepo?: boolean;
        worktrees?: Array<{
          path: string;
          head?: string;
          branch?: string;
          bare?: boolean;
          detached?: boolean;
          locked?: boolean;
          prunable?: boolean;
        }>;
      }>('/api/git/worktrees'),
    ]);
    if (treeRes.ok) {
      if (treeRes.data.root) setWorkspaceRoot(treeRes.data.root);
      if (Array.isArray(treeRes.data.entries)) setWorkspaceTree(treeRes.data.entries);
    }
    if (gitRes.ok) {
      setIdeGitStatus(gitRes.data);
    }
    if (dapRes.ok) {
      const list = (dapRes.data.sessions ?? dapRes.data.items) as Array<Record<string, unknown>> | undefined;
      if (Array.isArray(list)) setDapSessions(list);
    }
    if (wtRes.ok && Array.isArray(wtRes.data.worktrees)) {
      setGitWorktrees(wtRes.data.worktrees);
    }
  };

  const handleGitCommit = async () => {
    const msg = commitMessage().trim();
    if (!msg || commitBusy()) return;
    setCommitBusy(true);
    setGitActionNote(bi('Committing...', 'Đang commit...'));
    const res = await api.safeJson<{
      ok?: boolean;
      commitSha?: string;
      branch?: string;
      summary?: string;
    }>('/api/git/commit', {
      method: 'POST',
      body: JSON.stringify({
        message: msg,
        stageAll: commitStageAll(),
      }),
    });
    setCommitBusy(false);
    if (res.ok) {
      setCommitMessage('');
      const sha = res.data.commitSha ? String(res.data.commitSha).slice(0, 8) : 'ok';
      const br = res.data.branch ? ` (${res.data.branch})` : '';
      const note = `${bi('Committed', 'Đã commit')} ${sha}${br}${res.data.summary ? ` — ${res.data.summary}` : ''}`;
      setGitActionNote(note);
      flashNotice(note);
      await refreshExplorer();
    } else {
      setGitActionNote(`${bi('Commit failed', 'Commit thất bại')} (${res.error.code}): ${res.error.message}`);
    }
  };

  const toggleDirCollapse = (dirRelativePath: string) => {
    const next = new Set(collapsedDirs());
    if (next.has(dirRelativePath)) {
      next.delete(dirRelativePath);
    } else {
      next.add(dirRelativePath);
    }
    setCollapsedDirs(next);
  };

  const visibleTreeEntries = createMemo(() => {
    const q = searchQuery().trim().toLowerCase();
    if (q) {
      return workspaceTree.filter(
        (e) => e.name.toLowerCase().includes(q) || e.relativePath.toLowerCase().includes(q),
      );
    }
    const collapsed = collapsedDirs();
    if (collapsed.size === 0) return workspaceTree;
    return workspaceTree.filter((entry) => {
      const norm = entry.relativePath.replace(/\\/g, '/');
      for (const dir of collapsed) {
        const normDir = dir.replace(/\\/g, '/');
        if (norm !== normDir && norm.startsWith(`${normDir}/`)) {
          return false;
        }
      }
      return true;
    });
  });

  const openFile = async (entry: WorkspaceEntry) => {
    if (entry.kind === 'dir') {
      toggleDirCollapse(entry.relativePath);
      return;
    }
    const existing = openTabs.find((t) => t.path === entry.relativePath);
    if (existing) {
      setActiveTabPath(existing.path);
      return;
    }
    const res = await api.readWorkspaceFile(entry.relativePath);
    const content = res.ok ? res.data.content : `// Failed to read ${entry.relativePath}: ${res.error.message}`;
    const tab: OpenEditorTab = {
      path: entry.relativePath,
      name: entry.name,
      content,
      originalContent: content,
      dirty: false,
      cursorLine: 1,
    };
    setOpenTabs([...openTabs, tab]);
    setActiveTabPath(tab.path);
    setCursorLine(1);

    if (ideGitStatus()?.isGitRepo === true) {
      void api.getGitDiff(entry.relativePath).then((d) => {
        if (d.ok) setGitDiffPatch(d.data.diff ?? '');
      });
    } else {
      setGitDiffPatch('');
    }
    void api.queryLsp('outline', entry.relativePath).then((l) => {
      if (l.ok) setLspData(l.data);
    });
  };

  const openRelativePath = async (relPath: string) => {
    const clean = relPath.trim();
    if (!clean) return;
    const name = clean.split(/[\\/]/).pop() || clean;
    await openFile({ name, path: clean, relativePath: clean, kind: 'file', bytes: 0, depth: 0 });
  };

  const saveActiveTab = async () => {
    const tab = activeTab();
    if (!tab) return;
    const res = await api.writeWorkspaceFile(tab.path, tab.content);
    if (res.ok) {
      setOpenTabs((t) => t.path === tab.path, { dirty: false, originalContent: tab.content });
      setSaveNote(`${bi('Saved', 'Đã lưu')} ${tab.name}`);
      setTimeout(() => setSaveNote(''), 2000);
    } else {
      setSaveNote(`${bi('Save error', 'Lỗi lưu')}: ${res.error.message}`);
    }
  };

  const acceptDiff = async () => {
    await saveActiveTab();
    setDiffMode(false);
  };

  const rejectDiff = () => {
    const tab = activeTab();
    if (!tab) return;
    setOpenTabs((t) => t.path === tab.path, { content: tab.originalContent, dirty: false });
    setDiffMode(false);
  };

  const spawnTerminalTab = async () => {
    const cols = xtermInstance?.cols ?? 100;
    const rows = xtermInstance?.rows ?? 24;
    const res = await api.createTerminal(workspaceRoot() || undefined, cols, rows);
    if (res.ok) {
      const id = res.data.terminal?.ptyId ?? res.data.ptyId ?? res.data.id ?? res.data.terminal_id ?? null;
      if (id) {
        const nextNum = termTabs().length + 1;
        setTermTabs([...termTabs(), { id, label: `pwsh #${nextNum}` }]);
        setActiveTermId(id);
        xtermInstance?.writeln(`\r\n[Connected ConPTY ${id}]`);
      }
    } else {
      const fallbackId = `local-pty-${termTabs().length + 1}`;
      if (termTabs().length === 0) {
        setTermTabs([{ id: fallbackId, label: 'pwsh' }]);
        setActiveTermId(fallbackId);
      }
      xtermInstance?.writeln(`\r\n[ConPTY note: ${res.error.code} — ${res.error.message}]`);
    }
  };

  const killTerminalTab = async (id: string) => {
    await api.killTerminal(id);
    const remaining = termTabs().filter((t) => t.id !== id);
    setTermTabs(remaining);
    if (activeTermId() === id) {
      setActiveTermId(remaining[0]?.id ?? null);
    }
  };

  const handleLspAction = async (action: 'problems' | 'outline' | 'hover' | 'definition') => {
    const res = await api.queryLsp(action, activeTabPath() ?? undefined, cursorLine(), 0);
    if (res.ok) {
      setLspData(res.data);
    } else {
      setLspData({ error: res.error.code, message: res.error.message });
    }
  };

  const handleGraphifyJump = async () => {
    const target = activeTab()?.name.replace(/\.[^.]+$/, '') || 'omnia-studio';
    const res = await api.traverseGraphify(target, 'both', 2);
    if (res.ok) {
      setGraphJumpData(res.data);
    } else {
      setGraphJumpData({ error: res.error.code, message: res.error.message });
    }
  };

  const handleLaunchDap = async () => {
    const prog = dapProgram().trim() || activeTabPath() || 'omnia-cli';
    const res = await api.launchDap(dapAdapter(), prog, workspaceRoot() || undefined);
    if (res.ok) {
      setDapStatus(`${bi('Launched', 'Đã chạy')} ${dapAdapter()} · ${prog}`);
      const list = await api.listDapSessions();
      if (list.ok && Array.isArray(list.data.sessions)) {
        setDapSessions(list.data.sessions as Array<Record<string, unknown>>);
      }
    } else {
      setDapStatus(`DAP (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleTerminateDap = async (sessionId: string) => {
    const res = await api.terminateDap(sessionId);
    setDapStatus(
      res.ok ? `${bi('Terminated DAP', 'Đã dừng DAP')} ${sessionId}` : `${bi('Terminate error', 'Lỗi dừng')}: ${res.error.message}`,
    );
    const list = await api.listDapSessions();
    if (list.ok && Array.isArray(list.data.sessions)) {
      setDapSessions(list.data.sessions as Array<Record<string, unknown>>);
    }
  };

  const changedGitFiles = createMemo(() => {
    const st = ideGitStatus();
    const arr = (st.files ?? st.changedFiles ?? st.modified ?? []) as unknown[];
    return Array.isArray(arr)
      ? arr.map((f) => (typeof f === 'string' ? f : String((f as Record<string, unknown>).path ?? '')))
      : [];
  });

  // Mount/update CodeMirror 6 instance when active tab or theme changes
  createEffect(() => {
    const tab = activeTab();
    const theme = themePref();
    if (!editorHostRef) return;

    editorView?.destroy();
    editorView = null;
    if (!tab) return;

    const saveKeymap = keymap.of([
      {
        key: 'Mod-s',
        run: () => {
          void saveActiveTab();
          return true;
        },
      },
    ]);

    const extensions = [
      lineNumbers(),
      highlightActiveLine(),
      history(),
      syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
      saveKeymap,
      keymap.of([...defaultKeymap, ...historyKeymap]),
      langExtensionForPath(tab.path),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          const val = update.state.doc.toString();
          setOpenTabs((t) => t.path === tab.path, {
            content: val,
            dirty: val !== tab.originalContent,
          });
        }
        if (update.selectionSet) {
          const line = update.state.doc.lineAt(update.state.selection.main.head).number;
          setCursorLine(line);
        }
      }),
      EditorView.theme({
        '&': {
          height: '100%',
          fontSize: '13px',
          fontFamily: 'var(--font-mono)',
          backgroundColor: 'var(--bg)',
          color: 'var(--text-1)',
        },
        '.cm-scroller': {
          overflow: 'auto',
          fontFamily: 'var(--font-mono)',
          lineHeight: '1.6',
        },
        '.cm-gutters': {
          backgroundColor: 'var(--bg)',
          color: 'var(--text-3)',
          borderRight: '1px solid var(--line-1)',
        },
        '.cm-activeLine, .cm-activeLineGutter': {
          backgroundColor: 'var(--surface-2)',
        },
        '.cm-cursor': {
          borderLeftColor: 'var(--accent)',
        },
        '&.cm-focused .cm-selectionBackground, .cm-selectionBackground': {
          backgroundColor: 'var(--accent-soft)',
        },
      }),
    ];
    if (theme !== 'alabaster') {
      extensions.push(oneDark);
    }

    editorView = new EditorView({
      state: EditorState.create({ doc: tab.content, extensions }),
      parent: editorHostRef,
    });
  });

  // Keep xterm.js palette synced with PR#1 themes (Obsidian / Alabaster / Titanium / Blueprint)
  createEffect(() => {
    const pref = themePref();
    if (xtermInstance) {
      xtermInstance.options.theme = terminalThemeForPref(pref);
    }
  });

  // Refit xterm when dock position or visibility changes
  createEffect(() => {
    terminalOpen();
    terminalDock();
    terminalExpanded();
    requestAnimationFrame(() => {
      try {
        fitAddon?.fit();
      } catch {
        // ignore fit on hidden container
      }
    });
  });

  onMount(() => {
    void refreshExplorer();

    if (termHostRef) {
      const term = new Terminal({
        fontFamily: '"Cascadia Code", "Geist Mono", "JetBrains Mono", Consolas, monospace',
        fontSize: 12.5,
        lineHeight: 1.35,
        cursorBlink: true,
        theme: terminalThemeForPref(themePref()),
      });
      fitAddon = new FitAddon();
      term.loadAddon(fitAddon);
      term.open(termHostRef);
      try {
        term.loadAddon(new WebglAddon());
      } catch {
        // Software canvas fallback in headless environments
      }
      try {
        fitAddon.fit();
      } catch {
        // ignore initial fit if container is zero-sized
      }
      xtermInstance = term;
      term.writeln('Windows PowerShell / ConPTY Host (Omnia Pure-Rust Workspace)');
      term.write('PS D:\\Omnia> ');

      wsHandle = api.connectMultiplexedWs(
        (msg) => {
          if (msg.channel === 'pty' && typeof msg.payload === 'object' && msg.payload) {
            const data = (msg.payload as Record<string, unknown>).data;
            if (typeof data === 'string') term.write(data);
          } else if (msg.channel === 'workspace' && msg.event === 'lsp_diagnostics') {
            setLspData(msg.payload as Record<string, unknown>);
          }
        },
        (bytes) => {
          const payload = bytes[0] === 0x01 ? bytes.slice(1) : bytes;
          term.write(new TextDecoder().decode(payload));
        },
      );

      term.onData((data) => {
        const id = activeTermId();
        if (id && wsHandle) {
          wsHandle.sendPtyStdin(id, data);
        }
      });

      void spawnTerminalTab();
    }
  });

  onCleanup(() => {
    editorView?.destroy();
    xtermInstance?.dispose();
    wsHandle?.close();
  });

  const gitBranchName = () => String(ideGitStatus()?.branch ?? 'omnia-sota-harness');

  return (
    <div
      data-testid="ide-workbench"
      class="flex-1 min-h-0 flex overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
      onKeyDown={(e) => {
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
          e.preventDefault();
          void saveActiveTab();
        }
      }}
    >
      {/* Pane 1: Collapsible 236px PR#1 File Tree & Compact Git Footer */}
      <Show when={leftOpen()}>
        <aside class="w-[236px] shrink-0 border-r border-[var(--line-1)] bg-[var(--surface-1)] flex flex-col overflow-hidden">
          {/* Search & Section Header */}
          <div class="p-2.5 border-b border-[var(--line-1)] space-y-2">
            <div class="flex items-center justify-between gap-1.5">
              <div class="seg flex-1">
                <button
                  type="button"
                  class="seg__item flex-1 justify-center !h-[24px] !px-2 !text-[11.5px]"
                  aria-pressed={leftSection() === 'files'}
                  onClick={() => setLeftSection('files')}
                >
                  <span>{bi('Files', 'Tệp')}</span>
                </button>
                <button
                  type="button"
                  class="seg__item flex-1 justify-center !h-[24px] !px-2 !text-[11.5px]"
                  aria-pressed={leftSection() === 'tools'}
                  onClick={() => setLeftSection('tools')}
                >
                  <span>{bi('LSP & Debug', 'LSP & Gỡ lỗi')}</span>
                </button>
              </div>
              <button
                type="button"
                class="btn--ghost btn--icon btn--sm shrink-0"
                title={bi('Refresh workspace tree & Git status', 'Làm mới cây thư mục & trạng thái Git')}
                onClick={() => void refreshExplorer()}
              >
                <RefreshCw class="w-3.5 h-3.5" />
              </button>
            </div>

            <Show when={leftSection() === 'files'}>
              <div class="relative flex items-center">
                <Search class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-2.5 pointer-events-none" />
                <input
                  type="text"
                  placeholder={bi('Filter files...', 'Lọc tệp...')}
                  value={searchQuery()}
                  onInput={(e) => setSearchQuery(e.currentTarget.value)}
                  class="input !h-7 !pl-8 !pr-6 !text-[12px]"
                />
                <Show when={searchQuery()}>
                  <button
                    type="button"
                    class="btn--ghost btn--icon !w-5 !h-5 absolute right-1"
                    title={bi('Clear filter', 'Xóa bộ lọc')}
                    onClick={() => setSearchQuery('')}
                  >
                    <X class="w-3 h-3" />
                  </button>
                </Show>
              </div>
            </Show>
          </div>

          {/* Recursive Expandable File Tree or Progressive LSP/DAP Panel */}
          <div class="flex-1 min-h-0 overflow-y-auto px-2 py-1.5">
            <Show
              when={leftSection() === 'files'}
              fallback={
                <div class="p-1 space-y-4 text-[12px]">
                  {/* LSP + Graphify Section */}
                  <div class="space-y-2">
                    <div class="flex items-center justify-between text-[11.5px] font-semibold text-[var(--text-2)]">
                      <span class="flex items-center gap-1.5">
                        <ListTree class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                        <span>LSP &amp; Graphify</span>
                      </span>
                    </div>
                    <div class="grid grid-cols-2 gap-1.5">
                      <button
                        type="button"
                        class="btn btn--sm w-full"
                        onClick={() => void handleLspAction('problems')}
                      >
                        {bi('Problems', 'Vấn đề')}
                      </button>
                      <button
                        type="button"
                        class="btn btn--sm w-full"
                        onClick={() => void handleLspAction('outline')}
                      >
                        {bi('Outline', 'Cấu trúc')}
                      </button>
                      <button
                        type="button"
                        class="btn btn--sm w-full"
                        onClick={() => void handleLspAction('hover')}
                      >
                        Hover
                      </button>
                      <button
                        type="button"
                        class="btn btn--sm w-full"
                        onClick={() => void handleLspAction('definition')}
                      >
                        {bi('Definition', 'Định nghĩa')}
                      </button>
                    </div>
                    <button
                      type="button"
                      class="btn btn--sm btn--block"
                      onClick={() => void handleGraphifyJump()}
                    >
                      <GitGraph class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                      <span>{bi('Graphify Traversal', 'Duyệt Graphify')}</span>
                    </button>
                    <Show when={graphJumpData()}>
                      <div class="pt-2 border-t border-[var(--line-1)]">
                        <StructuredPayloadView data={graphJumpData()} title="Graphify" compact />
                      </div>
                    </Show>
                    <Show when={Object.keys(lspData()).length > 0}>
                      <div class="pt-2 border-t border-[var(--line-1)]">
                        <StructuredPayloadView data={lspData()} title={bi('LSP Result', 'Kết quả LSP')} compact />
                      </div>
                    </Show>
                  </div>

                  {/* Run & Debug (DAP) */}
                  <div class="pt-3 border-t border-[var(--line-1)] space-y-2">
                    <div class="flex items-center gap-1.5 text-[11.5px] font-semibold text-[var(--text-2)]">
                      <Bug class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                      <span>{bi('Debug Adapter (DAP)', 'Trình gỡ lỗi (DAP)')}</span>
                    </div>
                    <select
                      value={dapAdapter()}
                      onChange={(e) => setDapAdapter(e.currentTarget.value)}
                      class="select !h-7 !px-2 !text-[11.5px]"
                    >
                      <option value="lldb">lldb-dap (Rust / Native)</option>
                      <option value="debugpy">debugpy (Python)</option>
                      <option value="dlv">dlv (Go)</option>
                    </select>
                    <input
                      type="text"
                      placeholder={bi('Target binary or script...', 'Tệp thực thi hoặc script...')}
                      value={dapProgram()}
                      onInput={(e) => setDapProgram(e.currentTarget.value)}
                      class="input !h-7 !px-2 !text-[11.5px] font-mono"
                    />
                    <button
                      type="button"
                      data-testid="dap-launch-btn"
                      class="btn--primary btn--sm btn--block"
                      onClick={() => void handleLaunchDap()}
                    >
                      <Play class="w-3 h-3" />
                      <span>{bi('Launch DAP Session', 'Chạy phiên DAP')}</span>
                    </button>
                    <Show when={dapStatus()}>
                      <div class="text-[11px] font-mono text-[var(--text-2)] break-words">{dapStatus()}</div>
                    </Show>
                    <Show when={dapSessions().length > 0}>
                      <div class="divide-y divide-[var(--line-1)]">
                        <For each={dapSessions()}>
                          {(s) => {
                            const sid = String(s.sessionId ?? s.id ?? 'dap');
                            return (
                              <div class="py-1.5 flex items-center justify-between gap-1 text-[11px] font-mono">
                                <span class="truncate text-[var(--text-1)]">
                                  {String(s.adapter ?? 'dap')} · {sid.slice(0, 8)}
                                </span>
                                <button
                                  type="button"
                                  class="btn--ghost btn--icon !w-6 !h-6 text-[var(--danger)]"
                                  title={bi('Terminate DAP session', 'Dừng phiên DAP')}
                                  onClick={() => void handleTerminateDap(sid)}
                                >
                                  <Square class="w-3 h-3" />
                                </button>
                              </div>
                            );
                          }}
                        </For>
                      </div>
                    </Show>
                  </div>
                </div>
              }
            >
              <div class="space-y-0.5">
                <For each={visibleTreeEntries()}>
                  {(entry) => {
                    const isDir = entry.kind === 'dir';
                    const isCollapsed = () => collapsedDirs().has(entry.relativePath);
                    const isActive = () => !isDir && activeTabPath() === entry.relativePath;
                    const isDirtyGit = () => changedGitFiles().includes(entry.relativePath);
                    return (
                      <button
                        type="button"
                        data-active={isActive()}
                        onClick={() => void openFile(entry)}
                        style={{ 'padding-left': `${8 + Math.min(entry.depth, 6) * 11}px` }}
                        class="nav-item !min-h-[28px] !py-1 !pr-2 !gap-1.5 !text-[12.5px]"
                        title={maskText(entry.relativePath, privacyMask())}
                      >
                        <Show
                          when={isDir}
                          fallback={<FileCode2 class="w-3.5 h-3.5 shrink-0 text-[var(--text-3)]" />}
                        >
                          <Show
                            when={!isCollapsed()}
                            fallback={<ChevronRight class="w-3 h-3 shrink-0 text-[var(--text-3)]" />}
                          >
                            <ChevronDown class="w-3 h-3 shrink-0 text-[var(--text-3)]" />
                          </Show>
                          <Show
                            when={!isCollapsed()}
                            fallback={<Folder class="w-3.5 h-3.5 shrink-0 text-[var(--text-2)]" />}
                          >
                            <FolderOpen class="w-3.5 h-3.5 shrink-0 text-[var(--text-2)]" />
                          </Show>
                        </Show>
                        <span class="truncate flex-1">{entry.name}</span>
                        <Show when={isDirtyGit()}>
                          <span
                            class="w-1.5 h-1.5 rounded-full bg-[var(--accent)] shrink-0"
                            title={bi('Modified in working tree', 'Đã sửa trong working tree')}
                          />
                        </Show>
                      </button>
                    );
                  }}
                </For>

                <Show when={visibleTreeEntries().length === 0}>
                  <div class="px-2.5 py-6 text-center space-y-2.5">
                    <div class="text-[12px] text-[var(--text-3)]">
                      {searchQuery()
                        ? bi('No matching files in workspace.', 'Không tìm thấy tệp phù hợp.')
                        : bi('Workspace tree not loaded yet.', 'Chưa tải cây thư mục workspace.')}
                    </div>
                    <button
                      type="button"
                      class="btn btn--sm"
                      onClick={() => void refreshExplorer()}
                    >
                      <RefreshCw class="w-3 h-3" />
                      <span>{bi('Load Workspace Tree', 'Tải cây thư mục')}</span>
                    </button>
                  </div>
                </Show>
              </div>
            </Show>
          </div>

          {/* Bottom Compact Git Status & 1-Click Commit Popover / Bar */}
          <div
            data-testid="ide-git-commit-bar"
            class="border-t border-[var(--line-1)] p-2.5 bg-[var(--surface-2)] space-y-2 relative"
          >
            {/* Popover for Changed Files & Worktrees */}
            <Show when={commitPopoverOpen()}>
              <div class="popover absolute bottom-full left-2 right-2 mb-1.5 p-3 z-30 max-h-72 overflow-y-auto space-y-2.5">
                <div class="flex items-center justify-between text-[11.5px] font-semibold text-[var(--text-1)] pb-1.5 border-b border-[var(--line-1)]">
                  <span class="flex items-center gap-1.5 min-w-0">
                    <GitBranch class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
                    <span class="truncate">{gitBranchName()}</span>
                  </span>
                  <button
                    type="button"
                    class="btn--ghost btn--icon !w-5 !h-5"
                    onClick={() => setCommitPopoverOpen(false)}
                  >
                    <X class="w-3 h-3" />
                  </button>
                </div>

                <label class="flex items-center gap-1.5 text-[11.5px] text-[var(--text-2)] cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={commitStageAll()}
                    onChange={(e) => setCommitStageAll(e.currentTarget.checked)}
                    class="accent-[var(--accent)]"
                  />
                  <span>
                    {bi('Stage all modified files', 'Stage tất cả tệp đã sửa')} ({changedGitFiles().length})
                  </span>
                </label>

                <Show when={changedGitFiles().length > 0}>
                  <div class="space-y-0.5 max-h-28 overflow-y-auto border-t border-[var(--line-1)] pt-1.5">
                    <For each={changedGitFiles().slice(0, 30)}>
                      {(file) => (
                        <button
                          type="button"
                          onClick={async () => {
                            await openRelativePath(file);
                            setDiffMode(true);
                            setCommitPopoverOpen(false);
                          }}
                          class="nav-item !min-h-[24px] !py-0.5 !px-1.5 !text-[11px] font-mono truncate"
                        >
                          <span class="w-1.5 h-1.5 rounded-full bg-[var(--accent)] shrink-0" />
                          <span class="truncate">{maskText(file, privacyMask())}</span>
                        </button>
                      )}
                    </For>
                  </div>
                </Show>

                <Show when={gitWorktrees().length > 0}>
                  <div
                    data-testid="ide-git-worktrees"
                    class="space-y-1 border-t border-[var(--line-1)] pt-1.5"
                  >
                    <div class="text-[11px] font-semibold text-[var(--text-2)]">
                      Worktrees ({gitWorktrees().length})
                    </div>
                    <For each={gitWorktrees()}>
                      {(wt) => (
                        <div class="py-1 text-[11px] font-mono text-[var(--text-2)] flex items-center justify-between gap-2">
                          <span class="truncate text-[var(--text-1)]">
                            {wt.branch || (wt.detached ? 'detached' : 'HEAD')}
                          </span>
                          <span class="text-[10px] text-[var(--text-3)] shrink-0">
                            {wt.head ? wt.head.slice(0, 7) : ''}
                          </span>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
              </div>
            </Show>

            <div class="flex items-center justify-between gap-1.5 text-[11.5px]">
              <button
                type="button"
                data-testid="ide-worktree-pill"
                onClick={() => setCommitPopoverOpen(!commitPopoverOpen())}
                class="btn--ghost !h-6 !px-1.5 !text-[11.5px] font-mono truncate max-w-[140px]"
                title={bi('Toggle Git status & worktrees popover', 'Mở trạng thái Git & worktrees')}
              >
                <GitBranch class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
                <span class="truncate">{gitBranchName()}</span>
              </button>
              <button
                type="button"
                onClick={() => setCommitPopoverOpen(!commitPopoverOpen())}
                class="chip chip--mono cursor-pointer shrink-0 hover:border-[var(--line-3)]"
              >
                {changedGitFiles().length} {bi('dirty', 'thay đổi')}
                <Show when={gitWorktrees().length > 0}> · {gitWorktrees().length} wt</Show>
              </button>
            </div>

            <div class="flex items-center gap-1.5">
              <input
                type="text"
                data-testid="ide-git-commit-input"
                placeholder={bi('Commit message...', 'Thông điệp commit...')}
                value={commitMessage()}
                onInput={(e) => setCommitMessage(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    void handleGitCommit();
                  }
                }}
                class="input !h-7 !px-2 !text-[11.5px] flex-1"
              />
              <button
                type="button"
                data-testid="ide-git-commit-btn"
                disabled={commitBusy() || !commitMessage().trim()}
                onClick={() => void handleGitCommit()}
                class="btn--primary btn--sm shrink-0"
                title={bi('1-Click Git Commit', 'Commit Git nhanh')}
              >
                <Check class="w-3 h-3" />
                <span>{commitBusy() ? '…' : 'Commit'}</span>
              </button>
            </div>

            <Show when={gitActionNote()}>
              <div class="status status--ok w-full truncate !h-auto !py-1 !text-[10.5px] font-mono">
                {maskText(gitActionNote(), privacyMask())}
              </div>
            </Show>
          </div>
        </aside>
      </Show>

      {/* Pane 2 + Pane 3: Center CodeMirror 6 Editor & Bottom/Right Docked ConPTY Terminal */}
      <div class="flex-1 min-w-0 flex flex-col overflow-hidden bg-[var(--bg)]">
        {/* PR#1 Editor Tab Bar with Animated 2px Warm Amber Underline */}
        <div class="h-10 shrink-0 border-b border-[var(--line-1)] px-2.5 flex items-center justify-between gap-2 bg-[var(--bg)]">
          <div class="flex items-center gap-1 min-w-0 overflow-x-auto">
            <button
              type="button"
              class="btn--ghost btn--icon btn--sm shrink-0"
              aria-pressed={leftOpen()}
              title={bi('Toggle File Tree', 'Ẩn/hiện cây thư mục')}
              onClick={() => setLeftOpen(!leftOpen())}
            >
              <PanelLeft class="w-3.5 h-3.5" />
            </button>

            <Show
              when={openTabs.length > 0}
              fallback={
                <span class="px-2 text-[12.5px] font-medium text-[var(--text-3)] truncate">
                  {maskText((workspaceRoot() || 'D:\\Omnia').split(/[\\/]/).pop() || 'Omnia', privacyMask())}
                </span>
              }
            >
              <div class="tabs !border-b-0 !gap-1 min-w-0">
                <For each={openTabs}>
                  {(tab) => {
                    const active = () => activeTabPath() === tab.path;
                    return (
                      <div
                        role="tab"
                        aria-selected={active()}
                        onClick={() => setActiveTabPath(tab.path)}
                        class="tab !h-10 !px-2.5 !text-[12.5px] shrink-0 group"
                      >
                        <FileCode2
                          class="w-3.5 h-3.5 shrink-0"
                          classList={{
                            'text-[var(--accent-text)]': active(),
                            'text-[var(--text-3)]': !active(),
                          }}
                        />
                        <span class="truncate max-w-[160px]">{tab.name}</span>
                        <Show when={tab.dirty}>
                          <span
                            class="w-1.5 h-1.5 rounded-full bg-[var(--accent)] shrink-0"
                            title={bi('Unsaved changes', 'Chưa lưu thay đổi')}
                          />
                        </Show>
                        <button
                          type="button"
                          class="btn--ghost btn--icon !w-4 !h-4 opacity-70 group-hover:opacity-100"
                          title={bi('Close tab', 'Đóng tab')}
                          onClick={(e) => {
                            e.stopPropagation();
                            const next = openTabs.filter((t) => t.path !== tab.path);
                            setOpenTabs(next);
                            if (activeTabPath() === tab.path) setActiveTabPath(next[0]?.path ?? null);
                          }}
                        >
                          <X class="w-3 h-3" />
                        </button>
                      </div>
                    );
                  }}
                </For>
              </div>
            </Show>
          </div>

          {/* Right Editor Actions */}
          <div class="flex items-center gap-1 shrink-0">
            <Show when={saveNote()}>
              <span class="status status--ok !text-[11px] font-mono mr-1">{saveNote()}</span>
            </Show>

            <button
              type="button"
              class="btn--ghost btn--sm"
              disabled={!activeTab()}
              title={bi('Save active file (Ctrl+S)', 'Lưu tệp đang mở (Ctrl+S)')}
              onClick={() => void saveActiveTab()}
            >
              <Save class="w-3.5 h-3.5" />
              <span>{bi('Save', 'Lưu')}</span>
            </button>

            <button
              type="button"
              class="btn--ghost btn--sm"
              aria-pressed={diffMode()}
              title={bi('Toggle Git Diff Hunk Review', 'Xem Diff Git')}
              onClick={() => setDiffMode(!diffMode())}
            >
              <GitCompare class="w-3.5 h-3.5" />
              <span>Diff</span>
            </button>

            <button
              type="button"
              class="btn--ghost btn--sm"
              aria-pressed={previewSplit()}
              disabled={!activeTab()}
              title={bi('Toggle Split Markdown/HTML Preview', 'Xem trước Markdown/HTML')}
              onClick={() => setPreviewSplit(!previewSplit())}
            >
              <Columns class="w-3.5 h-3.5" />
              <span class="hidden sm:inline">{bi('Preview', 'Xem trước')}</span>
            </button>

            <button
              type="button"
              class="btn--ghost btn--sm"
              aria-pressed={terminalOpen()}
              title={bi('Toggle Docked ConPTY Terminal', 'Ẩn/hiện Terminal ConPTY')}
              onClick={() => setTerminalOpen(!terminalOpen())}
            >
              <TerminalIcon class="w-3.5 h-3.5" />
              <span class="hidden sm:inline">Terminal</span>
            </button>

            <button
              type="button"
              class="btn--ghost btn--sm"
              aria-pressed={ideChatDrawerOpen()}
              title={bi('Toggle Agent Chat Drawer', 'Ẩn/hiện khung Agent Chat')}
              onClick={() => setIdeChatDrawerOpen(!ideChatDrawerOpen())}
            >
              <MessageSquare class="w-3.5 h-3.5" />
              <span class="hidden md:inline">Agent</span>
            </button>
          </div>
        </div>

        {/* Main Workspace Split: Editor (Center) + Docked ConPTY Terminal (Bottom by default) */}
        <div
          class="flex-1 min-h-0 flex overflow-hidden"
          classList={{
            'flex-row': terminalDock() === 'right',
            'flex-col': terminalDock() === 'bottom',
          }}
        >
          {/* Center Editor + Diff + Split Preview */}
          <div
            class="flex-1 min-w-0 min-h-0 flex overflow-hidden relative"
            classList={{ hidden: terminalOpen() && terminalExpanded() }}
          >
            <div class="flex-1 min-w-0 relative overflow-hidden">
              <Show when={diffMode()}>
                <div class="absolute inset-0 z-10 bg-[var(--bg)] overflow-y-auto p-5">
                  <div class="max-w-4xl mx-auto space-y-3">
                    <div class="flex items-center justify-between pb-2.5 border-b border-[var(--line-1)]">
                      <div>
                        <div class="text-[13.5px] font-semibold text-[var(--text-1)]">
                          {bi('Inline Diff Hunk Review', 'Xem thay đổi Git Diff')}
                        </div>
                        <div class="text-[11.5px] font-mono text-[var(--text-3)]">
                          {activeTabPath() || bi('Working tree diff', 'Thay đổi working tree')}
                        </div>
                      </div>
                      <div class="flex items-center gap-2">
                        <button
                          type="button"
                          class="btn--primary btn--sm"
                          onClick={() => void acceptDiff()}
                        >
                          <Check class="w-3.5 h-3.5" />
                          <span>{bi('Accept & Save', 'Chấp nhận & Lưu')}</span>
                        </button>
                        <button
                          type="button"
                          class="btn btn--sm"
                          onClick={rejectDiff}
                        >
                          {bi('Revert', 'Hoàn tác')}
                        </button>
                        <button
                          type="button"
                          class="btn--ghost btn--icon btn--sm"
                          onClick={() => setDiffMode(false)}
                        >
                          <X class="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>

                    <Show
                      when={gitDiffPatch().trim().length > 0}
                      fallback={
                        <div class="card card--pad text-center text-[13px] text-[var(--text-3)]">
                          {bi('Working copy matches HEAD for', 'Bản làm việc khớp với HEAD cho')}{' '}
                          <code class="chip chip--mono">{activeTabPath() || bi('active file', 'tệp đang mở')}</code>{' '}
                          ({bi('0 uncommitted diff hunks', '0 thay đổi chưa commit')}).
                        </div>
                      }
                    >
                      <DiffCard patch={gitDiffPatch()} path={activeTabPath() ?? undefined} />
                    </Show>
                  </div>
                </div>
              </Show>

              <div ref={editorHostRef} class="h-full w-full" classList={{ hidden: !activeTab() }} />

              <Show when={!activeTab()}>
                <div class="h-full flex flex-col items-center justify-center p-6 text-center">
                  <div class="max-w-sm space-y-3">
                    <div class="empty__icon mx-auto">
                      <FileCode2 class="w-5 h-5 text-[var(--accent-text)]" />
                    </div>
                    <div class="text-[15px] font-semibold text-[var(--text-1)]">
                      {bi('Code Editor & Workspace', 'Trình soạn thảo & Workspace')}
                    </div>
                    <div class="text-[13px] text-[var(--text-2)] leading-relaxed">
                      {bi(
                        'Select a file from the left tree to edit in CodeMirror 6, inspect uncommitted Git diffs, or run commands in the docked ConPTY terminal.',
                        'Chọn tệp từ cây thư mục bên trái để chỉnh sửa bằng CodeMirror 6, xem Git diff hoặc chạy lệnh trong terminal ConPTY.',
                      )}
                    </div>
                    <div class="pt-2 flex flex-wrap items-center justify-center gap-1.5">
                      <For each={['Cargo.toml', 'README.md', 'AGENTS.md']}>
                        {(quickFile) => (
                          <button
                            type="button"
                            onClick={() => void openRelativePath(quickFile)}
                            class="btn btn--sm font-mono"
                          >
                            <FileCode2 class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                            <span>{quickFile}</span>
                          </button>
                        )}
                      </For>
                    </div>
                  </div>
                </div>
              </Show>
            </div>

            <Show when={previewSplit() && activeTab()}>
              {(tab) => (
                <div class="w-1/2 border-l border-[var(--line-1)] bg-[var(--bg)] overflow-y-auto p-5">
                  <div class="text-[11.5px] font-mono text-[var(--text-3)] pb-2 mb-3 border-b border-[var(--line-1)]">
                    {bi('Preview', 'Xem trước')} · {tab().name}
                  </div>
                  <Show
                    when={tab().name.endsWith('.html')}
                    fallback={<div class="om-prose" innerHTML={renderRichMarkdown(tab().content)} />}
                  >
                    <iframe
                      sandbox=""
                      srcdoc={tab().content}
                      title={bi('Live HTML Preview', 'Xem trước HTML')}
                      class="w-full h-[72vh] rounded-[10px] border border-[var(--line-1)] bg-white"
                    />
                  </Show>
                </div>
              )}
            </Show>
          </div>

          {/* Pane 3: Bottom-Docked (Default) Multi-Tab ConPTY Terminal */}
          <div
            class="bg-[var(--code-bg)] flex flex-col shrink-0 overflow-hidden"
            classList={{
              hidden: !terminalOpen(),
              'flex-1': terminalExpanded(),
              'w-[380px] lg:w-[440px] border-l border-[var(--line-1)]':
                !terminalExpanded() && terminalDock() === 'right',
              'h-56 border-t border-[var(--line-1)]':
                !terminalExpanded() && terminalDock() === 'bottom',
            }}
          >
            {/* PR#1 Terminal Header */}
            <div class="h-9 px-3 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex items-center justify-between gap-2 select-none">
              <div class="flex items-center gap-1.5 min-w-0 overflow-x-auto">
                <span class="text-[12.5px] font-semibold text-[var(--text-1)] mr-1">Terminal</span>
                <For each={termTabs()}>
                  {(t) => (
                    <div
                      onClick={() => setActiveTermId(t.id)}
                      class="inline-flex items-center gap-1 h-6 px-2 rounded-[5px] text-[11.5px] font-mono cursor-pointer shrink-0 transition-colors"
                      classList={{
                        'bg-[var(--accent-soft)] text-[var(--accent-text)] border border-[var(--accent-line)]':
                          activeTermId() === t.id,
                        'text-[var(--text-3)] hover:text-[var(--text-1)] hover:bg-[var(--surface-3)]':
                          activeTermId() !== t.id,
                      }}
                    >
                      <span>{t.label}</span>
                      <Show when={termTabs().length > 1}>
                        <button
                          type="button"
                          class="text-[var(--text-3)] hover:text-[var(--text-1)]"
                          onClick={(e) => {
                            e.stopPropagation();
                            void killTerminalTab(t.id);
                          }}
                        >
                          <X class="w-2.5 h-2.5" />
                        </button>
                      </Show>
                    </div>
                  )}
                </For>
                <button
                  type="button"
                  class="btn--ghost btn--icon !w-6 !h-6"
                  title={bi('New ConPTY Terminal session', 'Tạo phiên Terminal ConPTY mới')}
                  onClick={() => void spawnTerminalTab()}
                >
                  <Plus class="w-3.5 h-3.5" />
                </button>
              </div>

              <div class="flex items-center gap-0.5 shrink-0">
                <button
                  type="button"
                  class="btn--ghost btn--icon !w-6 !h-6"
                  title={
                    terminalDock() === 'right'
                      ? bi('Dock terminal to bottom', 'Gắn terminal xuống dưới')
                      : bi('Dock terminal to right', 'Gắn terminal sang phải')
                  }
                  onClick={() => setTerminalDock(terminalDock() === 'right' ? 'bottom' : 'right')}
                >
                  <Show when={terminalDock() === 'right'} fallback={<PanelRight class="w-3.5 h-3.5" />}>
                    <PanelBottom class="w-3.5 h-3.5" />
                  </Show>
                </button>
                <button
                  type="button"
                  class="btn--ghost btn--icon !w-6 !h-6"
                  title={terminalExpanded() ? bi('Restore terminal size', 'Thu gọn terminal') : bi('Maximize terminal', 'Phóng to terminal')}
                  onClick={() => setTerminalExpanded(!terminalExpanded())}
                >
                  <Show when={terminalExpanded()} fallback={<Maximize2 class="w-3 h-3" />}>
                    <Minimize2 class="w-3 h-3" />
                  </Show>
                </button>
                <button
                  type="button"
                  class="btn--ghost btn--icon !w-6 !h-6"
                  title={bi('Close terminal panel', 'Đóng bảng terminal')}
                  onClick={() => {
                    setTerminalExpanded(false);
                    setTerminalOpen(false);
                  }}
                >
                  <X class="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            <div ref={termHostRef} class="flex-1 min-h-0 p-2 overflow-hidden" />
          </div>
        </div>

        {/* Sleek 24px PR#1 IDE Footer (`path · UTF-8 · LF · git branch`) */}
        <div class="h-6 shrink-0 border-t border-[var(--line-1)] px-3 flex items-center justify-between gap-3 text-[11px] font-mono text-[var(--text-3)] bg-[var(--surface-1)] select-none">
          <div class="flex items-center gap-2 min-w-0 truncate">
            <span class="truncate text-[var(--text-2)]">
              {maskText(activeTabPath() || workspaceRoot() || 'D:\\Omnia', privacyMask())}
            </span>
            <span>·</span>
            <span>UTF-8</span>
            <span>·</span>
            <span>LF</span>
            <span>·</span>
            <span class="inline-flex items-center gap-1 text-[var(--text-2)]">
              <GitBranch class="w-3 h-3 text-[var(--accent-text)]" />
              <span>{gitBranchName()}</span>
            </span>
          </div>
          <div class="flex items-center gap-2.5 shrink-0 tabular-nums">
            <Show when={activeTab()}>
              <span>Ln {cursorLine()}</span>
              <span>·</span>
            </Show>
            <span>
              {openTabs.length} {bi('open', 'đang mở')}
            </span>
            <span>·</span>
            <span>{termTabs().length} PTY</span>
          </div>
        </div>
      </div>

      {/* Collapsible Right Agent Chat Drawer (340px PR#1 .panel) */}
      <Show when={ideChatDrawerOpen()}>
        <aside
          data-testid="ide-chat-sidebar"
          class="panel w-[340px] shrink-0"
        >
          <div class="panel__header">
            <span class="text-[13px] font-semibold text-[var(--text-1)]">
              {bi('Agent Chat', 'Trò chuyện Agent')}
            </span>
            <button
              type="button"
              class="btn--ghost btn--icon btn--sm"
              title={bi('Hide Agent Chat drawer', 'Ẩn khung Agent Chat')}
              onClick={() => setIdeChatDrawerOpen(false)}
            >
              <X class="w-3.5 h-3.5" />
            </button>
          </div>
          <Transcript />
          <Composer compact />
        </aside>
      </Show>
    </div>
  );
}
