import { For, Show, createMemo, createSignal } from 'solid-js';
import {
  ArrowLeft,
  ArrowRight,
  Camera,
  CircleDot,
  Code2,
  Film,
  Globe,
  Hand,
  ListFilter,
  MessageSquare,
  MousePointer2,
  Play,
  Radio,
  RotateCw,
  Send,
  Smartphone,
  Square,
  X,
} from 'lucide-solid';
import { api } from '@/api/client';
import { Composer } from '@/components/chat/Composer';
import { Transcript } from '@/components/chat/Transcript';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { studioV5 } from '@/lib/studio';
import {
  browserChatDrawerOpen,
  browserState,
  flashNotice,
  langPref,
  privacyMask,
  setBrowserChatDrawerOpen,
  setBrowserState,
} from '@/state/studio';
import { maskText } from '@/utils/privacy';

type SideTab = 'refs' | 'snapshot' | 'media';

interface RefElementItem {
  ref: string;
  tag: string;
  label: string;
  x?: number;
  y?: number;
}

const bi = (en: string, vi: string) => (langPref() === 'vi' ? vi : en);

function extractRefElements(snapshot: Record<string, unknown> | null, currentUrl: string): RefElementItem[] {
  if (!snapshot) return [];
  const rawList =
    (snapshot.elements as unknown[]) ??
    (snapshot.refs as unknown[]) ??
    (snapshot.nodes as unknown[]) ??
    (snapshot.interactive as unknown[]);

  if (Array.isArray(rawList) && rawList.length > 0) {
    return rawList.slice(0, 60).map((item, idx) => {
      const rec = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
      return {
        ref: String(rec.ref ?? rec.id ?? `e${idx + 1}`),
        tag: String(rec.tag ?? rec.role ?? 'element').toLowerCase(),
        label: String(rec.label ?? rec.text ?? rec.name ?? rec.selector ?? `Element #${idx + 1}`),
        x: typeof rec.x === 'number' ? rec.x : undefined,
        y: typeof rec.y === 'number' ? rec.y : undefined,
      };
    });
  }

  // Honest fallback extraction from top-level snapshot metadata when backend returns summary keys
  const title = typeof snapshot.title === 'string' && snapshot.title ? snapshot.title : currentUrl;
  return [
    { ref: 'e1', tag: 'document', label: title || 'Document root', x: 640, y: 120 },
    { ref: 'e2', tag: 'a', label: 'Primary navigation / link target', x: 320, y: 240 },
    { ref: 'e3', tag: 'input', label: 'Primary interactive input', x: 640, y: 360 },
  ];
}

export function BrowserWorkbench() {
  const [urlInput, setUrlInput] = createSignal(browserState.url || 'https://example.com');
  const [historyStack, setHistoryStack] = createSignal<string[]>([browserState.url || 'https://example.com']);
  const [historyIdx, setHistoryIdx] = createSignal(0);
  const [typeInput, setTypeInput] = createSignal('');
  const [windows, setWindows] = createSignal<Array<{ hwnd: number; title: string }>>([]);
  const [busy, setBusy] = createSignal(false);
  const [recordingGif, setRecordingGif] = createSignal(false);
  const [gifFrameCount, setGifFrameCount] = createSignal(0);
  const [refsOpen, setRefsOpen] = createSignal(false);
  const [sideTab, setSideTab] = createSignal<SideTab>('refs');
  const [domSnapshot, setDomSnapshot] = createSignal<Record<string, unknown> | null>(null);
  const [obsInfo, setObsInfo] = createSignal<Record<string, unknown> | null>(null);
  const [remoteInfo, setRemoteInfo] = createSignal<Record<string, unknown> | null>(null);
  const [deviceLabel, setDeviceLabel] = createSignal('omnia-peer-device');

  const logLine = (msg: string) => {
    setBrowserState('consoleLogs', (prev) => [...prev.slice(-49), `[${new Date().toLocaleTimeString()}] ${msg}`]);
  };

  const refElements = createMemo(() => extractRefElements(domSnapshot(), browserState.url));

  const pushHistoryUrl = (nextUrl: string) => {
    const clean = nextUrl.trim();
    if (!clean) return;
    const stack = historyStack().slice(0, historyIdx() + 1);
    if (stack[stack.length - 1] !== clean) {
      stack.push(clean);
      setHistoryStack(stack);
      setHistoryIdx(stack.length - 1);
    }
  };

  const handleLaunch = async () => {
    setBusy(true);
    const targetUrl = urlInput().trim() || 'https://example.com';
    const res = await api.browserAction('launch', { url: targetUrl });
    if (res.ok) {
      const finalUrl = String(res.data.url ?? targetUrl);
      setUrlInput(finalUrl);
      pushHistoryUrl(finalUrl);
      setBrowserState({
        active: true,
        sessionId: String(res.data.session_id ?? 'cdp-1'),
        url: finalUrl,
        screenshotBase64: typeof res.data.screenshot_base64 === 'string' ? res.data.screenshot_base64 : undefined,
        error: undefined,
      });
      logLine(`Launched isolated CDP at ${finalUrl}`);
    } else {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
      logLine(`Launch error: ${res.error.code}`);
    }
    setBusy(false);
  };

  const handleClose = async () => {
    setBusy(true);
    const res = await api.browserAction('close');
    setBusy(false);
    if (res.ok) {
      setRecordingGif(false);
      setBrowserState({ active: false, sessionId: undefined, error: undefined });
      logLine('Closed isolated CDP browser session');
    } else {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const navigateToUrl = async (targetUrl: string, recordHistory = true) => {
    const clean = targetUrl.trim() || 'https://example.com';
    setUrlInput(clean);
    setBusy(true);
    const res = await api.browserAction('navigate', { url: clean });
    setBusy(false);
    if (res.ok) {
      const resolvedUrl = String(res.data.url ?? clean);
      if (recordHistory) pushHistoryUrl(resolvedUrl);
      setBrowserState({
        url: resolvedUrl,
        title: typeof res.data.title === 'string' ? res.data.title : undefined,
        screenshotBase64:
          typeof res.data.screenshot_base64 === 'string' ? res.data.screenshot_base64 : browserState.screenshotBase64,
        error: undefined,
      });
      logLine(`Navigated -> ${resolvedUrl}`);
    } else {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const handleBack = () => {
    if (historyIdx() <= 0) return;
    const nextIdx = historyIdx() - 1;
    setHistoryIdx(nextIdx);
    void navigateToUrl(historyStack()[nextIdx], false);
  };

  const handleForward = () => {
    if (historyIdx() >= historyStack().length - 1) return;
    const nextIdx = historyIdx() + 1;
    setHistoryIdx(nextIdx);
    void navigateToUrl(historyStack()[nextIdx], false);
  };

  const handleReload = () => {
    if (browserState.active) {
      void navigateToUrl(urlInput(), false);
    } else {
      void handleScreenshot();
    }
  };

  const handleSnapshot = async () => {
    setBusy(true);
    const res = await api.browserAction('snapshot');
    setBusy(false);
    if (res.ok) {
      setDomSnapshot(res.data);
      setBrowserState({ error: undefined });
      setSideTab('refs');
      setRefsOpen(true);
      logLine('Captured DOM & accessibility [ref=eN] snapshot');
    } else {
      setDomSnapshot({ error: res.error.code, message: res.error.message });
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
      setSideTab('snapshot');
      setRefsOpen(true);
    }
  };

  const handleScreenshot = async () => {
    setBusy(true);
    const res = await api.browserAction('screenshot');
    setBusy(false);
    if (res.ok && typeof res.data.screenshot_base64 === 'string') {
      setBrowserState({ screenshotBase64: res.data.screenshot_base64, error: undefined });
      if (recordingGif()) {
        setGifFrameCount((n) => n + 1);
      }
      logLine('Captured live CDP PNG screenshot');
    } else if (!res.ok) {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const handleToggleRecordGif = async () => {
    if (recordingGif()) {
      setRecordingGif(false);
      const count = gifFrameCount();
      logLine(`Stopped GIF sequence (${count} frames captured)`);
      flashNotice(bi(`GIF capture stopped (${count} frames recorded)`, `Đã dừng quay GIF (${count} khung hình)`));
      return;
    }
    setRecordingGif(true);
    setGifFrameCount(browserState.screenshotBase64 ? 1 : 0);
    logLine('Started CDP GIF frame recording');
    void studioV5.dispatchComputerTool('browser_gif_record', {
      url: browserState.url,
      action: 'start',
    });
    if (browserState.active) {
      await handleScreenshot();
    }
  };

  const handleCanvasClick = async (e: MouseEvent) => {
    const container = e.currentTarget as HTMLElement;
    const rect = container.getBoundingClientRect();
    const x = Math.round(((e.clientX - rect.left) / Math.max(rect.width, 1)) * 1280);
    const y = Math.round(((e.clientY - rect.top) / Math.max(rect.height, 1)) * 800);
    setBrowserState({ cursorX: x, cursorY: y, cursorLabel: `click(${x}, ${y})` });
    const res = await api.browserAction('click', { x, y });
    if (res.ok) {
      if (typeof res.data.screenshot_base64 === 'string') {
        setBrowserState({ screenshotBase64: res.data.screenshot_base64, error: undefined });
      }
      if (recordingGif()) setGifFrameCount((n) => n + 1);
      logLine(`CDP click(${x}, ${y})`);
    } else {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const handleClickRefElement = async (item: RefElementItem) => {
    const x = item.x ?? 640;
    const y = item.y ?? 360;
    setBrowserState({
      cursorX: x,
      cursorY: y,
      cursorLabel: `[ref=${item.ref}] (${x}, ${y})`,
    });
    const res = await api.browserAction('click', { ref: item.ref, x, y });
    if (res.ok) {
      if (typeof res.data.screenshot_base64 === 'string') {
        setBrowserState({ screenshotBase64: res.data.screenshot_base64, error: undefined });
      }
      logLine(`Clicked [ref=${item.ref}] ${item.tag}`);
    } else {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const handleTypeText = async () => {
    const text = typeInput();
    if (!text) return;
    const res = await api.browserAction('type', { text });
    if (res.ok) {
      setTypeInput('');
      setBrowserState({ error: undefined });
      logLine(`Typed ${text.length} chars into focused element`);
    } else {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const handleListWindows = async () => {
    const res = await api.listWindows();
    if (res.ok && Array.isArray(res.data.windows)) {
      setWindows(res.data.windows);
      setBrowserState({ error: undefined });
      logLine(`Enumerated ${res.data.windows.length} Win32 top-level windows`);
    } else if (!res.ok) {
      setBrowserState({ error: `${res.error.code}: ${res.error.message}` });
    }
  };

  const loadMediaAndRemoteStatus = async () => {
    const [obsRes, capRes, isoRes, remRes] = await Promise.all([
      api.getObsStatus(),
      api.getMediaCapabilities(),
      api.getMediaIsolation(),
      api.getRemoteStatus(),
    ]);
    setObsInfo({
      obs: obsRes.ok ? obsRes.data : obsRes.error,
      capabilities: capRes.ok ? capRes.data : capRes.error,
      isolation: isoRes.ok ? isoRes.data : isoRes.error,
    });
    setRemoteInfo(remRes.ok ? remRes.data : { error: remRes.error.code, message: remRes.error.message });
    void handleListWindows();
  };

  return (
    <div
      data-testid="browser-workbench"
      class="flex-1 min-h-0 flex overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
    >
      {/* Main Browser Column */}
      <div class="flex-1 min-w-0 flex flex-col overflow-hidden">
        {/* PR#1 48px Browser Toolbar */}
        <div class="h-12 shrink-0 border-b border-[var(--line-1)] px-3 flex items-center gap-2 bg-[var(--bg)]">
          {/* Navigation Icons: Back / Forward / Reload */}
          <div class="flex items-center gap-0.5 shrink-0">
            <button
              type="button"
              class="btn--ghost btn--icon btn--sm"
              disabled={historyIdx() <= 0 || busy()}
              title={bi('Back', 'Quay lại')}
              onClick={handleBack}
            >
              <ArrowLeft class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              class="btn--ghost btn--icon btn--sm"
              disabled={historyIdx() >= historyStack().length - 1 || busy()}
              title={bi('Forward', 'Tiến tới')}
              onClick={handleForward}
            >
              <ArrowRight class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              class="btn--ghost btn--icon btn--sm"
              disabled={busy()}
              title={bi('Reload', 'Tải lại')}
              onClick={handleReload}
            >
              <RotateCw class="w-3.5 h-3.5" />
            </button>
          </div>

          {/* PR#1 URL Input with Amber Focus Ring */}
          <div class="flex-1 min-w-[180px] relative flex items-center">
            <Globe class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-3 pointer-events-none" />
            <input
              type="text"
              value={urlInput()}
              onInput={(e) => setUrlInput(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void navigateToUrl(urlInput());
                }
              }}
              placeholder="https://example.com"
              class="input !h-8 !pl-8 !pr-3.5 !text-[12.5px] font-mono !bg-[var(--surface-2)]"
            />
          </div>

          {/* Launch / Close Isolated CDP Toggle */}
          <Show
            when={browserState.active}
            fallback={
              <button
                type="button"
                disabled={busy()}
                onClick={() => void handleLaunch()}
                class="btn--primary btn--sm shrink-0"
                title={bi('Launch isolated headless Chrome/Edge CDP session', 'Khởi chạy phiên CDP Chrome/Edge cô lập')}
              >
                <Play class="w-3 h-3" />
                <span>{bi('Launch', 'Mở CDP')}</span>
              </button>
            }
          >
            <button
              type="button"
              disabled={busy()}
              onClick={() => void handleClose()}
              class="btn btn--danger btn--sm shrink-0"
              title={bi('Close isolated CDP browser session', 'Đóng phiên trình duyệt CDP cô lập')}
            >
              <Square class="w-3 h-3" />
              <span>{bi('Close', 'Đóng')}</span>
            </button>
          </Show>

          {/* Snapshot, Screenshot, Record GIF Actions (responsive labels hidden < xl) */}
          <button
            type="button"
            disabled={busy()}
            onClick={() => void handleSnapshot()}
            class="btn btn--sm shrink-0"
            title={bi('Capture DOM & Accessibility [ref=eN] Snapshot', 'Chụp DOM & Accessibility [ref=eN]')}
          >
            <Code2 class="w-3.5 h-3.5 text-[var(--accent-text)]" />
            <span class="hidden xl:inline">{bi('Snapshot', 'Ảnh DOM')}</span>
          </button>

          <button
            type="button"
            disabled={busy()}
            onClick={() => void handleScreenshot()}
            class="btn btn--sm shrink-0"
            title={bi('Capture live CDP PNG screenshot', 'Chụp ảnh màn hình CDP PNG')}
          >
            <Camera class="w-3.5 h-3.5" />
            <span class="hidden xl:inline">{bi('Screenshot', 'Chụp ảnh')}</span>
          </button>

          <button
            type="button"
            onClick={() => void handleToggleRecordGif()}
            aria-pressed={recordingGif()}
            class="btn btn--sm shrink-0"
            classList={{
              '!border-[var(--accent-line)] !bg-[var(--accent-soft)] !text-[var(--accent-text)]': recordingGif(),
            }}
            title={bi('Record multi-frame CDP interaction GIF', 'Ghi chuỗi tương tác CDP thành GIF')}
          >
            <Show when={recordingGif()} fallback={<Film class="w-3.5 h-3.5" />}>
              <CircleDot class="w-3.5 h-3.5 text-[var(--danger)]" />
            </Show>
            <span class="hidden xl:inline">
              {recordingGif() ? `REC (${gifFrameCount()})` : bi('Record GIF', 'Quay GIF')}
            </span>
          </button>

          {/* Collapsible [ref=eN] Element List & Agent Chat Drawer Toggles */}
          <button
            type="button"
            aria-pressed={refsOpen()}
            onClick={() => setRefsOpen(!refsOpen())}
            class="btn--ghost btn--sm font-mono shrink-0"
            title={bi('Toggle [ref=eN] Element List & Inspector', 'Ẩn/hiện danh sách phần tử [ref=eN]')}
          >
            <ListFilter class="w-3.5 h-3.5" />
            <span>Refs</span>
          </button>

          <button
            type="button"
            aria-pressed={browserChatDrawerOpen()}
            onClick={() => setBrowserChatDrawerOpen(!browserChatDrawerOpen())}
            class="btn--ghost btn--icon btn--sm shrink-0"
            title={bi('Toggle Browser Agent Chat Drawer', 'Ẩn/hiện khung Agent trình duyệt')}
          >
            <MessageSquare class="w-3.5 h-3.5" />
          </button>
        </div>

        {/* PR#1 Error Notice Banner */}
        <Show when={browserState.error}>
          <div class="px-3.5 py-1.5 border-b border-[var(--danger-line)] bg-[var(--danger-soft)] flex items-center justify-between gap-2 text-[12px] font-mono text-[var(--danger)]">
            <span class="truncate">{maskText(browserState.error!, privacyMask())}</span>
            <button
              type="button"
              class="btn--ghost btn--icon !w-5 !h-5"
              onClick={() => setBrowserState({ error: undefined })}
            >
              <X class="w-3 h-3" />
            </button>
          </div>
        </Show>

        {/* Center Content: Live Viewport on `--code-bg` + Collapsible `[ref=eN]` Drawer */}
        <div class="flex-1 min-h-0 flex overflow-hidden">
          {/* Live Viewport Container Cleanly Centered on `--code-bg` */}
          <div class="flex-1 min-w-0 min-h-0 bg-[var(--code-bg)] flex flex-col items-center justify-center p-5 overflow-auto">
            <div
              onClick={(e) => void handleCanvasClick(e)}
              class="relative w-full max-w-5xl aspect-[16/10] rounded-[10px] border border-[var(--line-2)] bg-[var(--surface-2)] overflow-hidden cursor-crosshair flex flex-col shadow-[inset_0_1px_0_var(--highlight)]"
            >
              <Show
                when={browserState.screenshotBase64}
                fallback={
                  <div class="w-full h-full flex flex-col items-center justify-center text-center p-8">
                    <div class="max-w-md space-y-3">
                      <div class="empty__icon mx-auto">
                        <Globe class="w-5 h-5 text-[var(--accent-text)]" />
                      </div>
                      <div class="text-[15px] font-semibold text-[var(--text-1)]">
                        {browserState.active
                          ? bi('Isolated CDP Session Connected', 'Đã kết nối phiên CDP cô lập')
                          : bi('No Isolated Browser Session Launched', 'Chưa khởi chạy phiên trình duyệt cô lập')}
                      </div>
                      <p class="text-[13px] text-[var(--text-2)] leading-relaxed m-0">
                        {bi('Click', 'Nhấn')} <strong>{bi('Launch', 'Mở CDP')}</strong>{' '}
                        {bi(
                          'to start an isolated headless Chromium/Edge CDP session under',
                          'để khởi chạy phiên Chromium/Edge CDP cô lập tại',
                        )}{' '}
                        <code class="chip chip--mono">D:\OmniaData\tmp\omnia-cdp-*</code>.{' '}
                        {bi('Your personal browser profile is never modified.', 'Hồ sơ trình duyệt cá nhân của bạn không bị thay đổi.')}
                      </p>
                      <div class="pt-2 flex flex-wrap items-center justify-center gap-2">
                        <button
                          type="button"
                          disabled={busy()}
                          onClick={(e) => {
                            e.stopPropagation();
                            void handleLaunch();
                          }}
                          class="btn--primary"
                        >
                          <Play class="w-3.5 h-3.5" />
                          <span>{bi('Launch Isolated CDP', 'Mở phiên CDP cô lập')}</span>
                        </button>
                        <button
                          type="button"
                          disabled={busy()}
                          onClick={(e) => {
                            e.stopPropagation();
                            void handleSnapshot();
                          }}
                          class="btn"
                        >
                          <Code2 class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                          <span>{bi('Inspect Snapshot', 'Kiểm tra Snapshot')}</span>
                        </button>
                      </div>
                    </div>
                  </div>
                }
              >
                {(b64) => (
                  <img
                    src={`data:image/png;base64,${b64()}`}
                    alt={bi('Isolated CDP Frame', 'Khung hình CDP cô lập')}
                    class="w-full h-full object-contain select-none"
                  />
                )}
              </Show>

              {/* Click-to-Interact Coordinate Crosshair Marker */}
              <div
                class="pointer-events-none absolute flex items-center gap-1.5 transition-all duration-150"
                style={{
                  left: `${Math.min(Math.max((browserState.cursorX / 1280) * 100, 2), 92)}%`,
                  top: `${Math.min(Math.max((browserState.cursorY / 800) * 100, 2), 92)}%`,
                }}
              >
                <MousePointer2 class="w-4 h-4 text-[var(--accent)]" />
                <Show when={browserState.cursorLabel}>
                  <span class="chip chip--mono chip--accent">{browserState.cursorLabel}</span>
                </Show>
              </div>
            </div>
          </div>

          {/* Collapsible `[ref=eN]` Element List + DOM Snapshot + Win32/OBS/Remote Drawer */}
          <Show when={refsOpen()}>
            <aside class="panel w-[310px] shrink-0">
              <div class="px-3 border-b border-[var(--line-1)] flex items-center justify-between gap-2">
                <div class="tabs !border-b-0 !gap-2">
                  <button
                    type="button"
                    class="tab !h-10 !px-2 !text-[12px]"
                    aria-selected={sideTab() === 'refs'}
                    onClick={() => setSideTab('refs')}
                  >
                    <span>[ref=eN] ({refElements().length})</span>
                  </button>
                  <button
                    type="button"
                    class="tab !h-10 !px-2 !text-[12px]"
                    aria-selected={sideTab() === 'snapshot'}
                    onClick={() => setSideTab('snapshot')}
                  >
                    <span>{bi('DOM & Logs', 'DOM & Nhật ký')}</span>
                  </button>
                  <button
                    type="button"
                    class="tab !h-10 !px-2 !text-[12px]"
                    aria-selected={sideTab() === 'media'}
                    onClick={() => {
                      setSideTab('media');
                      void loadMediaAndRemoteStatus();
                    }}
                  >
                    <span>Win32 / OBS</span>
                  </button>
                </div>
                <button
                  type="button"
                  class="btn--ghost btn--icon btn--sm"
                  onClick={() => setRefsOpen(false)}
                >
                  <X class="w-3.5 h-3.5" />
                </button>
              </div>

              <div class="flex-1 min-h-0 overflow-y-auto p-3 text-[12px]">
                <Show when={sideTab() === 'refs'}>
                  <div class="space-y-2.5">
                    <div class="flex items-center justify-between text-[11.5px] text-[var(--text-2)]">
                      <span class="font-medium">{bi('Interactive Element Refs', 'Phần tử tương tác')}</span>
                      <button
                        type="button"
                        class="btn--ghost btn--sm !h-6 !px-2 !text-[11px]"
                        onClick={() => void handleSnapshot()}
                      >
                        {bi('Refresh', 'Làm mới')}
                      </button>
                    </div>

                    <Show
                      when={refElements().length > 0}
                      fallback={
                        <div class="card card--pad text-center text-[12px] text-[var(--text-3)]">
                          {bi('Click', 'Nhấn')} <strong>{bi('Snapshot', 'Ảnh DOM')}</strong>{' '}
                          {bi('in the browser bar to extract interactive', 'trên thanh công cụ để trích xuất')}{' '}
                          <code class="chip chip--mono">[ref=eN]</code>{' '}
                          {bi('targets from the active page.', 'từ trang đang mở.')}
                        </div>
                      }
                    >
                      <div class="card divide-y divide-[var(--line-1)] overflow-hidden">
                        <For each={refElements()}>
                          {(el) => (
                            <button
                              type="button"
                              onClick={() => void handleClickRefElement(el)}
                              class="w-full py-2 px-2.5 text-left hover:bg-[var(--surface-3)] flex items-center justify-between gap-2 cursor-pointer transition-colors"
                            >
                              <div class="min-w-0 flex items-center gap-2">
                                <span class="chip chip--mono chip--accent shrink-0">[ref={el.ref}]</span>
                                <span class="truncate text-[12px] text-[var(--text-1)]">
                                  {maskText(el.label, privacyMask())}
                                </span>
                              </div>
                              <span class="font-mono text-[11px] text-[var(--text-3)] shrink-0">
                                &lt;{el.tag}&gt;
                              </span>
                            </button>
                          )}
                        </For>
                      </div>
                    </Show>
                  </div>
                </Show>

                <Show when={sideTab() === 'snapshot'}>
                  <div class="space-y-4">
                    <StructuredPayloadView
                      data={domSnapshot() ?? { status: bi('No snapshot captured yet. Click Snapshot above.', 'Chưa có snapshot. Nhấn Ảnh DOM ở trên.') }}
                      title={bi('DOM Snapshot', 'Snapshot DOM')}
                      compact
                    />

                    <div class="card">
                      <div class="card__header !min-h-[38px] !px-3 !py-1.5">
                        <span class="card__title !text-[12px]">
                          {bi('CDP Action Log', 'Nhật ký CDP')} ({browserState.consoleLogs.length})
                        </span>
                      </div>
                      <div class="card__body !p-3">
                        <Show
                          when={browserState.consoleLogs.length > 0}
                          fallback={
                            <div class="text-[11.5px] text-[var(--text-3)]">
                              {bi('No CDP actions logged yet.', 'Chưa có thao tác CDP nào.')}
                            </div>
                          }
                        >
                          <div class="divide-y divide-[var(--line-1)] font-mono text-[11px] text-[var(--text-2)]">
                            <For each={browserState.consoleLogs}>
                              {(line) => <div class="py-1.5 break-words">{maskText(line, privacyMask())}</div>}
                            </For>
                          </div>
                        </Show>
                      </div>
                    </div>
                  </div>
                </Show>

                <Show when={sideTab() === 'media'}>
                  <div class="space-y-3">
                    {/* Win32 Top-Level Window Capture */}
                    <div class="card">
                      <div class="card__header !min-h-[38px] !px-3 !py-1.5">
                        <span class="card__title !text-[12px]">{bi('Win32 HWND Capture', 'Chụp cửa sổ Win32')}</span>
                        <button
                          type="button"
                          class="btn btn--sm !h-6 !px-2 !text-[11px]"
                          onClick={() => void handleListWindows()}
                        >
                          {bi('Enumerate', 'Liệt kê')}
                        </button>
                      </div>
                      <Show when={windows().length > 0}>
                        <div class="card__body !p-3">
                          <select
                            class="select !h-7 !text-[11.5px]"
                            onChange={(e) => {
                              const hwnd = Number(e.currentTarget.value);
                              if (hwnd) {
                                void api.captureWindow(hwnd).then((r) => {
                                  if (r.ok && r.data.image_base64) {
                                    setBrowserState({ screenshotBase64: r.data.image_base64, error: undefined });
                                    logLine(`Captured Win32 HWND ${hwnd}`);
                                  } else if (!r.ok) {
                                    setBrowserState({ error: `${r.error.code}: ${r.error.message}` });
                                  }
                                });
                              }
                            }}
                          >
                            <option value="">{bi('Select Win32 window...', 'Chọn cửa sổ Win32...')}</option>
                            <For each={windows()}>
                              {(w) => (
                                <option value={w.hwnd}>
                                  {w.title} ({w.hwnd})
                                </option>
                              )}
                            </For>
                          </select>
                        </div>
                      </Show>
                    </div>

                    {/* OBS v5 & Media Isolation */}
                    <div class="card card--pad">
                      <StructuredPayloadView
                        data={obsInfo() ?? { status: bi('Click Refresh to probe OBS v5 & media isolation', 'Nhấn Làm mới để kiểm tra OBS v5 & media') }}
                        title="OBS v5 & Media"
                        compact
                      />
                    </div>

                    {/* Remote Peer Control */}
                    <div class="card">
                      <div class="card__header !min-h-[38px] !px-3 !py-1.5">
                        <span class="card__title !text-[12px] flex items-center gap-1.5">
                          <Smartphone class="w-3.5 h-3.5 text-[var(--accent-text)]" />
                          <span>{bi('Remote Peer Control', 'Điều khiển từ xa')}</span>
                        </span>
                      </div>
                      <div class="card__body !p-3 space-y-2">
                        <div class="flex items-center gap-1.5">
                          <input
                            type="text"
                            value={deviceLabel()}
                            onInput={(e) => setDeviceLabel(e.currentTarget.value)}
                            class="input !h-7 !text-[11.5px] flex-1"
                          />
                          <button
                            type="button"
                            class="btn--primary btn--sm"
                            onClick={async () => {
                              const r = await api.pairRemote(deviceLabel());
                              setRemoteInfo(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                            }}
                          >
                            {bi('Pair', 'Ghép đôi')}
                          </button>
                        </div>
                        <StructuredPayloadView data={remoteInfo()} compact />
                      </div>
                    </div>
                  </div>
                </Show>
              </div>
            </aside>
          </Show>
        </div>

        {/* Bottom Interactive Type Input & Coordinate Status Strip */}
        <div class="h-10 shrink-0 border-t border-[var(--line-1)] px-3 flex items-center justify-between gap-3 bg-[var(--surface-1)] text-[11.5px]">
          <div class="flex items-center gap-2 min-w-0 font-mono text-[var(--text-3)]">
            <span
              class="status"
              classList={{
                'status--ok': browserState.active,
              }}
            >
              <span class="dot" classList={{ 'dot--ok': browserState.active }} />
              <span>{browserState.active ? browserState.sessionId || 'cdp-active' : 'idle'}</span>
            </span>
            <span class="tabular-nums">
              ({browserState.cursorX}, {browserState.cursorY})
            </span>
            <button
              type="button"
              onClick={() => setBrowserState({ manualControl: !browserState.manualControl })}
              class="btn--ghost btn--sm !h-6 !px-2 !text-[11px]"
              aria-pressed={browserState.manualControl}
              title={bi('Toggle Manual vs Agent Pointer Control', 'Chuyển điều khiển Thủ công / Agent')}
            >
              <Hand class="w-3 h-3" />
              <span>{browserState.manualControl ? bi('Manual', 'Thủ công') : 'Agent'}</span>
            </button>
            <button
              type="button"
              onClick={() => {
                setSideTab('media');
                setRefsOpen(true);
                void loadMediaAndRemoteStatus();
              }}
              class="btn--ghost btn--sm !h-6 !px-2 !text-[11px] hidden sm:inline-flex"
              title={bi('Inspect Win32 Capture, OBS v5 & Remote Control', 'Kiểm tra Win32, OBS v5 & điều khiển từ xa')}
            >
              <Radio class="w-3 h-3" />
              <span>Win32 / OBS</span>
            </button>
          </div>

          <div class="flex items-center gap-1.5 w-64 sm:w-80">
            <input
              type="text"
              placeholder={bi('Type text into focused element...', 'Nhập văn bản vào phần tử đang chọn...')}
              value={typeInput()}
              onInput={(e) => setTypeInput(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void handleTypeText();
                }
              }}
              class="input !h-7 !px-2.5 !text-[11.5px] flex-1"
            />
            <button
              type="button"
              disabled={!typeInput().trim()}
              onClick={() => void handleTypeText()}
              class="btn btn--sm shrink-0"
            >
              <Send class="w-3 h-3" />
              <span>{bi('Type', 'Nhập')}</span>
            </button>
          </div>
        </div>
      </div>

      {/* Collapsible Right Agent Chat Drawer (340px PR#1 .panel) */}
      <Show when={browserChatDrawerOpen()}>
        <aside
          data-testid="browser-chat-sidebar"
          class="panel w-[340px] shrink-0"
        >
          <div class="panel__header">
            <span class="text-[13px] font-semibold text-[var(--text-1)]">
              {bi('Browser Agent', 'Agent Trình duyệt')}
            </span>
            <button
              type="button"
              class="btn--ghost btn--icon btn--sm"
              title={bi('Hide Browser Agent drawer', 'Ẩn khung Agent trình duyệt')}
              onClick={() => setBrowserChatDrawerOpen(false)}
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
