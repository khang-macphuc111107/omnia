# OmniNotebook Fusion Contract (Locked Wave 1 Spec)

- **Contract Version:** `2026.11.30-wave1-locked-r2`
- **Architecture:** Candidate B — Pure-Rust Unified Fusion across **Omnia** (`omnia-notebook::remote`, `omnia-studio`, `omnia-cli`, `omnia-agent`, `ui-v5`), **agy-fast v0.29.0** (`notebook_studio`), and **Antigravity** (`notebooklm-studio` + `tri-target-unified-bridge`, 4-host mirror).
- **Locked Fixtures Root:** `rust/omnia-notebook/tests/fixtures/notebooklm_wire/` (machine manifest: `CONTRACT_MANIFEST.json`).

---

## 1. Locked Wire Fixture Inventory & SHA-256 Digests

| Fixture | Bytes | SHA-256 | Scope |
| --- | ---: | --- | --- |
| `rpc_catalog_38.json` | `28393` | `74c7eacb3daef342c259ad319a5a0f7c74833cfd990ea276dbe2a4b0b66bc787` | 45 active unique `batchexecute` RPC IDs (51 constants, `>= 38` required) + 8 supplemental observed IDs, Personal (`notebook.google.com`) + Enterprise (`notebook.cloud.google.com` / `vertexaisearch.cloud.google.com`), Oct 2026 `CLIENT_CONTEXT`, 14-RPC `_REPLAY_SAFE_READ_RPCS`, dual-use/non-replayable flags, 43 official upload extensions |
| `batchexecute_envelopes.json` | `13610` | `a67ae4399bc4ab60ecb790ae608daddbbed732af9a69f8f1eddab4ccbd2d1a69` | Anti-XSSI `)]}'` + exact length-prefixed `wrb.fr` frames (`wXbhsf`, `rG2vCb`, `rLM1Ne`, `VfAZjd`, `hizoJc` w/ table flatten, `tr032e`, `ASU5Oe`, `EylDcb`, `ozz5Z`), gRPC codes `3,5,7,8,16`, `RPCDriftError`, malformed chunks, `af.httprm` `f.sid` rotation |
| `streamed_query_chunks.json` | `30447` | `e77acfc370b85437e547186329fecaf0a6bef2a93658557565cd084110fe6448` | `GenerateFreeFormStreamed` consumer 9-slot & enterprise 3-slot requests, `type=2` thinking vs `type=1` answer (incl. short answer `#214`), 1-based citations (`source_id`, `chunk_id`, `cited_text`, `cited_table`), turn-1 `server_conv_id != client_conv_id` regression, `khqZz` chronological reversal, `_provenance` AI marker |
| `studio_all_11.json` | `42076` | `a1c23c4f531d044b340344f04894282f217f6771b7b91d4cc03302ba9939a4d7` | All 11 Studio types (`audio`, `report`, `video`, `flashcards`, `quiz`, `mind_map`, `infographic`, `slide_deck`, `data_table`, `data_table_xlsx`/`file`, `interactive_report`), `row[9][1][0]` disambiguation (`1`=flashcards, `2`=quiz, `4`=mind_map), `studioDownloadUrl` incl. audio `-dv` & slide PDF (`row[16][3]`) / PPTX (`row[16][4]`), `KmcKPe` slide revise, `v9rmvd`/`rc3d8d`/`Rytqqe` interactive report elements & 8 field masks |
| `auth_security_and_gates.json` | `18917` | `f0a082a50fc8f1a99047cc8c0f375bb9865ff593c4c8cd0fd999137df8c089ff` | Host-scoped `OSID` disambiguation (`notebook.google.com` vs `.google.com`), media CDN `OSID` strip & never sending `.google.com` cookies to `.googleusercontent.com`, `Set-Cookie` `=` preservation (`split_once('=')`), HTML `SNlM0e`/`FdrFJe`/`cfb2h` rejecting `FdrFJe` as CSRF, GHSA-92q4 containment (`~/Downloads/omnia-notebooklm`) & symlink/junction rejection, single+bulk URL scheme rejection, all 14 `confirm=true` gates (adds `share_public`, `label_delete`; strict JSON boolean), encrypted CredMan envelope (`omnia:notebooklm:dek:<profile>` + AAD) & `O_CREAT|O_EXCL` import guards |

---

## 2. Shared SSOT Layout (`<HOME>/.omnia/notebooklm/`)

All three targets (`Omnia`, `agy-fast`, `Antigravity` skills) share ONE canonical directory under `<HOME>/.omnia/notebooklm/` (overridable via `OMNIA_NOTEBOOKLM_HOME` for isolated tests) with **zero plaintext cookie files** (`cookies.json` and `auth.json` are forbidden in protected mode):

```text
<HOME>/.omnia/notebooklm/
  registry.json                 # Curated library, aliases, tags, active_notebook_id, sync watermarks
  rpc_overrides.json            # Hot-patchable 45-RPC ID & build_label overrides
  profiles/
    <profile>/
      meta.json                 # Non-secret metadata ONLY (slug, email, base_host, location, project_id, build_label, revision)
      credentials.enc           # AES-256-CBC-HMAC-SHA256 ciphertext envelope (<= 1 MiB, CAS revision)
  import_guards/
    <sha256>.json               # O_CREAT|O_EXCL at-most-once research import claims (pending|confirmed)
  downloads/                    # Fallback confined download root when <HOME>/Downloads does not exist (primary: <HOME>/Downloads/omnia-notebooklm)
```

### 2.1 `registry.json` (canonical snake_case, one shape for ALL targets)
All writers (`omnia-notebook`, `omnia-cli`, `omnia-studio`, `agy-fast`) emit EXACTLY this shape and read leniently (aliases `active_notebook_id`->`active_id`, `notebooks`->`entries`, `activeId`, `schemaVersion`, `updatedAt`; missing optional keys defaulted). A cross-target round-trip test is required.
```json
{
  "version": "1.0.0",
  "active_id": "arch-notes",
  "last_modified": "2026-11-30T00:00:00Z",
  "entries": [
    {
      "id": "arch-notes",
      "remote_id": "11111111-1111-4111-8111-111111111111",
      "local_notebook_id": "local-atelier-arch",
      "url": "https://notebook.google.com/notebook/11111111-1111-4111-8111-111111111111",
      "name": "Architecture Notes",
      "description": "Core Rust architecture and protocol specs",
      "topics": ["rust", "protocols"],
      "use_cases": ["protocol verification"],
      "tags": ["core", "rust"],
      "aliases": ["arch"],
      "account_profile": "default",
      "use_count": 1,
      "added_at": "2026-11-30T00:00:00Z",
      "last_used": "2026-11-30T00:00:00Z",
      "sync_watermark": "wm-001"
    }
  ]
}
```
Required entry keys: `id`, `url`, `name`, `added_at`, `last_used`. Defaulted: `description=""`, `topics/use_cases/tags/aliases=[]`, `account_profile="default"`, `use_count=0`. Optional: `remote_id`, `local_notebook_id`, `sync_watermark`. Aliases live per-entry in `aliases` (there is no top-level alias map); UUID-shaped refs skip alias lookup.

### 2.2 `rpc_overrides.json`
```json
{
  "version": 1,
  "updated_at": "2026-11-30T00:00:00Z",
  "build_label_override": null,
  "overrides": {
    "RPC_LIST_NOTEBOOKS": "wXbhsf"
  }
}
```
Precedence: `NOTEBOOKLM_RPC_OVERRIDES` env var > `rpc_overrides.json` > built-in defaults. Unknown `RPC_*` keys are ignored with a warning. Readers also accept aliases `rpcs`->`overrides` and `bl`->`build_label_override`; writers emit only `overrides` + `build_label_override`. Values must match `[A-Za-z0-9_.-]+` and must not collide with another (or any destructive) RPC's ID; env-injected overrides are NEVER persisted to disk.

### 2.3 `profiles/<profile>/meta.json` & `credentials.enc` (actual on-disk shape)
- **`meta.json`** (non-secret ONLY): `{ "profile", "email"?, "build_label"?, "base_host"?, "browser_backend"?, "last_validated"?, "updated_at" }`. Must NEVER contain `cookies`, `csrf_token`, `session_id`, key material, or envelope fields.
- **`credentials.enc`**: `{ "version": 1, "cipher": "aes-256-cbc-hmac-sha256", "profile": "<profile>", "revision": "<uuid>", "iv": "<base64>", "ciphertext": "<base64>", "mac": "<base64>", "updated_at": "<rfc3339>" }`.
  - Plaintext inside `ciphertext`: `{ "cookies", "csrf_token", "session_id", "extracted_at_ms" }`.
  - Data Encryption Key (DEK) lives exclusively in Windows Credential Manager via `omnia-core::credentials` under target `omnia:notebooklm:dek:<profile>` (never stored in the envelope; `RedactedSecret`, zeroized on `Drop`). Encrypt-then-MAC: HMAC-SHA256 over `u64_be(len(aad)) || aad || iv || ciphertext` with AAD `{version}:{revision}:{profile}`, verified in constant time BEFORE decrypting.
  - Ciphertext ceiling `<= 1,048,576 B` (1 MiB); optimistic CAS via `revision` (`StaleRevisionError` on concurrent mismatch); env-var `NOTEBOOKLM_COOKIES` is NEVER persisted to disk; symlinks/junctions on root, profile dir, or file are rejected fail-closed.

### 2.4 `import_guards/<sha256>.json`
- Filename: `sha256(compact_json([profile_slug, notebook_id, task_id])) + ".json"`.
- Created atomically with `O_CREAT | O_EXCL` BEFORE sending `LBwxtb` (`state: "pending"`), then atomically replaced with `state: "confirmed"` after upstream confirmation. Unconfirmed claims NEVER auto-replay across retries or restarts.

---

## 3. Locked HTTP Route Table (`/api/v5/notebooklm/*`)

Mounted by `omnia-studio` (`routes_notebooklm.rs` wired from `routes_studio_v5.rs`).
- **Security invariants:** strictly loopback-bound (`127.0.0.1` / `::1`), strict `Host` + `Origin` port parity, `405 Method Not Allowed` on wrong verb for known paths, `strip_local_path_fields` + `SecretRedactor` on every JSON response.
- **Error envelope:** `{ "ok": false, "error": { "code": "...", "message": "...", "hint": "...|null", "retryable": false } }`.

### 3.1 Core Locked Routes (12 UI-v5 & Studio Primary Routes)

| Method | Path | Confirm Gate | Request / Response Contract |
| --- | --- | --- | --- |
| `GET` | `/api/v5/notebooklm/status` | No | `{ ok, configured, authenticated, baseHost, activeProfile, profiles, registryCount, quota: { fiveHourRemaining?, fiveHourResetAt?, weeklyRemaining?, weeklyResetAt?, tier? }, circuitBreaker }` |
| `GET` | `/api/v5/notebooklm/registry` | No | `{ ok, entries, activeId?, aliases? }` |
| `POST` | `/api/v5/notebooklm/registry` | No | Req: `{ action: "add"\|"update"\|"remove"\|"select"\|"search", ... }` -> curated `registry.json` CRUD & smart search |
| `POST\|GET` | `/api/v5/notebooklm/auth/doctor` | No | 4-Lane Auth Replay Forensics (`saved_http`, `post_rotate_http`, `fresh_cdp_http`, `inpage_cdp_fetch`) -> `{ ok, lanes: [{ name, status, detail, latencyMs }], diagnosis, recommendedTransport }` |
| `POST` | `/api/v5/notebooklm/auth/login` | No | Req: `{ profile?, browser? }` -> returns `VisibleHandoffTicket` or auth status; honest `auth_required`/`captcha_blocked` (zero CAPTCHA/2FA bypass) |
| `POST` | `/api/v5/notebooklm/sync/pull` | No | Req: `{ remoteNotebookId, localNotebookId?, profile? }` -> pulls remote sources/citations/artifacts into local Atelier SQLite (`reconcile_remote_sources`) |
| `POST` | `/api/v5/notebooklm/sync/push` | No | Req: `{ localNotebookId, remoteNotebookId?, title?, profile? }` -> pushes local Atelier sources/repo/transcripts to NotebookLM |
| `POST` | `/api/v5/notebooklm/research/start` | No | Req: `{ notebookId, query, source: "web"\|"drive", mode: "fast"\|"deep" }` (`Ljjv0c`/`QA9ei`) |
| `POST\|GET` | `/api/v5/notebooklm/research/status` | No | Req: `{ notebookId, taskId? }` (`e3bVqc` live poll) |
| `POST` | `/api/v5/notebooklm/research/import` | No | Req: `{ notebookId, taskId, citedOnly?, sourceIndices? }` (`LBwxtb` + `O_CREAT\|O_EXCL` `import_guards/`) |
| `POST` | `/api/v5/notebooklm/studio/create` | **`confirm=true`** | Req: `{ notebookId, kind, options?, confirm: true }` (all 11 Studio types `R7cb6c`/`yyryJe`+`CYK0Xb` plus `slide_revise` `KmcKPe`) |
| `POST` | `/api/v5/notebooklm/ask` | No | Req: `{ notebookId, query, sourceIds?, conversationId? }` -> `{ answer, citations, provenance: { origin: "notebooklm", trustLevel: "untrusted_external_rag", aiGenerated: true }, _provenance }` (`/query` alias supported) |

### 3.2 Extended CRUD, Studio, Sharing, Usage & Operations Routes

| Method | Path | Confirm Gate | Purpose / Key RPC(s) |
| --- | --- | --- | --- |
| `POST` | `/api/v5/notebooklm/query` | No | Alias of `/api/v5/notebooklm/ask` (`GenerateFreeFormStreamed` + turn-1 conv migration + `_provenance`) |
| `POST` | `/api/v5/notebooklm/auth/import` | No | Import JSON/header/cURL/Netscape cookies, disambiguate `OSID`, encrypt to `credentials.enc` |
| `POST` | `/api/v5/notebooklm/auth/refresh` | No | Refresh `SNlM0e`/`FdrFJe`/`cfb2h` + optional non-fatal `RotateCookies` |
| `GET` | `/api/v5/notebooklm/profiles` | No | List non-secret profile metadata |
| `POST` | `/api/v5/notebooklm/profiles/select` | No | Set active profile slug |
| `POST` | `/api/v5/notebooklm/profiles/delete` | **`confirm=true`** | Delete profile + CredMan DEK |
| `POST` | `/api/v5/notebooklm/registry/{upsert,select,delete}` | No | Explicit sub-route aliases for `POST /api/v5/notebooklm/registry` |
| `GET` | `/api/v5/notebooklm/notebooks` | No | List remote notebooks (`wXbhsf` personal / `rG2vCb` enterprise) |
| `GET` | `/api/v5/notebooklm/notebooks/get` | No | Get notebook + typed source inventory (`rLM1Ne`) |
| `GET` | `/api/v5/notebooklm/notebooks/describe` | No | AI summary + suggested topics (`VfAZjd`) |
| `POST` | `/api/v5/notebooklm/notebooks/create` | No | Create notebook (`CCqFvf`) |
| `POST` | `/api/v5/notebooklm/notebooks/rename` | No | Rename notebook (`s0tc2d`) |
| `POST` | `/api/v5/notebooklm/notebooks/delete` | **`confirm=true`** | Irreversibly delete notebook (`WWINqb`) |
| `POST` | `/api/v5/notebooklm/sources/add` | No | Add URL/bulk URL (`izAoDd`/`ozz5Z` w/ scheme guard), text, Drive, or resumable file (`o4cbdc`, 43 exts) |
| `GET` | `/api/v5/notebooklm/sources/content` | No | Raw indexed source text w/ table flattening (`hizoJc`) |
| `GET` | `/api/v5/notebooklm/sources/describe` | No | AI source summary + keyword chips (`tr032e`) |
| `POST` | `/api/v5/notebooklm/sources/rename` | No | Rename source (`b7Wfje`) |
| `POST` | `/api/v5/notebooklm/sources/delete` | **`confirm=true`** | Delete single or bulk sources (`tGMBJ`) |
| `GET` | `/api/v5/notebooklm/sources/drive` | No | List Drive sources + `yR9Yof` staleness check |
| `POST` | `/api/v5/notebooklm/sources/sync-drive` | **`confirm=true`** | Sync stale Drive sources (`FLmJqe`) |
| `POST` | `/api/v5/notebooklm/sources/search` | No | Read-only native passage retrieval (`ASU5Oe`, round-robin, `<= 12000` chars) |
| `GET` | `/api/v5/notebooklm/chat/history` | No | Server conversation ID (`hPTbtc`) + chronological turns (`khqZz`) |
| `POST` | `/api/v5/notebooklm/chat/configure` | No | Chat goal/custom_prompt/length (`s0tc2d`) |
| `POST` | `/api/v5/notebooklm/chat/delete` | **`confirm=true`** | Irreversibly delete chat history (`J7Gthc`) |
| `GET` | `/api/v5/notebooklm/studio/status` | No | Poll Studio artifacts (`gArtLc` + `cFji9`, type-4 disambiguation, download URLs incl. PDF/PPTX) |
| `POST` | `/api/v5/notebooklm/studio/rename` | No | Rename artifact (`rc3d8d`) |
| `POST` | `/api/v5/notebooklm/studio/delete` | **`confirm=true`** | Delete artifact (`V5N4be` / `AH0mwd`+`cFji9`) |
| `POST` | `/api/v5/notebooklm/studio/revise` | **`confirm=true`** | Revise slide deck (`KmcKPe`, 1-based -> 0-based indices, new artifact) |
| `GET` | `/api/v5/notebooklm/studio/report/elements` | No | Inspect interactive report sections & suggested elements (`v9rmvd`) |
| `POST` | `/api/v5/notebooklm/studio/report/generate` | **`confirm=true`** | Update element field mask (`rc3d8d`) + kick off (`Rytqqe`, no replay) |
| `POST` | `/api/v5/notebooklm/studio/download` | No | GHSA-92q4 root-confined artifact download (strips `OSID` on CDN, never sends `.google.com` cookies to `.googleusercontent.com`, `.m4a`/`.mp4` audio guard, PDF/PPTX) |
| `GET` | `/api/v5/notebooklm/notes` | No | List prose notes & mind maps (`cFji9`, separated by `is_mind_map_json`) |
| `POST` | `/api/v5/notebooklm/notes/{create,update,delete}` | `delete`: **`confirm=true`** | CRUD notes (`CYK0Xb`, `cYAfTb`, `AH0mwd`) |
| `GET` | `/api/v5/notebooklm/labels` | No | List/auto-label sources (`agX4Bc`; no hidden temp-collection mutation on read) |
| `POST` | `/api/v5/notebooklm/labels/mutate` | `op=delete`: **`confirm=true`** | Create/reorganize/rename/emoji/move/delete labels (`agX4Bc`, `le8sX`, `GyzE7e`) |
| `GET` | `/api/v5/notebooklm/share/status` | No | Share status & collaborators (`JFMDGd`) |
| `POST` | `/api/v5/notebooklm/share/{public,invite,batch}` | `batch` and `public` (enable): **`confirm=true`** | Sharing mutations (`QDyure`) |
| `POST` | `/api/v5/notebooklm/export` | No | Export report/data_table to Google Docs/Sheets (`Krh3pd`) |
| `GET` | `/api/v5/notebooklm/usage` | No | Compute allowance rolling/weekly windows (`EylDcb`) + tier (`ozz5Z`) for Atelier UI quota pill |
| `POST` | `/api/v5/notebooklm/batch` | **`delete\|studio`: `confirm=true`** | Multi-notebook batch (`query`, `add_source`, `create`, `delete`, `studio`) |
| `POST` | `/api/v5/notebooklm/pipeline` | **`run`: always `confirm=true`** (`destructive:false`/`studio:false` never bypass) | Multi-step pipeline (`list`, `create`, `run`) |
| `POST` | `/api/v5/notebooklm/cleanup` | **`confirm=true`** | Local cache/session cleanup (`preserve_library` honored) |
| `GET/POST` | `/api/v5/notebooklm/rpc-overrides` | No | Inspect or hot-patch `rpc_overrides.json` |
| `POST` | `/api/v5/notebooklm/action` | per-action gate | Consolidated 1-call dispatcher (`{ action, profile?, toolProfile?, confirm?, ... }`) shared by `omnia_notebook`, `omnia notebook`, and `agy-fast`; unknown action => `400`, action blocked by tool profile => `403`; caller may only NARROW `NOTEBOOKLM_PROFILE` (`minimal`/`standard`/`full`), never escalate |
| `POST` | `/api/v5/notebooklm/auth/save-tokens` | No | Alias of `/auth/import` |
| `GET/POST` | `/api/v5/notebooklm/notebooks` | `delete`: **`confirm=true`** | `POST` multiplexes `/notebooks/{get,describe,create,rename,delete}` via `action` |
| `POST` | `/api/v5/notebooklm/sources` | `delete`/`sync_drive`: **`confirm=true`** | Multiplexes `/sources/*` via `action` |
| `GET/POST` | `/api/v5/notebooklm/studio/status` | No | `POST` form accepted in addition to `GET` |
| `POST` | `/api/v5/notebooklm/studio/interactive` | `generate`: **`confirm=true`** | Interactive-report inspect/generate multiplexer |
| `POST` | `/api/v5/notebooklm/studio/export` | No | Alias of `/export` |
| `GET` | `/api/v5/notebooklm/quota` | No | Alias of `/usage` |

**Request key style:** every route accepts camelCase keys as primary (`notebookId`, `sourceIds`, `artifactId`) with snake_case aliases. **Gate strictness:** `confirm` MUST be the JSON boolean `true` (strings `"true"`/`"1"`/`"yes"` are rejected); `studio/revise` requires an explicit `slideIndex >= 1`. **Conditional gates:** `share/public` requires `confirm=true` when `isPublic=true`; `labels/mutate` requires it for `op=delete`.

---

## 4. Locked MCP Tool Action Contracts

### 4.1 Omnia 16th MCP Tool: `omnia_notebook` (`541 B <= 800 B`)
- **Surface:** `omnia --mcp` (`rust/omnia-cli/src/mcp_server.rs`, expanding 15 -> 16 tools).
- **Budgets:** serialized schema `541 B` (`<= 800 B`, zero `oneOf`), response ceiling `< 15.5 KB` (`MAX_PAYLOAD_BYTES = 15_500`), UTF-8 boundary safe truncation, `SecretRedactor` applied.
- **Schema:**
```json
{"name":"omnia_notebook","description":"Google NotebookLM & Omnia Atelier: auth/doctor, registry, notebooks, sources, query/chat, search(ASU5Oe), research, studio(11 types), download, notes/labels, share, usage, batch, pipeline, sync. Set confirm=true for destructive/studio ops.","inputSchema":{"type":"object","properties":{"action":{"type":"string"},"notebook_id":{"type":"string"},"profile":{"type":"string"},"query":{"type":"string"},"confirm":{"type":"boolean"},"data":{"type":"object"},"cwd":{"type":"string"}},"required":["action"]}}
```
- **MCP Resources (`resources/list` & `resources/read`):**
  - `notebooklm://registry` — curated library, aliases, tags, sync watermarks.
  - `notebooklm://profiles` — non-secret profile metadata (0 secrets).
  - `notebooklm://notebook/{id}` — merged local Atelier + remote source inventory.
- **Canonical `action` values:**
  `status`, `auth_doctor`, `auth_import`, `auth_refresh`, `profiles`, `profile_select`, `profile_delete`, `registry_list`, `registry_upsert`, `registry_select`, `registry_delete`, `notebook_list`, `notebook_get`, `notebook_describe`, `notebook_create`, `notebook_rename`, `notebook_delete`, `source_add`, `source_content`, `source_describe`, `source_rename`, `source_delete`, `source_list_drive`, `source_sync_drive`, `source_search`, `query`, `chat_history`, `chat_configure`, `chat_delete`, `research_start`, `research_status`, `research_import`, `studio_create`, `studio_status`, `studio_rename`, `studio_delete`, `studio_revise`, `report_elements`, `report_generate`, `download`, `notes_list`, `note_create`, `note_update`, `note_delete`, `labels_list`, `label_mutate`, `share_status`, `share_public`, `share_invite`, `share_batch`, `export`, `usage`, `sync_pull`, `sync_push`, `batch`, `pipeline`, `cleanup_data`, `rpc_overrides`.

### 4.2 `agy-fast` 12th Lazy MCP Tool: `notebook_studio` (`703 B <= 850 B`, `0` Eager Tokens)
- **Surface:** `agy-fast_fast` (`native/src/notebook_studio.rs` + `mcp.rs`, expanding 11 -> 12 lazy tools; combined Tri-Target total: `16 + 12 = 28` unified MCP tools).
- **Budgets:** serialized schema `703 B` (`<= 850 B`, zero `oneOf`), `0` eager tokens in host `mcp_config.json`, bounded output `<= 8,400 B`.
- **Schema:**
```json
{"name":"notebook_studio","description":"OmniNotebook LM Fusion: shared registry/aliases, EylDcb quota, Ask/Sources/Research/Studio, vault [S###] import, dossier & doctor. Opts in data; confirm:true for destructive/quota ops. 8400B.","inputSchema":{"type":"object","properties":{"action":{"type":"string","description":"status|doctor|quota|profiles|registry_*|alias_*|rpc_*|ask|sources|studio*|research*|sync_*|import_to_vault|render_dossier|auth_*|*_delete|source_sync_drive|batch_*|pipeline_run_destructive|share_batch|cleanup_data"},"cwd":{"type":"string"},"confirm":{"type":"boolean"},"profile":{"type":"string","enum":["minimal","standard","full"]},"data":{"type":"object"}},"required":["action"]}}
```
- **Argument shape:** `notebook_id`/`query` are NOT top-level properties; pass them inside `data`. Top-level `profile` is the tool-profile enum (`minimal|standard|full`, narrow-only); the account profile slug travels in `data.profile`.
- **Dual-Path Execution:**
  1. **Fast Path:** Probes `http://127.0.0.1:8787/api/v5/notebooklm/*` over `std::net::TcpStream` (configurable loopback `OMNIA_STUDIO_URL`, rejecting non-loopback hosts) and forwards actions directly to `omnia-studio`.
  2. **Standalone Zero-Daemon Fallback:** Executes registry CRUD/search, aliases, profile-meta, quota-cache, `research_vault` `[S###]` citation import, `canvas_studio` `notebook_dossier` rendering, `rpc_overrides`, and legacy-MCP hygiene doctor 100% in-process; for live remote actions when Studio is offline, delegates to the real `omnia notebook <subcommand> ... --json` CLI (subcommand FIRST) if available or returns an honest `studio_or_omnia_required`/`auth_required` receipt. Studio proxy routes map `studio_delete`->`/studio/delete`, `studio_revise`->`/studio/revise`, `studio`/`studio_status`->`/studio/status` (never a bare `/studio`).
- **MCP Resource & WebUI Parity:**
  - MCP Resource: `agy://notebook/library` (curated shared NotebookLM registry).
  - `agy-fast` WebUI routes: `POST /api/v1/notebook/action` is token-protected via `verify_api_token`, while `GET /api/v1/notebook/{status,registry}` enforce loopback `is_local_origin_for_port` when `Origin` is present.
  - Trust Provenance Envelope on query/source/studio outputs: `{ "origin": "notebooklm", "trustLevel": "untrusted_external_rag", "aiGenerated": true }`.
- **Cross-Tool & Firewall Contracts:**
  - `action="import_to_vault"` / `"sync_vault"`: ingests grounded citations/passages into `research_vault` with `[S###]` citations.
  - `action="dossier"`: emits a structured `notebook_dossier` payload for `canvas_studio` (zero-CDN `default-src 'none'` CSP, zero `innerHTML`).
  - **3 Independent Secret-Path Firewalls** (`hooks_extra.rs::is_forbidden_gemini_secret_path`, `canvas_ui.rs::is_sensitive_path`, `os_design.rs::is_forbidden_design_path`): unconditionally block `.omnia/notebooklm/profiles/`, `credentials.enc`, `.notebooklm-mcp-cli/**`, and `.notebooklm-mcp/auth.json`.

---

## 5. Non-Negotiable Security, Wire & Acceptance Invariants (`AC-1` .. `AC-12`)

1. **AC-1 (RPC Catalog & Replay Safety):** All 45 active RPC IDs (`>= 38`), Personal + Enterprise URL routing, Oct 2026 `CLIENT_CONTEXT`, `rpc_overrides.json` hot-patch, exact 14-RPC `_REPLAY_SAFE_READ_RPCS` allowlist; unknown and dual-use RPCs (`ozz5Z`, `cFji9`, `agX4Bc`, `ASU5Oe`, `Rytqqe`, `LBwxtb`) fail closed on 5xx/429/code-8.
2. **AC-2 (`batchexecute` Envelopes):** Strip `)]}'`, decode length-prefixed `wrb.fr`, flatten source tables (`" | "`), map gRPC `3,5,7,8,9,16` + `UserDisplayableError`, raise `RPCDriftError` with override hint on rotated IDs, tolerate malformed/truncated chunks, and rotate `f.sid` on `af.httprm`.
3. **AC-3 (Streaming Query):** Separate `type=2` thinking from `type=1` answer (short `type=1` beats longer `type=2`), extract 1-based citations (`source_id`, `chunk_id`, `cited_text`, `cited_table`), handle turn-1 `server_conv_id != client_conv_id` on empty cache with zero KeyError/panic, reverse `khqZz` turns, attach `_provenance` / `provenance`.
4. **AC-4 (All 11 Studio Types):** Support all 11 types, split type 4 via `row[9][1][0]` (`1`=flashcards, `2`=quiz, `4`=mind_map), resolve `studioDownloadUrl` per type incl. audio `-dv` & slide PDF (`row[16][3]`) / PPTX (`row[16][4]`), support `KmcKPe` 1-based->0-based slide revise, and `v9rmvd`/`rc3d8d`/`Rytqqe` interactive reports (`KickoffOutcomeUnknownError` on lost kickoff, no replay).
5. **AC-5 (Auth Hygiene & Encrypted SSOT):** Host-scoped `OSID` disambiguation (`notebook.google.com` beats `.google.com`), strip `OSID`/`__Secure-OSID` on media CDNs, NEVER send `.google.com` cookies to `.googleusercontent.com`, parse `Set-Cookie` via `split_once('=')` (preserving `=`), extract CSRF strictly from `SNlM0e` (rejecting `FdrFJe` & `?format=`), encrypt via CredMan DEK (`omnia:notebooklm:dek:<profile>`) + `aes-256-cbc-hmac-sha256` + AAD `{version}:{revision}:{profile}` (envelope keys `version, cipher, profile, revision, iv, ciphertext, mac, updated_at`) with CAS `revision` and 0 plaintext cookie files.
6. **AC-6 (GHSA-92q4, URL Schemes, Import Guards & `confirm=true`):** Confine MCP downloads to download root (`~/Downloads/omnia-notebooklm` or configured root) blocking traversal/symlinks/junctions/all 18 sensitive dirs & 18 sensitive files + mismatched audio extensions; reject non-`http(s)` schemes (`file://`, `javascript:`, `data:`, `ftp:`) on single AND bulk adds before any RPC; enforce `O_CREAT|O_EXCL` SHA-256 `import_guards/`; enforce `confirm=true` (strict JSON boolean) on all 14 gates (`notebook_delete`, `source_delete`, `source_sync_drive`, `chat_delete`, `studio_create`, `studio_delete`, `studio_revise`, `batch(delete|studio)`, `pipeline(run)` always, `share_batch`, `share_public`(enable), `label_delete`, `cleanup_data`, `report_generate`).
7. **AC-7 (Rust Engine):** `omnia-notebook::remote` `#![forbid(unsafe_code)]`, 0 new workspace crates, offline/locked clippy + tests green.
8. **AC-8 (Studio HTTP):** All `/api/v5/notebooklm/*` routes live with loopback Host/Origin parity, 405 handling, and redacted responses.
9. **AC-9 (Omnia CLI/TUI/MCP/Agent):** `omnia notebook`, TUI `/notebook`, 16th MCP tool `omnia_notebook <= 800 B` + Resources, `omnia-agent` `omnia_notebook_query` backed by real store + `ASU5Oe`.
10. **AC-10 (UI-v5 Atelier):** `AtelierView.tsx` + `CloudNotebookLmDrawer.tsx` Cloud Sync, Deep Research, Remote Studio, 4-Lane Auth Doctor (`saved_http`, `post_rotate_http`, `fresh_cdp_http`, `inpage_cdp_fetch`), `EylDcb` quota pill preserving pre-existing dirty `ui-v5/` edits.
11. **AC-11 (`agy-fast` v0.29.0):** `notebook_studio` (`<= 850 B`, 0 eager tokens) + `agy://notebook/library`, dual-path fallback, `research_vault` + `canvas_studio` `notebook_dossier`, 3 secret-path firewalls, CLI/WebUI (`/api/v1/notebook/*`)/TUI parity, atomic install preserving dirty `super_engine.rs`.
12. **AC-12 (4-Host Skills & 3x Cleanroom):** Bilingual `notebooklm-studio` + `tri-target-unified-bridge` (28 unified MCP tools = 16 Omnia + 12 agy-fast lazy, 13-row matrix, 27 global Antigravity / 31 canonical Omnia workspace skills) byte-identical across all 4 host skill roots, strict skill/secret audits green, 3x zero-finding distinct-reviewer audits.
