import { For, Show, createMemo, createSignal } from 'solid-js';
import { Check, ChevronDown, ChevronRight, Copy } from 'lucide-solid';

export interface StructuredPayloadViewProps {
  data: unknown;
  title?: string;
  emptyText?: string;
  maxRows?: number;
  compact?: boolean;
  class?: string;
}

function formatCell(value: unknown): string {
  if (value === null || value === undefined) return '—';
  if (typeof value === 'boolean') return value ? 'true' : 'false';
  if (typeof value === 'number') return Number.isFinite(value) ? String(value) : '—';
  if (typeof value === 'string') return value.length > 160 ? `${value.slice(0, 157)}…` : value;
  if (Array.isArray(value)) return `${value.length} items`;
  if (typeof value === 'object') {
    const keys = Object.keys(value as Record<string, unknown>);
    return `{ ${keys.slice(0, 3).join(', ')}${keys.length > 3 ? ', …' : ''} }`;
  }
  return String(value);
}

export function StructuredPayloadView(props: StructuredPayloadViewProps) {
  const [rawOpen, setRawOpen] = createSignal(false);
  const [copied, setCopied] = createSignal(false);

  const normalized = createMemo(() => {
    const d = props.data;
    if (d === null || d === undefined) return { kind: 'empty' as const };
    if (typeof d === 'string' || typeof d === 'number' || typeof d === 'boolean') {
      return { kind: 'scalar' as const, value: String(d) };
    }
    if (Array.isArray(d)) {
      if (d.length === 0) return { kind: 'empty' as const };
      const limit = props.maxRows ?? 40;
      const sample = d.slice(0, limit);
      const allObjects = sample.every((item) => item && typeof item === 'object' && !Array.isArray(item));
      if (allObjects) {
        const colSet = new Set<string>();
        for (const row of sample as Record<string, unknown>[]) {
          for (const k of Object.keys(row)) {
            if (colSet.size < 8) colSet.add(k);
          }
        }
        return {
          kind: 'table' as const,
          columns: Array.from(colSet),
          rows: sample as Record<string, unknown>[],
          total: d.length,
        };
      }
      return { kind: 'list' as const, items: sample, total: d.length };
    }
    if (typeof d === 'object') {
      const entries = Object.entries(d as Record<string, unknown>);
      if (entries.length === 0) return { kind: 'empty' as const };
      return { kind: 'kv' as const, entries: entries.slice(0, props.maxRows ?? 50), total: entries.length };
    }
    return { kind: 'scalar' as const, value: String(d) };
  });

  const copyJson = async () => {
    try {
      await navigator.clipboard.writeText(JSON.stringify(props.data, null, 2));
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // clipboard unavailable
    }
  };

  return (
    <div class={`text-[13px] ${props.class ?? ''}`}>
      <Show when={props.title}>
        <div class="flex items-center justify-between pb-2 mb-2 border-b border-[var(--border-hairline)]">
          <span class="font-medium text-[var(--ink-primary)]">{props.title}</span>
          <div class="flex items-center gap-1">
            <button type="button" onClick={() => void copyJson()} class="om-btn-ghost h-6 px-2 text-[11.5px]">
              <Show when={copied()} fallback={<Copy class="w-3 h-3" />}>
                <Check class="w-3 h-3 text-[var(--status-ok)]" />
              </Show>
              <span>{copied() ? 'Copied' : 'Copy'}</span>
            </button>
          </div>
        </div>
      </Show>

      <Show when={normalized().kind === 'empty'}>
        <div class="py-3 text-[12.5px] text-[var(--ink-muted)]">{props.emptyText ?? 'No data available.'}</div>
      </Show>

      <Show when={normalized().kind === 'scalar'}>
        <div class="py-1 text-[var(--ink-primary)] font-mono text-[12.5px] break-all">
          {(normalized() as { kind: 'scalar'; value: string }).value}
        </div>
      </Show>

      <Show when={normalized().kind === 'kv'}>
        <div class="divide-y divide-[var(--border-hairline)]">
          <For each={(normalized() as { kind: 'kv'; entries: [string, unknown][] }).entries}>
            {([k, v]) => (
              <div class={`flex items-start justify-between gap-4 ${props.compact ? 'py-1.5' : 'py-2'}`}>
                <span class="text-[var(--ink-secondary)] shrink-0 font-mono text-[12px]">{k}</span>
                <span class="text-[var(--ink-primary)] text-right break-words tabular-nums text-[12.5px]">
                  {formatCell(v)}
                </span>
              </div>
            )}
          </For>
        </div>
      </Show>

      <Show when={normalized().kind === 'list'}>
        <ul class="divide-y divide-[var(--border-hairline)]">
          <For each={(normalized() as { kind: 'list'; items: unknown[] }).items}>
            {(item) => (
              <li class="py-1.5 text-[12.5px] text-[var(--ink-primary)] break-words">{formatCell(item)}</li>
            )}
          </For>
        </ul>
      </Show>

      <Show when={normalized().kind === 'table'}>
        <div class="overflow-x-auto">
          <table class="w-full border-collapse text-[12.5px]">
            <thead>
              <tr class="border-b border-[var(--border-control)]">
                <For each={(normalized() as { kind: 'table'; columns: string[] }).columns}>
                  {(col) => (
                    <th class="text-left font-medium text-[var(--ink-secondary)] py-2 pr-3 whitespace-nowrap">
                      {col}
                    </th>
                  )}
                </For>
              </tr>
            </thead>
            <tbody class="divide-y divide-[var(--border-hairline)]">
              <For each={(normalized() as { kind: 'table'; columns: string[]; rows: Record<string, unknown>[] }).rows}>
                {(row) => (
                  <tr>
                    <For each={(normalized() as { kind: 'table'; columns: string[] }).columns}>
                      {(col) => (
                        <td class="py-2 pr-3 text-[var(--ink-primary)] align-top tabular-nums">
                          {formatCell(row[col])}
                        </td>
                      )}
                    </For>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </Show>

      <Show when={normalized().kind !== 'empty'}>
        <div class="mt-2 pt-2 border-t border-[var(--border-hairline)] flex items-center justify-between">
          <button
            type="button"
            onClick={() => setRawOpen((v) => !v)}
            class="om-btn-ghost h-6 px-1.5 text-[11.5px] text-[var(--ink-muted)]"
          >
            <Show when={rawOpen()} fallback={<ChevronRight class="w-3.5 h-3.5" />}>
              <ChevronDown class="w-3.5 h-3.5" />
            </Show>
            <span>Inspect raw JSON</span>
          </button>
          <Show when={!props.title}>
            <button type="button" onClick={() => void copyJson()} class="om-btn-ghost h-6 px-2 text-[11.5px]">
              <Show when={copied()} fallback={<Copy class="w-3 h-3" />}>
                <Check class="w-3 h-3 text-[var(--status-ok)]" />
              </Show>
              <span>{copied() ? 'Copied' : 'Copy'}</span>
            </button>
          </Show>
        </div>
        <Show when={rawOpen()}>
          <pre class="mt-2 p-3 rounded-lg bg-[var(--surface-code)] border border-[var(--border-hairline)] text-[11.5px] font-mono overflow-x-auto max-h-72 text-[var(--ink-secondary)]">
            {JSON.stringify(props.data, null, 2)}
          </pre>
        </Show>
      </Show>
    </div>
  );
}
