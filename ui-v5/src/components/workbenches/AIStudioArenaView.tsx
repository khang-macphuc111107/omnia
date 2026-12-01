import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import {
  Check,
  Code2,
  Copy,
  Download,
  Edit3,
  GitCompare,
  Layers,
  Loader2,
  PanelLeft,
  Play,
  Plus,
  RefreshCw,
  Save,
  Scale,
  Square,
  Trash2,
  Trophy,
  Wand2,
  X,
} from 'lucide-solid';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { langPref } from '@/i18n';
import { resolveStudioOrigin } from '@/lib/studio';
import {
  DEFAULT_MODEL_CATALOG,
  activePersonaId as globalActivePersonaId,
  flashNotice,
  modelCatalog,
  openCanvasArtifact,
  openWorkbench,
  privacyMask,
  refreshStudioPersonas,
  selectStudioPersona,
  setCommandPaletteOpen,
  setSidebarOpen,
  studioPersonas as globalPersonas,
  updateDualModelConfig,
} from '@/state/studio';
import type { EffortLevel, FocusMode, StudioPersona } from '@/types';
import { handleRichMarkdownClick, renderRichMarkdown } from '@/utils/markdown';
import { downloadTextFile, maskText } from '@/utils/privacy';
import { formatCost6, formatMs } from '@/utils/stats';

type ArenaTab = 'compare' | 'leaderboard' | 'gems' | 'lab';
type CodeSnippetLang = 'curl' | 'typescript' | 'python-httpx' | 'python-openai' | 'rust';

interface SchemaValidationInfo {
  provided: boolean;
  valid: boolean;
  error?: string;
}

interface ArenaModelOutput {
  model: string;
  providerId: string;
  wireApi: string;
  status: string;
  ok: boolean;
  text: string;
  thinkingText?: string;
  error?: string;
  ttftMs: number | null;
  totalMs: number | null;
  tokensPerSecond: number | null;
  inputTokens: number;
  outputTokens: number;
  cachedTokens: number;
  costUsd: number;
  schemaValidation?: SchemaValidationInfo;
}

interface LeaderboardEntry {
  modelId: string;
  elo: number;
  wins: number;
  losses: number;
  ties: number;
  matches: number;
  winRatePct: number;
  avgTtftMs: number | null;
  avgTps: number | null;
  avgCostUsd: number | null;
}

interface RecentArenaRun {
  runId: string;
  prompt: string;
  models: string[];
  elapsedMs: number;
  winner?: string;
  recordedAt: string;
}

interface ModelCostEstimate {
  modelId: string;
  providerId: string;
  inputPerM: number;
  outputPerM: number;
  estimatedTotalUsd: number;
  contextWindow: number;
  contextFillPct: number;
}

interface StudioEstimateSnapshot {
  source: 'live' | 'local';
  inputTokens: number;
  estimatedOutputTokens: number;
  perModel: ModelCostEstimate[];
  totalEstimatedUsd: number;
}

interface ArenaInterruptedReceipt {
  runId: string;
  cancelledAtIso: string;
  elapsedMs: number;
  models: string[];
  arenaCancelStatus: string;
  routerCancelStatus: string;
  detail: string;
}

interface LexicalDiffToken {
  text: string;
  kind: 'same' | 'a-only' | 'b-only';
}

const EFFORT_LEVELS: EffortLevel[] = ['low', 'medium', 'high', 'xhigh', 'max'];
const FOCUS_MODES: FocusMode[] = ['solo', 'web', 'academic', 'code', 'rag', 'deep'];
const DEFAULT_ARENA_PREFS = ['claude-sonnet-5-5', 'gpt-6.2-sol', 'gemini-4-carbon'];

const LOCAL_MODEL_PRICING: Record<string, { inPerM: number; outPerM: number; ctx: number }> = {
  'claude-sonnet-5-5': { inPerM: 3.0, outPerM: 15.0, ctx: 200000 },
  'claude-opus-5-5': { inPerM: 15.0, outPerM: 75.0, ctx: 200000 },
  'gpt-6.2-sol': { inPerM: 2.5, outPerM: 10.0, ctx: 400000 },
  'gpt-6-luna': { inPerM: 1.5, outPerM: 6.0, ctx: 400000 },
  'gemini-4-carbon': { inPerM: 1.25, outPerM: 5.0, ctx: 1000000 },
  'gemini-3.8-flash': { inPerM: 0.15, outPerM: 0.6, ctx: 1000000 },
};

const PROMPT_PRESETS = [
  {
    label: 'Architecture Tradeoff',
    prompt:
      'Compare SQLite WAL with cooperative leases vs embedded RocksDB for a local-first Windows desktop AI workbench. Include a compact Markdown table and concrete recommendation.',
    enableSchema: false,
  },
  {
    label: 'JSON Extraction',
    prompt:
      'Extract key milestones, risks, and modules from: "Omnia Studio v5 ships 17 Rust crates with embedded SolidJS UI, parallel arena compare, and offline artifact canvas." Return strict JSON matching the schema.',
    enableSchema: true,
  },
  {
    label: 'Algorithm Proof',
    prompt:
      'Prove the optimal competitive ratio of deterministic ski-rental and write a clean Rust implementation with unit tests and KaTeX equations.',
    enableSchema: false,
  },
];

const SCHEMA_TEMPLATES: Array<{ key: string; label: string; schema: string }> = [
  {
    key: 'extraction',
    label: 'Extraction',
    schema: JSON.stringify(
      {
        type: 'object',
        required: ['summary', 'entities', 'confidence'],
        properties: {
          summary: { type: 'string' },
          entities: {
            type: 'array',
            items: {
              type: 'object',
              required: ['name', 'kind'],
              properties: { name: { type: 'string' }, kind: { type: 'string' } },
            },
          },
          confidence: { type: 'number', minimum: 0, maximum: 1 },
        },
        additionalProperties: false,
      },
      null,
      2,
    ),
  },
  {
    key: 'code_audit',
    label: 'Code Audit',
    schema: JSON.stringify(
      {
        type: 'object',
        required: ['verdict', 'risk_score', 'findings'],
        properties: {
          verdict: { type: 'string', enum: ['pass', 'needs_changes', 'critical'] },
          risk_score: { type: 'number', minimum: 0, maximum: 100 },
          findings: {
            type: 'array',
            items: {
              type: 'object',
              required: ['severity', 'title', 'recommendation'],
              properties: {
                severity: { type: 'string', enum: ['critical', 'high', 'medium', 'low'] },
                title: { type: 'string' },
                recommendation: { type: 'string' },
              },
            },
          },
        },
        additionalProperties: false,
      },
      null,
      2,
    ),
  },
  {
    key: 'comparison_matrix',
    label: 'Comparison Matrix',
    schema: JSON.stringify(
      {
        type: 'object',
        required: ['topic', 'options', 'recommended'],
        properties: {
          topic: { type: 'string' },
          options: {
            type: 'array',
            items: {
              type: 'object',
              required: ['name', 'score', 'pros', 'cons'],
              properties: {
                name: { type: 'string' },
                score: { type: 'number', minimum: 0, maximum: 10 },
                pros: { type: 'array', items: { type: 'string' } },
                cons: { type: 'array', items: { type: 'string' } },
              },
            },
          },
          recommended: { type: 'string' },
        },
        additionalProperties: false,
      },
      null,
      2,
    ),
  },
];

let arenaMermaidLib: typeof import('mermaid').default | null = null;
let arenaMermaidSeq = 0;

async function hydrateArenaMermaid(container: HTMLElement): Promise<void> {
  const nodes = container.querySelectorAll<HTMLElement>('.omnia-mermaid[data-mermaid]');
  if (nodes.length === 0) return;
  if (!arenaMermaidLib) {
    const mod = await import('mermaid');
    arenaMermaidLib = mod.default;
  }
  const light = typeof document !== 'undefined' && document.documentElement.getAttribute('data-theme') === 'alabaster';
  arenaMermaidLib.initialize({ startOnLoad: false, securityLevel: 'strict', theme: light ? 'default' : 'dark' });
  for (const el of nodes) {
    if (el.dataset.rendered === 'true') continue;
    const raw = decodeURIComponent(el.dataset.mermaid || '');
    if (!raw.trim()) continue;
    try {
      const { svg } = await arenaMermaidLib.render(`omnia-arena-mmd-${++arenaMermaidSeq}`, raw);
      el.innerHTML = svg;
      el.dataset.rendered = 'true';
    } catch {
      // keep source fallback
    }
  }
}

async function fetchJsonSafe<T = Record<string, unknown>>(
  path: string,
  init?: RequestInit,
): Promise<{ ok: true; data: T } | { ok: false; status: number; code: string; message: string }> {
  try {
    const res = await fetch(path, {
      ...init,
      headers: { 'Content-Type': 'application/json', ...(init?.headers || {}) },
    });
    const text = await res.text();
    let parsed: unknown = {};
    if (text) {
      try {
        parsed = JSON.parse(text);
      } catch {
        return { ok: false, status: res.status, code: 'invalid_json', message: text.slice(0, 180) || res.statusText };
      }
    }
    if (!res.ok) {
      const rec = (parsed && typeof parsed === 'object' ? parsed : {}) as Record<string, unknown>;
      return {
        ok: false,
        status: res.status,
        code: String(rec.error || rec.code || `http_${res.status}`),
        message: String(rec.message || res.statusText || 'Request failed'),
      };
    }
    return { ok: true, data: parsed as T };
  } catch (err) {
    const isAbort = err instanceof Error && err.name === 'AbortError';
    return {
      ok: false,
      status: 0,
      code: isAbort ? 'aborted' : 'network_unreachable',
      message: isAbort ? 'Cancelled by user' : err instanceof Error ? err.message : 'Network error',
    };
  }
}

function shortModelLabel(spec: string): string {
  const parts = spec.split('/');
  return parts.length > 1 ? parts.slice(1).join('/') : spec;
}

function inferProvider(spec: string): string {
  if (spec.includes('/')) return spec.split('/')[0];
  const lower = spec.toLowerCase();
  if (lower.includes('claude')) return 'htmustc-claude';
  if (lower.includes('gemini')) return 'htmustc-gemini';
  return 'htmustc-openai';
}

function lookupLocalPricing(spec: string): { inPerM: number; outPerM: number; ctx: number } {
  const short = shortModelLabel(spec).toLowerCase();
  for (const [k, v] of Object.entries(LOCAL_MODEL_PRICING)) {
    if (short.includes(k) || spec.toLowerCase().includes(k)) return v;
  }
  if (short.includes('opus')) return { inPerM: 15.0, outPerM: 75.0, ctx: 200000 };
  if (short.includes('flash') || short.includes('mini')) return { inPerM: 0.2, outPerM: 0.8, ctx: 400000 };
  return { inPerM: 2.5, outPerM: 10.0, ctx: 200000 };
}

function estimateTokensApprox(text: string): number {
  const clean = text.trim();
  return clean ? Math.max(1, Math.ceil(clean.length / 4)) : 0;
}

function validateJsonOutputAgainstSchema(rawText: string, schemaObj: Record<string, unknown> | null): SchemaValidationInfo {
  const trimmed = rawText.trim();
  if (!trimmed) return { provided: Boolean(schemaObj), valid: false, error: 'Empty output' };
  const fenceMatch = trimmed.match(/```(?:json)?\s*\n([\s\S]*?)```/i);
  const candidate = fenceMatch ? fenceMatch[1].trim() : trimmed;
  let parsed: unknown;
  try {
    parsed = JSON.parse(candidate);
  } catch (err) {
    return { provided: Boolean(schemaObj), valid: false, error: err instanceof Error ? err.message : 'Invalid JSON' };
  }
  if (!schemaObj) return { provided: false, valid: true };
  if (schemaObj.type === 'object') {
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return { provided: true, valid: false, error: 'Expected JSON object' };
    }
    const rec = parsed as Record<string, unknown>;
    if (Array.isArray(schemaObj.required)) {
      const missing = schemaObj.required.map(String).filter((k) => !(k in rec) || rec[k] === undefined);
      if (missing.length > 0) return { provided: true, valid: false, error: `Missing keys: ${missing.join(', ')}` };
    }
  }
  return { provided: true, valid: true };
}

function normalizeArenaOutput(raw: Record<string, unknown>, idx: number): ArenaModelOutput {
  const numOrNull = (val: unknown): number | null => {
    if (val === null || val === undefined || val === '') return null;
    const n = Number(val);
    return Number.isFinite(n) ? n : null;
  };
  const rawSv = (raw.schemaValidation ?? raw.schema_validation) as Record<string, unknown> | undefined;
  const schemaValidation =
    rawSv && typeof rawSv === 'object'
      ? { provided: Boolean(rawSv.provided ?? true), valid: Boolean(rawSv.valid), error: rawSv.error ? String(rawSv.error) : undefined }
      : undefined;
  const model = String(raw.model ?? raw.modelId ?? raw.model_id ?? `model-${idx + 1}`);
  const status = String(raw.status ?? (raw.ok ? 'ok' : 'error'));
  return {
    model,
    providerId: String(raw.providerId ?? raw.provider_id ?? inferProvider(model)),
    wireApi: String(raw.wireApi ?? raw.wire_api ?? 'responses'),
    status,
    ok: Boolean(raw.ok ?? (status === 'ok' || status === 'completed')),
    text: String(raw.text ?? raw.content ?? raw.output ?? ''),
    thinkingText: raw.thinkingText ? String(raw.thinkingText) : raw.thinking_text ? String(raw.thinking_text) : undefined,
    error: raw.error ? String(raw.error) : undefined,
    ttftMs: numOrNull(raw.ttftMs ?? raw.ttft_ms),
    totalMs: numOrNull(raw.totalMs ?? raw.total_ms ?? raw.durationMs ?? raw.duration_ms),
    tokensPerSecond: numOrNull(raw.tokensPerSecond ?? raw.tokens_per_second ?? raw.tps),
    inputTokens: Number(raw.inputTokens ?? raw.input_tokens ?? 0) || 0,
    outputTokens: Number(raw.outputTokens ?? raw.output_tokens ?? 0) || 0,
    cachedTokens: Number(raw.cachedTokens ?? raw.cached_tokens ?? 0) || 0,
    costUsd: Number(raw.costUsd ?? raw.cost_usd ?? 0) || 0,
    schemaValidation,
  };
}

function normalizeLeaderboard(rawList: unknown): LeaderboardEntry[] {
  if (!Array.isArray(rawList)) return [];
  const numOrNull = (v: unknown): number | null => {
    if (v === null || v === undefined || v === '') return null;
    const n = Number(v);
    return Number.isFinite(n) ? n : null;
  };
  return rawList.map((entry) => {
    const r = (entry && typeof entry === 'object' ? entry : {}) as Record<string, unknown>;
    const wins = Number(r.wins ?? 0) || 0;
    const losses = Number(r.losses ?? 0) || 0;
    const ties = Number(r.ties ?? 0) || 0;
    const matches = Number(r.matches ?? wins + losses + ties) || 0;
    const computedRate = matches > 0 ? ((wins + ties * 0.5) / matches) * 100 : 0;
    return {
      modelId: String(r.modelId ?? r.model_id ?? r.model ?? 'unknown'),
      elo: Number(r.elo ?? 1500) || 1500,
      wins,
      losses,
      ties,
      matches,
      winRatePct: Number(r.winRatePct ?? r.win_rate_pct ?? computedRate) || 0,
      avgTtftMs: numOrNull(r.avgTtftMs ?? r.avg_ttft_ms),
      avgTps: numOrNull(r.avgTps ?? r.avg_tps),
      avgCostUsd: numOrNull(r.avgCostUsd ?? r.avg_cost_usd),
    };
  });
}

function normalizePersonas(rawList: unknown): StudioPersona[] {
  if (!Array.isArray(rawList)) return [];
  return rawList.map((entry, idx) => {
    const r = (entry && typeof entry === 'object' ? entry : {}) as Record<string, unknown>;
    const eff = String(r.effort ?? 'max') as EffortLevel;
    const focus = String(r.focusMode ?? r.focus_mode ?? 'solo') as FocusMode;
    return {
      id: String(r.id ?? `persona-${idx}`),
      name: String(r.name ?? 'Unnamed Gem'),
      icon: String(r.icon ?? 'GEM'),
      description: String(r.description ?? ''),
      modelId: String(r.modelId ?? r.model_id ?? 'htmustc-claude/claude-sonnet-5-5'),
      effort: EFFORT_LEVELS.includes(eff) ? eff : 'max',
      temperature: Number.isFinite(Number(r.temperature)) ? Number(r.temperature) : 0.7,
      topP: Number.isFinite(Number(r.topP ?? r.top_p)) ? Number(r.topP ?? r.top_p) : 0.95,
      systemPrompt: String(r.systemPrompt ?? r.system_prompt ?? ''),
      focusMode: FOCUS_MODES.includes(focus) ? focus : 'solo',
      pinnedFiles: Array.isArray(r.pinnedFiles ?? r.pinned_files) ? ((r.pinnedFiles ?? r.pinned_files) as unknown[]).map(String) : [],
    };
  });
}

function computeLexicalWordDiff(textA: string, textB: string) {
  const wordsA = textA.trim() ? textA.trim().split(/\s+/).slice(0, 360) : [];
  const wordsB = textB.trim() ? textB.trim().split(/\s+/).slice(0, 360) : [];
  const m = wordsA.length;
  const n = wordsB.length;
  if (m === 0 && n === 0) return { leftTokens: [] as LexicalDiffToken[], rightTokens: [] as LexicalDiffToken[], similarityPct: 100 };
  const dp: Uint16Array[] = Array.from({ length: m + 1 }, () => new Uint16Array(n + 1));
  for (let i = m - 1; i >= 0; i--) {
    for (let j = n - 1; j >= 0; j--) {
      dp[i][j] = wordsA[i] === wordsB[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const leftTokens: LexicalDiffToken[] = [];
  const rightTokens: LexicalDiffToken[] = [];
  let i = 0;
  let j = 0;
  let shared = 0;
  let uniq = 0;
  while (i < m && j < n) {
    if (wordsA[i] === wordsB[j]) {
      leftTokens.push({ text: wordsA[i], kind: 'same' });
      rightTokens.push({ text: wordsB[j], kind: 'same' });
      shared++;
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) {
      leftTokens.push({ text: wordsA[i++], kind: 'a-only' });
      uniq++;
    } else {
      rightTokens.push({ text: wordsB[j++], kind: 'b-only' });
      uniq++;
    }
  }
  while (i < m) {
    leftTokens.push({ text: wordsA[i++], kind: 'a-only' });
    uniq++;
  }
  while (j < n) {
    rightTokens.push({ text: wordsB[j++], kind: 'b-only' });
    uniq++;
  }
  const denom = shared + uniq;
  return { leftTokens, rightTokens, similarityPct: denom > 0 ? Math.round((shared / denom) * 100) : 100 };
}

function buildCodeSnippet(
  lang: CodeSnippetLang,
  opts: {
    models: string[];
    prompt: string;
    systemPrompt: string;
    effort: EffortLevel;
    temperature: number;
    topP: number;
    maxTokens: number;
    stopSequences: string[];
    schemaEnabled: boolean;
    schemaObject: Record<string, unknown> | null;
  },
): string {
  const primaryModel = opts.models[0] || 'htmustc-claude/claude-sonnet-5-5';
  const payload: Record<string, unknown> = {
    prompt: opts.prompt || 'Explain cooperative process leases in SQLite WAL.',
    models: opts.models,
    effort: opts.effort,
    temperature: opts.temperature,
    topP: opts.topP,
    maxTokens: opts.maxTokens,
    live: true,
  };
  if (opts.systemPrompt.trim()) payload.systemPrompt = opts.systemPrompt.trim();
  if (opts.stopSequences.length > 0) payload.stopSequences = opts.stopSequences;
  if (opts.schemaEnabled && opts.schemaObject) payload.jsonSchema = opts.schemaObject;

  const origin = resolveStudioOrigin();
  const arenaCompareUrl = `${origin}/api/v5/arena/compare`;
  const openaiBaseUrl = `${origin}/v1`;
  const jsonBody = JSON.stringify(payload, null, 2);

  if (lang === 'curl') {
    const escaped = jsonBody.replace(/'/g, "'\\''");
    return [
      `curl -sS -X POST "${arenaCompareUrl}" \\`,
      '  -H "Content-Type: application/json" \\',
      `  -d '${escaped}'`,
    ].join('\n');
  }
  if (lang === 'typescript') {
    return [
      `const payload = ${jsonBody};`,
      '',
      `const res = await fetch("${arenaCompareUrl}", {`,
      '  method: "POST",',
      '  headers: { "Content-Type": "application/json" },',
      '  body: JSON.stringify(payload),',
      '});',
      'if (!res.ok) throw new Error(`HTTP ${res.status}: ${await res.text()}`);',
      'const data = await res.json();',
      'console.log(data.results);',
    ].join('\n');
  }
  if (lang === 'python-httpx') {
    return [
      'import json',
      'import httpx',
      '',
      `payload = json.loads(${JSON.stringify(jsonBody)})`,
      '',
      'with httpx.Client(timeout=120.0) as client:',
      `    resp = client.post("${arenaCompareUrl}", json=payload)`,
      '    resp.raise_for_status()',
      '    for item in resp.json().get("results", []):',
      '        print(item["model"], item.get("ttftMs"), item.get("text") or item.get("error"))',
    ].join('\n');
  }
  if (lang === 'python-openai') {
    const msgs: Array<{ role: string; content: string }> = [];
    if (opts.systemPrompt.trim()) msgs.push({ role: 'system', content: opts.systemPrompt.trim() });
    msgs.push({ role: 'user', content: opts.prompt || 'Explain cooperative process leases in SQLite WAL.' });
    return [
      'import os',
      'from openai import OpenAI',
      '',
      'client = OpenAI(',
      `    base_url=os.environ.get("OMNIA_BASE_URL", "${openaiBaseUrl}"),`,
      '    api_key=os.environ.get("OMNIA_API_KEY", ""),',
      ')',
      '',
      'response = client.chat.completions.create(',
      `    model=${JSON.stringify(primaryModel)},`,
      `    messages=${JSON.stringify(msgs, null, 4)},`,
      `    temperature=${opts.temperature},`,
      `    top_p=${opts.topP},`,
      `    max_tokens=${opts.maxTokens},`,
      `    reasoning_effort=${JSON.stringify(opts.effort)},`,
      ')',
      'print(response.choices[0].message.content)',
    ].join('\n');
  }
  return [
    'use reqwest::Client;',
    'use serde_json::Value;',
    '',
    '#[tokio::main]',
    'async fn main() -> Result<(), Box<dyn std::error::Error>> {',
    '    let client = Client::new();',
    `    let payload: Value = serde_json::from_str(r##"${jsonBody}"##)?;`,
    `    let resp: Value = client.post("${arenaCompareUrl}").json(&payload).send().await?.json().await?;`,
    '    println!("{}", serde_json::to_string_pretty(&resp)?);',
    '    Ok(())',
    '}',
  ].join('\n');
}

function ArenaProseOutput(props: { text: string }) {
  let hostRef: HTMLDivElement | undefined;
  const html = createMemo(() => renderRichMarkdown(maskText(props.text, privacyMask())));

  createEffect(() => {
    html();
    if (hostRef) {
      queueMicrotask(() => {
        if (hostRef) void hydrateArenaMermaid(hostRef);
      });
    }
  });

  return (
    <div
      ref={hostRef}
      class="om-prose text-[13.5px] min-w-0"
      onClick={(e) => handleRichMarkdownClick(e, { onNotify: flashNotice })}
      innerHTML={html()}
    />
  );
}

export function AIStudioArenaView() {
  const vi = () => langPref() === 'vi';
  const catalogEntries = createMemo(() => (modelCatalog.length > 0 ? modelCatalog : DEFAULT_MODEL_CATALOG));

  const initialDefaultModels = () => {
    const list = catalogEntries();
    const resolved: string[] = [];
    for (const pref of DEFAULT_ARENA_PREFS) {
      const match = list.find((m) => m.spec.toLowerCase().includes(pref.toLowerCase()));
      if (match && !resolved.includes(match.spec)) resolved.push(match.spec);
    }
    if (resolved.length < 2) {
      for (const m of list) {
        if (!resolved.includes(m.spec)) resolved.push(m.spec);
        if (resolved.length >= 2) break;
      }
    }
    return resolved.slice(0, 2);
  };

  const [activeTab, setActiveTab] = createSignal<ArenaTab>('compare');

  // Compare State
  const [selectedModels, setSelectedModels] = createSignal<string[]>(initialDefaultModels());
  const [customModelInput, setCustomModelInput] = createSignal('');
  const [prompt, setPrompt] = createSignal('');
  const [systemPrompt, setSystemPrompt] = createSignal('');
  const [showSystemBar, setShowSystemBar] = createSignal(false);
  const [effort, setEffort] = createSignal<EffortLevel>('max');
  const [temperature, setTemperature] = createSignal(0.7);
  const [topP, setTopP] = createSignal(0.95);
  const [maxTokens, setMaxTokens] = createSignal(4096);
  const [stopSequences, setStopSequences] = createSignal<string[]>([]);
  const [stopSeqDraft, setStopSeqDraft] = createSignal('');
  const [schemaEnabled, setSchemaEnabled] = createSignal(false);
  const [schemaText, setSchemaText] = createSignal(SCHEMA_TEMPLATES[0].schema);

  const [running, setRunning] = createSignal(false);
  const [cancelling, setCancelling] = createSignal(false);
  const [runElapsedMs, setRunElapsedMs] = createSignal(0);
  const [activeRunId, setActiveRunId] = createSignal('');
  const [interruptedReceipt, setInterruptedReceipt] = createSignal<ArenaInterruptedReceipt | null>(null);
  const [results, setResults] = createSignal<ArenaModelOutput[]>([]);
  const [votedWinner, setVotedWinner] = createSignal<string | null>(null);
  const [voting, setVoting] = createSignal(false);
  const [arenaError, setArenaError] = createSignal('');
  const [copiedModel, setCopiedModel] = createSignal<string | null>(null);
  const [expandedThinking, setExpandedThinking] = createSignal<Record<string, boolean>>({});
  const [diffOpen, setDiffOpen] = createSignal(false);
  const [diffModelA, setDiffModelA] = createSignal('');
  const [diffModelB, setDiffModelB] = createSignal('');

  // Leaderboard & Recent Runs
  const [leaderboard, setLeaderboard] = createSignal<LeaderboardEntry[]>([]);
  const [leaderboardLoading, setLeaderboardLoading] = createSignal(false);
  const [recentRuns, setRecentRuns] = createSignal<RecentArenaRun[]>([]);

  // Gems / StudioPersona CRUD
  const [personas, setPersonas] = createSignal<StudioPersona[]>([...globalPersonas]);
  const [personasLoading, setPersonasLoading] = createSignal(false);
  const [editingPersonaId, setEditingPersonaId] = createSignal<string | null>(null);
  const [pName, setPName] = createSignal('');
  const [pIcon, setPIcon] = createSignal('GEM');
  const [pDesc, setPDesc] = createSignal('');
  const [pModel, setPModel] = createSignal('htmustc-claude/claude-sonnet-5-5');
  const [pEffort, setPEffort] = createSignal<EffortLevel>('max');
  const [pTemp, setPTemp] = createSignal(0.3);
  const [pTopP, setPTopP] = createSignal(0.95);
  const [pFocus, setPFocus] = createSignal<FocusMode>('solo');
  const [pSystem, setPSystem] = createSignal('');
  const [savingPersona, setSavingPersona] = createSignal(false);

  // Parameter Lab Code Snippet & Estimate
  const [codeLang, setCodeLang] = createSignal<CodeSnippetLang>('curl');
  const [copiedCode, setCopiedCode] = createSignal(false);
  const [liveEstimate, setLiveEstimate] = createSignal<StudioEstimateSnapshot | null>(null);

  let runTimer: ReturnType<typeof setInterval> | null = null;
  let estimateTimer: ReturnType<typeof setTimeout> | null = null;
  let arenaAbortController: AbortController | null = null;
  let runStartedAtPerf = 0;

  const parsedSchema = createMemo<{ valid: boolean; obj: Record<string, unknown> | null; error?: string }>(() => {
    const raw = schemaText().trim();
    if (!raw) return { valid: false, obj: null, error: 'Schema cannot be empty' };
    try {
      const parsed = JSON.parse(raw);
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        return { valid: false, obj: null, error: 'Root schema must be a JSON object' };
      }
      return { valid: true, obj: parsed as Record<string, unknown> };
    } catch (err) {
      return { valid: false, obj: null, error: err instanceof Error ? err.message : 'Invalid JSON' };
    }
  });

  const localEstimate = createMemo<StudioEstimateSnapshot>(() => {
    const inTokens =
      estimateTokensApprox(systemPrompt()) +
      estimateTokensApprox(prompt()) +
      (schemaEnabled() ? estimateTokensApprox(schemaText()) : 0);
    const estOut = Math.min(maxTokens(), Math.max(256, Math.round(inTokens * 1.4 + 384)));
    const perModel: ModelCostEstimate[] = selectedModels().map((m) => {
      const p = lookupLocalPricing(m);
      const total = (inTokens / 1_000_000) * p.inPerM + (estOut / 1_000_000) * p.outPerM;
      return {
        modelId: m,
        providerId: inferProvider(m),
        inputPerM: p.inPerM,
        outputPerM: p.outPerM,
        estimatedTotalUsd: total,
        contextWindow: p.ctx,
        contextFillPct: p.ctx > 0 ? Math.min(100, (inTokens / p.ctx) * 100) : 0,
      };
    });
    return {
      source: 'local',
      inputTokens: inTokens,
      estimatedOutputTokens: estOut,
      perModel,
      totalEstimatedUsd: perModel.reduce((acc, item) => acc + item.estimatedTotalUsd, 0),
    };
  });

  const activeEstimate = createMemo(() => liveEstimate() ?? localEstimate());

  const loadLeaderboard = async () => {
    setLeaderboardLoading(true);
    const res = await fetchJsonSafe<Record<string, unknown>>('/api/v5/arena/leaderboard');
    if (res.ok) {
      setLeaderboard(normalizeLeaderboard(res.data.leaderboard ?? res.data.entries ?? res.data.items));
      const rawRuns = (res.data.recentRuns ?? res.data.recent_runs ?? res.data.runs) as Array<Record<string, unknown>> | undefined;
      if (Array.isArray(rawRuns) && rawRuns.length > 0) {
        const mapped: RecentArenaRun[] = rawRuns.map((r, i) => ({
          runId: String(r.runId ?? r.run_id ?? `run-${i}`),
          prompt: String(r.prompt ?? ''),
          models: Array.isArray(r.models) ? r.models.map(String) : [],
          elapsedMs: Number(r.elapsedMs ?? r.elapsed_ms ?? 0) || 0,
          winner: r.winner ? String(r.winner) : undefined,
          recordedAt: String(r.recordedAt ?? r.createdAt ?? r.timestamp ?? ''),
        }));
        setRecentRuns((prev) => {
          const seen = new Set(prev.map((x) => x.runId));
          return [...prev, ...mapped.filter((m) => !seen.has(m.runId))].slice(0, 25);
        });
      }
    }
    setLeaderboardLoading(false);
  };

  const loadPersonas = async () => {
    setPersonasLoading(true);
    const res = await fetchJsonSafe<Record<string, unknown>>('/api/v5/studio/personas');
    if (res.ok) {
      const list = normalizePersonas(res.data.personas ?? res.data.items ?? res.data.gems);
      if (list.length > 0) setPersonas(list);
    }
    setPersonasLoading(false);
  };

  onMount(() => {
    void loadLeaderboard();
    void loadPersonas();
  });

  onCleanup(() => {
    if (runTimer) clearInterval(runTimer);
    if (estimateTimer) clearTimeout(estimateTimer);
    if (arenaAbortController) {
      arenaAbortController.abort();
      arenaAbortController = null;
    }
  });

  createEffect(() => {
    const pText = prompt();
    const sText = systemPrompt();
    const mods = [...selectedModels()];
    const maxTok = maxTokens();
    const useSchema = schemaEnabled();
    const sc = parsedSchema();
    setLiveEstimate(null);
    if (estimateTimer) clearTimeout(estimateTimer);
    if (!pText.trim() && !sText.trim()) return;
    estimateTimer = setTimeout(() => {
      void fetchJsonSafe<Record<string, unknown>>('/api/v5/studio/estimate', {
        method: 'POST',
        body: JSON.stringify({
          prompt: pText,
          systemPrompt: sText || undefined,
          models: mods,
          maxTokens: maxTok,
          jsonSchema: useSchema && sc.valid ? sc.obj : undefined,
        }),
      }).then((res) => {
        if (!res.ok) return;
        const d = res.data;
        const rawPer = Array.isArray(d.perModel ?? d.per_model)
          ? ((d.perModel ?? d.per_model) as Array<Record<string, unknown>>)
          : [];
        const perModel: ModelCostEstimate[] = rawPer.map((item) => {
          const mid = String(item.modelId ?? item.model_id ?? '');
          const fb = lookupLocalPricing(mid);
          return {
            modelId: mid,
            providerId: String(item.providerId ?? item.provider_id ?? inferProvider(mid)),
            inputPerM: Number(item.inputPerM ?? item.input_per_m ?? fb.inPerM) || fb.inPerM,
            outputPerM: Number(item.outputPerM ?? item.output_per_m ?? fb.outPerM) || fb.outPerM,
            estimatedTotalUsd: Number(item.estimatedTotalUsd ?? item.estimated_total_usd ?? 0) || 0,
            contextWindow: Number(item.contextWindow ?? item.context_window ?? fb.ctx) || fb.ctx,
            contextFillPct: Number(item.contextFillPct ?? item.context_fill_pct ?? 0) || 0,
          };
        });
        setLiveEstimate({
          source: 'live',
          inputTokens: Number(d.inputTokens ?? d.input_tokens ?? localEstimate().inputTokens) || 0,
          estimatedOutputTokens:
            Number(d.estimatedOutputTokens ?? d.estimated_output_tokens ?? localEstimate().estimatedOutputTokens) || 0,
          perModel: perModel.length > 0 ? perModel : localEstimate().perModel,
          totalEstimatedUsd: Number(d.totalEstimatedUsd ?? d.total_estimated_usd ?? localEstimate().totalEstimatedUsd) || 0,
        });
      });
    }, 350);
  });

  const toggleModelSelection = (spec: string) => {
    const cur = selectedModels();
    if (cur.includes(spec)) {
      if (cur.length <= 2) {
        flashNotice('Select at least 2 models to compare');
        return;
      }
      setSelectedModels(cur.filter((m) => m !== spec));
    } else {
      if (cur.length >= 4) {
        flashNotice('Arena supports up to 4 models simultaneously');
        return;
      }
      setSelectedModels([...cur, spec]);
    }
  };

  const addCustomModel = () => {
    const clean = customModelInput().trim();
    if (!clean) return;
    const cur = selectedModels();
    if (cur.includes(clean)) {
      setCustomModelInput('');
      return;
    }
    if (cur.length >= 4) {
      flashNotice('Deselect a model first (max 4)');
      return;
    }
    setSelectedModels([...cur, clean]);
    setCustomModelInput('');
  };

  const addStopSequence = () => {
    const pieces = stopSeqDraft()
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    if (pieces.length === 0) return;
    const next = [...stopSequences()];
    for (const p of pieces) {
      if (!next.includes(p) && next.length < 8) next.push(p);
    }
    setStopSequences(next);
    setStopSeqDraft('');
  };

  const cancelParallelArena = async () => {
    if (!running() || cancelling()) return;
    setCancelling(true);
    const runId = activeRunId() || `arena-${Date.now()}`;
    const models = [...selectedModels()];
    const elapsedMs = runStartedAtPerf > 0 ? Math.round(performance.now() - runStartedAtPerf) : runElapsedMs();

    if (arenaAbortController) {
      arenaAbortController.abort();
      arenaAbortController = null;
    }
    if (runTimer) {
      clearInterval(runTimer);
      runTimer = null;
    }
    setRunElapsedMs(elapsedMs);
    setRunning(false);

    const [arenaRes, routerRes] = await Promise.all([
      fetchJsonSafe<Record<string, unknown>>('/api/v5/arena/cancel', {
        method: 'POST',
        body: JSON.stringify({ runId, run_id: runId, models, note: 'user_cancelled' }),
      }),
      fetchJsonSafe<Record<string, unknown>>('/api/router/cancel', {
        method: 'POST',
        body: JSON.stringify({ sessionId: runId, runId, note: 'arena_user_cancelled' }),
      }),
    ]);

    const arenaCancelStatus = arenaRes.ok
      ? String((arenaRes.data.receipt as Record<string, unknown> | undefined)?.status ?? (arenaRes.data.cancelled ? 'cancelled' : 'acknowledged'))
      : `${arenaRes.code} (${arenaRes.status})`;
    const routerCancelStatus = routerRes.ok
      ? `${routerRes.data.cancelled ? 'cancelled' : 'clear'} (${Number(routerRes.data.cancelledCount ?? 0)})`
      : `${routerRes.code} (${routerRes.status})`;

    setInterruptedReceipt({
      runId,
      cancelledAtIso: new Date().toISOString(),
      elapsedMs,
      models,
      arenaCancelStatus,
      routerCancelStatus,
      detail:
        arenaRes.ok || routerRes.ok
          ? 'In-flight fetch aborted and Arena + Router cancellation dispatched cleanly.'
          : 'In-flight fetch aborted locally; cancel endpoints reported offline.',
    });
    setArenaError('');
    setCancelling(false);
    flashNotice(`Cancelled Arena run after ${formatMs(elapsedMs)}`);
  };

  const runParallelArena = async () => {
    const cleanPrompt = prompt().trim();
    if (!cleanPrompt) {
      flashNotice('Enter a prompt to run Arena comparison');
      return;
    }
    const models = selectedModels();
    if (models.length < 2) {
      flashNotice('Select 2 to 4 models first');
      return;
    }
    if (schemaEnabled() && !parsedSchema().valid) {
      flashNotice(`Fix JSON Schema error: ${parsedSchema().error}`);
      setActiveTab('lab');
      return;
    }

    if (arenaAbortController) arenaAbortController.abort();
    const controller = new AbortController();
    arenaAbortController = controller;
    const clientRunId = `arena-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;

    setActiveRunId(clientRunId);
    setRunning(true);
    setCancelling(false);
    setArenaError('');
    setInterruptedReceipt(null);
    setVotedWinner(null);
    setRunElapsedMs(0);
    const started = performance.now();
    runStartedAtPerf = started;
    if (runTimer) clearInterval(runTimer);
    runTimer = setInterval(() => setRunElapsedMs(Math.round(performance.now() - started)), 80);

    const payload: Record<string, unknown> = {
      runId: clientRunId,
      run_id: clientRunId,
      requestId: clientRunId,
      prompt: cleanPrompt,
      models,
      effort: effort(),
      temperature: temperature(),
      topP: topP(),
      maxTokens: maxTokens(),
      live: true,
    };
    if (systemPrompt().trim()) payload.systemPrompt = systemPrompt().trim();
    if (stopSequences().length > 0) payload.stopSequences = stopSequences();
    if (schemaEnabled() && parsedSchema().obj) payload.jsonSchema = parsedSchema().obj;

    const res = await fetchJsonSafe<Record<string, unknown>>('/api/v5/arena/compare', {
      method: 'POST',
      body: JSON.stringify(payload),
      signal: controller.signal,
    });

    if (arenaAbortController === controller) arenaAbortController = null;
    if (runTimer) {
      clearInterval(runTimer);
      runTimer = null;
    }
    const elapsed = Math.round(performance.now() - started);
    setRunElapsedMs(elapsed);
    setRunning(false);

    if (!res.ok) {
      if (res.code === 'aborted') return;
      setArenaError(`Arena compare failed (${res.code}): ${res.message}`);
      return;
    }

    const d = res.data;
    const resolvedRunId = String(d.runId ?? d.run_id ?? clientRunId);
    setActiveRunId(resolvedRunId);
    const rawResults = (d.results ?? d.outputs ?? []) as Array<Record<string, unknown>>;
    const normalized = Array.isArray(rawResults)
      ? rawResults.map((item, idx) => {
          const out = normalizeArenaOutput(item, idx);
          if (schemaEnabled() && !out.schemaValidation && out.ok && out.text.trim()) {
            out.schemaValidation = validateJsonOutputAgainstSchema(out.text, parsedSchema().obj);
          }
          return out;
        })
      : [];
    setResults(normalized);
    if (normalized.length >= 2) {
      setDiffModelA(normalized[0].model);
      setDiffModelB(normalized[1].model);
    }
    setRecentRuns((prev) => [
      { runId: resolvedRunId, prompt: cleanPrompt, models, elapsedMs: elapsed, recordedAt: new Date().toLocaleTimeString() },
      ...prev.filter((r) => r.runId !== resolvedRunId),
    ].slice(0, 25));

    if (Array.isArray(d.leaderboard)) setLeaderboard(normalizeLeaderboard(d.leaderboard));
    else void loadLeaderboard();
    flashNotice(`Arena completed (${normalized.length} models in ${formatMs(elapsed)})`);
  };

  const castWinnerVote = async (winnerModel: string, isTie = false) => {
    const current = results();
    if (current.length < 2 || voting()) return;
    setVoting(true);
    let latestLeaderboard: LeaderboardEntry[] | null = null;

    if (isTie) {
      const res = await fetchJsonSafe<Record<string, unknown>>('/api/v5/arena/vote', {
        method: 'POST',
        body: JSON.stringify({
          runId: activeRunId() || undefined,
          modelA: current[0].model,
          modelB: current[1].model,
          winner: 'tie',
          tie: true,
        }),
      });
      if (res.ok && Array.isArray(res.data.leaderboard)) latestLeaderboard = normalizeLeaderboard(res.data.leaderboard);
      setVotedWinner('__tie__');
    } else {
      const opponents = current.filter((r) => r.model !== winnerModel);
      for (const opp of opponents) {
        const res = await fetchJsonSafe<Record<string, unknown>>('/api/v5/arena/vote', {
          method: 'POST',
          body: JSON.stringify({
            runId: activeRunId() || undefined,
            modelA: winnerModel,
            modelB: opp.model,
            winner: winnerModel,
          }),
        });
        if (res.ok && Array.isArray(res.data.leaderboard)) latestLeaderboard = normalizeLeaderboard(res.data.leaderboard);
      }
      setVotedWinner(winnerModel);
    }

    setRecentRuns((prev) =>
      prev.map((r) => (r.runId === activeRunId() ? { ...r, winner: isTie ? 'Tie' : shortModelLabel(winnerModel) } : r)),
    );
    if (latestLeaderboard) setLeaderboard(latestLeaderboard);
    else await loadLeaderboard();
    setVoting(false);
    flashNotice(isTie ? 'Recorded Arena tie vote' : `Voted ${shortModelLabel(winnerModel)} as winner`);
  };

  const openInStudioCanvas = (item: ArenaModelOutput) => {
    const text = item.text || item.error || '';
    const fence = text.match(/```([a-zA-Z0-9_+#.-]*)\s*\n([\s\S]*?)```/);
    const lang = (fence?.[1] || '').toLowerCase();
    const kind =
      lang === 'html' || lang === 'htm'
        ? 'html'
        : lang === 'svg'
          ? 'svg'
          : lang === 'mermaid'
            ? 'mermaid'
            : lang === 'csv'
              ? 'csv'
              : lang === 'json'
                ? 'json'
                : fence && lang && lang !== 'md' && lang !== 'markdown'
                  ? 'code'
                  : 'markdown';
    openCanvasArtifact({
      id: `arena-${Date.now()}`,
      title: `Arena · ${shortModelLabel(item.model)}`,
      kind,
      language: lang || undefined,
      content: fence ? fence[2].trim() : text,
    });
  };

  const copyResultText = async (item: ArenaModelOutput) => {
    try {
      await navigator.clipboard.writeText(maskText(item.text || item.error || '', privacyMask()));
      setCopiedModel(item.model);
      setTimeout(() => setCopiedModel(null), 1500);
      flashNotice(`Copied ${shortModelLabel(item.model)} response`);
    } catch {
      flashNotice('Clipboard unavailable');
    }
  };

  // Gems CRUD
  const resetPersonaForm = () => {
    setEditingPersonaId(null);
    setPName('');
    setPIcon('GEM');
    setPDesc('');
    setPModel(selectedModels()[0] || 'htmustc-claude/claude-sonnet-5-5');
    setPEffort('max');
    setPTemp(0.3);
    setPTopP(0.95);
    setPFocus('solo');
    setPSystem('');
  };

  const startEditPersona = (p: StudioPersona) => {
    setEditingPersonaId(p.id);
    setPName(p.name);
    setPIcon(p.icon || 'GEM');
    setPDesc(p.description);
    setPModel(p.modelId);
    setPEffort(p.effort);
    setPTemp(p.temperature);
    setPTopP(p.topP);
    setPFocus(p.focusMode);
    setPSystem(p.systemPrompt);
  };

  const applyPersonaToArena = (p: StudioPersona) => {
    setSystemPrompt(p.systemPrompt);
    setEffort(p.effort);
    setTemperature(p.temperature);
    setTopP(p.topP);
    if (p.modelId && !selectedModels().includes(p.modelId)) {
      setSelectedModels([p.modelId, ...selectedModels().slice(0, 3)].slice(0, 4));
    }
    setActiveTab('compare');
    flashNotice(`Loaded Gem "${p.name}" into Arena`);
  };

  const activatePersonaInChat = (p: StudioPersona) => {
    selectStudioPersona(p.id);
    void updateDualModelConfig({ mainModel: p.modelId, mainEffort: p.effort });
    openWorkbench('chat');
  };

  const savePersona = async () => {
    const cleanName = pName().trim();
    if (!cleanName) {
      flashNotice('Enter a Gem name');
      return;
    }
    setSavingPersona(true);
    const res = await fetchJsonSafe<Record<string, unknown>>('/api/v5/studio/personas', {
      method: 'POST',
      body: JSON.stringify({
        id: editingPersonaId() || undefined,
        name: cleanName,
        icon: pIcon() || 'GEM',
        description: pDesc().trim(),
        modelId: pModel(),
        effort: pEffort(),
        temperature: pTemp(),
        topP: pTopP(),
        systemPrompt: pSystem(),
        focusMode: pFocus(),
        pinnedFiles: [],
      }),
    });
    setSavingPersona(false);
    if (!res.ok) {
      flashNotice(`Save Gem failed (${res.code}): ${res.message}`);
      return;
    }
    await Promise.all([loadPersonas(), refreshStudioPersonas()]);
    flashNotice(editingPersonaId() ? `Updated Gem "${cleanName}"` : `Created Gem "${cleanName}"`);
    resetPersonaForm();
  };

  const deletePersona = async (p: StudioPersona) => {
    let res = await fetchJsonSafe<Record<string, unknown>>(`/api/v5/studio/personas/${encodeURIComponent(p.id)}`, {
      method: 'DELETE',
    });
    if (!res.ok) {
      res = await fetchJsonSafe<Record<string, unknown>>('/api/v5/studio/personas/delete', {
        method: 'POST',
        body: JSON.stringify({ id: p.id }),
      });
    }
    if (!res.ok) {
      flashNotice(`Delete Gem failed (${res.code}): ${res.message}`);
      return;
    }
    if (editingPersonaId() === p.id) resetPersonaForm();
    await Promise.all([loadPersonas(), refreshStudioPersonas()]);
    flashNotice(`Deleted Gem "${p.name}"`);
  };

  const activeSnippet = createMemo(() =>
    buildCodeSnippet(codeLang(), {
      models: selectedModels(),
      prompt: prompt(),
      systemPrompt: systemPrompt(),
      effort: effort(),
      temperature: temperature(),
      topP: topP(),
      maxTokens: maxTokens(),
      stopSequences: stopSequences(),
      schemaEnabled: schemaEnabled(),
      schemaObject: parsedSchema().obj,
    }),
  );

  const copyActiveSnippet = async () => {
    try {
      await navigator.clipboard.writeText(activeSnippet());
      setCopiedCode(true);
      setTimeout(() => setCopiedCode(false), 1500);
      flashNotice(`Copied ${codeLang()} snippet`);
    } catch {
      flashNotice('Clipboard unavailable');
    }
  };

  const diffComputation = createMemo(() => {
    const list = results();
    const a = list.find((r) => r.model === diffModelA()) ?? list[0];
    const b = list.find((r) => r.model === diffModelB()) ?? list[1];
    if (!a || !b) return null;
    return { a, b, ...computeLexicalWordDiff(a.text || a.error || '', b.text || b.error || '') };
  });

  const colGridClass = createMemo(() => {
    const count = results().length;
    if (count === 2) return 'grid-cols-1 lg:grid-cols-2';
    if (count === 3) return 'grid-cols-1 lg:grid-cols-3';
    if (count >= 4) return 'grid-cols-1 md:grid-cols-2 xl:grid-cols-4';
    return 'grid-cols-1';
  });

  const leaderboardStats = createMemo(() => {
    const rows = leaderboard();
    const totalMatches = rows.reduce((acc, r) => acc + r.matches, 0);
    const topElo = rows.length > 0 ? Math.round(Math.max(...rows.map((r) => r.elo))) : 1500;
    const topModel = rows.length > 0 ? shortModelLabel(rows[0].modelId) : '—';
    return { count: rows.length, totalMatches, topElo, topModel };
  });

  const maxEstModelUsd = createMemo(() => {
    const list = activeEstimate().perModel;
    return Math.max(0.000001, ...list.map((m) => m.estimatedTotalUsd));
  });

  return (
    <div data-testid="ai-studio-arena-view" class="h-full flex flex-col overflow-hidden bg-[var(--bg)] text-[var(--text-1)]">
      {/* PR#1 Single 52px Topbar */}
      <header class="topbar">
        <div class="flex items-center gap-3 min-w-0 h-full">
          <button
            type="button"
            class="btn btn--ghost btn--sm btn--icon md:hidden shrink-0"
            aria-label={vi() ? 'Mở thanh điều hướng' : 'Open navigation'}
            onClick={() => setSidebarOpen(true)}
          >
            <PanelLeft class="w-4 h-4" />
          </button>

          <h1 class="topbar__title m-0 shrink-0">Arena</h1>

          <nav role="tablist" aria-label={vi() ? 'Các tab AI Studio Arena' : 'AI Studio Arena views'} class="tabs !border-b-0 h-full">
            {(
              [
                { id: 'compare', labelEn: 'Compare', labelVi: 'So sánh' },
                { id: 'leaderboard', labelEn: 'Leaderboard', labelVi: 'Bảng xếp hạng' },
                { id: 'gems', labelEn: 'Gems & Personas', labelVi: 'Gems & Vai trò' },
                { id: 'lab', labelEn: 'Parameter Lab', labelVi: 'Phòng tham số' },
              ] as const
            ).map((tab) => (
              <button
                type="button"
                role="tab"
                data-testid={`arena-tab-${tab.id}`}
                aria-selected={activeTab() === tab.id}
                onClick={() => setActiveTab(tab.id)}
                class="tab !h-full"
              >
                {vi() ? tab.labelVi : tab.labelEn}
              </button>
            ))}
          </nav>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <Show when={schemaEnabled()}>
            <span class={parsedSchema().valid ? 'status status--ok hidden sm:inline-flex' : 'status status--danger hidden sm:inline-flex'}>
              {parsedSchema().valid ? 'Schema ON' : vi() ? 'Lỗi Schema' : 'Schema Error'}
            </span>
          </Show>
          <span class="chip chip--mono hidden lg:inline-flex tabular-nums">
            {selectedModels().length}m · ~{activeEstimate().inputTokens} in · {formatCost6(activeEstimate().totalEstimatedUsd)}
            <Show when={running() || runElapsedMs() > 0}> · {formatMs(runElapsedMs())}</Show>
          </span>
          <button
            type="button"
            class="btn btn--ghost btn--sm hidden md:inline-flex"
            onClick={() => setCommandPaletteOpen(true)}
          >
            <span>{vi() ? 'Lệnh' : 'Commands'}</span>
            <kbd class="kbd">Ctrl K</kbd>
          </button>
        </div>
      </header>

      {/* Main Content Area */}
      <div class="flex-1 min-h-0 overflow-y-auto">
        {/* TAB 1: COMPARE */}
        <Show when={activeTab() === 'compare'}>
          <div class="max-w-[1360px] mx-auto px-6 py-5 space-y-5">
            {/* Prompt & Model Selection Card */}
            <section class="card">
              <div class="card__header">
                <div class="flex items-center gap-2 min-w-0">
                  <Scale class="w-4 h-4 text-[var(--accent-text)] shrink-0" />
                  <h2 class="card__title m-0 truncate">
                    {vi() ? 'So sánh song song 2–4 mô hình' : 'Parallel 2–4 Model Compare'}
                  </h2>
                  <span class="chip chip--mono">{effort()}</span>
                </div>
                <div class="inline-flex items-center gap-1.5 shrink-0">
                  <input
                    type="text"
                    class="input !h-[var(--h-sm)] !w-44 text-[12px]"
                    placeholder={vi() ? 'Thêm provider/model...' : 'Add provider/model...'}
                    value={customModelInput()}
                    onInput={(e) => setCustomModelInput(e.currentTarget.value)}
                    onKeyDown={(e) => {
                      if (e.isComposing || e.keyCode === 229) return;
                      if (e.key === 'Enter') addCustomModel();
                    }}
                  />
                  <button
                    type="button"
                    class="btn btn--sm btn--icon"
                    title={vi() ? 'Thêm mô hình tùy chỉnh' : 'Add custom model'}
                    onClick={addCustomModel}
                  >
                    <Plus class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              <div class="card__body space-y-4">
                {/* Model Selector Chips (2-4 models) */}
                <div class="flex flex-wrap items-center gap-1.5">
                  <For each={catalogEntries()}>
                    {(entry) => {
                      const active = () => selectedModels().includes(entry.spec);
                      return (
                        <button
                          type="button"
                          data-testid={`arena-model-chip-${shortModelLabel(entry.spec)}`}
                          aria-pressed={active()}
                          onClick={() => toggleModelSelection(entry.spec)}
                          class={active() ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                        >
                          {entry.name || shortModelLabel(entry.spec)}
                        </button>
                      );
                    }}
                  </For>
                </div>

                {/* PR#1 Composer with Warm Amber Focus Halo */}
                <div class="composer">
                  <Show when={showSystemBar()}>
                    <div class="px-3.5 py-2 border-b border-[var(--line-1)]">
                      <input
                        type="text"
                        class="w-full bg-transparent border-none outline-none text-[12.5px] text-[var(--text-2)] placeholder:text-[var(--text-3)]"
                        placeholder={vi() ? 'Chỉ dẫn hệ thống (tùy chọn)...' : 'System instruction (optional)...'}
                        value={systemPrompt()}
                        onInput={(e) => setSystemPrompt(e.currentTarget.value)}
                      />
                    </div>
                  </Show>
                  <div class="px-3.5 pt-3 pb-2">
                    <textarea
                      data-testid="arena-prompt-input"
                      rows={3}
                      class="w-full bg-transparent border-none outline-none resize-y text-[14px] leading-relaxed text-[var(--text-1)] placeholder:text-[var(--text-3)]"
                      placeholder={
                        vi()
                          ? 'Gửi cùng một câu lệnh tới 2–4 mô hình để so sánh trực tiếp... (Ctrl+Enter để chạy)'
                          : 'Ask 2–4 models the same prompt side by side... (Ctrl+Enter to run)'
                      }
                      value={prompt()}
                      onInput={(e) => setPrompt(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.isComposing || e.keyCode === 229) return;
                        if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                          e.preventDefault();
                          void runParallelArena();
                        }
                      }}
                    />
                  </div>
                  <div class="composer__footer">
                    <div class="flex flex-wrap items-center gap-1.5">
                      <button
                        type="button"
                        class="btn btn--ghost btn--sm"
                        aria-pressed={showSystemBar()}
                        onClick={() => setShowSystemBar((v) => !v)}
                      >
                        {showSystemBar() ? (vi() ? 'Ẩn System' : 'Hide System') : '+ System'}
                      </button>
                      <For each={PROMPT_PRESETS}>
                        {(preset) => (
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm"
                            onClick={() => {
                              setPrompt(preset.prompt);
                              setSchemaEnabled(preset.enableSchema);
                            }}
                          >
                            {preset.label}
                          </button>
                        )}
                      </For>
                    </div>
                    <div class="flex items-center gap-2">
                      <Show when={results().length >= 2}>
                        <button
                          type="button"
                          data-testid="arena-diff-toggle"
                          class="btn btn--ghost btn--sm"
                          aria-pressed={diffOpen()}
                          onClick={() => setDiffOpen((v) => !v)}
                        >
                          <GitCompare class="w-3.5 h-3.5" />
                          <span>{diffOpen() ? (vi() ? 'Ẩn Diff' : 'Hide Diff') : 'Diff'}</span>
                        </button>
                      </Show>
                      <Show
                        when={running()}
                        fallback={
                          <button
                            type="button"
                            data-testid="arena-run-btn"
                            class="btn btn--primary"
                            disabled={!prompt().trim() || selectedModels().length < 2}
                            onClick={() => void runParallelArena()}
                          >
                            <Play class="w-3.5 h-3.5" />
                            <span>{vi() ? 'Chạy so sánh' : 'Run Compare'}</span>
                          </button>
                        }
                      >
                        <button
                          type="button"
                          data-testid="arena-cancel-btn"
                          class="btn btn--danger"
                          disabled={cancelling()}
                          onClick={() => void cancelParallelArena()}
                        >
                          <Square class="w-3.5 h-3.5" />
                          <span>{cancelling() ? (vi() ? 'Đang hủy...' : 'Cancelling...') : vi() ? 'Hủy chạy' : 'Cancel'}</span>
                        </button>
                      </Show>
                    </div>
                  </div>
                </div>

                <Show when={arenaError()}>
                  <div class="banner banner--danger text-[12.5px]">{arenaError()}</div>
                </Show>

                <Show when={interruptedReceipt()}>
                  {(receipt) => (
                    <StructuredPayloadView
                      data={receipt()}
                      title={vi() ? 'Biên lai hủy phiên (AUD-24)' : 'Cancelled Run Receipt (AUD-24)'}
                      compact
                    />
                  )}
                </Show>
              </div>
            </section>

            {/* Optional Lexical Side-by-Side Diff */}
            <Show when={diffOpen() && diffComputation()}>
              {(diff) => (
                <section class="card">
                  <div class="card__header flex-wrap">
                    <div class="flex items-center gap-2">
                      <GitCompare class="w-4 h-4 text-[var(--accent-text)]" />
                      <span class="card__title">{vi() ? 'So sánh từ vựng' : 'Lexical Diff'}</span>
                      <span class="chip chip--accent font-mono tabular-nums">
                        {diff().similarityPct}% {vi() ? 'trùng khớp' : 'overlap'}
                      </span>
                    </div>
                    <div class="flex items-center gap-2">
                      <select
                        class="select !h-[var(--h-sm)] !w-44 text-[12px]"
                        value={diff().a.model}
                        onChange={(e) => setDiffModelA(e.currentTarget.value)}
                      >
                        <For each={results()}>{(r) => <option value={r.model}>{shortModelLabel(r.model)}</option>}</For>
                      </select>
                      <span class="text-[var(--text-3)] text-[12px]">vs</span>
                      <select
                        class="select !h-[var(--h-sm)] !w-44 text-[12px]"
                        value={diff().b.model}
                        onChange={(e) => setDiffModelB(e.currentTarget.value)}
                      >
                        <For each={results()}>{(r) => <option value={r.model}>{shortModelLabel(r.model)}</option>}</For>
                      </select>
                    </div>
                  </div>
                  <div class="card__body grid grid-cols-1 md:grid-cols-2 divide-y md:divide-y-0 md:divide-x divide-[var(--line-1)] text-[12.5px] leading-relaxed">
                    <div class="pr-0 md:pr-5 pb-3 md:pb-0">
                      <For each={diff().leftTokens}>
                        {(tok) => (
                          <span
                            class="mr-1"
                            style={{
                              color: tok.kind === 'a-only' ? 'var(--accent-text)' : 'var(--text-2)',
                              'text-decoration': tok.kind === 'a-only' ? 'underline' : 'none',
                            }}
                          >
                            {tok.text}
                          </span>
                        )}
                      </For>
                    </div>
                    <div class="pl-0 md:pl-5 pt-3 md:pt-0">
                      <For each={diff().rightTokens}>
                        {(tok) => (
                          <span
                            class="mr-1"
                            style={{
                              color: tok.kind === 'b-only' ? 'var(--ok)' : 'var(--text-2)',
                              'text-decoration': tok.kind === 'b-only' ? 'underline' : 'none',
                            }}
                          >
                            {tok.text}
                          </span>
                        )}
                      </For>
                    </div>
                  </div>
                </section>
              )}
            </Show>

            {/* Side-by-Side Response Cards */}
            <Show
              when={results().length > 0}
              fallback={
                <div class="card card--pad py-16 text-center space-y-3">
                  <Show
                    when={running()}
                    fallback={
                      <>
                        <div class="empty__icon mx-auto">
                          <Scale class="w-5 h-5 text-[var(--accent-text)]" />
                        </div>
                        <p class="text-[14px] font-medium text-[var(--text-1)] m-0">
                          {vi()
                            ? 'Chọn 2–4 mô hình và chạy câu lệnh để so sánh kết quả song song.'
                            : 'Select 2–4 models and run a prompt to compare responses side by side.'}
                        </p>
                        <p class="text-[12.5px] text-[var(--text-3)] m-0">
                          {vi()
                            ? 'Kết quả hiển thị theo cột với chấm điểm Elo và đo lường độ trễ, tốc độ, chi phí.'
                            : 'Outputs render into crisp PR#1 columns with Elo voting and TTFT / TPS / cost telemetry.'}
                        </p>
                      </>
                    }
                  >
                    <Loader2 class="w-5 h-5 animate-spin mx-auto text-[var(--accent-text)]" />
                    <p class="text-[13.5px] text-[var(--text-2)] m-0">
                      {vi()
                        ? `Đang chạy song song ${selectedModels().length} mô hình (${formatMs(runElapsedMs())})...`
                        : `Running ${selectedModels().length} models in parallel (${formatMs(runElapsedMs())})...`}
                    </p>
                  </Show>
                </div>
              }
            >
              <div data-testid="arena-results-grid" class={`grid ${colGridClass()} gap-4`}>
                <For each={results()}>
                  {(item) => (
                    <article
                      class="card flex flex-col min-w-0"
                      style={{
                        'border-color': votedWinner() === item.model ? 'var(--accent-line)' : undefined,
                      }}
                    >
                      <div class="card__header items-start">
                        <div class="min-w-0 space-y-1">
                          <div class="flex items-center gap-2">
                            <span class={item.ok ? 'dot dot--ok' : 'dot dot--danger'} />
                            <h2 class="card__title m-0 truncate">{shortModelLabel(item.model)}</h2>
                            <Show when={votedWinner() === item.model}>
                              <span class="status status--accent">{vi() ? 'Thắng' : 'Winner'}</span>
                            </Show>
                          </div>
                          <div class="flex flex-wrap items-center gap-1.5 text-[11px] font-mono tabular-nums text-[var(--text-3)]">
                            <span>TTFT {formatMs(item.ttftMs)}</span>
                            <span>·</span>
                            <span>{formatMs(item.totalMs)}</span>
                            <Show when={item.tokensPerSecond !== null}>
                              <span>· {item.tokensPerSecond!.toFixed(1)} tok/s</span>
                            </Show>
                            <span>· {item.outputTokens} tok</span>
                            <span>· {formatCost6(item.costUsd)}</span>
                          </div>
                        </div>
                        <div class="flex items-center gap-1 shrink-0">
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm btn--icon"
                            title={vi() ? 'Sao chép câu trả lời' : 'Copy answer'}
                            onClick={() => void copyResultText(item)}
                          >
                            <Show when={copiedModel() === item.model} fallback={<Copy class="w-3.5 h-3.5" />}>
                              <Check class="w-3.5 h-3.5 text-[var(--ok)]" />
                            </Show>
                          </button>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm btn--icon"
                            title={vi() ? 'Mở trong Artifact Canvas' : 'Open in Artifact Canvas'}
                            onClick={() => openInStudioCanvas(item)}
                          >
                            <Layers class="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>

                      <div class="card__body space-y-3 flex-1 min-w-0">
                        <Show when={item.schemaValidation?.provided}>
                          <div>
                            <span class={item.schemaValidation?.valid ? 'status status--ok font-mono' : 'status status--danger font-mono'}>
                              {item.schemaValidation?.valid
                                ? vi()
                                  ? 'JSON Schema hợp lệ'
                                  : 'JSON Schema valid'
                                : `JSON Schema invalid: ${item.schemaValidation?.error ?? 'mismatch'}`}
                            </span>
                          </div>
                        </Show>

                        <Show when={item.thinkingText}>
                          <div>
                            <button
                              type="button"
                              class="btn btn--ghost btn--sm"
                              onClick={() =>
                                setExpandedThinking({ ...expandedThinking(), [item.model]: !expandedThinking()[item.model] })
                              }
                            >
                              {expandedThinking()[item.model]
                                ? vi()
                                  ? 'Ẩn suy luận'
                                  : 'Hide reasoning'
                                : vi()
                                  ? 'Xem suy luận'
                                  : 'Show reasoning'}
                            </button>
                            <Show when={expandedThinking()[item.model]}>
                              <div class="mt-2 pl-3 border-l-2 border-[var(--accent-line)] text-[12.5px] text-[var(--text-2)] whitespace-pre-wrap">
                                {maskText(item.thinkingText || '', privacyMask())}
                              </div>
                            </Show>
                          </div>
                        </Show>

                        <Show
                          when={item.ok || item.text.trim().length > 0}
                          fallback={
                            <div class="banner banner--danger text-[12.5px]">
                              {item.error || `Request failed (${item.status})`}
                            </div>
                          }
                        >
                          <ArenaProseOutput text={item.text} />
                        </Show>
                      </div>
                    </article>
                  )}
                </For>
              </div>

              {/* PR#1 Elo Vote Bar */}
              <Show when={results().length >= 2}>
                <footer
                  data-testid="arena-vote-bar"
                  class="card card--pad flex flex-wrap items-center justify-between gap-3"
                >
                  <div class="flex items-center gap-2 text-[12.5px] text-[var(--text-2)]">
                    <Trophy class="w-4 h-4 text-[var(--accent-text)] shrink-0" />
                    <Show
                      when={votedWinner()}
                      fallback={
                        <span>
                          {vi()
                            ? 'Bình chọn mô hình tốt hơn để cập nhật bảng xếp hạng Elo:'
                            : 'Rate this comparison to update Elo rankings:'}
                        </span>
                      }
                    >
                      <span class="status status--ok">
                        {vi() ? 'Đã ghi nhận' : 'Vote recorded'} (
                        {votedWinner() === '__tie__' ? (vi() ? 'Hòa' : 'Tie') : shortModelLabel(votedWinner()!)})
                      </span>
                    </Show>
                  </div>
                  <div class="flex flex-wrap items-center gap-2">
                    <Show
                      when={results().length === 2}
                      fallback={
                        <For each={results()}>
                          {(r) => (
                            <button
                              type="button"
                              disabled={voting()}
                              class={votedWinner() === r.model ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                              onClick={() => void castWinnerVote(r.model, false)}
                            >
                              <Trophy class="w-3.5 h-3.5" />
                              <span>{shortModelLabel(r.model)}</span>
                            </button>
                          )}
                        </For>
                      }
                    >
                      <button
                        type="button"
                        data-testid="arena-vote-left"
                        disabled={voting()}
                        class={votedWinner() === results()[0].model ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                        onClick={() => void castWinnerVote(results()[0].model, false)}
                      >
                        <Trophy class="w-3.5 h-3.5" />
                        <span>
                          {vi() ? 'Chọn Trái' : 'Vote Left'} ({shortModelLabel(results()[0].model)})
                        </span>
                      </button>
                      <button
                        type="button"
                        data-testid="arena-vote-right"
                        disabled={voting()}
                        class={votedWinner() === results()[1].model ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                        onClick={() => void castWinnerVote(results()[1].model, false)}
                      >
                        <Trophy class="w-3.5 h-3.5" />
                        <span>
                          {vi() ? 'Chọn Phải' : 'Vote Right'} ({shortModelLabel(results()[1].model)})
                        </span>
                      </button>
                    </Show>
                    <button
                      type="button"
                      data-testid="arena-vote-tie"
                      disabled={voting()}
                      class={votedWinner() === '__tie__' ? 'btn btn--primary btn--sm' : 'btn btn--ghost btn--sm'}
                      onClick={() => void castWinnerVote('', true)}
                    >
                      {vi() ? 'Hòa' : 'Tie'}
                    </button>
                  </div>
                </footer>
              </Show>
            </Show>
          </div>
        </Show>

        {/* TAB 2: LEADERBOARD & RECENT RUNS */}
        <Show when={activeTab() === 'leaderboard'}>
          <div class="max-w-[1160px] mx-auto px-6 py-6 space-y-6">
            {/* PR#1 4 Summary Tiles */}
            <div class="grid grid-cols-2 lg:grid-cols-4 gap-3">
              <div class="card card--pad space-y-1">
                <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Mô hình xếp hạng' : 'Ranked Models'}</div>
                <div class="text-[22px] font-semibold font-mono tabular-nums text-[var(--text-1)]">
                  {leaderboardStats().count}
                </div>
              </div>
              <div class="card card--pad space-y-1">
                <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Tổng số trận' : 'Total Matches'}</div>
                <div class="text-[22px] font-semibold font-mono tabular-nums text-[var(--text-1)]">
                  {leaderboardStats().totalMatches}
                </div>
              </div>
              <div class="card card--pad space-y-1">
                <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Điểm Elo cao nhất' : 'Peak Elo'}</div>
                <div class="text-[22px] font-semibold font-mono tabular-nums text-[var(--accent-text)]">
                  {leaderboardStats().topElo}
                </div>
              </div>
              <div class="card card--pad space-y-1">
                <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Dẫn đầu hiện tại' : 'Current Leader'}</div>
                <div class="text-[15px] font-semibold text-[var(--text-1)] truncate pt-1">
                  {leaderboardStats().topModel}
                </div>
              </div>
            </div>

            {/* Elo Rankings Table + Warm Amber Stackbars */}
            <section class="card">
              <div class="card__header">
                <div>
                  <h2 class="card__title m-0">{vi() ? 'Bảng xếp hạng Elo' : 'Elo Rankings'}</h2>
                  <p class="text-[12px] text-[var(--text-3)] mt-0.5 mb-0">
                    {vi()
                      ? 'Điểm Elo đối đầu được lưu bền vững từ các lượt bình chọn Arena của bạn.'
                      : 'Persistent head-to-head ratings across your Arena votes.'}
                  </p>
                </div>
                <button
                  type="button"
                  class="btn btn--sm"
                  disabled={leaderboardLoading()}
                  onClick={() => void loadLeaderboard()}
                >
                  <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': leaderboardLoading() }} />
                  <span>{vi() ? 'Làm mới' : 'Refresh'}</span>
                </button>
              </div>

              <div class="table-wrap">
                <Show
                  when={leaderboard().length > 0}
                  fallback={
                    <div class="card__body py-10 text-center text-[13px] text-[var(--text-3)]">
                      {vi()
                        ? 'Chưa có lượt bình chọn Arena nào. Hãy chạy so sánh và bình chọn để khởi tạo bảng Elo.'
                        : 'No Arena votes recorded yet. Run a comparison and cast a vote to seed Elo standings.'}
                    </div>
                  }
                >
                  <table class="pr1-table">
                    <thead>
                      <tr>
                        <th>#</th>
                        <th>{vi() ? 'Mô hình' : 'Model'}</th>
                        <th>Elo</th>
                        <th>W-L-T</th>
                        <th>{vi() ? 'Phân bổ' : 'Distribution'}</th>
                        <th>{vi() ? 'Tỉ lệ thắng' : 'Win Rate'}</th>
                        <th>Avg TTFT</th>
                        <th>Avg TPS</th>
                        <th>{vi() ? 'Chi phí TB' : 'Avg Cost'}</th>
                      </tr>
                    </thead>
                    <tbody class="tabular-nums">
                      <For each={leaderboard()}>
                        {(row, idx) => {
                          const totalM = Math.max(1, row.matches);
                          const winPct = Math.round((row.wins / totalM) * 100);
                          const tiePct = Math.round((row.ties / totalM) * 100);
                          const lossPct = Math.max(0, 100 - winPct - tiePct);
                          return (
                            <tr>
                              <td class="text-[var(--text-3)] font-mono">{idx() + 1}</td>
                              <td class="font-medium text-[var(--text-1)]">{shortModelLabel(row.modelId)}</td>
                              <td>
                                <span class={idx() === 0 ? 'status status--accent font-mono' : 'font-mono font-semibold text-[var(--text-1)]'}>
                                  {Math.round(row.elo)}
                                </span>
                              </td>
                              <td class="font-mono text-[var(--text-2)]">
                                {row.wins}-{row.losses}-{row.ties}
                              </td>
                              <td class="min-w-[110px]">
                                <div class="stackbar" title={`W:${row.wins} T:${row.ties} L:${row.losses}`}>
                                  <span class="s2" style={{ width: `${winPct}%` }} />
                                  <span class="s1" style={{ width: `${tiePct}%` }} />
                                  <span class="s5" style={{ width: `${lossPct}%` }} />
                                </div>
                              </td>
                              <td class="font-mono text-[var(--text-1)]">{row.winRatePct.toFixed(1)}%</td>
                              <td class="font-mono text-[var(--text-2)]">{formatMs(row.avgTtftMs)}</td>
                              <td class="font-mono text-[var(--text-2)]">
                                {row.avgTps !== null ? `${row.avgTps.toFixed(1)}` : '—'}
                              </td>
                              <td class="font-mono text-[var(--text-2)]">
                                {row.avgCostUsd !== null ? formatCost6(row.avgCostUsd) : '—'}
                              </td>
                            </tr>
                          );
                        }}
                      </For>
                    </tbody>
                  </table>
                </Show>
              </div>
            </section>

            {/* Recent Runs */}
            <section class="card">
              <div class="card__header">
                <h2 class="card__title m-0">{vi() ? 'Các phiên so sánh gần đây' : 'Recent Runs'}</h2>
                <span class="chip chip--mono">{recentRuns().length}</span>
              </div>
              <div class="card__body">
                <Show
                  when={recentRuns().length > 0}
                  fallback={
                    <p class="text-[13px] text-[var(--text-3)] m-0">
                      {vi() ? 'Chưa có phiên so sánh nào trong phiên làm việc này.' : 'No comparison runs recorded in this session yet.'}
                    </p>
                  }
                >
                  <div class="divide-y divide-[var(--line-1)]">
                    <For each={recentRuns()}>
                      {(run) => (
                        <div class="py-3 first:pt-0 last:pb-0 flex items-start justify-between gap-4">
                          <div class="min-w-0 space-y-1">
                            <div class="text-[13.5px] text-[var(--text-1)] line-clamp-2">
                              {maskText(run.prompt || run.runId, privacyMask())}
                            </div>
                            <div class="text-[11.5px] font-mono text-[var(--text-3)] flex flex-wrap items-center gap-2">
                              <span>{run.models.map(shortModelLabel).join(' vs ')}</span>
                              <span>·</span>
                              <span>{formatMs(run.elapsedMs)}</span>
                              <Show when={run.winner}>
                                <span class="chip chip--accent">
                                  {vi() ? 'Thắng' : 'Winner'}: {run.winner}
                                </span>
                              </Show>
                              <Show when={run.recordedAt}>
                                <span>· {run.recordedAt}</span>
                              </Show>
                            </div>
                          </div>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm shrink-0"
                            onClick={() => {
                              if (run.prompt) setPrompt(run.prompt);
                              if (run.models.length >= 2) setSelectedModels(run.models.slice(0, 4));
                              setActiveTab('compare');
                            }}
                          >
                            {vi() ? 'Nạp lại' : 'Reload'}
                          </button>
                        </div>
                      )}
                    </For>
                  </div>
                </Show>
              </div>
            </section>
          </div>
        </Show>

        {/* TAB 3: GEMS / STUDIO PERSONAS CRUD */}
        <Show when={activeTab() === 'gems'}>
          <div class="max-w-[1260px] mx-auto px-6 py-6 grid grid-cols-1 lg:grid-cols-12 gap-5">
            {/* Gems List */}
            <section class="lg:col-span-7 card">
              <div class="card__header">
                <div>
                  <h2 class="card__title m-0">{vi() ? 'Omnia Gems & Vai trò' : 'Omnia Gems & Personas'}</h2>
                  <p class="text-[12px] text-[var(--text-3)] mt-0.5 mb-0">
                    {vi()
                      ? 'Chỉ dẫn hệ thống tái sử dụng, mô hình mặc định và chế độ tập trung.'
                      : 'Reusable system instructions, model defaults, and focus presets.'}
                  </p>
                </div>
                <div class="flex items-center gap-1.5">
                  <button type="button" class="btn btn--sm" onClick={resetPersonaForm}>
                    <Plus class="w-3.5 h-3.5" />
                    <span>{vi() ? 'Gem mới' : 'New Gem'}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn--ghost btn--sm btn--icon"
                    onClick={() => void loadPersonas()}
                    title={vi() ? 'Làm mới Gems' : 'Refresh Gems'}
                  >
                    <RefreshCw class="w-3.5 h-3.5" classList={{ 'animate-spin': personasLoading() }} />
                  </button>
                </div>
              </div>

              <div class="card__body divide-y divide-[var(--line-1)]">
                <For each={personas()}>
                  {(p) => {
                    const isActiveChat = () => globalActivePersonaId() === p.id;
                    return (
                      <div class="py-3.5 first:pt-0 last:pb-0 flex items-start justify-between gap-4">
                        <div class="min-w-0 space-y-1.5">
                          <div class="flex items-center gap-2">
                            <span class="font-semibold text-[14px] text-[var(--text-1)]">{p.name}</span>
                            <Show when={isActiveChat()}>
                              <span class="status status--ok">{vi() ? 'Đang dùng ở Chat' : 'Active in Chat'}</span>
                            </Show>
                          </div>
                          <Show when={p.description}>
                            <p class="text-[12.5px] text-[var(--text-2)] m-0">{p.description}</p>
                          </Show>
                          <div class="flex flex-wrap items-center gap-1.5">
                            <span class="chip chip--mono">{shortModelLabel(p.modelId)}</span>
                            <span class="chip chip--mono">effort {p.effort}</span>
                            <span class="chip chip--mono">T={p.temperature.toFixed(2)}</span>
                            <span class="chip chip--mono">{p.focusMode}</span>
                          </div>
                        </div>
                        <div class="flex items-center gap-1 shrink-0">
                          <button
                            type="button"
                            data-testid={`arena-gem-activate-${p.id}`}
                            class={isActiveChat() ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                            onClick={() => activatePersonaInChat(p)}
                          >
                            <Wand2 class="w-3 h-3" />
                            <span>{vi() ? 'Dùng ở Chat' : 'Use in Chat'}</span>
                          </button>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm"
                            onClick={() => applyPersonaToArena(p)}
                          >
                            Arena
                          </button>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm btn--icon"
                            title={vi() ? 'Sửa Gem' : 'Edit Gem'}
                            onClick={() => startEditPersona(p)}
                          >
                            <Edit3 class="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm btn--icon"
                            title={vi() ? 'Xóa Gem' : 'Delete Gem'}
                            onClick={() => void deletePersona(p)}
                          >
                            <Trash2 class="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </div>
                    );
                  }}
                </For>
              </div>
            </section>

            {/* Inline Gem Editor */}
            <section class="lg:col-span-5 card self-start">
              <div class="card__header">
                <h2 class="card__title m-0">
                  {editingPersonaId() ? (vi() ? 'Chỉnh sửa Gem' : 'Edit Gem') : vi() ? 'Tạo Gem mới' : 'Create Gem'}
                </h2>
                <Show when={editingPersonaId()}>
                  <button type="button" class="btn btn--ghost btn--sm" onClick={resetPersonaForm}>
                    <X class="w-3.5 h-3.5" />
                    <span>{vi() ? 'Hủy sửa' : 'Cancel Edit'}</span>
                  </button>
                </Show>
              </div>

              <div class="card__body space-y-3">
                <label class="block space-y-1 text-[12px]">
                  <span class="text-[var(--text-2)]">{vi() ? 'Tên Gem' : 'Name'}</span>
                  <input
                    type="text"
                    class="input"
                    placeholder="e.g. Principal Rust Reviewer"
                    value={pName()}
                    onInput={(e) => setPName(e.currentTarget.value)}
                  />
                </label>
                <label class="block space-y-1 text-[12px]">
                  <span class="text-[var(--text-2)]">{vi() ? 'Mô tả' : 'Description'}</span>
                  <input
                    type="text"
                    class="input"
                    placeholder={vi() ? 'Tóm tắt vai trò ngắn gọn...' : 'Short purpose summary...'}
                    value={pDesc()}
                    onInput={(e) => setPDesc(e.currentTarget.value)}
                  />
                </label>
                <div class="grid grid-cols-2 gap-3">
                  <label class="block space-y-1 text-[12px]">
                    <span class="text-[var(--text-2)]">{vi() ? 'Mô hình mặc định' : 'Default Model'}</span>
                    <select class="select" value={pModel()} onChange={(e) => setPModel(e.currentTarget.value)}>
                      <For each={catalogEntries()}>
                        {(m) => <option value={m.spec}>{m.name || shortModelLabel(m.spec)}</option>}
                      </For>
                    </select>
                  </label>
                  <label class="block space-y-1 text-[12px]">
                    <span class="text-[var(--text-2)]">{vi() ? 'Chế độ tập trung' : 'Focus Mode'}</span>
                    <select class="select" value={pFocus()} onChange={(e) => setPFocus(e.currentTarget.value as FocusMode)}>
                      <For each={FOCUS_MODES}>{(fm) => <option value={fm}>{fm}</option>}</For>
                    </select>
                  </label>
                </div>
                <div class="space-y-1 text-[12px]">
                  <span class="text-[var(--text-2)]">{vi() ? 'Mức độ suy luận' : 'Effort'}</span>
                  <div class="om-effort-track">
                    <For each={EFFORT_LEVELS}>
                      {(lvl) => (
                        <button
                          type="button"
                          class="om-effort-stop"
                          aria-pressed={pEffort() === lvl}
                          onClick={() => setPEffort(lvl)}
                        >
                          {lvl}
                        </button>
                      )}
                    </For>
                  </div>
                </div>
                <div class="grid grid-cols-2 gap-3 text-[12px]">
                  <label class="block space-y-1">
                    <span class="text-[var(--text-2)] font-mono tabular-nums">Temperature ({pTemp().toFixed(2)})</span>
                    <input
                      type="range"
                      min="0"
                      max="2"
                      step="0.05"
                      value={pTemp()}
                      onInput={(e) => setPTemp(Number(e.currentTarget.value))}
                      class="range"
                    />
                  </label>
                  <label class="block space-y-1">
                    <span class="text-[var(--text-2)] font-mono tabular-nums">Top-P ({pTopP().toFixed(2)})</span>
                    <input
                      type="range"
                      min="0"
                      max="1"
                      step="0.01"
                      value={pTopP()}
                      onInput={(e) => setPTopP(Number(e.currentTarget.value))}
                      class="range"
                    />
                  </label>
                </div>
                <label class="block space-y-1 text-[12px]">
                  <span class="text-[var(--text-2)]">{vi() ? 'Chỉ dẫn hệ thống' : 'System Instructions'}</span>
                  <textarea
                    rows={5}
                    class="textarea"
                    placeholder={
                      vi()
                        ? 'Xác định vai trò, ràng buộc và yêu cầu trích dẫn...'
                        : 'Define role, constraints, and citation expectations...'
                    }
                    value={pSystem()}
                    onInput={(e) => setPSystem(e.currentTarget.value)}
                  />
                </label>
                <div class="flex justify-end pt-1">
                  <button
                    type="button"
                    data-testid="arena-gem-save-btn"
                    class="btn btn--primary"
                    disabled={savingPersona() || !pName().trim()}
                    onClick={() => void savePersona()}
                  >
                    <Save class="w-3.5 h-3.5" />
                    <span>
                      {savingPersona()
                        ? vi()
                          ? 'Đang lưu...'
                          : 'Saving...'
                        : editingPersonaId()
                          ? vi()
                            ? 'Lưu thay đổi'
                            : 'Save Changes'
                          : vi()
                            ? 'Tạo Gem'
                            : 'Create Gem'}
                    </span>
                  </button>
                </div>
              </div>
            </section>
          </div>
        </Show>

        {/* TAB 4: PARAMETER LAB & DYNAMIC-ORIGIN GET CODE */}
        <Show when={activeTab() === 'lab'}>
          <div class="max-w-[1040px] mx-auto px-6 py-6 space-y-6">
            {/* Sampling & Effort Controls */}
            <section class="card">
              <div class="card__header">
                <h2 class="card__title m-0">{vi() ? 'Tham số lấy mẫu & suy luận' : 'Sampling & Reasoning Controls'}</h2>
                <span class="chip chip--accent font-mono">
                  effort:{effort()} · T={temperature().toFixed(2)} · P={topP().toFixed(2)}
                </span>
              </div>
              <div class="card__body divide-y divide-[var(--line-1)]">
                <div class="py-3.5 first:pt-0 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                  <div>
                    <div class="text-[13.5px] font-medium text-[var(--text-1)]">{vi() ? 'Mức độ suy luận' : 'Reasoning Effort'}</div>
                    <div class="text-[12px] text-[var(--text-3)]">
                      {vi() ? 'Áp dụng cho tất cả các mô hình Arena đã chọn.' : 'Applied across all selected Arena models.'}
                    </div>
                  </div>
                  <div class="om-effort-track w-full sm:w-72">
                    <For each={EFFORT_LEVELS}>
                      {(lvl) => (
                        <button
                          type="button"
                          class="om-effort-stop"
                          aria-pressed={effort() === lvl}
                          onClick={() => setEffort(lvl)}
                        >
                          {lvl}
                        </button>
                      )}
                    </For>
                  </div>
                </div>

                <div class="py-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                  <div>
                    <div class="text-[13.5px] font-medium text-[var(--text-1)]">Temperature</div>
                    <div class="text-[12px] text-[var(--text-3)]">
                      {vi() ? 'Giá trị thấp hơn giúp câu trả lời tất định hơn.' : 'Lower values increase determinism.'}
                    </div>
                  </div>
                  <div class="flex items-center gap-3 w-full sm:w-72">
                    <input
                      type="range"
                      min="0"
                      max="2"
                      step="0.05"
                      value={temperature()}
                      onInput={(e) => setTemperature(Number(e.currentTarget.value))}
                      class="range flex-1"
                    />
                    <span class="chip chip--mono tabular-nums min-w-[48px] justify-center">{temperature().toFixed(2)}</span>
                  </div>
                </div>

                <div class="py-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                  <div>
                    <div class="text-[13.5px] font-medium text-[var(--text-1)]">Top-P</div>
                    <div class="text-[12px] text-[var(--text-3)]">
                      {vi() ? 'Ngưỡng xác suất lấy mẫu hạt nhân (nucleus sampling).' : 'Nucleus sampling probability cutoff.'}
                    </div>
                  </div>
                  <div class="flex items-center gap-3 w-full sm:w-72">
                    <input
                      type="range"
                      min="0"
                      max="1"
                      step="0.01"
                      value={topP()}
                      onInput={(e) => setTopP(Number(e.currentTarget.value))}
                      class="range flex-1"
                    />
                    <span class="chip chip--mono tabular-nums min-w-[48px] justify-center">{topP().toFixed(2)}</span>
                  </div>
                </div>

                <div class="py-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                  <div>
                    <div class="text-[13.5px] font-medium text-[var(--text-1)]">{vi() ? 'Số token đầu ra tối đa' : 'Max Output Tokens'}</div>
                    <div class="text-[12px] text-[var(--text-3)]">
                      {vi() ? 'Giới hạn trên cho mỗi lần hoàn thành của mô hình.' : 'Upper bound per model completion.'}
                    </div>
                  </div>
                  <input
                    type="number"
                    min={128}
                    max={65536}
                    step={256}
                    class="input !w-36 font-mono tabular-nums"
                    value={maxTokens()}
                    onInput={(e) => setMaxTokens(Math.max(128, Number(e.currentTarget.value) || 4096))}
                  />
                </div>

                <div class="py-3.5 space-y-2">
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class="text-[13.5px] font-medium text-[var(--text-1)]">{vi() ? 'Chuỗi dừng (Stop Sequences)' : 'Stop Sequences'}</span>
                    <div class="flex items-center gap-1.5">
                      <input
                        type="text"
                        class="input !h-[var(--h-sm)] !w-48 font-mono text-[12px]"
                        placeholder={vi() ? 'Ngăn cách bằng dấu phẩy...' : 'Add comma-separated...'}
                        value={stopSeqDraft()}
                        onInput={(e) => setStopSeqDraft(e.currentTarget.value)}
                        onKeyDown={(e) => {
                          if (e.isComposing || e.keyCode === 229) return;
                          if (e.key === 'Enter') addStopSequence();
                        }}
                      />
                      <button type="button" class="btn btn--sm" onClick={addStopSequence}>
                        {vi() ? 'Thêm' : 'Add'}
                      </button>
                    </div>
                  </div>
                  <Show when={stopSequences().length > 0}>
                    <div class="flex flex-wrap gap-1.5">
                      <For each={stopSequences()}>
                        {(seq) => (
                          <span class="chip chip--mono">
                            <span>{seq}</span>
                            <button
                              type="button"
                              class="bg-transparent border-none p-0 text-[var(--text-3)] hover:text-[var(--text-1)] cursor-pointer"
                              onClick={() => setStopSequences(stopSequences().filter((s) => s !== seq))}
                            >
                              <X class="w-3 h-3" />
                            </button>
                          </span>
                        )}
                      </For>
                    </div>
                  </Show>
                </div>

                <div class="py-3.5 last:pb-0 space-y-2">
                  <div class="text-[13.5px] font-medium text-[var(--text-1)]">System Prompt</div>
                  <textarea
                    rows={3}
                    class="textarea"
                    placeholder={
                      vi()
                        ? 'Chỉ dẫn hệ thống chung gửi tới mọi mô hình trong Compare...'
                        : 'Shared system instruction sent to every model in Compare...'
                    }
                    value={systemPrompt()}
                    onInput={(e) => setSystemPrompt(e.currentTarget.value)}
                  />
                </div>
              </div>
            </section>

            {/* Structured JSON Schema Editor */}
            <section class="card">
              <div class="card__header">
                <div>
                  <h2 class="card__title m-0">{vi() ? 'JSON Schema đầu ra có cấu trúc' : 'Structured Output JSON Schema'}</h2>
                  <p class="text-[12px] text-[var(--text-3)] mt-0.5 mb-0">
                    {vi() ? 'Ép kiểu và kiểm tra tính hợp lệ của JSON trên từng mô hình.' : 'Enforce and validate structured JSON outputs across models.'}
                  </p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={schemaEnabled()}
                  class="om-switch"
                  onClick={() => setSchemaEnabled((v) => !v)}
                >
                  <span class="om-switch-thumb" />
                </button>
              </div>
              <div class="card__body space-y-3">
                <div class="flex flex-wrap items-center gap-2">
                  <div class="seg">
                    <For each={SCHEMA_TEMPLATES}>
                      {(tpl) => (
                        <button
                          type="button"
                          class="seg__item"
                          onClick={() => {
                            setSchemaText(tpl.schema);
                            setSchemaEnabled(true);
                          }}
                        >
                          {tpl.label}
                        </button>
                      )}
                    </For>
                  </div>
                  <span class={parsedSchema().valid ? 'status status--ok ml-auto font-mono' : 'status status--danger ml-auto font-mono'}>
                    {parsedSchema().valid ? (vi() ? 'JSON Schema hợp lệ' : 'Valid JSON Schema') : parsedSchema().error}
                  </span>
                </div>

                <textarea
                  rows={9}
                  class="textarea font-mono text-[12px]"
                  value={schemaText()}
                  onInput={(e) => setSchemaText(e.currentTarget.value)}
                />
              </div>
            </section>

            {/* Pre-Send Cost Breakdown with Warm Amber Bars */}
            <section class="card">
              <div class="card__header">
                <h2 class="card__title m-0">{vi() ? 'Ước tính chi phí yêu cầu' : 'Estimated Request Cost'}</h2>
                <span class="chip chip--mono">
                  {activeEstimate().source.toUpperCase()} · {activeEstimate().inputTokens} in / ~{activeEstimate().estimatedOutputTokens} out
                </span>
              </div>
              <div class="table-wrap">
                <table class="pr1-table">
                  <thead>
                    <tr>
                      <th>{vi() ? 'Mô hình' : 'Model'}</th>
                      <th>Input $/M</th>
                      <th>Output $/M</th>
                      <th>{vi() ? 'Mức dùng ngữ cảnh' : 'Context Fill'}</th>
                      <th>{vi() ? 'Tỉ trọng chi phí' : 'Cost Share'}</th>
                      <th>{vi() ? 'Tổng ước tính' : 'Est. Total'}</th>
                    </tr>
                  </thead>
                  <tbody class="tabular-nums font-mono">
                    <For each={activeEstimate().perModel}>
                      {(row, idx) => {
                        const relPct = Math.min(100, Math.round((row.estimatedTotalUsd / maxEstModelUsd()) * 100));
                        const vizClass = `s${(idx() % 5) + 1}`;
                        return (
                          <tr>
                            <td class="font-sans font-medium text-[var(--text-1)]">{shortModelLabel(row.modelId)}</td>
                            <td class="text-[var(--text-2)]">${row.inputPerM.toFixed(2)}</td>
                            <td class="text-[var(--text-2)]">${row.outputPerM.toFixed(2)}</td>
                            <td class="min-w-[110px]">
                              <div class="flex items-center gap-2">
                                <div class="meter flex-1">
                                  <div
                                    class="meter__fill meter__fill--accent"
                                    style={{ width: `${Math.max(2, Math.min(100, row.contextFillPct))}%` }}
                                  />
                                </div>
                                <span class="text-[11.5px] text-[var(--text-3)]">{row.contextFillPct.toFixed(1)}%</span>
                              </div>
                            </td>
                            <td class="min-w-[110px]">
                              <div class="stackbar">
                                <span class={vizClass} style={{ width: `${Math.max(6, relPct)}%` }} />
                              </div>
                            </td>
                            <td class="text-[var(--text-1)] font-semibold">{formatCost6(row.estimatedTotalUsd)}</td>
                          </tr>
                        );
                      }}
                    </For>
                  </tbody>
                </table>
              </div>
            </section>

            {/* Dynamic-Origin Get Code Snippet */}
            <section class="card">
              <div class="card__header flex-wrap">
                <div class="flex items-center gap-2 min-w-0">
                  <Code2 class="w-4 h-4 text-[var(--accent-text)] shrink-0" />
                  <h2 class="card__title m-0">{vi() ? 'Lấy mã gọi API' : 'Get Code'}</h2>
                  <span class="chip chip--mono hidden sm:inline-flex">{resolveStudioOrigin()}</span>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  <div class="seg">
                    {(
                      [
                        ['curl', 'curl'],
                        ['typescript', 'TypeScript'],
                        ['python-httpx', 'Python'],
                        ['python-openai', 'OpenAI SDK'],
                        ['rust', 'Rust'],
                      ] as Array<[CodeSnippetLang, string]>
                    ).map(([id, label]) => (
                      <button
                        type="button"
                        class="seg__item"
                        aria-pressed={codeLang() === id}
                        onClick={() => setCodeLang(id)}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                  <button type="button" class="btn btn--sm" onClick={() => void copyActiveSnippet()}>
                    <Show when={copiedCode()} fallback={<Copy class="w-3.5 h-3.5" />}>
                      <Check class="w-3.5 h-3.5 text-[var(--ok)]" />
                    </Show>
                    <span>{copiedCode() ? (vi() ? 'Đã chép' : 'Copied') : vi() ? 'Chép' : 'Copy'}</span>
                  </button>
                  <button
                    type="button"
                    class="btn btn--ghost btn--sm btn--icon"
                    title={vi() ? 'Tải xuống đoạn mã' : 'Download snippet'}
                    onClick={() => {
                      const ext = codeLang() === 'curl' ? 'sh' : codeLang() === 'typescript' ? 'ts' : codeLang() === 'rust' ? 'rs' : 'py';
                      downloadTextFile(`omnia-arena.${ext}`, activeSnippet(), 'text/plain;charset=utf-8');
                    }}
                  >
                    <Download class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
              <div class="card__body">
                <pre class="m-0 p-4 rounded-[var(--r-2)] bg-[var(--code-bg)] border border-[var(--line-1)] text-[12px] font-mono overflow-x-auto leading-relaxed text-[var(--text-1)]">
                  <code>{activeSnippet()}</code>
                </pre>
              </div>
            </section>
          </div>
        </Show>
      </div>
    </div>
  );
}
