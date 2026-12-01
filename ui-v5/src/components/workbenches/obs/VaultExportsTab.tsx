import { For, Show, createEffect, createSignal, onMount } from 'solid-js';
import { api } from '@/api/client';
import { privacyMask, togglePrivacyMask, triggerV5Export } from '@/state/studio';
import { maskSensitiveField } from '@/utils/privacy';

export function VaultExportsTab(props: { refreshSeq: number }) {
  const [credentials, setCredentials] = createSignal<
    Array<{ target: string; kind: string; label: string; maskedHint: string }>
  >([]);
  const [credTarget, setCredTarget] = createSignal('');
  const [credKind, setCredKind] = createSignal('api_key');
  const [credLabel, setCredLabel] = createSignal('');
  const [credValue, setCredValue] = createSignal('');
  const [credNote, setCredNote] = createSignal('');

  const loadCreds = async () => {
    const res = await api.listCredentials(privacyMask());
    if (res.ok && Array.isArray(res.data.credentials)) {
      setCredentials(
        res.data.credentials.map((c) => ({
          target: c.target,
          kind: c.kind || 'api_key',
          label: c.label || c.target,
          maskedHint: String(c.maskedHint ?? c.masked_hint ?? '••••'),
        })),
      );
    }
  };

  onMount(() => void loadCreds());

  createEffect(() => {
    props.refreshSeq;
    privacyMask();
    void loadCreds();
  });

  const handleSaveCred = async () => {
    const target = credTarget().trim();
    const secret = credValue();
    if (!target || !secret.trim()) {
      setCredNote('Target and secret value are required.');
      return;
    }
    const res = await api.saveCredential(target, credKind(), credLabel().trim() || target, secret);
    setCredValue('');
    if (res.ok) {
      setCredNote(`Saved "${target}" to Credential Manager (raw secret cleared).`);
      setCredTarget('');
      setCredLabel('');
      await loadCreds();
    } else {
      setCredNote(`Save error (${res.error.code}): ${res.error.message}`);
    }
  };

  const handleDeleteCred = async (target: string) => {
    const res = await api.deleteCredential(target);
    if (res.ok) {
      setCredNote(`Deleted "${target}".`);
      await loadCreds();
    } else {
      setCredNote(`Delete error (${res.error.code}): ${res.error.message}`);
    }
  };

  return (
    <div data-testid="obs-vault-tab" class="space-y-5">
      {/* Global Privacy Mask Card */}
      <section class="card card--pad flex items-center justify-between gap-4">
        <div>
          <h2 class="card__title">Global Privacy Mask</h2>
          <p class="text-[12.5px] text-[var(--text-2)] mt-0.5 m-0">
            Mask public/LAN IPs, MAC addresses, Wi-Fi SSIDs, user paths, and credential hints across views and exports.
          </p>
        </div>
        <button
          type="button"
          role="switch"
          data-testid="vault-privacy-switch"
          aria-checked={privacyMask()}
          aria-label="Toggle global privacy mask"
          class="om-switch"
          onClick={() => togglePrivacyMask()}
        >
          <span class="om-switch-thumb" />
        </button>
      </section>

      {/* One-Click Exports Card */}
      <section class="card">
        <div class="card__header">
          <div>
            <h2 class="card__title">One-Click Exports</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Download telemetry, network, and diagnostic reports honoring the current Privacy Mask state.
            </p>
          </div>
        </div>
        <div class="card__body flex flex-wrap gap-2">
          <button
            type="button"
            data-testid="export-json-btn"
            class="btn"
            onClick={() => void triggerV5Export('json')}
          >
            Export JSON
          </button>
          <button
            type="button"
            data-testid="export-csv-btn"
            class="btn"
            onClick={() => void triggerV5Export('csv')}
          >
            Export CSV
          </button>
          <button
            type="button"
            data-testid="export-md-btn"
            class="btn"
            onClick={() => void triggerV5Export('markdown')}
          >
            Export Markdown
          </button>
          <button
            type="button"
            data-testid="export-diag-btn"
            class="btn btn--primary"
            onClick={() => void triggerV5Export('diagnostic')}
          >
            Export Redacted Diagnostic
          </button>
        </div>
      </section>

      {/* Credential Manager Card */}
      <section class="card">
        <div class="card__header">
          <div>
            <h2 class="card__title">Credential Manager</h2>
            <p class="text-[12px] text-[var(--text-3)] m-0">
              Store provider keys in Windows Credential Manager (masked hints only; raw secrets are never echoed).
            </p>
          </div>
        </div>

        <div class="card__body space-y-4">
          <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2">
            <input
              type="text"
              placeholder="Target (e.g. htmustc)"
              value={credTarget()}
              onInput={(e) => setCredTarget(e.currentTarget.value)}
              class="input"
            />
            <select
              aria-label="Credential kind"
              value={credKind()}
              onChange={(e) => setCredKind(e.currentTarget.value)}
              class="select"
            >
              <option value="api_key">API Key</option>
              <option value="http_auth">HTTP Auth Header</option>
              <option value="oauth_token">OAuth Token</option>
              <option value="management_key">Management Key</option>
              <option value="proxy_auth">Proxy Auth</option>
            </select>
            <input
              type="text"
              placeholder="Label"
              value={credLabel()}
              onInput={(e) => setCredLabel(e.currentTarget.value)}
              class="input"
            />
            <input
              type="password"
              placeholder="Secret value"
              value={credValue()}
              onInput={(e) => setCredValue(e.currentTarget.value)}
              class="input"
            />
            <button
              type="button"
              data-testid="vault-save-cred-btn"
              class="btn btn--primary"
              onClick={() => void handleSaveCred()}
            >
              Add Key
            </button>
          </div>

          <Show when={credNote()}>
            <div class="text-[12.5px] text-[var(--text-2)]">{credNote()}</div>
          </Show>

          <Show
            when={credentials().length > 0}
            fallback={<div class="text-[13px] text-[var(--text-3)]">No stored credentials found.</div>}
          >
            <div class="table-wrap">
              <table class="pr1-table">
                <thead>
                  <tr>
                    <th>Target</th>
                    <th>Label</th>
                    <th>Kind</th>
                    <th>Hint</th>
                    <th class="text-right">Action</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={credentials()}>
                    {(c) => (
                      <tr>
                        <td class="font-mono text-[12.5px] text-[var(--text-1)]">{c.target}</td>
                        <td class="text-[var(--text-2)]">{c.label}</td>
                        <td>
                          <span class="chip chip--mono">{c.kind}</span>
                        </td>
                        <td class="font-mono text-[12px] text-[var(--text-3)]">
                          {maskSensitiveField(c.maskedHint, true)}
                        </td>
                        <td class="text-right">
                          <button
                            type="button"
                            class="btn btn--sm btn--danger"
                            onClick={() => void handleDeleteCred(c.target)}
                          >
                            Delete
                          </button>
                        </td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </div>
      </section>
    </div>
  );
}
