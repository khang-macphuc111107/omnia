import { For, Show, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import {
  Activity,
  Binary,
  Cookie,
  Download,
  ExternalLink,
  FileCheck2,
  Film,
  Globe,
  Layers,
  PackageCheck,
  PanelLeft,
  Pause,
  Play,
  RefreshCw,
  Scissors,
  Search,
  ShieldAlert,
  ShieldCheck,
  Sliders,
  X,
  XCircle,
} from 'lucide-solid';
import { api } from '@/api/client';
import { StructuredPayloadView } from '@/components/common/StructuredPayloadView';
import { langPref } from '@/i18n';
import { privacyMask, setCommandPaletteOpen, setSidebarOpen } from '@/state/studio';
import { downloadTextFile, maskText } from '@/utils/privacy';
import { formatBytes } from '@/utils/stats';

type DriveTab = 'downloads' | 'scheduler' | 'policies' | 'bundles';

interface PlannedBatchItem {
  url: string;
  canonicalUrl: string;
  provider: string;
  category: string;
  folder: string;
  filename: string;
  deduped: boolean;
}

interface SiteCapRule {
  host_pattern: string;
  max_connections_per_host: number;
  default_pacing: string;
  note: string;
}

const TRACKING_PARAMS = new Set([
  'utm_source',
  'utm_medium',
  'utm_campaign',
  'utm_term',
  'utm_content',
  'utm_id',
  'utm_reader',
  'utm_name',
  'fbclid',
  'gclid',
  'dclid',
  'yclid',
  'msclkid',
  'mc_cid',
  'mc_eid',
  'igshid',
  '_ga',
  '_gl',
  'spm',
  'ref_src',
  'si',
]);

const PROVIDER_CATEGORIES: Array<{ value: string; label: string }> = [
  { value: '', label: 'All 10 Categories' },
  { value: 'cloud_storage', label: 'Cloud Storage' },
  { value: 'workspace_docs', label: 'Workspace Docs' },
  { value: 'object_storage', label: 'Object Storage' },
  { value: 'cdn_edge', label: 'CDN Edge' },
  { value: 'code_hosting', label: 'Code Hosting' },
  { value: 'ai_datasets', label: 'AI Datasets' },
  { value: 'academic_lms', label: 'Academic / LMS' },
  { value: 'package_registry', label: 'Package Registry' },
  { value: 'streaming_manifest', label: 'Streaming Manifest' },
  { value: 'direct_http', label: 'Direct HTTP' },
];

const MEDIA_HEX_PRESETS: Record<'fmp4' | 'pssh' | 'mpegts' | 'adts', string> = {
  fmp4: '000000186674797069736f6d0000020069736f6d69736f320000000866726565',
  pssh: '000000186674797069736f6d0000020069736f6d64617368000000207073736800000000edef8ba979d64acea3c827dcd51d21ed00000000',
  mpegts: '474011100000b00d0001c100000001e1002ab104b2',
  adts: 'fff15080021ffcde04004c617663',
};

export function compute128CellFractions(
  totalBytes: number,
  segments: Array<{ start: number; end: number; downloaded: number }>,
): number[] {
  const cells = new Array<number>(128).fill(0);
  if (totalBytes <= 0 || segments.length === 0) return cells;
  const cellSize = totalBytes / 128;
  for (let i = 0; i < 128; i++) {
    const cStart = i * cellSize;
    const cEnd = (i + 1) * cellSize;
    let covered = 0;
    for (const seg of segments) {
      const doneEnd = Math.min(seg.end, seg.start + seg.downloaded);
      const overlap = Math.max(0, Math.min(cEnd, doneEnd) - Math.max(cStart, seg.start));
      covered += overlap;
    }
    cells[i] = Math.min(1, covered / Math.max(cellSize, 1));
  }
  return cells;
}

function stripTrackingParamsRaw(rawUrl: string): string {
  const hashIdx = rawUrl.indexOf('#');
  const beforeFrag = hashIdx >= 0 ? rawUrl.slice(0, hashIdx) : rawUrl;
  const qIdx = beforeFrag.indexOf('?');
  if (qIdx < 0) return beforeFrag;
  const base = beforeFrag.slice(0, qIdx);
  const query = beforeFrag.slice(qIdx + 1);
  const kept = query
    .split('&')
    .filter((seg) => {
      if (!seg) return false;
      const eq = seg.indexOf('=');
      const key = (eq >= 0 ? seg.slice(0, eq) : seg).toLowerCase();
      return !TRACKING_PARAMS.has(key) && !key.startsWith('utm_');
    });
  return kept.length > 0 ? `${base}?${kept.join('&')}` : base;
}

function detectSeriesFolder(filename: string): string | null {
  const stem = filename.replace(/\.[^./\\]+$/, '').trim();
  if (!stem) return null;
  const low = stem.toLowerCase();
  const markers = [' - ep ', ' - ep.', ' ep ', ' episode ', ' - tap ', ' tap ', ' s01e', ' s02e', ' s03e', '.s01e', '_s01e'];
  let cut = -1;
  for (const m of markers) {
    const pos = low.indexOf(m);
    if (pos >= 2 && (cut < 0 || pos < cut)) cut = pos;
  }
  if (cut < 2) return null;
  const cleaned = stem.slice(0, cut).replace(/^[\s\-_.[\]()]+|[\s\-_.[\]()]+$/g, '');
  return cleaned.length >= 2 ? cleaned : null;
}

function classifyExtCategory(filename: string): string {
  const ext = filename.split('.').pop()?.toLowerCase() ?? '';
  if (['pdf', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'txt', 'md', 'csv', 'ipynb'].includes(ext)) return 'Documents';
  if (['zip', '7z', 'rar', 'tar', 'gz', 'bz2', 'xz', 'zst', 'tgz'].includes(ext)) return 'Compressed';
  if (['mp3', 'wav', 'flac', 'aac', 'm4a', 'ogg', 'opus'].includes(ext)) return 'Music';
  if (['mp4', 'mkv', 'webm', 'mov', 'avi', 'm4v', 'ts', 'm3u8', 'mpd'].includes(ext)) return 'Video';
  if (['exe', 'msi', 'msix', 'dmg', 'pkg', 'deb', 'rpm', 'whl'].includes(ext)) return 'Programs';
  return 'General';
}

function matchesHost(host: string, domain: string): boolean {
  return host === domain || host.endsWith(`.${domain}`);
}

function inferProviderName(rawUrl: string): string {
  const low = rawUrl.toLowerCase();
  if (low.includes('.m3u8')) return 'hls_m3u8';
  if (low.includes('.mpd')) return 'dash_mpd';
  try {
    const host = new URL(rawUrl).hostname.toLowerCase();
    if (matchesHost(host, 'drive.google.com') || matchesHost(host, 'storage.googleapis.com')) {
      return matchesHost(host, 'storage.googleapis.com') ? 'gcs' : 'google_drive';
    }
    if (matchesHost(host, 'googleapis.com')) return 'google_drive';
    if (matchesHost(host, 'docs.google.com')) return 'google_docs';
    if (matchesHost(host, 'github.com') || matchesHost(host, 'githubusercontent.com')) return 'github_releases';
    if (matchesHost(host, 'huggingface.co') || matchesHost(host, 'hf.co')) return 'huggingface_hub';
    if (matchesHost(host, 'arxiv.org')) return 'arxiv';
    if (host.split('.').includes('moodle')) return 'moodle_lms';
    if (matchesHost(host, 'dropbox.com') || matchesHost(host, 'dropboxusercontent.com')) return 'dropbox';
    if (matchesHost(host, 's3.amazonaws.com')) return 'aws_s3';
    if (matchesHost(host, 'cloudfront.net')) return 'cloudfront';
    if (matchesHost(host, 'r2.dev') || matchesHost(host, 'r2.cloudflarestorage.com')) return 'cloudflare_r2';
    if (matchesHost(host, 'pypi.org') || matchesHost(host, 'pythonhosted.org')) return 'pypi';
    if (matchesHost(host, 'registry.npmjs.org')) return 'npm_registry';
  } catch {
    // ignore malformed URL
  }
  return 'generic_http';
}

function extractLocalBatchPlan(
  rawText: string,
  autoGroupSeries: boolean,
  categorizeSubfolders: boolean,
): { extracted: number; unique: number; deduped: number; folders: number; items: PlannedBatchItem[] } {
  const matches = rawText.match(/https?:\/\/[^\s"'<>)\]]+/gi) ?? [];
  const expanded: string[] = [];
  for (const m of matches) {
    const clean = m.replace(/[.,;]+$/, '');
    const rangeMatch = clean.match(/\[(\d+)-(\d+)\]/);
    if (rangeMatch) {
      const startStr = rangeMatch[1];
      const endStr = rangeMatch[2];
      const start = Number.parseInt(startStr, 10);
      const end = Number.parseInt(endStr, 10);
      const pad = startStr.startsWith('0') && startStr.length > 1 ? startStr.length : 0;
      if (Number.isFinite(start) && Number.isFinite(end) && start <= end && end - start <= 100) {
        for (let i = start; i <= end; i++) {
          const tok = pad > 0 ? String(i).padStart(pad, '0') : String(i);
          expanded.push(clean.replace(rangeMatch[0], tok));
        }
        continue;
      }
    }
    expanded.push(clean);
  }
  const seen = new Set<string>();
  const items: PlannedBatchItem[] = [];
  const folderSet = new Set<string>();
  let deduped = 0;
  for (const raw of expanded) {
    const canonical = stripTrackingParamsRaw(raw);
    const isDup = seen.has(canonical);
    if (isDup) {
      deduped += 1;
      continue;
    }
    seen.add(canonical);
    const pathPart = canonical.split('?')[0];
    const filename = decodeURIComponent(pathPart.split('/').pop() || 'download.bin');
    const category = classifyExtCategory(filename);
    const series = autoGroupSeries ? detectSeriesFolder(filename) : null;
    const folder = series ? `${category}/${series}` : categorizeSubfolders ? category : 'Staging';
    folderSet.add(folder);
    items.push({
      url: raw,
      canonicalUrl: canonical,
      provider: inferProviderName(canonical),
      category,
      folder,
      filename,
      deduped: false,
    });
  }
  return {
    extracted: expanded.length,
    unique: items.length,
    deduped,
    folders: folderSet.size,
    items,
  };
}

function formatEf2Local(urls: string[]): string {
  return urls
    .map((u) => {
      const clean = stripTrackingParamsRaw(u.trim());
      const fname = clean.split('?')[0].split('/').pop() || 'item.bin';
      return `<\n${clean}\nfilename: ${fname}\n>`;
    })
    .join('\n');
}

export function OmniDriveView() {
  const vi = () => langPref() === 'vi';
  const [activeTab, setActiveTab] = createSignal<DriveTab>('downloads');

  // Downloads Tab State
  const [url, setUrl] = createSignal('');
  const [streams, setStreams] = createSignal(8);
  const [pacing, setPacing] = createSignal('adaptive');
  const [jobs, setJobs] = createSignal<Array<Record<string, unknown>>>([]);
  const [selectedJobId, setSelectedJobId] = createSignal<string | null>(null);
  const [crawlKind, setCrawlKind] = createSignal<'moodle' | 'youtube' | 'web'>('web');
  const [showBatchPlanner, setShowBatchPlanner] = createSignal(false);
  const [batchInput, setBatchInput] = createSignal(
    'See [Release Pack](https://downloads.example.org/archive-[01-03].tar.gz?utm_source=digest&fbclid=demo123)\nhttps://downloads.example.org/archive-01.tar.gz?utm_medium=mirror\n<a href="https://downloads.example.org/Rust_Systems_Course_-_Ep_04.mp4?si=track">Lecture 4</a>',
  );
  const [batchItems, setBatchItems] = createSignal<PlannedBatchItem[]>([]);
  const [batchKpi, setBatchKpi] = createSignal({ extracted: 0, unique: 0, deduped: 0, folders: 0 });
  const [batchResult, setBatchResult] = createSignal<Record<string, unknown> | null>(null);
  const [ef2Text, setEf2Text] = createSignal('');
  const [autoGroupSeries, setAutoGroupSeries] = createSignal(true);
  const [categorizeSubfolders, setCategorizeSubfolders] = createSignal(true);
  const [manifestProbeBusy, setManifestProbeBusy] = createSignal(false);
  const [manifestTracks, setManifestTracks] = createSignal<{
    kind: string;
    sourceUrl: string;
    video: Array<{ id: string; label: string; url: string }>;
    audio: Array<{ id: string; label: string; url: string }>;
    subtitles: Array<{ id: string; label: string; url: string }>;
  } | null>(null);
  const [selectedVideoTrack, setSelectedVideoTrack] = createSignal('');
  const [selectedAudioTrack, setSelectedAudioTrack] = createSignal('');
  const [selectedSubtitleTrack, setSelectedSubtitleTrack] = createSignal('');

  // Protocol & Rules Tab State
  const [schedulerMaxConcurrent, setSchedulerMaxConcurrent] = createSignal(3);
  const [schedulerStartUtc, setSchedulerStartUtc] = createSignal(0);
  const [schedulerEndUtc, setSchedulerEndUtc] = createSignal(24);
  const [schedulerState, setSchedulerState] = createSignal<Record<string, unknown> | null>(null);
  const [probeUrlInput, setProbeUrlInput] = createSignal('https://downloads.example.org/release.bin');
  const [probeResult, setProbeResult] = createSignal<Record<string, unknown> | null>(null);
  const [verifyPath, setVerifyPath] = createSignal('');
  const [verifySha, setVerifySha] = createSignal('');
  const [verifyMd5, setVerifyMd5] = createSignal('');
  const [verifyCrc32c, setVerifyCrc32c] = createSignal('');
  const [verifyResult, setVerifyResult] = createSignal<Record<string, unknown> | null>(null);
  const [journalPath, setJournalPath] = createSignal('');
  const [journalResult, setJournalResult] = createSignal<Record<string, unknown> | null>(null);
  const [clipStartSec, setClipStartSec] = createSignal<string>('0');
  const [clipEndSec, setClipEndSec] = createSignal<string>('45');
  const [hostRulePattern, setHostRulePattern] = createSignal('*.example.org');
  const [hostRuleCap, setHostRuleCap] = createSignal(8);
  const [hostRulePacing, setHostRulePacing] = createSignal('adaptive');
  const [siteRules, setSiteRules] = createSignal<SiteCapRule[]>([
    { host_pattern: 'arxiv.org', max_connections_per_host: 2, default_pacing: 'polite', note: 'Academic rate guard' },
    { host_pattern: '*.example.org', max_connections_per_host: 8, default_pacing: 'adaptive', note: 'Default mirror cap' },
  ]);
  const [handoffUrl, setHandoffUrl] = createSignal('https://portal.example.org/protected-file');
  const [handoffReason, setHandoffReason] = createSignal('auth_challenge_required');
  const [handoffDetail, setHandoffDetail] = createSignal('Visible browser verification required');
  const [handoffs, setHandoffs] = createSignal<Array<Record<string, unknown>>>([]);
  const [providerQuery, setProviderQuery] = createSignal('');
  const [providerCategory, setProviderCategory] = createSignal('');
  const [providers, setProviders] = createSignal<Array<Record<string, unknown>>>([]);
  const [mediaMode, setMediaMode] = createSignal<'hex' | 'path'>('hex');
  const [mediaHex, setMediaHex] = createSignal(MEDIA_HEX_PRESETS.pssh);
  const [mediaFilePath, setMediaFilePath] = createSignal('');
  const [mediaTreeResult, setMediaTreeResult] = createSignal<Record<string, unknown> | null>(null);
  const [driftBefore, setDriftBefore] = createSignal('{"id":"asset-1","title":"Archive","size_bytes":1024,"etag":"v1","download_url":"https://downloads.example.org/a.bin"}');
  const [driftAfter, setDriftAfter] = createSignal('{"id":"asset-1","title":"Archive","size_bytes":1024,"etag":"v2","sha256":"abc","crc32c":"def"}');
  const [driftThreshold, setDriftThreshold] = createSignal(0.65);
  const [driftResult, setDriftResult] = createSignal<Record<string, unknown> | null>(null);
  const [cookieUrl, setCookieUrl] = createSignal('https://downloads.example.org/pkg/item.bin');
  const [cookieSameSite, setCookieSameSite] = createSignal<'strict' | 'lax' | 'none'>('lax');
  const [cookieHeaders, setCookieHeaders] = createSignal(
    'fixture_pref=synthetic_compact; Domain=example.org; Path=/; Secure; HttpOnly; SameSite=Lax\nfixture_region=synthetic_us; Domain=downloads.example.org; Path=/pkg; SameSite=Strict\nfixture_bad_psl=synthetic_reject; Domain=.org; Path=/',
  );
  const [cookieResult, setCookieResult] = createSignal<Record<string, unknown> | null>(null);
  const [recSizeMb, setRecSizeMb] = createSignal(250);
  const [recRange, setRecRange] = createSignal(true);
  const [recEtag, setRecEtag] = createSignal(true);
  const [recAuth, setRecAuth] = createSignal(false);
  const [recResult, setRecResult] = createSignal<Record<string, unknown> | null>(null);
  const [aimdStats, setAimdStats] = createSignal<Record<string, unknown> | null>(null);
  const [muxVideo, setMuxVideo] = createSignal('');
  const [muxAudio, setMuxAudio] = createSignal('');
  const [muxOutput, setMuxOutput] = createSignal('D:\\OmniaData\\tmp\\omnia-muxed.mp4');
  const [bundles, setBundles] = createSignal<Array<Record<string, unknown>>>([]);
  const [bundleVerifyResult, setBundleVerifyResult] = createSignal<Record<string, unknown> | null>(null);
  const [inspectorPayload, setInspectorPayload] = createSignal<Record<string, unknown> | null>(null);
  const [statusMsg, setStatusMsg] = createSignal('');

  const selectedJob = createMemo(
    () => jobs().find((j) => String(j.id ?? j.job_id) === selectedJobId()) ?? jobs()[0] ?? null,
  );

  const selectedSegments = createMemo(() => {
    const j = selectedJob();
    if (!j || !Array.isArray(j.segments)) return [];
    return (j.segments as Array<Record<string, unknown>>).map((s, idx) => ({
      idx,
      start: Number(s.start_byte ?? s.start ?? 0),
      end: Number(s.end_byte ?? s.end ?? 0),
      downloaded: Number(s.downloaded_bytes ?? s.downloaded ?? 0),
      state: String(s.state ?? s.status ?? 'active'),
    }));
  });

  const cellFractions = createMemo(() => {
    const j = selectedJob();
    if (!j) return new Array<number>(128).fill(0);
    const total = Number(j.total_bytes ?? j.totalBytes ?? 0);
    return compute128CellFractions(total, selectedSegments());
  });

  const filteredProviders = createMemo(() => {
    const q = providerQuery().trim().toLowerCase();
    const cat = providerCategory().trim().toLowerCase();
    return providers().filter((p) => {
      const pCat = String(p.category ?? '').toLowerCase();
      if (cat && pCat !== cat && !pCat.includes(cat)) return false;
      if (!q) return true;
      const hay = [
        String(p.id ?? ''),
        String(p.name ?? ''),
        pCat,
        Array.isArray(p.host_patterns) ? (p.host_patterns as unknown[]).join(' ') : '',
        Array.isArray(p.domains) ? (p.domains as unknown[]).join(' ') : '',
      ]
        .join(' ')
        .toLowerCase();
      return hay.includes(q);
    });
  });

  const parsedAimd = createMemo(() => {
    const a = aimdStats();
    if (!a || a.error) return null;
    const m = (a.metrics ?? a.aimd ?? a) as Record<string, unknown>;
    return {
      currentWindow: Number(m.current_window ?? m.currentWindow ?? 0),
      maxWindow: Number(m.max_window ?? m.maxWindow ?? 16),
      ssthresh: Number(m.ssthresh ?? 0),
      rttMs: Number(m.smoothed_rtt_ms ?? m.smoothedRttMs ?? 0),
      bwBps: Number(m.estimated_bandwidth_bps ?? m.estimatedBandwidthBps ?? 0),
      bdpBytes: Number(m.bdp_bytes ?? m.bdpBytes ?? 0),
      backoffs: Number(m.backoff_events ?? m.backoffEvents ?? 0),
    };
  });

  const refreshJobs = async () => {
    const [res, aRes] = await Promise.all([api.listDownloads(), api.getDriveAimdStats()]);
    if (res.ok && Array.isArray(res.data.jobs)) {
      setJobs(res.data.jobs);
    }
    if (aRes.ok) {
      setAimdStats(aRes.data);
    }
  };

  const loadHandoffsAndProviders = async () => {
    const [hRes, pRes] = await Promise.all([
      api.listDriveHandoffs(),
      api.listDriveProviders(providerQuery(), providerCategory()),
    ]);
    if (hRes.ok) {
      const list = (hRes.data.tickets ?? hRes.data.handoffs ?? hRes.data.items ?? []) as Array<Record<string, unknown>>;
      setHandoffs(Array.isArray(list) ? list : []);
    }
    if (pRes.ok) {
      const list = (pRes.data.providers ?? pRes.data.items ?? []) as Array<Record<string, unknown>>;
      setProviders(Array.isArray(list) ? list : []);
    }
  };

  const loadAimdAndScheduler = async () => {
    const [aRes, sRes] = await Promise.all([api.getDriveAimdStats(), api.getDriveScheduler()]);
    if (aRes.ok) setAimdStats(aRes.data);
    if (sRes.ok) {
      setSchedulerState(sRes.data);
      const cfg = (sRes.data.config ?? sRes.data) as Record<string, unknown>;
      if (typeof cfg.max_concurrent_jobs === 'number') setSchedulerMaxConcurrent(cfg.max_concurrent_jobs);
      else if (typeof cfg.maxConcurrentJobs === 'number') setSchedulerMaxConcurrent(cfg.maxConcurrentJobs);
      const rules = (sRes.data.siteRules ?? sRes.data.site_rules) as SiteCapRule[] | undefined;
      if (Array.isArray(rules) && rules.length > 0) setSiteRules(rules);
    }
  };

  const loadBundles = async () => {
    const res = await api.safeJson<Record<string, unknown>>('/api/omni-drive/bundles');
    if (res.ok) {
      const list = (res.data.bundles ?? res.data.items ?? []) as Array<Record<string, unknown>>;
      if (Array.isArray(list)) setBundles(list);
    }
  };

  onMount(() => {
    void refreshJobs();
    void loadAimdAndScheduler();
    void loadHandoffsAndProviders();
    const timer = setInterval(() => void refreshJobs(), 2500);
    onCleanup(() => clearInterval(timer));
  });

  const switchTab = (next: DriveTab) => {
    setActiveTab(next);
    if (next === 'scheduler') {
      void loadAimdAndScheduler();
    } else if (next === 'policies') {
      void loadAimdAndScheduler();
      void loadHandoffsAndProviders();
    } else if (next === 'bundles') {
      void loadBundles();
    }
  };

  const handleProbeManifestTracks = async () => {
    const target = url().trim();
    if (!target) {
      setStatusMsg('Paste an HLS (.m3u8), DASH (.mpd), or HTTP URL first');
      return;
    }
    setManifestProbeBusy(true);
    let r = await api.safeJson<Record<string, unknown>>('/api/downloads/probe', {
      method: 'POST',
      body: JSON.stringify({ url: target }),
    });
    if (!r.ok && (r.error.status === 404 || r.error.status === 405)) {
      r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/probe', {
        method: 'POST',
        body: JSON.stringify({ url: target }),
      });
    }
    setManifestProbeBusy(false);
    if (!r.ok) {
      setInspectorPayload({ error: r.error.code, message: r.error.message });
      setStatusMsg(`Track probe (${r.error.code}): ${r.error.message}`);
      return;
    }
    setInspectorPayload(r.data);
    const root = (r.data.probe ?? r.data.manifest ?? r.data) as Record<string, unknown>;
    const rawVideo = (root.video_tracks ?? root.videoTracks ?? root.variants ?? root.representations ?? []) as Array<
      Record<string, unknown>
    >;
    const rawAudio = (root.audio_tracks ?? root.audioTracks ?? root.audio_renditions ?? []) as Array<
      Record<string, unknown>
    >;
    const rawSubs = (root.subtitle_tracks ?? root.subtitleTracks ?? root.subtitles ?? []) as Array<
      Record<string, unknown>
    >;
    const toTrack = (item: Record<string, unknown>, idx: number, fallbackPrefix: string) => {
      const tUrl = String(item.url ?? item.uri ?? item.stream_url ?? target);
      const res = item.resolution ? String(item.resolution) : item.height ? `${item.height}p` : '';
      const bw = item.bandwidth ? `${Math.round(Number(item.bandwidth) / 1000)} kbps` : '';
      const codec = item.codecs ?? item.codec ? String(item.codecs ?? item.codec) : '';
      const lang = item.language ?? item.lang ? String(item.language ?? item.lang) : '';
      const parts = [String(item.label ?? item.name ?? `${fallbackPrefix} #${idx + 1}`), res, bw, lang, codec].filter(
        Boolean,
      );
      return {
        id: String(item.id ?? `${fallbackPrefix.toLowerCase()}-${idx}`),
        label: parts.join(' · '),
        url: tUrl,
      };
    };
    const video = Array.isArray(rawVideo) ? rawVideo.map((v, i) => toTrack(v, i, 'Video')) : [];
    const audio = Array.isArray(rawAudio) ? rawAudio.map((a, i) => toTrack(a, i, 'Audio')) : [];
    const subtitles = Array.isArray(rawSubs) ? rawSubs.map((s, i) => toTrack(s, i, 'Subtitle')) : [];
    const lower = target.toLowerCase();
    const kind = lower.includes('.m3u8') ? 'HLS (.m3u8)' : lower.includes('.mpd') ? 'DASH (.mpd)' : 'HTTP Media';
    setManifestTracks({
      kind,
      sourceUrl: target,
      video: video.length > 0 ? video : [{ id: 'auto-best', label: 'Auto Best Video (Engine Select)', url: target }],
      audio: audio.length > 0 ? audio : [{ id: 'auto-audio', label: 'Default Audio Track', url: '' }],
      subtitles,
    });
    setSelectedVideoTrack(video[0]?.url ?? target);
    setSelectedAudioTrack(audio[0]?.url ?? '');
    setSelectedSubtitleTrack(subtitles[0]?.url ?? '');
    setStatusMsg(`Probed ${kind}: ${video.length} video, ${audio.length} audio, ${subtitles.length} sub track(s)`);
  };

  const handleFfprobeTarget = async () => {
    const target = url().trim() || muxVideo().trim();
    if (!target) {
      setStatusMsg('Enter a local media file path (or HTTP URL for remote probe)');
      return;
    }
    if (/^https?:\/\//i.test(target)) {
      setProbeUrlInput(target);
      let r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/probe', {
        method: 'POST',
        body: JSON.stringify({ url: target }),
      });
      if (!r.ok && (r.error.status === 404 || r.error.status === 405)) {
        r = await api.probeDriveUrl(target);
      }
      setInspectorPayload({
        mode: 'remote_http_probe_fallback',
        diagnostic:
          'FFprobe requires a local filesystem path (not an http(s):// URL). Executed Pre-Flight HTTP 206 Remote Probe instead.',
        target,
        probe: r.ok ? r.data : { error: r.error.code, message: r.error.message },
      });
      setStatusMsg(
        r.ok
          ? 'FFprobe requires a local path — ran HTTP 206 Remote Probe instead'
          : `FFprobe requires local path; remote probe failed (${r.error.code})`,
      );
      return;
    }
    let r = await api.safeJson<Record<string, unknown>>('/api/downloads/media/ffprobe', {
      method: 'POST',
      body: JSON.stringify({ path: target, mediaPath: target, target }),
    });
    if (!r.ok && (r.error.status === 404 || r.error.status === 405)) {
      r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/media/ffprobe', {
        method: 'POST',
        body: JSON.stringify({ path: target, mediaPath: target, target }),
      });
    }
    setInspectorPayload(r.ok ? r.data : { error: r.error.code, message: r.error.message });
    setStatusMsg(r.ok ? 'FFprobe inspected local media file' : `FFprobe (${r.error.code}): ${r.error.message}`);
  };

  const handleStart = async (overrideUrl?: string) => {
    const targetUrl = (overrideUrl ?? (selectedVideoTrack().trim() || url().trim())).trim();
    if (!targetUrl) return;
    const extraAudio = selectedAudioTrack().trim();
    const extraSub = selectedSubtitleTrack().trim();
    const res =
      extraAudio || extraSub
        ? await api.safeJson<Record<string, unknown>>('/api/downloads/start', {
            method: 'POST',
            body: JSON.stringify({
              url: targetUrl,
              streams: streams(),
              pacing_mode: pacing(),
              pacingMode: pacing(),
              audio_track_url: extraAudio || undefined,
              audioTrackUrl: extraAudio || undefined,
              subtitle_track_url: extraSub || undefined,
              subtitleTrackUrl: extraSub || undefined,
            }),
          })
        : await api.startDownload(targetUrl, streams(), pacing());
    if (res.ok) {
      setStatusMsg(`Queued job ${String(res.data.job_id ?? '')}`);
      if (!overrideUrl) setUrl('');
      setManifestTracks(null);
      setSelectedVideoTrack('');
      setSelectedAudioTrack('');
      setSelectedSubtitleTrack('');
      await refreshJobs();
    } else {
      setStatusMsg(`Download blocked (${res.error.code}): ${res.error.message}`);
    }
  };

  const handlePause = async (jid: string) => {
    const res = await api.pauseDownload(jid);
    setStatusMsg(res.ok ? `Paused ${jid}` : `Pause error (${res.error.code}): ${res.error.message}`);
    await refreshJobs();
  };

  const handleCancel = async (jid: string) => {
    const res = await api.cancelDownload(jid);
    setStatusMsg(res.ok ? `Cancelled ${jid}` : `Cancel error (${res.error.code}): ${res.error.message}`);
    await refreshJobs();
  };

  const handlePlanBatch = async () => {
    const raw = batchInput().trim();
    if (!raw) return;
    const localPlan = extractLocalBatchPlan(raw, autoGroupSeries(), categorizeSubfolders());
    const planRes = await api.safeJson<Record<string, unknown>>('/api/omni-drive/batch/plan', {
      method: 'POST',
      body: JSON.stringify({
        input: raw,
        text: raw,
        autoGroupSeries: autoGroupSeries(),
        auto_group_series: autoGroupSeries(),
        categorizeSubfolders: categorizeSubfolders(),
        categorize_subfolders: categorizeSubfolders(),
        maxConnsPerHost: hostRuleCap(),
      }),
    });
    if (planRes.ok) {
      setBatchResult(planRes.data);
      const srvItems = (planRes.data.items ?? planRes.data.planned ?? []) as Array<Record<string, unknown>>;
      if (Array.isArray(srvItems) && srvItems.length > 0) {
        const mapped: PlannedBatchItem[] = srvItems.map((it) => {
          const u = String(it.canonicalUrl ?? it.canonical_url ?? it.url ?? '');
          const fname = String(it.filename ?? u.split('?')[0].split('/').pop() ?? 'item.bin');
          return {
            url: String(it.url ?? u),
            canonicalUrl: u,
            provider: String(it.provider ?? inferProviderName(u)),
            category: String(it.category ?? classifyExtCategory(fname)),
            folder: String(it.folder ?? it.destination_dir ?? classifyExtCategory(fname)),
            filename: fname,
            deduped: Boolean(it.deduped),
          };
        });
        setBatchItems(mapped);
        const kpi = (planRes.data.kpi ?? planRes.data.summary ?? planRes.data) as Record<string, unknown>;
        setBatchKpi({
          extracted: Number(kpi.extracted ?? kpi.totalExtracted ?? localPlan.extracted),
          unique: Number(kpi.unique ?? mapped.length),
          deduped: Number(kpi.deduped ?? kpi.duplicatesRemoved ?? Math.max(0, localPlan.extracted - mapped.length)),
          folders: Number(kpi.folders ?? new Set(mapped.map((m) => m.folder)).size),
        });
      } else {
        setBatchItems(localPlan.items);
        setBatchKpi({
          extracted: localPlan.extracted,
          unique: localPlan.unique,
          deduped: localPlan.deduped,
          folders: localPlan.folders,
        });
      }
      setStatusMsg(`Planned ${batchKpi().unique} unique URL(s), stripped ${batchKpi().deduped} dup(s)`);
      return;
    }

    setBatchItems(localPlan.items);
    setBatchKpi({
      extracted: localPlan.extracted,
      unique: localPlan.unique,
      deduped: localPlan.deduped,
      folders: localPlan.folders,
    });
    setBatchResult({
      ok: true,
      mode: 'client_dedupe_plan',
      kpi: {
        extracted: localPlan.extracted,
        unique: localPlan.unique,
        deduped: localPlan.deduped,
        folders: localPlan.folders,
      },
      items: localPlan.items,
    });
    setStatusMsg(`Planned ${localPlan.unique} unique / ${localPlan.deduped} deduped across ${localPlan.folders} folder(s)`);
  };

  const handleBatchEnqueue = async () => {
    const items = batchItems();
    if (items.length === 0) {
      setStatusMsg('Plan a batch first before enqueueing');
      return;
    }
    const r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/batch/enqueue', {
      method: 'POST',
      body: JSON.stringify({
        urls: items.map((i) => i.canonicalUrl),
        items,
        streams: streams(),
        pacing_mode: pacing(),
        autoGroupSeries: autoGroupSeries(),
        maxConnsPerHost: hostRuleCap(),
      }),
    });
    if (r.ok) {
      setBatchResult(r.data);
      setStatusMsg(`Batch enqueued ${items.length} item(s)`);
      await refreshJobs();
      return;
    }
    let queued = 0;
    for (const item of items) {
      const startRes = await api.startDownload(item.canonicalUrl, streams(), pacing());
      if (startRes.ok) queued += 1;
    }
    setStatusMsg(`Enqueued ${queued}/${items.length} batch item(s)`);
    await refreshJobs();
  };

  const handleSaveScheduler = async () => {
    const r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/scheduler', {
      method: 'POST',
      body: JSON.stringify({
        max_concurrent_jobs: schedulerMaxConcurrent(),
        maxConcurrentJobs: schedulerMaxConcurrent(),
        window: {
          start_hour_utc: schedulerStartUtc(),
          end_hour_utc: schedulerEndUtc(),
        },
        site_rules: siteRules(),
        siteRules: siteRules(),
      }),
    });
    setSchedulerState(r.ok ? r.data : { error: r.error.code, message: r.error.message });
    setStatusMsg(r.ok ? 'Updated OmniDrive scheduler & site caps' : `Scheduler (${r.error.code})`);
  };

  const handleProbe = async () => {
    const target = probeUrlInput().trim();
    if (!target) return;
    let r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/probe', {
      method: 'POST',
      body: JSON.stringify({ url: target }),
    });
    if (!r.ok && (r.error.status === 404 || r.error.status === 405)) {
      r = await api.probeDriveUrl(target);
    }
    setProbeResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
    setStatusMsg(r.ok ? 'Pre-flight HTTP 206 probe complete' : `Probe (${r.error.code})`);
  };

  const handleVerifyIntegrity = async () => {
    if (!verifyPath().trim()) return;
    const r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/integrity/verify', {
      method: 'POST',
      body: JSON.stringify({
        path: verifyPath().trim(),
        expectedSha256: verifySha().trim() || undefined,
        expected_sha256: verifySha().trim() || undefined,
        expectedMd5: verifyMd5().trim() || undefined,
        expected_md5: verifyMd5().trim() || undefined,
        expectedCrc32c: verifyCrc32c().trim() || undefined,
        expected_crc32c_b64: verifyCrc32c().trim() || undefined,
      }),
    });
    setVerifyResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
    setStatusMsg(r.ok ? 'Multi-hash integrity check complete' : `Verify (${r.error.code})`);
  };

  const handleInspectMedia = async () => {
    const body =
      mediaMode() === 'path'
        ? { path: mediaFilePath().trim() }
        : { hex: mediaHex().trim() };
    let r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/media/inspect', {
      method: 'POST',
      body: JSON.stringify(body),
    });
    if (!r.ok && (r.error.status === 404 || r.error.status === 405)) {
      r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/inspect-media', {
        method: 'POST',
        body: JSON.stringify(body),
      });
    }
    setMediaTreeResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
    setStatusMsg(r.ok ? 'Parsed binary media container tree (read-only DRM)' : `MediaBox (${r.error.code})`);
  };

  const handleDriftCompare = async () => {
    let r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/drift/compare', {
      method: 'POST',
      body: JSON.stringify({ before: driftBefore(), after: driftAfter(), threshold: driftThreshold() }),
    });
    if (!r.ok && (r.error.status === 404 || r.error.status === 405)) {
      r = await api.safeJson<Record<string, unknown>>('/api/downloads/schema-drift', {
        method: 'POST',
        body: JSON.stringify({ before: driftBefore(), after: driftAfter(), threshold: driftThreshold() }),
      });
    }
    setDriftResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
    setStatusMsg(r.ok ? 'Computed 3-gram Jaccard schema drift' : `Drift (${r.error.code})`);
  };

  const handleSealBundle = async () => {
    const sourceUrl = url().trim() || probeUrlInput().trim() || 'https://downloads.example.org/release.bin';
    const parts = [
      { name: 'manifest.txt', text: `OmniDrive sealed capture bundle at ${new Date().toISOString()}` },
    ];
    let res = await api.safeJson<Record<string, unknown>>('/api/omni-drive/bundles/capture', {
      method: 'POST',
      body: JSON.stringify({ sourceUrl, parts }),
    });
    if (!res.ok && (res.error.status === 404 || res.error.status === 405)) {
      res = await api.sealCaptureBundle(sourceUrl, parts);
    }
    if (res.ok) {
      setInspectorPayload(res.data);
      const b = (res.data.bundle ?? res.data) as Record<string, unknown>;
      setBundles((prev) => [b, ...prev.slice(0, 19)]);
      setStatusMsg('Sealed SHA-256 CAS CaptureBundle');
    } else {
      setStatusMsg(`Bundle error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleVerifyBundle = async (bundle: Record<string, unknown>) => {
    const res = await api.safeJson<Record<string, unknown>>('/api/downloads/capture-bundles/verify', {
      method: 'POST',
      body: JSON.stringify({ bundle }),
    });
    setBundleVerifyResult(res.ok ? res.data : { error: res.error.code, message: res.error.message });
    setStatusMsg(res.ok ? `Bundle verified: ${String(res.data.verified ?? true)}` : `Verify (${res.error.code})`);
  };

  const handleMux = async () => {
    if (!muxVideo().trim()) {
      setStatusMsg('Enter a video stream path for FFmpeg mux/clip');
      return;
    }
    const startSec = Number.parseFloat(clipStartSec());
    const endSec = Number.parseFloat(clipEndSec());
    const hasClip = Number.isFinite(startSec) && Number.isFinite(endSec) && endSec > startSec;
    const res = await api.safeJson<Record<string, unknown>>('/api/downloads/media/mux', {
      method: 'POST',
      body: JSON.stringify({
        videoInput: muxVideo().trim(),
        video: muxVideo().trim(),
        audioInput: muxAudio().trim() || undefined,
        audio: muxAudio().trim() || undefined,
        outputPath: muxOutput().trim() || 'D:\\OmniaData\\tmp\\omnia-muxed.mp4',
        output: muxOutput().trim() || 'D:\\OmniaData\\tmp\\omnia-muxed.mp4',
        clipInSecs: hasClip ? startSec : undefined,
        clipOutSecs: hasClip ? endSec : undefined,
        clipStartSec: hasClip ? startSec : undefined,
        clipEndSec: hasClip ? endSec : undefined,
      }),
    });
    if (res.ok) {
      setInspectorPayload(res.data);
      setStatusMsg(hasClip ? `FFmpeg clip/mux (${startSec}s..${endSec}s) completed` : 'FFmpeg mux completed');
    } else {
      setInspectorPayload({ error: res.error.code, message: res.error.message });
      setStatusMsg(`FFmpeg mux (${res.error.code}): ${res.error.message}`);
    }
  };

  const activeTransfersCount = createMemo(
    () => jobs().filter((j) => ['downloading', 'active', 'running', 'queued'].includes(String(j.status ?? '').toLowerCase())).length,
  );

  const jobStatusClass = (statusRaw: string): string => {
    const s = statusRaw.toLowerCase();
    if (s === 'completed' || s === 'done' || s === 'verified') return 'status status--ok';
    if (s === 'paused' || s === 'queued' || s === 'pending') return 'status status--warn';
    if (s === 'failed' || s === 'error' || s === 'cancelled') return 'status status--danger';
    return 'status status--accent';
  };

  return (
    <div
      data-testid="omnidrive-workbench"
      class="h-full flex flex-col overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
    >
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

          <h1 class="topbar__title m-0 shrink-0">OmniDrive</h1>

          <nav
            data-testid="omnidrive-tabs"
            class="tabs !border-b-0 h-full"
            role="tablist"
            aria-label={vi() ? 'Các tab OmniDrive' : 'OmniDrive Tabs'}
          >
            {(
              [
                { id: 'downloads', labelEn: 'Downloads', labelVi: 'Tải xuống' },
                { id: 'scheduler', labelEn: 'Scheduler', labelVi: 'Lập lịch' },
                { id: 'policies', labelEn: 'Site Policies', labelVi: 'Chính sách' },
                { id: 'bundles', labelEn: 'Capture Bundles', labelVi: 'Gói lưu trữ' },
              ] as const
            ).map((t) => (
              <button
                type="button"
                role="tab"
                data-testid={`omnidrive-tab-${t.id}`}
                class="tab !h-full"
                aria-selected={activeTab() === t.id}
                onClick={() => switchTab(t.id)}
              >
                {vi() ? t.labelVi : t.labelEn}
              </button>
            ))}
          </nav>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <span class="chip chip--mono hidden xl:inline-flex tabular-nums">
            cwnd:{parsedAimd()?.currentWindow ?? 0}/{parsedAimd()?.maxWindow ?? 16} · {providers().length || 23}p
          </span>
          <button
            type="button"
            onClick={() => void refreshJobs()}
            class="btn btn--ghost btn--sm btn--icon"
            title={vi() ? 'Làm mới tác vụ tải' : 'Refresh transfers'}
          >
            <RefreshCw class="w-3.5 h-3.5" />
          </button>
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

      <Show when={statusMsg()}>
        <div class="px-5 py-1.5 border-b border-[var(--line-1)] bg-[var(--surface-1)] flex items-center justify-between gap-2 text-[12px] text-[var(--text-2)] shrink-0">
          <span class="truncate font-mono">{statusMsg()}</span>
          <button
            type="button"
            class="btn btn--ghost btn--sm btn--icon !h-5 !w-5"
            onClick={() => setStatusMsg('')}
          >
            <X class="w-3 h-3" />
          </button>
        </div>
      </Show>

      {/* Main Content */}
      <div class="flex-1 min-h-0 overflow-y-auto px-6 py-6">
        <div class="max-w-[1220px] mx-auto space-y-6 pb-12">
          {/* PR#1 4 Summary Tiles */}
          <div class="grid grid-cols-2 lg:grid-cols-4 gap-3">
            <div class="card card--pad space-y-1">
              <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Đang tải / Hàng đợi' : 'Active / Queued'}</div>
              <div class="text-[22px] font-semibold font-mono tabular-nums text-[var(--text-1)]">
                {activeTransfersCount()} <span class="text-[13px] text-[var(--text-3)]">/ {jobs().length}</span>
              </div>
            </div>
            <div class="card card--pad space-y-1">
              <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Băng thông ước tính' : 'Aggregate Bandwidth'}</div>
              <div class="text-[22px] font-semibold font-mono tabular-nums text-[var(--accent-text)]">
                {formatBytes(parsedAimd()?.bwBps ?? 0)}/s
              </div>
            </div>
            <div class="card card--pad space-y-1">
              <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Cửa sổ AIMD · RTT' : 'AIMD Window · RTT'}</div>
              <div class="text-[20px] font-semibold font-mono tabular-nums text-[var(--text-1)]">
                {parsedAimd()?.currentWindow ?? 0}/{parsedAimd()?.maxWindow ?? 16}
                <span class="text-[12px] text-[var(--text-3)] ml-2">{(parsedAimd()?.rttMs ?? 0).toFixed(1)}ms</span>
              </div>
            </div>
            <div class="card card--pad space-y-1">
              <div class="text-[12px] text-[var(--text-3)]">{vi() ? 'Nhà cung cấp · Bàn giao' : 'Providers · Handoffs'}</div>
              <div class="text-[22px] font-semibold font-mono tabular-nums text-[var(--text-1)]">
                {providers().length || 23}
                <span class="text-[13px] text-[var(--warn)] ml-2">{handoffs().length}</span>
              </div>
            </div>
          </div>

          {/* Honest MANUAL_VISIBLE_BROWSER_ONLY Compliance Banner */}
          <div class="banner banner--warn flex-wrap items-center justify-between gap-2 text-[12.5px]">
            <div class="flex flex-wrap items-center gap-2 text-[var(--text-1)]">
              <ShieldAlert class="w-4 h-4 text-[var(--warn)] shrink-0" />
              <span class="status status--warn font-mono">MANUAL_VISIBLE_BROWSER_ONLY</span>
              <span class="font-mono text-[11.5px] text-[var(--text-3)]">
                autoSolvePermitted: false · DRM_SUPPORTED: false
              </span>
            </div>
            <span class="text-[12px] text-[var(--text-2)]">
              {vi()
                ? 'Không vượt CAPTCHA / Turnstile / hCaptcha / ACL / DRM — mọi thử thách xác thực dừng an toàn về bàn giao trình duyệt.'
                : 'Zero CAPTCHA / Turnstile / hCaptcha / ACL / DRM bypass — auth challenges fail closed to visible browser handoff.'}
            </span>
          </div>

          {/* TAB 1: DOWNLOADS */}
          <Show when={activeTab() === 'downloads'}>
            <div class="space-y-6">
              {/* Add Transfer Card */}
              <section class="card">
                <div class="card__header">
                  <div class="flex items-center gap-2">
                    <Download class="w-4 h-4 text-[var(--accent-text)]" />
                    <h2 class="card__title m-0">{vi() ? 'Thêm tác vụ tải đa luồng' : 'Add Multi-Stream Transfer'}</h2>
                  </div>
                  <span class="chip chip--mono">HTTP 206 · GDrive · HLS · DASH</span>
                </div>

                <div class="card__body space-y-3.5">
                  <div class="flex flex-wrap items-center gap-2">
                    <input
                      type="url"
                      placeholder="https://downloads.example.org/archive.bin (HTTP 206, Google Drive, Moodle, HLS .m3u8, DASH .mpd)"
                      value={url()}
                      onInput={(e) => setUrl(e.currentTarget.value)}
                      onKeyDown={(e) => {
                        if (e.isComposing || e.keyCode === 229) return;
                        if (e.key === 'Enter') void handleStart();
                      }}
                      class="input flex-1 min-w-[240px] font-mono text-[12.5px]"
                    />
                    <select
                      aria-label={vi() ? 'Số luồng' : 'Stream Count'}
                      value={streams()}
                      onChange={(e) => setStreams(Number(e.currentTarget.value))}
                      class="select !w-28 text-[12.5px]"
                    >
                      {[1, 4, 8, 12, 16, 32].map((n) => (
                        <option value={n}>
                          {n} {vi() ? 'luồng' : 'streams'}
                        </option>
                      ))}
                    </select>
                    <select
                      aria-label={vi() ? 'Chế độ điều tốc' : 'Pacing Mode'}
                      value={pacing()}
                      onChange={(e) => setPacing(e.currentTarget.value)}
                      class="select !w-44 text-[12.5px]"
                    >
                      <option value="adaptive">Adaptive (AIMD)</option>
                      <option value="turbo">Turbo</option>
                      <option value="polite">Polite (1 Stream)</option>
                      <option value="linear_rate_guarded">Linear Guarded</option>
                    </select>
                    <button type="button" onClick={() => void handleStart()} class="btn btn--primary shrink-0">
                      <Play class="w-3.5 h-3.5" />
                      <span>{vi() ? 'Thêm tải xuống' : 'Add Transfer'}</span>
                    </button>
                  </div>

                  {/* Secondary Action Strip */}
                  <div class="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-[var(--line-1)]">
                    <div class="flex flex-wrap items-center gap-2">
                      <button
                        type="button"
                        data-testid="omnidrive-probe-tracks-btn"
                        disabled={manifestProbeBusy()}
                        onClick={() => void handleProbeManifestTracks()}
                        class="btn btn--sm"
                      >
                        <Layers class="w-3.5 h-3.5" />
                        <span>{manifestProbeBusy() ? (vi() ? 'Đang dò...' : 'Probing...') : 'HLS/DASH Tracks'}</span>
                      </button>
                      <button
                        type="button"
                        data-testid="omnidrive-ffprobe-btn"
                        onClick={() => void handleFfprobeTarget()}
                        class="btn btn--sm"
                      >
                        <Film class="w-3.5 h-3.5" />
                        <span>FFprobe / 206 Probe</span>
                      </button>
                      <div class="flex items-center gap-1.5">
                        <select
                          aria-label={vi() ? 'Loại thu thập' : 'Crawl Kind'}
                          value={crawlKind()}
                          onChange={(e) => setCrawlKind(e.currentTarget.value as 'moodle' | 'youtube' | 'web')}
                          class="select !h-[var(--h-sm)] !w-28 text-[12px]"
                        >
                          <option value="web">Web Crawl</option>
                          <option value="moodle">Moodle</option>
                          <option value="youtube">Transcript</option>
                        </select>
                        <button
                          type="button"
                          class="btn btn--sm"
                          onClick={async () => {
                            const r = await api.crawlUrl(crawlKind(), url());
                            setInspectorPayload(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                            setStatusMsg(r.ok ? `Crawl (${crawlKind()}) finished` : `Crawl (${r.error.code})`);
                          }}
                        >
                          <Search class="w-3.5 h-3.5" />
                          <span>{vi() ? 'Thu thập' : 'Crawl'}</span>
                        </button>
                      </div>
                      <button
                        type="button"
                        onClick={() => setShowBatchPlanner(!showBatchPlanner())}
                        class={showBatchPlanner() ? 'btn btn--primary btn--sm' : 'btn btn--sm'}
                      >
                        <span>
                          {showBatchPlanner()
                            ? vi()
                              ? 'Ẩn lập kế hoạch lô'
                              : 'Hide Batch Planner'
                            : vi()
                              ? 'Lập kế hoạch lô & .EF2'
                              : 'Batch Planner & .EF2'}
                        </span>
                      </button>
                    </div>

                    <button
                      type="button"
                      onClick={() => void refreshJobs()}
                      class="btn btn--ghost btn--sm"
                    >
                      <RefreshCw class="w-3.5 h-3.5" />
                      <span>{vi() ? 'Làm mới' : 'Refresh'}</span>
                    </button>
                  </div>

                  {/* Probed HLS / DASH Track Selector */}
                  <Show when={manifestTracks()}>
                    {(mt) => (
                      <div
                        data-testid="omnidrive-hls-dash-selector"
                        class="p-3.5 rounded-[var(--r-2)] border border-[var(--line-2)] bg-[var(--surface-1)] space-y-2.5"
                      >
                        <div class="flex items-center justify-between gap-2">
                          <span class="text-[13px] font-medium text-[var(--text-1)]">
                            {mt().kind} {vi() ? 'Chọn luồng (Không vượt DRM)' : 'Track Selector (DRM Bypass: Disabled)'}
                          </span>
                          <button
                            type="button"
                            class="btn btn--ghost btn--sm"
                            onClick={() => setManifestTracks(null)}
                          >
                            {vi() ? 'Đóng' : 'Dismiss'}
                          </button>
                        </div>
                        <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
                          <label class="space-y-1">
                            <span class="text-[11.5px] text-[var(--text-2)]">{vi() ? 'Luồng Video' : 'Video Variant'}</span>
                            <select
                              value={selectedVideoTrack()}
                              onChange={(e) => setSelectedVideoTrack(e.currentTarget.value)}
                              class="select text-[12px]"
                            >
                              <For each={mt().video}>{(v) => <option value={v.url}>{v.label}</option>}</For>
                            </select>
                          </label>
                          <label class="space-y-1">
                            <span class="text-[11.5px] text-[var(--text-2)]">{vi() ? 'Luồng Âm thanh' : 'Audio Track'}</span>
                            <select
                              value={selectedAudioTrack()}
                              onChange={(e) => setSelectedAudioTrack(e.currentTarget.value)}
                              class="select text-[12px]"
                            >
                              <For each={mt().audio}>{(a) => <option value={a.url}>{a.label}</option>}</For>
                            </select>
                          </label>
                          <label class="space-y-1">
                            <span class="text-[11.5px] text-[var(--text-2)]">{vi() ? 'Phụ đề' : 'Subtitles'}</span>
                            <select
                              value={selectedSubtitleTrack()}
                              onChange={(e) => setSelectedSubtitleTrack(e.currentTarget.value)}
                              class="select text-[12px]"
                            >
                              <option value="">
                                {vi() ? 'Không' : 'None'} ({mt().subtitles.length} {vi() ? 'có sẵn' : 'available'})
                              </option>
                              <For each={mt().subtitles}>{(s) => <option value={s.url}>{s.label}</option>}</For>
                            </select>
                          </label>
                        </div>
                      </div>
                    )}
                  </Show>
                </div>
              </section>

              {/* Active Download Table + 128-Segment Bar */}
              <section class="card">
                <div class="card__header">
                  <div class="flex items-center gap-2">
                    <h2 class="card__title m-0">
                      {vi() ? 'Tác vụ đang chạy & hàng đợi' : 'Active & Queued Transfers'}
                    </h2>
                    <span class="chip chip--mono">{jobs().length}</span>
                  </div>
                  <span class="chip chip--mono tabular-nums">
                    bw:{formatBytes(parsedAimd()?.bwBps ?? 0)}/s · rtt:{(parsedAimd()?.rttMs ?? 0).toFixed(1)}ms
                  </span>
                </div>

                {/* 128-Segment Bar for Selected Transfer */}
                <div class="px-4 py-3 border-b border-[var(--line-1)] bg-[var(--surface-1)] space-y-2">
                  <div class="flex items-center justify-between text-[12px]">
                    <span class="text-[var(--text-2)] font-medium">
                      {vi() ? 'Thanh tiến độ 128 phân đoạn byte-range' : 'Segment Completion Bar (128 byte-range slices)'}
                    </span>
                    <span class="font-mono text-[var(--text-3)] tabular-nums">
                      {selectedJob()
                        ? `${String(selectedJob()!.filename || selectedJob()!.id)} (${cellFractions().filter((f) => f > 0.9).length}/128)`
                        : '0/128 segments'}
                    </span>
                  </div>
                  <div class="flex gap-[1px] h-2.5 rounded-[var(--r-1)] overflow-hidden bg-[var(--surface-4)] border border-[var(--line-1)]">
                    <For each={cellFractions()}>
                      {(frac) => (
                        <div
                          class="flex-1 h-full"
                          style={{
                            'background-color':
                              frac > 0.9
                                ? 'var(--ok)'
                                : frac > 0
                                  ? 'var(--accent)'
                                  : 'transparent',
                          }}
                        />
                      )}
                    </For>
                  </div>
                </div>

                <div class="table-wrap">
                  <Show
                    when={jobs().length > 0}
                    fallback={
                      <div class="card__body py-10 text-center text-[13px] text-[var(--text-3)]">
                        {vi()
                          ? 'Chưa có tác vụ tải nào. Dán URL ở trên hoặc mở Lập kế hoạch lô để bắt đầu.'
                          : 'No transfers queued. Paste a URL above or open the Batch Planner to enqueue multi-stream jobs.'}
                      </div>
                    }
                  >
                    <table class="pr1-table">
                      <thead>
                        <tr>
                          <th>{vi() ? 'Tệp / Nguồn' : 'Transfer'}</th>
                          <th>{vi() ? 'Trạng thái' : 'Status'}</th>
                          <th>{vi() ? 'Tiến độ' : 'Progress'}</th>
                          <th>{vi() ? 'Dung lượng' : 'Bytes'}</th>
                          <th>{vi() ? 'Điều khiển' : 'Actions'}</th>
                        </tr>
                      </thead>
                      <tbody>
                        <For each={jobs()}>
                          {(job) => {
                            const jid = String(job.id ?? job.job_id);
                            const status = String(job.status ?? 'queued');
                            const downloaded = Number(job.downloaded_bytes ?? 0);
                            const total = Number(job.total_bytes ?? 0);
                            const pct = total > 0 ? Math.min(100, (downloaded / total) * 100) : 0;
                            const sha = String(job.sha256_actual ?? job.sha256 ?? '');
                            const isPaused = status.toLowerCase() === 'paused';
                            const isDone = status.toLowerCase() === 'completed';
                            return (
                              <tr
                                aria-selected={selectedJobId() === jid}
                                class="cursor-pointer"
                                onClick={() => setSelectedJobId(jid)}
                              >
                                <td class="max-w-[340px]">
                                  <div class="font-medium text-[var(--text-1)] truncate">
                                    {maskText(String(job.filename || job.url || jid), privacyMask())}
                                  </div>
                                  <Show when={sha}>
                                    <div class="text-[11px] font-mono text-[var(--ok)] inline-flex items-center gap-1 mt-0.5">
                                      <ShieldCheck class="w-3 h-3" />
                                      <span>sha256:{sha.slice(0, 12)}</span>
                                    </div>
                                  </Show>
                                </td>
                                <td>
                                  <span class={jobStatusClass(status)}>{status.toUpperCase()}</span>
                                </td>
                                <td class="min-w-[160px]">
                                  <div class="flex items-center gap-2">
                                    <div class="meter flex-1">
                                      <div
                                        class={isDone ? 'meter__fill' : 'meter__fill meter__fill--accent'}
                                        style={{ width: `${pct}%` }}
                                      />
                                    </div>
                                    <span class="font-mono text-[11.5px] tabular-nums text-[var(--text-2)] w-9 text-right">
                                      {pct.toFixed(0)}%
                                    </span>
                                  </div>
                                </td>
                                <td class="font-mono text-[12px] tabular-nums text-[var(--text-2)] whitespace-nowrap">
                                  {formatBytes(downloaded)} / {total > 0 ? formatBytes(total) : '—'}
                                </td>
                                <td onClick={(e) => e.stopPropagation()}>
                                  <div class="flex items-center gap-1.5">
                                    <Show
                                      when={!isPaused}
                                      fallback={
                                        <button
                                          type="button"
                                          onClick={() => void handleStart(String(job.url ?? ''))}
                                          class="btn btn--primary btn--sm"
                                          title={vi() ? 'Tiếp tục tải' : 'Resume transfer'}
                                        >
                                          <Play class="w-3 h-3" />
                                          <span>{vi() ? 'Tiếp tục' : 'Resume'}</span>
                                        </button>
                                      }
                                    >
                                      <button
                                        type="button"
                                        onClick={() => void handlePause(jid)}
                                        class="btn btn--sm"
                                        title={vi() ? 'Tạm dừng' : 'Pause transfer'}
                                      >
                                        <Pause class="w-3 h-3" />
                                        <span>{vi() ? 'Tạm dừng' : 'Pause'}</span>
                                      </button>
                                    </Show>
                                    <button
                                      type="button"
                                      onClick={() => void handleCancel(jid)}
                                      class="btn btn--danger btn--sm"
                                      title={vi() ? 'Hủy tải' : 'Cancel transfer'}
                                    >
                                      <XCircle class="w-3.5 h-3.5" />
                                      <span>{vi() ? 'Hủy' : 'Cancel'}</span>
                                    </button>
                                  </div>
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

              {/* Expandable Batch Link Planner & .EF2 */}
              <Show when={showBatchPlanner()}>
                <section class="card">
                  <div class="card__header flex-wrap">
                    <h3 class="card__title m-0">
                      {vi()
                        ? 'Lập kế hoạch lô & Khử trùng lặp (Markdown · HTML · Patterns · .EF2)'
                        : 'Batch Link Planner & Deduplicator (Markdown · HTML · Patterns · .EF2)'}
                    </h3>
                    <div class="flex items-center gap-4 text-[12px] text-[var(--text-2)]">
                      <label class="flex items-center gap-1.5 cursor-pointer">
                        <input
                          type="checkbox"
                          class="accent-[var(--accent)]"
                          checked={autoGroupSeries()}
                          onChange={(e) => setAutoGroupSeries(e.currentTarget.checked)}
                        />
                        <span>autoGroupSeries</span>
                      </label>
                      <label class="flex items-center gap-1.5 cursor-pointer">
                        <input
                          type="checkbox"
                          class="accent-[var(--accent)]"
                          checked={categorizeSubfolders()}
                          onChange={(e) => setCategorizeSubfolders(e.currentTarget.checked)}
                        />
                        <span>{vi() ? '5 nhóm thư mục' : '5-Category Folders'}</span>
                      </label>
                    </div>
                  </div>

                  <div class="card__body space-y-4">
                    <div
                      data-testid="omnidrive-batch-kpi"
                      class="grid grid-cols-2 sm:grid-cols-4 gap-3 font-mono text-[12px]"
                    >
                      <div class="p-2.5 rounded-[var(--r-2)] bg-[var(--surface-1)] border border-[var(--line-1)]">
                        <span class="text-[var(--text-3)]">{vi() ? 'Trích xuất' : 'Extracted'}: </span>
                        <span class="font-semibold text-[var(--text-1)]">{batchKpi().extracted}</span>
                      </div>
                      <div class="p-2.5 rounded-[var(--r-2)] bg-[var(--surface-1)] border border-[var(--line-1)]">
                        <span class="text-[var(--text-3)]">{vi() ? 'Duy nhất' : 'Unique'}: </span>
                        <span class="font-semibold text-[var(--ok)]">{batchKpi().unique}</span>
                      </div>
                      <div class="p-2.5 rounded-[var(--r-2)] bg-[var(--surface-1)] border border-[var(--line-1)]">
                        <span class="text-[var(--text-3)]">{vi() ? 'Đã lọc trùng' : 'Deduped'}: </span>
                        <span class="font-semibold text-[var(--warn)]">{batchKpi().deduped}</span>
                      </div>
                      <div class="p-2.5 rounded-[var(--r-2)] bg-[var(--surface-1)] border border-[var(--line-1)]">
                        <span class="text-[var(--text-3)]">{vi() ? 'Thư mục' : 'Folders'}: </span>
                        <span class="font-semibold text-[var(--accent-text)]">{batchKpi().folders}</span>
                      </div>
                    </div>

                    <textarea
                      rows={3}
                      value={batchInput()}
                      onInput={(e) => setBatchInput(e.currentTarget.value)}
                      placeholder="Paste mixed Markdown [text](url), HTML <a href=...>, plain URLs with utm_*/fbclid, or ranges [01-10]..."
                      class="textarea font-mono text-[12px]"
                    />

                    <div class="flex flex-wrap gap-2">
                      <button
                        type="button"
                        data-testid="omnidrive-batch-expand-btn"
                        onClick={() => void handlePlanBatch()}
                        class="btn btn--primary"
                      >
                        <Layers class="w-3.5 h-3.5" />
                        <span>{vi() ? 'Phân tích & Lọc trùng' : 'Plan & Dedupe Batch'}</span>
                      </button>
                      <button
                        type="button"
                        data-testid="omnidrive-batch-enqueue-btn"
                        disabled={batchItems().length === 0}
                        onClick={() => void handleBatchEnqueue()}
                        class="btn"
                      >
                        <Play class="w-3.5 h-3.5" />
                        <span>
                          {vi() ? 'Đưa vào hàng đợi' : 'Batch Enqueue'} ({batchItems().length})
                        </span>
                      </button>
                      <button
                        type="button"
                        class="btn"
                        onClick={async () => {
                          const urls =
                            batchItems().length > 0
                              ? batchItems().map((i) => i.canonicalUrl)
                              : batchInput().split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
                          const r = await api.exportDriveEf2(urls);
                          const content = r.ok
                            ? String(r.data.ef2 ?? r.data.content ?? formatEf2Local(urls))
                            : formatEf2Local(urls);
                          setEf2Text(content);
                          downloadTextFile('omnidrive-batch.ef2', content, 'text/plain;charset=utf-8');
                          setStatusMsg(r.ok ? 'Exported .EF2 via backend' : 'Exported .EF2 locally');
                        }}
                      >
                        {vi() ? 'Xuất .EF2' : 'Export .EF2'}
                      </button>
                      <button
                        type="button"
                        class="btn"
                        onClick={async () => {
                          const payload = ef2Text().trim() || batchInput().trim();
                          const r = await api.importDriveEf2(payload);
                          setBatchResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                          setStatusMsg(r.ok ? 'Imported .EF2 manifest' : `EF2 import (${r.error.code})`);
                        }}
                      >
                        {vi() ? 'Nhập .EF2' : 'Import .EF2'}
                      </button>
                    </div>

                    <Show when={batchItems().length > 0}>
                      <div class="table-wrap border border-[var(--line-1)] rounded-[var(--r-2)]">
                        <table class="pr1-table font-mono text-[12px]">
                          <thead>
                            <tr>
                              <th>Provider</th>
                              <th>{vi() ? 'Thư mục' : 'Folder'}</th>
                              <th>{vi() ? 'URL chuẩn hóa (đã gỡ tham số theo dõi)' : 'Canonical URL (tracking stripped)'}</th>
                            </tr>
                          </thead>
                          <tbody>
                            <For each={batchItems()}>
                              {(item) => (
                                <tr>
                                  <td class="whitespace-nowrap">
                                    <span class="chip chip--mono">{item.provider}</span>
                                  </td>
                                  <td class="text-[var(--text-2)] whitespace-nowrap">{item.folder}</td>
                                  <td class="text-[var(--text-2)] break-all">
                                    {maskText(item.canonicalUrl, privacyMask())}
                                  </td>
                                </tr>
                              )}
                            </For>
                          </tbody>
                        </table>
                      </div>
                    </Show>

                    <Show when={batchResult()}>
                      <StructuredPayloadView data={batchResult()} title={vi() ? 'Kết quả kế hoạch lô' : 'Batch Plan Receipt'} compact />
                    </Show>
                  </div>
                </section>
              </Show>

              <Show when={inspectorPayload()}>
                <StructuredPayloadView data={inspectorPayload()} title={vi() ? 'Biên lai tải / dò luồng' : 'Transfer / Probe Receipt'} />
              </Show>
            </div>
          </Show>

          {/* TAB 2: SCHEDULER & AIMD + SMART CLIP */}
          <Show when={activeTab() === 'scheduler'}>
            <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
              {/* Scheduler & Concurrency Control */}
              <section class="card">
                <div class="card__header">
                  <div class="flex items-center gap-2">
                    <Sliders class="w-4 h-4 text-[var(--accent-text)]" />
                    <h2 class="card__title m-0">{vi() ? 'Lịch chạy & Giới hạn đồng thời' : 'Queue Scheduler & Concurrency'}</h2>
                  </div>
                  <button type="button" class="btn btn--ghost btn--sm" onClick={() => void loadAimdAndScheduler()}>
                    <RefreshCw class="w-3.5 h-3.5" />
                    <span>{vi() ? 'Đồng bộ' : 'Sync'}</span>
                  </button>
                </div>
                <div class="card__body space-y-4">
                  <div class="grid grid-cols-1 sm:grid-cols-3 gap-3 text-[12px]">
                    <label class="space-y-1">
                      <span class="text-[var(--text-2)]">{vi() ? 'Số tác vụ đồng thời tối đa' : 'Max Concurrent Jobs'}</span>
                      <input
                        type="number"
                        min={1}
                        max={32}
                        class="input font-mono tabular-nums"
                        value={schedulerMaxConcurrent()}
                        onInput={(e) => setSchedulerMaxConcurrent(Math.max(1, Number(e.currentTarget.value) || 1))}
                      />
                    </label>
                    <label class="space-y-1">
                      <span class="text-[var(--text-2)]">{vi() ? 'Giờ bắt đầu (UTC)' : 'Window Start (UTC)'}</span>
                      <input
                        type="number"
                        min={0}
                        max={23}
                        class="input font-mono tabular-nums"
                        value={schedulerStartUtc()}
                        onInput={(e) => setSchedulerStartUtc(Math.max(0, Math.min(23, Number(e.currentTarget.value) || 0)))}
                      />
                    </label>
                    <label class="space-y-1">
                      <span class="text-[var(--text-2)]">{vi() ? 'Giờ kết thúc (UTC)' : 'Window End (UTC)'}</span>
                      <input
                        type="number"
                        min={1}
                        max={24}
                        class="input font-mono tabular-nums"
                        value={schedulerEndUtc()}
                        onInput={(e) => setSchedulerEndUtc(Math.max(1, Math.min(24, Number(e.currentTarget.value) || 24)))}
                      />
                    </label>
                  </div>

                  {/* AIMD Telemetry Meter */}
                  <div class="p-3.5 rounded-[var(--r-2)] bg-[var(--surface-1)] border border-[var(--line-1)] space-y-2.5">
                    <div class="flex items-center justify-between text-[12px]">
                      <span class="font-medium text-[var(--text-1)]">{vi() ? 'Điều tốc thích ứng AIMD' : 'AIMD Congestion Telemetry'}</span>
                      <span class="chip chip--accent font-mono tabular-nums">
                        cwnd {parsedAimd()?.currentWindow ?? 0}/{parsedAimd()?.maxWindow ?? 16}
                      </span>
                    </div>
                    <div class="meter">
                      <div
                        class="meter__fill meter__fill--accent"
                        style={{
                          width: `${Math.min(
                            100,
                            Math.round(((parsedAimd()?.currentWindow ?? 0) / Math.max(1, parsedAimd()?.maxWindow ?? 16)) * 100),
                          )}%`,
                        }}
                      />
                    </div>
                    <div class="grid grid-cols-2 sm:grid-cols-4 gap-2 text-[11.5px] font-mono tabular-nums text-[var(--text-2)]">
                      <div>ssthresh: {parsedAimd()?.ssthresh ?? 0}</div>
                      <div>RTT: {(parsedAimd()?.rttMs ?? 0).toFixed(1)}ms</div>
                      <div>BDP: {formatBytes(parsedAimd()?.bdpBytes ?? 0)}</div>
                      <div>Backoffs: {parsedAimd()?.backoffs ?? 0}</div>
                    </div>
                  </div>

                  <div class="flex justify-end">
                    <button type="button" class="btn btn--primary" onClick={() => void handleSaveScheduler()}>
                      {vi() ? 'Lưu cấu hình lịch chạy' : 'Save Scheduler Policy'}
                    </button>
                  </div>

                  <Show when={schedulerState()}>
                    <StructuredPayloadView data={schedulerState()} title={vi() ? 'Trạng thái bộ lập lịch' : 'Scheduler State'} compact />
                  </Show>
                </div>
              </section>

              {/* Smart Clip Range & FFmpeg Mux */}
              <section class="card self-start">
                <div class="card__header">
                  <div class="flex items-center gap-2">
                    <Scissors class="w-4 h-4 text-[var(--accent-text)]" />
                    <h2 class="card__title m-0">{vi() ? 'Cắt đoạn thông minh & Ghép luồng FFmpeg' : 'Smart Clip Range & FFmpeg Mux'}</h2>
                  </div>
                  <span class="chip chip--mono">FFmpeg</span>
                </div>
                <div class="card__body space-y-3">
                  <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                    <label class="space-y-1 text-[12px]">
                      <span class="text-[var(--text-2)]">{vi() ? 'Đường dẫn Video' : 'Video Input Path'}</span>
                      <input
                        type="text"
                        placeholder="D:\OmniaData\..."
                        value={muxVideo()}
                        onInput={(e) => setMuxVideo(e.currentTarget.value)}
                        class="input font-mono text-[12px]"
                      />
                    </label>
                    <label class="space-y-1 text-[12px]">
                      <span class="text-[var(--text-2)]">{vi() ? 'Đường dẫn Âm thanh (tùy chọn)' : 'Optional Audio Path'}</span>
                      <input
                        type="text"
                        placeholder={vi() ? 'Đường dẫn âm thanh...' : 'Optional audio path...'}
                        value={muxAudio()}
                        onInput={(e) => setMuxAudio(e.currentTarget.value)}
                        class="input font-mono text-[12px]"
                      />
                    </label>
                  </div>
                  <div class="grid grid-cols-2 sm:grid-cols-[100px_100px_1fr] gap-2.5 text-[12px]">
                    <label class="space-y-1">
                      <span class="text-[var(--text-2)]">{vi() ? 'Bắt đầu (s)' : 'Start (s)'}</span>
                      <input
                        type="number"
                        min={0}
                        step="0.5"
                        value={clipStartSec()}
                        onInput={(e) => setClipStartSec(e.currentTarget.value)}
                        class="input font-mono text-[12px]"
                      />
                    </label>
                    <label class="space-y-1">
                      <span class="text-[var(--text-2)]">{vi() ? 'Kết thúc (s)' : 'End (s)'}</span>
                      <input
                        type="number"
                        min={0}
                        step="0.5"
                        value={clipEndSec()}
                        onInput={(e) => setClipEndSec(e.currentTarget.value)}
                        class="input font-mono text-[12px]"
                      />
                    </label>
                    <label class="space-y-1 col-span-2 sm:col-span-1">
                      <span class="text-[var(--text-2)]">{vi() ? 'Tệp xuất ra' : 'Output Path'}</span>
                      <input
                        type="text"
                        value={muxOutput()}
                        onInput={(e) => setMuxOutput(e.currentTarget.value)}
                        class="input font-mono text-[12px]"
                      />
                    </label>
                  </div>
                  <div class="flex justify-end">
                    <button type="button" onClick={() => void handleMux()} class="btn btn--primary">
                      <Scissors class="w-3.5 h-3.5" />
                      <span>{vi() ? 'Cắt & Ghép FFmpeg' : 'Clip & Mux'}</span>
                    </button>
                  </div>
                  <Show when={inspectorPayload()}>
                    <StructuredPayloadView data={inspectorPayload()} title={vi() ? 'Kết quả FFmpeg / Dò luồng' : 'FFmpeg / Probe Output'} compact />
                  </Show>
                </div>
              </section>
            </div>
          </Show>

          {/* TAB 3: SITE POLICIES (HOST CAPS, HANDOFFS, 23 PROVIDERS, 206 PROBE, COOKIES, STRATEGY) */}
          <Show when={activeTab() === 'policies'}>
            <div class="space-y-6">
              <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
                {/* Per-Host Connection Caps */}
                <section class="card">
                  <div class="card__header">
                    <h2 class="card__title m-0">{vi() ? 'Giới hạn kết nối theo tên miền' : 'Per-Host Connection Caps'}</h2>
                    <span class="chip chip--mono">{siteRules().length}</span>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="flex flex-wrap items-center gap-2">
                      <input
                        type="text"
                        placeholder="*.example.org"
                        value={hostRulePattern()}
                        onInput={(e) => setHostRulePattern(e.currentTarget.value)}
                        class="input flex-1 min-w-[140px] font-mono text-[12px]"
                      />
                      <input
                        type="number"
                        min={1}
                        max={128}
                        aria-label="Max connections per host"
                        value={hostRuleCap()}
                        onInput={(e) => setHostRuleCap(Number(e.currentTarget.value))}
                        class="input !w-20 font-mono text-[12px]"
                      />
                      <select
                        aria-label="Host Rule Pacing"
                        value={hostRulePacing()}
                        onChange={(e) => setHostRulePacing(e.currentTarget.value)}
                        class="select !w-32 text-[12px]"
                      >
                        <option value="adaptive">adaptive</option>
                        <option value="turbo">turbo</option>
                        <option value="polite">polite</option>
                        <option value="linear_rate_guarded">linear</option>
                      </select>
                      <button
                        type="button"
                        class="btn btn--primary"
                        onClick={() => {
                          const pat = hostRulePattern().trim().toLowerCase();
                          if (!pat) return;
                          const cap = Math.max(1, Math.min(128, Number(hostRuleCap()) || 4));
                          setSiteRules((prev) => [
                            ...prev.filter((r) => r.host_pattern !== pat),
                            { host_pattern: pat, max_connections_per_host: cap, default_pacing: hostRulePacing(), note: 'User cap' },
                          ]);
                          void handleSaveScheduler();
                        }}
                      >
                        {vi() ? 'Lưu luật' : 'Save Rule'}
                      </button>
                    </div>

                    <div class="table-wrap border border-[var(--line-1)] rounded-[var(--r-2)]">
                      <table class="pr1-table font-mono text-[12px]">
                        <thead>
                          <tr>
                            <th>{vi() ? 'Mẫu tên miền' : 'Host Pattern'}</th>
                            <th>{vi() ? 'Giới hạn' : 'Cap'}</th>
                            <th>{vi() ? 'Điều tốc' : 'Pacing'}</th>
                            <th>{vi() ? 'Ghi chú' : 'Note'}</th>
                          </tr>
                        </thead>
                        <tbody>
                          <For each={siteRules()}>
                            {(r) => (
                              <tr>
                                <td class="text-[var(--text-1)] font-medium">{r.host_pattern}</td>
                                <td>
                                  <span class="chip chip--accent">{r.max_connections_per_host} conns</span>
                                </td>
                                <td class="text-[var(--text-2)]">{r.default_pacing}</td>
                                <td class="font-sans text-[var(--text-3)]">{r.note}</td>
                              </tr>
                            )}
                          </For>
                        </tbody>
                      </table>
                    </div>
                  </div>
                </section>

                {/* Visible-Browser Handoff Queue */}
                <section class="card">
                  <div class="card__header">
                    <div class="flex items-center gap-2">
                      <h2 class="card__title m-0">{vi() ? 'Hàng đợi bàn giao trình duyệt' : 'Visible-Browser Handoff Queue'}</h2>
                      <span class="status status--warn font-mono">{handoffs().length}</span>
                    </div>
                    <button
                      type="button"
                      onClick={() => void loadHandoffsAndProviders()}
                      class="btn btn--ghost btn--sm"
                    >
                      <RefreshCw class="w-3.5 h-3.5" />
                      <span>{vi() ? 'Làm mới' : 'Refresh'}</span>
                    </button>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="grid grid-cols-1 sm:grid-cols-[1fr_180px] gap-2">
                      <input
                        type="text"
                        value={handoffUrl()}
                        onInput={(e) => setHandoffUrl(e.currentTarget.value)}
                        placeholder="https://portal.example.org/protected"
                        class="input font-mono text-[12px]"
                      />
                      <select
                        aria-label="Handoff Reason"
                        value={handoffReason()}
                        onChange={(e) => setHandoffReason(e.currentTarget.value)}
                        class="select text-[12px]"
                      >
                        <option value="auth_challenge_required">AUTH_CHALLENGE (429)</option>
                        <option value="sign_in_required">SIGN_IN (401)</option>
                        <option value="blocked_acl_403">BLOCKED_ACL (403)</option>
                        <option value="drm_unsupported">DRM_UNSUPPORTED</option>
                      </select>
                    </div>
                    <div class="flex gap-2">
                      <input
                        type="text"
                        value={handoffDetail()}
                        onInput={(e) => setHandoffDetail(e.currentTarget.value)}
                        placeholder={vi() ? 'Ghi chú bàn giao thủ công...' : 'Human handoff note...'}
                        class="input flex-1 text-[12.5px]"
                      />
                      <button
                        type="button"
                        data-testid="create-handoff-btn"
                        class="btn btn--primary shrink-0"
                        onClick={async () => {
                          const r = await api.safeJson<Record<string, unknown>>('/api/omni-drive/handoffs/create', {
                            method: 'POST',
                            body: JSON.stringify({
                              url: handoffUrl().trim(),
                              reason: handoffReason(),
                              detail: handoffDetail().trim(),
                            }),
                          });
                          setStatusMsg(r.ok ? 'Created MANUAL_VISIBLE_BROWSER_ONLY ticket' : `Handoff (${r.error.code})`);
                          await loadHandoffsAndProviders();
                        }}
                      >
                        {vi() ? 'Tạo phiếu' : 'Create Ticket'}
                      </button>
                    </div>

                    <div class="divide-y divide-[var(--line-1)] border-t border-[var(--line-1)] max-h-60 overflow-y-auto">
                      <Show
                        when={handoffs().length > 0}
                        fallback={
                          <div class="py-4 text-[12.5px] text-[var(--text-3)]">
                            {vi() ? 'Không có phiếu bàn giao trình duyệt nào đang chờ.' : 'No pending visible-browser handoffs.'}
                          </div>
                        }
                      >
                        <For each={handoffs()}>
                          {(h) => {
                            const tid = String(h.ticket_id ?? h.ticketId ?? h.id ?? '');
                            const targetUrl = String(h.sanitized_url ?? h.sanitizedUrl ?? h.url ?? '');
                            return (
                              <div class="py-3 space-y-1.5 text-[12.5px]">
                                <div class="flex items-center justify-between gap-2 font-mono">
                                  <span class="font-medium text-[var(--text-1)]">{tid}</span>
                                  <span class="status status--warn">
                                    {String(h.status ?? 'pending').toUpperCase()}
                                  </span>
                                </div>
                                <div class="font-mono text-[11.5px] text-[var(--text-2)] break-all">
                                  {maskText(targetUrl, privacyMask())}
                                </div>
                                <div class="flex items-center gap-1.5 pt-1">
                                  <button
                                    type="button"
                                    class="btn btn--sm"
                                    onClick={async () => {
                                      await api.actDriveHandoff('open', tid);
                                      await loadHandoffsAndProviders();
                                    }}
                                  >
                                    <ExternalLink class="w-3 h-3" />
                                    <span>{vi() ? 'Mở trình duyệt' : 'Open Browser'}</span>
                                  </button>
                                  <button
                                    type="button"
                                    class="btn btn--primary btn--sm"
                                    onClick={async () => {
                                      await api.actDriveHandoff('resolve', tid);
                                      await loadHandoffsAndProviders();
                                    }}
                                  >
                                    {vi() ? 'Hoàn tất' : 'Resolve'}
                                  </button>
                                  <button
                                    type="button"
                                    class="btn btn--danger btn--sm"
                                    onClick={async () => {
                                      await api.actDriveHandoff('cancel', tid);
                                      await loadHandoffsAndProviders();
                                    }}
                                  >
                                    {vi() ? 'Hủy' : 'Cancel'}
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

              {/* 23-Provider Registry */}
              <section class="card">
                <div class="card__header flex-wrap">
                  <div class="flex items-center gap-2">
                    <Globe class="w-4 h-4 text-[var(--accent-text)]" />
                    <h2 class="card__title m-0">
                      {vi() ? 'Danh mục 23 nhà cung cấp' : '23-Provider Registry'}
                    </h2>
                    <span class="chip chip--mono">
                      {filteredProviders().length}/{providers().length}
                    </span>
                  </div>
                  <div class="flex flex-wrap items-center gap-2">
                    <input
                      type="search"
                      placeholder={vi() ? 'Lọc nhà cung cấp...' : 'Filter providers (Google Drive, GitHub, Moodle, HLS, S3...)'}
                      value={providerQuery()}
                      onInput={(e) => setProviderQuery(e.currentTarget.value)}
                      class="input !h-[var(--h-sm)] !w-64 text-[12px]"
                    />
                    <select
                      aria-label="Provider Category"
                      value={providerCategory()}
                      onChange={(e) => setProviderCategory(e.currentTarget.value)}
                      class="select !h-[var(--h-sm)] !w-44 text-[12px]"
                    >
                      <For each={PROVIDER_CATEGORIES}>{(c) => <option value={c.value}>{c.label}</option>}</For>
                    </select>
                  </div>
                </div>
                <div class="table-wrap max-h-72 overflow-y-auto">
                  <table class="pr1-table">
                    <thead>
                      <tr>
                        <th>{vi() ? 'Nhà cung cấp' : 'Provider'}</th>
                        <th>{vi() ? 'Danh mục' : 'Category'}</th>
                        <th>{vi() ? 'Chế độ tải' : 'Transport'}</th>
                        <th>{vi() ? 'Luồng mặc định' : 'Default Streams'}</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={filteredProviders()}>
                        {(p) => {
                          const supportsRanges = Boolean(p.supports_ranges ?? p.supportsRanges);
                          return (
                            <tr>
                              <td class="font-medium text-[var(--text-1)]">{String(p.name ?? p.id)}</td>
                              <td>
                                <span class="chip chip--mono">{String(p.category ?? 'direct_http')}</span>
                              </td>
                              <td>
                                <span class={supportsRanges ? 'status status--ok' : 'status'}>
                                  {supportsRanges ? '206 Range' : 'Sequential'}
                                </span>
                              </td>
                              <td class="font-mono tabular-nums text-[var(--text-2)]">
                                {Number(p.default_streams ?? p.defaultStreams ?? 1)} {vi() ? 'luồng' : 'streams'}
                              </td>
                            </tr>
                          );
                        }}
                      </For>
                    </tbody>
                  </table>
                </div>
              </section>

              {/* Pre-Flight HTTP 206 Probe + RFC 6265 Cookie Scope + Strategy Recommender */}
              <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
                <section class="card">
                  <div class="card__header">
                    <h2 class="card__title m-0">{vi() ? 'Kiểm tra trước HTTP 206 & Chiến lược' : 'Pre-Flight HTTP 206 Probe & Strategy'}</h2>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="flex gap-2">
                      <input
                        type="text"
                        value={probeUrlInput()}
                        onInput={(e) => setProbeUrlInput(e.currentTarget.value)}
                        class="input flex-1 font-mono text-[12px]"
                      />
                      <button type="button" onClick={() => void handleProbe()} class="btn btn--primary shrink-0">
                        Probe 206
                      </button>
                    </div>
                    <div class="flex flex-wrap items-center gap-3 text-[12px] text-[var(--text-2)] pt-1">
                      <label class="inline-flex items-center gap-1.5">
                        <span>Size (MiB)</span>
                        <input
                          type="number"
                          min={1}
                          class="input !h-[var(--h-sm)] !w-20 font-mono"
                          value={recSizeMb()}
                          onInput={(e) => setRecSizeMb(Math.max(1, Number(e.currentTarget.value) || 1))}
                        />
                      </label>
                      <label class="inline-flex items-center gap-1.5 cursor-pointer">
                        <input type="checkbox" class="accent-[var(--accent)]" checked={recRange()} onChange={(e) => setRecRange(e.currentTarget.checked)} />
                        <span>206 Range</span>
                      </label>
                      <label class="inline-flex items-center gap-1.5 cursor-pointer">
                        <input type="checkbox" class="accent-[var(--accent)]" checked={recEtag()} onChange={(e) => setRecEtag(e.currentTarget.checked)} />
                        <span>Strong ETag</span>
                      </label>
                      <label class="inline-flex items-center gap-1.5 cursor-pointer">
                        <input type="checkbox" class="accent-[var(--accent)]" checked={recAuth()} onChange={(e) => setRecAuth(e.currentTarget.checked)} />
                        <span>Auth</span>
                      </label>
                      <button
                        type="button"
                        class="btn btn--sm ml-auto"
                        onClick={async () => {
                          const r = await api.recommendDriveStrategy({
                            url: probeUrlInput().trim(),
                            fileSizeBytes: recSizeMb() * 1024 * 1024,
                            supportsRange: recRange(),
                            hasStrongEtag: recEtag(),
                            requiresAuth: recAuth(),
                          });
                          setRecResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                        }}
                      >
                        {vi() ? 'Đề xuất chiến lược' : 'Recommend Strategy'}
                      </button>
                    </div>
                    <StructuredPayloadView
                      data={
                        recResult() ??
                        probeResult() ?? {
                          url: probeUrlInput(),
                          checks: ['Accept-Ranges', 'Content-Length', 'ETag validator strength', 'x-goog-hash CRC32C'],
                        }
                      }
                      title={vi() ? 'Kết quả dò 206 / Chiến lược' : 'Pre-Flight Probe / Strategy Result'}
                      compact
                    />
                  </div>
                </section>

                <section class="card">
                  <div class="card__header">
                    <div class="flex items-center gap-2">
                      <Cookie class="w-4 h-4 text-[var(--accent-text)]" />
                      <h2 class="card__title m-0">{vi() ? 'Đánh giá phạm vi Cookie RFC 6265' : 'RFC 6265 Cookie Scope Evaluator'}</h2>
                    </div>
                    <div class="seg">
                      {(['strict', 'lax', 'none'] as const).map((mode) => (
                        <button
                          type="button"
                          class="seg__item !h-6 !px-2 !text-[11px] capitalize"
                          aria-pressed={cookieSameSite() === mode}
                          onClick={() => setCookieSameSite(mode)}
                        >
                          {mode}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div class="card__body space-y-3">
                    <div class="flex gap-2">
                      <input
                        type="text"
                        value={cookieUrl()}
                        onInput={(e) => setCookieUrl(e.currentTarget.value)}
                        class="input flex-1 font-mono text-[12px]"
                      />
                      <button
                        type="button"
                        class="btn btn--primary shrink-0"
                        onClick={async () => {
                          const lines = cookieHeaders().split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
                          const r = await api.evaluateDriveCookies(cookieUrl().trim(), lines, cookieSameSite());
                          setCookieResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                        }}
                      >
                        {vi() ? 'Đánh giá' : 'Evaluate'}
                      </button>
                    </div>
                    <textarea
                      rows={3}
                      value={cookieHeaders()}
                      onInput={(e) => setCookieHeaders(e.currentTarget.value)}
                      class="textarea font-mono text-[11.5px]"
                    />
                    <Show when={cookieResult()}>
                      <StructuredPayloadView data={cookieResult()} title="RFC 6265 Cookie Scope" compact />
                    </Show>
                  </div>
                </section>
              </div>
            </div>
          </Show>

          {/* TAB 4: CAPTURE BUNDLES, INTEGRITY, MEDIA BOX & SCHEMA DRIFT */}
          <Show when={activeTab() === 'bundles'}>
            <div class="space-y-6">
              <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
                {/* Sealed CAS Capture Bundles */}
                <section class="card">
                  <div class="card__header">
                    <div class="flex items-center gap-2">
                      <PackageCheck class="w-4 h-4 text-[var(--accent-text)]" />
                      <h2 class="card__title m-0">{vi() ? 'Gói lưu trữ CAS SHA-256' : 'SHA-256 CAS Capture Bundles'}</h2>
                      <span class="chip chip--mono">{bundles().length}</span>
                    </div>
                    <button type="button" onClick={() => void handleSealBundle()} class="btn btn--primary btn--sm">
                      <PackageCheck class="w-3.5 h-3.5" />
                      <span>{vi() ? 'Niêm phong CAS Bundle' : 'Seal CAS Bundle'}</span>
                    </button>
                  </div>
                  <div class="card__body space-y-3">
                    <Show
                      when={bundles().length > 0}
                      fallback={
                        <div class="py-6 text-center text-[12.5px] text-[var(--text-3)]">
                          {vi()
                            ? 'Chưa có gói lưu trữ CAS nào. Nhấn Niêm phong CAS Bundle để tạo bản chụp kiểm chứng SHA-256.'
                            : 'No sealed CAS capture bundles yet. Click Seal CAS Bundle to create a SHA-256 verified snapshot.'}
                        </div>
                      }
                    >
                      <div class="table-wrap border border-[var(--line-1)] rounded-[var(--r-2)] max-h-60 overflow-y-auto">
                        <table class="pr1-table font-mono text-[12px]">
                          <thead>
                            <tr>
                              <th>Bundle ID</th>
                              <th>{vi() ? 'Hành động' : 'Verify'}</th>
                            </tr>
                          </thead>
                          <tbody>
                            <For each={bundles()}>
                              {(b) => {
                                const bid = String(b.bundle_id ?? b.bundleId ?? b.id ?? 'cap_bundle');
                                return (
                                  <tr>
                                    <td class="text-[var(--text-1)]">{bid}</td>
                                    <td>
                                      <button
                                        type="button"
                                        class="btn btn--sm"
                                        onClick={() => void handleVerifyBundle(b)}
                                      >
                                        <ShieldCheck class="w-3.5 h-3.5" />
                                        <span>{vi() ? 'Kiểm chứng' : 'Verify'}</span>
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
                    <Show when={bundleVerifyResult()}>
                      <StructuredPayloadView data={bundleVerifyResult()} title={vi() ? 'Biên lai kiểm chứng gói' : 'Bundle Verification Receipt'} compact />
                    </Show>
                  </div>
                </section>

                {/* Multi-Hash Integrity & .omnijrn Journal */}
                <section class="card">
                  <div class="card__header">
                    <div class="flex items-center gap-2">
                      <FileCheck2 class="w-4 h-4 text-[var(--accent-text)]" />
                      <h2 class="card__title m-0">{vi() ? 'Toàn vẹn đa hàm băm & Nhật ký .omnijrn' : 'Multi-Hash Integrity & .omnijrn Journal'}</h2>
                    </div>
                  </div>
                  <div class="card__body space-y-3">
                    <input
                      type="text"
                      placeholder="External file path (D:\OmniaData\downloads\archive.bin)"
                      value={verifyPath()}
                      onInput={(e) => setVerifyPath(e.currentTarget.value)}
                      class="input font-mono text-[12px]"
                    />
                    <div class="grid grid-cols-3 gap-2">
                      <input
                        type="text"
                        placeholder="Expected SHA-256"
                        value={verifySha()}
                        onInput={(e) => setVerifySha(e.currentTarget.value)}
                        class="input font-mono text-[11.5px]"
                      />
                      <input
                        type="text"
                        placeholder="Expected MD5"
                        value={verifyMd5()}
                        onInput={(e) => setVerifyMd5(e.currentTarget.value)}
                        class="input font-mono text-[11.5px]"
                      />
                      <input
                        type="text"
                        placeholder="CRC32C Base64"
                        value={verifyCrc32c()}
                        onInput={(e) => setVerifyCrc32c(e.currentTarget.value)}
                        class="input font-mono text-[11.5px]"
                      />
                    </div>
                    <div class="flex flex-wrap gap-2">
                      <button type="button" onClick={() => void handleVerifyIntegrity()} class="btn btn--primary">
                        <ShieldCheck class="w-3.5 h-3.5" />
                        <span>{vi() ? 'Kiểm chứng toàn vẹn' : 'Verify Integrity'}</span>
                      </button>
                      <input
                        type="text"
                        placeholder="Path to .omnf / .omnijrn..."
                        value={journalPath()}
                        onInput={(e) => setJournalPath(e.currentTarget.value)}
                        class="input flex-1 min-w-[150px] font-mono text-[12px]"
                      />
                      <button
                        type="button"
                        class="btn"
                        onClick={async () => {
                          if (!journalPath().trim()) return;
                          const r = await api.inspectDriveJournal(journalPath().trim());
                          setJournalResult(r.ok ? r.data : { error: r.error.code, message: r.error.message });
                        }}
                      >
                        {vi() ? 'Soi nhật ký' : 'Inspect Journal'}
                      </button>
                    </div>
                    <StructuredPayloadView
                      data={verifyResult() ?? journalResult()}
                      title={vi() ? 'Báo cáo toàn vẹn / OMNF Journal' : 'Integrity / OMNF Journal Report'}
                      compact
                    />
                  </div>
                </section>
              </div>

              {/* Binary Media Box Inspector & 3-Gram Jaccard Schema Drift */}
              <section class="card">
                <div class="card__header flex-wrap">
                  <div class="flex items-center gap-2">
                    <Binary class="w-4 h-4 text-[var(--accent-text)]" />
                    <h2 class="card__title m-0">
                      {vi() ? 'Soi hộp Media nhị phân & Độ lệch Schema 3-Gram Jaccard' : 'Binary Media Box Inspector & 3-Gram Jaccard Schema Drift'}
                    </h2>
                  </div>
                  <div class="seg">
                    {(['fmp4', 'pssh', 'mpegts', 'adts'] as const).map((preset) => (
                      <button
                        type="button"
                        class="seg__item !h-6 !px-2 !text-[11px] uppercase font-mono"
                        aria-pressed={mediaMode() === 'hex' && mediaHex() === MEDIA_HEX_PRESETS[preset]}
                        onClick={() => {
                          setMediaMode('hex');
                          setMediaHex(MEDIA_HEX_PRESETS[preset]);
                        }}
                      >
                        {preset}
                      </button>
                    ))}
                  </div>
                </div>
                <div class="card__body space-y-4">
                  <div class="flex flex-wrap gap-2">
                    <div class="seg">
                      <button
                        type="button"
                        class="seg__item"
                        aria-pressed={mediaMode() === 'hex'}
                        onClick={() => setMediaMode('hex')}
                      >
                        Hex
                      </button>
                      <button
                        type="button"
                        class="seg__item"
                        aria-pressed={mediaMode() === 'path'}
                        onClick={() => setMediaMode('path')}
                      >
                        {vi() ? 'Tệp' : 'Path'}
                      </button>
                    </div>
                    <input
                      type="text"
                      value={mediaMode() === 'hex' ? mediaHex() : mediaFilePath()}
                      onInput={(e) =>
                        mediaMode() === 'hex'
                          ? setMediaHex(e.currentTarget.value)
                          : setMediaFilePath(e.currentTarget.value)
                      }
                      class="input flex-1 min-w-[200px] font-mono text-[12px]"
                    />
                    <button
                      type="button"
                      data-testid="inspect-media-box-btn"
                      onClick={() => void handleInspectMedia()}
                      class="btn btn--primary"
                    >
                      {vi() ? 'Soi hộp Media' : 'Inspect Boxes'}
                    </button>
                  </div>

                  <div class="pt-3 border-t border-[var(--line-1)] space-y-2.5">
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <span class="text-[12.5px] font-medium text-[var(--text-2)]">
                        {vi() ? 'So sánh độ lệch Schema (3-Gram Jaccard)' : 'Schema Drift Comparison (3-Gram Jaccard)'}
                      </span>
                      <div class="flex items-center gap-2">
                        <span class="text-[11.5px] font-mono text-[var(--text-3)]">
                          threshold:{driftThreshold().toFixed(2)}
                        </span>
                        <input
                          type="range"
                          min="0.1"
                          max="1"
                          step="0.05"
                          value={driftThreshold()}
                          onInput={(e) => setDriftThreshold(Number(e.currentTarget.value))}
                          class="range !w-28"
                        />
                        <button type="button" onClick={() => void handleDriftCompare()} class="btn btn--sm">
                          <Activity class="w-3.5 h-3.5" />
                          <span>{vi() ? 'Tính độ lệch' : '3-Gram Jaccard Drift'}</span>
                        </button>
                      </div>
                    </div>
                    <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5">
                      <textarea
                        rows={2}
                        class="textarea !min-h-[60px] font-mono text-[11.5px]"
                        value={driftBefore()}
                        onInput={(e) => setDriftBefore(e.currentTarget.value)}
                      />
                      <textarea
                        rows={2}
                        class="textarea !min-h-[60px] font-mono text-[11.5px]"
                        value={driftAfter()}
                        onInput={(e) => setDriftAfter(e.currentTarget.value)}
                      />
                    </div>
                  </div>

                  <StructuredPayloadView
                    data={mediaTreeResult() ?? driftResult()}
                    title={vi() ? 'Kết quả chẩn đoán Media Box / Độ lệch' : 'Media Box / Schema Drift Diagnostics'}
                    compact
                  />
                </div>
              </section>
            </div>
          </Show>
        </div>
      </div>
    </div>
  );
}
