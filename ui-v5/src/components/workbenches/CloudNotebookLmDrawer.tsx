import { For, Show, createEffect, createMemo, createSignal, onCleanup } from 'solid-js';
import {
  AlertTriangle,
  Check,
  Cloud,
  CloudOff,
  Download,
  ExternalLink,
  Globe,
  HardDrive,
  KeyRound,
  Layers,
  Lock,
  Plus,
  RefreshCw,
  Search,
  Send,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Upload,
  X,
} from 'lucide-solid';
import {
  api,
  type NotebookLmAskResponse,
  type NotebookLmAuthDoctorLane,
  type NotebookLmAuthDoctorResponse,
  type NotebookLmAuthLoginResponse,
  type NotebookLmRegistryEntry,
  type NotebookLmResearchImportResponse,
  type NotebookLmResearchSource,
  type NotebookLmResearchStatusResponse,
  type NotebookLmStatus,
  type NotebookLmStudioCreateResponse,
  type NotebookLmSyncPullResponse,
  type NotebookLmSyncPushResponse,
} from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { langPref } from '@/i18n';
import { flashNotice, privacyMask } from '@/state/studio';
import { handleRichMarkdownClick, renderRichMarkdown } from '@/utils/markdown';
import { maskText } from '@/utils/privacy';

export type CloudDrawerTab = 'sync' | 'research' | 'studio' | 'auth';

interface NormalizedQuota {
  fiveHourRemaining: number | null;
  fiveHourLimit: number | null;
  fiveHourResetAt: string;
  weeklyRemaining: number | null;
  weeklyLimit: number | null;
  weeklyResetAt: string;
  tier: string;
}

interface NormalizedBreaker {
  open: boolean;
  state: string;
  failures: number;
  retryAfterSec: number | null;
  lastError: string;
}

interface NormalizedProfile {
  slug: string;
  label: string;
  authenticated?: boolean;
}

interface PendingStudioAction {
  mode: 'create' | 'slide_revise';
  notebookId: string;
  kind: string;
  kindLabel: string;
  options: Record<string, unknown>;
}

interface SlideRevisionRow {
  id: number;
  slideIndex: number;
  instruction: string;
}

export const REMOTE_STUDIO_TYPES = [
  { kind: 'audio_overview', label: 'Audio Overview', desc: '2-host podcast (Deep Dive, Brief, Critique, Debate)' },
  { kind: 'video_overview', label: 'Video Overview', desc: 'Explainer, Brief, Cinematic, or Short visual video' },
  { kind: 'report', label: 'Report', desc: 'Briefing Doc, Study Guide, Blog Post, or Custom' },
  { kind: 'interactive_report', label: 'Interactive Report', desc: 'Browsable report with embedded Studio elements' },
  { kind: 'mind_map', label: 'Mind Map', desc: 'Interactive hierarchical topic graph' },
  { kind: 'flashcards', label: 'Flashcards', desc: 'Spaced-repetition study deck' },
  { kind: 'quiz', label: 'Quiz', desc: 'Graded multiple-choice assessment' },
  { kind: 'slide_deck', label: 'Slide Deck', desc: 'Detailed or presenter slides (PDF & PPTX)' },
  { kind: 'infographic', label: 'Infographic', desc: 'Visual summary with layout & style control' },
  { kind: 'data_table', label: 'Data Table', desc: 'Structured comparative dataset' },
  { kind: 'data_table_xlsx', label: 'Data Table XLSX', desc: 'Spreadsheet-ready export table' },
] as const;

const CANONICAL_DOCTOR_LANES = [
  { name: 'saved_http', label: 'Lane 1 · Saved HTTP', desc: 'Encrypted saved cookies replayed over direct HTTP transport' },
  { name: 'post_rotate_http', label: 'Lane 2 · Post-Rotate HTTP', desc: 'HTTP replay after af.httprm session cookie rotation' },
  { name: 'fresh_cdp_http', label: 'Lane 3 · Fresh CDP -> HTTP', desc: 'Fresh loopback CDP cookie extraction replayed via native HTTP' },
  { name: 'inpage_cdp_fetch', label: 'Lane 4 · In-Page CDP Fetch', desc: 'Authenticated fetch() inside browser page (DBSC-safe)' },
] as const;

function isImeComposing(e: KeyboardEvent): boolean {
  return Boolean(e.isComposing || e.keyCode === 229);
}

function toOptionalNum(v: unknown): number | null {
  if (typeof v === 'number' && Number.isFinite(v)) return v;
  if (typeof v === 'string' && v.trim() !== '') {
    const n = Number(v);
    if (Number.isFinite(n)) return n;
  }
  return null;
}

export function normalizeCloudQuota(status: NotebookLmStatus | null): NormalizedQuota {
  const q = status?.quota ?? null;
  return {
    fiveHourRemaining: toOptionalNum(q?.fiveHourRemaining ?? q?.five_hour_remaining),
    fiveHourLimit: toOptionalNum(q?.fiveHourLimit ?? q?.five_hour_limit),
    fiveHourResetAt: String(q?.fiveHourResetAt ?? q?.five_hour_reset_at ?? ''),
    weeklyRemaining: toOptionalNum(q?.weeklyRemaining ?? q?.weekly_remaining),
    weeklyLimit: toOptionalNum(q?.weeklyLimit ?? q?.weekly_limit),
    weeklyResetAt: String(q?.weeklyResetAt ?? q?.weekly_reset_at ?? ''),
    tier: String(q?.tier ?? ''),
  };
}

export function normalizeCircuitBreaker(status: NotebookLmStatus | null): NormalizedBreaker {
  const raw = status?.circuitBreaker ?? status?.circuit_breaker;
  if (!raw) return { open: false, state: 'closed', failures: 0, retryAfterSec: null, lastError: '' };
  if (typeof raw === 'string') {
    const lower = raw.toLowerCase();
    return { open: lower === 'open' || lower === 'tripped', state: lower, failures: 0, retryAfterSec: null, lastError: '' };
  }
  const state = String(raw.state ?? (raw.open ? 'open' : 'closed')).toLowerCase();
  return {
    open: Boolean(raw.open || state === 'open' || state === 'tripped'),
    state,
    failures: Number(raw.failures ?? 0),
    retryAfterSec: toOptionalNum(raw.retryAfterSec ?? raw.retry_after_sec),
    lastError: String(raw.lastError ?? ''),
  };
}

function normalizeProfiles(status: NotebookLmStatus | null): NormalizedProfile[] {
  const out: NormalizedProfile[] = [];
  const seen = new Set<string>();
  const pushProfile = (slug: string, label?: string, authenticated?: boolean) => {
    const clean = slug.trim();
    if (!clean || seen.has(clean)) return;
    seen.add(clean);
    out.push({ slug: clean, label: label || clean, authenticated });
  };
  const active = String(status?.activeProfile ?? status?.active_profile ?? '').trim();
  if (Array.isArray(status?.profiles)) {
    for (const p of status.profiles) {
      if (typeof p === 'string') pushProfile(p);
      else if (p && typeof p === 'object') {
        const slug = String(p.slug ?? p.name ?? '').trim();
        const label = p.email ? `${slug} (${p.email})` : String(p.name ?? slug);
        pushProfile(slug, label, typeof p.authenticated === 'boolean' ? p.authenticated : undefined);
      }
    }
  }
  if (active) pushProfile(active);
  if (out.length === 0) pushProfile('default', 'default');
  return out;
}

function quotaPercent(remaining: number | null, limit: number | null, fallbackMax: number): number {
  if (remaining === null) return 0;
  const denom = limit && limit > 0 ? limit : Math.max(fallbackMax, remaining);
  if (denom <= 0) return 0;
  return Math.max(0, Math.min(100, Math.round((remaining / denom) * 100)));
}

function quotaToneVar(pct: number, hasValue: boolean): string {
  if (!hasValue) return 'var(--text-3)';
  if (pct <= 15) return 'var(--danger)';
  if (pct <= 40) return 'var(--warn)';
  return 'var(--ok)';
}

function quotaMeterClass(pct: number, hasValue: boolean): string {
  if (!hasValue) return 'meter__fill';
  if (pct <= 15) return 'meter__fill meter__fill--danger';
  if (pct <= 40) return 'meter__fill meter__fill--warn';
  return 'meter__fill meter__fill--accent';
}

function extractRemoteIdFromEntry(entry: NotebookLmRegistryEntry): string {
  const direct = String(entry.remoteId ?? entry.remote_id ?? '').trim();
  if (direct) return direct;
  const url = String(entry.url ?? '').trim();
  const m = url.match(/\/notebook\/([A-Za-z0-9_-]+)/);
  if (m) return m[1];
  return entry.id;
}

function isTerminalResearchStatus(status: string): boolean {
  const s = status.trim().toLowerCase();
  return s === 'completed' || s === 'done' || s === 'failed' || s === 'error' || s === 'cancelled';
}

function laneStatusClass(statusRaw: string): string {
  const s = statusRaw.trim().toLowerCase();
  if (['ok', 'pass', 'passed', 'healthy', 'success'].includes(s)) return 'status status--ok';
  if (['blocked', 'dbsc_blocked', 'auth_required', 'captcha_blocked'].includes(s)) return 'status status--warn';
  if (['fail', 'failed', 'error'].includes(s)) return 'status status--danger';
  return 'status';
}

function laneDotClass(statusRaw: string): string {
  const s = statusRaw.trim().toLowerCase();
  if (['ok', 'pass', 'passed', 'healthy', 'success'].includes(s)) return 'dot dot--ok';
  if (['blocked', 'dbsc_blocked', 'auth_required', 'captcha_blocked'].includes(s)) return 'dot dot--warn';
  if (['fail', 'failed', 'error'].includes(s)) return 'dot dot--danger';
  return 'dot';
}

function isSafeHttpUrl(raw: string): boolean {
  return /^https?:\/\/[^\s]+$/i.test(raw.trim());
}

export interface CloudNotebookLmPillProps {
  status: NotebookLmStatus | null;
  loading: boolean;
  drawerOpen: boolean;
  onOpenDrawer: (initialTab?: CloudDrawerTab) => void;
  onRefreshStatus: () => void;
}

export function CloudNotebookLmPill(props: CloudNotebookLmPillProps) {
  const vi = () => langPref() === 'vi';
  const quota = createMemo(() => normalizeCloudQuota(props.status));
  const breaker = createMemo(() => normalizeCircuitBreaker(props.status));
  const isAuthed = createMemo(() => Boolean(props.status?.authenticated));
  const isConfigured = createMemo(() => Boolean(props.status?.configured));
  const fiveHourPct = createMemo(() => quotaPercent(quota().fiveHourRemaining, quota().fiveHourLimit, 50));
  const weeklyPct = createMemo(() => quotaPercent(quota().weeklyRemaining, quota().weeklyLimit, 250));

  const statusDotClass = createMemo(() => {
    if (breaker().open) return 'dot dot--danger';
    if (isAuthed()) return 'dot dot--ok';
    if (isConfigured()) return 'dot dot--warn';
    return 'dot';
  });

  const statusLabel = createMemo(() => {
    if (breaker().open) return vi() ? 'Ngắt mạch' : 'CB Open';
    if (isAuthed()) return vi() ? 'Đã kết nối' : 'Connected';
    if (isConfigured()) return vi() ? 'Cần đăng nhập' : 'Auth req';
    return vi() ? 'Ngoại tuyến' : 'Offline';
  });

  return (
    <div
      data-testid="atelier-cloud-nlm-pill-group"
      class="inline-flex items-center gap-1 shrink-0"
    >
      <button
        type="button"
        data-testid="atelier-cloud-nlm-pill"
        aria-expanded={props.drawerOpen}
        aria-controls="cloud-notebooklm-drawer"
        onClick={() => props.onOpenDrawer()}
        class="btn btn--sm"
      >
        <Show
          when={!breaker().open}
          fallback={<AlertTriangle class="w-3.5 h-3.5 text-[var(--danger)] shrink-0" />}
        >
          <Show
            when={isAuthed()}
            fallback={
              <Show
                when={isConfigured()}
                fallback={<CloudOff class="w-3.5 h-3.5 text-[var(--text-3)] shrink-0" />}
              >
                <ShieldAlert class="w-3.5 h-3.5 text-[var(--warn)] shrink-0" />
              </Show>
            }
          >
            <Cloud class="w-3.5 h-3.5 text-[var(--accent-text)] shrink-0" />
          </Show>
        </Show>
        <span>Cloud NotebookLM</span>
        <span class="hidden sm:inline-flex items-center gap-1.5 text-[11px] text-[var(--text-2)]">
          <span class={statusDotClass()} />
          <span data-testid="atelier-cloud-nlm-auth-badge">{statusLabel()}</span>
        </span>
        <span
          data-testid="atelier-cloud-nlm-quota"
          class="hidden xl:inline-flex items-center gap-1.5 pl-2 border-l border-[var(--line-2)] text-[11px] font-mono tabular-nums text-[var(--text-3)]"
        >
          <svg width="20" height="8" viewBox="0 0 20 8" aria-hidden="true" class="shrink-0">
            <rect x="0" y="0.5" width="20" height="2.5" rx="1" fill="var(--surface-4)" />
            <rect
              x="0"
              y="0.5"
              width={(20 * fiveHourPct()) / 100}
              height="2.5"
              rx="1"
              fill={quotaToneVar(fiveHourPct(), quota().fiveHourRemaining !== null)}
            />
            <rect x="0" y="5" width="20" height="2.5" rx="1" fill="var(--surface-4)" />
            <rect
              x="0"
              y="5"
              width={(20 * weeklyPct()) / 100}
              height="2.5"
              rx="1"
              fill={quotaToneVar(weeklyPct(), quota().weeklyRemaining !== null)}
            />
          </svg>
          <span>
            {quota().fiveHourRemaining ?? '--'}/{quota().weeklyRemaining ?? '--'}
          </span>
        </span>
      </button>
      <button
        type="button"
        data-testid="atelier-cloud-nlm-refresh"
        disabled={props.loading}
        aria-label={vi() ? 'Làm mới trạng thái Cloud NotebookLM' : 'Refresh Cloud NotebookLM status'}
        title={vi() ? 'Làm mới trạng thái Cloud NotebookLM' : 'Refresh Cloud NotebookLM status'}
        onClick={() => props.onRefreshStatus()}
        class="btn btn--ghost btn--sm btn--icon"
      >
        <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': props.loading }} />
      </button>
    </div>
  );
}

export interface CloudNotebookLmDrawerProps {
  open: boolean;
  onClose: () => void;
  initialTab?: CloudDrawerTab;
  status: NotebookLmStatus | null;
  statusLoading: boolean;
  statusError: string;
  onRefreshStatus: (profile?: string) => Promise<void>;
  localNotebookId: string;
  localNotebookTitle: string;
  onLocalNotebookUpdated: (localNotebookId?: string) => Promise<void>;
  onStatusBanner?: (msg: string) => void;
}

export function CloudNotebookLmDrawer(props: CloudNotebookLmDrawerProps) {
  const vi = () => langPref() === 'vi';
  const [activeTab, setActiveTab] = createSignal<CloudDrawerTab>(props.initialTab ?? 'sync');

  // Registry & Sync State
  const [registryEntries, setRegistryEntries] = createSignal<NotebookLmRegistryEntry[]>([]);
  const [registryActiveId, setRegistryActiveId] = createSignal('');
  const [registryLoading, setRegistryLoading] = createSignal(false);
  const [registryError, setRegistryError] = createSignal('');
  const [registrySearch, setRegistrySearch] = createSignal('');
  const [addFormOpen, setAddFormOpen] = createSignal(false);
  const [addName, setAddName] = createSignal('');
  const [addUrl, setAddUrl] = createSignal('');
  const [addDesc, setAddDesc] = createSignal('');
  const [addTopics, setAddTopics] = createSignal('');
  const [confirmRemoveId, setConfirmRemoveId] = createSignal<string | null>(null);

  const [targetRemoteId, setTargetRemoteId] = createSignal('');
  const [pushTitle, setPushTitle] = createSignal('');
  const [syncBusy, setSyncBusy] = createSignal<'idle' | 'push' | 'pull'>('idle');
  const [syncReceipt, setSyncReceipt] = createSignal<NotebookLmSyncPushResponse | NotebookLmSyncPullResponse | null>(null);
  const [syncError, setSyncError] = createSignal('');

  // Cloud Ask State
  const [cloudAskQuery, setCloudAskQuery] = createSignal('');
  const [cloudAskBusy, setCloudAskBusy] = createSignal(false);
  const [cloudAskConvId, setCloudAskConvId] = createSignal<string | undefined>(undefined);
  const [cloudAskResult, setCloudAskResult] = createSignal<NotebookLmAskResponse | null>(null);
  const [cloudAskError, setCloudAskError] = createSignal('');

  // Deep Research State
  const [researchQuery, setResearchQuery] = createSignal('');
  const [researchSource, setResearchSource] = createSignal<'web' | 'drive'>('web');
  const [researchMode, setResearchMode] = createSignal<'fast' | 'deep'>('deep');
  const [researchTaskId, setResearchTaskId] = createSignal('');
  const [researchStatusData, setResearchStatusData] = createSignal<NotebookLmResearchStatusResponse | null>(null);
  const [researchBusy, setResearchBusy] = createSignal(false);
  const [researchPolling, setResearchPolling] = createSignal(false);
  const [researchCitedOnly, setResearchCitedOnly] = createSignal(true);
  const [selectedResearchIndices, setSelectedResearchIndices] = createSignal<number[]>([]);
  const [researchImportBusy, setResearchImportBusy] = createSignal(false);
  const [researchImportReceipt, setResearchImportReceipt] = createSignal<NotebookLmResearchImportResponse | null>(null);
  const [researchError, setResearchError] = createSignal('');
  let researchPollTimer: ReturnType<typeof setInterval> | null = null;

  // Remote Studio State (Explicit confirm: true gate)
  const [studioMode, setStudioMode] = createSignal<'create' | 'slide_revise'>('create');
  const [studioKind, setStudioKind] = createSignal<string>('audio_overview');
  const [studioFocusPrompt, setStudioFocusPrompt] = createSignal('');
  const [studioLanguage, setStudioLanguage] = createSignal('en');
  const [audioFormat, setAudioFormat] = createSignal<'deep_dive' | 'brief' | 'critique' | 'debate'>('deep_dive');
  const [audioLength, setAudioLength] = createSignal<'short' | 'default' | 'long'>('default');
  const [videoFormat, setVideoFormat] = createSignal<'explainer' | 'brief' | 'cinematic' | 'short'>('explainer');
  const [reportFormat, setReportFormat] = createSignal('Briefing Doc');
  const [slideDeckFormat, setSlideDeckFormat] = createSignal<'detailed_deck' | 'presenter_slides'>('detailed_deck');
  const [infoOrientation, setInfoOrientation] = createSignal<'landscape' | 'portrait' | 'square'>('landscape');
  const [studyDifficulty, setStudyDifficulty] = createSignal<'easy' | 'medium' | 'hard'>('medium');
  const [reviseArtifactId, setReviseArtifactId] = createSignal('');
  const [slideRevisions, setSlideRevisions] = createSignal<SlideRevisionRow[]>([{ id: 1, slideIndex: 1, instruction: '' }]);
  let nextSlideRowId = 2;
  const [pendingStudioAction, setPendingStudioAction] = createSignal<PendingStudioAction | null>(null);
  const [studioBusy, setStudioBusy] = createSignal(false);
  const [studioReceipt, setStudioReceipt] = createSignal<NotebookLmStudioCreateResponse | null>(null);
  const [studioError, setStudioError] = createSignal('');

  // Auth & 4-Lane Doctor State
  const [selectedProfile, setSelectedProfile] = createSignal('');
  const [customProfileSlug, setCustomProfileSlug] = createSignal('');
  const [loginBrowser, setLoginBrowser] = createSignal<'auto' | 'chrome' | 'edge' | 'chromium'>('auto');
  const [doctorBusy, setDoctorBusy] = createSignal(false);
  const [doctorResult, setDoctorResult] = createSignal<NotebookLmAuthDoctorResponse | null>(null);
  const [doctorError, setDoctorError] = createSignal('');
  const [loginBusy, setLoginBusy] = createSignal(false);
  const [loginResult, setLoginResult] = createSignal<NotebookLmAuthLoginResponse | null>(null);
  const [loginError, setLoginError] = createSignal('');

  const quota = createMemo(() => normalizeCloudQuota(props.status));
  const breaker = createMemo(() => normalizeCircuitBreaker(props.status));
  const profiles = createMemo(() => normalizeProfiles(props.status));
  const baseHost = createMemo(() => String(props.status?.baseHost ?? props.status?.base_host ?? 'notebook.google.com'));
  const effectiveProfile = createMemo(() => {
    const custom = customProfileSlug().trim();
    if (custom) return custom;
    const picked = selectedProfile().trim();
    if (picked) return picked;
    return String(props.status?.activeProfile ?? props.status?.active_profile ?? 'default');
  });

  const fiveHourPct = createMemo(() => quotaPercent(quota().fiveHourRemaining, quota().fiveHourLimit, 50));
  const weeklyPct = createMemo(() => quotaPercent(quota().weeklyRemaining, quota().weeklyLimit, 250));

  const stopResearchPolling = () => {
    if (researchPollTimer) {
      clearInterval(researchPollTimer);
      researchPollTimer = null;
    }
    setResearchPolling(false);
  };

  onCleanup(() => stopResearchPolling());

  createEffect(() => {
    if (props.initialTab) setActiveTab(props.initialTab);
  });

  createEffect(() => {
    if (!props.open) {
      stopResearchPolling();
      return;
    }
    const activeProf = String(props.status?.activeProfile ?? props.status?.active_profile ?? '').trim();
    if (activeProf && !selectedProfile()) setSelectedProfile(activeProf);
    void loadRegistry();
  });

  const loadRegistry = async () => {
    setRegistryLoading(true);
    setRegistryError('');
    const res = await api.getCloudNotebookLmRegistry();
    setRegistryLoading(false);
    if (res.ok) {
      const entries = Array.isArray(res.data.entries)
        ? res.data.entries
        : Array.isArray(res.data.notebooks)
          ? res.data.notebooks
          : [];
      setRegistryEntries(entries);
      const act = String(res.data.activeId ?? res.data.active_id ?? '');
      setRegistryActiveId(act);
      if (!targetRemoteId().trim() && entries.length > 0) {
        const match = entries.find((e) => e.id === act) ?? entries[0];
        if (match) setTargetRemoteId(extractRemoteIdFromEntry(match));
      }
    } else {
      setRegistryError(`Registry (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleSearchRegistry = async () => {
    const q = registrySearch().trim();
    if (!q) {
      await loadRegistry();
      return;
    }
    setRegistryLoading(true);
    setRegistryError('');
    const res = await api.mutateCloudNotebookLmRegistry({ action: 'search', query: q });
    setRegistryLoading(false);
    if (res.ok) {
      const entries = Array.isArray(res.data.entries)
        ? res.data.entries
        : Array.isArray(res.data.notebooks)
          ? res.data.notebooks
          : [];
      setRegistryEntries(entries);
    } else {
      setRegistryError(`Search (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleAddRegistry = async () => {
    const name = addName().trim();
    const url = addUrl().trim();
    if (!name || !url) {
      setRegistryError(
        vi()
          ? 'Cần nhập cả tên sổ tay và URL hoặc UUID NotebookLM.'
          : 'Both notebook name and NotebookLM URL or ID are required.',
      );
      return;
    }
    setRegistryLoading(true);
    setRegistryError('');
    const topics = addTopics()
      .split(',')
      .map((t) => t.trim())
      .filter(Boolean);
    const res = await api.mutateCloudNotebookLmRegistry({
      action: 'add',
      name,
      url,
      description: addDesc().trim() || undefined,
      topics: topics.length > 0 ? topics : undefined,
      profile: effectiveProfile(),
    });
    setRegistryLoading(false);
    if (res.ok) {
      setAddName('');
      setAddUrl('');
      setAddDesc('');
      setAddTopics('');
      setAddFormOpen(false);
      flashNotice(`Added "${name}" to Cloud NotebookLM Registry`);
      await loadRegistry();
      await props.onRefreshStatus(effectiveProfile());
    } else {
      setRegistryError(`Add failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleSelectRegistry = async (entry: NotebookLmRegistryEntry) => {
    setRegistryError('');
    const res = await api.mutateCloudNotebookLmRegistry({ action: 'select', id: entry.id });
    if (res.ok) {
      setRegistryActiveId(entry.id);
      const rid = extractRemoteIdFromEntry(entry);
      setTargetRemoteId(rid);
      flashNotice(`Selected Cloud Notebook "${entry.name || entry.id}"`);
      props.onStatusBanner?.(`Active Cloud Notebook: ${entry.name || rid}`);
    } else {
      setRegistryError(`Select failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleRemoveRegistry = async (id: string) => {
    if (confirmRemoveId() !== id) {
      setConfirmRemoveId(id);
      setTimeout(() => {
        if (confirmRemoveId() === id) setConfirmRemoveId(null);
      }, 4000);
      return;
    }
    setConfirmRemoveId(null);
    const res = await api.mutateCloudNotebookLmRegistry({ action: 'remove', id });
    if (res.ok) {
      flashNotice('Removed entry from Cloud Registry');
      await loadRegistry();
      await props.onRefreshStatus(effectiveProfile());
    } else {
      setRegistryError(`Remove failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleSyncPush = async () => {
    if (!props.localNotebookId) {
      setSyncError(
        vi()
          ? 'Chọn hoặc tạo sổ tay Atelier cục bộ trước khi đẩy lên đám mây.'
          : 'Select or create a local Atelier notebook before pushing.',
      );
      return;
    }
    setSyncBusy('push');
    setSyncError('');
    setSyncReceipt(null);
    const res = await api.pushCloudNotebookLm({
      localNotebookId: props.localNotebookId,
      remoteNotebookId: targetRemoteId().trim() || undefined,
      title: pushTitle().trim() || props.localNotebookTitle || undefined,
      profile: effectiveProfile(),
    });
    setSyncBusy('idle');
    if (res.ok) {
      setSyncReceipt(res.data);
      const createdRemote = String(res.data.remoteNotebookId ?? res.data.remote_notebook_id ?? '').trim();
      if (createdRemote) setTargetRemoteId(createdRemote);
      flashNotice('Pushed local Atelier notebook to Cloud NotebookLM');
      props.onStatusBanner?.(`Cloud Push complete (${res.data.sourcesPushed ?? 0} sources)`);
      await loadRegistry();
      await props.onRefreshStatus(effectiveProfile());
    } else {
      setSyncError(`Push failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleSyncPull = async () => {
    const rid = targetRemoteId().trim();
    if (!rid) {
      setSyncError(
        vi()
          ? 'Chọn một sổ tay từ danh mục hoặc nhập Remote Notebook ID để kéo về.'
          : 'Select a registry notebook or enter a Remote Notebook ID to pull.',
      );
      return;
    }
    setSyncBusy('pull');
    setSyncError('');
    setSyncReceipt(null);
    const res = await api.pullCloudNotebookLm({
      remoteNotebookId: rid,
      localNotebookId: props.localNotebookId || undefined,
      profile: effectiveProfile(),
    });
    setSyncBusy('idle');
    if (res.ok) {
      setSyncReceipt(res.data);
      const localId = String(res.data.localNotebookId ?? res.data.local_notebook_id ?? props.localNotebookId ?? '');
      flashNotice('Pulled Cloud NotebookLM sources into Local Atelier');
      props.onStatusBanner?.(`Cloud Pull complete (${res.data.sourcesPulled ?? 0} sources)`);
      await props.onLocalNotebookUpdated(localId || undefined);
      await props.onRefreshStatus(effectiveProfile());
    } else {
      setSyncError(`Pull failed (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleCloudAsk = async () => {
    const nbId = targetRemoteId().trim();
    const q = cloudAskQuery().trim();
    if (!nbId) {
      setCloudAskError(vi() ? 'Chọn hoặc nhập Remote Notebook ID trước.' : 'Select or enter a Remote Notebook ID first.');
      return;
    }
    if (!q || cloudAskBusy()) return;
    setCloudAskBusy(true);
    setCloudAskError('');
    const res = await api.askCloudNotebookLm({
      notebookId: nbId,
      query: q,
      conversationId: cloudAskConvId(),
      profile: effectiveProfile(),
    });
    setCloudAskBusy(false);
    if (res.ok) {
      setCloudAskResult(res.data);
      const nextConv = String(res.data.conversationId ?? res.data.conversation_id ?? '').trim();
      if (nextConv) setCloudAskConvId(nextConv);
      setCloudAskQuery('');
    } else {
      setCloudAskError(`Cloud Ask (${res.error.code}): ${res.error.message}`);
    }
  };

  const researchSourcesList = createMemo<NotebookLmResearchSource[]>(() => {
    const data = researchStatusData();
    if (!data) return [];
    return Array.isArray(data.sources) ? data.sources : Array.isArray(data.results) ? data.results : [];
  });

  const pollResearchStatusOnce = async (nbId: string, tId?: string) => {
    if (!nbId) return;
    const res = await api.getCloudNotebookLmResearchStatus({
      notebookId: nbId,
      taskId: tId || undefined,
      profile: effectiveProfile(),
    });
    if (res.ok) {
      setResearchStatusData(res.data);
      const returnedTask = String(res.data.taskId ?? res.data.task_id ?? tId ?? '').trim();
      if (returnedTask && !researchTaskId()) setResearchTaskId(returnedTask);
      if (isTerminalResearchStatus(String(res.data.status ?? ''))) stopResearchPolling();
    } else {
      setResearchError(`Research status (${res.error.code}): ${res.error.message}`);
      stopResearchPolling();
    }
  };

  const startResearchPolling = (nbId: string, tId: string) => {
    stopResearchPolling();
    setResearchPolling(true);
    void pollResearchStatusOnce(nbId, tId);
    researchPollTimer = setInterval(() => {
      if (!props.open) {
        stopResearchPolling();
        return;
      }
      void pollResearchStatusOnce(nbId, tId);
    }, 3000);
  };

  const handleStartResearch = async () => {
    const nbId = targetRemoteId().trim();
    const q = researchQuery().trim();
    if (!nbId) {
      setResearchError(vi() ? 'Chọn hoặc nhập Remote Notebook ID trước.' : 'Select or enter a Remote Notebook ID first.');
      return;
    }
    if (!q || researchBusy()) return;
    setResearchBusy(true);
    setResearchError('');
    setResearchImportReceipt(null);
    setSelectedResearchIndices([]);
    const res = await api.startCloudNotebookLmResearch({
      notebookId: nbId,
      query: q,
      source: researchSource(),
      mode: researchMode(),
      profile: effectiveProfile(),
    });
    setResearchBusy(false);
    if (res.ok) {
      const tid = String(res.data.taskId ?? res.data.task_id ?? '').trim();
      setResearchTaskId(tid);
      setResearchStatusData({ ok: true, taskId: tid, status: res.data.status ?? 'running', message: res.data.message });
      flashNotice(`Started ${researchMode().toUpperCase()} ${researchSource()} research`);
      startResearchPolling(nbId, tid);
    } else {
      setResearchError(`Research start (${res.error.code}): ${res.error.message}`);
    }
  };

  const toggleResearchSourceIdx = (idx: number) => {
    const cur = selectedResearchIndices();
    setSelectedResearchIndices(cur.includes(idx) ? cur.filter((i) => i !== idx) : [...cur, idx].sort((a, b) => a - b));
  };

  const handleImportResearch = async () => {
    const nbId = targetRemoteId().trim();
    const tid = researchTaskId().trim();
    if (!nbId || !tid) {
      setResearchError(
        vi() ? 'Cần có Remote Notebook ID và Research Task ID.' : 'Remote Notebook ID and Research Task ID are required.',
      );
      return;
    }
    setResearchImportBusy(true);
    setResearchError('');
    const indices = selectedResearchIndices();
    const res = await api.importCloudNotebookLmResearch({
      notebookId: nbId,
      taskId: tid,
      citedOnly: researchCitedOnly(),
      sourceIndices: indices.length > 0 ? indices : undefined,
      profile: effectiveProfile(),
    });
    setResearchImportBusy(false);
    if (res.ok) {
      setResearchImportReceipt(res.data);
      flashNotice(`Imported ${res.data.importedCount ?? 0} research source(s)`);
      await props.onRefreshStatus(effectiveProfile());
    } else {
      setResearchError(`Research import (${res.error.code}): ${res.error.message}`);
    }
  };

  const buildStudioOptions = (): Record<string, unknown> => {
    const opts: Record<string, unknown> = {};
    if (studioFocusPrompt().trim()) opts.focusPrompt = studioFocusPrompt().trim();
    if (studioLanguage().trim()) opts.language = studioLanguage().trim();
    switch (studioKind()) {
      case 'audio_overview':
        opts.format = audioFormat();
        opts.length = audioLength();
        break;
      case 'video_overview':
        opts.format = videoFormat();
        break;
      case 'report':
        opts.format = reportFormat();
        break;
      case 'slide_deck':
        opts.format = slideDeckFormat();
        break;
      case 'infographic':
        opts.orientation = infoOrientation();
        break;
      case 'flashcards':
      case 'quiz':
        opts.difficulty = studyDifficulty();
        break;
      default:
        break;
    }
    return opts;
  };

  const handlePrepareStudioAction = () => {
    const nbId = targetRemoteId().trim();
    setStudioError('');
    setStudioReceipt(null);
    if (!nbId) {
      setStudioError(vi() ? 'Chọn hoặc nhập Remote Notebook ID trước.' : 'Select or enter a Remote Notebook ID first.');
      return;
    }
    if (studioMode() === 'slide_revise') {
      const aid = reviseArtifactId().trim();
      const revisions = slideRevisions()
        .filter((r) => r.instruction.trim().length > 0)
        .map((r) => ({ slideIndex: Math.max(1, Math.floor(r.slideIndex)), instruction: r.instruction.trim() }));
      if (!aid || revisions.length === 0) {
        setStudioError(
          vi()
            ? 'Nhập Slide Deck Artifact ID và ít nhất một yêu cầu chỉnh sửa slide.'
            : 'Provide a Slide Deck Artifact ID and at least one slide revision instruction.',
        );
        return;
      }
      setPendingStudioAction({
        mode: 'slide_revise',
        notebookId: nbId,
        kind: 'slide_revise',
        kindLabel: `Per-Slide Revise (${revisions.length} slide${revisions.length > 1 ? 's' : ''})`,
        options: { action: 'revise', artifactId: aid, revisions },
      });
      return;
    }
    const meta = REMOTE_STUDIO_TYPES.find((t) => t.kind === studioKind());
    setPendingStudioAction({
      mode: 'create',
      notebookId: nbId,
      kind: studioKind(),
      kindLabel: meta?.label ?? studioKind(),
      options: buildStudioOptions(),
    });
  };

  const handleConfirmStudioAction = async () => {
    const pending = pendingStudioAction();
    if (!pending || studioBusy()) return;
    setStudioBusy(true);
    setStudioError('');
    const res = await api.createCloudNotebookLmStudio({
      notebookId: pending.notebookId,
      kind: pending.kind,
      options: pending.options,
      confirm: true,
      profile: effectiveProfile(),
    });
    setStudioBusy(false);
    setPendingStudioAction(null);
    if (res.ok) {
      setStudioReceipt(res.data);
      flashNotice(`Cloud Studio executed: ${pending.kindLabel}`);
      props.onStatusBanner?.(`Cloud Studio queued: ${pending.kindLabel}`);
      await props.onRefreshStatus(effectiveProfile());
    } else {
      setStudioError(`Remote Studio (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleRunAuthDoctor = async () => {
    if (doctorBusy()) return;
    setDoctorBusy(true);
    setDoctorError('');
    const res = await api.runCloudNotebookLmAuthDoctor(effectiveProfile());
    setDoctorBusy(false);
    if (res.ok) {
      setDoctorResult(res.data);
      flashNotice('Completed 4-Lane Auth Replay Forensics');
    } else {
      setDoctorError(`Auth Doctor (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleVisibleBrowserLogin = async () => {
    if (loginBusy()) return;
    setLoginBusy(true);
    setLoginError('');
    const res = await api.loginCloudNotebookLm({
      profile: effectiveProfile(),
      browser: loginBrowser() === 'auto' ? undefined : loginBrowser(),
    });
    setLoginBusy(false);
    if (res.ok) {
      setLoginResult(res.data);
      const state = String(res.data.status ?? res.data.state ?? '');
      flashNotice(
        state === 'auth_required' || state === 'captcha_blocked'
          ? `Login halted honestly (${state}) — manual browser action required`
          : 'Visible browser login handoff initialized',
      );
      await props.onRefreshStatus(effectiveProfile());
    } else {
      const code = res.error.code;
      if (code === 'auth_required' || code === 'captcha_blocked') {
        setLoginResult({ ok: false, status: code, message: res.error.message });
      } else {
        setLoginError(`Auth Login (${code}): ${res.error.message}`);
      }
    }
  };

  const mergedDoctorLanes = createMemo(() => {
    const live = doctorResult()?.lanes ?? [];
    const byName = new Map<string, NotebookLmAuthDoctorLane>();
    for (const lane of live) byName.set(lane.name.toLowerCase(), lane);
    const rows: Array<{
      name: string;
      label: string;
      desc: string;
      status: string;
      detail: string;
      latencyMs: number | null;
    }> = CANONICAL_DOCTOR_LANES.map((canon) => {
      const found = byName.get(canon.name);
      byName.delete(canon.name);
      return {
        name: canon.name,
        label: canon.label,
        desc: canon.desc,
        status: found?.status ?? 'not_run',
        detail: found?.detail ?? 'Run 4-Lane Doctor to probe this transport lane.',
        latencyMs: toOptionalNum(found?.latencyMs ?? found?.latency_ms),
      };
    });
    for (const extra of byName.values()) {
      rows.push({
        name: extra.name,
        label: extra.name,
        desc: 'Additional diagnostic lane',
        status: extra.status,
        detail: extra.detail ?? '',
        latencyMs: toOptionalNum(extra.latencyMs ?? extra.latency_ms),
      });
    }
    return rows;
  });

  const filteredRegistry = createMemo(() => {
    const q = registrySearch().trim().toLowerCase();
    const list = registryEntries();
    if (!q) return list;
    return list.filter((e) =>
      `${e.name} ${e.id} ${e.description ?? ''} ${(e.topics ?? []).join(' ')} ${(e.tags ?? []).join(' ')}`
        .toLowerCase()
        .includes(q),
    );
  });

  const cloudAnswerHtml = createMemo(() => {
    const ans = cloudAskResult()?.answer;
    if (!ans) return '';
    return renderRichMarkdown(maskText(ans, privacyMask()));
  });

  const drawerAuthBadgeClass = () => {
    if (breaker().open) return 'status status--danger';
    if (props.status?.authenticated) return 'status status--ok';
    if (props.status?.configured) return 'status status--warn';
    return 'status';
  };

  return (
    <Show when={props.open}>
      <div
        class="fixed inset-0 z-50 bg-[var(--overlay)] flex justify-end"
        onClick={(e) => {
          if (e.target === e.currentTarget) props.onClose();
        }}
      >
        <aside
          id="cloud-notebooklm-drawer"
          data-testid="cloud-notebooklm-drawer"
          role="dialog"
          aria-modal="true"
          aria-label={vi() ? 'Ngăn điều khiển Cloud NotebookLM' : 'Cloud NotebookLM Control Drawer'}
          class="dialog panel !rounded-none !rounded-l-[var(--r-4)] !bg-[var(--surface-pop)] w-[560px] max-w-[96vw] h-full flex flex-col overflow-hidden text-[13px] text-[var(--text-1)]"
        >
          {/* PR#1 Drawer Header */}
          <header class="px-5 py-3 border-b border-[var(--line-1)] flex items-center justify-between gap-3 shrink-0 bg-[var(--surface-pop)]">
            <div class="min-w-0">
              <div class="flex items-center gap-2">
                <span class="brand__mark !w-6 !h-6">
                  <Cloud class="w-3.5 h-3.5" />
                </span>
                <h2 class="text-[15px] font-semibold tracking-tight m-0 truncate text-[var(--text-1)]">
                  Cloud NotebookLM
                </h2>
                <span class={drawerAuthBadgeClass()}>
                  <span
                    class={
                      breaker().open
                        ? 'dot dot--danger'
                        : props.status?.authenticated
                          ? 'dot dot--ok'
                          : props.status?.configured
                            ? 'dot dot--warn'
                            : 'dot'
                    }
                  />
                  <span>
                    {breaker().open
                      ? vi()
                        ? 'Ngắt mạch'
                        : 'CB Open'
                      : props.status?.authenticated
                        ? vi()
                          ? 'Đã xác thực'
                          : 'Authenticated'
                        : props.status?.configured
                          ? vi()
                            ? 'Cần đăng nhập'
                            : 'Auth required'
                          : vi()
                            ? 'Ngoại tuyến'
                            : 'Offline'}
                  </span>
                </span>
              </div>
              <div class="text-[11.5px] font-mono text-[var(--text-3)] truncate mt-1">
                {maskText(baseHost(), privacyMask())} · {maskText(effectiveProfile(), privacyMask())} · CB {breaker().state}
              </div>
            </div>
            <div class="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                class="btn btn--ghost btn--sm"
                disabled={props.statusLoading}
                onClick={() => void props.onRefreshStatus(effectiveProfile())}
              >
                <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': props.statusLoading }} />
                <span>{vi() ? 'Làm mới' : 'Refresh'}</span>
              </button>
              <button
                type="button"
                data-testid="cloud-nlm-drawer-close"
                aria-label={vi() ? 'Đóng ngăn Cloud NotebookLM' : 'Close Cloud NotebookLM Drawer'}
                class="btn btn--ghost btn--sm btn--icon"
                onClick={() => props.onClose()}
              >
                <X class="w-4 h-4" />
              </button>
            </div>
          </header>

          {/* EylDcb Quota Telemetry Band */}
          <div
            data-testid="cloud-nlm-quota-panel"
            class="px-5 py-3 border-b border-[var(--line-1)] bg-[var(--surface-1)] space-y-2.5 shrink-0"
          >
            <div class="flex items-center justify-between text-[12px]">
              <span class="font-medium text-[var(--text-2)]">
                {vi() ? 'Hạn mức EylDcb' : 'EylDcb Quota'} {quota().tier ? `· ${quota().tier}` : ''}
              </span>
              <span class="chip chip--mono">
                {vi() ? 'Danh mục' : 'Registry'}: {props.status?.registryCount ?? props.status?.registry_count ?? registryEntries().length}
              </span>
            </div>
            <div class="grid grid-cols-2 gap-3 text-[12px]">
              <div class="card card--pad !p-2.5 space-y-1.5">
                <div class="flex items-center justify-between font-mono tabular-nums text-[11.5px]">
                  <span class="text-[var(--text-3)]">{vi() ? '5 giờ' : '5-Hour'}</span>
                  <span class="text-[var(--text-1)]">
                    {quota().fiveHourRemaining !== null
                      ? `${quota().fiveHourRemaining}${quota().fiveHourLimit ? ` / ${quota().fiveHourLimit}` : ' left'}`
                      : vi()
                        ? 'Chưa có'
                        : 'Unavailable'}
                  </span>
                </div>
                <div class={quota().fiveHourRemaining !== null ? 'meter' : 'meter meter--unknown'}>
                  <Show when={quota().fiveHourRemaining !== null}>
                    <div
                      class={quotaMeterClass(fiveHourPct(), true)}
                      style={{ width: `${fiveHourPct()}%` }}
                    />
                  </Show>
                </div>
                <Show when={quota().fiveHourResetAt}>
                  <div class="text-[10.5px] text-[var(--text-3)] truncate">
                    {vi() ? 'Đặt lại' : 'Resets'} {quota().fiveHourResetAt}
                  </div>
                </Show>
              </div>
              <div class="card card--pad !p-2.5 space-y-1.5">
                <div class="flex items-center justify-between font-mono tabular-nums text-[11.5px]">
                  <span class="text-[var(--text-3)]">{vi() ? 'Hàng tuần' : 'Weekly'}</span>
                  <span class="text-[var(--text-1)]">
                    {quota().weeklyRemaining !== null
                      ? `${quota().weeklyRemaining}${quota().weeklyLimit ? ` / ${quota().weeklyLimit}` : ' left'}`
                      : vi()
                        ? 'Chưa có'
                        : 'Unavailable'}
                  </span>
                </div>
                <div class={quota().weeklyRemaining !== null ? 'meter' : 'meter meter--unknown'}>
                  <Show when={quota().weeklyRemaining !== null}>
                    <div
                      class={quotaMeterClass(weeklyPct(), true)}
                      style={{ width: `${weeklyPct()}%` }}
                    />
                  </Show>
                </div>
                <Show when={quota().weeklyResetAt}>
                  <div class="text-[10.5px] text-[var(--text-3)] truncate">
                    {vi() ? 'Đặt lại' : 'Resets'} {quota().weeklyResetAt}
                  </div>
                </Show>
              </div>
            </div>
            <Show when={breaker().open}>
              <div class="banner banner--danger !py-2 !px-3 text-[12px]">
                <AlertTriangle class="w-4 h-4 text-[var(--danger)] shrink-0 mt-0.5" />
                <span>
                  {vi() ? 'Bộ ngắt mạch đang mở' : 'Circuit Breaker open'} ({breaker().failures}{' '}
                  {vi() ? 'lỗi' : 'failures'}
                  {breaker().retryAfterSec ? ` · ${vi() ? 'thử lại sau' : 'retry in'} ${breaker().retryAfterSec}s` : ''})
                </span>
              </div>
            </Show>
            <Show when={props.statusError}>
              <div class="banner banner--warn !py-2 !px-3 text-[12px]">{props.statusError}</div>
            </Show>
          </div>

          {/* PR#1 Animated Underline Tabs */}
          <div class="px-5 bg-[var(--surface-pop)] shrink-0">
            <div role="tablist" aria-label={vi() ? 'Các mục Cloud NotebookLM' : 'Cloud NotebookLM sections'} class="tabs">
              {(
                [
                  { id: 'sync', labelEn: 'Sync & Ask', labelVi: 'Đồng bộ & Hỏi' },
                  { id: 'research', labelEn: 'Deep Research', labelVi: 'Nghiên cứu sâu' },
                  { id: 'studio', labelEn: 'Remote Studio', labelVi: 'Studio đám mây' },
                  { id: 'auth', labelEn: 'Auth Doctor', labelVi: 'Chẩn đoán Auth' },
                ] as const
              ).map((t) => (
                <button
                  type="button"
                  role="tab"
                  data-testid={`cloud-nlm-tab-${t.id}`}
                  aria-selected={activeTab() === t.id}
                  onClick={() => setActiveTab(t.id)}
                  class="tab"
                >
                  {vi() ? t.labelVi : t.labelEn}
                </button>
              ))}
            </div>
          </div>

          {/* Scrollable Body */}
          <div class="flex-1 min-h-0 overflow-y-auto px-5 py-4 space-y-4 bg-[var(--bg)]">
            {/* Shared Target Remote Notebook Input */}
            <div class="card card--pad space-y-2">
              <div class="flex items-center justify-between gap-2 text-[12px]">
                <label for="cloud-nlm-remote-id" class="font-medium text-[var(--text-2)]">
                  {vi() ? 'Remote Notebook ID đích' : 'Target Remote Notebook ID'}
                </label>
                <span class="chip chip--mono max-w-[230px] truncate">
                  {vi() ? 'Cục bộ' : 'Local'}: {props.localNotebookTitle || props.localNotebookId || 'none'}
                </span>
              </div>
              <input
                id="cloud-nlm-remote-id"
                type="text"
                class="input font-mono text-[12px]"
                placeholder={vi() ? 'Chọn từ Danh mục hoặc dán UUID NotebookLM...' : 'Select from Registry or paste NotebookLM UUID...'}
                value={targetRemoteId()}
                onInput={(e) => setTargetRemoteId(e.currentTarget.value)}
              />
            </div>

            {/* TAB 1: SYNC & REGISTRY + CLOUD ASK */}
            <Show when={activeTab() === 'sync'}>
              <div data-testid="cloud-nlm-panel-sync" class="space-y-4">
                {/* Bidirectional Sync */}
                <section class="card">
                  <div class="card__header">
                    <h3 class="card__title m-0">{vi() ? 'Đồng bộ hai chiều' : 'Bidirectional Sync'}</h3>
                    <span class="chip">{vi() ? 'Atelier ↔ Đám mây' : 'Atelier ↔ Cloud'}</span>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="flex flex-col sm:flex-row gap-2">
                      <input
                        type="text"
                        class="input flex-1"
                        placeholder={vi() ? 'Tiêu đề sổ tay đám mây (tùy chọn)...' : 'Optional remote title for Push...'}
                        value={pushTitle()}
                        onInput={(e) => setPushTitle(e.currentTarget.value)}
                      />
                      <div class="flex items-center gap-2 shrink-0">
                        <button
                          type="button"
                          data-testid="cloud-nlm-sync-pull"
                          class="btn"
                          disabled={syncBusy() !== 'idle'}
                          onClick={() => void handleSyncPull()}
                        >
                          <Download class="w-3.5 h-3.5" />
                          <span>{syncBusy() === 'pull' ? (vi() ? 'Đang kéo...' : 'Pulling...') : vi() ? 'Kéo về' : 'Pull'}</span>
                        </button>
                        <button
                          type="button"
                          data-testid="cloud-nlm-sync-push"
                          class="btn btn--primary"
                          disabled={syncBusy() !== 'idle'}
                          onClick={() => void handleSyncPush()}
                        >
                          <Upload class="w-3.5 h-3.5" />
                          <span>{syncBusy() === 'push' ? (vi() ? 'Đang đẩy...' : 'Pushing...') : vi() ? 'Đẩy lên' : 'Push'}</span>
                        </button>
                      </div>
                    </div>
                    <Show when={syncError()}>
                      <div class="banner banner--danger !py-2 !px-3 text-[12px]">{syncError()}</div>
                    </Show>
                    <Show when={syncReceipt()}>
                      {(receipt) => <StructuredPayloadView data={receipt()} title={vi() ? 'Biên lai đồng bộ' : 'Sync Receipt'} compact />}
                    </Show>
                  </div>
                </section>

                {/* Cloud Grounded Ask */}
                <section class="card">
                  <div class="card__header">
                    <h3 class="card__title m-0">{vi() ? 'Hỏi Cloud NotebookLM' : 'Ask Cloud NotebookLM'}</h3>
                    <Show when={cloudAskConvId()}>
                      <button
                        type="button"
                        class="btn btn--ghost btn--sm"
                        onClick={() => {
                          setCloudAskConvId(undefined);
                          setCloudAskResult(null);
                        }}
                      >
                        {vi() ? 'Luồng mới' : 'New thread'}
                      </button>
                    </Show>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="flex gap-2">
                      <input
                        type="text"
                        class="input flex-1"
                        placeholder={vi() ? 'Đặt câu hỏi trực tiếp tới NotebookLM đám mây...' : 'Ask the remote NotebookLM directly...'}
                        value={cloudAskQuery()}
                        onInput={(e) => setCloudAskQuery(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (isImeComposing(e)) return;
                          if (e.key === 'Enter') void handleCloudAsk();
                        }}
                      />
                      <button
                        type="button"
                        class="btn btn--primary shrink-0"
                        disabled={cloudAskBusy() || !cloudAskQuery().trim()}
                        onClick={() => void handleCloudAsk()}
                      >
                        <Send class="w-3.5 h-3.5" />
                        <span>{cloudAskBusy() ? (vi() ? 'Đang hỏi...' : 'Asking...') : vi() ? 'Hỏi' : 'Ask'}</span>
                      </button>
                    </div>
                    <Show when={cloudAskError()}>
                      <div class="banner banner--danger !py-2 !px-3 text-[12px]">{cloudAskError()}</div>
                    </Show>
                    <Show when={cloudAskResult()}>
                      {(res) => (
                        <div class="pt-2 border-t border-[var(--line-1)] space-y-2.5">
                          <Show when={cloudAnswerHtml()}>
                            <div
                              class="om-prose text-[13.5px]"
                              innerHTML={cloudAnswerHtml()}
                              onClick={(e) => handleRichMarkdownClick(e, { onNotify: flashNotice })}
                            />
                          </Show>
                          <Show when={res().provenance}>
                            <StructuredPayloadView data={res().provenance} title={vi() ? 'Nguồn gốc' : 'Provenance'} compact />
                          </Show>
                        </div>
                      )}
                    </Show>
                  </div>
                </section>

                {/* Curated Registry */}
                <section class="card">
                  <div class="card__header">
                    <div class="flex items-center gap-2">
                      <Layers class="w-4 h-4 text-[var(--accent-text)]" />
                      <h3 class="card__title m-0">{vi() ? 'Danh mục Sổ tay Đám mây' : 'Notebook Registry'}</h3>
                    </div>
                    <div class="flex items-center gap-1">
                      <button
                        type="button"
                        data-testid="cloud-nlm-registry-add-toggle"
                        class="btn btn--ghost btn--sm"
                        onClick={() => setAddFormOpen((v) => !v)}
                      >
                        <Plus class="w-3.5 h-3.5" />
                        <span>{addFormOpen() ? (vi() ? 'Đóng' : 'Close') : vi() ? 'Thêm' : 'Add'}</span>
                      </button>
                      <button
                        type="button"
                        class="btn btn--ghost btn--sm btn--icon"
                        onClick={() => void loadRegistry()}
                        title={vi() ? 'Tải lại danh mục' : 'Reload registry'}
                      >
                        <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': registryLoading() }} />
                      </button>
                    </div>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="flex gap-2">
                      <input
                        type="text"
                        data-testid="cloud-nlm-registry-search"
                        class="input flex-1"
                        placeholder={vi() ? 'Lọc hoặc tìm sổ tay đám mây...' : 'Filter or search registry...'}
                        value={registrySearch()}
                        onInput={(e) => setRegistrySearch(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (isImeComposing(e)) return;
                          if (e.key === 'Enter') void handleSearchRegistry();
                        }}
                      />
                      <button type="button" class="btn shrink-0" onClick={() => void handleSearchRegistry()}>
                        <Search class="w-3.5 h-3.5" />
                        <span>{vi() ? 'Tìm' : 'Search'}</span>
                      </button>
                    </div>

                    <Show when={addFormOpen()}>
                      <div
                        data-testid="cloud-nlm-registry-add-form"
                        class="p-3 rounded-[var(--r-2)] border border-[var(--line-2)] bg-[var(--surface-1)] space-y-2"
                      >
                        <input
                          type="text"
                          class="input"
                          placeholder={vi() ? 'Tên sổ tay' : 'Notebook name'}
                          value={addName()}
                          onInput={(e) => setAddName(e.currentTarget.value)}
                        />
                        <input
                          type="text"
                          class="input font-mono text-[12px]"
                          placeholder="https://notebook.google.com/notebook/<id> or UUID"
                          value={addUrl()}
                          onInput={(e) => setAddUrl(e.currentTarget.value)}
                        />
                        <input
                          type="text"
                          class="input"
                          placeholder={vi() ? 'Mô tả ngắn (tùy chọn)' : 'Short description (optional)'}
                          value={addDesc()}
                          onInput={(e) => setAddDesc(e.currentTarget.value)}
                        />
                        <input
                          type="text"
                          class="input"
                          placeholder={vi() ? 'Chủ đề (cách nhau bằng dấu phẩy)' : 'Topics (comma-separated)'}
                          value={addTopics()}
                          onInput={(e) => setAddTopics(e.currentTarget.value)}
                        />
                        <div class="flex justify-end gap-2 pt-1">
                          <button type="button" class="btn btn--ghost btn--sm" onClick={() => setAddFormOpen(false)}>
                            {vi() ? 'Hủy' : 'Cancel'}
                          </button>
                          <button
                            type="button"
                            data-testid="cloud-nlm-registry-add-submit"
                            class="btn btn--primary btn--sm"
                            disabled={registryLoading()}
                            onClick={() => void handleAddRegistry()}
                          >
                            <Check class="w-3.5 h-3.5" />
                            <span>{vi() ? 'Lưu mục' : 'Save Entry'}</span>
                          </button>
                        </div>
                      </div>
                    </Show>

                    <Show when={registryError()}>
                      <div class="banner banner--danger !py-2 !px-3 text-[12px]">{registryError()}</div>
                    </Show>

                    <div class="divide-y divide-[var(--line-1)]">
                      <Show
                        when={filteredRegistry().length > 0}
                        fallback={
                          <div class="py-4 text-[12.5px] text-[var(--text-3)] text-center">
                            {registryLoading()
                              ? vi()
                                ? 'Đang tải danh mục Cloud NotebookLM...'
                                : 'Loading Cloud NotebookLM registry...'
                              : vi()
                                ? 'Chưa có sổ tay đám mây nào được đăng ký.'
                                : 'No registered cloud notebooks yet.'}
                          </div>
                        }
                      >
                        <For each={filteredRegistry()}>
                          {(entry) => {
                            const isSelected = () =>
                              registryActiveId() === entry.id || targetRemoteId() === extractRemoteIdFromEntry(entry);
                            return (
                              <div class="py-2.5 flex items-start justify-between gap-3">
                                <div class="min-w-0 flex-1">
                                  <button
                                    type="button"
                                    onClick={() => void handleSelectRegistry(entry)}
                                    class="text-left bg-transparent border-none p-0 cursor-pointer block w-full"
                                  >
                                    <div class="flex items-center gap-2">
                                      <span
                                        class="dot"
                                        style={{
                                          'background-color': isSelected() ? 'var(--accent)' : 'var(--line-3)',
                                        }}
                                      />
                                      <span class="font-medium text-[var(--text-1)] truncate">
                                        {entry.name || entry.title || entry.id}
                                      </span>
                                      <Show when={isSelected()}>
                                        <span class="chip chip--accent">{vi() ? 'Đang chọn' : 'Selected'}</span>
                                      </Show>
                                    </div>
                                    <Show when={entry.description}>
                                      <div class="text-[12px] text-[var(--text-2)] mt-0.5 line-clamp-2">
                                        {entry.description}
                                      </div>
                                    </Show>
                                    <div class="text-[11px] font-mono text-[var(--text-3)] mt-0.5 truncate">
                                      {extractRemoteIdFromEntry(entry)}
                                    </div>
                                  </button>
                                </div>
                                <div class="flex items-center gap-1 shrink-0">
                                  <Show when={entry.url && isSafeHttpUrl(entry.url)}>
                                    <a
                                      href={entry.url}
                                      target="_blank"
                                      rel="noopener noreferrer"
                                      class="btn btn--ghost btn--sm btn--icon"
                                      title={vi() ? 'Mở trong trình duyệt' : 'Open in browser'}
                                    >
                                      <ExternalLink class="w-3.5 h-3.5" />
                                    </a>
                                  </Show>
                                  <button
                                    type="button"
                                    class="btn btn--ghost btn--sm btn--icon"
                                    title={
                                      confirmRemoveId() === entry.id
                                        ? vi()
                                          ? 'Nhấn lại để xác nhận xóa'
                                          : 'Click again to confirm remove'
                                        : vi()
                                          ? 'Xóa mục'
                                          : 'Remove entry'
                                    }
                                    onClick={() => void handleRemoveRegistry(entry.id)}
                                  >
                                    <Trash2
                                      class="w-3.5 h-3.5"
                                      classList={{ 'text-[var(--danger)]': confirmRemoveId() === entry.id }}
                                    />
                                  </button>
                                </div>
                              </div>
                            );
                          }}
                        </For>
                      </Show>
                    </div>
                  </div>
                </section>
              </div>
            </Show>

            {/* TAB 2: DEEP RESEARCH */}
            <Show when={activeTab() === 'research'}>
              <div data-testid="cloud-nlm-panel-research" class="space-y-4">
                <section class="card">
                  <div class="card__header">
                    <h3 class="card__title m-0">{vi() ? 'Nghiên cứu sâu trên Đám mây' : 'Cloud Deep Research'}</h3>
                    <span class="chip chip--accent">{researchMode().toUpperCase()}</span>
                  </div>
                  <div class="card__body space-y-3">
                    <textarea
                      rows={3}
                      class="textarea"
                      placeholder={
                        vi()
                          ? 'Nhập chủ đề hoặc câu lệnh điều tra nghiên cứu...'
                          : 'Enter research topic or investigation prompt...'
                      }
                      value={researchQuery()}
                      onInput={(e) => setResearchQuery(e.currentTarget.value)}
                    />
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <div class="flex items-center gap-2">
                        <div class="seg">
                          <button
                            type="button"
                            class="seg__item"
                            aria-pressed={researchSource() === 'web'}
                            onClick={() => setResearchSource('web')}
                          >
                            <Globe class="w-3.5 h-3.5" />
                            <span>Web</span>
                          </button>
                          <button
                            type="button"
                            class="seg__item"
                            aria-pressed={researchSource() === 'drive'}
                            onClick={() => setResearchSource('drive')}
                          >
                            <HardDrive class="w-3.5 h-3.5" />
                            <span>Drive</span>
                          </button>
                        </div>
                        <div class="seg">
                          <button
                            type="button"
                            class="seg__item"
                            aria-pressed={researchMode() === 'fast'}
                            onClick={() => setResearchMode('fast')}
                          >
                            {vi() ? 'Nhanh' : 'Fast'}
                          </button>
                          <button
                            type="button"
                            class="seg__item"
                            aria-pressed={researchMode() === 'deep'}
                            onClick={() => setResearchMode('deep')}
                          >
                            {vi() ? 'Chuyên sâu' : 'Deep'}
                          </button>
                        </div>
                      </div>
                      <button
                        type="button"
                        data-testid="cloud-nlm-research-start"
                        class="btn btn--primary"
                        disabled={researchBusy() || !researchQuery().trim()}
                        onClick={() => void handleStartResearch()}
                      >
                        <Search class="w-3.5 h-3.5" />
                        <span>
                          {researchBusy()
                            ? vi()
                              ? 'Đang khởi chạy...'
                              : 'Starting...'
                            : vi()
                              ? 'Bắt đầu nghiên cứu'
                              : 'Start Research'}
                        </span>
                      </button>
                    </div>
                    <Show when={researchError()}>
                      <div class="banner banner--danger !py-2 !px-3 text-[12px]">{researchError()}</div>
                    </Show>
                  </div>
                </section>

                <Show when={researchTaskId() || researchStatusData()}>
                  <section class="card">
                    <div class="card__header">
                      <div class="flex items-center gap-2 min-w-0">
                        <span class="card__title">{vi() ? 'Tác vụ' : 'Task'}</span>
                        <span class="chip chip--mono truncate">{researchTaskId() || 'active'}</span>
                        <Show when={researchStatusData()?.status}>
                          <span class="status status--accent">{researchStatusData()?.status}</span>
                        </Show>
                      </div>
                      <div class="flex items-center gap-1.5 shrink-0">
                        <Show when={researchPolling()}>
                          <button type="button" class="btn btn--ghost btn--sm" onClick={stopResearchPolling}>
                            {vi() ? 'Dừng dò' : 'Stop polling'}
                          </button>
                        </Show>
                        <button
                          type="button"
                          class="btn btn--sm"
                          onClick={() => void pollResearchStatusOnce(targetRemoteId().trim(), researchTaskId())}
                        >
                          <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': researchPolling() }} />
                          <span>{vi() ? 'Kiểm tra' : 'Check'}</span>
                        </button>
                      </div>
                    </div>
                    <div class="card__body space-y-3">
                      <Show when={researchStatusData()?.summary || researchStatusData()?.report}>
                        <div
                          class="om-prose text-[13px]"
                          innerHTML={renderRichMarkdown(
                            maskText(String(researchStatusData()?.report || researchStatusData()?.summary || ''), privacyMask()),
                          )}
                        />
                      </Show>

                      <Show when={researchSourcesList().length > 0}>
                        <div class="space-y-2.5 pt-2 border-t border-[var(--line-1)]">
                          <div class="flex items-center justify-between">
                            <span class="text-[12px] font-medium text-[var(--text-2)]">
                              {vi() ? 'Nguồn tìm thấy' : 'Discovered Sources'} ({researchSourcesList().length})
                            </span>
                            <label class="inline-flex items-center gap-1.5 text-[12px] text-[var(--text-2)] cursor-pointer">
                              <input
                                type="checkbox"
                                checked={researchCitedOnly()}
                                onChange={(e) => setResearchCitedOnly(e.currentTarget.checked)}
                              />
                              <span>{vi() ? 'Chỉ nguồn có trích dẫn' : 'Cited only'}</span>
                            </label>
                          </div>
                          <div class="divide-y divide-[var(--line-1)] max-h-56 overflow-y-auto">
                            <For each={researchSourcesList()}>
                              {(src, idx) => {
                                const sIdx = () => src.index ?? idx();
                                return (
                                  <label class="py-2 flex items-start gap-2.5 cursor-pointer">
                                    <input
                                      type="checkbox"
                                      class="mt-0.5"
                                      checked={selectedResearchIndices().includes(sIdx())}
                                      onChange={() => toggleResearchSourceIdx(sIdx())}
                                    />
                                    <div class="min-w-0 flex-1">
                                      <div class="text-[12.5px] font-medium text-[var(--text-1)] truncate">
                                        {src.title || src.url || `Source #${sIdx() + 1}`}
                                      </div>
                                      <Show when={src.url}>
                                        <div class="text-[11px] font-mono text-[var(--text-3)] truncate">{src.url}</div>
                                      </Show>
                                    </div>
                                  </label>
                                );
                              }}
                            </For>
                          </div>
                          <div class="flex justify-end pt-1">
                            <button
                              type="button"
                              class="btn btn--primary"
                              disabled={researchImportBusy()}
                              onClick={() => void handleImportResearch()}
                            >
                              <Download class="w-3.5 h-3.5" />
                              <span>
                                {researchImportBusy()
                                  ? vi()
                                    ? 'Đang nhập...'
                                    : 'Importing...'
                                  : vi()
                                    ? 'Nhập vào Sổ tay Đám mây'
                                    : 'Import to Cloud Notebook'}
                              </span>
                            </button>
                          </div>
                        </div>
                      </Show>

                      <Show when={researchImportReceipt()}>
                        {(rec) => <StructuredPayloadView data={rec()} title={vi() ? 'Biên lai nhập nguồn' : 'Import Receipt'} compact />}
                      </Show>
                    </div>
                  </section>
                </Show>
              </div>
            </Show>

            {/* TAB 3: REMOTE STUDIO (EXPLICIT confirm: true GATE) */}
            <Show when={activeTab() === 'studio'}>
              <div data-testid="cloud-nlm-panel-studio" class="space-y-4">
                <section class="card">
                  <div class="card__header">
                    <h3 class="card__title m-0">{vi() ? 'Tạo học liệu Studio Đám mây' : 'Remote Studio Generation'}</h3>
                    <div class="seg">
                      <button
                        type="button"
                        class="seg__item"
                        aria-pressed={studioMode() === 'create'}
                        onClick={() => {
                          setStudioMode('create');
                          setPendingStudioAction(null);
                        }}
                      >
                        {vi() ? 'Tạo mới' : 'Create'}
                      </button>
                      <button
                        type="button"
                        class="seg__item"
                        aria-pressed={studioMode() === 'slide_revise'}
                        onClick={() => {
                          setStudioMode('slide_revise');
                          setPendingStudioAction(null);
                        }}
                      >
                        {vi() ? 'Sửa Slide' : 'Revise Slides'}
                      </button>
                    </div>
                  </div>
                  <div class="card__body space-y-4">
                    <Show when={studioMode() === 'create'}>
                      <div class="space-y-3">
                        <div class="flex flex-wrap gap-1.5">
                          <For each={REMOTE_STUDIO_TYPES}>
                            {(item) => (
                              <button
                                type="button"
                                onClick={() => {
                                  setStudioKind(item.kind);
                                  setPendingStudioAction(null);
                                }}
                                class={studioKind() === item.kind ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                              >
                                {item.label}
                              </button>
                            )}
                          </For>
                        </div>

                        <div class="text-[12px] text-[var(--text-3)]">
                          {REMOTE_STUDIO_TYPES.find((t) => t.kind === studioKind())?.desc}
                        </div>

                        <div class="grid grid-cols-2 gap-3">
                          <label class="space-y-1 text-[12px]">
                            <span class="text-[var(--text-2)]">{vi() ? 'Ngôn ngữ' : 'Language'}</span>
                            <input
                              type="text"
                              class="input"
                              value={studioLanguage()}
                              onInput={(e) => setStudioLanguage(e.currentTarget.value)}
                              placeholder="en, vi..."
                            />
                          </label>
                          <Show when={studioKind() === 'audio_overview'}>
                            <label class="space-y-1 text-[12px]">
                              <span class="text-[var(--text-2)]">{vi() ? 'Định dạng' : 'Format'}</span>
                              <select
                                class="select"
                                value={audioFormat()}
                                onChange={(e) => setAudioFormat(e.currentTarget.value as 'deep_dive' | 'brief' | 'critique' | 'debate')}
                              >
                                <option value="deep_dive">Deep Dive</option>
                                <option value="brief">Brief</option>
                                <option value="critique">Critique</option>
                                <option value="debate">Debate</option>
                              </select>
                            </label>
                          </Show>
                          <Show when={studioKind() === 'audio_overview'}>
                            <label class="space-y-1 text-[12px]">
                              <span class="text-[var(--text-2)]">{vi() ? 'Độ dài' : 'Length'}</span>
                              <select
                                class="select"
                                value={audioLength()}
                                onChange={(e) => setAudioLength(e.currentTarget.value as 'short' | 'default' | 'long')}
                              >
                                <option value="short">Short</option>
                                <option value="default">Default</option>
                                <option value="long">Long</option>
                              </select>
                            </label>
                          </Show>
                          <Show when={studioKind() === 'video_overview'}>
                            <label class="space-y-1 text-[12px]">
                              <span class="text-[var(--text-2)]">{vi() ? 'Định dạng video' : 'Video Format'}</span>
                              <select
                                class="select"
                                value={videoFormat()}
                                onChange={(e) => setVideoFormat(e.currentTarget.value as 'explainer' | 'brief' | 'cinematic' | 'short')}
                              >
                                <option value="explainer">Explainer</option>
                                <option value="brief">Brief</option>
                                <option value="cinematic">Cinematic</option>
                                <option value="short">Short</option>
                              </select>
                            </label>
                          </Show>
                          <Show when={studioKind() === 'report'}>
                            <label class="space-y-1 text-[12px]">
                              <span class="text-[var(--text-2)]">{vi() ? 'Kiểu báo cáo' : 'Report Style'}</span>
                              <select
                                class="select"
                                value={reportFormat()}
                                onChange={(e) => setReportFormat(e.currentTarget.value)}
                              >
                                <option value="Briefing Doc">Briefing Doc</option>
                                <option value="Study Guide">Study Guide</option>
                                <option value="Blog Post">Blog Post</option>
                                <option value="Custom">Custom</option>
                              </select>
                            </label>
                          </Show>
                          <Show when={studioKind() === 'slide_deck'}>
                            <label class="space-y-1 text-[12px]">
                              <span class="text-[var(--text-2)]">{vi() ? 'Kiểu slide' : 'Deck Style'}</span>
                              <select
                                class="select"
                                value={slideDeckFormat()}
                                onChange={(e) => setSlideDeckFormat(e.currentTarget.value as 'detailed_deck' | 'presenter_slides')}
                              >
                                <option value="detailed_deck">Detailed Deck</option>
                                <option value="presenter_slides">Presenter Slides</option>
                              </select>
                            </label>
                          </Show>
                          <Show when={studioKind() === 'infographic'}>
                            <label class="space-y-1 text-[12px]">
                              <span class="text-[var(--text-2)]">{vi() ? 'Khổ giấy' : 'Orientation'}</span>
                              <select
                                class="select"
                                value={infoOrientation()}
                                onChange={(e) => setInfoOrientation(e.currentTarget.value as 'landscape' | 'portrait' | 'square')}
                              >
                                <option value="landscape">Landscape</option>
                                <option value="portrait">Portrait</option>
                                <option value="square">Square</option>
                              </select>
                            </label>
                          </Show>
                          <Show when={studioKind() === 'quiz' || studioKind() === 'flashcards'}>
                            <label class="space-y-1 text-[12px]">
                              <span class="text-[var(--text-2)]">{vi() ? 'Độ khó' : 'Difficulty'}</span>
                              <select
                                class="select"
                                value={studyDifficulty()}
                                onChange={(e) => setStudyDifficulty(e.currentTarget.value as 'easy' | 'medium' | 'hard')}
                              >
                                <option value="easy">Easy</option>
                                <option value="medium">Medium</option>
                                <option value="hard">Hard</option>
                              </select>
                            </label>
                          </Show>
                        </div>

                        <textarea
                          rows={2}
                          class="textarea"
                          placeholder={
                            vi()
                              ? 'Hướng dẫn trọng tâm tùy chọn cho Cloud Studio...'
                              : 'Optional focus instructions for Cloud Studio...'
                          }
                          value={studioFocusPrompt()}
                          onInput={(e) => setStudioFocusPrompt(e.currentTarget.value)}
                        />
                      </div>
                    </Show>

                    <Show when={studioMode() === 'slide_revise'}>
                      <div class="space-y-3">
                        <input
                          type="text"
                          class="input font-mono text-[12px]"
                          placeholder={vi() ? 'Slide Deck Artifact ID hiện có...' : 'Existing Slide Deck Artifact ID...'}
                          value={reviseArtifactId()}
                          onInput={(e) => setReviseArtifactId(e.currentTarget.value)}
                        />
                        <div class="space-y-2">
                          <For each={slideRevisions()}>
                            {(row) => (
                              <div class="flex items-center gap-2">
                                <input
                                  type="number"
                                  min={1}
                                  class="input !w-20 font-mono"
                                  value={row.slideIndex}
                                  onInput={(e) => {
                                    const val = Number(e.currentTarget.value) || 1;
                                    setSlideRevisions(slideRevisions().map((r) => (r.id === row.id ? { ...r, slideIndex: val } : r)));
                                  }}
                                />
                                <input
                                  type="text"
                                  class="input flex-1"
                                  placeholder={vi() ? 'Yêu cầu chỉnh sửa cho slide này...' : 'Revision instruction for this slide...'}
                                  value={row.instruction}
                                  onInput={(e) => {
                                    const val = e.currentTarget.value;
                                    setSlideRevisions(slideRevisions().map((r) => (r.id === row.id ? { ...r, instruction: val } : r)));
                                  }}
                                />
                                <Show when={slideRevisions().length > 1}>
                                  <button
                                    type="button"
                                    class="btn btn--ghost btn--sm btn--icon"
                                    onClick={() => setSlideRevisions(slideRevisions().filter((r) => r.id !== row.id))}
                                  >
                                    <X class="w-3.5 h-3.5" />
                                  </button>
                                </Show>
                              </div>
                            )}
                          </For>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm"
                            onClick={() =>
                              setSlideRevisions([...slideRevisions(), { id: nextSlideRowId++, slideIndex: slideRevisions().length + 1, instruction: '' }])
                            }
                          >
                            <Plus class="w-3.5 h-3.5" />
                            <span>{vi() ? 'Thêm chỉnh sửa slide' : 'Add slide edit'}</span>
                          </button>
                        </div>
                      </div>
                    </Show>

                    <Show when={!pendingStudioAction()}>
                      <div class="flex justify-end">
                        <button
                          type="button"
                          data-testid="cloud-nlm-studio-prepare"
                          class="btn"
                          onClick={handlePrepareStudioAction}
                        >
                          <Lock class="w-3.5 h-3.5" />
                          <span>{vi() ? 'Kiểm duyệt & Mở cổng thực thi' : 'Review & Gate Execution'}</span>
                        </button>
                      </div>
                    </Show>

                    {/* Explicit Two-Step Confirm Gate (`confirm: true`) */}
                    <Show when={pendingStudioAction()}>
                      {(pending) => (
                        <div
                          data-testid="cloud-nlm-studio-confirm-gate"
                          class="banner banner--warn flex-col items-stretch space-y-3"
                        >
                          <div class="flex items-center gap-2 text-[12.5px] font-semibold text-[var(--text-1)]">
                            <ShieldAlert class="w-4 h-4 text-[var(--warn)] shrink-0" />
                            <span>
                              {vi() ? 'Xác nhận tiêu thụ hạn mức đám mây' : 'Confirm Cloud Quota Spend'} ({pending().kindLabel})
                            </span>
                          </div>
                          <p class="text-[12px] text-[var(--text-2)] m-0">
                            {vi() ? 'Thao tác này sẽ gửi tác vụ Cloud NotebookLM Studio tới sổ tay ' : 'This will submit a remote Cloud NotebookLM Studio job against notebook '}
                            <code class="font-mono">{pending().notebookId}</code>{' '}
                            {vi() ? 'với cờ xác nhận tường minh ' : 'with explicit '}
                            <code class="font-mono">confirm: true</code>.
                          </p>
                          <StructuredPayloadView data={pending().options} compact />
                          <div class="flex items-center justify-end gap-2">
                            <button type="button" class="btn btn--ghost btn--sm" onClick={() => setPendingStudioAction(null)}>
                              {vi() ? 'Hủy' : 'Cancel'}
                            </button>
                            <button
                              type="button"
                              data-testid="cloud-nlm-studio-confirm"
                              class="btn btn--primary btn--sm"
                              disabled={studioBusy()}
                              onClick={() => void handleConfirmStudioAction()}
                            >
                              <Check class="w-3.5 h-3.5" />
                              <span>
                                {studioBusy()
                                  ? vi()
                                    ? 'Đang thực thi...'
                                    : 'Executing...'
                                  : vi()
                                    ? 'Xác nhận & Thực thi'
                                    : 'Confirm & Execute'}
                              </span>
                            </button>
                          </div>
                        </div>
                      )}
                    </Show>

                    <Show when={studioError()}>
                      <div class="banner banner--danger !py-2 !px-3 text-[12px]">{studioError()}</div>
                    </Show>
                    <Show when={studioReceipt()}>
                      {(rec) => <StructuredPayloadView data={rec()} title={vi() ? 'Biên lai Cloud Studio' : 'Cloud Studio Receipt'} compact />}
                    </Show>
                  </div>
                </section>
              </div>
            </Show>

            {/* TAB 4: AUTH & 4-LANE DOCTOR */}
            <Show when={activeTab() === 'auth'}>
              <div data-testid="cloud-nlm-panel-auth" class="space-y-4">
                <section class="card">
                  <div class="card__header">
                    <h3 class="card__title m-0">{vi() ? 'Hồ sơ & Đăng nhập trình duyệt trực tiếp' : 'Profile & Visible Browser Login'}</h3>
                    <span class="chip chip--mono">{effectiveProfile()}</span>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="grid grid-cols-2 gap-3">
                      <label class="space-y-1 text-[12px]">
                        <span class="text-[var(--text-2)]">{vi() ? 'Hồ sơ đã lưu' : 'Saved Profile'}</span>
                        <select
                          class="select"
                          value={selectedProfile()}
                          onChange={(e) => setSelectedProfile(e.currentTarget.value)}
                        >
                          <For each={profiles()}>
                            {(p) => <option value={p.slug}>{p.label}</option>}
                          </For>
                        </select>
                      </label>
                      <label class="space-y-1 text-[12px]">
                        <span class="text-[var(--text-2)]">{vi() ? 'Trình duyệt đích' : 'Browser Target'}</span>
                        <select
                          class="select"
                          value={loginBrowser()}
                          onChange={(e) => setLoginBrowser(e.currentTarget.value as 'auto' | 'chrome' | 'edge' | 'chromium')}
                        >
                          <option value="auto">{vi() ? 'Tự phát hiện' : 'Auto-detect'}</option>
                          <option value="edge">Microsoft Edge</option>
                          <option value="chrome">Google Chrome</option>
                          <option value="chromium">Chromium</option>
                        </select>
                      </label>
                    </div>
                    <input
                      type="text"
                      class="input"
                      placeholder={vi() ? 'Hoặc nhập slug hồ sơ tùy chỉnh...' : 'Or custom profile slug override...'}
                      value={customProfileSlug()}
                      onInput={(e) => setCustomProfileSlug(e.currentTarget.value)}
                    />
                    <div class="flex flex-wrap items-center gap-2">
                      <button
                        type="button"
                        data-testid="cloud-nlm-auth-doctor"
                        class="btn"
                        disabled={doctorBusy()}
                        onClick={() => void handleRunAuthDoctor()}
                      >
                        <ShieldCheck class="w-3.5 h-3.5" />
                        <span>
                          {doctorBusy()
                            ? vi()
                              ? 'Đang kiểm tra 4 làn...'
                              : 'Probing 4 Lanes...'
                            : vi()
                              ? 'Chạy Chẩn đoán 4 làn'
                              : 'Run 4-Lane Auth Doctor'}
                        </span>
                      </button>
                      <button
                        type="button"
                        data-testid="cloud-nlm-auth-login"
                        class="btn btn--primary"
                        disabled={loginBusy()}
                        onClick={() => void handleVisibleBrowserLogin()}
                      >
                        <KeyRound class="w-3.5 h-3.5" />
                        <span>
                          {loginBusy()
                            ? vi()
                              ? 'Đang mở bàn giao...'
                              : 'Opening Handoff...'
                            : vi()
                              ? 'Đăng nhập trình duyệt trực tiếp'
                              : 'Visible Browser Login'}
                        </span>
                      </button>
                    </div>
                    <Show when={loginError()}>
                      <div class="banner banner--danger !py-2 !px-3 text-[12px]">{loginError()}</div>
                    </Show>
                    <Show when={loginResult()}>
                      {(lr) => <StructuredPayloadView data={lr()} title={vi() ? 'Biên lai đăng nhập' : 'Login Handoff Receipt'} compact />}
                    </Show>
                  </div>
                </section>

                <section class="card">
                  <div class="card__header">
                    <h3 class="card__title m-0">{vi() ? 'Phân tích 4 làn xác thực' : '4-Lane Auth Replay Forensics'}</h3>
                    <Show when={doctorResult()?.recommendedTransport ?? doctorResult()?.recommended_transport}>
                      <span class="chip chip--accent font-mono">
                        {vi() ? 'Đề xuất' : 'Rec'}: {doctorResult()?.recommendedTransport ?? doctorResult()?.recommended_transport}
                      </span>
                    </Show>
                  </div>
                  <div class="card__body space-y-3">
                    <Show when={doctorError()}>
                      <div class="banner banner--danger !py-2 !px-3 text-[12px]">{doctorError()}</div>
                    </Show>
                    <div class="divide-y divide-[var(--line-1)]">
                      <For each={mergedDoctorLanes()}>
                        {(lane) => (
                          <div class="py-2.5 flex items-start justify-between gap-3">
                            <div class="min-w-0">
                              <div class="flex items-center gap-2 text-[12.5px] font-medium text-[var(--text-1)]">
                                <span class={laneDotClass(lane.status)} />
                                <span>{lane.label}</span>
                              </div>
                              <div class="text-[11.5px] text-[var(--text-3)] mt-0.5">{lane.detail || lane.desc}</div>
                            </div>
                            <div class="text-right shrink-0 flex flex-col items-end gap-1">
                              <span class={laneStatusClass(lane.status)}>{lane.status.toUpperCase()}</span>
                              <Show when={lane.latencyMs !== null}>
                                <span class="font-mono text-[11px] tabular-nums text-[var(--text-3)]">{lane.latencyMs}ms</span>
                              </Show>
                            </div>
                          </div>
                        )}
                      </For>
                    </div>
                    <Show when={doctorResult()?.diagnosis}>
                      <div class="banner banner--info !py-2 !px-3 text-[12px]">{doctorResult()?.diagnosis}</div>
                    </Show>
                  </div>
                </section>
              </div>
            </Show>
          </div>
        </aside>
      </div>
    </Show>
  );
}
