# Omnia Complete Requirements Archive — Cryptographic Source Provenance & Zero-Gap Denominator Index

> **Deterministic Cryptographic Ledger (`Steer #26` + `Steer #29` + `Steer #30/#30B` + `Steer #31` + `Steer #32`)**: Every byte size, line count, and full 64-character SHA-256 digest below was measured directly from live disk bytes inside `docs/omnia-complete-requirements-archive/` and companion `docs/research/` SOTA dossiers.
>
> **Self-Hash Transparency Note**: This archive contains **`53` files in total** (`52` hashed sibling files enumerated below + `SOURCE_PROVENANCE_INDEX.md` itself). Because SHA-256 preimage resistance makes embedding a file's own digest inside itself mathematically impossible, `SOURCE_PROVENANCE_INDEX.md` is verified externally via Git object hashes and release receipts.

---

## 1. Archive Volume Summary (`52` Hashed Sibling Files + `1` Index = `53` Total Archive Files)

| Archive Group | Files | Total Bytes | Text Lines | Binary Files |
|---|---:|---:|---:|---:|
| Root Entry Points (hashed siblings) | `3` | `111,769` | `447` | `0` |
| Complete Corpus Sections (`sections/`) | `9` | `1,067,572` | `8,103` | `0` |
| `Downloads\Omnia` Verbatim PDFs (`downloads-omnia-docs/*.pdf`) | `4` | `18,358,482` | `binary only` | `4` |
| `Downloads\Omnia` Root Markdown Specs (`downloads-omnia-docs/*.md`) | `3` | `1,644,498` | `5,504` | `0` |
| `Downloads\Omnia` `htmustc-proxy` Docs (`downloads-omnia-docs/htmustc-proxy-docs/*.md`) | `11` | `150,069` | `2,693` | `0` |
| 22-Shard Mega Deep-Read Corpus (`deep-read-shards/`) | `22` | `1,511,909` | `8,131` | `0` |
| **Subtotal (`52` Hashed Sibling Files)** | **`52`** | **`22,844,299`** | **`24,878`** | **`4`** |
| **Grand Total Archive Footprint (incl. `SOURCE_PROVENANCE_INDEX.md`)** | **`53`** | **See Git / receipt for index size** | **All text files pure UTF-8 LF** | **`4` verbatim PDFs** |
| **Companion Completed SOTA Research Dossiers (`../research/*.md`)** | **`6`** | **`752,687`** | **`3,025`** | **`0`** |

---

## 2. Complete Per-File SHA-256 Provenance Tables (`52` Hashed Sibling Files + `6` Completed Research Dossiers = `58` Total Verified Rows)

### 2.1 Root Entry Points (`3` Hashed Siblings + `SOURCE_PROVENANCE_INDEX.md`)

| # | Relative Archive Path | Bytes | Lines | Full SHA-256 Digest |
|---:|---|---:|---:|---|
| 01 | [`README.md`](README.md) | `19,224` | `106` | `87292143d0403333a7b65ba1f83df7937e33c7fcf4533484b79cf5da336a1ae4` |
| 02 | [`MASTER_USER_REQUIREMENTS.md`](MASTER_USER_REQUIREMENTS.md) | `57,062` | `160` | `641dc9cc84cddb46e97ff995deeda62dc29f04e048d878dcca4425eb515dcd5c` |
| 03 | [`MANIFEST_DOWNLOADS_OMNIA.md`](MANIFEST_DOWNLOADS_OMNIA.md) | `35,483` | `181` | `90e821b5b97b7d12efe028615996d42ae58c60d17f544b59670519fe48e1bea9` |
| **Σ** | **Group Subtotal (`3` files)** | **`111,769`** | **`447`** | **All verified on disk** |

### 2.2 Complete Corpus Archive Sections (`sections/` — `9` Files)

| # | Relative Archive Path | Bytes | Lines | Full SHA-256 Digest |
|---:|---|---:|---:|---|
| 01 | [`sections/01_ANTIGRAVITY_C_BRAIN_AND_ACTIVE_SESSIONS.md`](sections/01_ANTIGRAVITY_C_BRAIN_AND_ACTIVE_SESSIONS.md) | `291,064` | `3,164` | `4f0d6172bbb04deba107f986e3fa267ec2a1084864e8ce0474b47dfd7a3fdb41` |
| 02 | [`sections/02_ANTIGRAVITY_E_BRAIN_AND_GEMINI_SHARES.md`](sections/02_ANTIGRAVITY_E_BRAIN_AND_GEMINI_SHARES.md) | `373,879` | `2,546` | `30b754439061830d4dc2c02f9cc11cf37cfcae666898876d7d0867b1969eb88c` |
| 03 | [`sections/03_HISTORICAL_CODEX_ALL_THREADS.md`](sections/03_HISTORICAL_CODEX_ALL_THREADS.md) | `170,698` | `761` | `6ea7a66a854d97122b75f59f70fe2b43189372694af1d8f3cf1f5ddfe3dddc4a` |
| 04 | [`sections/04_HISTORICAL_CLAUDE_ALL_SESSIONS.md`](sections/04_HISTORICAL_CLAUDE_ALL_SESSIONS.md) | `74,350` | `380` | `7bb8dee992c5c249e2f64d78df17a94a04842afe144b7411f137ee77bd8d5f09` |
| 05 | [`sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md`](sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md) | `92,188` | `922` | `c1de0485db90eeb2422698d657c56b0a2ae5ed999f830d5c025febf092bc6535` |
| 06 | [`sections/06_STEER29_GITHUB_600REPOS_AND_PERSONALIZED_DNA.md`](sections/06_STEER29_GITHUB_600REPOS_AND_PERSONALIZED_DNA.md) | `15,890` | `87` | `327f7e90d626c31f73c305f717b5f1825500bc5b4da13f6fce3c2b1b6d6c21e8` |
| 07 | [`sections/07_STEER30_GITHUB_900REPOS_WAVE2_SEARCH_MEM_OS_CALC_DESIGN.md`](sections/07_STEER30_GITHUB_900REPOS_WAVE2_SEARCH_MEM_OS_CALC_DESIGN.md) | `20,729` | `120` | `f59728496474fd91620d2d3864d52567aba9b0130565e4871316efdc30f7dc8b` |
| 08 | [`sections/08_STEER31_TRI_TARGET_DEEP_CROSS_INTEGRATION.md`](sections/08_STEER31_TRI_TARGET_DEEP_CROSS_INTEGRATION.md) | `13,399` | `57` | `664868b78402e92107d4b35e2d93f3110eae3a48aa21cd7c4d8d177d24eed826` |
| 09 | [`sections/09_STEER32_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY.md`](sections/09_STEER32_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY.md) | `15,375` | `66` | `74cf6401e7917c62b0c1d1d6fe02c33c00002374245df6ad6938533866ec43c9` |
| **Σ** | **Group Subtotal (`9` files)** | **`1,067,572`** | **`8,103`** | **All verified on disk** |

### 2.3 Archived `Downloads\Omnia` Verbatim PDFs (`downloads-omnia-docs/*.pdf` — `4` Files)

| # | Relative Archive Path | Bytes | Lines | Full SHA-256 Digest |
|---:|---|---:|---:|---|
| 01 | [`downloads-omnia-docs/Collatz Conjecture Mathematical Analysis.pdf`](<downloads-omnia-docs/Collatz Conjecture Mathematical Analysis.pdf>) | `2,884,892` | `binary (PDF)` | `12467521597f13a3d49677b1ee361c053b04aa894ed2cfbdf93577de1b6a0fa9` |
| 02 | [`downloads-omnia-docs/Khởi động và Quy trình Omnia.pdf`](<downloads-omnia-docs/Khởi động và Quy trình Omnia.pdf>) | `2,326,494` | `binary (PDF)` | `82de4f09c8fd7cbf8e53619c2846b51d71c78bc184773411501d6463993bb8d5` |
| 03 | [`downloads-omnia-docs/Lựa Chọn Rust Hay C++ Cho App.pdf`](<downloads-omnia-docs/Lựa Chọn Rust Hay C++ Cho App.pdf>) | `10,199,054` | `binary (PDF)` | `489e5fe3c1c95f78bd404bb10ef2e769896a28bb2872c7989a2490d86a2f4d07` |
| 04 | [`downloads-omnia-docs/The P Versus NP Problem.pdf`](<downloads-omnia-docs/The P Versus NP Problem.pdf>) | `2,948,042` | `binary (PDF)` | `a60be34d9c9d253546f832c7ff9e74c7144a2dcddda48a3c4c9b51b47ea79135` |
| **Σ** | **Group Subtotal (`4` files)** | **`18,358,482`** | **`binary (PDF)`** | **All verified on disk** |

### 2.4 Archived `Downloads\Omnia` Root Markdown Specs (`downloads-omnia-docs/*.md` — `3` Files)

| # | Relative Archive Path | Bytes | Lines | Full SHA-256 Digest |
|---:|---|---:|---:|---|
| 01 | [`downloads-omnia-docs/App Codex Desktop Siêu Nhẹ.md`](<downloads-omnia-docs/App Codex Desktop Siêu Nhẹ.md>) | `248,836` | `226` | `c41545799f3fd6c7561f0dd4e8a7959d041da3f1a1dacb03133ea61355530aa9` |
| 02 | [`downloads-omnia-docs/Khởi động và Quy trình Omnia.md`](<downloads-omnia-docs/Khởi động và Quy trình Omnia.md>) | `588,108` | `4,929` | `d94127f8e14b8e85b0a640df460f8d27c88087992baede65760796d33ed8f7b7` |
| 03 | [`downloads-omnia-docs/Xếp Hạng Desktop Agent Harness.md`](<downloads-omnia-docs/Xếp Hạng Desktop Agent Harness.md>) | `807,554` | `349` | `9fb1ce7a41fb16a9737dd74291a57898e3f59e70fee72cd1924ab01855ec7655` |
| **Σ** | **Group Subtotal (`3` files)** | **`1,644,498`** | **`5,504`** | **All verified on disk** |

### 2.5 Archived `Downloads\Omnia` `htmustc-proxy` Specification Suite (`downloads-omnia-docs/htmustc-proxy-docs/*.md` — `11` Files)

| # | Relative Archive Path | Bytes | Lines | Full SHA-256 Digest |
|---:|---|---:|---:|---|
| 01 | [`downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_GET_COOKIE.md`](downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_GET_COOKIE.md) | `4,867` | `89` | `4947fc82552b3e06db3495011763fddb9ef5e04d6bd21cdb058b5a9627c73ef4` |
| 02 | [`downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_PRICING.md`](downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_PRICING.md) | `6,656` | `120` | `d808519fb265f68f777b18f034d59dd2dd7bbcecb297aa4c806dd44d42e24bbc` |
| 03 | [`downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_PROVIDER.md`](downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_PROVIDER.md) | `9,728` | `146` | `8badb753b96c1c876f896f2c695962f14cb6d1c91f405a7dd838c2b273fba032` |
| 04 | [`downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_SETUP.md`](downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_SETUP.md) | `10,882` | `234` | `47ee9da718b6c9f919eceb3db222edd8b11b074e42dedd69c0884a9cd0566146` |
| 05 | [`downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_WORKER_DESIGN.md`](downloads-omnia-docs/htmustc-proxy-docs/CAPCUT_WORKER_DESIGN.md) | `16,313` | `225` | `5d52afd60887436d1b18ee0395c324a02d02945f3cca4750f8654c8ced12451b` |
| 06 | [`downloads-omnia-docs/htmustc-proxy-docs/DEEPGRAM_PROVIDER.md`](downloads-omnia-docs/htmustc-proxy-docs/DEEPGRAM_PROVIDER.md) | `29,917` | `540` | `d6425d7dc3680a5876be32b556d31648ecc03cc04c6eb5a08afabbdf6c44f9c4` |
| 07 | [`downloads-omnia-docs/htmustc-proxy-docs/FOLLOWUPS-2026-09.md`](downloads-omnia-docs/htmustc-proxy-docs/FOLLOWUPS-2026-09.md) | `7,735` | `125` | `e058562b72c272128d56d85b430dae5c8359078132e2e93a897e0434953bc231` |
| 08 | [`downloads-omnia-docs/htmustc-proxy-docs/PLAN-UPGRADE-2026-09.md`](downloads-omnia-docs/htmustc-proxy-docs/PLAN-UPGRADE-2026-09.md) | `28,055` | `424` | `a0dd72c69e16e22ab433f675d516cddb13d0dada7d7cb50331222b5f769740a2` |
| 09 | [`downloads-omnia-docs/htmustc-proxy-docs/PROMPTS-FOR-EXECUTOR.md`](downloads-omnia-docs/htmustc-proxy-docs/PROMPTS-FOR-EXECUTOR.md) | `13,418` | `308` | `b11a602463ec74fc83be15b2e4fac2fbc3170553f99bcd9915890dc75b0d4e52` |
| 10 | [`downloads-omnia-docs/htmustc-proxy-docs/SRS.md`](downloads-omnia-docs/htmustc-proxy-docs/SRS.md) | `20,766` | `437` | `4b3189a78fe52055907354bed2d64d91f4d6f577021700c08ce3765e1c69360d` |
| 11 | [`downloads-omnia-docs/htmustc-proxy-docs/T1.7-TRUST_PROXY.md`](downloads-omnia-docs/htmustc-proxy-docs/T1.7-TRUST_PROXY.md) | `1,732` | `45` | `12d652e255407c8782142847ffb026ef719a39d39e1836dad7fbe6b972ac8512` |
| **Σ** | **Group Subtotal (`11` files)** | **`150,069`** | **`2,693`** | **All verified on disk** |

### 2.6 Archived 22-Shard Mega Deep-Read Corpus (`deep-read-shards/` — `22` Files)

| # | Relative Archive Path | Bytes | Lines | Full SHA-256 Digest |
|---:|---|---:|---:|---|
| 01 | [`deep-read-shards/01_session_066f4171.md`](deep-read-shards/01_session_066f4171.md) | `33,325` | `184` | `0dcd6fe279311aa8f3abadec094cf91543f7b1ceac490ac3ee0fc56da6c08133` |
| 02 | [`deep-read-shards/02_session_28bd73cd.md`](deep-read-shards/02_session_28bd73cd.md) | `61,730` | `264` | `23d5331df244553ec8cc063925257df6bbfc7c46f6accb8893b6bb444e2a329e` |
| 03 | [`deep-read-shards/03_agy_fast_rust_deep_audit.md`](deep-read-shards/03_agy_fast_rust_deep_audit.md) | `74,180` | `444` | `8adf241308afc3e2bb498fd5af979605fe1fe8c7ae2c677b3ef42b64cdf256e7` |
| 04 | [`deep-read-shards/04_agy_config_skills_hooks.md`](deep-read-shards/04_agy_config_skills_hooks.md) | `47,320` | `287` | `18cec8b3b00e4d3a701802c532d88739b81b2dd5131fb477e910ac0eb402821b` |
| 05 | [`deep-read-shards/05_downloads_md_part1.md`](deep-read-shards/05_downloads_md_part1.md) | `31,259` | `169` | `8e8b35cc9416280e9814a056a19ac6cbe5124389b9d57c7c418614a2aaa46767` |
| 06 | [`deep-read-shards/06_downloads_md_pdfs_part2.md`](deep-read-shards/06_downloads_md_pdfs_part2.md) | `42,540` | `218` | `78e80504c9f5eadfa287c211ba888a939b233209a6fddbe170ff0b78bd30ea3b` |
| 07 | [`deep-read-shards/07_downloads_omnia_and_proxy.md`](deep-read-shards/07_downloads_omnia_and_proxy.md) | `51,890` | `267` | `dcaa39cb814254ea311cb8d946ca61c91297e94af19659ab613f6847ca691f96` |
| 08 | [`deep-read-shards/08_km_omnia_docs_schema_design.md`](deep-read-shards/08_km_omnia_docs_schema_design.md) | `121,981` | `628` | `2c8a674fec57b3973dbba31b758fec760e4cecd934b8b567a7cd808c8ffba7af` |
| 09 | [`deep-read-shards/09_km_omnia_rust_harness.md`](deep-read-shards/09_km_omnia_rust_harness.md) | `60,066` | `332` | `e9ac8aef4672c6d970b60418d1906272986272f6f0695aea624a0d6d60ec4273` |
| 10 | [`deep-read-shards/10_km_omnia_rust_browser_computer_dl.md`](deep-read-shards/10_km_omnia_rust_browser_computer_dl.md) | `55,222` | `211` | `68865140b0aad535d2aa1394d6062cc8d24e002ab56e73437b8d96181f644a77` |
| 11 | [`deep-read-shards/11_km_omnia_tauri_backend_branches.md`](deep-read-shards/11_km_omnia_tauri_backend_branches.md) | `68,441` | `308` | `57f7d6e77cbf70d48f46b95e5a5871795dec921babf11db9f0a1f32143f660d0` |
| 12 | [`deep-read-shards/12_km_omnia_src_agent_domain.md`](deep-read-shards/12_km_omnia_src_agent_domain.md) | `179,080` | `728` | `1d9c42a6d25631e3c2c8f6057afd212c5f3a3c4af33d8bb70a02aca63260f33a` |
| 13 | [`deep-read-shards/13_km_omnia_src_features_a_l_styles.md`](deep-read-shards/13_km_omnia_src_features_a_l_styles.md) | `127,388` | `668` | `a6723966ae28b6071dfb25b665f2f799f4499f34caed0f82d53d8a88e7274344` |
| 14 | [`deep-read-shards/14_egemini_brain_0_4.md`](deep-read-shards/14_egemini_brain_0_4.md) | `47,775` | `280` | `854c966e23b7a32cbbd54af28468d0451f3ad4e89b660e3844f9b358780c168c` |
| 15 | [`deep-read-shards/15_egemini_brain_5_9.md`](deep-read-shards/15_egemini_brain_5_9.md) | `80,079` | `282` | `58d9973c81a21e9a8160a9145bb153e522c873cf3884499b84e8c541e9146fc6` |
| 16 | [`deep-read-shards/16_egemini_brain_a_f.md`](deep-read-shards/16_egemini_brain_a_f.md) | `36,732` | `230` | `22c6a0dbf5f28c3e5a06c2358fd842033f00024cfdfab8dc7626255a2355e05f` |
| 17 | [`deep-read-shards/17_egemini_config_and_c_brain.md`](deep-read-shards/17_egemini_config_and_c_brain.md) | `37,676` | `208` | `8d044b32034fb916be6a2b1fc59e6fa8d027de23139c9f14c83f3ff8ca6dc467` |
| 18 | [`deep-read-shards/18_chatgpt_gemini_notebook.md`](deep-read-shards/18_chatgpt_gemini_notebook.md) | `55,169` | `289` | `dcfdd37bcfca0b864d8671f9ca284d073d0abdb2f8f951fa25296b71d668d36f` |
| 19 | [`deep-read-shards/19_chatgpt_gdrive_downloader.md`](deep-read-shards/19_chatgpt_gdrive_downloader.md) | `54,961` | `216` | `5397e5a8a19b5a053989f872924847a21e19beeadc3b5e4ae1ffe402ac7cc3da` |
| 20 | [`deep-read-shards/20_km_omnia_features_m_z.md`](deep-read-shards/20_km_omnia_features_m_z.md) | `108,457` | `1,107` | `02a49fd307eb51418ef7c0a16a94c44cbbfb75d4816a619aa79cce3e07779ac6` |
| 21 | [`deep-read-shards/21_km_omnia_scripts_tests.md`](deep-read-shards/21_km_omnia_scripts_tests.md) | `95,571` | `641` | `b56583298527a5e61a3dbabce63be83fc677d8b719553d1fafacb4cd7663ac4e` |
| 22 | [`deep-read-shards/22_omnia_current_baseline.md`](deep-read-shards/22_omnia_current_baseline.md) | `41,067` | `170` | `ece840dcfa68e967c0bfdc4ad0f5a9ea17a41429755571b5c53fd79798dcead9` |
| **Σ** | **Group Subtotal (`22` files)** | **`1,511,909`** | **`8,131`** | **All verified on disk** |

### 2.7 Companion Completed SOTA Research Dossiers (`../research/` — `6` Files Verified on Disk)

| # | Relative Archive Path | Bytes | Lines | Full SHA-256 Digest |
|---:|---|---:|---:|---|
| 01 | [`../research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md`](../research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md) | `116,804` | `422` | `f0a2805c37fb4b88a33c99900f62dac8d670234ad5e9f29eddf2bacde359a10e` |
| 02 | [`../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md`](../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md) | `118,451` | `540` | `d358bfe5cf91049e83b9f61702062d1e67693f23702bb7e5c94124b8f8c263e0` |
| 03 | [`../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md`](../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md) | `120,176` | `466` | `1eb124aed81ed78097f1251e85ff80863a855ff66f93531e0cbf3c40d93cb97f` |
| 04 | [`../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md`](../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md) | `177,584` | `700` | `f73335f98bb0492964ca7c001a77fc6619b77b0b8e3fdc1d4565d4bf7bc9d0ab` |
| 05 | [`../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md`](../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md) | `186,224` | `733` | `e5bb2aaffcb5f054ac64eb86f0bcd152f22f2ef6bae649df8c9eaf6a3c7de737` |
| 06 | [`../research/SOTA_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY_ARCHITECTURE.md`](../research/SOTA_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY_ARCHITECTURE.md) | `33,448` | `164` | `3ca1d1440fc78bbc82922d83e0c21cbe9f554ce8dc5e1faca0c4d4a719f9aedb` |
| **Σ** | **Group Subtotal (`6` files)** | **`752,687`** | **`3,025`** | **All verified on disk** |

---

## 3. Cross-Source Zero-Gap Denominator Reconciliation Proof

This table proves **100% numerator/denominator closure** across every authorized historical and active Omnia prompt corpus, specification folder, companion repository, Wave 1+2A+2B GitHub 1,830-slot SOTA sweeps (`1,519` unique repos / `120` READMEs), Steer #31 Deep Tri-Target Cross-Integration (`214acb4`), Steer #32 Long-Horizon Continuity & 4-Layer Pure-Rust LSM Context-Memory Kernel (`26` unified MCP tools, `30/30` Omnia / `26` global `agy` skills), and `[B]` deferred/rejected requirement class.

| # | Source Corpus / Host Surface | Expected Denominator | Archived Numerator | Gap | Authoritative Archive Location(s) |
|---:|---|---|---|---:|---|
| 1 | **Antigravity `C:` Brain (Desktop + CLI)** | `20` user sessions / `273` `USER_INPUT` turns (`15` desktop `268` + `5` CLI `5`), `42` media refs (`761c8ffe` `24`, `0f76c0f5` `3`, `066f4171` `34`, `28bd73cd` `35`, `58fe57a6` `137`, + `15` other sessions) | `20/20` sessions, `273/273` turns, `42/42` media refs | `0` | [`sections/01_ANTIGRAVITY_C_BRAIN_AND_ACTIVE_SESSIONS.md`](sections/01_ANTIGRAVITY_C_BRAIN_AND_ACTIVE_SESSIONS.md), [`deep-read-shards/01_session_066f4171.md`](deep-read-shards/01_session_066f4171.md), [`deep-read-shards/02_session_28bd73cd.md`](deep-read-shards/02_session_28bd73cd.md) |
| 2 | **Antigravity `E:` Brain + `133`-Turn Gemini Share `1f2021de30e9`** | `22` user sessions / `183` turns (`278` subdirs / `277` UUID dirs; `E_cli` `7`/`28` strict subset) + `133`-turn Gemini Share (`488` thinking, `146` queries, `532` citations, `760` unique URLs / `238` domains, `6` audit fixes, `8`-module map) + `389` `deep-*` slugs (`887a06f320df3d95`) + `33` monitored Codex threads / `8` digests | `22/22` sessions, `183/183` turns, `133/133` share turns, `389/389` slugs, `33/33` threads | `0` | [`sections/02_ANTIGRAVITY_E_BRAIN_AND_GEMINI_SHARES.md`](sections/02_ANTIGRAVITY_E_BRAIN_AND_GEMINI_SHARES.md), [`deep-read-shards/14_egemini_brain_0_4.md`](deep-read-shards/14_egemini_brain_0_4.md)..[`17_egemini_config_and_c_brain.md`](deep-read-shards/17_egemini_config_and_c_brain.md) |
| 3 | **Historical Codex (Pre- & Post-Nov-12 + Goals + HTMusTC + URLs)** | `46` pre-Nov-12 roots (`124` Flagship `01a1bce9` + `45` other roots; `956` rollouts, `912` children, `464` pre-Nov-12 root prompts) + `3` post-Nov-12 human roots (`01a1d643` `10`, `01a1d505` `5`, `01a1bb7b` `31` = `46` entries across `+162` active files incl. `18` AGY `codex_exec` children) + `18` `goals_1.sqlite` rows (`100%` `token_budget IS NULL`) + `HTMusTC` `6e51d544` + `103 + 9` URLs + `9` tools + `16` top-20 + `9` HCMUT PDFs + `K-Dense-AI` (`6`) & `NVIDIA` (`500 -> 13`) | `46/46` pre-Nov-12 roots, `124/124` flagship, `3/3` post-Nov-12 roots, `18/18` goals, `112/112` URLs | `0` | [`sections/03_HISTORICAL_CODEX_ALL_THREADS.md`](sections/03_HISTORICAL_CODEX_ALL_THREADS.md) |
| 4 | **Historical Claude (CLI + Desktop)** | `53` root files (`341` `.jsonl`, `66,442` records): `46` non-empty sessions / `367` human prompts (`179` typed + `188` `<task-notification>`), `3` zero-prompt helpers, `4` timelines, `9` subagent rollups (`287`), Desktop AppData (`7` logs, `8` `Claude-Data`, `53` metadata JSONs) | `53/53` root files, `46/46` sessions, `367/367` human prompts, `9/9` rollups (`287/287`) | `0` | [`sections/04_HISTORICAL_CLAUDE_ALL_SESSIONS.md`](sections/04_HISTORICAL_CLAUDE_ALL_SESSIONS.md) |
| 5 | **`C:\Users\khang\Downloads\Omnia`** | `3,362` files / `207,255,348` bytes (`18` primary docs + `3,344` reconciled: `4` `.exe`, `6` unread live `data/`/`config.yaml`, `249` `dist/`, `65` `.git/`, `55` retired C++20, `2` `__pycache__`, `3` stray junk, `2,960` upstream/reconciled source files) | `18/18` primary docs archived (`4` verbatim PDFs + `3` root MDs + `11` proxy docs) + `3,344/3,344` reconciled (`3,362/3,362` total) | `0` | [`MANIFEST_DOWNLOADS_OMNIA.md`](MANIFEST_DOWNLOADS_OMNIA.md), [`downloads-omnia-docs/`](downloads-omnia-docs/), [`sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md`](sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md), [`deep-read-shards/05_downloads_md_part1.md`](deep-read-shards/05_downloads_md_part1.md)..[`07_downloads_omnia_and_proxy.md`](deep-read-shards/07_downloads_omnia_and_proxy.md) |
| 6 | **`E:\Users\khang\Documents\ChatGPT`** | `Gemini Notebook` (`7` phases) + `Google Drive Downloader` (`9` phases, `74` files) | `7/7` Notebook phases + `9/9` Downloader phases (`74/74` files) | `0` | [`sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md`](sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md), [`deep-read-shards/18_chatgpt_gemini_notebook.md`](deep-read-shards/18_chatgpt_gemini_notebook.md), [`deep-read-shards/19_chatgpt_gdrive_downloader.md`](deep-read-shards/19_chatgpt_gdrive_downloader.md) |
| 7 | **`khangmacphuc/omnia` & `D:\Omnia\docs\`** | `khangmacphuc/omnia`: `2,110` files across `3` branches (`16` pillars, `v1–v21` `4,545`-L schema, `45` JSON schemas, `8` ADRs, `40` provider faults, `74` git faults, `96` sources); `D:\Omnia\docs\`: `56` pre-Steer-#26 authoritative docs | `2,110/2,110` companion files audited + `56/56` `D:\Omnia\docs\` mapped | `0` | [`sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md`](sections/05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md), [`deep-read-shards/08_km_omnia_docs_schema_design.md`](deep-read-shards/08_km_omnia_docs_schema_design.md)..[`22_omnia_current_baseline.md`](deep-read-shards/22_omnia_current_baseline.md) |
| 8 | **Steer #29 Wave-1 GitHub `600`-Repo SOTA Sweep + Standing User DNA (`Omnia v5.3.0` `33b4e8b` + `agy` + `agy-fast v0.26.0` `0e768724`)** | `20` keywords × `30` + `30` Mega-Star UI/UX (`630` slots / `614` unique / `46` READMEs) + `8` Standing User DNA Principles + `artifact_inspect` | `630/630` repo slots, `46/46` READMEs, `8/8` DNA principles (`3/3` cleanroom PASS) | `0` | [`sections/06_STEER29_GITHUB_600REPOS_AND_PERSONALIZED_DNA.md`](sections/06_STEER29_GITHUB_600REPOS_AND_PERSONALIZED_DNA.md), [`../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md`](../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md), [`../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md`](../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md), [`../../.agents/skills/user-standing-profile/SKILL.md`](../../.agents/skills/user-standing-profile/SKILL.md) |
| 9 | **Verification Q&A + Steer #30/#30B Wave-2A/2B GitHub `1,200`-Repo SOTA Sweep (`Omnia v5.4.0` `9db412f9` + `agy-fast v0.27.0` `af5aad7c`)** | `3` verbatim prompts + `30` Wave-2A (`900` slots / `734` unique / `54` READMEs) + `10` Wave-2B (`300` slots / `298` unique / `20` READMEs) -> `1,830` Grand Union slots (`1,519` unique / `120` READMEs) + `calc_engine`/`omnia_calc`/4-way RRF `search`/`os_desktop_probe`/WCAG 2.2 `design-audit` + `28/28` skills | `3/3` prompts verbatim, `1,200/1,200` Wave-2 slots (`1,830/1,830` Grand Union), `814/814` Omnia + `186/186` `agy-fast` tests (`3/3` cleanroom PASS) | `0` | [`sections/07_STEER30_GITHUB_900REPOS_WAVE2_SEARCH_MEM_OS_CALC_DESIGN.md`](sections/07_STEER30_GITHUB_900REPOS_WAVE2_SEARCH_MEM_OS_CALC_DESIGN.md), [`../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md`](../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md), [`../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md`](../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md), [`../research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md`](../research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md) |
| 10 | **Steer #31 Deep Tri-Target Cross-Integration (`Omnia v5.5.0` `214acb4` ↔ `agy-fast v0.28.0` ↔ `Antigravity (agy)`)** | Verbatim Steer #31 prompt + `12`-row 3×3 Cross-Parity Matrix + `25` unified MCP tools (`14` `omnia` + `11` lazy `agy-fast_fast`) + `7` native Phase-3 verifiers + `29/29` Omnia / `25` global non-colliding `agy` skills | `1/1` prompt verbatim, `12/12` capabilities mapped, `834/834` passed (`214acb4`), `parityScore=100`, `29/29` skills (`0` drift) | `0` | [`sections/08_STEER31_TRI_TARGET_DEEP_CROSS_INTEGRATION.md`](sections/08_STEER31_TRI_TARGET_DEEP_CROSS_INTEGRATION.md), [`../../.agents/skills/tri-target-unified-bridge/SKILL.md`](../../.agents/skills/tri-target-unified-bridge/SKILL.md) |
| 11 | **Steer #32 Long-Horizon Continuity, `ranxianglei/billion-context` Critical Audit & 4-Layer Pure-Rust LSM Context-Memory Kernel** | Verbatim Steer #32 concept + `ranxianglei/billion-context` audit + 12-system SOTA dossier + Minimal-Canonical-SSOT (`.agents/continuity/` + `<= 2.5 KB` Hydrator) + `STATUS`/`GOAL`/`CHECKPOINT` drift closure (`omnia verify` `7/7`) + `26` unified MCP tools (`+ omnia_context_kernel`) + `30/30` Omnia / `26` global `agy` skills | `1/1` prompt verbatim, `6/6` SOTA dossiers hashed, `30/30` Omnia / `26/26` global `agy` skills (`0` drift), `STATUS`/`GOAL`/`CHECKPOINT` `7/7` PASS | `0` | [`sections/09_STEER32_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY.md`](sections/09_STEER32_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY.md), [`../research/SOTA_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY_ARCHITECTURE.md`](../research/SOTA_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY_ARCHITECTURE.md), [`../../.agents/skills/long-horizon-continuity-and-lsm-memory/SKILL.md`](../../.agents/skills/long-horizon-continuity-and-lsm-memory/SKILL.md) |
| 12 | **`[B]` Full-Fidelity Deferred, Unexecuted, Rejected (`DO_NOT_ADOPT`) & Sensitive-Topic Register** | `13` distinct `[B]` requirement categories (`B-01..B-13`) preserved at `100%` original user intent without omission, filtering, softening, or live secret leaks | `13/13` categories (`B-01..B-13`) documented with exact source locators & honest runtime dispositions | `0` | [`MASTER_USER_REQUIREMENTS.md`](MASTER_USER_REQUIREMENTS.md) §10 |

---

## 4. Synchronized Workspace Traceability Documents & Hygiene Gates

- **Multi-Host Requirements Matrix (`Baseline` + `Steer #1..#32`)**: [`../handoff/USER_PROMPT_REQUIREMENTS_MATRIX.md`](../handoff/USER_PROMPT_REQUIREMENTS_MATRIX.md) (`REQ-V5-14..REQ-V5-22` synced)
- **Additive Steer Intake Queue (`Steer #1..#32`, `ADDITIVE_INTAKE`, `token_budget = NULL`)**: [`../workspace/STEER_QUEUE.md`](../workspace/STEER_QUEUE.md)
- **Prompt & Requirement Index**: [`../workspace/PROMPTS.md`](../workspace/PROMPTS.md)
- **Refreshed Milestone Docs (`omnia verify` `7/7` Clean)**: [`../workspace/STATUS.md`](../workspace/STATUS.md), [`../workspace/GOAL.md`](../workspace/GOAL.md), [`../workspace/CHECKPOINT.md`](../workspace/CHECKPOINT.md)
- **Wave-1 Companion SOTA Dossiers (`630` Slots / `46` READMEs)**: [`../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md`](../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md), [`../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md`](../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md)
- **Wave-2A/2B Companion SOTA Dossiers (`1,200` Slots / `74` READMEs; `1,830` Grand Union)**: [`../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md`](../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md), [`../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md`](../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md), [`../research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md`](../research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md)
- **Steer #32 Companion Continuity & LSM Memory Dossier**: [`../research/SOTA_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY_ARCHITECTURE.md`](../research/SOTA_LONG_HORIZON_CONTINUITY_BILLION_CONTEXT_AND_MEMORY_ARCHITECTURE.md)
- **Steer #29–#32 Cross-Host Skills (`30/30` Omnia / `26` Global `agy` Parity)**: [`user-standing-profile`](../../.agents/skills/user-standing-profile/SKILL.md), [`omni-search-memory-os`](../../.agents/skills/omni-search-memory-os/SKILL.md), [`design-systems-ui-craft`](../../.agents/skills/design-systems-ui-craft/SKILL.md), [`tri-target-unified-bridge`](../../.agents/skills/tri-target-unified-bridge/SKILL.md), [`long-horizon-continuity-and-lsm-memory`](../../.agents/skills/long-horizon-continuity-and-lsm-memory/SKILL.md)
- **Archive Landing Page & Master Compendium**: [`README.md`](README.md), [`MASTER_USER_REQUIREMENTS.md`](MASTER_USER_REQUIREMENTS.md), [`MANIFEST_DOWNLOADS_OMNIA.md`](MANIFEST_DOWNLOADS_OMNIA.md)
- **Mandatory Repository Gates Verified**: `python -B tools/omnia-consolidated-audit/audit.py --repo D:\Omnia --secret-scope all` (`0` secret findings, `0` CRLF/BOM/trailing-whitespace), relative Markdown link check (`0` broken links), `omnia verify` (`7/7` on `STATUS.md`/`GOAL.md`/`CHECKPOINT.md`), and `git diff --check`.
