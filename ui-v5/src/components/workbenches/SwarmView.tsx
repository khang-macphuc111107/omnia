import { For, Show, createMemo, createSignal, onCleanup, onMount } from 'solid-js';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Clock,
  GitGraph,
  Info,
  Network,
  PanelLeft,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Search,
  Send,
  ShieldCheck,
} from 'lucide-solid';
import { api } from '@/api/client';
import { MissionLifecycleView } from '@/components/workbenches/MissionLifecycleView';
import { langPref } from '@/i18n';
import {
  flashNotice,
  isReducedMotionActive,
  privacyMask,
  setCommandPaletteOpen,
  setSidebarOpen,
} from '@/state/studio';
import { maskText } from '@/utils/privacy';

type AgentsSubTab = 'mesh' | 'code' | 'lifecycle';

interface PeerNode {
  id: string;
  label?: string;
  role: string;
  state?: string;
  epoch?: number;
  maxHops?: number;
  incomingCount?: number;
  outgoingCount?: number;
  lastSeq?: number;
  duplexPeers?: string[];
  excludedPaths?: string[];
  leaseOwner?: string;
  disjoint_paths?: string[];
  disjointPaths?: string[];
}

interface PeerEdge {
  from: string;
  to: string;
  kind?: string;
  mode?: string;
  duplex?: boolean;
  bidirectional?: boolean;
  channel?: string;
}

interface PeerMessageRow {
  seq: number;
  from: string;
  to: string;
  recipients?: string[];
  payload: string;
  provenance?: string;
  conversationId?: string;
  epoch?: number;
  hop?: number;
  maxHops?: number;
  timestampMs?: number;
}

interface GraphifyEntity {
  id: string;
  label?: string;
  kind?: string;
  path?: string;
  summary?: string;
}

interface GraphifyEdgeRow {
  from: string;
  to: string;
  relation: string;
  provenance: string;
  depth?: number;
  note?: string;
  confidenceBps?: number;
}

interface DisjointConflict {
  peerA: string;
  peerB: string;
  pathA: string;
  pathB: string;
  reason: string;
}

function normalizePattern(raw: string): string {
  return raw.trim().replace(/\\/g, '/').replace(/\/+$/, '');
}

function stripWildcardSuffix(pattern: string): string {
  return pattern.replace(/\/\*\*$/, '').replace(/\/\*$/, '').replace(/\*+$/, '');
}

function detectDisjointPathConflicts(peerList: PeerNode[]): DisjointConflict[] {
  const conflicts: DisjointConflict[] = [];
  const entries = peerList.map((p) => ({
    id: p.id,
    paths: (p.disjointPaths ?? p.disjoint_paths ?? []).map(normalizePattern).filter(Boolean),
  }));

  for (const e of entries) {
    for (const p of e.paths) {
      if (p.includes('..')) {
        conflicts.push({
          peerA: e.id,
          peerB: e.id,
          pathA: p,
          pathB: p,
          reason: 'parent-traversal-rejected',
        });
      }
    }
  }

  for (let i = 0; i < entries.length; i++) {
    for (let j = i + 1; j < entries.length; j++) {
      for (const pa of entries[i].paths) {
        const baseA = stripWildcardSuffix(pa).toLowerCase();
        for (const pb of entries[j].paths) {
          const baseB = stripWildcardSuffix(pb).toLowerCase();
          if (!baseA || !baseB) continue;
          const exact = pa.toLowerCase() === pb.toLowerCase();
          const aContainsB = pa.includes('*') && (baseB === baseA || baseB.startsWith(`${baseA}/`));
          const bContainsA = pb.includes('*') && (baseA === baseB || baseA.startsWith(`${baseB}/`));
          if (exact || aContainsB || bContainsA) {
            conflicts.push({
              peerA: entries[i].id,
              peerB: entries[j].id,
              pathA: pa,
              pathB: pb,
              reason: exact ? 'exact-path-collision' : 'glob-prefix-overlap',
            });
          }
        }
      }
    }
  }
  return conflicts;
}

function nodeCode(node: { id: string; label?: string }): string {
  const source = String(node.label || node.id || '?');
  const words = source.split(/[^A-Za-z0-9À-ỹ]+/).filter(Boolean);
  if (words.length >= 2) {
    return words
      .slice(0, 3)
      .map((w) => w[0])
      .join('')
      .toUpperCase();
  }
  return (words[0] || '?').slice(0, 3).toUpperCase();
}

function normalizeNodes(raw: unknown): PeerNode[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .map((item) => {
      const x = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
      return {
        id: String(x.id ?? x.agent_id ?? x.agentId ?? 'peer'),
        label: x.label ? String(x.label) : undefined,
        role: String(x.role ?? 'worker'),
        state: x.state ? String(x.state) : undefined,
        epoch: typeof x.epoch === 'number' ? x.epoch : undefined,
        maxHops:
          typeof x.maxHops === 'number'
            ? x.maxHops
            : typeof x.max_hops === 'number'
              ? x.max_hops
              : undefined,
        incomingCount: Number(x.incomingCount ?? x.incoming_count ?? 0) || 0,
        outgoingCount: Number(x.outgoingCount ?? x.outgoing_count ?? 0) || 0,
        lastSeq: typeof x.lastSeq === 'number' ? x.lastSeq : typeof x.last_seq === 'number' ? x.last_seq : undefined,
        duplexPeers: Array.isArray(x.duplexPeers)
          ? x.duplexPeers.map(String)
          : Array.isArray(x.duplex_peers)
            ? x.duplex_peers.map(String)
            : undefined,
        excludedPaths: Array.isArray(x.excludedPaths)
          ? x.excludedPaths.map(String)
          : Array.isArray(x.excluded_paths)
            ? x.excluded_paths.map(String)
            : undefined,
        leaseOwner: x.leaseOwner
          ? String(x.leaseOwner)
          : x.lease_owner
            ? String(x.lease_owner)
            : undefined,
        disjoint_paths: Array.isArray(x.disjoint_paths) ? x.disjoint_paths.map(String) : undefined,
        disjointPaths: Array.isArray(x.disjointPaths) ? x.disjointPaths.map(String) : undefined,
      };
    })
    .sort((a, b) => a.id.localeCompare(b.id));
}

function normalizeEdges(raw: unknown): PeerEdge[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((item) => {
    const x = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
    const mode = x.mode ? String(x.mode) : undefined;
    const isDir = mode === 'Directed';
    return {
      from: String(x.from ?? x.from_id ?? x.fromId ?? ''),
      to: String(x.to ?? x.to_id ?? x.toId ?? ''),
      kind: x.kind ? String(x.kind) : x.channel ? String(x.channel) : undefined,
      mode,
      duplex: isDir ? false : Boolean(x.duplex ?? x.bidirectional ?? true),
      bidirectional: isDir ? false : Boolean(x.bidirectional ?? x.duplex ?? true),
      channel: x.channel ? String(x.channel) : undefined,
    };
  });
}

function normalizeMessages(raw: unknown): PeerMessageRow[] {
  if (!Array.isArray(raw)) return [];
  return raw.map((item, idx) => {
    const x = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
    const rawPayload = x.text ?? x.payload ?? x.body ?? x.message ?? '';
    return {
      seq: Number(x.seq ?? x.sequence ?? idx + 1) || idx + 1,
      from: String(x.from ?? x.from_id ?? x.fromId ?? x.sender ?? 'peer'),
      to: String(x.to ?? x.to_id ?? x.toId ?? x.recipient ?? '@all'),
      recipients: Array.isArray(x.recipients) ? x.recipients.map(String) : undefined,
      payload: typeof rawPayload === 'string' ? rawPayload : JSON.stringify(rawPayload),
      provenance: x.provenance ? String(x.provenance) : 'EXTRACTED',
      conversationId: x.conversationId ? String(x.conversationId) : undefined,
      epoch: typeof x.epoch === 'number' ? x.epoch : undefined,
      hop: typeof x.hop === 'number' ? x.hop : typeof x.hops === 'number' ? x.hops : undefined,
      maxHops:
        typeof x.maxHops === 'number'
          ? x.maxHops
          : typeof x.max_hops === 'number'
            ? x.max_hops
            : undefined,
      timestampMs: Number(x.timestampMs ?? x.timestamp_ms ?? x.createdAtMs ?? Date.now()) || Date.now(),
    };
  });
}

function normalizeGraphifyNodes(raw: unknown): GraphifyEntity[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .map((item) => {
      const x = (item && typeof item === 'object' ? item : {}) as Record<string, unknown>;
      return {
        id: String(x.id ?? x.entity ?? x.name ?? ''),
        label: x.label ? String(x.label) : undefined,
        kind: x.kind ? String(x.kind) : 'Artifact',
        path: x.path ? String(x.path) : undefined,
        summary: x.summary ? String(x.summary) : undefined,
      };
    })
    .filter((n) => Boolean(n.id));
}

export function SwarmView() {
  const [subTab, setSubTab] = createSignal<AgentsSubTab>('mesh');
  const [displayMode, setDisplayMode] = createSignal<'graph' | 'list'>('graph');
  const [nodes, setNodes] = createSignal<PeerNode[]>([]);
  const [edges, setEdges] = createSignal<PeerEdge[]>([]);
  const [liveMessages, setLiveMessages] = createSignal<PeerMessageRow[]>([]);
  const [graphifyNodes, setGraphifyNodes] = createSignal<GraphifyEntity[]>([]);
  const [backendLeases, setBackendLeases] = createSignal<Array<Record<string, unknown>>>([]);
  const [convergence, setConvergence] = createSignal<Record<string, unknown> | null>(null);
  const [selectedPeerId, setSelectedPeerId] = createSignal<string>('');

  // Live cursor polling (/api/graph + /api/graph/peers/poll?since=<seq>)
  const [lastSeq, setLastSeq] = createSignal(0);
  const [autoPoll, setAutoPoll] = createSignal(true);
  const [pollStatus, setPollStatus] = createSignal<'idle' | 'live' | 'fallback' | 'error'>('idle');
  const [lastPollAt, setLastPollAt] = createSignal(
    new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false }),
  );

  // Send message form
  const [fromPeer, setFromPeer] = createSignal('');
  const [toPeer, setToPeer] = createSignal('@all');
  const [broadcastAll, setBroadcastAll] = createSignal(false);
  const [maxHops, setMaxHops] = createSignal(4);
  const [msgPayload, setMsgPayload] = createSignal('');
  const [sendBusy, setSendBusy] = createSignal(false);

  // Register new peer form
  const [newPeerId, setNewPeerId] = createSignal('');
  const [newPeerRole, setNewPeerRole] = createSignal('worker');
  const [newPeerPaths, setNewPeerPaths] = createSignal('');

  // Code graph (Graphify) tab state
  const [entityFilter, setEntityFilter] = createSignal('');
  const [selectedEntityId, setSelectedEntityId] = createSignal('crate:omnia-agent');
  const [graphifyNode, setGraphifyNode] = createSignal('crate:omnia-agent');
  const [graphifyDir, setGraphifyDir] = createSignal<'Both' | 'Forward' | 'Reverse'>('Both');
  const [graphifyDepth, setGraphifyDepth] = createSignal(3);
  const [graphifyResult, setGraphifyResult] = createSignal<Record<string, unknown> | null>(null);
  const [traverseBusy, setTraverseBusy] = createSignal(false);

  const [statusMsg, setStatusMsg] = createSignal('');
  const [activePulsePair, setActivePulsePair] = createSignal<{ from: string; to: string } | null>(null);

  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let pulseClearTimer: ReturnType<typeof setTimeout> | null = null;

  const isVi = () => langPref() === 'vi';

  const disjointConflicts = createMemo(() => detectDisjointPathConflicts(nodes()));

  const selectedPeer = createMemo<PeerNode | null>(() => {
    const list = nodes();
    if (list.length === 0) return null;
    const id = selectedPeerId();
    if (id) {
      const hit = list.find((n) => n.id === id);
      if (hit) return hit;
    }
    return list.find((n) => n.role.toLowerCase() === 'coordinator') ?? list[0] ?? null;
  });

  const topologyStats = createMemo(() => {
    const nList = nodes();
    const eList = edges();
    let duplex = 0;
    let directed = 0;
    for (const e of eList) {
      if (e.mode === 'Directed') directed++;
      else duplex++;
    }
    const maxEpoch = nList.reduce((acc, n) => (typeof n.epoch === 'number' && n.epoch > acc ? n.epoch : acc), 0);
    return {
      peers: nList.length,
      duplexLinks: duplex,
      directedLinks: directed,
      maxEpoch: maxEpoch > 0 ? maxEpoch : null,
    };
  });

  // PR#1 hub-and-ring layout on a 680x360 SVG stage
  const svgGraph = createMemo(() => {
    const list = nodes();
    const eList = edges();
    const conflictSet = new Set(disjointConflicts().flatMap((c) => [c.peerA, c.peerB]));
    const cx = 340;
    const cy = 175;
    const rx = 225;
    const ry = 115;

    const hub = list.find((n) => n.role.toLowerCase() === 'coordinator') ?? null;
    const ring = list.filter((n) => n !== hub);

    const positioned: Array<{ node: PeerNode; x: number; y: number; isConflict: boolean }> = [];
    if (hub) {
      positioned.push({
        node: hub,
        x: cx,
        y: cy,
        isConflict: conflictSet.has(hub.id),
      });
    } else if (ring.length === 1) {
      positioned.push({
        node: ring[0],
        x: cx,
        y: cy,
        isConflict: conflictSet.has(ring[0].id),
      });
    }

    if (hub || ring.length > 1) {
      ring.forEach((n, idx) => {
        const angle = -Math.PI / 2 + (idx * 2 * Math.PI) / Math.max(ring.length, 1);
        positioned.push({
          node: n,
          x: cx + Math.cos(angle) * rx,
          y: cy + Math.sin(angle) * ry,
          isConflict: conflictSet.has(n.id),
        });
      });
    }

    const posMap = new Map(positioned.map((p) => [p.node.id, p]));
    const linkPairs: Array<{ from: string; to: string; mode?: string; x1: number; y1: number; x2: number; y2: number }> =
      [];

    for (const e of eList) {
      const a = posMap.get(e.from);
      const b = posMap.get(e.to);
      if (a && b) {
        linkPairs.push({ from: e.from, to: e.to, mode: e.mode, x1: a.x, y1: a.y, x2: b.x, y2: b.y });
      }
    }

    return { positioned, linkPairs };
  });

  const triggerPulse = (from: string, to: string) => {
    setActivePulsePair({ from, to });
    if (pulseClearTimer) clearTimeout(pulseClearTimer);
    pulseClearTimer = setTimeout(
      () => setActivePulsePair(null),
      isReducedMotionActive() ? 300 : 900,
    );
  };

  const mergeIncomingMessages = (incoming: PeerMessageRow[], animateNew: boolean) => {
    if (incoming.length === 0) return;
    const prevSeq = lastSeq();
    const existingSeqs = new Set(liveMessages().map((m) => m.seq));
    const fresh = incoming.filter((m) => !existingSeqs.has(m.seq));
    if (fresh.length === 0) return;
    const merged = [...liveMessages(), ...fresh].sort((a, b) => a.seq - b.seq).slice(-80);
    setLiveMessages(merged);
    const maxObserved = merged.reduce((acc, m) => Math.max(acc, m.seq), prevSeq);
    if (maxObserved > prevSeq) setLastSeq(maxObserved);
    if (animateNew) {
      const latest = fresh[fresh.length - 1];
      if (latest && latest.from && latest.to) {
        triggerPulse(latest.from, latest.to);
      }
    }
  };

  const applyGraphPayload = (data: Record<string, unknown>, animateNew: boolean) => {
    const rawNodes = data.nodes ?? data.peers ?? data.agents;
    const rawEdges = data.links ?? data.edges;
    const rawMsgs = data.messages ?? data.events;
    const rawGraphify = data.graphifyNodes ?? data.graphify_nodes;

    if (Array.isArray(rawNodes)) {
      const norm = normalizeNodes(rawNodes);
      setNodes(norm);
      if (norm.length > 0 && !fromPeer()) {
        setFromPeer(norm[0].id);
        setToPeer(norm.length > 1 ? norm[1].id : '@all');
      }
    }
    if (Array.isArray(rawEdges)) setEdges(normalizeEdges(rawEdges));
    if (Array.isArray(rawMsgs)) mergeIncomingMessages(normalizeMessages(rawMsgs), animateNew);
    if (Array.isArray(rawGraphify)) {
      const gNodes = normalizeGraphifyNodes(rawGraphify);
      setGraphifyNodes(gNodes);
      if (gNodes.length > 0 && !gNodes.some((n) => n.id === graphifyNode())) {
        const defaultEnt = gNodes.find((n) => n.id === 'crate:omnia-agent') ?? gNodes[0];
        if (defaultEnt) {
          setGraphifyNode(defaultEnt.id);
          setSelectedEntityId(defaultEnt.id);
        }
      }
    }
    if (Array.isArray(data.leases)) setBackendLeases(data.leases as Array<Record<string, unknown>>);
    if (data.convergence && typeof data.convergence === 'object') {
      setConvergence(data.convergence as Record<string, unknown>);
    }
    const nextCursor = Number(data.headSeq ?? data.head_seq ?? data.seq ?? data.nextSeq ?? data.next_seq ?? NaN);
    if (Number.isFinite(nextCursor) && nextCursor > lastSeq()) {
      setLastSeq(nextCursor);
    }
  };

  const refreshGraph = async () => {
    const res = await api.getGraphSnapshot();
    if (res.ok) {
      applyGraphPayload(res.data, false);
      setLastPollAt(
        new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false }),
      );
    }
  };

  const pollPeers = async (animateNew = true) => {
    const since = lastSeq();
    try {
      const res = await fetch(`/api/graph/peers/poll?since=${encodeURIComponent(String(since))}`);
      if (res.ok) {
        const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
        applyGraphPayload(data, animateNew);
        setPollStatus('live');
        setLastPollAt(
          new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false }),
        );
        return;
      }
      await refreshGraph();
      setPollStatus('fallback');
    } catch {
      setPollStatus('error');
    }
  };

  onMount(() => {
    void refreshGraph().then(() => void pollPeers(false));
    pollTimer = setInterval(() => {
      if (autoPoll()) void pollPeers(true);
    }, 10000);
  });

  onCleanup(() => {
    if (pollTimer) clearInterval(pollTimer);
    if (pulseClearTimer) clearTimeout(pulseClearTimer);
  });

  const handleDispatch = async (e?: Event) => {
    e?.preventDefault();
    const text = msgPayload().trim();
    if (!text || sendBusy()) return;
    const sender = fromPeer().trim() || 'coordinator';
    const recipient = broadcastAll() ? '@all' : toPeer().trim() || '@all';
    setSendBusy(true);
    const res = await api.sendPeerMessage(sender, recipient, text, maxHops());
    setSendBusy(false);
    if (res.ok) {
      const msg = isVi() ? `Đã gửi tin nhắn ${sender} → ${recipient}` : `Message sent (${sender} → ${recipient})`;
      setStatusMsg(msg);
      flashNotice(msg);
      triggerPulse(sender, recipient);
      setMsgPayload('');
      await refreshGraph();
      await pollPeers(false);
    } else {
      setStatusMsg(`Send error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleRegisterPeer = async (e?: Event) => {
    e?.preventDefault();
    if (!newPeerId().trim()) return;
    const paths = newPeerPaths()
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    const res = await api.registerPeer(newPeerId().trim(), newPeerRole(), paths);
    if (res.ok) {
      const msg = `Registered peer "${newPeerId().trim()}"`;
      setStatusMsg(msg);
      flashNotice(msg);
      setNewPeerId('');
      setNewPeerPaths('');
      await refreshGraph();
      await pollPeers(false);
    } else {
      setStatusMsg(`Register error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleTraverse = async (e?: Event) => {
    e?.preventDefault();
    const root = graphifyNode().trim();
    if (!root || traverseBusy()) return;
    setTraverseBusy(true);
    setSelectedEntityId(root);
    const dirParam = graphifyDir().toLowerCase() as 'both' | 'forward' | 'reverse';
    const res = await api.traverseGraphify(root, dirParam, graphifyDepth());
    setTraverseBusy(false);
    if (res.ok) {
      setGraphifyResult({
        ...res.data,
        _params: { root, direction: graphifyDir(), depth: graphifyDepth() },
      });
    } else {
      setGraphifyResult({
        error: res.error.code,
        message: res.error.message,
        _params: { root, direction: graphifyDir(), depth: graphifyDepth() },
      });
    }
  };

  // Code graph grouped entities
  const effectiveGraphifyEntities = createMemo<GraphifyEntity[]>(() => {
    const raw = graphifyNodes();
    if (raw.length > 0) return raw;
    return [
      { id: 'api:/api/capabilities', label: '/api/capabilities', kind: 'Artifact', path: '/api/capabilities' },
      { id: 'api:/api/chat/stop', label: '/api/chat/stop', kind: 'Artifact', path: '/api/chat/stop' },
      { id: 'api:/api/graph', label: '/api/graph', kind: 'Artifact', path: '/api/graph' },
      { id: 'api:/api/graph/send', label: '/api/graph/send', kind: 'Artifact', path: '/api/graph/send' },
      { id: 'api:/api/graph/traverse', label: '/api/graph/traverse', kind: 'Artifact', path: '/api/graph/traverse' },
      { id: 'api:/api/health', label: '/api/health', kind: 'Artifact', path: '/api/health' },
      { id: 'api:/api/memory', label: '/api/memory', kind: 'Artifact', path: '/api/memory' },
      { id: 'api:/api/router/decide', label: '/api/router/decide', kind: 'Artifact', path: '/api/router/decide' },
      { id: 'api:/api/router/state', label: '/api/router/state', kind: 'Artifact', path: '/api/router/state' },
      { id: 'crate:omnia-agent', label: 'omnia-agent', kind: 'CodeModule' },
      { id: 'crate:omnia-core', label: 'omnia-core', kind: 'CodeModule' },
      { id: 'crate:omnia-graph', label: 'omnia-graph', kind: 'CodeModule' },
      { id: 'crate:omnia-routing', label: 'omnia-routing', kind: 'CodeModule' },
      { id: 'crate:omnia-studio', label: 'omnia-studio', kind: 'CodeModule' },
    ];
  });

  const groupedEntities = createMemo(() => {
    const q = entityFilter().trim().toLowerCase();
    const groups = new Map<string, GraphifyEntity[]>();
    for (const node of effectiveGraphifyEntities()) {
      if (q) {
        const hay = `${node.id} ${node.label ?? ''} ${node.kind ?? ''} ${node.path ?? ''} ${node.summary ?? ''}`.toLowerCase();
        if (!hay.includes(q)) continue;
      }
      const kind = node.kind || 'Artifact';
      const arr = groups.get(kind) ?? [];
      arr.push(node);
      groups.set(kind, arr);
    }
    return Array.from(groups.entries())
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([kind, items]) => ({
        kind,
        count: items.length,
        items: items.sort((a, b) => a.id.localeCompare(b.id)),
      }));
  });

  const filteredEntityCount = createMemo(() =>
    groupedEntities().reduce((acc, g) => acc + g.count, 0),
  );

  const selectedEntity = createMemo<GraphifyEntity | null>(() => {
    const id = selectedEntityId() || graphifyNode();
    return (
      effectiveGraphifyEntities().find((n) => n.id === id) ?? {
        id: id || 'crate:omnia-agent',
        label: (id || 'crate:omnia-agent').replace(/^[^:]+:/, ''),
        kind: 'CodeModule',
      }
    );
  });

  const traversedEdges = createMemo<GraphifyEdgeRow[]>(() => {
    const r = graphifyResult();
    if (!r) return [];
    const list = (r.edges ?? r.relationships ?? r.matches ?? []) as Array<Record<string, unknown>>;
    if (!Array.isArray(list)) return [];
    return list.map((e) => ({
      from: String(e.from ?? e.source ?? ''),
      to: String(e.to ?? e.target ?? ''),
      relation: String(e.relation ?? e.kind ?? 'depends_on'),
      provenance: String(e.provenance ?? e.confidence ?? 'EXTRACTED').toUpperCase(),
      depth: typeof e.depth === 'number' ? e.depth : undefined,
      note: e.note ? String(e.note) : undefined,
      confidenceBps: typeof e.confidenceBps === 'number' ? e.confidenceBps : undefined,
    }));
  });

  const visitedEntities = createMemo<string[]>(() => {
    const r = graphifyResult();
    if (!r) return [];
    if (Array.isArray(r.visitedEntities)) {
      return (r.visitedEntities as Array<Record<string, unknown>>).map((x) => String(x.id ?? x));
    }
    if (Array.isArray(r.visited)) {
      return (r.visited as unknown[]).map(String);
    }
    const set = new Set<string>();
    for (const e of traversedEdges()) {
      if (e.from) set.add(e.from);
      if (e.to) set.add(e.to);
    }
    return Array.from(set);
  });

  const quarantinedEdges = createMemo<GraphifyEdgeRow[]>(() => {
    const r = graphifyResult();
    if (!r || !Array.isArray(r.quarantinedAmbiguous)) return [];
    return (r.quarantinedAmbiguous as Array<Record<string, unknown>>).map((e) => ({
      from: String(e.from ?? ''),
      to: String(e.to ?? ''),
      relation: String(e.relation ?? 'ambiguous'),
      provenance: 'AMBIGUOUS',
      note: e.note ? String(e.note) : undefined,
      confidenceBps: typeof e.confidenceBps === 'number' ? e.confidenceBps : undefined,
    }));
  });

  return (
    <div
      data-testid="swarm-workbench"
      class="h-full w-full flex flex-col min-w-0 min-h-0 overflow-hidden bg-[var(--bg)] text-[var(--text-1)]"
    >
      {/* PR#1 Canonical 52px Topbar */}
      <header class="topbar">
        <div class="flex items-center gap-3 min-w-0 flex-1">
          <button
            type="button"
            class="om-icon-btn md:hidden shrink-0"
            aria-label={isVi() ? 'Mở thanh bên' : 'Open sidebar'}
            title={isVi() ? 'Mở thanh bên' : 'Open sidebar'}
            onClick={() => setSidebarOpen(true)}
          >
            <PanelLeft class="w-4 h-4" />
          </button>

          <h1 class="topbar__title shrink-0">{isVi() ? 'Tác tử' : 'Agents'}</h1>

          <nav
            class="tabs border-b-0 self-stretch items-stretch ml-1"
            role="tablist"
            aria-label={isVi() ? 'Chế độ xem tác tử' : 'Agent views'}
          >
            <button
              type="button"
              role="tab"
              aria-selected={subTab() === 'mesh'}
              class="tab h-auto"
              onClick={() => setSubTab('mesh')}
            >
              <span>{isVi() ? 'Mạng peer' : 'Peer mesh'}</span>
              <span class="text-[12px] text-[var(--text-3)] tabular-nums">{nodes().length}</span>
            </button>

            <button
              type="button"
              role="tab"
              aria-selected={subTab() === 'code'}
              class="tab h-auto"
              onClick={() => setSubTab('code')}
            >
              <span>{isVi() ? 'Đồ thị mã' : 'Code graph'}</span>
              <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                {effectiveGraphifyEntities().length}
              </span>
            </button>

            <button
              type="button"
              role="tab"
              aria-selected={subTab() === 'lifecycle'}
              class="tab h-auto"
              onClick={() => setSubTab('lifecycle')}
            >
              <span>{isVi() ? 'Vòng đời' : 'Lifecycle'}</span>
            </button>
          </nav>
        </div>

        <div class="flex items-center gap-2 shrink-0">
          <span class="hidden lg:inline text-[12px] text-[var(--text-3)] whitespace-nowrap tabular-nums">
            {isVi()
              ? `Tự cập nhật mỗi 10 giây · Cập nhật lúc ${lastPollAt()}`
              : `Auto-refresh every 10 seconds · Updated at ${lastPollAt()}`}
          </span>

          <button
            type="button"
            data-testid="swarm-poll-toggle"
            aria-pressed={autoPoll()}
            onClick={() => setAutoPoll((v) => !v)}
            class="btn btn--ghost btn--sm hidden sm:inline-flex"
            title={autoPoll() ? 'Live polling active' : 'Polling paused'}
          >
            <Show when={autoPoll()} fallback={<Play class="w-3 h-3" />}>
              <Pause class="w-3 h-3 text-[var(--ok)]" />
            </Show>
            <span>{autoPoll() ? 'Live' : 'Paused'}</span>
          </button>

          <button
            type="button"
            data-testid="swarm-poll-now"
            onClick={() => void pollPeers(true)}
            class="btn btn--ghost btn--icon"
            aria-label={isVi() ? 'Làm mới tác tử' : 'Refresh agents'}
            title={isVi() ? 'Làm mới tác tử' : 'Refresh agents'}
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

      {/* TAB 1: PR#1 PEER MESH (`03_pr1_agents_mesh_dark.png`) */}
      <Show when={subTab() === 'mesh'}>
        <div class="flex-1 min-h-0 min-w-0 flex flex-col xl:flex-row overflow-y-auto xl:overflow-hidden">
          {/* LEFT STAGE: Toolbar (Graph | List + chips) + Canvas/SVG Stage or Table */}
          <section
            class="flex-1 min-w-0 min-h-0 flex flex-col"
            aria-label={isVi() ? 'Đồ thị mạng peer' : 'Peer mesh graph'}
          >
            {/* Stage Toolbar */}
            <div class="px-4 py-3 border-b border-[var(--line-1)] flex flex-wrap items-center justify-between gap-3 shrink-0">
              <div class="seg" role="group" aria-label={isVi() ? 'Kiểu hiển thị' : 'Display mode'}>
                <button
                  type="button"
                  class="seg__item"
                  aria-pressed={displayMode() === 'graph'}
                  onClick={() => setDisplayMode('graph')}
                >
                  {isVi() ? 'Đồ thị' : 'Graph'}
                </button>
                <button
                  type="button"
                  class="seg__item"
                  aria-pressed={displayMode() === 'list'}
                  onClick={() => setDisplayMode('list')}
                >
                  {isVi() ? 'Danh sách' : 'List'}
                </button>
              </div>

              <div data-testid="swarm-topology-badges" class="flex flex-wrap items-center gap-2">
                <span class="chip tabular-nums">
                  {topologyStats().peers} {isVi() ? 'peer' : topologyStats().peers === 1 ? 'peer' : 'peers'}
                </span>
                <span class="chip tabular-nums">
                  {topologyStats().duplexLinks}{' '}
                  {isVi()
                    ? 'liên kết hai chiều'
                    : topologyStats().duplexLinks === 1
                      ? 'duplex link'
                      : 'duplex links'}
                </span>
                <Show when={topologyStats().directedLinks > 0}>
                  <span class="chip tabular-nums">
                    {topologyStats().directedLinks}{' '}
                    {isVi() ? 'liên kết một chiều' : 'directed links'}
                  </span>
                </Show>
                <Show when={topologyStats().maxEpoch !== null}>
                  <span class="chip chip--mono">epoch {topologyStats().maxEpoch}</span>
                </Show>
                <Show when={convergence()?.converged !== undefined}>
                  <span class="chip chip--mono">converged:{String(convergence()?.converged)}</span>
                </Show>
              </div>
            </div>

            {/* Stage Content */}
            <Show
              when={nodes().length > 0}
              fallback={
                <div class="flex-1 min-h-[380px] flex flex-col items-center justify-center p-8 text-center gap-3">
                  <span class="empty__icon">
                    <Network class="w-5 h-5" />
                  </span>
                  <p class="text-[15px] font-semibold text-[var(--text-1)] m-0">
                    {isVi() ? 'Chưa có peer nào' : 'No peers yet'}
                  </p>
                  <p class="text-[13px] text-[var(--text-2)] max-w-[46ch] m-0">
                    {isVi()
                      ? 'Server chưa trả về peer nào trong mạng.'
                      : 'The server returned no peers in the mesh.'}
                  </p>
                </div>
              }
            >
              <Show
                when={displayMode() === 'graph'}
                fallback={
                  /* List Mode Table */
                  <div class="flex-1 min-h-0 overflow-auto p-4">
                    <div class="card table-wrap">
                      <table class="pr1-table">
                        <thead>
                          <tr>
                            <th scope="col">ID</th>
                            <th scope="col">{isVi() ? 'Nhãn' : 'Label'}</th>
                            <th scope="col">{isVi() ? 'Vai trò' : 'Role'}</th>
                            <th scope="col">{isVi() ? 'Trạng thái' : 'State'}</th>
                            <th scope="col" class="text-right tabular-nums">
                              {isVi() ? 'Nhận · Gửi' : 'In · Out'}
                            </th>
                            <th scope="col">{isVi() ? 'Peer hai chiều' : 'Duplex peers'}</th>
                            <th scope="col" class="text-right tabular-nums">
                              {isVi() ? 'Seq cuối' : 'Last seq'}
                            </th>
                          </tr>
                        </thead>
                        <tbody>
                          <For each={nodes()}>
                            {(node) => {
                              const isSel = () => selectedPeer()?.id === node.id;
                              const isActive = () =>
                                ['active', 'working'].includes((node.state || 'active').toLowerCase());
                              return (
                                <tr aria-selected={isSel()}>
                                  <td>
                                    <button
                                      type="button"
                                      aria-pressed={isSel()}
                                      onClick={() => setSelectedPeerId(node.id)}
                                      class="font-mono font-semibold text-[13px] rounded px-1 -mx-1 py-0.5 hover:bg-[var(--surface-4)] bg-transparent border-0 cursor-pointer"
                                      style={{
                                        color: isSel() ? 'var(--accent-text)' : 'var(--text-1)',
                                      }}
                                    >
                                      {node.id}
                                    </button>
                                  </td>
                                  <td>{node.label || '—'}</td>
                                  <td>{node.role}</td>
                                  <td>
                                    <span class={isActive() ? 'status status--ok' : 'status status--warn'}>
                                      <Show when={isActive()} fallback={<Clock class="w-3 h-3" />}>
                                        <CheckCircle2 class="w-3 h-3" />
                                      </Show>
                                      <span>{(node.state || 'ACTIVE').toUpperCase()}</span>
                                    </span>
                                  </td>
                                  <td class="text-right tabular-nums">
                                    {node.incomingCount ?? 0} · {node.outgoingCount ?? 0}
                                  </td>
                                  <td>
                                    <div class="flex flex-wrap gap-1 max-w-[320px]">
                                      <Show
                                        when={(node.duplexPeers ?? []).length > 0}
                                        fallback={<span class="text-[var(--text-3)]">—</span>}
                                      >
                                        <For each={node.duplexPeers ?? []}>
                                          {(p) => <span class="chip chip--mono">{p}</span>}
                                        </For>
                                      </Show>
                                    </div>
                                  </td>
                                  <td class="text-right font-mono tabular-nums">
                                    {node.lastSeq !== undefined ? `#${node.lastSeq}` : '—'}
                                  </td>
                                </tr>
                              );
                            }}
                          </For>
                        </tbody>
                      </table>
                    </div>
                  </div>
                }
              >
                {/* Graph Mode Interactive Stage */}
                <div class="flex-1 min-h-[380px] relative overflow-hidden bg-[var(--bg)] flex flex-col">
                  <svg
                    viewBox="0 0 680 350"
                    class="w-full flex-1 select-none"
                    role="img"
                    aria-label="Peer mesh graph"
                  >
                    <defs>
                      <pattern id="pr1-dot-grid" width="24" height="24" patternUnits="userSpaceOnUse">
                        <rect x="11" y="11" width="1.5" height="1.5" fill="var(--line-2)" />
                      </pattern>
                    </defs>
                    <rect width="680" height="350" fill="url(#pr1-dot-grid)" />

                    {/* Links */}
                    <For each={svgGraph().linkPairs}>
                      {(lnk) => {
                        const isHot = () => {
                          const sel = selectedPeer()?.id;
                          const p = activePulsePair();
                          const pulsed =
                            p &&
                            ((p.from === lnk.from && p.to === lnk.to) ||
                              (p.from === lnk.to && p.to === lnk.from));
                          return Boolean(pulsed || (sel && (lnk.from === sel || lnk.to === sel)));
                        };
                        return (
                          <line
                            x1={lnk.x1}
                            y1={lnk.y1}
                            x2={lnk.x2}
                            y2={lnk.y2}
                            stroke={isHot() ? 'var(--accent)' : 'var(--line-3)'}
                            stroke-width={isHot() ? '1.8' : '1.2'}
                          />
                        );
                      }}
                    </For>

                    {/* Nodes */}
                    <For each={svgGraph().positioned}>
                      {(item) => {
                        const isSel = () => selectedPeer()?.id === item.node.id;
                        const isActive = () =>
                          ['active', 'working'].includes((item.node.state || 'active').toLowerCase());
                        return (
                          <g
                            transform={`translate(${item.x}, ${item.y})`}
                            class="cursor-pointer"
                            onClick={() => {
                              setSelectedPeerId(item.node.id);
                              if (fromPeer() !== item.node.id) setToPeer(item.node.id);
                            }}
                          >
                            <Show when={isSel()}>
                              <circle r="28" fill="var(--accent-soft)" />
                            </Show>
                            <circle
                              r="22"
                              fill="var(--surface-2)"
                              stroke={
                                item.isConflict
                                  ? 'var(--danger)'
                                  : isSel()
                                    ? 'var(--accent)'
                                    : 'var(--line-3)'
                              }
                              stroke-width={isSel() ? '2' : '1.5'}
                              stroke-dasharray={isActive() ? undefined : '4 3'}
                            />
                            <text
                              y="1"
                              text-anchor="middle"
                              dominant-baseline="middle"
                              fill={isActive() ? 'var(--text-1)' : 'var(--text-3)'}
                              font-size="12"
                              font-family="var(--font-mono)"
                              font-weight="600"
                            >
                              {nodeCode(item.node)}
                            </text>
                            <text
                              y="38"
                              text-anchor="middle"
                              fill="var(--text-1)"
                              font-size="12"
                              font-weight="600"
                            >
                              {item.node.label || item.node.id}
                            </text>
                            <text
                              y="52"
                              text-anchor="middle"
                              fill="var(--text-3)"
                              font-size="11.5"
                            >
                              {item.node.role}
                            </text>
                          </g>
                        );
                      }}
                    </For>
                  </svg>

                  {/* Legend at bottom-left */}
                  <div class="absolute left-4 bottom-4 px-3 py-2 rounded-[6px] bg-[var(--surface-2)] border border-[var(--line-1)] flex flex-wrap gap-x-4 gap-y-1 text-[12px] text-[var(--text-2)]">
                    <span class="inline-flex items-center gap-1.5">
                      <span class="inline-block w-2 h-2 rounded-[2px] bg-[var(--line-3)]" />
                      <span>{isVi() ? 'Liên kết hai chiều' : 'Duplex link'}</span>
                    </span>
                    <span class="inline-flex items-center gap-1.5">
                      <span class="inline-block w-2 h-2 rounded-[2px] bg-[var(--accent)]" />
                      <span>{isVi() ? 'Liên kết của peer đang chọn' : 'Links of the selected peer'}</span>
                    </span>
                    <span class="inline-flex items-center gap-1.5">
                      <span class="inline-block w-2 h-2 rounded-full bg-[var(--accent)]" />
                      <span>{isVi() ? 'Tin nhắn mới' : 'New message'}</span>
                    </span>
                  </div>
                </div>

                {/* Selectable Peer Strip at bottom of stage */}
                <div
                  class="px-4 py-3 border-t border-[var(--line-1)] flex flex-wrap gap-2 shrink-0"
                  role="group"
                  aria-label={isVi() ? 'Chọn peer' : 'Select a peer'}
                >
                  <For each={nodes()}>
                    {(node) => {
                      const isSel = () => selectedPeer()?.id === node.id;
                      const isActive = () =>
                        ['active', 'working'].includes((node.state || 'active').toLowerCase());
                      return (
                        <button
                          type="button"
                          aria-pressed={isSel()}
                          onClick={() => setSelectedPeerId(node.id)}
                          class="btn btn--sm"
                          style={{
                            'border-color': isSel() ? 'var(--accent)' : undefined,
                            background: isSel() ? 'var(--accent-soft)' : undefined,
                          }}
                        >
                          <span class={isActive() ? 'dot dot--ok' : 'dot dot--warn'} />
                          <span>{node.label || node.id}</span>
                        </button>
                      );
                    }}
                  </For>
                </div>
              </Show>
            </Show>
          </section>

          {/* RIGHT 360px PANEL: Peer Details + Send a Message + Message Log + Register Peer */}
          <aside
            class="panel w-full xl:w-[360px] shrink-0 xl:overflow-y-auto border-t xl:border-t-0 xl:border-l border-[var(--line-1)]"
            aria-label={isVi() ? 'Chi tiết peer' : 'Peer details'}
          >
            {/* 1. Selected Peer Details + Disjoint Ownership Monitor */}
            <div data-testid="swarm-lease-conflict-monitor" class="panel__section">
              <Show
                when={selectedPeer()}
                fallback={
                  <p class="text-[13px] text-[var(--text-3)] m-0">
                    {isVi() ? 'Chọn một peer để xem chi tiết.' : 'Select a peer to see its details.'}
                  </p>
                }
              >
                {(peer) => {
                  const isActive = () =>
                    ['active', 'working'].includes((peer().state || 'active').toLowerCase());
                  const paths = () => peer().disjointPaths ?? peer().disjoint_paths ?? [];
                  return (
                    <div class="space-y-3">
                      <div class="flex items-center justify-between gap-2">
                        <div class="flex items-center gap-2.5 min-w-0">
                          <span class="w-8 h-8 rounded-full bg-[var(--accent-soft)] text-[var(--accent-text)] font-mono text-[12px] font-semibold grid place-items-center shrink-0">
                            {nodeCode(peer())}
                          </span>
                          <div class="min-w-0">
                            <h2 class="text-[14px] font-semibold text-[var(--text-1)] truncate m-0">
                              {peer().label || peer().id}
                            </h2>
                            <span class="text-[12px] font-mono text-[var(--text-3)] block truncate">
                              {peer().id}
                            </span>
                          </div>
                        </div>
                        <span class={isActive() ? 'status status--ok' : 'status status--warn'}>
                          <Show when={isActive()} fallback={<Clock class="w-3 h-3" />}>
                            <CheckCircle2 class="w-3 h-3" />
                          </Show>
                          <span>{(peer().state || 'ACTIVE').toUpperCase()}</span>
                        </span>
                      </div>

                      <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-[13px]">
                        <dt class="text-[var(--text-3)]">{isVi() ? 'Vai trò' : 'Role'}</dt>
                        <dd class="text-[var(--text-1)] m-0">{peer().role}</dd>
                        <dt class="text-[var(--text-3)]">Epoch · max hops</dt>
                        <dd class="tabular-nums text-[var(--text-1)] m-0">
                          {peer().epoch ?? 1} · {peer().maxHops ?? maxHops()}
                        </dd>
                        <dt class="text-[var(--text-3)]">{isVi() ? 'Nhận · Gửi' : 'In · Out'}</dt>
                        <dd class="tabular-nums text-[var(--text-1)] m-0">
                          {peer().incomingCount ?? 0} · {peer().outgoingCount ?? 0}
                        </dd>
                        <dt class="text-[var(--text-3)]">{isVi() ? 'Seq cuối' : 'Last seq'}</dt>
                        <dd class="font-mono tabular-nums text-[var(--text-1)] m-0">
                          {peer().lastSeq !== undefined ? `#${peer().lastSeq}` : '—'}
                        </dd>
                      </dl>

                      <div class="space-y-1.5">
                        <div class="flex items-center justify-between text-[12px]">
                          <span class="font-semibold text-[var(--text-3)]">
                            {isVi() ? 'Phạm vi ghi riêng' : 'Exclusive write scope'}
                          </span>
                          <span
                            class="font-mono text-[11.5px] inline-flex items-center gap-1"
                            style={{
                              color:
                                disjointConflicts().length === 0 ? 'var(--ok)' : 'var(--danger)',
                            }}
                          >
                            <ShieldCheck class="w-3.5 h-3.5" />
                            <span>
                              {disjointConflicts().length === 0
                                ? '0 conflicts'
                                : `${disjointConflicts().length} conflict(s)`}
                            </span>
                          </span>
                        </div>
                        <div class="flex flex-wrap gap-1.5">
                          <Show
                            when={paths().length > 0}
                            fallback={
                              <span class="text-[12.5px] text-[var(--text-3)]">
                                {isVi() ? 'Không có' : 'None'}
                              </span>
                            }
                          >
                            <For each={paths()}>
                              {(p) => (
                                <span class="chip chip--mono">{maskText(p, privacyMask())}</span>
                              )}
                            </For>
                          </Show>
                        </div>
                      </div>

                      <Show when={disjointConflicts().length > 0}>
                        <div class="banner banner--danger">
                          <AlertTriangle class="w-4 h-4 text-[var(--danger)] shrink-0 mt-0.5" />
                          <div class="text-[12px] font-mono space-y-1">
                            <For each={disjointConflicts()}>
                              {(cf) => (
                                <div>
                                  {cf.peerA} ({cf.pathA}) vs {cf.peerB} ({cf.pathB}) · {cf.reason}
                                </div>
                              )}
                            </For>
                          </div>
                        </div>
                      </Show>

                      <Show when={backendLeases().length > 0}>
                        <div class="flex flex-wrap gap-1.5 pt-1">
                          <For each={backendLeases()}>
                            {(ls) => (
                              <span class="chip chip--mono">
                                lease:{String(ls.resource ?? ls.id ?? 'lock')}→
                                {String(ls.owner ?? ls.peer ?? 'peer')}
                              </span>
                            )}
                          </For>
                        </div>
                      </Show>
                    </div>
                  );
                }}
              </Show>
            </div>

            {/* 2. PR#1 Send a Message Form (`03_pr1_agents_mesh_dark.png`) */}
            <form class="panel__section" onSubmit={(e) => void handleDispatch(e)} novalidate>
              <h2 class="text-[14px] font-semibold text-[var(--text-1)] m-0">
                {isVi() ? 'Gửi tin nhắn' : 'Send a message'}
              </h2>

              <div class="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-end gap-2">
                <div class="flex flex-col gap-1.5 min-w-0">
                  <label class="text-[13px] font-medium text-[var(--text-1)]" for="pr1-agents-from">
                    {isVi() ? 'Từ' : 'From'}
                  </label>
                  <select
                    id="pr1-agents-from"
                    value={fromPeer()}
                    onChange={(e) => setFromPeer(e.currentTarget.value)}
                    class="select"
                  >
                    <Show when={nodes().length === 0}>
                      <option value=""></option>
                    </Show>
                    <For each={nodes()}>
                      {(n) => (
                        <option value={n.id}>
                          {n.label ? `${n.label} · ${n.id}` : n.id}
                        </option>
                      )}
                    </For>
                  </select>
                </div>

                <span class="h-8 grid place-items-center text-[var(--text-3)]">
                  <ArrowRight class="w-3.5 h-3.5" />
                </span>

                <div class="flex flex-col gap-1.5 min-w-0">
                  <label class="text-[13px] font-medium text-[var(--text-1)]" for="pr1-agents-to">
                    {isVi() ? 'Tới' : 'To'}
                  </label>
                  <select
                    id="pr1-agents-to"
                    value={broadcastAll() ? '@all' : toPeer()}
                    disabled={broadcastAll()}
                    onChange={(e) => setToPeer(e.currentTarget.value)}
                    class="select"
                  >
                    <For each={nodes()}>
                      {(n) => (
                        <option value={n.id}>
                          {n.label ? `${n.label} · ${n.id}` : n.id}
                        </option>
                      )}
                    </For>
                    <option value="@all">{isVi() ? 'Tất cả (@all)' : 'Everyone (@all)'}</option>
                  </select>
                </div>
              </div>

              <div class="flex flex-col gap-1.5">
                <label class="text-[13px] font-medium text-[var(--text-1)]" for="pr1-agents-msg">
                  {isVi() ? 'Nội dung' : 'Message'}
                </label>
                <textarea
                  id="pr1-agents-msg"
                  rows={3}
                  value={msgPayload()}
                  onInput={(e) => setMsgPayload(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.isComposing || e.keyCode === 229) return;
                    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
                      e.preventDefault();
                      void handleDispatch();
                    }
                  }}
                  placeholder={
                    isVi()
                      ? 'Ví dụ: xác nhận lại hợp đồng /api/router/decide'
                      : 'Example: re-confirm the /api/router/decide contract'
                  }
                  class="textarea"
                />
              </div>

              <label class="inline-flex items-center gap-2 text-[13px] text-[var(--text-1)] cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={broadcastAll()}
                  onChange={(e) => {
                    setBroadcastAll(e.currentTarget.checked);
                    if (e.currentTarget.checked) setToPeer('@all');
                  }}
                  class="w-4 h-4 accent-[var(--accent)]"
                />
                <span>{isVi() ? 'Gửi tới tất cả' : 'Send to everyone'}</span>
              </label>

              <Show when={statusMsg()}>
                <div class="text-[12px] text-[var(--text-2)]">{statusMsg()}</div>
              </Show>

              <div class="flex items-center justify-between gap-2">
                <span class="text-[12px] text-[var(--text-3)]">
                  {isVi()
                    ? 'Ghi vào nhật ký của server · Ctrl+Enter'
                    : 'Written to the server log · Ctrl+Enter'}
                </span>
                <button
                  type="submit"
                  disabled={sendBusy()}
                  class="btn btn--primary btn--sm"
                >
                  <Send class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Gửi' : 'Send'}</span>
                </button>
              </div>
            </form>

            {/* 3. PR#1 Message Log Section (`03_pr1_agents_mesh_dark.png`) */}
            <section data-testid="swarm-live-messages" class="panel__section border-b-0">
              <div class="flex items-center justify-between gap-2">
                <h2 class="text-[14px] font-semibold text-[var(--text-1)] m-0">
                  {isVi() ? 'Nhật ký tin nhắn' : 'Message log'}
                </h2>
                <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                  {liveMessages().length}
                </span>
              </div>

              <Show
                when={liveMessages().length > 0}
                fallback={
                  <p class="text-[13px] text-[var(--text-3)] m-0">
                    {isVi() ? 'Chưa có tin nhắn nào.' : 'No messages yet.'}
                  </p>
                }
              >
                <ol class="flex flex-col gap-3 m-0 p-0 list-none">
                  <For each={[...liveMessages()].reverse().slice(0, 25)}>
                    {(m) => (
                      <li class="flex flex-col gap-1.5 pb-3 border-b border-[var(--line-1)] last:border-b-0">
                        <div class="flex items-center justify-between gap-2 text-[12px]">
                          <span class="font-mono text-[var(--text-1)] break-all">
                            <span class="text-[var(--text-3)]">#{m.seq}</span> {m.from} → {m.to}
                          </span>
                          <span class="text-[var(--text-3)] tabular-nums shrink-0">
                            {new Date(m.timestampMs ?? Date.now()).toLocaleTimeString([], {
                              hour: '2-digit',
                              minute: '2-digit',
                              second: '2-digit',
                              hour12: false,
                            })}
                          </span>
                        </div>
                        <p class="text-[13px] text-[var(--text-1)] whitespace-pre-wrap break-words m-0">
                          {maskText(m.payload, privacyMask())}
                        </p>
                        <div class="flex flex-wrap gap-1.5">
                          <span class="status status--ok">
                            <CheckCircle2 class="w-3 h-3" />
                            <span>{m.provenance || 'EXTRACTED'}</span>
                          </span>
                          <span class="chip chip--mono tabular-nums">
                            hop {m.hop ?? 1}/{m.maxHops ?? maxHops()}
                          </span>
                        </div>
                      </li>
                    )}
                  </For>
                </ol>
              </Show>
            </section>

            {/* 4. Register Peer Disclosure */}
            <details class="disclosure border-t border-[var(--line-1)]">
              <summary>
                <Plus class="w-3.5 h-3.5 text-[var(--text-3)]" />
                <span>{isVi() ? 'Đăng ký peer mới' : 'Register peer (/api/graph/peers)'}</span>
              </summary>
              <form class="disclosure__body" onSubmit={(e) => void handleRegisterPeer(e)}>
                <div class="grid grid-cols-2 gap-2">
                  <input
                    type="text"
                    placeholder="Peer ID"
                    value={newPeerId()}
                    onInput={(e) => setNewPeerId(e.currentTarget.value)}
                    class="input font-mono"
                  />
                  <select
                    aria-label="Peer Role"
                    value={newPeerRole()}
                    onChange={(e) => setNewPeerRole(e.currentTarget.value)}
                    class="select"
                  >
                    <option value="worker">worker</option>
                    <option value="specialist">specialist</option>
                    <option value="verifier">verifier</option>
                    <option value="coordinator">coordinator</option>
                  </select>
                </div>
                <input
                  type="text"
                  placeholder="disjoint_paths (comma-separated)"
                  value={newPeerPaths()}
                  onInput={(e) => setNewPeerPaths(e.currentTarget.value)}
                  class="input font-mono"
                />
                <button type="submit" class="btn btn--sm self-end">
                  <Plus class="w-3.5 h-3.5" />
                  <span>{isVi() ? 'Thêm peer' : 'Add Peer'}</span>
                </button>
              </form>
            </details>
          </aside>
        </div>
      </Show>

      {/* TAB 2: PR#1 CODE GRAPH (`04_pr1_agents_code_dark.png`) */}
      <Show when={subTab() === 'code'}>
        <div class="flex-1 min-h-0 min-w-0 flex flex-col xl:flex-row overflow-y-auto xl:overflow-hidden">
          {/* LEFT 300px ENTITY SIDEBAR */}
          <aside
            class="w-full xl:w-[300px] shrink-0 bg-[var(--surface-1)] border-b xl:border-b-0 xl:border-r border-[var(--line-1)] flex flex-col max-h-[280px] xl:max-h-none min-h-0"
            aria-label={isVi() ? 'Thực thể' : 'Entities'}
          >
            <div class="p-3 flex flex-col gap-1.5 shrink-0">
              <div class="relative flex items-center">
                <Search class="w-3.5 h-3.5 text-[var(--text-3)] absolute left-2.5 pointer-events-none" />
                <input
                  type="search"
                  value={entityFilter()}
                  onInput={(e) => setEntityFilter(e.currentTarget.value)}
                  placeholder={isVi() ? 'Lọc thực thể' : 'Filter entities'}
                  aria-label={isVi() ? 'Lọc thực thể' : 'Filter entities'}
                  class="input pl-8"
                />
              </div>
              <span class="text-[12px] text-[var(--text-3)] tabular-nums">
                {filteredEntityCount()} / {effectiveGraphifyEntities().length}{' '}
                {isVi() ? 'thực thể' : 'entities'}
              </span>
            </div>

            <div class="flex-1 min-h-0 overflow-y-auto px-2 pb-3 space-y-2">
              <For each={groupedEntities()}>
                {(group) => (
                  <section class="flex flex-col gap-0.5" aria-label={group.kind}>
                    <div class="px-2 pt-2 pb-0.5 flex items-center justify-between">
                      <h3 class="text-[12px] font-semibold font-mono text-[var(--text-3)] m-0">
                        {group.kind}
                      </h3>
                      <span class="text-[12px] text-[var(--text-3)] tabular-nums">{group.count}</span>
                    </div>
                    <For each={group.items}>
                      {(node) => {
                        const isOn = () => (selectedEntityId() || graphifyNode()) === node.id;
                        return (
                          <button
                            type="button"
                            aria-pressed={isOn()}
                            onClick={() => {
                              setSelectedEntityId(node.id);
                              setGraphifyNode(node.id);
                            }}
                            class="w-full min-h-[44px] px-2 py-1.5 rounded-[4px] border-0 text-left flex flex-col items-start justify-center gap-0.5 cursor-pointer transition-colors"
                            style={{
                              background: isOn() ? 'var(--accent-soft)' : 'transparent',
                              'box-shadow': isOn() ? 'inset 2px 0 0 var(--accent)' : 'none',
                            }}
                          >
                            <span class="font-mono text-[13px] font-semibold text-[var(--text-1)] truncate max-w-full">
                              {node.id}
                            </span>
                            <span class="text-[12px] text-[var(--text-3)] truncate max-w-full">
                              {node.path || node.label || ''}
                            </span>
                          </button>
                        );
                      }}
                    </For>
                  </section>
                )}
              </For>
            </div>
          </aside>

          {/* RIGHT TRAVERSAL RESULTS PANE */}
          <section
            class="flex-1 min-w-0 min-h-0 flex flex-col xl:overflow-y-auto"
            aria-label={isVi() ? 'Kết quả duyệt' : 'Traversal results'}
          >
            {/* Traverse Form Toolbar */}
            <form
              class="px-6 py-4 border-b border-[var(--line-1)] flex flex-wrap items-end gap-3 shrink-0"
              onSubmit={(e) => void handleTraverse(e)}
              novalidate
            >
              <div class="flex flex-col gap-1.5 w-[240px] max-w-full">
                <label class="text-[13px] font-medium text-[var(--text-1)]" for="pr1-code-root">
                  {isVi() ? 'Gốc' : 'Root'}
                </label>
                <select
                  id="pr1-code-root"
                  value={graphifyNode()}
                  onChange={(e) => {
                    setGraphifyNode(e.currentTarget.value);
                    setSelectedEntityId(e.currentTarget.value);
                  }}
                  class="select"
                >
                  <For each={effectiveGraphifyEntities()}>
                    {(node) => <option value={node.id}>{node.id}</option>}
                  </For>
                </select>
              </div>

              <div class="flex flex-col gap-1.5">
                <span class="text-[13px] font-medium text-[var(--text-1)]">
                  {isVi() ? 'Hướng' : 'Direction'}
                </span>
                <div class="seg" role="radiogroup" aria-label={isVi() ? 'Hướng' : 'Direction'}>
                  {(['Both', 'Forward', 'Reverse'] as const).map((dir) => (
                    <button
                      type="button"
                      role="radio"
                      aria-checked={graphifyDir() === dir}
                      class="seg__item"
                      onClick={() => setGraphifyDir(dir)}
                    >
                      {dir === 'Both'
                        ? isVi()
                          ? 'Cả hai'
                          : 'Both'
                        : dir === 'Forward'
                          ? isVi()
                            ? 'Xuôi'
                            : 'Forward'
                          : isVi()
                            ? 'Ngược'
                            : 'Reverse'}
                    </button>
                  ))}
                </div>
              </div>

              <div class="flex flex-col gap-1.5 w-[112px]">
                <label class="text-[13px] font-medium text-[var(--text-1)]" for="pr1-code-depth">
                  {isVi() ? 'Độ sâu (1–8)' : 'Depth (1–8)'}
                </label>
                <input
                  id="pr1-code-depth"
                  type="number"
                  min={1}
                  max={8}
                  step={1}
                  value={graphifyDepth()}
                  onInput={(e) =>
                    setGraphifyDepth(Math.max(1, Math.min(8, Math.trunc(Number(e.currentTarget.value) || 3))))
                  }
                  class="input tabular-nums"
                />
              </div>

              <button type="submit" disabled={traverseBusy()} class="btn btn--primary">
                <Play class="w-3.5 h-3.5" />
                <span>{isVi() ? 'Duyệt' : 'Traverse'}</span>
              </button>
            </form>

            {/* Results Body */}
            <div class="flex-1 px-6 py-5 space-y-4">
              {/* Entity details card (`04_pr1_agents_code_dark.png`) */}
              <Show when={selectedEntity()}>
                {(ent) => (
                  <div class="card">
                    <div class="card__header min-h-[40px]">
                      <h2 class="card__title">{isVi() ? 'Chi tiết thực thể' : 'Entity details'}</h2>
                      <span class="chip">{ent().kind || 'CodeModule'}</span>
                    </div>
                    <div class="card__body">
                      <dl class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-[13px]">
                        <dt class="text-[var(--text-3)]">ID</dt>
                        <dd class="font-mono text-[var(--text-1)] m-0">{ent().id}</dd>
                        <dt class="text-[var(--text-3)]">{isVi() ? 'Nhãn' : 'Label'}</dt>
                        <dd class="text-[var(--text-1)] m-0">{ent().label || '—'}</dd>
                        <dt class="text-[var(--text-3)]">{isVi() ? 'Đường dẫn' : 'Path'}</dt>
                        <dd class="font-mono text-[12px] text-[var(--text-1)] m-0">{ent().path || '—'}</dd>
                        <dt class="text-[var(--text-3)]">{isVi() ? 'Tóm tắt' : 'Summary'}</dt>
                        <dd class="text-[var(--text-1)] m-0">{ent().summary || '—'}</dd>
                      </dl>
                    </div>
                  </div>
                )}
              </Show>

              {/* Idle state vs Traversed Edges Table */}
              <Show
                when={graphifyResult() !== null}
                fallback={
                  <div class="py-12 px-6 flex flex-col items-center text-center gap-3">
                    <span class="empty__icon">
                      <GitGraph class="w-5 h-5" />
                    </span>
                    <p class="text-[15px] font-semibold text-[var(--text-1)] m-0">
                      {isVi() ? 'Chưa duyệt' : 'Not traversed yet'}
                    </p>
                    <p class="text-[13px] text-[var(--text-2)] max-w-[46ch] m-0">
                      {isVi()
                        ? 'Chọn gốc, hướng và độ sâu rồi nhấn Duyệt để xem các cạnh liên quan.'
                        : 'Pick a root, a direction and a depth, then press Traverse to see the related edges.'}
                    </p>
                  </div>
                }
              >
                <div class="space-y-4">
                  <div class="flex flex-wrap items-baseline gap-2">
                    <span class="font-semibold tabular-nums text-[14px] text-[var(--text-1)]">
                      {visitedEntities().length} {isVi() ? 'thực thể' : 'entities'} · {traversedEdges().length}{' '}
                      {isVi() ? 'cạnh' : 'edges'}
                    </span>
                    <span class="text-[13px] text-[var(--text-3)]">
                      {isVi() ? 'từ' : 'from'} {graphifyNode()} · {graphifyDir().toLowerCase()} ·{' '}
                      {isVi() ? 'độ sâu' : 'depth'} {graphifyDepth()}
                    </span>
                  </div>

                  <Show when={visitedEntities().length > 0}>
                    <div class="space-y-1.5">
                      <h3 class="text-[12px] font-semibold text-[var(--text-3)] m-0">
                        {isVi() ? 'Thực thể đã duyệt' : 'Visited entities'}
                      </h3>
                      <div class="flex flex-wrap gap-1.5">
                        <For each={visitedEntities()}>
                          {(vid) => (
                            <button
                              type="button"
                              onClick={() => {
                                setGraphifyNode(vid);
                                setSelectedEntityId(vid);
                                void handleTraverse();
                              }}
                              class={
                                vid === graphifyNode()
                                  ? 'chip chip--mono chip--accent cursor-pointer'
                                  : 'chip chip--mono cursor-pointer hover:border-[var(--line-3)]'
                              }
                            >
                              {vid}
                            </button>
                          )}
                        </For>
                      </div>
                    </div>
                  </Show>

                  <div class="card table-wrap">
                    <table class="pr1-table">
                      <thead>
                        <tr>
                          <th scope="col">{isVi() ? 'Từ' : 'From'}</th>
                          <th scope="col">{isVi() ? 'Tới' : 'To'}</th>
                          <th scope="col">{isVi() ? 'Quan hệ' : 'Relation'}</th>
                          <th scope="col">{isVi() ? 'Nguồn gốc' : 'Provenance'}</th>
                          <th scope="col" class="text-right tabular-nums">
                            {isVi() ? 'Độ sâu' : 'Depth'}
                          </th>
                          <th scope="col">{isVi() ? 'Ghi chú' : 'Note'}</th>
                        </tr>
                      </thead>
                      <tbody>
                        <Show
                          when={traversedEdges().length > 0}
                          fallback={
                            <tr>
                              <td colspan="6" class="text-[var(--text-3)]">
                                {isVi()
                                  ? 'Thực thể này không có cạnh nào trong phạm vi đã chọn.'
                                  : 'This entity has no edges within the selected range.'}
                              </td>
                            </tr>
                          }
                        >
                          <For each={traversedEdges()}>
                            {(edge) => (
                              <tr>
                                <td class="font-mono text-[12.5px]">{edge.from}</td>
                                <td class="font-mono text-[12.5px]">{edge.to}</td>
                                <td class="text-[var(--text-2)]">{edge.relation}</td>
                                <td>
                                  <span
                                    class={
                                      edge.provenance === 'EXTRACTED'
                                        ? 'status status--ok'
                                        : edge.provenance === 'AMBIGUOUS'
                                          ? 'status status--warn'
                                          : 'status status--info'
                                    }
                                  >
                                    <Show
                                      when={edge.provenance === 'EXTRACTED'}
                                      fallback={<Info class="w-3 h-3" />}
                                    >
                                      <CheckCircle2 class="w-3 h-3" />
                                    </Show>
                                    <span>{edge.provenance}</span>
                                  </span>
                                </td>
                                <td class="text-right tabular-nums">{edge.depth ?? '—'}</td>
                                <td class="text-[12px] text-[var(--text-3)] max-w-[360px] break-words">
                                  {edge.note || '—'}
                                </td>
                              </tr>
                            )}
                          </For>
                        </Show>
                      </tbody>
                    </table>
                  </div>

                  <Show when={quarantinedEdges().length > 0}>
                    <div class="banner banner--warn">
                      <AlertTriangle class="w-4 h-4 text-[var(--warn)] shrink-0 mt-0.5" />
                      <div class="space-y-1 text-[12.5px]">
                        <div class="font-semibold text-[var(--text-1)]">
                          {quarantinedEdges().length}{' '}
                          {isVi()
                            ? 'cạnh mơ hồ đã bị cách ly'
                            : 'ambiguous edge(s) quarantined'}
                        </div>
                        <For each={quarantinedEdges()}>
                          {(qe) => (
                            <div>
                              <span class="font-mono">
                                {qe.from} → {qe.to}
                              </span>{' '}
                              — {qe.note || qe.relation}
                            </div>
                          )}
                        </For>
                      </div>
                    </div>
                  </Show>
                </div>
              </Show>
            </div>
          </section>
        </div>
      </Show>

      {/* TAB 3: EMBEDDED MISSION LIFECYCLE */}
      <Show when={subTab() === 'lifecycle'}>
        <div class="flex-1 min-h-0 min-w-0 overflow-hidden">
          <MissionLifecycleView embedded />
        </div>
      </Show>
    </div>
  );
}
