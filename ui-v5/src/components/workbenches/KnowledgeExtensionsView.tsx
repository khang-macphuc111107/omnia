import { For, Show, createMemo, createSignal, onMount } from 'solid-js';
import {
  AlertCircle,
  Check,
  Clock,
  Copy,
  Database,
  Edit3,
  Eye,
  Filter,
  GitBranch,
  Layers,
  Link2,
  PanelLeft,
  Pin,
  Play,
  Plug,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldCheck,
  Stethoscope,
  Trash2,
  Wrench,
  X,
} from 'lucide-solid';
import { api } from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { fmtDateTime, fmtNumber, fmtRelative, langPref } from '@/i18n';
import {
  flashNotice,
  openCitationSource,
  openSourcePreview,
  privacyMask,
  setCommandPaletteOpen,
  setSidebarOpen,
} from '@/state/studio';
import { sha256HexSync } from '@/utils/crypto';
import { maskText } from '@/utils/privacy';

type KnowledgeTab = 'memory' | 'skills' | 'rag' | 'extensions';
type MemoryTier = 'Durable' | 'Working';

interface NamespaceNode {
  path: string;
  name: string;
  depth: number;
  count: number;
}

interface NormalizedMemoryEntry {
  id: string;
  namespace: string;
  key: string;
  tier: MemoryTier;
  content: string;
  links: string[];
  contentSha256: string;
  updatedAt: number;
  raw: Record<string, unknown>;
}

interface ErasureReceiptItem {
  receiptId: string;
  erasedId: string;
  namespace: string;
  previousDigestSha256: string;
  erasedAt: number;
  verifiedPlaintextFree: boolean;
}

interface NormalizedSkillCard {
  name: string;
  category: string;
  description: string;
  path: string;
  score: number;
  tier: 'hot' | 'cold';
  raw: Record<string, unknown>;
}

interface DagStageView {
  stage: string;
  label: string;
  skills: string[];
  purpose: string;
}

const SKILL_QUICK_CHIPS: Array<{ id: string; labelVi: string; labelEn: string; query: string }> = [
  { id: 'rust', labelVi: 'Rust / C++ native', labelEn: 'Rust / C++ native', query: 'rust' },
  { id: 'graph', labelVi: 'Đồ thị', labelEn: 'Graph', query: 'graph' },
  { id: 'steer', labelVi: 'Steer', labelEn: 'Steer', query: 'steer' },
  { id: 'clean', labelVi: 'Dọn dẹp', labelEn: 'Clean-up', query: 'clean' },
  { id: 'vi', labelVi: 'Tiếng Việt', labelEn: 'Vietnamese', query: 'vietnamese' },
];

const RAG_SAMPLES: Array<{ id: string; labelVi: string; labelEn: string; query: string }> = [
  {
    id: 'vi-uia',
    labelVi: 'VI · Modal #32770 UIA',
    labelEn: 'VI · Modal #32770 UIA',
    query: 'Tại sao cửa sổ modal #32770 cần WH_CBT hook để UIA InvokePattern chạy nền ổn định?',
  },
  {
    id: 'en-wal',
    labelVi: 'EN · SQLite WAL lease',
    labelEn: 'EN · SQLite WAL lease',
    query: 'How does the SQLite WAL session lease keep two processes from writing the same session?',
  },
  {
    id: 'vi-sha',
    labelVi: 'VI · Khử trùng lặp SHA-256',
    labelEn: 'VI · SHA-256 dedupe',
    query: 'Khử trùng lặp tệp đính kèm bằng SHA-256 hoạt động thế nào trong composer?',
  },
];

const BILINGUAL_SKILL_EXAMPLES = [
  'kiểm chứng bảo mật + sha256',
  'tải xuống đa luồng range hls',
  'nghiên cứu trích dẫn rag',
  'deep think falsify redteam',
  'wcag contrast ui audit',
];

const STARTUP_TOKEN_CEILING = 1000;

function foldText(s: string): string {
  return s
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .toLowerCase();
}

function shortSha(sha: string): string {
  const value = String(sha || '');
  return value.length > 14 ? `${value.slice(0, 8)}…${value.slice(-4)}` : value || '—';
}

function extractWikiLinks(content: string, existing?: unknown): string[] {
  const out = new Set<string>();
  if (Array.isArray(existing)) {
    for (const item of existing) {
      const s = String(item ?? '').trim();
      if (s) out.add(s);
    }
  }
  const re = /\[\[([a-zA-Z0-9._/-]+)\]\]/g;
  let match: RegExpExecArray | null = re.exec(content);
  while (match) {
    if (match[1]) out.add(match[1]);
    match = re.exec(content);
  }
  return Array.from(out);
}

function buildNamespaceTree(entries: NormalizedMemoryEntry[]): NamespaceNode[] {
  const counts = new Map<string, number>();
  for (const entry of entries) {
    const segments = String(entry.namespace || '')
      .split('/')
      .filter(Boolean);
    for (let i = 1; i <= segments.length; i += 1) {
      const path = segments.slice(0, i).join('/');
      counts.set(path, (counts.get(path) || 0) + 1);
    }
  }
  return Array.from(counts.entries())
    .map(([path, count]) => {
      const segments = path.split('/');
      return {
        path,
        name: segments[segments.length - 1] || path,
        depth: segments.length - 1,
        count,
      };
    })
    .sort((a, b) => a.path.localeCompare(b.path));
}

function inNamespace(entry: NormalizedMemoryEntry, path: string): boolean {
  if (!path) return true;
  return entry.namespace === path || entry.namespace.startsWith(`${path}/`);
}

function formatStageLabel(stageKey: string, idx: number): string {
  const low = stageKey.toLowerCase();
  if (low.includes('preflight') || idx === 0) return 'Stage 1 · Preflight & Framing';
  if (low.includes('domain') || low.includes('execution') || idx === 1) return 'Stage 2 · Domain Execution';
  if (low.includes('verif') || idx === 2) return 'Stage 3 · Verification Gate';
  if (low.includes('receipt') || low.includes('handoff') || idx === 3) return 'Stage 4 · Receipt & Handoff';
  return stageKey;
}

export function KnowledgeExtensionsView() {
  const tr = (vi: string, en: string) => (langPref() === 'vi' ? vi : en);

  const [tab, setTab] = createSignal<KnowledgeTab>('memory');

  // ---------------------------------------------------------------------------
  // 1. Memory State (PR#1 3-Column Namespace Tree + Cards + Erasure Receipts + Form)
  // ---------------------------------------------------------------------------
  const [memories, setMemories] = createSignal<Array<Record<string, unknown>>>([]);
  const [nsFilter, setNsFilter] = createSignal<string>('');
  const [memSearch, setMemSearch] = createSignal<string>('');
  const [ns, setNs] = createSignal<string>('');
  const [memKey, setMemKey] = createSignal<string>('');
  const [memTier, setMemTier] = createSignal<MemoryTier>('Durable');
  const [memVal, setMemVal] = createSignal<string>('');
  const [editingId, setEditingId] = createSignal<string>('');
  const [flashEntryId, setFlashEntryId] = createSignal<string>('');
  const [erasureReceipts, setErasureReceipts] = createSignal<ErasureReceiptItem[]>([]);
  const [erasureReceipt, setErasureReceipt] = createSignal<Record<string, unknown> | null>(null);
  const [engineQuery, setEngineQuery] = createSignal<string>('');
  const [engineBank, setEngineBank] = createSignal<string>('hipporag');
  const [engineResult, setEngineResult] = createSignal<Record<string, unknown> | null>(null);
  const [memNote, setMemNote] = createSignal<string>('');
  const [memLoading, setMemLoading] = createSignal<boolean>(false);

  // ---------------------------------------------------------------------------
  // 2. Skills State (PR#1 Centered 1080px Grid + Cold Vault 1,001 Toggle + 4-Stage DAG)
  // ---------------------------------------------------------------------------
  const [skillQuery, setSkillQuery] = createSignal<string>('');
  const [skills, setSkills] = createSignal<Array<Record<string, unknown>>>([]);
  const [includeColdVault, setIncludeColdVault] = createSignal<boolean>(false);
  const [vaultQuery, setVaultQuery] = createSignal<string>('');
  const [vaultTierFilter, setVaultTierFilter] = createSignal<'all' | 'hot' | 'cold'>('all');
  const [vaultItems, setVaultItems] = createSignal<Array<Record<string, unknown>>>([]);
  const [vaultTotal, setVaultTotal] = createSignal<number>(0);
  const [selectedSkillDetail, setSelectedSkillDetail] = createSignal<Record<string, unknown> | null>(null);
  const [dagQuery, setDagQuery] = createSignal<string>('kiểm chứng bảo mật + rust build');
  const [dagResult, setDagResult] = createSignal<Record<string, unknown> | null>(null);
  const [routeMatches, setRouteMatches] = createSignal<Array<Record<string, unknown>>>([]);
  const [pipelines, setPipelines] = createSignal<Array<Record<string, unknown>>>([]);
  const [pipelineFilter, setPipelineFilter] = createSignal<string>('');
  const [doctorResult, setDoctorResult] = createSignal<Record<string, unknown> | null>(null);
  const [showCodifier, setShowCodifier] = createSignal<boolean>(false);
  const [codifySlug, setCodifySlug] = createSignal<string>('');
  const [codifyDesc, setCodifyDesc] = createSignal<string>('Use when ');
  const [codifyCategory, setCodifyCategory] = createSignal<string>('engineering');
  const [codifyBody, setCodifyBody] = createSignal<string>('');
  const [codifyResult, setCodifyResult] = createSignal<Record<string, unknown> | null>(null);
  const [vaultNote, setVaultNote] = createSignal<string>('');

  // ---------------------------------------------------------------------------
  // 3. RAG Planner State (PR#1 Uncertainty Meter, Triggers, Sub-queries, Cited & Unused)
  // ---------------------------------------------------------------------------
  const [ragQuery, setRagQuery] = createSignal<string>('');
  const [ragScopeFilter, setRagScopeFilter] = createSignal<'local_global' | 'local' | 'global'>('local_global');
  const [ragTopK, setRagTopK] = createSignal<number>(8);
  const [ragResult, setRagResult] = createSignal<Record<string, unknown> | null>(null);
  const [ragSources, setRagSources] = createSignal<Array<Record<string, unknown>>>([]);
  const [ragStatus, setRagStatus] = createSignal<string>('');
  const [ragInvalid, setRagInvalid] = createSignal<boolean>(false);
  const [ragLoading, setRagLoading] = createSignal<boolean>(false);
  const [showIngestForm, setShowIngestForm] = createSignal<boolean>(false);
  const [ingestUrl, setIngestUrl] = createSignal<string>('https://docs.example.org/spec');
  const [ingestTitle, setIngestTitle] = createSignal<string>('');
  const [ingestTier, setIngestTier] = createSignal<'local' | 'global'>('local');
  const [ingestBody, setIngestBody] = createSignal<string>('');

  // ---------------------------------------------------------------------------
  // 4. Extensions State (MCP Servers, Cordis Plugins, Lifecycle Hooks, Workflow Recipes)
  // ---------------------------------------------------------------------------
  const [mcpServers, setMcpServers] = createSignal<Array<Record<string, unknown>>>([]);
  const [mcpName, setMcpName] = createSignal<string>('');
  const [mcpEndpoint, setMcpEndpoint] = createSignal<string>('');
  const [mcpToolQuery, setMcpToolQuery] = createSignal<string>('');
  const [hooks, setHooks] = createSignal<Array<Record<string, unknown>>>([]);
  const [recipes, setRecipes] = createSignal<Array<Record<string, unknown>>>([]);
  const [cordis, setCordis] = createSignal<Array<Record<string, unknown>>>([]);
  const [extPreview, setExtPreview] = createSignal<Record<string, unknown> | null>(null);
  const [extNote, setExtNote] = createSignal<string>('');

  // ---------------------------------------------------------------------------
  // Derived Memos
  // ---------------------------------------------------------------------------
  const normalizedMemories = createMemo<NormalizedMemoryEntry[]>(() =>
    memories().map((m, idx) => {
      const namespace = String(m.namespace ?? 'workspace/architecture').trim() || 'default';
      const key = String(m.key ?? m.id ?? `entry-${idx + 1}`).trim();
      const id = String(m.id ?? `${namespace}/${key}`);
      const content = String(m.content ?? m.value ?? '');
      const rawTier = String(m.tier ?? 'Durable');
      const tier: MemoryTier = rawTier.toLowerCase() === 'working' ? 'Working' : 'Durable';
      const contentSha256 =
        String(m.contentSha256 ?? m.content_sha256 ?? m.sha256 ?? '') ||
        sha256HexSync(`${namespace}:${key}:${content}`);
      const updatedAt = Number(m.updatedAt ?? m.updated_at ?? Date.now());
      return {
        id,
        namespace,
        key,
        tier,
        content,
        links: extractWikiLinks(content, m.links),
        contentSha256,
        updatedAt,
        raw: m,
      };
    }),
  );

  const namespaceTree = createMemo<NamespaceNode[]>(() => buildNamespaceTree(normalizedMemories()));

  const filteredMemories = createMemo<NormalizedMemoryEntry[]>(() => {
    const path = nsFilter();
    const words = foldText(memSearch())
      .split(/\s+/)
      .filter(Boolean);
    return normalizedMemories().filter((entry) => {
      if (!inNamespace(entry, path)) return false;
      if (words.length === 0) return true;
      const hay = foldText(`${entry.id} ${entry.namespace} ${entry.key} ${entry.content} ${entry.tier}`);
      return words.every((w) => hay.includes(w));
    });
  });

  const overwriteWarningId = createMemo<string | null>(() => {
    const n = ns().trim();
    const k = memKey().trim();
    if (!n || !k) return null;
    const candidate = `${n}/${k}`;
    return normalizedMemories().some((e) => e.id === candidate || (`${e.namespace}/${e.key}` === candidate))
      ? candidate
      : null;
  });

  const displayedSkillCards = createMemo<NormalizedSkillCard[]>(() => {
    const q = foldText(skillQuery().trim());
    const sourceList: Array<Record<string, unknown>> = includeColdVault()
      ? [...skills(), ...vaultItems()]
      : skills().length > 0
        ? skills()
        : vaultItems();

    const seen = new Set<string>();
    const cards: NormalizedSkillCard[] = [];
    for (const sk of sourceList) {
      const name = String(sk.name ?? sk.slug ?? sk.id ?? '').trim();
      if (!name || seen.has(name)) continue;
      seen.add(name);
      const tierRaw = String(sk.tier ?? sk.mount ?? (sk.hot ? 'hot' : 'hot')).toLowerCase();
      const tier: 'hot' | 'cold' = tierRaw === 'cold' ? 'cold' : 'hot';
      const category = String(
        sk.category ?? sk.categoryId ?? (tier === 'cold' ? 'Cold Omni Vault (0 tok)' : 'Omnia Curated Skill'),
      );
      const description = String(
        sk.description ?? sk.focus ?? sk.focus_en ?? sk.description_vi ?? sk.summary ?? '',
      );
      const path = String(
        sk.path ?? sk.file ?? (tier === 'cold' ? `omni-deep-1000-catalog.json#${name}` : `//?/D:/Omnia/.agents/skills/${name}/SKILL.md`),
      );
      const score = Number(sk.score ?? 0);
      if (q) {
        const hay = foldText(`${name} ${category} ${description} ${path}`);
        const words = q.split(/\s+/).filter(Boolean);
        if (!words.every((w) => hay.includes(w))) continue;
      }
      cards.push({ name, category, description, path, score, tier, raw: sk });
    }
    return cards;
  });

  const activeSkillCount = createMemo<number>(() => skills().length || 22);

  const startupBudget = createMemo(() => {
    const d = doctorResult();
    const docObj = (d && typeof d.report === 'object' ? (d.report as Record<string, unknown>) : d) ?? {};
    const activeSkillsCount = Number(
      docObj.totalSkills ?? docObj.total_skills ?? skills().length ?? 22,
    );
    const coldCount = Number(
      docObj.coldVaultCount ?? docObj.cold_vault_count ?? (vaultTotal() || 1001),
    );
    const estimatedTok = Number(
      docObj.startupTokensEst ??
        docObj.startup_tokens_est ??
        skills().reduce((acc, sk) => acc + Math.max(12, Number(sk.frontmatter_tokens ?? sk.frontmatterTokens ?? 32)), 0),
    );
    const merkle = String(docObj.merkleRootSha256 ?? docObj.merkle_root_sha256 ?? '');
    const pct = Math.min(100, (estimatedTok / STARTUP_TOKEN_CEILING) * 100);
    return {
      activeSkillsCount,
      coldCount,
      estimatedTok,
      pct,
      underBudget: estimatedTok <= STARTUP_TOKEN_CEILING,
      merkle,
    };
  });

  const parsedDagStages = createMemo<DagStageView[]>(() => {
    const r = dagResult();
    if (!r || r.error) return [];
    const inner = (r.dag && typeof r.dag === 'object' ? (r.dag as Record<string, unknown>) : r) as Record<
      string,
      unknown
    >;
    const raw = inner.stages;
    if (!Array.isArray(raw)) return [];
    return (raw as Array<Record<string, unknown>>).map((s, idx) => {
      const key = String(s.stage ?? s.id ?? `stage_${idx + 1}`);
      return {
        stage: key,
        label: formatStageLabel(key, idx),
        skills: Array.isArray(s.skills) ? (s.skills as unknown[]).map(String) : [],
        purpose: String(s.purpose ?? s.description ?? ''),
      };
    });
  });

  const filteredVaultItems = createMemo(() => {
    const tf = vaultTierFilter();
    return vaultItems().filter((item) => {
      const isHot = String(item.tier ?? item.mount ?? (item.hot ? 'hot' : 'cold')).toLowerCase() === 'hot';
      if (tf === 'hot') return isHot;
      if (tf === 'cold') return !isHot;
      return true;
    });
  });

  const filteredPipelines = createMemo(() => {
    const q = pipelineFilter().trim().toLowerCase();
    if (!q) return pipelines();
    return pipelines().filter((p) => {
      const hay = `${String(p.id ?? '')} ${String(p.title ?? p.name ?? '')} ${String(p.category ?? '')} ${String(p.description ?? '')}`.toLowerCase();
      return hay.includes(q);
    });
  });

  // RAG Planner Normalized View
  const ragPlanView = createMemo(() => {
    const r = ragResult();
    if (!r || r.error) return null;
    const planObj = (r.plan && typeof r.plan === 'object' ? (r.plan as Record<string, unknown>) : r) as Record<
      string,
      unknown
    >;
    const uncertaintyScore = Number(
      planObj.uncertaintyScore ?? planObj.uncertainty_score ?? planObj.uncertainty ?? 0.42,
    );
    const shouldRetrieve =
      typeof planObj.shouldRetrieve === 'boolean'
        ? planObj.shouldRetrieve
        : typeof planObj.should_retrieve === 'boolean'
          ? planObj.should_retrieve
          : uncertaintyScore >= 0.25;
    const language = String(planObj.language ?? planObj.lang ?? (/[àáảãạăắằẳẵặâấầẩẫậđèéẻẽẹêếềểễệìíỉĩịòóỏõọôốồổỗộơớờởỡợùúủũụưứừửữựỳýỷỹỵ]/i.test(ragQuery()) ? 'vi' : 'en'));
    const triggersRaw = planObj.triggers ?? planObj.signals ?? [];
    const triggers = Array.isArray(triggersRaw) ? triggersRaw.map(String) : [];

    const subRaw = planObj.subQueries ?? planObj.sub_queries ?? [];
    const subQueries: Array<{ angle: string; query: string }> = Array.isArray(subRaw)
      ? subRaw.map((sq, i) => {
          if (typeof sq === 'string') return { angle: `sub_query_${i + 1}`, query: sq };
          const rec = (sq && typeof sq === 'object' ? sq : {}) as Record<string, unknown>;
          return {
            angle: String(rec.angle ?? rec.stage ?? `angle_${i + 1}`),
            query: String(rec.query ?? rec.text ?? ''),
          };
        })
      : [];

    const citedRaw = planObj.citedSources ?? planObj.cited_sources ?? r.hits ?? r.results ?? r.chunks ?? [];
    const citedSources: Array<{
      id: string;
      title: string;
      provenance: string;
      score: number;
      locator: string;
      snippet: string;
    }> = Array.isArray(citedRaw)
      ? citedRaw.map((c, idx) => {
          const rec = (c && typeof c === 'object' ? c : {}) as Record<string, unknown>;
          const id = String(rec.citationId ?? rec.citation_id ?? rec.id ?? `S${String(idx + 1).padStart(3, '0')}`);
          return {
            id,
            title: String(rec.title ?? rec.heading ?? id),
            provenance: String(rec.provenance ?? rec.tier ?? 'EXTRACTED').toUpperCase(),
            score: Number(rec.rrfScore ?? rec.rrf_score ?? rec.score ?? 0.85),
            locator: String(rec.locator ?? rec.path ?? rec.url ?? rec.canonicalUrl ?? id),
            snippet: String(rec.snippet ?? rec.excerpt ?? ''),
          };
        })
      : [];

    const unusedRaw = planObj.unusedSources ?? planObj.unused_sources ?? [];
    const unusedSources: Array<{ id: string; title: string; reason: string; locator: string }> = Array.isArray(
      unusedRaw,
    )
      ? unusedRaw.map((u, idx) => {
          const rec = (u && typeof u === 'object' ? u : {}) as Record<string, unknown>;
          return {
            id: String(rec.id ?? `U${idx + 1}`),
            title: String(rec.title ?? rec.id ?? `Source ${idx + 1}`),
            reason: String(rec.reason ?? 'below_relevance_threshold'),
            locator: String(rec.locator ?? rec.path ?? rec.url ?? ''),
          };
        })
      : [];

    return {
      shouldRetrieve,
      uncertaintyScore: Number.isFinite(uncertaintyScore) ? uncertaintyScore : 0,
      uncertaintyPercent: Math.round(Math.min(1, Math.max(0, Number.isFinite(uncertaintyScore) ? uncertaintyScore : 0)) * 100),
      language,
      triggers,
      subQueries,
      citedSources,
      unusedSources,
    };
  });

  // ---------------------------------------------------------------------------
  // Data Loaders
  // ---------------------------------------------------------------------------
  const loadMemories = async () => {
    setMemLoading(true);
    try {
      const res = await api.listMemory('');
      if (res.ok) {
        const data = res.data as Record<string, unknown>;
        if (Array.isArray(data.entries)) setMemories(data.entries);
        if (Array.isArray(data.erasures)) {
          const serverErasures = (data.erasures as Array<Record<string, unknown>>).map((r, i) => ({
            receiptId: String(r.receiptId ?? r.receipt_id ?? `erasure-${i + 1}`),
            erasedId: String(r.erasedId ?? r.erased_id ?? `${r.namespace ?? 'default'}/${r.key ?? ''}`),
            namespace: String(r.namespace ?? 'default'),
            previousDigestSha256: String(r.previousDigestSha256 ?? r.previous_digest_sha256 ?? r.sha256 ?? ''),
            erasedAt: Number(r.erasedAt ?? r.erased_at ?? Date.now()),
            verifiedPlaintextFree: r.verifiedPlaintextFree !== false,
          }));
          setErasureReceipts((prev) => {
            const byId = new Map<string, ErasureReceiptItem>();
            for (const item of [...prev, ...serverErasures]) {
              byId.set(item.receiptId, item);
            }
            return Array.from(byId.values()).sort((a, b) => b.erasedAt - a.erasedAt);
          });
        }
      }
    } finally {
      setMemLoading(false);
    }
  };

  const loadRagSources = async () => {
    const tierParam = ragScopeFilter() === 'local_global' ? '' : ragScopeFilter();
    let res = await api.safeJson<Record<string, unknown>>(
      tierParam ? `/api/v5/rag/sources?tier=${encodeURIComponent(tierParam)}` : '/api/v5/rag/sources',
    );
    if (!res.ok) {
      res = await api.listResearchSources(tierParam);
    }
    if (res.ok) {
      const list = (res.data.sources ?? res.data.items ?? []) as Array<Record<string, unknown>>;
      if (Array.isArray(list)) setRagSources(list);
    }
  };

  const loadSkillVaultData = async (qOverride?: string) => {
    const q = qOverride !== undefined ? qOverride : (vaultQuery() || skillQuery());
    const [skRes, vRes, pRes, dRes] = await Promise.all([
      api.listSkills(q),
      api.searchSkillVault(q, 48),
      api.listSkillPipelines(),
      api.runSkillDoctor(),
    ]);
    if (skRes.ok && Array.isArray(skRes.data.skills)) {
      setSkills(skRes.data.skills);
    }
    if (vRes.ok) {
      const rawCold = (vRes.data.vaultMatches ??
        vRes.data.entries ??
        vRes.data.skills ??
        vRes.data.items ??
        vRes.data.results ??
        []) as Array<Record<string, unknown>>;
      const rawHot = (vRes.data.matches ?? vRes.data.activeSkills ?? []) as Array<Record<string, unknown>>;
      const combined: Array<Record<string, unknown>> = [];
      for (const h of rawHot) {
        const sk = h.skill && typeof h.skill === 'object' ? (h.skill as Record<string, unknown>) : h;
        combined.push({ ...sk, tier: 'hot', score: h.score });
      }
      for (const c of rawCold) {
        const entry = c.entry && typeof c.entry === 'object' ? (c.entry as Record<string, unknown>) : c;
        combined.push({ ...entry, tier: entry.tier ?? 'cold', score: c.score });
      }
      setVaultItems(combined);
      setVaultTotal(Number(vRes.data.vaultTotal ?? vRes.data.totalCount ?? vRes.data.total ?? combined.length));
      if (combined.length > 0 && !selectedSkillDetail()) {
        setSelectedSkillDetail(combined[0]);
      }
    }
    if (pRes.ok) {
      const list = (pRes.data.pipelines ?? pRes.data.items ?? []) as Array<Record<string, unknown>>;
      setPipelines(Array.isArray(list) ? list : []);
    }
    if (dRes.ok) {
      setDoctorResult(dRes.data);
    }
  };

  const loadExtensions = async () => {
    const [sk, mcp, hk, rc, cd] = await Promise.all([
      api.listSkills(''),
      api.listMcp(),
      api.listHooks(),
      api.listRecipes(),
      api.listCordis(),
    ]);
    if (sk.ok && Array.isArray(sk.data.skills)) setSkills(sk.data.skills);
    if (mcp.ok) {
      const list = (mcp.data.servers ?? mcp.data.items ?? []) as Array<Record<string, unknown>>;
      setMcpServers(Array.isArray(list) ? list : []);
    }
    if (hk.ok) {
      const list = (hk.data.hooks ?? hk.data.events ?? hk.data.items ?? []) as Array<Record<string, unknown>>;
      setHooks(Array.isArray(list) ? list : []);
    }
    if (rc.ok) {
      const list = (rc.data.recipes ?? rc.data.items ?? []) as Array<Record<string, unknown>>;
      setRecipes(Array.isArray(list) ? list : []);
    }
    if (cd.ok) {
      const list = (cd.data.plugins ?? cd.data.items ?? []) as Array<Record<string, unknown>>;
      setCordis(Array.isArray(list) ? list : []);
    }
  };

  onMount(() => {
    void loadMemories();
    void loadExtensions();
    void loadSkillVaultData('');
  });

  const switchTab = (next: KnowledgeTab) => {
    setTab(next);
    if (next === 'rag') void loadRagSources();
    if (next === 'skills') {
      void loadSkillVaultData();
      if (!dagResult() && dagQuery().trim()) void handleComposeDag();
    }
    if (next === 'extensions') void loadExtensions();
  };

  const refreshActiveTab = () => {
    const current = tab();
    if (current === 'memory') void loadMemories();
    else if (current === 'skills') void loadSkillVaultData();
    else if (current === 'rag') void loadRagSources();
    else void loadExtensions();
  };

  // ---------------------------------------------------------------------------
  // Memory Handlers
  // ---------------------------------------------------------------------------
  const clearMemoryForm = () => {
    setNs('');
    setMemKey('');
    setMemTier('Durable');
    setMemVal('');
    setEditingId('');
    setMemNote('');
  };

  const handleUpsert = async () => {
    const cleanNs = ns().trim() || 'workspace/architecture';
    const cleanKey = memKey().trim();
    const cleanVal = memVal().trim();
    if (!cleanKey || !cleanVal) {
      setMemNote(tr('Vui lòng nhập Key và Nội dung.', 'Key and Content are required.'));
      return;
    }
    const res = await api.safeJson<Record<string, unknown>>('/api/memory/upsert', {
      method: 'POST',
      body: JSON.stringify({
        namespace: cleanNs,
        key: cleanKey,
        tier: memTier().toLowerCase(),
        content: cleanVal,
        value: cleanVal,
      }),
    });
    if (res.ok) {
      const savedId = `${cleanNs}/${cleanKey}`;
      setFlashEntryId(savedId);
      setTimeout(() => setFlashEntryId(''), 2400);
      setMemKey('');
      setMemVal('');
      setEditingId('');
      setMemNote(tr(`Đã lưu mục bộ nhớ ${savedId}`, `Saved memory entry ${savedId}`));
      await loadMemories();
    } else {
      setMemNote(`${tr('Lỗi lưu', 'Save error')} (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleEditEntry = (entry: NormalizedMemoryEntry) => {
    setNs(entry.namespace);
    setMemKey(entry.key);
    setMemTier(entry.tier);
    setMemVal(entry.content);
    setEditingId(entry.id);
    if (typeof document !== 'undefined') {
      document.getElementById('knowledge-mem-content')?.focus();
    }
  };

  const handleErase = async (entry: NormalizedMemoryEntry) => {
    const digest = entry.contentSha256 || sha256HexSync(`${entry.namespace}:${entry.key}:${entry.content}`);
    const res = await api.eraseMemory(entry.namespace, entry.key, digest);
    if (res.ok) {
      setErasureReceipt(res.data);
      const rawReceipt = (res.data.receipt && typeof res.data.receipt === 'object'
        ? (res.data.receipt as Record<string, unknown>)
        : res.data) as Record<string, unknown>;
      const newReceipt: ErasureReceiptItem = {
        receiptId: String(rawReceipt.receiptId ?? rawReceipt.receipt_id ?? `erasure-${Date.now()}`),
        erasedId: `${entry.namespace}/${entry.key}`,
        namespace: entry.namespace,
        previousDigestSha256: String(
          rawReceipt.previousDigestSha256 ?? rawReceipt.previous_digest_sha256 ?? rawReceipt.sha256 ?? digest,
        ),
        erasedAt: Number(rawReceipt.erasedAt ?? rawReceipt.erased_at ?? Date.now()),
        verifiedPlaintextFree: rawReceipt.verifiedPlaintextFree !== false,
      };
      setErasureReceipts((prev) => [newReceipt, ...prev.filter((x) => x.receiptId !== newReceipt.receiptId)]);
      if (editingId() === entry.id) clearMemoryForm();
      setMemNote(tr(`Đã xoá mật mã ${entry.id}`, `Cryptographically erased ${entry.id}`));
      await loadMemories();
    } else {
      setMemNote(`${tr('Lỗi xoá', 'Erase error')} (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleMemoryOp = async (op: 'retain' | 'recall' | 'reflect', overrideQuery?: string) => {
    const q = (overrideQuery ?? engineQuery()).trim();
    if (!q) return;
    const res =
      op === 'retain'
        ? await api.retainMemory(engineBank(), q, [engineBank()])
        : op === 'recall'
          ? await api.recallMemory(q, 8)
          : await api.reflectMemory(q);
    setEngineResult(res.ok ? res.data : { error: res.error.code, message: res.error.message });
    setMemNote(res.ok ? `Memory ${op} (${engineBank()}) OK` : `${op} error (${res.error.code})`);
  };

  // ---------------------------------------------------------------------------
  // RAG & Skills Handlers
  // ---------------------------------------------------------------------------
  const handleProactiveRagPlan = async () => {
    const q = ragQuery().trim();
    if (!q) {
      setRagInvalid(true);
      if (typeof document !== 'undefined') {
        document.getElementById('knowledge-rag-q')?.focus();
      }
      return;
    }
    setRagInvalid(false);
    setRagLoading(true);
    try {
      const res = await api.planRag(q);
      setRagResult(res.ok ? res.data : { error: res.error.code, message: res.error.message });
      setRagStatus(
        res.ok
          ? tr('Đã phân tích kế hoạch truy xuất RAG song ngữ', 'Computed Bilingual Proactive RAG plan')
          : `Plan error (${res.error.code})`,
      );
    } finally {
      setRagLoading(false);
    }
  };

  const handlePersistentRagQuery = async () => {
    const q = ragQuery().trim();
    if (!q) {
      setRagInvalid(true);
      return;
    }
    setRagInvalid(false);
    setRagLoading(true);
    try {
      const res = await api.queryPersistentRag(q, ragScopeFilter(), ragTopK());
      setRagResult(res.ok ? res.data : { error: res.error.code, message: res.error.message });
      setRagStatus(
        res.ok
          ? `Queried Persistent RAG (${ragScopeFilter()}, top-${ragTopK()})`
          : `RAG error (${res.error.code})`,
      );
      void loadRagSources();
    } finally {
      setRagLoading(false);
    }
  };

  const handleIngestRagDoc = async () => {
    if (!ingestBody().trim()) return;
    const res = await api.ingestResearchDoc({
      url: ingestUrl().trim() || 'https://docs.example.org/note',
      title: ingestTitle().trim() || 'Manual Research Note',
      content: ingestBody().trim(),
      contentType: 'text/markdown',
      tier: ingestTier(),
      queryOrigin: 'knowledge_workbench',
    });
    if (res.ok) {
      setIngestTitle('');
      setIngestBody('');
      setShowIngestForm(false);
      setRagStatus(`Ingested into ${ingestTier().toUpperCase()} RAG vault`);
      await loadRagSources();
    } else {
      setRagStatus(`Ingest error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleComposeDag = async (overrideQuery?: string) => {
    const q = (overrideQuery ?? dagQuery()).trim();
    if (!q) return;
    const [routeRes, dagRes] = await Promise.all([api.routeSkillsBilingual(q, 6), api.composeSkillDag(q)]);
    if (routeRes.ok) {
      const m = (routeRes.data.matches ?? routeRes.data.skills ?? routeRes.data.results ?? []) as Array<
        Record<string, unknown>
      >;
      setRouteMatches(Array.isArray(m) ? m : []);
    }
    if (dagRes.ok) {
      setDagResult(dagRes.data);
      setVaultNote(`Composed 4-stage bilingual DAG for "${q.slice(0, 44)}"`);
    } else {
      setDagResult({ error: dagRes.error.code, message: dagRes.error.message });
      setVaultNote(`DAG error (${dagRes.error.code})`);
    }
  };

  const handleCodifySkill = async (dryRun: boolean) => {
    if (!codifySlug().trim() || !codifyDesc().trim() || !codifyBody().trim()) return;
    const res = await api.safeJson<Record<string, unknown>>('/api/v5/skills/codify', {
      method: 'POST',
      body: JSON.stringify({
        slug: codifySlug().trim(),
        description: codifyDesc().trim(),
        category: codifyCategory().trim() || 'engineering',
        body: codifyBody().trim(),
        bodyMd: codifyBody().trim(),
        body_md: codifyBody().trim(),
        dryRun,
        dry_run: dryRun,
      }),
    });
    setCodifyResult(res.ok ? res.data : { error: res.error.code, message: res.error.message });
    setVaultNote(
      res.ok ? `Skill ${codifySlug()} (${dryRun ? 'dry-run validated' : 'codified'})` : `Codify (${res.error.code})`,
    );
    if (res.ok && !dryRun) {
      void loadSkillVaultData();
      void loadExtensions();
    }
  };

  return (
    <div
      data-testid="knowledge-workbench"
      class="h-full flex flex-col overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
    >
      {/* PR#1 52px Topbar with Inline Animated 2px Amber-Underlined Tabs */}
      <header class="topbar">
        <div class="flex items-center gap-3 min-w-0 self-stretch">
          <button
            type="button"
            class="btn btn--ghost btn--icon md:hidden"
            aria-label={tr('Mở thanh bên', 'Open sidebar')}
            onClick={() => setSidebarOpen(true)}
          >
            <PanelLeft class="w-4 h-4" />
          </button>

          <h1 class="topbar__title">{tr('Tri thức', 'Knowledge')}</h1>

          <div
            class="tabs self-stretch items-stretch border-b-0"
            role="tablist"
            aria-label={tr('Khu vực tri thức', 'Knowledge sections')}
          >
            <button
              type="button"
              role="tab"
              id="knowledge-tab-memory"
              class="tab h-auto"
              aria-selected={tab() === 'memory'}
              onClick={() => switchTab('memory')}
            >
              <Database class="w-3.5 h-3.5" />
              <span>{tr('Bộ nhớ', 'Memory')}</span>
              <span class="text-[var(--fs-xs)] text-[var(--text-3)] tabular-nums">
                {fmtNumber(normalizedMemories().length)}
              </span>
            </button>

            <button
              type="button"
              role="tab"
              id="knowledge-tab-skills"
              class="tab h-auto"
              aria-selected={tab() === 'skills'}
              onClick={() => switchTab('skills')}
            >
              <Layers class="w-3.5 h-3.5" />
              <span>{tr('Kỹ năng', 'Skills')}</span>
              <span class="text-[var(--fs-xs)] text-[var(--text-3)] tabular-nums">
                {fmtNumber(includeColdVault() ? vaultTotal() || 1001 : activeSkillCount())}
              </span>
            </button>

            <button
              type="button"
              role="tab"
              id="knowledge-tab-rag"
              class="tab h-auto"
              aria-selected={tab() === 'rag'}
              onClick={() => switchTab('rag')}
            >
              <Search class="w-3.5 h-3.5" />
              <span>{tr('Hoạch định RAG', 'RAG planner')}</span>
            </button>

            <button
              type="button"
              role="tab"
              id="knowledge-tab-extensions"
              class="tab h-auto"
              aria-selected={tab() === 'extensions'}
              onClick={() => switchTab('extensions')}
            >
              <Plug class="w-3.5 h-3.5" />
              <span>{tr('Tiện ích & MCP', 'Extensions')}</span>
            </button>
          </div>
        </div>

        <div class="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            class="btn btn--ghost btn--icon"
            aria-label={tr('Làm mới', 'Refresh')}
            title={tr('Làm mới', 'Refresh')}
            onClick={refreshActiveTab}
          >
            <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': memLoading() || ragLoading() }} />
          </button>
          <button
            type="button"
            class="btn btn--ghost btn--sm hidden md:inline-flex"
            onClick={() => setCommandPaletteOpen(true)}
          >
            <span>{tr('Lệnh', 'Commands')}</span>
            <kbd class="kbd">Ctrl K</kbd>
          </button>
        </div>
      </header>

      {/* =====================================================================
          TAB 1: MEMORY (PIXEL-FAITHFUL TO 06_pr1_knowledge_memory_dark.png)
          ===================================================================== */}
      <Show when={tab() === 'memory'}>
        <div
          class="flex flex-1 min-w-0 min-h-0 flex-col xl:flex-row overflow-y-auto xl:overflow-hidden"
          role="tabpanel"
          aria-labelledby="knowledge-tab-memory"
        >
          {/* Left 240px --surface-1 Namespace Tree (collapses to <select> below xl) */}
          <nav
            class="hidden xl:flex flex-col w-[240px] shrink-0 gap-0.5 p-3 border-r border-[var(--line-1)] bg-[var(--surface-1)] overflow-y-auto"
            aria-label="Namespace"
          >
            <span class="px-2 pt-1 pb-2 text-[var(--fs-xs)] font-semibold text-[var(--text-3)]">
              Namespace
            </span>
            <button
              type="button"
              class="nav-item"
              aria-current={nsFilter() === '' ? 'page' : undefined}
              data-active={nsFilter() === '' ? 'true' : 'false'}
              onClick={() => setNsFilter('')}
            >
              <span class="truncate">{tr('Tất cả', 'All')}</span>
              <span class="ml-auto text-[var(--fs-xs)] text-[var(--text-3)] tabular-nums">
                {fmtNumber(normalizedMemories().length)}
              </span>
            </button>

            <For each={namespaceTree()}>
              {(node) => (
                <button
                  type="button"
                  class="nav-item"
                  aria-current={nsFilter() === node.path ? 'page' : undefined}
                  data-active={nsFilter() === node.path ? 'true' : 'false'}
                  style={{ 'padding-left': `${8 + node.depth * 14}px` }}
                  onClick={() => setNsFilter(node.path)}
                >
                  <span class={node.depth > 0 ? 'font-mono text-[var(--fs-xs)] truncate' : 'truncate'}>
                    {node.name}
                  </span>
                  <span class="ml-auto text-[var(--fs-xs)] text-[var(--text-3)] tabular-nums">
                    {fmtNumber(node.count)}
                  </span>
                </button>
              )}
            </For>
          </nav>

          {/* Center Scrolling Memory Entries List + Erasure Receipts */}
          <section
            class="flex-1 min-w-0 min-h-0 xl:overflow-y-auto"
            aria-label={tr('Các mục bộ nhớ', 'Memory entries')}
          >
            <div class="flex flex-col gap-4 py-5 px-6 pb-8">
              {/* List Header Row */}
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-3">
                  <h2 class="text-[var(--fs-md)] font-semibold text-[var(--text-1)]">
                    {tr(
                      `${fmtNumber(filteredMemories().length)} mục`,
                      `${fmtNumber(filteredMemories().length)} ${filteredMemories().length === 1 ? 'entry' : 'entries'}`,
                    )}
                  </h2>
                  <Show when={memNote()}>
                    <span class="text-[var(--fs-xs)] font-mono text-[var(--text-3)]">{memNote()}</span>
                  </Show>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  {/* Responsive Namespace <select> on narrow screens */}
                  <select
                    aria-label="Namespace"
                    value={nsFilter()}
                    onChange={(e) => setNsFilter(e.currentTarget.value)}
                    class="select xl:hidden w-auto max-w-[220px]"
                  >
                    <option value="">
                      {tr('Tất cả', 'All')} ({fmtNumber(normalizedMemories().length)})
                    </option>
                    <For each={namespaceTree()}>
                      {(n) => (
                        <option value={n.path}>
                          {'\u00A0\u00A0'.repeat(n.depth)}
                          {n.name} ({fmtNumber(n.count)})
                        </option>
                      )}
                    </For>
                  </select>

                  <div class="relative w-[260px] max-w-full flex items-center">
                    <Search class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-2.5 pointer-events-none" />
                    <input
                      id="knowledge-mem-filter"
                      type="search"
                      value={memSearch()}
                      onInput={(e) => setMemSearch(e.currentTarget.value)}
                      placeholder={tr('Tìm trong khoá và nội dung', 'Search keys and content')}
                      aria-label={tr('Lọc bộ nhớ', 'Filter memory')}
                      class="input pl-8"
                    />
                  </div>

                  <button
                    type="button"
                    class="btn btn--ghost btn--icon"
                    aria-label={tr('Làm mới', 'Refresh')}
                    title={tr('Làm mới', 'Refresh')}
                    onClick={() => void loadMemories()}
                  >
                    <RefreshCw class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              {/* Active Filter Chips */}
              <Show when={Boolean(nsFilter() || memSearch().trim())}>
                <div class="flex flex-wrap items-center gap-2">
                  <Show when={nsFilter()}>
                    <span class="chip chip--mono chip--accent">
                      <Filter class="w-3 h-3" />
                      <span>{nsFilter()}</span>
                    </span>
                  </Show>
                  <Show when={memSearch().trim()}>
                    <span class="chip chip--accent">
                      <Search class="w-3 h-3" />
                      <span>{memSearch().trim()}</span>
                    </span>
                  </Show>
                  <button
                    type="button"
                    class="btn btn--ghost btn--sm"
                    onClick={() => {
                      setNsFilter('');
                      setMemSearch('');
                    }}
                  >
                    <X class="w-3 h-3" />
                    <span>{tr('Xoá bộ lọc', 'Clear filter')}</span>
                  </button>
                </div>
              </Show>

              {/* Entries List or Exact PR#1 Empty Card */}
              <Show
                when={normalizedMemories().length > 0}
                fallback={
                  <div class="card flex flex-col items-center justify-center gap-3 py-10 px-6 text-center">
                    <span class="empty__icon">
                      <Database class="w-5 h-5" />
                    </span>
                    <p class="text-[var(--fs-lg)] font-semibold text-[var(--text-1)]">
                      {tr('Chưa có mục bộ nhớ', 'No memory entries yet')}
                    </p>
                    <p class="max-w-[46ch] text-[var(--fs-sm)] text-[var(--text-2)]">
                      {tr(
                        'Bộ nhớ nằm trong tiến trình server và mất khi server khởi động lại. Thêm mục đầu tiên ở biểu mẫu bên cạnh.',
                        'Memory lives in the server process and is lost when the server restarts. Add the first entry in the form next to it.',
                      )}
                    </p>
                  </div>
                }
              >
                <Show
                  when={filteredMemories().length > 0}
                  fallback={
                    <div class="card flex flex-col items-center justify-center gap-3 py-10 px-6 text-center">
                      <span class="empty__icon">
                        <Search class="w-5 h-5" />
                      </span>
                      <p class="text-[var(--fs-lg)] font-semibold text-[var(--text-1)]">
                        {tr('Không có mục khớp bộ lọc', 'No entry matches the filter')}
                      </p>
                      <p class="max-w-[46ch] text-[var(--fs-sm)] text-[var(--text-2)]">
                        {tr(
                          'Thử từ khoá khác hoặc xoá bộ lọc namespace.',
                          'Try another keyword or clear the namespace filter.',
                        )}
                      </p>
                      <button
                        type="button"
                        class="btn btn--sm"
                        onClick={() => {
                          setNsFilter('');
                          setMemSearch('');
                        }}
                      >
                        {tr('Xoá bộ lọc', 'Clear filter')}
                      </button>
                    </div>
                  }
                >
                  <div class="flex flex-col gap-3">
                    <For each={filteredMemories()}>
                      {(entry) => (
                        <article
                          class="card card--pad flex flex-col gap-3 transition-colors"
                          style={{
                            'border-color': flashEntryId() === entry.id ? 'var(--accent)' : undefined,
                            'box-shadow': flashEntryId() === entry.id ? '0 0 0 1px var(--accent)' : undefined,
                          }}
                          aria-label={entry.id}
                        >
                          <div class="flex flex-wrap items-center justify-between gap-2">
                            <span class="font-mono text-[var(--fs-sm)] break-all">
                              <span class="text-[var(--text-3)]">{entry.namespace}/</span>
                              <span class="font-semibold text-[var(--text-1)]">{entry.key}</span>
                            </span>
                            <span
                              class={
                                entry.tier === 'Working'
                                  ? 'status status--warn'
                                  : 'status status--info'
                              }
                            >
                              {entry.tier === 'Working' ? (
                                <Clock class="w-3 h-3" />
                              ) : (
                                <Database class="w-3 h-3" />
                              )}
                              <span>
                                {entry.tier === 'Working'
                                  ? tr('Làm việc', 'Working')
                                  : tr('Lâu dài', 'Durable')}
                              </span>
                            </span>
                          </div>

                          <p class="text-[var(--fs-sm)] text-[var(--text-1)] leading-[1.6] whitespace-pre-wrap break-words">
                            {maskText(entry.content || tr('(không có nội dung)', '(no content)'), privacyMask())}
                          </p>

                          <Show when={entry.links.length > 0}>
                            <div class="flex flex-wrap items-center gap-2">
                              <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                                {tr('Liên kết', 'Links')}
                              </span>
                              <For each={entry.links}>
                                {(link) => (
                                  <button
                                    type="button"
                                    class="chip chip--mono cursor-pointer hover:border-[var(--accent-line)] hover:text-[var(--accent-text)]"
                                    onClick={() => {
                                      setNsFilter('');
                                      setMemSearch(link);
                                    }}
                                  >
                                    <Link2 class="w-3 h-3" />
                                    <span class="truncate">{link}</span>
                                  </button>
                                )}
                              </For>
                            </div>
                          </Show>

                          <div class="flex flex-wrap items-center justify-between gap-2">
                            <span
                              class="text-[var(--fs-xs)] text-[var(--text-3)] font-mono"
                              title={entry.contentSha256}
                            >
                              sha256 {shortSha(entry.contentSha256)} ·{' '}
                              <span title={fmtDateTime(entry.updatedAt)}>{fmtRelative(entry.updatedAt)}</span>
                            </span>

                            <div class="flex items-center gap-1">
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm"
                                onClick={() => handleEditEntry(entry)}
                              >
                                <Edit3 class="w-3 h-3" />
                                <span>{tr('Sửa', 'Edit')}</span>
                              </button>
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm text-[var(--danger)]"
                                onClick={() => void handleErase(entry)}
                              >
                                <Trash2 class="w-3 h-3" />
                                <span>{tr('Xoá', 'Delete')}</span>
                              </button>
                            </div>
                          </div>
                        </article>
                      )}
                    </For>
                  </div>
                </Show>
              </Show>

              {/* Exact PR#1 Erasure Receipts Card */}
              <section class="card" aria-labelledby="knowledge-receipts-title">
                <div class="card__header">
                  <h2 class="card__title" id="knowledge-receipts-title">
                    {tr('Biên nhận xoá', 'Erasure receipts')}
                  </h2>
                  <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                    {tr('Không lưu bản rõ', 'No plaintext kept')}
                  </span>
                </div>

                <Show
                  when={erasureReceipts().length > 0}
                  fallback={
                    <div class="flex flex-col items-center justify-center p-5 text-center text-[var(--text-2)]">
                      <p class="max-w-[46ch] text-[var(--fs-sm)]">
                        {tr(
                          'Chưa xoá mục nào trong phiên server này. Khi xoá, Omnia hiển thị biên nhận với digest SHA-256 của nội dung cũ.',
                          'Nothing has been erased in this server session. When you delete an entry, Omnia shows a receipt with the SHA-256 digest of the old content.',
                        )}
                      </p>
                    </div>
                  }
                >
                  <ul class="list-none m-0 p-0 divide-y divide-[var(--line-1)]">
                    <For each={erasureReceipts()}>
                      {(r) => (
                        <li class="p-3 px-4 flex flex-col gap-2">
                          <div class="flex flex-wrap items-center justify-between gap-2">
                            <span class="font-mono text-[var(--fs-sm)] font-semibold text-[var(--text-1)]">
                              {r.receiptId}
                            </span>
                            <span class={r.verifiedPlaintextFree ? 'status status--ok' : 'status status--warn'}>
                              <ShieldCheck class="w-3 h-3" />
                              <span>
                                {r.verifiedPlaintextFree
                                  ? tr('Không còn bản rõ', 'Plaintext-free')
                                  : tr('Chưa xác minh', 'Not verified')}
                              </span>
                            </span>
                          </div>
                          <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1 text-[var(--fs-xs)]">
                            <dt class="text-[var(--text-3)]">{tr('Mục đã xoá', 'Erased entry')}</dt>
                            <dd class="font-mono text-[var(--text-1)] m-0">{r.erasedId}</dd>
                            <dt class="text-[var(--text-3)]">Namespace</dt>
                            <dd class="font-mono text-[var(--text-1)] m-0">{r.namespace}</dd>
                            <dt class="text-[var(--text-3)]">{tr('Digest trước đó', 'Previous digest')}</dt>
                            <dd class="flex items-center gap-2 m-0">
                              <span class="font-mono truncate" title={r.previousDigestSha256}>
                                {shortSha(r.previousDigestSha256)}
                              </span>
                              <button
                                type="button"
                                class="btn btn--ghost btn--icon btn--sm"
                                title={tr('Sao chép digest', 'Copy digest')}
                                onClick={() => {
                                  void navigator.clipboard?.writeText(r.previousDigestSha256);
                                  flashNotice(tr('Đã sao chép SHA-256 digest', 'Copied SHA-256 digest'));
                                }}
                              >
                                <Copy class="w-3 h-3" />
                              </button>
                            </dd>
                          </dl>
                        </li>
                      )}
                    </For>
                  </ul>
                </Show>
              </section>

              {/* HippoRAG / Graphiti / Hindsight / ACE Memory Engine Disclosure */}
              <details class="card">
                <summary class="card__header cursor-pointer select-none list-none">
                  <span class="card__title">
                    HippoRAG · Graphiti · Hindsight · ACE Memory Engine
                  </span>
                  <span class="chip chip--mono">{engineBank()}</span>
                </summary>
                <div class="card__body flex flex-col gap-3">
                  <div class="flex flex-wrap gap-2">
                    <select
                      aria-label="Memory Bank"
                      value={engineBank()}
                      onChange={(e) => setEngineBank(e.currentTarget.value)}
                      class="select w-44"
                    >
                      <option value="hipporag">HippoRAG (PPR)</option>
                      <option value="graphiti">Graphiti (Temporal)</option>
                      <option value="hindsight">Hindsight (Reflect)</option>
                      <option value="ace">ACE Playbook</option>
                    </select>
                    <input
                      type="text"
                      placeholder={tr('Sự thật cần lưu hoặc truy vấn...', 'Fact to retain or query to recall/reflect...')}
                      value={engineQuery()}
                      onInput={(e) => setEngineQuery(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') void handleMemoryOp('recall');
                      }}
                      class="input flex-1 min-w-[180px]"
                    />
                    <button type="button" class="btn" onClick={() => void handleMemoryOp('retain')}>
                      Retain
                    </button>
                    <button type="button" class="btn btn--primary" onClick={() => void handleMemoryOp('recall')}>
                      Recall
                    </button>
                    <button type="button" class="btn" onClick={() => void handleMemoryOp('reflect')}>
                      Reflect
                    </button>
                  </div>
                  <Show when={engineResult() || erasureReceipt()}>
                    <StructuredPayloadView
                      data={engineResult() ?? erasureReceipt()}
                      title={tr('Kết quả Memory Engine', 'Memory Engine Result')}
                    />
                  </Show>
                </div>
              </details>
            </div>
          </section>

          {/* Right 340px Add or Update Panel (PIXEL-FAITHFUL TO 06_pr1_knowledge_memory_dark.png) */}
          <aside
            class="panel w-full xl:w-[340px] shrink-0 overflow-y-auto border-t xl:border-t-0 xl:border-l border-[var(--line-1)]"
            aria-label={tr('Thêm hoặc cập nhật', 'Add or update')}
          >
            <div class="panel__header">
              <h2 class="text-[var(--fs-md)] font-semibold text-[var(--text-1)]">
                {editingId() ? tr('Cập nhật mục', 'Update entry') : tr('Thêm hoặc cập nhật', 'Add or update')}
              </h2>
            </div>

            <form
              class="panel__section border-b-0"
              novalidate
              onSubmit={(e) => {
                e.preventDefault();
                void handleUpsert();
              }}
            >
              {/* Namespace */}
              <div class="flex flex-col gap-1.5">
                <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="knowledge-mem-namespace">
                  Namespace
                </label>
                <input
                  id="knowledge-mem-namespace"
                  type="text"
                  value={ns()}
                  onInput={(e) => setNs(e.currentTarget.value)}
                  placeholder="architecture/cpp20-core"
                  autocomplete="off"
                  spellcheck={false}
                  class="input font-mono"
                />
                <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                  {tr(
                    'a–z, A–Z, 0–9 và . _ - · tối đa 8 cấp, phân tách bằng /',
                    'a–z, A–Z, 0–9 and . _ - · up to 8 levels, separated by /',
                  )}
                </span>
              </div>

              {/* Key */}
              <div class="flex flex-col gap-1.5">
                <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="knowledge-mem-key">
                  Key
                </label>
                <input
                  id="knowledge-mem-key"
                  type="text"
                  value={memKey()}
                  onInput={(e) => setMemKey(e.currentTarget.value)}
                  placeholder="winsqlite3-wal-lease"
                  autocomplete="off"
                  spellcheck={false}
                  class="input font-mono"
                />
                <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                  {tr(
                    'Một đoạn, tối đa 64 ký tự: a–z, A–Z, 0–9 và . _ -',
                    'A single segment, up to 64 characters: a–z, A–Z, 0–9 and . _ -',
                  )}
                </span>
              </div>

              {/* Tier */}
              <div class="flex flex-col gap-1.5">
                <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" id="knowledge-mem-tier-label">
                  {tr('Tầng', 'Tier')}
                </span>
                <div class="seg w-full" role="radiogroup" aria-labelledby="knowledge-mem-tier-label">
                  {(['Durable', 'Working'] as MemoryTier[]).map((tVal) => (
                    <button
                      type="button"
                      role="radio"
                      class="seg__item"
                      aria-checked={memTier() === tVal}
                      aria-pressed={memTier() === tVal}
                      onClick={() => setMemTier(tVal)}
                    >
                      {tVal === 'Durable' ? tr('Lâu dài', 'Durable') : tr('Làm việc', 'Working')}
                    </button>
                  ))}
                </div>
              </div>

              {/* Content */}
              <div class="flex flex-col gap-1.5">
                <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="knowledge-mem-content">
                  {tr('Nội dung', 'Content')}
                </label>
                <textarea
                  id="knowledge-mem-content"
                  rows={7}
                  value={memVal()}
                  onInput={(e) => setMemVal(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey) && !e.isComposing) {
                      e.preventDefault();
                      void handleUpsert();
                    }
                  }}
                  placeholder={tr('Ghi lại một sự thật đã kiểm chứng…', 'Record a verified fact...')}
                  class="textarea"
                />
                <span class="text-[var(--fs-xs)] text-[var(--text-3)] flex flex-col items-start gap-1">
                  <span>
                    {tr(
                      'Dùng [[namespace/key]] để liên kết tới mục khác.',
                      'Use [[namespace/key]] to link to another entry.',
                    )}
                  </span>
                  <kbd class="kbd">Ctrl Enter</kbd>
                </span>
              </div>

              <Show when={overwriteWarningId()}>
                <div class="banner banner--info text-[var(--fs-xs)]">
                  <span>
                    {tr(
                      `Mục ${overwriteWarningId()} đã tồn tại; Lưu sẽ ghi đè nội dung và tầng.`,
                      `Entry ${overwriteWarningId()} already exists; Save will overwrite its content and tier.`,
                    )}
                  </span>
                </div>
              </Show>

              <div class="flex items-center justify-end gap-2 pt-1">
                <button type="button" class="btn btn--ghost" onClick={clearMemoryForm}>
                  {tr('Xoá biểu mẫu', 'Clear form')}
                </button>
                <button type="submit" class="btn btn--primary">
                  {tr('Lưu', 'Save')}
                </button>
              </div>
            </form>
          </aside>
        </div>
      </Show>

      {/* =====================================================================
          TAB 2: SKILLS (PIXEL-FAITHFUL TO 07_pr1_knowledge_skills_dark.png)
          ===================================================================== */}
      <Show when={tab() === 'skills'}>
        <section
          class="flex-1 min-h-0 overflow-y-auto"
          role="tabpanel"
          aria-labelledby="knowledge-tab-skills"
        >
          <div class="max-w-[1080px] mx-auto py-6 px-6 md:px-8 pb-10 flex flex-col gap-4">
            {/* Large Clean PR#1 Search Bar */}
            <div class="relative flex items-center">
              <Search class="w-4 h-4 text-[var(--text-3)] absolute left-3 pointer-events-none" />
              <input
                id="knowledge-skill-q"
                type="search"
                value={skillQuery()}
                onInput={(e) => {
                  const val = e.currentTarget.value;
                  setSkillQuery(val);
                  setVaultQuery(val);
                }}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void loadSkillVaultData(skillQuery());
                }}
                placeholder={tr(
                  'Tìm kỹ năng bằng tiếng Việt hoặc tiếng Anh',
                  'Search skills in Vietnamese or English',
                )}
                aria-label={tr('Tìm kỹ năng', 'Search skills')}
                class="input h-[40px] text-[var(--fs-lg)] pl-[34px]"
              />
            </div>

            {/* Quick Filter .chip Row + Cold Vault 1,001 Toggle + Count on Right */}
            <div class="flex flex-wrap items-center gap-2">
              <For each={SKILL_QUICK_CHIPS}>
                {(q) => {
                  const active = () => skillQuery().trim().toLowerCase() === q.query;
                  return (
                    <button
                      type="button"
                      class={active() ? 'chip chip--accent cursor-pointer' : 'chip cursor-pointer hover:border-[var(--line-3)] hover:text-[var(--text-1)]'}
                      aria-pressed={active()}
                      onClick={() => {
                        const next = active() ? '' : q.query;
                        setSkillQuery(next);
                        setVaultQuery(next);
                        void loadSkillVaultData(next);
                      }}
                    >
                      {langPref() === 'vi' ? q.labelVi : q.labelEn}
                    </button>
                  );
                }}
              </For>

              <button
                type="button"
                class={
                  includeColdVault()
                    ? 'chip chip--accent cursor-pointer'
                    : 'chip cursor-pointer hover:border-[var(--line-3)] hover:text-[var(--text-1)]'
                }
                aria-pressed={includeColdVault()}
                onClick={() => {
                  const next = !includeColdVault();
                  setIncludeColdVault(next);
                  if (next) void loadSkillVaultData(skillQuery());
                }}
              >
                <span>Cold Vault 1,001</span>
              </button>

              <span class="flex-1" />
              <span class="text-[var(--fs-xs)] text-[var(--text-3)] tabular-nums" role="status">
                {tr(
                  `${fmtNumber(displayedSkillCards().length)} kỹ năng`,
                  `${fmtNumber(displayedSkillCards().length)} skills`,
                )}
              </span>
            </div>

            {/* Responsive 3-Column .card .card--interactive Skill Grid */}
            <Show
              when={displayedSkillCards().length > 0}
              fallback={
                <div class="card flex flex-col items-center justify-center gap-3 py-10 px-6 text-center">
                  <span class="empty__icon">
                    <Search class="w-5 h-5" />
                  </span>
                  <p class="text-[var(--fs-lg)] font-semibold text-[var(--text-1)]">
                    {skillQuery().trim()
                      ? tr(`Không có kỹ năng khớp “${skillQuery()}”`, `No skill matches “${skillQuery()}”`)
                      : tr('Chưa có kỹ năng nào', 'No skills yet')}
                  </p>
                  <p class="max-w-[46ch] text-[var(--fs-sm)] text-[var(--text-2)]">
                    {tr(
                      'Thử từ khoá tiếng Việt hoặc tiếng Anh khác, hoặc bật Cold Vault 1,001.',
                      'Try another Vietnamese or English keyword, or toggle Cold Vault 1,001.',
                    )}
                  </p>
                  <Show when={skillQuery().trim()}>
                    <button
                      type="button"
                      class="btn btn--sm"
                      onClick={() => {
                        setSkillQuery('');
                        setVaultQuery('');
                        void loadSkillVaultData('');
                      }}
                    >
                      {tr('Xoá bộ lọc', 'Clear filter')}
                    </button>
                  </Show>
                </div>
              }
            >
              <div
                id="knowledge-skill-results"
                class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3"
              >
                <For each={displayedSkillCards()}>
                  {(sk) => (
                    <article
                      class="card card--pad card--interactive flex flex-col gap-3 cursor-pointer"
                      onClick={() => setSelectedSkillDetail(sk.raw)}
                    >
                      <div class="flex items-center justify-between gap-3">
                        <span class="font-mono font-semibold text-[var(--text-1)] truncate" title={sk.name}>
                          {sk.name}
                        </span>
                        <span
                          class="text-[var(--fs-xs)] text-[var(--text-3)] tabular-nums"
                          title={tr('Điểm khớp', 'Match score')}
                        >
                          {sk.score.toFixed(1)}
                        </span>
                      </div>

                      <div class="flex flex-wrap items-center gap-1.5">
                        <span class="chip self-start">{sk.category}</span>
                        <Show when={sk.tier === 'cold'}>
                          <span class="chip chip--mono">COLD · 0 tok</span>
                        </Show>
                      </div>

                      <p class="text-[var(--fs-sm)] text-[var(--text-2)] leading-[1.6] break-words">
                        {sk.description}
                      </p>

                      <span
                        class="text-[var(--fs-xs)] text-[var(--text-3)] font-mono truncate mt-auto"
                        title={sk.path}
                      >
                        {sk.path}
                      </span>
                    </article>
                  )}
                </For>
              </div>
            </Show>

            {/* SUB Preserved: 1,001 Cold Vault Startup Token Gauge, 4-Stage DAG Composer & Skill Doctor */}
            <div data-testid="skill-vault-panel" class="card card--pad flex flex-col gap-4 mt-2">
              <div
                data-testid="startup-token-budget-gauge"
                class="flex flex-col gap-2 pb-3 border-b border-[var(--line-1)]"
              >
                <div class="flex flex-wrap items-center justify-between gap-2 text-[var(--fs-xs)]">
                  <div class="flex items-center gap-2 font-semibold text-[var(--text-1)]">
                    <ShieldCheck class="w-4 h-4 text-[var(--ok)]" />
                    <span>Zero-Bloat Startup Token Budget (&lt;1,000 tok Ceiling)</span>
                    <span class="font-mono text-[var(--text-2)]">
                      {startupBudget().estimatedTok} / {STARTUP_TOKEN_CEILING} tok
                    </span>
                  </div>
                  <div class="flex flex-wrap items-center gap-2 font-mono text-[var(--text-3)]">
                    <span>hot:{startupBudget().activeSkillsCount}</span>
                    <span>cold:{startupBudget().coldCount} (0 startup tok)</span>
                    <Show when={startupBudget().merkle}>
                      <span>merkle:{startupBudget().merkle.slice(0, 12)}</span>
                    </Show>
                  </div>
                </div>
                <div class="meter">
                  <div
                    class={startupBudget().underBudget ? 'meter__fill' : 'meter__fill meter__fill--danger'}
                    style={{ width: `${startupBudget().pct}%` }}
                  />
                </div>
              </div>

              {/* 4-Stage Bilingual Skill DAG Composer */}
              <div class="flex flex-col gap-3">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex items-center gap-2">
                    <GitBranch class="w-4 h-4 text-[var(--accent-text)]" />
                    <h2 class="text-[var(--fs-md)] font-semibold text-[var(--text-1)]">
                      {tr('Bộ tổng hợp DAG thực thi 4 giai đoạn song ngữ', 'Bilingual 4-Stage Execution DAG Composer')}
                    </h2>
                  </div>
                  <div class="flex flex-wrap items-center gap-1.5">
                    <For each={BILINGUAL_SKILL_EXAMPLES}>
                      {(ex) => (
                        <button
                          type="button"
                          class="chip cursor-pointer hover:border-[var(--line-3)] hover:text-[var(--text-1)]"
                          onClick={() => {
                            setDagQuery(ex);
                            void handleComposeDag(ex);
                          }}
                        >
                          {ex}
                        </button>
                      )}
                    </For>
                  </div>
                </div>

                <div class="flex flex-wrap gap-2">
                  <input
                    type="text"
                    value={dagQuery()}
                    onInput={(e) => setDagQuery(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void handleComposeDag();
                    }}
                    placeholder={tr('Nhập yêu cầu tiếng Việt hoặc tiếng Anh...', 'Query in Vietnamese or English...')}
                    class="input flex-1 min-w-[220px]"
                  />
                  <button
                    type="button"
                    data-testid="compose-skill-dag-btn"
                    class="btn btn--primary"
                    onClick={() => void handleComposeDag()}
                  >
                    {tr('Tổng hợp DAG 4 bước', 'Compose 4-Stage DAG')}
                  </button>
                  <button
                    type="button"
                    class="btn"
                    onClick={async () => {
                      const r = await api.runSkillDoctor();
                      setDoctorResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                      setVaultNote(r.ok ? 'Skill Doctor completed' : `Doctor (${r.error.code})`);
                    }}
                  >
                    <Stethoscope class="w-3.5 h-3.5" />
                    <span>Doctor</span>
                  </button>
                  <button
                    type="button"
                    class="btn"
                    onClick={() => setShowCodifier(!showCodifier())}
                  >
                    <Wrench class="w-3.5 h-3.5" />
                    <span>Codify</span>
                  </button>
                </div>

                <Show when={vaultNote()}>
                  <div class="text-[var(--fs-xs)] font-mono text-[var(--text-3)]">{vaultNote()}</div>
                </Show>

                <Show when={routeMatches().length > 0}>
                  <div class="flex flex-wrap items-center gap-1.5 text-[var(--fs-xs)]">
                    <span class="text-[var(--text-3)]">BM25 Matches:</span>
                    <For each={routeMatches()}>
                      {(m) => {
                        const sk = m.skill && typeof m.skill === 'object' ? (m.skill as Record<string, unknown>) : m;
                        return (
                          <span class="chip chip--mono">
                            {String(sk.name ?? sk.slug ?? m.slug ?? m.id)} ({Number(m.score ?? 0).toFixed(2)})
                          </span>
                        );
                      }}
                    </For>
                  </div>
                </Show>

                <Show when={parsedDagStages().length > 0}>
                  <div
                    data-testid="skill-dag-stages"
                    class="grid grid-cols-1 md:grid-cols-4 gap-3"
                  >
                    <For each={parsedDagStages()}>
                      {(st) => (
                        <div class="card card--pad flex flex-col gap-1.5 bg-[var(--surface-1)]">
                          <div class="text-[var(--fs-sm)] font-semibold text-[var(--text-1)]">{st.label}</div>
                          <div class="text-[var(--fs-xs)] font-mono text-[var(--text-3)]">{st.stage}</div>
                          <div class="flex flex-wrap gap-1 pt-1">
                            <For each={st.skills}>
                              {(sName) => <span class="chip chip--mono chip--accent">{sName}</span>}
                            </For>
                          </div>
                          <div class="text-[var(--fs-xs)] text-[var(--text-2)] pt-1">{st.purpose}</div>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>

                <Show when={showCodifier()}>
                  <div class="pt-3 border-t border-[var(--line-1)] flex flex-col gap-2.5">
                    <div class="text-[var(--fs-sm)] font-semibold text-[var(--text-1)]">
                      Quality-Gated Skill Codifier (`Use when...` + &lt;110/&lt;3500 tok)
                    </div>
                    <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      <input
                        type="text"
                        placeholder="skill-slug"
                        value={codifySlug()}
                        onInput={(e) => setCodifySlug(e.currentTarget.value)}
                        class="input font-mono"
                      />
                      <input
                        type="text"
                        placeholder="Category"
                        value={codifyCategory()}
                        onInput={(e) => setCodifyCategory(e.currentTarget.value)}
                        class="input"
                      />
                    </div>
                    <input
                      type="text"
                      placeholder="Use when ... (EN/VN trigger description)"
                      value={codifyDesc()}
                      onInput={(e) => setCodifyDesc(e.currentTarget.value)}
                      class="input"
                    />
                    <textarea
                      rows={3}
                      placeholder="SKILL.md 5-phase instructions..."
                      value={codifyBody()}
                      onInput={(e) => setCodifyBody(e.currentTarget.value)}
                      class="textarea font-mono"
                    />
                    <div class="flex gap-2">
                      <button type="button" class="btn" onClick={() => void handleCodifySkill(true)}>
                        Dry-Run Validate
                      </button>
                      <button type="button" class="btn btn--primary" onClick={() => void handleCodifySkill(false)}>
                        Codify Skill
                      </button>
                    </div>
                    <Show when={codifyResult()}>
                      <StructuredPayloadView data={codifyResult()} title="Codify Result" />
                    </Show>
                  </div>
                </Show>

                <Show when={selectedSkillDetail()}>
                  <StructuredPayloadView
                    data={selectedSkillDetail()}
                    title={String(
                      selectedSkillDetail()?.name ?? selectedSkillDetail()?.slug ?? 'Selected Skill Inspector',
                    )}
                  />
                </Show>

                {/* Pre-Wired Pipelines & Cold Vault Filter */}
                <Show when={pipelines().length > 0 || filteredVaultItems().length > 0}>
                  <details class="pt-2 border-t border-[var(--line-1)]">
                    <summary class="text-[var(--fs-xs)] font-semibold text-[var(--text-2)] cursor-pointer select-none">
                      {tr(
                        `Kho 1.001 kỹ năng (${filteredVaultItems().length}) & Tuyến ống cài sẵn (${filteredPipelines().length})`,
                        `1,001 Vault Browser (${filteredVaultItems().length}) & Pre-Wired Pipelines (${filteredPipelines().length})`,
                      )}
                    </summary>
                    <div class="pt-3 flex flex-col gap-3">
                      <div class="flex flex-wrap items-center gap-2">
                        <select
                          aria-label="Vault Tier Filter"
                          value={vaultTierFilter()}
                          onChange={(e) => setVaultTierFilter(e.currentTarget.value as 'all' | 'hot' | 'cold')}
                          class="select w-40"
                        >
                          <option value="all">Hot + Cold</option>
                          <option value="hot">Hot Active</option>
                          <option value="cold">Cold Vault (0 tok)</option>
                        </select>
                        <input
                          type="search"
                          placeholder="Filter pipelines..."
                          value={pipelineFilter()}
                          onInput={(e) => setPipelineFilter(e.currentTarget.value)}
                          class="input w-56"
                        />
                      </div>
                      <div class="flex flex-wrap gap-1.5">
                        <For each={filteredPipelines()}>
                          {(p) => {
                            const title = String(p.title ?? p.name ?? p.id ?? 'pipeline');
                            return (
                              <button
                                type="button"
                                class="chip chip--mono cursor-pointer hover:border-[var(--accent-line)]"
                                onClick={() => {
                                  setDagQuery(title);
                                  void handleComposeDag(title);
                                }}
                              >
                                {title}
                              </button>
                            );
                          }}
                        </For>
                      </div>
                    </div>
                  </details>
                </Show>
              </div>
            </div>
          </div>
        </section>
      </Show>

      {/* =====================================================================
          TAB 3: RAG PLANNER (PR#1 Query Card, Uncertainty Meter, Cited/Unused)
          ===================================================================== */}
      <Show when={tab() === 'rag'}>
        <section
          class="flex-1 min-h-0 overflow-y-auto"
          role="tabpanel"
          aria-labelledby="knowledge-tab-rag"
        >
          <div class="max-w-[1080px] mx-auto py-6 px-6 md:px-8 pb-10 flex flex-col gap-4">
            {/* PR#1 RAG Planner Form Card */}
            <form
              class="card card--pad flex flex-col gap-3"
              novalidate
              onSubmit={(e) => {
                e.preventDefault();
                void handleProactiveRagPlan();
              }}
            >
              <div class="flex flex-col gap-1.5">
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <label class="text-[var(--fs-sm)] font-medium text-[var(--text-1)]" for="knowledge-rag-q">
                    {tr('Câu hỏi kỹ thuật (Việt hoặc Anh)', 'Technical question (Vietnamese or English)')}
                  </label>
                  <div class="flex items-center gap-2">
                    <select
                      aria-label="RAG Scope"
                      value={ragScopeFilter()}
                      onChange={(e) => {
                        setRagScopeFilter(e.currentTarget.value as 'local_global' | 'local' | 'global');
                        void loadRagSources();
                      }}
                      class="select h-[28px] w-36 text-[var(--fs-xs)]"
                    >
                      <option value="local_global">Local + Global</option>
                      <option value="local">Local [S###]</option>
                      <option value="global">Global [G###]</option>
                    </select>
                    <select
                      aria-label="RAG Top K"
                      value={ragTopK()}
                      onChange={(e) => setRagTopK(Number(e.currentTarget.value))}
                      class="select h-[28px] w-24 text-[var(--fs-xs)] font-mono"
                    >
                      <option value={4}>Top 4</option>
                      <option value={8}>Top 8</option>
                      <option value={16}>Top 16</option>
                    </select>
                  </div>
                </div>

                <textarea
                  id="knowledge-rag-q"
                  rows={3}
                  value={ragQuery()}
                  aria-invalid={ragInvalid()}
                  onInput={(e) => {
                    setRagQuery(e.currentTarget.value);
                    if (ragInvalid() && e.currentTarget.value.trim()) setRagInvalid(false);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey) && !e.isComposing) {
                      e.preventDefault();
                      void handleProactiveRagPlan();
                    }
                  }}
                  placeholder={tr(
                    'Ví dụ: vì sao hook WH_CBT cần cho UIA Invoke?',
                    'Example: why does the WH_CBT hook matter for UIA Invoke?',
                  )}
                  class="textarea"
                />

                <span class="text-[var(--fs-xs)] text-[var(--text-3)] flex flex-wrap items-center gap-1.5">
                  <span>
                    {tr(
                      'Không cần gõ từ “search”: bộ lập kế hoạch tự quyết định có cần truy xuất hay không.',
                      'No need to type “search”: the planner decides whether retrieval is needed.',
                    )}
                  </span>
                  <kbd class="kbd">Ctrl Enter</kbd>
                </span>

                <Show when={ragInvalid()}>
                  <span class="flex items-center gap-1.5 text-[var(--fs-xs)] text-[var(--danger)]">
                    <AlertCircle class="w-3.5 h-3.5" />
                    <span>{tr('Nhập một câu hỏi trước khi phân tích.', 'Enter a question before analyzing.')}</span>
                  </span>
                </Show>
              </div>

              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label={tr('Câu hỏi mẫu', 'Sample questions')}>
                  <For each={RAG_SAMPLES}>
                    {(s) => (
                      <button
                        type="button"
                        class="chip cursor-pointer hover:border-[var(--line-3)] hover:text-[var(--text-1)]"
                        title={s.query}
                        onClick={() => {
                          setRagQuery(s.query);
                          setRagInvalid(false);
                        }}
                      >
                        {langPref() === 'vi' ? s.labelVi : s.labelEn}
                      </button>
                    )}
                  </For>
                </div>

                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    data-testid="rag-query-btn"
                    class="btn"
                    onClick={() => void handlePersistentRagQuery()}
                  >
                    <Search class="w-3.5 h-3.5" />
                    <span>{tr('Truy vấn kho RAG', 'Query RAG')}</span>
                  </button>
                  <button type="submit" class="btn btn--primary" disabled={ragLoading()}>
                    <Play class="w-3.5 h-3.5" />
                    <span>{ragLoading() ? tr('Đang phân tích…', 'Analyzing…') : tr('Phân tích', 'Analyze')}</span>
                  </button>
                </div>
              </div>
            </form>

            <Show when={ragStatus()}>
              <div class="text-[var(--fs-xs)] font-mono text-[var(--text-3)]">{ragStatus()}</div>
            </Show>

            {/* PR#1 RAG Decision, Uncertainty Meter, Sub-Queries, Cited & Unused Sources */}
            <Show
              when={ragPlanView()}
              fallback={
                <div class="card flex flex-col items-center justify-center gap-3 py-10 px-6 text-center">
                  <span class="empty__icon">
                    <Search class="w-5 h-5" />
                  </span>
                  <p class="text-[var(--fs-lg)] font-semibold text-[var(--text-1)]">
                    {tr('Chưa có kế hoạch', 'No plan yet')}
                  </p>
                  <p class="max-w-[46ch] text-[var(--fs-sm)] text-[var(--text-2)]">
                    {tr(
                      'Nhập câu hỏi hoặc chọn câu mẫu rồi bấm Phân tích. Kết quả là kế hoạch truy xuất và độ bất định.',
                      'Enter a question or pick a sample, then press Analyze. The result is a retrieval plan, not an answer.',
                    )}
                  </p>
                </div>
              }
            >
              {(plan) => (
                <div class="flex flex-col gap-4">
                  {/* Decision & Uncertainty Card */}
                  <section class="card card--pad flex flex-col gap-3" aria-label={tr('Quyết định truy xuất', 'Retrieval decision')}>
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <div class="flex flex-wrap items-center gap-2">
                        <Show
                          when={plan().shouldRetrieve}
                          fallback={
                            <span class="status status--info">
                              <Check class="w-3 h-3" />
                              <span>{tr('Không cần truy xuất', 'No retrieval needed')}</span>
                            </span>
                          }
                        >
                          <span class="status status--accent">
                            <Search class="w-3 h-3" />
                            <span>{tr('Nên truy xuất', 'Retrieval needed')}</span>
                          </span>
                        </Show>
                        <span class="chip">
                          {tr('Ngôn ngữ', 'Language')}: {plan().language}
                        </span>
                      </div>
                      <span class="text-[var(--fs-sm)]" id="knowledge-uncertainty-label">
                        {tr('Độ bất định', 'Uncertainty')}{' '}
                        <span class="font-semibold tabular-nums">{plan().uncertaintyScore.toFixed(2)}</span>
                      </span>
                    </div>

                    <div
                      class="meter h-[8px]"
                      role="meter"
                      aria-labelledby="knowledge-uncertainty-label"
                      aria-valuemin={0}
                      aria-valuemax={1}
                      aria-valuenow={plan().uncertaintyScore}
                    >
                      <div
                        class="meter__fill meter__fill--accent"
                        style={{ width: `${plan().uncertaintyPercent}%` }}
                      />
                    </div>

                    <div class="flex flex-wrap items-center gap-1.5">
                      <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                        {tr('Tín hiệu kích hoạt', 'Triggers')}
                      </span>
                      <Show
                        when={plan().triggers.length > 0}
                        fallback={
                          <span class="text-[var(--fs-xs)] text-[var(--text-3)]">
                            {tr('Không có', 'None')}
                          </span>
                        }
                      >
                        <For each={plan().triggers}>
                          {(trig) => <span class="chip chip--mono">{trig}</span>}
                        </For>
                      </Show>
                    </div>
                  </section>

                  {/* Sub-queries */}
                  <section class="flex flex-col gap-2.5">
                    <h2 class="text-[var(--fs-md)] font-semibold text-[var(--text-1)]">
                      {tr('Truy vấn con', 'Sub-queries')} · {fmtNumber(plan().subQueries.length)}
                    </h2>
                    <Show
                      when={plan().subQueries.length > 0}
                      fallback={
                        <p class="text-[var(--fs-sm)] text-[var(--text-3)]">
                          {tr('Bộ lập kế hoạch không tạo truy vấn con.', 'The planner produced no sub-queries.')}
                        </p>
                      }
                    >
                      <ol class="list-none m-0 p-0 flex flex-col gap-2">
                        <For each={plan().subQueries}>
                          {(sq) => (
                            <li class="card py-2.5 px-3.5 flex flex-col gap-0.5">
                              <span class="text-[var(--fs-xs)] text-[var(--text-3)]">{sq.angle}</span>
                              <p class="text-[var(--fs-sm)] text-[var(--text-1)] break-words">{sq.query}</p>
                            </li>
                          )}
                        </For>
                      </ol>
                    </Show>
                  </section>

                  {/* Cited & Unused Sources 2-Column Grid */}
                  <div class="grid grid-cols-1 md:grid-cols-2 gap-4 items-start">
                    <section class="flex flex-col gap-2.5">
                      <h2 class="text-[var(--fs-md)] font-semibold text-[var(--text-1)]">
                        {tr('Nguồn được trích dẫn', 'Cited sources')} · {fmtNumber(plan().citedSources.length)}
                      </h2>
                      <Show
                        when={plan().citedSources.length > 0}
                        fallback={
                          <div class="card p-5 text-center text-[var(--fs-sm)] text-[var(--text-3)]">
                            {tr('Không có nguồn nào được trích dẫn.', 'No sources were cited.')}
                          </div>
                        }
                      >
                        <For each={plan().citedSources}>
                          {(s) => (
                            <article class="card card--pad flex flex-col gap-2">
                              <div class="flex items-center justify-between gap-2">
                                <button
                                  type="button"
                                  class="font-semibold text-[var(--fs-sm)] text-[var(--text-1)] text-left hover:text-[var(--accent-text)] cursor-pointer"
                                  onClick={() => openCitationSource(s.id)}
                                >
                                  [{s.id}] {maskText(s.title, privacyMask())}
                                </button>
                                <span class="status status--ok">
                                  {s.provenance} · {s.score.toFixed(2)}
                                </span>
                              </div>
                              <span class="font-mono text-[var(--fs-xs)] text-[var(--text-3)] break-all">
                                {s.locator}
                              </span>
                              <Show when={s.snippet}>
                                <p class="text-[var(--fs-sm)] text-[var(--text-2)]">
                                  {maskText(s.snippet, privacyMask())}
                                </p>
                              </Show>
                            </article>
                          )}
                        </For>
                      </Show>
                    </section>

                    <section class="flex flex-col gap-2.5">
                      <h2 class="text-[var(--fs-md)] font-semibold text-[var(--text-1)]">
                        {tr('Nguồn không dùng', 'Unused sources')} · {fmtNumber(plan().unusedSources.length)}
                      </h2>
                      <Show
                        when={plan().unusedSources.length > 0}
                        fallback={
                          <div class="card p-5 text-center text-[var(--fs-sm)] text-[var(--text-3)]">
                            {tr('Không có nguồn nào bị loại.', 'No sources were excluded.')}
                          </div>
                        }
                      >
                        <For each={plan().unusedSources}>
                          {(u) => (
                            <article class="card card--pad border-dashed flex flex-col gap-2">
                              <div class="flex items-center justify-between gap-2">
                                <span class="font-semibold text-[var(--fs-sm)] text-[var(--text-1)]">{u.title}</span>
                                <span class="status status--warn">{u.reason}</span>
                              </div>
                              <span class="font-mono text-[var(--fs-xs)] text-[var(--text-3)] break-all">
                                {u.locator}
                              </span>
                            </article>
                          )}
                        </For>
                      </Show>
                    </section>
                  </div>
                </div>
              )}
            </Show>

            {/* Persistent Local + Global RAG Corpus Sources Card */}
            <section class="card">
              <div class="card__header">
                <h2 class="card__title">
                  {tr('Kho nguồn RAG bền vững', 'Persistent Corpus Sources')} ({fmtNumber(ragSources().length)})
                </h2>
                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    class="btn btn--sm"
                    onClick={() => setShowIngestForm(!showIngestForm())}
                  >
                    <Plus class="w-3.5 h-3.5" />
                    <span>{tr('Thêm ghi chú', 'Ingest Note')}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn--ghost btn--icon btn--sm"
                    title={tr('Làm mới nguồn', 'Refresh sources')}
                    onClick={() => void loadRagSources()}
                  >
                    <RefreshCw class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              <Show when={showIngestForm()}>
                <div class="card__body border-b border-[var(--line-1)] flex flex-col gap-2.5">
                  <div class="grid grid-cols-1 sm:grid-cols-[1fr_1fr_140px] gap-2">
                    <input
                      type="text"
                      placeholder="Canonical URL (https://docs.example.org/...)"
                      value={ingestUrl()}
                      onInput={(e) => setIngestUrl(e.currentTarget.value)}
                      class="input font-mono"
                    />
                    <input
                      type="text"
                      placeholder={tr('Tiêu đề nguồn...', 'Source title...')}
                      value={ingestTitle()}
                      onInput={(e) => setIngestTitle(e.currentTarget.value)}
                      class="input"
                    />
                    <select
                      aria-label="Ingest Tier"
                      value={ingestTier()}
                      onChange={(e) => setIngestTier(e.currentTarget.value as 'local' | 'global')}
                      class="select"
                    >
                      <option value="local">Local [S###]</option>
                      <option value="global">Global [G###]</option>
                    </select>
                  </div>
                  <textarea
                    rows={3}
                    placeholder={tr(
                      'Nội dung Markdown hoặc văn bản cần lập chỉ mục kèm SHA-256...',
                      'Markdown or text content to index with SHA-256 provenance...',
                    )}
                    value={ingestBody()}
                    onInput={(e) => setIngestBody(e.currentTarget.value)}
                    class="textarea font-mono"
                  />
                  <div>
                    <button type="button" class="btn btn--primary" onClick={() => void handleIngestRagDoc()}>
                      {tr('Lưu vào kho RAG bền vững', 'Index Into Persistent RAG')}
                    </button>
                  </div>
                </div>
              </Show>

              <div class="card__body">
                <Show
                  when={ragSources().length > 0}
                  fallback={
                    <p class="text-[var(--fs-sm)] text-[var(--text-3)]">
                      {tr(
                        'Chưa có nguồn RAG bền vững nào. Chạy Deep Research hoặc bấm Thêm ghi chú ở trên.',
                        'No persistent sources indexed yet. Run Deep Research or click Ingest Note above.',
                      )}
                    </p>
                  }
                >
                  <div class="divide-y divide-[var(--line-1)] max-h-[360px] overflow-y-auto">
                    <For each={ragSources()}>
                      {(src) => {
                        const cid = String(src.citationId ?? src.citation_id ?? src.id ?? 'S001');
                        const tier = String(src.tier ?? (cid.startsWith('G') ? 'global' : 'local'));
                        const title = String(src.title ?? src.canonicalUrl ?? src.url ?? cid);
                        const sha = String(src.sha256Hex ?? src.sha256_hex ?? src.sha256 ?? '');
                        const excerpt = String(
                          src.markdownExcerpt ?? src.markdown_excerpt ?? src.excerpt ?? src.snippet ?? '',
                        );
                        return (
                          <div class="py-3 flex flex-col gap-1.5">
                            <div class="flex flex-wrap items-center justify-between gap-2">
                              <div class="flex items-center gap-2 min-w-0">
                                <button
                                  type="button"
                                  class="chip chip--mono chip--accent cursor-pointer"
                                  onClick={() => openCitationSource(cid)}
                                >
                                  [{cid}]
                                </button>
                                <span class="text-[var(--fs-sm)] font-medium text-[var(--text-1)] truncate">
                                  {maskText(title, privacyMask())}
                                </span>
                              </div>
                              <div class="flex items-center gap-2 font-mono text-[var(--fs-xs)] text-[var(--text-3)]">
                                <span class="uppercase">{tier}</span>
                                <Show when={sha}>
                                  <span>sha256:{sha.slice(0, 8)}</span>
                                </Show>
                              </div>
                            </div>

                            <Show when={excerpt}>
                              <p class="text-[var(--fs-xs)] text-[var(--text-2)] line-clamp-2">
                                {maskText(excerpt, privacyMask())}
                              </p>
                            </Show>

                            <div class="flex items-center gap-1.5 pt-0.5">
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm"
                                onClick={() =>
                                  openSourcePreview({
                                    id: cid,
                                    name: `${cid}-${title.slice(0, 32)}.md`,
                                    kind: 'markdown',
                                    content: String(src.content ?? excerpt ?? title),
                                    sourceUrl: src.canonicalUrl
                                      ? String(src.canonicalUrl)
                                      : src.url
                                        ? String(src.url)
                                        : undefined,
                                    sha256: sha || undefined,
                                  })
                                }
                              >
                                <Eye class="w-3 h-3" />
                                <span>Preview</span>
                              </button>
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm"
                                onClick={async () => {
                                  const r = await api.pinRagSource(cid, 'global');
                                  flashNotice(r.ok ? `Pinned [${cid}] -> Global RAG` : `Pin (${r.error.code})`);
                                  void loadRagSources();
                                }}
                              >
                                <Pin class="w-3 h-3" />
                                <span>Pin Global</span>
                              </button>
                              <button
                                type="button"
                                class="btn btn--ghost btn--sm"
                                onClick={async () => {
                                  const r = await api.pinRagSource(cid, 'atelier');
                                  flashNotice(r.ok ? `Pinned [${cid}] -> Atelier Notebook` : `Pin (${r.error.code})`);
                                }}
                              >
                                <Pin class="w-3 h-3" />
                                <span>Pin Atelier</span>
                              </button>
                            </div>
                          </div>
                        );
                      }}
                    </For>
                  </div>
                </Show>
              </div>
            </section>
          </div>
        </section>
      </Show>

      {/* =====================================================================
          TAB 4: EXTENSIONS (PR#1 .card sections for MCP Servers, Cordis, Hooks)
          ===================================================================== */}
      <Show when={tab() === 'extensions'}>
        <section
          class="flex-1 min-h-0 overflow-y-auto"
          role="tabpanel"
          aria-labelledby="knowledge-tab-extensions"
        >
          <div class="max-w-[1080px] mx-auto py-6 px-6 md:px-8 pb-10 flex flex-col gap-5">
            <Show when={extNote()}>
              <div class="banner banner--info text-[var(--fs-xs)] font-mono">{extNote()}</div>
            </Show>

            {/* 1. MCP Servers & Tool Search Card */}
            <section class="card">
              <div class="card__header">
                <h2 class="card__title">
                  {tr('Máy chủ MCP & Tìm kiếm công cụ', 'MCP Servers & Tool Search')} ({fmtNumber(mcpServers().length)})
                </h2>
                <span class="status status--ok">JSON-RPC 2.0</span>
              </div>
              <div class="card__body flex flex-col gap-4">
                <div class="grid grid-cols-1 sm:grid-cols-[1fr_1fr_auto] gap-2">
                  <input
                    type="text"
                    placeholder={tr('Tên máy chủ MCP', 'Server name')}
                    value={mcpName()}
                    onInput={(e) => setMcpName(e.currentTarget.value)}
                    class="input"
                  />
                  <input
                    type="text"
                    placeholder="stdio cmd or http://127.0.0.1:..."
                    value={mcpEndpoint()}
                    onInput={(e) => setMcpEndpoint(e.currentTarget.value)}
                    class="input font-mono"
                  />
                  <button
                    type="button"
                    class="btn btn--primary"
                    onClick={async () => {
                      if (!mcpName().trim() || !mcpEndpoint().trim()) return;
                      const transport = mcpEndpoint().startsWith('http') ? 'streamable_http' : 'stdio';
                      const r = await api.connectMcp(mcpName().trim(), transport, mcpEndpoint().trim());
                      setExtNote(r.ok ? `Connected MCP ${mcpName()}` : `MCP (${r.error.code}): ${r.error.message}`);
                      await loadExtensions();
                    }}
                  >
                    {tr('Kết nối', 'Connect')}
                  </button>
                </div>

                <div class="flex gap-2">
                  <div class="relative flex-1 flex items-center">
                    <Search class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-2.5 pointer-events-none" />
                    <input
                      type="search"
                      placeholder={tr('Tìm công cụ MCP...', 'Search MCP tools...')}
                      value={mcpToolQuery()}
                      onInput={(e) => setMcpToolQuery(e.currentTarget.value)}
                      class="input pl-8"
                    />
                  </div>
                  <button
                    type="button"
                    class="btn"
                    onClick={async () => {
                      const r = await api.searchMcpTools(mcpToolQuery());
                      setExtPreview(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                    }}
                  >
                    {tr('Tìm công cụ', 'Search Tools')}
                  </button>
                </div>

                <Show
                  when={mcpServers().length > 0}
                  fallback={
                    <p class="text-[var(--fs-sm)] text-[var(--text-3)]">
                      {tr('Chưa có máy chủ MCP nào được kết nối.', 'No MCP servers connected yet.')}
                    </p>
                  }
                >
                  <div class="table-wrap">
                    <table class="pr1-table">
                      <thead>
                        <tr>
                          <th>{tr('Máy chủ', 'Server')}</th>
                          <th>{tr('Giao thức / Trạng thái', 'Transport / Status')}</th>
                          <th class="text-right">{tr('Thao tác', 'Action')}</th>
                        </tr>
                      </thead>
                      <tbody>
                        <For each={mcpServers()}>
                          {(srv) => {
                            const name = String(srv.name ?? srv.id ?? 'server');
                            return (
                              <tr>
                                <td class="font-mono font-semibold text-[var(--text-1)]">{name}</td>
                                <td>
                                  <span class="status status--ok">
                                    {String(srv.status ?? srv.transport ?? 'ready')}
                                  </span>
                                </td>
                                <td class="text-right">
                                  <button
                                    type="button"
                                    class="btn btn--ghost btn--sm text-[var(--danger)]"
                                    onClick={async () => {
                                      const r = await api.disconnectMcp(name);
                                      setExtNote(r.ok ? `Disconnected ${name}` : `Disconnect (${r.error.code})`);
                                      await loadExtensions();
                                    }}
                                  >
                                    {tr('Ngắt kết nối', 'Disconnect')}
                                  </button>
                                </td>
                              </tr>
                            );
                          }}
                        </For>
                      </tbody>
                    </table>
                  </div>
                </Show>
              </div>
            </section>

            {/* 2. Cordis Plugins, Lifecycle Hooks & Workflow Recipes Grid */}
            <div class="grid grid-cols-1 lg:grid-cols-3 gap-5">
              {/* Cordis Plugins Card */}
              <section class="card">
                <div class="card__header">
                  <h2 class="card__title">Cordis Plugins ({fmtNumber(cordis().length)})</h2>
                </div>
                <div class="card__body divide-y divide-[var(--line-1)] max-h-64 overflow-y-auto">
                  <For each={cordis()}>
                    {(pl) => {
                      const id = String(pl.id ?? pl.name ?? 'plugin');
                      const enabled = pl.enabled !== false;
                      return (
                        <div class="py-2.5 first:pt-0 last:pb-0 flex items-center justify-between gap-2">
                          <span class="font-mono text-[var(--fs-sm)] truncate">{id}</span>
                          <div class="flex items-center gap-1.5 shrink-0">
                            <button
                              type="button"
                              role="switch"
                              aria-checked={enabled}
                              class="om-switch"
                              onClick={async () => {
                                const r = await api.toggleCordis(id, !enabled);
                                setExtNote(
                                  r.ok ? `Cordis ${id} -> ${!enabled ? 'ON' : 'OFF'}` : `Cordis (${r.error.code})`,
                                );
                                await loadExtensions();
                              }}
                            >
                              <span class="om-switch-thumb" />
                            </button>
                            <button
                              type="button"
                              class="btn btn--ghost btn--icon btn--sm"
                              title={tr('Khôi phục plugin', 'Rollback plugin')}
                              onClick={async () => {
                                const r = await api.rollbackCordis(id);
                                setExtNote(r.ok ? `Rolled back ${id}` : `Rollback (${r.error.code})`);
                                await loadExtensions();
                              }}
                            >
                              <RotateCcw class="w-3.5 h-3.5" />
                            </button>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </section>

              {/* Lifecycle Hooks Card */}
              <section class="card">
                <div class="card__header">
                  <h2 class="card__title">
                    {tr('Hook vòng đời', 'Lifecycle Hooks')} ({fmtNumber(hooks().length)})
                  </h2>
                </div>
                <div class="card__body divide-y divide-[var(--line-1)] max-h-64 overflow-y-auto">
                  <For each={hooks()}>
                    {(hk) => {
                      const id = String(hk.id ?? hk.name ?? hk.event ?? 'hook');
                      const enabled = hk.enabled !== false;
                      return (
                        <div class="py-2.5 first:pt-0 last:pb-0 flex items-center justify-between gap-2">
                          <span class="font-mono text-[var(--fs-sm)] truncate">{id}</span>
                          <button
                            type="button"
                            role="switch"
                            aria-checked={enabled}
                            class="om-switch"
                            onClick={async () => {
                              const r = await api.toggleHook(id, !enabled);
                              setExtNote(r.ok ? `Hook ${id} -> ${!enabled ? 'ON' : 'OFF'}` : `Hook (${r.error.code})`);
                              await loadExtensions();
                            }}
                          >
                            <span class="om-switch-thumb" />
                          </button>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </section>

              {/* Workflow Recipes Card */}
              <section class="card">
                <div class="card__header">
                  <h2 class="card__title">
                    {tr('Công thức quy trình', 'Workflow Recipes')} ({fmtNumber(recipes().length)})
                  </h2>
                </div>
                <div class="card__body divide-y divide-[var(--line-1)] max-h-64 overflow-y-auto">
                  <For each={recipes()}>
                    {(rc) => {
                      const name = String(rc.name ?? rc.id ?? rc.title ?? 'recipe');
                      return (
                        <div class="py-2.5 first:pt-0 last:pb-0 flex items-center justify-between gap-2">
                          <span class="font-mono text-[var(--fs-sm)] truncate">{name}</span>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm"
                            onClick={async () => {
                              const r = await api.renderRecipe(name);
                              setExtPreview(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                              setExtNote(`Rendered recipe ${name}`);
                            }}
                          >
                            <Play class="w-3 h-3" />
                            <span>Render</span>
                          </button>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </section>
            </div>

            <Show when={extPreview()}>
              <StructuredPayloadView data={extPreview()} title="Extension / Recipe / Tool Output" />
            </Show>
          </div>
        </section>
      </Show>
    </div>
  );
}
