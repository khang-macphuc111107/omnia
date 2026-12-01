import { For, Show, createEffect, createMemo, createSignal, onMount } from 'solid-js';
import {
  BookMarked,
  Brain,
  CheckCircle2,
  CheckSquare,
  Compass,
  FileCheck2,
  Fingerprint,
  GitBranch,
  GraduationCap,
  Link2,
  PanelLeft,
  Plus,
  RefreshCw,
  Rocket,
  RotateCcw,
  ShieldCheck,
  Square,
} from 'lucide-solid';
import { api } from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { langPref } from '@/i18n';
import { type StandingUserProfile, studioV5 } from '@/lib/studio';
import {
  activeSessionId,
  flashNotice,
  lifecycleRefreshSeq,
  privacyMask,
  setCommandPaletteOpen,
  setSidebarOpen,
} from '@/state/studio';
import { renderRichMarkdown } from '@/utils/markdown';
import { maskText } from '@/utils/privacy';

const ARTIFACT_KINDS = [
  'goal',
  'spec',
  'blueprint',
  'plan',
  'todo',
  'progress',
  'dod',
  'handoff',
  'checkpoint',
  'memory',
  'lesson',
  'skill',
] as const;

type LifecycleTab = 'mission_os' | 'think' | 'learn' | 'super_engine';

const DEFAULT_STANDING_PROFILE: StandingUserProfile = {
  alwaysOn: true,
  triTargetSync: ['omnia', 'agy', 'agy-fast'],
  twoCommandEntrypoints: ['/super-plan', '/super-run'],
  autoRunContinuous: true,
  zeroLazyExhaustive: true,
  proofFirstSixState: true,
  verbatimFidelityArchival: true,
  ovtkFullStackSurfaces: ['web-app', 'cli', 'tui', 'api', 'mcp'],
  maxConcurrentSwarm: 32,
  autoLearnThreeHostSync: true,
  customNotes: '',
};

function normalizeStandingProfile(raw: unknown): StandingUserProfile {
  const container = raw && typeof raw === 'object' && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  const src =
    container.profile && typeof container.profile === 'object' && !Array.isArray(container.profile)
      ? (container.profile as Record<string, unknown>)
      : container;
  const arr = (val: unknown, fallback: string[]): string[] =>
    Array.isArray(val) ? val.map(String) : fallback;
  const bool = (val: unknown, fallback: boolean): boolean =>
    typeof val === 'boolean' ? val : fallback;
  const maxSwarm = Number(src.maxConcurrentSwarm ?? src.max_concurrent_swarm);
  return {
    alwaysOn: bool(src.alwaysOn ?? src.always_on, DEFAULT_STANDING_PROFILE.alwaysOn),
    triTargetSync: arr(src.triTargetSync ?? src.tri_target_sync, DEFAULT_STANDING_PROFILE.triTargetSync),
    twoCommandEntrypoints: arr(
      src.twoCommandEntrypoints ?? src.two_command_entrypoints,
      DEFAULT_STANDING_PROFILE.twoCommandEntrypoints,
    ),
    autoRunContinuous: bool(src.autoRunContinuous ?? src.auto_run_continuous, DEFAULT_STANDING_PROFILE.autoRunContinuous),
    zeroLazyExhaustive: bool(src.zeroLazyExhaustive ?? src.zero_lazy_exhaustive, DEFAULT_STANDING_PROFILE.zeroLazyExhaustive),
    proofFirstSixState: bool(src.proofFirstSixState ?? src.proof_first_six_state, DEFAULT_STANDING_PROFILE.proofFirstSixState),
    verbatimFidelityArchival: bool(
      src.verbatimFidelityArchival ?? src.verbatim_fidelity_archival,
      DEFAULT_STANDING_PROFILE.verbatimFidelityArchival,
    ),
    ovtkFullStackSurfaces: arr(
      src.ovtkFullStackSurfaces ?? src.ovtk_full_stack_surfaces,
      DEFAULT_STANDING_PROFILE.ovtkFullStackSurfaces,
    ),
    maxConcurrentSwarm: Number.isFinite(maxSwarm) && maxSwarm > 0 ? maxSwarm : DEFAULT_STANDING_PROFILE.maxConcurrentSwarm,
    autoLearnThreeHostSync: bool(
      src.autoLearnThreeHostSync ?? src.auto_learn_three_host_sync,
      DEFAULT_STANDING_PROFILE.autoLearnThreeHostSync,
    ),
    customNotes: typeof (src.customNotes ?? src.custom_notes) === 'string'
      ? String(src.customNotes ?? src.custom_notes)
      : '',
    updatedAt: typeof (src.updatedAt ?? src.updated_at) === 'string'
      ? String(src.updatedAt ?? src.updated_at)
      : undefined,
  };
}

interface StandingDnaRuleView {
  id: string;
  label: string;
  detail: string;
  enabled: (p: StandingUserProfile) => boolean;
  patch: (next: boolean) => Partial<StandingUserProfile>;
}

const STANDING_DNA_RULES: StandingDnaRuleView[] = [
  {
    id: 'tri-target',
    label: 'Tri-Target Omnia+agy+agy-fast',
    detail: 'Sync upgrades across Omnia, Antigravity, and agy-fast',
    enabled: (p) => p.triTargetSync.length >= 3,
    patch: (next) => ({ triTargetSync: next ? ['omnia', 'agy', 'agy-fast'] : ['omnia'] }),
  },
  {
    id: 'two-cmd',
    label: '2-Cmd /super-plan & /super-run',
    detail: 'Unified two-command lifecycle entrypoints',
    enabled: (p) => p.twoCommandEntrypoints.length >= 2,
    patch: (next) => ({ twoCommandEntrypoints: next ? ['/super-plan', '/super-run'] : [] }),
  },
  {
    id: 'auto-run',
    label: 'Auto-Run Continuous',
    detail: 'Execute end-to-end without mid-run pauses',
    enabled: (p) => p.autoRunContinuous,
    patch: (next) => ({ autoRunContinuous: next }),
  },
  {
    id: 'zero-lazy',
    label: 'Zero-Lazy Exhaustive',
    detail: 'Read full sources line-by-line, 0 skipping/placeholders',
    enabled: (p) => p.zeroLazyExhaustive,
    patch: (next) => ({ zeroLazyExhaustive: next }),
  },
  {
    id: 'proof-first',
    label: 'Proof-First 6-State',
    detail: 'Live receipts + Verified|Partial|Unresolved|Blocked|Next|Limits',
    enabled: (p) => p.proofFirstSixState,
    patch: (next) => ({ proofFirstSixState: next }),
  },
  {
    id: 'archival-fidelity',
    label: '100%-Fidelity Archival [B]',
    detail: 'Preserve full user meaning incl. deferred/sensitive [B] clauses',
    enabled: (p) => p.verbatimFidelityArchival,
    patch: (next) => ({ verbatimFidelityArchival: next }),
  },
  {
    id: 'ovtk-surfaces',
    label: 'OVTK WebApp+CLI+TUI+API+MCP',
    detail: 'Ship full multi-surface parity on every upgrade',
    enabled: (p) => p.ovtkFullStackSurfaces.length >= 5,
    patch: (next) => ({ ovtkFullStackSurfaces: next ? ['web-app', 'cli', 'tui', 'api', 'mcp'] : ['web-app'] }),
  },
  {
    id: 'swarm-learn',
    label: '32-Swarm + Boost + 3-Way /learn',
    detail: '32-concurrent disjoint swarm, Boost & 3-host lesson sync',
    enabled: (p) => p.autoLearnThreeHostSync && p.maxConcurrentSwarm >= 32,
    patch: (next) => ({ autoLearnThreeHostSync: next, maxConcurrentSwarm: next ? 32 : 8 }),
  },
];

export function MissionLifecycleView(props: { embedded?: boolean } = {}) {
  const [activeTab, setActiveTab] = createSignal<LifecycleTab>('mission_os');
  const [kindFilter, setKindFilter] = createSignal<string>('all');
  const [artifacts, setArtifacts] = createSignal<Array<Record<string, unknown>>>([]);
  const [links, setLinks] = createSignal<Array<Record<string, unknown>>>([]);
  const [superState, setSuperState] = createSignal<Record<string, unknown> | null>(null);
  const [superStatus, setSuperStatus] = createSignal<Record<string, unknown> | null>(null);
  const [superCaps, setSuperCaps] = createSignal<Record<string, unknown> | null>(null);
  const [superGoalInput, setSuperGoalInput] = createSignal('');
  const [proceedPolicy, setProceedPolicy] = createSignal<'off' | 'standard' | 'full'>('standard');
  const [superActionBusy, setSuperActionBusy] = createSignal(false);
  const [standingProfile, setStandingProfile] = createSignal<StandingUserProfile>(DEFAULT_STANDING_PROFILE);
  const [profilePath, setProfilePath] = createSignal('~/.omnia/user_profile.json');
  const [profileBusy, setProfileBusy] = createSignal(false);
  const [profileNotesDraft, setProfileNotesDraft] = createSignal('');
  const [lessons, setLessons] = createSignal<Array<Record<string, unknown>>>([]);
  const [gapRadar, setGapRadar] = createSignal<Record<string, unknown> | null>(null);
  const [thinkSessions, setThinkSessions] = createSignal<Array<Record<string, unknown>>>([]);
  const [selectedArt, setSelectedArt] = createSignal<Record<string, unknown> | null>(null);
  const [verifyReport, setVerifyReport] = createSignal<Record<string, unknown> | null>(null);
  const [citationReport, setCitationReport] = createSignal<Record<string, unknown> | null>(null);
  const [citationVerifyBusy, setCitationVerifyBusy] = createSignal(false);
  const [globalSyncBusy, setGlobalSyncBusy] = createSignal(false);
  const [globalSyncReceipt, setGlobalSyncReceipt] = createSignal<Record<string, unknown> | null>(null);
  const [statusNote, setStatusNote] = createSignal('');

  // Artifact upsert form
  const [artKind, setArtKind] = createSignal<string>('goal');
  const [artTitle, setArtTitle] = createSignal('');
  const [artContent, setArtContent] = createSignal('');
  const [linkFrom, setLinkFrom] = createSignal('');
  const [linkTo, setLinkTo] = createSignal('');
  const [linkRel, setLinkRel] = createSignal('satisfies');

  // Handoff form
  const [handoffSummary, setHandoffSummary] = createSignal('');
  const [handoffNext, setHandoffNext] = createSignal('');
  const [handoffNotes, setHandoffNotes] = createSignal('');

  // Learn / Crystallize form
  const [lessonTitle, setLessonTitle] = createSignal('');
  const [lessonBody, setLessonBody] = createSignal('');
  const [lessonScope, setLessonScope] = createSignal<'project' | 'global'>('project');
  const [promoteSlug, setPromoteSlug] = createSignal('');
  const [promoteTrigger, setPromoteTrigger] = createSignal('Use when ');

  // Deep Think form
  const [thinkProblem, setThinkProblem] = createSignal('');
  const [branchLabel, setBranchLabel] = createSignal('Branch B (SOTA)');
  const [branchHyp, setBranchHyp] = createSignal('');
  const [falsifyCheckCmd, setFalsifyCheckCmd] = createSignal('');
  const [falsifyEvidence, setFalsifyEvidence] = createSignal('');
  const [redteamCritique, setRedteamCritique] = createSignal('');
  const [concludeWinner, setConcludeWinner] = createSignal('');
  const [concludeRationale, setConcludeRationale] = createSignal('');
  const [activeThinkId, setActiveThinkId] = createSignal('');
  const [thinkResultPayload, setThinkResultPayload] = createSignal<Record<string, unknown> | null>(null);

  const loadAll = async () => {
    const [
      artRes,
      superRes,
      liveSuperStatusRes,
      liveSuperCapsRes,
      proceedRes,
      profileRes,
      lesRes,
      gapRes,
      thinkRes,
    ] = await Promise.all([
      api.listLifecycleArtifacts(),
      api.getSuperWorkflowState(),
      api.safeJson<Record<string, unknown>>('/api/v5/super/status'),
      api.safeJson<Record<string, unknown>>('/api/v5/super/capabilities'),
      api.safeJson<Record<string, unknown>>('/api/v5/super/proceed'),
      studioV5.superProfile(),
      api.listLearnLessons(),
      api.getLearnGapRadar(),
      api.listThinkSessions(),
    ]);
    if (artRes.ok) {
      const list = (artRes.data.artifacts ?? []) as Array<Record<string, unknown>>;
      setArtifacts(Array.isArray(list) ? list : []);
      const lnk = (artRes.data.links ?? []) as Array<Record<string, unknown>>;
      setLinks(Array.isArray(lnk) ? lnk : []);
      if (Array.isArray(list) && list.length > 0 && !selectedArt()) setSelectedArt(list[0]);
    }
    if (superRes.ok) setSuperState(superRes.data);
    if (liveSuperStatusRes.ok) {
      setSuperStatus(liveSuperStatusRes.data);
      const rawPol = String(
        liveSuperStatusRes.data.autoProceed ?? liveSuperStatusRes.data.auto_proceed ?? '',
      ).toLowerCase();
      if (rawPol === 'off' || rawPol === 'standard' || rawPol === 'full') setProceedPolicy(rawPol);
    }
    if (liveSuperCapsRes.ok) setSuperCaps(liveSuperCapsRes.data);
    if (proceedRes.ok) {
      const rawPol = String(
        proceedRes.data.policy ?? proceedRes.data.autoProceed ?? proceedRes.data.auto_proceed ?? '',
      ).toLowerCase();
      if (rawPol === 'off' || rawPol === 'standard' || rawPol === 'full') setProceedPolicy(rawPol);
    }
    if (profileRes.ok) {
      const normalized = normalizeStandingProfile(profileRes.data);
      setStandingProfile(normalized);
      setProfileNotesDraft(normalized.customNotes ?? '');
      if (typeof profileRes.data.path === 'string' && profileRes.data.path.trim()) {
        setProfilePath(profileRes.data.path);
      }
    }
    if (lesRes.ok) {
      const list = (lesRes.data.lessons ?? []) as Array<Record<string, unknown>>;
      setLessons(Array.isArray(list) ? list : []);
    }
    if (gapRes.ok) setGapRadar(gapRes.data);
    if (thinkRes.ok) {
      const list = (thinkRes.data.sessions ?? []) as Array<Record<string, unknown>>;
      setThinkSessions(Array.isArray(list) ? list : []);
      if (Array.isArray(list) && list.length > 0 && !activeThinkId()) {
        setActiveThinkId(String(list[0].id ?? list[0].thinkId ?? ''));
      }
    }
  };

  const handleUpdateStandingProfile = async (
    patch: Partial<StandingUserProfile>,
    label: string,
  ) => {
    if (profileBusy()) return;
    const optimistic = { ...standingProfile(), ...patch };
    setStandingProfile(optimistic);
    setProfileBusy(true);
    const res = await studioV5.updateSuperProfile(patch);
    setProfileBusy(false);
    if (res.ok) {
      const normalized = normalizeStandingProfile(res.data);
      setStandingProfile(normalized);
      setProfileNotesDraft(normalized.customNotes ?? '');
      if (typeof res.data.path === 'string' && res.data.path.trim()) setProfilePath(res.data.path);
      const msg = `Standing User DNA updated: ${label}`;
      setStatusNote(msg);
      flashNotice(msg);
    } else {
      setStatusNote(`Profile update (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleResetStandingProfile = async () => {
    if (profileBusy()) return;
    setProfileBusy(true);
    const res = await studioV5.resetSuperProfile();
    setProfileBusy(false);
    if (res.ok) {
      const normalized = normalizeStandingProfile(res.data);
      setStandingProfile(normalized);
      setProfileNotesDraft(normalized.customNotes ?? '');
      const msg = 'Standing User DNA Profile reset to all 8 defaults';
      setStatusNote(msg);
      flashNotice(msg);
    } else {
      setStandingProfile(DEFAULT_STANDING_PROFILE);
      setProfileNotesDraft('');
      setStatusNote(`Profile reset (${res.error.code}): ${res.error.message}`);
    }
  };

  const activeDnaCount = createMemo(
    () => STANDING_DNA_RULES.filter((r) => r.enabled(standingProfile())).length,
  );

  const handleLaunchSuperPlan = async () => {
    if (superActionBusy()) return;
    const goal =
      superGoalInput().trim() ||
      String(superStatus()?.activeGoal ?? superStatus()?.active_goal ?? '').trim() ||
      'Unified /super-plan mission architecture';
    setSuperActionBusy(true);
    const res = await api.safeJson<Record<string, unknown>>('/api/v5/super/plan', {
      method: 'POST',
      body: JSON.stringify({
        goal,
        prompt: goal,
        sessionId: activeSessionId(),
        autoProceed: 'off',
        goalPersistence: false,
        tokenBudget: null,
      }),
    });
    setSuperActionBusy(false);
    setProceedPolicy('off');
    if (res.ok) {
      setSuperStatus(res.data);
      const rid = String(res.data.runId ?? res.data.run_id ?? 'super-plan');
      const msg = `Launched /super-plan (${rid}) · autoProceed: off · Spec-Oracle hydrated`;
      setStatusNote(msg);
      flashNotice(msg);
      await loadAll();
    } else {
      setStatusNote(`/super-plan (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleLaunchSuperRun = async () => {
    if (superActionBusy()) return;
    const goal =
      superGoalInput().trim() ||
      String(superStatus()?.activeGoal ?? superStatus()?.active_goal ?? '').trim() ||
      'Autonomous /super-run execution with 3/3 cleanroom audit gate';
    setSuperActionBusy(true);
    const res = await api.safeJson<Record<string, unknown>>('/api/v5/super/run', {
      method: 'POST',
      body: JSON.stringify({
        goal,
        prompt: goal,
        sessionId: activeSessionId(),
        autoProceed: 'full',
        goalPersistence: true,
        approvalMode: 'yolo',
        tokenBudget: null,
        boost: true,
      }),
    });
    setSuperActionBusy(false);
    setProceedPolicy('full');
    if (res.ok) {
      setSuperStatus(res.data);
      const rid = String(res.data.runId ?? res.data.run_id ?? 'super-run');
      const msg = `Launched /super-run (${rid}) · autoProceed: full · YOLO · Swarm 32-Cap · tokenBudget: null`;
      setStatusNote(msg);
      flashNotice(msg);
      await loadAll();
    } else {
      setStatusNote(`/super-run (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleSetProceedPolicy = async (next: 'off' | 'standard' | 'full') => {
    if (superActionBusy()) return;
    setProceedPolicy(next);
    setSuperActionBusy(true);
    const res = await api.safeJson<Record<string, unknown>>('/api/v5/super/proceed', {
      method: 'POST',
      body: JSON.stringify({
        policy: next,
        autoProceed: next,
        sessionId: activeSessionId(),
      }),
    });
    setSuperActionBusy(false);
    if (res.ok) {
      const msg = `AutoProceedPolicy -> ${next.toUpperCase()}`;
      setStatusNote(msg);
      flashNotice(msg);
      await loadAll();
    } else {
      setStatusNote(`AutoProceedPolicy (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleCancelSuperRun = async () => {
    if (superActionBusy()) return;
    const runId = String(superStatus()?.runId ?? superStatus()?.run_id ?? '').trim() || undefined;
    setSuperActionBusy(true);
    const res = await api.safeJson<Record<string, unknown>>('/api/v5/super/cancel', {
      method: 'POST',
      body: JSON.stringify({ runId, sessionId: activeSessionId() }),
    });
    setSuperActionBusy(false);
    if (res.ok) {
      setSuperStatus(res.data);
      const marker = String(res.data.marker ?? '<!-- GOAL_CANCELLED -->');
      const msg = `Active Super run cancelled ${marker}`;
      setStatusNote(msg);
      flashNotice(msg);
      await loadAll();
    } else {
      setStatusNote(`Cancel Super run (${res.error.code}): ${res.error.message}`);
    }
  };

  const superSummary = createMemo(() => {
    const st = superStatus() ?? superState() ?? {};
    const caps = superCaps() ?? {};
    const mode = String(st.mode ?? st.state ?? 'ready');
    const phase = String(st.phase ?? 'idle');
    const runId = String(st.runId ?? st.run_id ?? '');
    const auditStreak = Number(st.auditStreak ?? st.audit_streak ?? 0) || 0;
    const goalPersistence = Boolean(st.goalPersistence ?? st.goal_persistence ?? mode.toLowerCase().includes('run'));
    const activeGoal = String(st.activeGoal ?? st.active_goal ?? st.goal ?? '');
    const crates = Number(caps.crates ?? 18) || 18;
    const agentTools = Number(caps.agentTools ?? caps.agent_tools ?? 42) || 42;
    const computerTools = Number(caps.computerTools ?? caps.computer_tools ?? 21) || 21;
    const steers = Array.isArray(st.steers) ? st.steers.length : Number(st.steers ?? 0) || 0;
    return {
      mode,
      phase,
      runId,
      auditStreak,
      goalPersistence,
      activeGoal,
      crates,
      agentTools,
      computerTools,
      steers,
    };
  });

  onMount(() => {
    void loadAll();
  });

  createEffect(() => {
    lifecycleRefreshSeq();
    void loadAll();
  });

  const filteredArtifacts = createMemo(() => {
    const f = kindFilter();
    if (f === 'all') return artifacts();
    return artifacts().filter((a) => String(a.kind ?? '').toLowerCase() === f);
  });

  const todoArtifacts = createMemo(() =>
    artifacts().filter((a) => String(a.kind ?? '').toLowerCase() === 'todo'),
  );
  const dodArtifacts = createMemo(() =>
    artifacts().filter((a) => String(a.kind ?? '').toLowerCase() === 'dod'),
  );

  const selectedThinkSession = createMemo(() =>
    thinkSessions().find((s) => String(s.id ?? s.thinkId ?? '') === activeThinkId()) ?? null,
  );

  const handleUpsertArtifact = async () => {
    if (!artTitle().trim()) return;
    const res = await api.upsertLifecycleArtifact({
      kind: artKind(),
      title: artTitle().trim(),
      content: artContent().trim() || `# ${artTitle().trim()}\n`,
      projectToDisk: true,
    });
    if (res.ok) {
      setArtTitle('');
      setArtContent('');
      setStatusNote(`Saved ${artKind()} artifact (SQLite WAL + atomic LF)`);
      await loadAll();
    } else {
      setStatusNote(`Upsert error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleLinkArtifacts = async () => {
    if (!linkFrom().trim() || !linkTo().trim()) return;
    const res = await api.linkLifecycleArtifacts(linkFrom().trim(), linkTo().trim(), linkRel());
    setStatusNote(res.ok ? `Linked ${linkFrom()} -[${linkRel()}]-> ${linkTo()}` : `Link error (${res.error.code})`);
    await loadAll();
  };

  const handleVerifySelected = async () => {
    const art = selectedArt();
    if (!art) return;
    const res = await api.verifyLifecycleArtifact(
      String(art.content ?? art.body ?? ''),
      `${String(art.kind ?? 'artifact')}.md`,
    );
    setVerifyReport(res.ok ? res.data : { error: res.error.code, message: res.error.message });
    setStatusNote(res.ok ? 'Deterministic artifact verification complete' : `Verify (${res.error.code})`);
  };

  const handleVerifyCitations = async () => {
    const art = selectedArt();
    if (!art || citationVerifyBusy()) return;
    const text = String(art.content ?? art.body ?? '').trim();
    if (!text) return;
    setCitationVerifyBusy(true);
    const res = await api.safeJson<Record<string, unknown>>('/api/v5/research/verify-citations', {
      method: 'POST',
      body: JSON.stringify({ draft: text, text, strict: true }),
    });
    setCitationVerifyBusy(false);
    if (res.ok) {
      setCitationReport(res.data);
      const isValid = res.data.valid === true || res.data.ok === true;
      setStatusNote(
        isValid
          ? '4-Layer EN+VN citation verification passed'
          : '4-Layer citation verification flagged unverified claims',
      );
    } else {
      setCitationReport({ ok: false, error: res.error.code, message: res.error.message });
      setStatusNote(`Citation verify (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleSyncGlobalLessons = async () => {
    if (globalSyncBusy()) return;
    setGlobalSyncBusy(true);
    const res = await api.safeJson<Record<string, unknown>>('/api/v5/learn/sync-global', {
      method: 'POST',
      body: JSON.stringify({}),
    });
    setGlobalSyncBusy(false);
    if (res.ok) {
      setGlobalSyncReceipt(res.data);
      const count = res.data.syncedCount ?? res.data.synced ?? res.data.total ?? '';
      const msg = `Global Lessons synced${count !== '' ? ` (${String(count)} entries)` : ''}`;
      setStatusNote(msg);
      flashNotice(msg);
      await loadAll();
    } else {
      setGlobalSyncReceipt({ ok: false, error: res.error.code, message: res.error.message });
      setStatusNote(`Global lessons sync (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleCaptureLesson = async () => {
    if (!lessonTitle().trim() || !lessonBody().trim()) return;
    const res = await api.captureLearnLesson({
      title: lessonTitle().trim(),
      lesson: lessonBody().trim(),
      scope: lessonScope(),
    });
    if (res.ok) {
      setLessonTitle('');
      setLessonBody('');
      setStatusNote(`Captured ${lessonScope()} lesson`);
      await loadAll();
    } else {
      setStatusNote(`Learn error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handlePromoteLesson = async (lessonId: string) => {
    const slug = promoteSlug().trim() || `omnia-lesson-${lessonId.slice(0, 8)}`;
    const trigger = promoteTrigger().trim().startsWith('Use when')
      ? promoteTrigger().trim()
      : `Use when ${promoteTrigger().trim() || 'applying this verified engineering pattern'}`;
    const res = await api.promoteLessonToSkill(lessonId, slug, trigger);
    setStatusNote(res.ok ? `Crystallized lesson -> skill "${slug}"` : `Promote error (${res.error.code}): ${res.error.message}`);
    flashNotice(res.ok ? `Crystallized skill ${slug}` : `Promote note: ${res.error.message}`);
    await loadAll();
  };

  const handleStartThink = async () => {
    if (!thinkProblem().trim()) return;
    const res = await api.startThinkSession(activeSessionId(), thinkProblem().trim(), 'max');
    if (res.ok) {
      setThinkProblem('');
      setThinkResultPayload(res.data);
      const tid = String((res.data.session as Record<string, unknown> | undefined)?.id ?? res.data.thinkId ?? '');
      if (tid) setActiveThinkId(tid);
      setStatusNote('Started multi-hypothesis Deep Think session');
      await loadAll();
    } else {
      setStatusNote(`Think error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleAddBranch = async () => {
    if (!activeThinkId() || !branchHyp().trim()) return;
    const res = await api.addThinkBranch(activeThinkId(), branchLabel().trim(), branchHyp().trim());
    if (res.ok) {
      setBranchHyp('');
      setThinkResultPayload(res.data);
      setStatusNote(`Added hypothesis branch "${branchLabel()}"`);
      await loadAll();
    } else {
      setStatusNote(`Branch error (${res.error.code}): ${res.error.message}`);
    }
  };

  const isVi = () => langPref() === 'vi';

  return (
    <div
      data-testid="lifecycle-workbench"
      class="h-full w-full flex flex-col min-w-0 min-h-0 overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
    >
      {/* PR#1 52px Topbar (standalone) OR Embedded Sub-Tab Bar (inside Agents -> Lifecycle) */}
      <Show
        when={!props.embedded}
        fallback={
          <div class="px-6 border-b border-[var(--line-1)] bg-[var(--bg)] flex flex-wrap items-center justify-between gap-3 shrink-0">
            <nav class="tabs border-b-0" role="tablist" aria-label="Mission Lifecycle Tabs">
              <button
                type="button"
                role="tab"
                class="tab"
                aria-selected={activeTab() === 'mission_os'}
                onClick={() => setActiveTab('mission_os')}
              >
                <BookMarked class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Mission OS (12 Tạo phẩm)' : 'Mission OS (12 Artifacts)'}</span>
              </button>
              <button
                type="button"
                role="tab"
                class="tab"
                aria-selected={activeTab() === 'think'}
                onClick={() => setActiveTab('think')}
              >
                <Brain class="w-3.5 h-3.5" />
                <span>Deep Think</span>
              </button>
              <button
                type="button"
                role="tab"
                class="tab"
                aria-selected={activeTab() === 'learn'}
                onClick={() => setActiveTab('learn')}
              >
                <GraduationCap class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Học 3 Chiều' : '3-Way Learn'}</span>
              </button>
              <button
                type="button"
                role="tab"
                class="tab"
                aria-selected={activeTab() === 'super_engine'}
                onClick={() => setActiveTab('super_engine')}
              >
                <Rocket class="w-3.5 h-3.5" />
                <span>Super-Run Engine</span>
              </button>
            </nav>

            <div class="flex items-center gap-2 py-1.5">
              <Show when={statusNote()}>
                <span class="chip chip--accent truncate max-w-[260px]">
                  {maskText(statusNote(), privacyMask())}
                </span>
              </Show>
              <span class="chip chip--mono tabular-nums">artifacts:{artifacts().length}</span>
              <span class="chip chip--mono tabular-nums">links:{links().length}</span>
              <button
                type="button"
                data-testid="lifecycle-sync-global-header-btn"
                disabled={globalSyncBusy()}
                onClick={() => void handleSyncGlobalLessons()}
                class="btn btn--sm"
              >
                <GraduationCap class="w-3.5 h-3.5" />
                <span>{globalSyncBusy() ? 'Syncing...' : 'Sync 3-Way Lessons'}</span>
              </button>
              <button
                type="button"
                onClick={() => void loadAll()}
                class="btn btn--ghost btn--icon btn--sm"
                title="Refresh lifecycle state"
              >
                <RefreshCw class="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        }
      >
        <header class="topbar">
          <div class="flex items-center gap-3 min-w-0 flex-1">
            <button
              type="button"
              class="om-icon-btn md:hidden shrink-0"
              aria-label={isVi() ? 'Mở thanh bên' : 'Open sidebar'}
              onClick={() => setSidebarOpen(true)}
            >
              <PanelLeft class="w-4 h-4" />
            </button>

            <h1 class="topbar__title shrink-0">{isVi() ? 'Vòng đời' : 'Lifecycle'}</h1>

            <nav class="tabs border-b-0 self-stretch items-stretch ml-1" role="tablist" aria-label="Mission Lifecycle Tabs">
              <button
                type="button"
                role="tab"
                class="tab h-auto"
                aria-selected={activeTab() === 'mission_os'}
                onClick={() => setActiveTab('mission_os')}
              >
                <BookMarked class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Mission OS (12 Tạo phẩm)' : 'Mission OS (12 Artifacts)'}</span>
              </button>
              <button
                type="button"
                role="tab"
                class="tab h-auto"
                aria-selected={activeTab() === 'think'}
                onClick={() => setActiveTab('think')}
              >
                <Brain class="w-3.5 h-3.5" />
                <span>Deep Think</span>
              </button>
              <button
                type="button"
                role="tab"
                class="tab h-auto"
                aria-selected={activeTab() === 'learn'}
                onClick={() => setActiveTab('learn')}
              >
                <GraduationCap class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Học 3 Chiều' : '3-Way Learn'}</span>
              </button>
              <button
                type="button"
                role="tab"
                class="tab h-auto"
                aria-selected={activeTab() === 'super_engine'}
                onClick={() => setActiveTab('super_engine')}
              >
                <Rocket class="w-3.5 h-3.5" />
                <span>Super-Run Engine</span>
              </button>
            </nav>
          </div>

          <div class="flex items-center gap-2 shrink-0">
            <Show when={statusNote()}>
              <span class="chip chip--accent hidden xl:inline-flex truncate max-w-[240px]">
                {maskText(statusNote(), privacyMask())}
              </span>
            </Show>
            <span class="chip chip--mono tabular-nums hidden lg:inline-flex">artifacts:{artifacts().length}</span>
            <span class="chip chip--mono tabular-nums hidden lg:inline-flex">links:{links().length}</span>
            <button
              type="button"
              data-testid="lifecycle-sync-global-header-btn"
              disabled={globalSyncBusy()}
              onClick={() => void handleSyncGlobalLessons()}
              class="btn btn--sm"
            >
              <GraduationCap class="w-3.5 h-3.5" />
              <span>{globalSyncBusy() ? 'Syncing...' : 'Sync 3-Way Lessons'}</span>
            </button>
            <button
              type="button"
              onClick={() => void loadAll()}
              class="btn btn--ghost btn--icon"
              title="Refresh lifecycle state"
            >
              <RefreshCw class="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              class="btn btn--ghost btn--sm hidden md:inline-flex"
              onClick={() => setCommandPaletteOpen(true)}
            >
              <span>{isVi() ? 'Lệnh' : 'Commands'}</span>
              <span class="kbd">Ctrl K</span>
            </button>
          </div>
        </header>
      </Show>

      {/* Main Content Area */}
      <div class="flex-1 min-h-0 overflow-y-auto px-6 py-5">
        <div class="max-w-[1240px] mx-auto space-y-6 pb-12">
          {/* TAB 1: Mission OS (12 Artifacts, Todo & DoD, Handoff) */}
          <Show when={activeTab() === 'mission_os'}>
            <div class="space-y-6">
              {/* Kind Filter Strip */}
              <div class="seg flex-wrap">
                <button
                  type="button"
                  onClick={() => setKindFilter('all')}
                  aria-pressed={kindFilter() === 'all'}
                  class="seg__item font-mono text-[12px]"
                >
                  all ({artifacts().length})
                </button>
                <For each={ARTIFACT_KINDS}>
                  {(k) => {
                    const cnt = () => artifacts().filter((a) => String(a.kind ?? '').toLowerCase() === k).length;
                    return (
                      <button
                        type="button"
                        onClick={() => setKindFilter(k)}
                        aria-pressed={kindFilter() === k}
                        class="seg__item font-mono text-[12px] uppercase"
                      >
                        {k} ({cnt()})
                      </button>
                    );
                  }}
                </For>
              </div>

              {/* 2-Column Artifacts List + Artifact Preview & Verifier */}
              <div class="grid grid-cols-1 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)] gap-5">
                {/* Left: Upsert + Artifact List Card */}
                <section class="space-y-5 min-w-0">
                  <div class="card">
                    <div class="card__header">
                      <h2 class="card__title">
                        Create / Update Cross-Linked Artifact (SQLite WAL + Atomic LF)
                      </h2>
                    </div>
                    <div class="card__body space-y-3">
                      <div class="grid grid-cols-1 sm:grid-cols-[150px_1fr] gap-2">
                        <select
                          aria-label="Artifact Kind"
                          value={artKind()}
                          onChange={(e) => setArtKind(e.currentTarget.value)}
                          class="select uppercase font-mono text-[12px]"
                        >
                          <For each={ARTIFACT_KINDS}>{(k) => <option value={k}>{k}</option>}</For>
                        </select>
                        <input
                          type="text"
                          placeholder="Title (e.g. GOAL-01 Deep Research Default-ON)"
                          value={artTitle()}
                          onInput={(e) => setArtTitle(e.currentTarget.value)}
                          class="input"
                        />
                      </div>
                      <textarea
                        rows={3}
                        placeholder="Markdown content (supports [[wiki-links]], AC-1..N, and 6-state receipts)..."
                        value={artContent()}
                        onInput={(e) => setArtContent(e.currentTarget.value)}
                        class="textarea font-mono text-[12px]"
                      />
                      <div class="flex justify-end">
                        <button type="button" onClick={() => void handleUpsertArtifact()} class="btn btn--primary">
                          <Plus class="w-3.5 h-3.5" />
                          <span>Save Artifact</span>
                        </button>
                      </div>
                    </div>
                  </div>

                  {/* PR#1 Artifact Inventory Card */}
                  <div class="card">
                    <div class="card__header">
                      <h2 class="card__title">Artifacts</h2>
                      <span class="chip tabular-nums">{filteredArtifacts().length}</span>
                    </div>
                    <div class="divide-y divide-[var(--line-1)] max-h-80 overflow-y-auto">
                      <Show
                        when={filteredArtifacts().length > 0}
                        fallback={
                          <div class="p-4 text-[12.5px] text-[var(--text-3)]">
                            No artifacts match this filter yet. Create a Goal, Spec, Blueprint, Plan, Todo, or DoD gate above.
                          </div>
                        }
                      >
                        <For each={filteredArtifacts()}>
                          {(art) => {
                            const isSelected = () => selectedArt() === art;
                            return (
                              <button
                                type="button"
                                onClick={() => setSelectedArt(art)}
                                class="w-full py-3 px-4 text-left flex items-center justify-between gap-3 cursor-pointer transition-colors border-0"
                                style={{
                                  background: isSelected() ? 'var(--accent-soft)' : 'transparent',
                                  'box-shadow': isSelected() ? 'inset 2px 0 0 var(--accent)' : 'none',
                                }}
                              >
                                <div class="min-w-0">
                                  <div class="flex items-center gap-2">
                                    <span class="chip chip--mono uppercase">
                                      {String(art.kind ?? 'artifact')}
                                    </span>
                                    <span class="font-medium text-[13.5px] text-[var(--text-1)] truncate">
                                      {maskText(String(art.title ?? art.id ?? 'Untitled'), privacyMask())}
                                    </span>
                                  </div>
                                  <div class="text-[11.5px] font-mono text-[var(--text-3)] truncate mt-1">
                                    id:{String(art.id ?? '')} · status:{String(art.status ?? 'active')}
                                  </div>
                                </div>
                                <span class="status status--ok shrink-0">
                                  {String(art.receiptState ?? art.status ?? 'active')}
                                </span>
                              </button>
                            );
                          }}
                        </For>
                      </Show>
                    </div>
                  </div>
                </section>

                {/* Right: Selected Artifact Preview, 4-Layer Citation Verifier & Bidirectional Links */}
                <section class="space-y-5 min-w-0">
                  <div class="card">
                    <div class="card__header">
                      <h2 class="card__title">Artifact Preview &amp; Verification</h2>
                      <div class="flex items-center gap-1.5">
                        <button
                          type="button"
                          data-testid="lifecycle-verify-citations-btn"
                          disabled={citationVerifyBusy() || !selectedArt()}
                          onClick={() => void handleVerifyCitations()}
                          class="btn btn--sm"
                        >
                          <FileCheck2 class="w-3.5 h-3.5" />
                          <span>{citationVerifyBusy() ? 'Checking...' : '4-Layer Citations'}</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => void handleVerifySelected()}
                          class="btn btn--sm"
                        >
                          <ShieldCheck class="w-3.5 h-3.5" />
                          <span>Verify Artifact</span>
                        </button>
                      </div>
                    </div>
                    <div class="card__body space-y-3">
                      <Show
                        when={selectedArt()}
                        fallback={<div class="py-4 text-[12.5px] text-[var(--text-3)]">Select an artifact to inspect.</div>}
                      >
                        {(art) => (
                          <div
                            class="om-prose p-4 rounded-[10px] border border-[var(--line-1)] bg-[var(--code-bg)] max-h-64 overflow-y-auto text-[13px]"
                            innerHTML={renderRichMarkdown(maskText(String(art().content ?? art().body ?? ''), privacyMask()))}
                          />
                        )}
                      </Show>

                      <Show when={verifyReport()}>
                        <StructuredPayloadView data={verifyReport()} title="Deterministic Artifact Verifier" />
                      </Show>

                      <Show when={citationReport()}>
                        <div data-testid="lifecycle-citation-report">
                          <StructuredPayloadView data={citationReport()} title="4-Layer Citation Audit" />
                        </div>
                      </Show>
                    </div>
                  </div>

                  {/* Bidirectional Artifact Links Card */}
                  <div class="card">
                    <div class="card__header">
                      <h2 class="card__title flex items-center gap-1.5">
                        <Link2 class="w-3.5 h-3.5" />
                        <span>Bidirectional Artifact Links</span>
                      </h2>
                      <span class="chip tabular-nums">{links().length}</span>
                    </div>
                    <div class="card__body space-y-3">
                      <div class="flex flex-wrap items-center gap-2">
                        <input
                          type="text"
                          placeholder="from_id"
                          value={linkFrom()}
                          onInput={(e) => setLinkFrom(e.currentTarget.value)}
                          class="input flex-1 min-w-[90px] font-mono text-[12px]"
                        />
                        <select
                          aria-label="Link Relation"
                          value={linkRel()}
                          onChange={(e) => setLinkRel(e.currentTarget.value)}
                          class="select w-32 font-mono text-[12px]"
                        >
                          <option value="satisfies">satisfies</option>
                          <option value="blocks">blocks</option>
                          <option value="derived_from">derived_from</option>
                          <option value="supersedes">supersedes</option>
                          <option value="learned_from">learned_from</option>
                          <option value="cites">cites</option>
                        </select>
                        <input
                          type="text"
                          placeholder="to_id"
                          value={linkTo()}
                          onInput={(e) => setLinkTo(e.currentTarget.value)}
                          class="input flex-1 min-w-[90px] font-mono text-[12px]"
                        />
                        <button
                          type="button"
                          data-testid="lifecycle-link-btn"
                          onClick={() => void handleLinkArtifacts()}
                          class="btn btn--sm"
                        >
                          Link
                        </button>
                      </div>
                      <div class="divide-y divide-[var(--line-1)] max-h-36 overflow-y-auto text-[12px] font-mono">
                        <For each={links()}>
                          {(l) => (
                            <div class="py-1.5 flex items-center justify-between gap-2">
                              <span class="truncate">{String(l.fromId ?? l.from_id)}</span>
                              <span class="chip chip--mono">{String(l.relation)}</span>
                              <span class="truncate">{String(l.toId ?? l.to_id)}</span>
                            </div>
                          )}
                        </For>
                      </div>
                    </div>
                  </div>
                </section>
              </div>

              {/* Todo Checklist, Receipt-Gated DoD & Atomic Handoff Row */}
              <div class="grid grid-cols-1 lg:grid-cols-3 gap-5">
                <section class="card min-w-0">
                  <div class="card__header">
                    <h3 class="card__title flex items-center gap-1.5">
                      <CheckSquare class="w-4 h-4 text-[var(--text-2)]" />
                      <span>Todo Checklist</span>
                    </h3>
                    <span class="chip tabular-nums">{todoArtifacts().length}</span>
                  </div>
                  <div class="card__body divide-y divide-[var(--line-1)] max-h-56 overflow-y-auto text-[12.5px]">
                    <Show
                      when={todoArtifacts().length > 0}
                      fallback={
                        <div class="py-2 text-[12px] text-[var(--text-3)]">
                          Create a `todo` artifact above to manage checklist items.
                        </div>
                      }
                    >
                      <For each={todoArtifacts()}>
                        {(todo) => {
                          const tid = String(todo.id ?? '');
                          const st = String(todo.status ?? 'pending');
                          return (
                            <div class="py-2.5 flex items-center justify-between gap-2">
                              <span class="truncate font-medium">{String(todo.title ?? tid)}</span>
                              <div class="seg shrink-0">
                                {(['pending', 'in_progress', 'done'] as const).map((nextSt) => (
                                  <button
                                    type="button"
                                    aria-pressed={st === nextSt}
                                    class="seg__item text-[11px] px-2"
                                    onClick={async () => {
                                      await api.updateLifecycleTodo(tid, nextSt);
                                      await loadAll();
                                    }}
                                  >
                                    {nextSt}
                                  </button>
                                ))}
                              </div>
                            </div>
                          );
                        }}
                      </For>
                    </Show>
                  </div>
                </section>

                <section class="card min-w-0">
                  <div class="card__header">
                    <h3 class="card__title flex items-center gap-1.5">
                      <CheckCircle2 class="w-4 h-4 text-[var(--ok)]" />
                      <span>Receipt-Gated DoD</span>
                    </h3>
                    <span class="chip tabular-nums">{dodArtifacts().length}</span>
                  </div>
                  <div class="card__body divide-y divide-[var(--line-1)] max-h-56 overflow-y-auto text-[12.5px]">
                    <Show
                      when={dodArtifacts().length > 0}
                      fallback={
                        <div class="py-2 text-[12px] text-[var(--text-3)]">
                          Every Verified DoD gate requires an execution receipt.
                        </div>
                      }
                    >
                      <For each={dodArtifacts()}>
                        {(g) => {
                          const gid = String(g.id ?? '');
                          return (
                            <div class="py-2.5 flex items-center justify-between gap-2">
                              <div class="min-w-0">
                                <div class="font-medium truncate">{String(g.title ?? gid)}</div>
                                <div class="text-[11px] font-mono text-[var(--text-3)]">
                                  status:{String(g.status ?? 'pending')}
                                </div>
                              </div>
                              <button
                                type="button"
                                class="btn btn--sm shrink-0"
                                onClick={async () => {
                                  await api.updateLifecycleDod(gid, 'verified', `verified-ui-${Date.now()}`);
                                  await loadAll();
                                }}
                              >
                                Mark Verified
                              </button>
                            </div>
                          );
                        }}
                      </For>
                    </Show>
                  </div>
                </section>

                <section class="card min-w-0">
                  <div class="card__header">
                    <h3 class="card__title flex items-center gap-1.5">
                      <GitBranch class="w-4 h-4 text-[var(--text-2)]" />
                      <span>Atomic Handoff &amp; Checkpoint</span>
                    </h3>
                  </div>
                  <div class="card__body space-y-2.5">
                    <input
                      type="text"
                      placeholder="Completed verified summary..."
                      value={handoffSummary()}
                      onInput={(e) => setHandoffSummary(e.currentTarget.value)}
                      class="input text-[12.5px]"
                    />
                    <input
                      type="text"
                      placeholder="Next executable atomic action..."
                      value={handoffNext()}
                      onInput={(e) => setHandoffNext(e.currentTarget.value)}
                      class="input text-[12.5px]"
                    />
                    <input
                      type="text"
                      placeholder="Optional AGENT_NOTES..."
                      value={handoffNotes()}
                      onInput={(e) => setHandoffNotes(e.currentTarget.value)}
                      class="input font-mono text-[12px]"
                    />
                    <button
                      type="button"
                      class="btn btn--primary btn--block"
                      onClick={async () => {
                        const r = await api.writeLifecycleHandoff(
                          handoffSummary().trim() || 'Checkpoint updated',
                          handoffNext().trim() || 'Resume remaining open gates',
                          handoffNotes().trim() || undefined,
                        );
                        setStatusNote(r.ok ? 'Handoff checkpoint written atomically' : `Handoff (${r.error.code})`);
                        await loadAll();
                      }}
                    >
                      Write Atomic Handoff
                    </button>
                  </div>
                </section>
              </div>
            </div>
          </Show>

          {/* TAB 2: Deep Think (`/api/v5/think/*`) */}
          <Show when={activeTab() === 'think'}>
            <div class="grid grid-cols-1 lg:grid-cols-2 gap-5">
              <section class="card min-w-0">
                <div class="card__header">
                  <div>
                    <h2 class="card__title">Deep Think Deliberation Engine</h2>
                    <p class="text-[12px] text-[var(--text-3)] m-0">
                      Multi-hypothesis exploration, executable falsification, and adversarial red-teaming.
                    </p>
                  </div>
                </div>
                <div class="card__body space-y-4">
                  {/* Start Think Session */}
                  <div class="flex gap-2">
                    <input
                      type="text"
                      placeholder="Frame complex engineering, math, or concurrency problem..."
                      value={thinkProblem()}
                      onInput={(e) => setThinkProblem(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') void handleStartThink();
                      }}
                      class="input flex-1"
                    />
                    <button type="button" onClick={() => void handleStartThink()} class="btn btn--primary shrink-0">
                      Start Think
                    </button>
                  </div>

                  {/* Add Branch / Falsify / Red-Team / Conclude */}
                  <div class="divide-y divide-[var(--line-1)] border-t border-b border-[var(--line-1)]">
                    <div class="py-3.5 space-y-2">
                      <div class="flex items-center justify-between text-[12.5px]">
                        <span class="font-medium text-[var(--text-1)]">1. Add Hypothesis Branch</span>
                        <span class="chip chip--mono">
                          thinkId:{activeThinkId() || 'none'}
                        </span>
                      </div>
                      <div class="grid grid-cols-1 sm:grid-cols-[150px_1fr_auto] gap-2">
                        <input
                          type="text"
                          value={branchLabel()}
                          onInput={(e) => setBranchLabel(e.currentTarget.value)}
                          class="input text-[12.5px]"
                        />
                        <input
                          type="text"
                          placeholder="Alternative hypothesis or contrarian design..."
                          value={branchHyp()}
                          onInput={(e) => setBranchHyp(e.currentTarget.value)}
                          class="input text-[12.5px]"
                        />
                        <button type="button" onClick={() => void handleAddBranch()} class="btn">
                          Add Branch
                        </button>
                      </div>
                    </div>

                    <div class="py-3.5 space-y-2">
                      <div class="text-[12.5px] font-medium text-[var(--text-1)]">
                        2. Record Executable Falsification (`/api/v5/think/falsify`)
                      </div>
                      <div class="grid grid-cols-1 sm:grid-cols-[1fr_1fr_auto] gap-2">
                        <input
                          type="text"
                          placeholder="Check command / invariant test..."
                          value={falsifyCheckCmd()}
                          onInput={(e) => setFalsifyCheckCmd(e.currentTarget.value)}
                          class="input font-mono text-[12px]"
                        />
                        <input
                          type="text"
                          placeholder="Observed evidence receipt..."
                          value={falsifyEvidence()}
                          onInput={(e) => setFalsifyEvidence(e.currentTarget.value)}
                          class="input text-[12.5px]"
                        />
                        <button
                          type="button"
                          class="btn"
                          onClick={async () => {
                            if (!activeThinkId()) return;
                            const r = await api.recordThinkFalsification(
                              activeThinkId(),
                              branchLabel(),
                              falsifyCheckCmd().trim() || 'cargo test',
                              true,
                              falsifyEvidence().trim() || 'passed',
                            );
                            setThinkResultPayload(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                            await loadAll();
                          }}
                        >
                          Record Falsification
                        </button>
                      </div>
                    </div>

                    <div class="py-3.5 space-y-2">
                      <div class="text-[12.5px] font-medium text-[var(--text-1)]">
                        3. Adversarial Red-Team &amp; Conclusion (`/api/v5/think/redteam`, `/conclude`)
                      </div>
                      <div class="flex gap-2">
                        <input
                          type="text"
                          placeholder="Adversarial critique or failure mode..."
                          value={redteamCritique()}
                          onInput={(e) => setRedteamCritique(e.currentTarget.value)}
                          class="input flex-1 text-[12.5px]"
                        />
                        <button
                          type="button"
                          class="btn shrink-0"
                          onClick={async () => {
                            if (!activeThinkId() || !redteamCritique().trim()) return;
                            const r = await api.recordThinkRedteam(
                              activeThinkId(),
                              'adversarial-critic',
                              redteamCritique().trim(),
                              true,
                            );
                            setThinkResultPayload(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                            setRedteamCritique('');
                            await loadAll();
                          }}
                        >
                          Red-Team
                        </button>
                      </div>
                      <div class="grid grid-cols-1 sm:grid-cols-[150px_1fr_auto] gap-2 pt-1">
                        <input
                          type="text"
                          placeholder="Winning branch..."
                          value={concludeWinner()}
                          onInput={(e) => setConcludeWinner(e.currentTarget.value)}
                          class="input text-[12.5px]"
                        />
                        <input
                          type="text"
                          placeholder="Synthesis rationale..."
                          value={concludeRationale()}
                          onInput={(e) => setConcludeRationale(e.currentTarget.value)}
                          class="input text-[12.5px]"
                        />
                        <button
                          type="button"
                          class="btn btn--primary"
                          onClick={async () => {
                            if (!activeThinkId()) return;
                            const r = await api.concludeThinkSession(
                              activeThinkId(),
                              concludeWinner().trim() || branchLabel(),
                              concludeRationale().trim() || 'Falsification survived',
                            );
                            setThinkResultPayload(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                            await loadAll();
                          }}
                        >
                          Conclude
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              </section>

              {/* Right: Persisted Deep Think Sessions + StructuredPayloadView */}
              <section class="card min-w-0">
                <div class="card__header">
                  <h2 class="card__title">Persisted Deep Think Sessions</h2>
                  <span class="chip tabular-nums">{thinkSessions().length}</span>
                </div>
                <div class="card__body space-y-4">
                  <div class="divide-y divide-[var(--line-1)] border-t border-b border-[var(--line-1)] max-h-64 overflow-y-auto">
                    <Show
                      when={thinkSessions().length > 0}
                      fallback={
                        <div class="py-4 text-[12.5px] text-[var(--text-3)]">
                          No Deep Think sessions recorded yet. Start one on the left.
                        </div>
                      }
                    >
                      <For each={thinkSessions()}>
                        {(ts) => {
                          const tid = String(ts.id ?? ts.thinkId ?? '');
                          const isSelected = () => activeThinkId() === tid;
                          return (
                            <button
                              type="button"
                              onClick={() => setActiveThinkId(tid)}
                              class="w-full py-3 px-2 text-left flex items-center justify-between gap-3 cursor-pointer border-0"
                              style={{
                                background: isSelected() ? 'var(--accent-soft)' : 'transparent',
                                'box-shadow': isSelected() ? 'inset 2px 0 0 var(--accent)' : 'none',
                              }}
                            >
                              <div class="min-w-0">
                                <div class="font-medium text-[13.5px] text-[var(--text-1)] truncate">
                                  {String(ts.problem ?? tid)}
                                </div>
                                <div class="text-[11.5px] font-mono text-[var(--text-3)]">
                                  id:{tid} · stage:{String(ts.stage ?? 'active')} · branches:
                                  {Array.isArray(ts.branches) ? ts.branches.length : 0}
                                </div>
                              </div>
                            </button>
                          );
                        }}
                      </For>
                    </Show>
                  </div>

                  <StructuredPayloadView
                    data={selectedThinkSession() ?? thinkResultPayload()}
                    title="Deep Think Session Payload"
                  />
                </div>
              </section>
            </div>
          </Show>

          {/* TAB 3: 3-Way Learn (`/api/v5/learn/*`) */}
          <Show when={activeTab() === 'learn'}>
            <div class="grid grid-cols-1 lg:grid-cols-2 gap-5">
              <section class="card min-w-0">
                <div class="card__header">
                  <div>
                    <h2 class="card__title">
                      3-Way Auto-Learn &amp; Lesson Crystallizer ({lessons().length})
                    </h2>
                    <p class="text-[12px] text-[var(--text-3)] m-0">
                      Mirrors validated lessons atomically across Omnia, Antigravity, and Codex.
                    </p>
                  </div>
                  <button
                    type="button"
                    data-testid="lifecycle-sync-global-btn"
                    disabled={globalSyncBusy()}
                    onClick={() => void handleSyncGlobalLessons()}
                    class="btn btn--sm"
                  >
                    <RefreshCw class="w-3.5 h-3.5" />
                    <span>{globalSyncBusy() ? 'Syncing...' : 'Sync Global'}</span>
                  </button>
                </div>

                <div class="card__body space-y-4">
                  <div class="grid grid-cols-1 sm:grid-cols-[1fr_140px] gap-2">
                    <input
                      type="text"
                      placeholder="Lesson title..."
                      value={lessonTitle()}
                      onInput={(e) => setLessonTitle(e.currentTarget.value)}
                      class="input"
                    />
                    <select
                      aria-label="Lesson Scope"
                      value={lessonScope()}
                      onChange={(e) => setLessonScope(e.currentTarget.value as 'project' | 'global')}
                      class="select text-[12.5px]"
                    >
                      <option value="project">Project Tier-1</option>
                      <option value="global">Global Tier-2</option>
                    </select>
                  </div>

                  <textarea
                    rows={2}
                    placeholder="Reusable verified pitfall, invariant, or workflow lesson..."
                    value={lessonBody()}
                    onInput={(e) => setLessonBody(e.currentTarget.value)}
                    class="textarea"
                  />

                  <div class="flex items-center justify-between gap-2">
                    <div class="flex items-center gap-2 flex-1">
                      <input
                        type="text"
                        placeholder="Target skill slug (e.g. win32-dpi-guard)"
                        value={promoteSlug()}
                        onInput={(e) => setPromoteSlug(e.currentTarget.value)}
                        class="input font-mono text-[12px]"
                      />
                      <input
                        type="text"
                        placeholder="Use when ..."
                        value={promoteTrigger()}
                        onInput={(e) => setPromoteTrigger(e.currentTarget.value)}
                        class="input text-[12px]"
                      />
                    </div>
                    <button type="button" onClick={() => void handleCaptureLesson()} class="btn btn--primary shrink-0">
                      Capture Lesson
                    </button>
                  </div>

                  <Show when={globalSyncReceipt()}>
                    <div data-testid="lifecycle-global-sync-receipt">
                      <StructuredPayloadView data={globalSyncReceipt()} title="Global Sync Receipt" />
                    </div>
                  </Show>

                  <div class="divide-y divide-[var(--line-1)] border-t border-b border-[var(--line-1)] max-h-72 overflow-y-auto">
                    <For each={lessons()}>
                      {(l) => {
                        const lid = String(l.id ?? '');
                        return (
                          <div class="py-3 flex items-start justify-between gap-3">
                            <div class="min-w-0">
                              <div class="font-medium text-[13.5px] text-[var(--text-1)]">
                                {String(l.title ?? lid)}
                              </div>
                              <div class="text-[12px] text-[var(--text-2)] line-clamp-2">
                                {String(l.lesson ?? l.content ?? '')}
                              </div>
                            </div>
                            <button
                              type="button"
                              onClick={() => void handlePromoteLesson(lid)}
                              class="btn btn--sm shrink-0"
                            >
                              Crystallize -&gt; Skill
                            </button>
                          </div>
                        );
                      }}
                    </For>
                  </div>
                </div>
              </section>

              <section class="card min-w-0">
                <div class="card__header">
                  <h2 class="card__title">Skill Gap Radar &amp; Semantic Overlap Telemetry</h2>
                </div>
                <div class="card__body">
                  <StructuredPayloadView
                    data={gapRadar() ?? { gaps: [] }}
                    title={langPref() === 'vi' ? 'Radar Lỗ hổng Kỹ năng' : 'Skill Gap Radar'}
                  />
                </div>
              </section>
            </div>
          </Show>

          {/* TAB 4: Super-Run Engine (`/api/v5/super/*` + Standing User DNA Profile) */}
          <Show when={activeTab() === 'super_engine'}>
            <div data-testid="super-command-center" class="space-y-5">
              {/* 4 PR#1 Summary Tiles */}
              <div
                data-testid="super-capability-pills"
                class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3"
              >
                <div class="card card--pad space-y-1">
                  <div class="text-[12px] text-[var(--text-3)]">Workflow Mode</div>
                  <div
                    data-testid="super-mode-badge"
                    class="text-[20px] font-semibold tracking-tight font-mono uppercase text-[var(--text-1)]"
                  >
                    {superSummary().mode} · {superSummary().phase}
                  </div>
                  <div class="text-[11.5px] font-mono text-[var(--text-3)]">
                    tokenBudget: null · steers:{superSummary().steers}
                  </div>
                </div>

                <div class="card card--pad space-y-1">
                  <div class="text-[12px] text-[var(--text-3)]">Cleanroom Audit Streak</div>
                  <div
                    data-testid="super-audit-streak"
                    class="text-[22px] font-semibold tabular-nums"
                    style={{
                      color: superSummary().auditStreak >= 3 ? 'var(--ok)' : 'var(--text-1)',
                    }}
                  >
                    {superSummary().auditStreak} / 3
                  </div>
                  <div class="text-[11.5px] font-mono text-[var(--text-3)]">
                    Goal Persist: {superSummary().goalPersistence ? 'ON' : 'STANDBY'}
                  </div>
                </div>

                <div class="card card--pad space-y-1">
                  <div class="text-[12px] text-[var(--text-3)]">Workspace &amp; Tools</div>
                  <div class="text-[22px] font-semibold tabular-nums text-[var(--text-1)]">
                    {superSummary().crates} Crates
                  </div>
                  <div class="text-[11.5px] font-mono text-[var(--text-3)]">
                    {superSummary().agentTools}+{superSummary().computerTools} Tools · Swarm 32-Cap
                  </div>
                </div>

                <div class="card card--pad space-y-1.5">
                  <div class="text-[12px] text-[var(--text-3)]">AutoProceedPolicy</div>
                  <div
                    data-testid="super-proceed-selector"
                    class="seg"
                    title="POST /api/v5/super/proceed — AutoProceedPolicy"
                  >
                    {(['off', 'standard', 'full'] as const).map((pol) => (
                      <button
                        type="button"
                        class="seg__item"
                        data-proceed-policy={pol}
                        aria-pressed={proceedPolicy() === pol}
                        disabled={superActionBusy()}
                        onClick={() => void handleSetProceedPolicy(pol)}
                      >
                        {pol === 'off' ? 'Off' : pol === 'standard' ? 'Standard' : 'Full'}
                      </button>
                    ))}
                  </div>
                </div>
              </div>

              {/* Mission Goal Launcher Card */}
              <section class="card">
                <div class="card__header">
                  <h2 class="card__title">Unified `/super-plan` &amp; `/super-run` Launcher</h2>
                  <Show when={superSummary().activeGoal}>
                    <span class="chip chip--mono truncate max-w-[360px]">
                      Active Goal: {maskText(superSummary().activeGoal, privacyMask())}
                    </span>
                  </Show>
                </div>
                <div class="card__body flex flex-wrap items-center gap-2">
                  <input
                    type="text"
                    data-testid="super-goal-input"
                    placeholder="Enter mission goal for /super-plan or /super-run..."
                    value={superGoalInput()}
                    onInput={(e) => setSuperGoalInput(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                      if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                        e.preventDefault();
                        void handleLaunchSuperRun();
                      }
                    }}
                    class="input flex-1 min-w-[220px]"
                  />
                  <button
                    type="button"
                    data-testid="super-launch-plan-btn"
                    disabled={superActionBusy()}
                    onClick={() => void handleLaunchSuperPlan()}
                    class="btn"
                  >
                    <Compass class="w-3.5 h-3.5" />
                    <span>Launch /super-plan</span>
                  </button>
                  <button
                    type="button"
                    data-testid="super-launch-run-btn"
                    disabled={superActionBusy()}
                    onClick={() => void handleLaunchSuperRun()}
                    class="btn btn--primary"
                  >
                    <Rocket class="w-3.5 h-3.5" />
                    <span>Launch /super-run</span>
                  </button>
                  <button
                    type="button"
                    data-testid="super-cancel-run-btn"
                    disabled={superActionBusy()}
                    onClick={() => void handleCancelSuperRun()}
                    class="btn btn--danger"
                  >
                    <Square class="w-3.5 h-3.5" />
                    <span>Cancel Run</span>
                  </button>
                </div>
              </section>

              {/* Standing User DNA Profile Card */}
              <section data-testid="standing-user-dna-card" class="card">
                <div class="card__header flex-wrap">
                  <div class="flex items-center gap-2.5">
                    <Fingerprint class="w-4 h-4 text-[var(--ok)]" />
                    <div>
                      <h2 class="card__title">
                        Standing User DNA Profile (8 Permanent Principles)
                      </h2>
                      <p class="text-[12px] font-mono text-[var(--text-3)] m-0">
                        {maskText(profilePath(), privacyMask())} ·{' '}
                        <span data-testid="standing-dna-count-badge">
                          {standingProfile().alwaysOn ? `ALWAYS-ON · ${activeDnaCount()}/8` : `PAUSED · ${activeDnaCount()}/8`}
                        </span>
                      </p>
                    </div>
                  </div>

                  <div class="flex items-center gap-3">
                    <label class="flex items-center gap-2 text-[12.5px] text-[var(--text-2)]">
                      <span>Always-On</span>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={standingProfile().alwaysOn}
                        data-testid="standing-dna-always-on-toggle"
                        disabled={profileBusy()}
                        onClick={() =>
                          void handleUpdateStandingProfile(
                            { alwaysOn: !standingProfile().alwaysOn },
                            `Always-On -> ${!standingProfile().alwaysOn ? 'ON' : 'OFF'}`,
                          )
                        }
                        class="om-switch"
                      >
                        <span class="om-switch-thumb" />
                      </button>
                    </label>
                    <button
                      type="button"
                      data-testid="standing-dna-reset-btn"
                      disabled={profileBusy()}
                      onClick={() => void handleResetStandingProfile()}
                      class="btn btn--sm"
                    >
                      <RotateCcw class="w-3 h-3" />
                      <span>Reset Defaults</span>
                    </button>
                  </div>
                </div>

                <div class="card__body space-y-4">
                  <div class="divide-y divide-[var(--line-1)] border-t border-b border-[var(--line-1)]">
                    <For each={STANDING_DNA_RULES}>
                      {(rule) => {
                        const isOn = () => rule.enabled(standingProfile());
                        return (
                          <div class="py-3 flex items-center justify-between gap-4">
                            <div class="min-w-0">
                              <div class="text-[13.5px] font-medium text-[var(--text-1)]">{rule.label}</div>
                              <div class="text-[12px] text-[var(--text-2)]">{rule.detail}</div>
                            </div>
                            <button
                              type="button"
                              role="switch"
                              aria-checked={isOn()}
                              data-testid={`standing-dna-rule-${rule.id}`}
                              disabled={profileBusy()}
                              onClick={() =>
                                void handleUpdateStandingProfile(
                                  rule.patch(!isOn()),
                                  `${rule.label} -> ${!isOn() ? 'ON' : 'OFF'}`,
                                )
                              }
                              class="om-switch"
                            >
                              <span class="om-switch-thumb" />
                            </button>
                          </div>
                        );
                      }}
                    </For>
                  </div>

                  <div class="flex items-center gap-2">
                    <input
                      type="text"
                      data-testid="standing-dna-notes-input"
                      aria-label="Standing User DNA custom notes"
                      placeholder="Optional persistent customStanding notes injected with User DNA..."
                      value={profileNotesDraft()}
                      onInput={(e) => setProfileNotesDraft(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.isComposing || e.keyCode === 229 || e.key === 'Process') return;
                        if (e.key === 'Enter') {
                          e.preventDefault();
                          void handleUpdateStandingProfile({ customNotes: profileNotesDraft() }, 'Custom Notes');
                        }
                      }}
                      class="input flex-1 font-mono text-[12px]"
                    />
                    <button
                      type="button"
                      data-testid="standing-dna-notes-save"
                      disabled={profileBusy()}
                      onClick={() =>
                        void handleUpdateStandingProfile({ customNotes: profileNotesDraft() }, 'Custom Notes')
                      }
                      class="btn"
                    >
                      Save Notes
                    </button>
                  </div>
                </div>
              </section>

              <StructuredPayloadView
                data={{
                  superStatus: superStatus() ?? { mode: 'ready', autoProceed: proceedPolicy(), tokenBudget: null },
                  capabilities: superCaps() ?? { crates: 18, agentTools: 42, computerTools: 21 },
                  workflowState: superState() ?? { state: 'ready', tokenBudget: null },
                }}
                title="Super-Plan / Super-Run Telemetry Payload"
              />
            </div>
          </Show>
        </div>
      </div>
    </div>
  );
}
