//! Pure-Rust (`#![forbid(unsafe_code)]`) remote Google NotebookLM client, wire parsers,
//! zero-plaintext CredMan-backed encrypted vault, loopback CDP driver, 4-Lane Auth Replay
//! Forensics, GHSA-92q4 hardened downloads, curated library registry, and bidirectional
//! Local Atelier <-> Cloud synchronization.

pub mod auth;
pub mod cdp;
pub mod client;
pub mod constants;
pub mod crypto;
pub mod download;
pub mod registry;
pub mod research;
pub mod studio;
pub mod sync;
pub mod upload;
pub mod wire;

pub use auth::{
    classify_auth_replay_lanes, cookie_applies_to_base, cookies_for_base,
    cookies_for_download_host, extract_page_tokens, format_cookie_header, parse_cookie_string,
    parse_cookies_json, parse_set_cookie_header, rotate_google_cookies, run_auth_replay_forensics,
    upsert_cookie, validate_required_cookies, AuthBundle, AuthForensicsOptions, AuthManager,
    AuthRecoveryBudget, AuthReplayDiagnosis, AuthReplayForensicsReport, AuthReplayLaneResult,
    CookieEntry, CookieRotationLimiter, CookieRotationResult, PageTokens,
    AUTH_RECOVERY_COOLDOWN_SECS, AUTH_RECOVERY_MAX_FAILURES, ROTATE_COOKIES_COOLDOWN_SECS,
};
pub use cdp::{
    build_cdp_launch_args, candidate_chromium_paths, cdp_fetch_batchexecute,
    discover_chromium_browser, discover_page_ws_url, extract_tokens_over_cdp, is_loopback_ws_url,
    launch_cdp_browser, launch_cdp_browser_with_binary, parse_devtools_port_line, CdpBrowserGuard,
    CdpExtractedTokens, CdpFetchResponse, CdpSession, CDP_LOOPBACK_HOST,
};
pub use client::{
    parse_retry_after_header, CachedConversationTurn, ConfirmAction, ConfirmGate,
    ConversationCache, ConversationCacheStats, RemoteClientConfig, RemoteNotebook,
    RemoteNotebookClient, RemoteNotebookSummary, RemoteQueryResponse, RemoteSourceFulltext,
    RemoteSourceGuide, RemoteSourceSummary, SuggestedTopic,
};
pub use constants::{
    client_context_json, enterprise_path_prefix, is_enterprise_base_url, is_notebooklm_url,
    is_replay_safe_read_rpc, is_supported_upload_extension, is_transient_media_extension,
    is_valid_override_token, parse_rpc_overrides_text, resolve_notebooklm_home, CodeMapper,
    RpcCatalog, RpcMethodSpec, RpcOverridesFile,
    BATCHEXECUTE_PATH, DEFAULT_BL, DEFAULT_BL_ENTERPRISE, ENTERPRISE_CLOUD_BASE_URL,
    ENTERPRISE_VERTEX_BASE_URL, ENV_NOTEBOOKLM_HOME, LEGACY_BASE_URL, PERSONAL_BASE_URL,
    QUERY_PATH, REPLAY_SAFE_READ_RPCS, REQUIRED_COOKIES, ROTATE_COOKIES_BODY, ROTATE_COOKIES_URL,
    RPC_METHOD_SPECS, SUPPORTED_UPLOAD_EXTENSIONS, TRANSIENT_MEDIA_EXTENSIONS, USER_AGENT,
};
pub use crypto::{
    atomic_write_bytes, base64_decode, base64_encode, build_envelope_aad, constant_time_eq,
    decrypt_envelope, dek_target_name, encrypt_envelope, hex_decode, hex_encode, hmac_sha256,
    reject_symlink_or_reparse, validate_profile_slug, CredentialVault, DekKeyProvider,
    EncryptedEnvelope, EncryptedSecretPayload, InMemoryKeyProvider, LoadedVaultProfile,
    OsCredManKeyProvider, ProfileMetadata, CREDENTIAL_CIPHER_SUITE, CREDENTIAL_ENVELOPE_VERSION,
    DEK_CREDENTIAL_TARGET_PREFIX, MAX_CREDENTIAL_ENVELOPE_BYTES,
};
pub use download::{
    resolve_download_root, sanitize_download_basename, validate_audio_extension,
    validate_download_path, DownloadArtifactReceipt, BLOCKED_DOWNLOAD_DIRS,
    BLOCKED_SENSITIVE_FILES, ENV_DOWNLOAD_DIR,
};
pub use registry::{
    is_uuid_fast, search_registry_entries, AddRegistryEntryInput, CuratedRegistry,
    RegistryDocument, RegistryEntry, RegistrySearchHit, ToolProfile, ToolProfileFilter,
    UpdateRegistryEntryInput, MINIMAL_PROFILE_ACTIONS, REGISTRY_SCHEMA_VERSION,
    STANDARD_PROFILE_ACTIONS,
};
pub use research::{
    annotate_cited_sources, derive_cited_source_positions, extract_urls_ordered,
    filter_sources_for_import, parse_bibliography_urls, parse_citation_numbers,
    GuardedImportOutcome, ImportGuardState, ResearchDiscoveredSource, ResearchImportGuard,
    ResearchPollResult, ResearchStartReceipt, NO_RESEARCH_GRACE_SECONDS,
};
pub use studio::{
    build_artifact_generation_payloads, extract_interactive_report_elements, is_mind_map_json,
    parse_studio_artifact_row, render_interactive_report_markdown, InteractiveReportElementRef,
    NativePassageHit, NativeSourceSearchResult, RemoteCollection, RemoteCollaborator,
    RemoteExportReceipt, RemoteLabel, RemoteMindMap, RemoteNote, RemoteShareStatus,
    RemoteStudioArtifact, UsageQuotaSnapshot, UsageQuotaWindow,
};
pub use sync::{
    pull_remote_notebook_to_local, push_local_notebook_to_remote, PullSyncReport, PullSyncRequest,
    PushSyncReport, PushSyncRequest, PushedSourceReceipt,
};
pub use upload::{
    sanitize_upload_filename, validate_remote_source_url, validate_upload_bytes_admission,
    validate_upload_file_admission, AddedRemoteSource,
};
pub use wire::{
    apply_ai_marker, build_batchexecute_body, extract_present_rpc_ids, extract_rpc_result,
    extract_text_from_blocks, extract_user_message, grpc_code_name, normalize_studio_status,
    parse_batchexecute_response, parse_streamed_query_chunks, percent_encode_component,
    resolve_source_type_name, source_type_code, studio_artifact_id, studio_download_url,
    studio_download_url_for_format, studio_slide_deck_urls, studio_type_name, CitationReference,
    CitedTable, ExtractedRpcResult, StreamedQueryAccumulator, StreamedQueryChunk,
    StreamedQueryParseResult, TrustProvenance, WireError, ANTI_XSSI_PREFIX,
    DEFAULT_AI_MARKER_PREFIX,
};
