//! `omnia`: Ultra-lightweight headless Full Native Rust CLI entrypoint.
//!
//! Uses `MiMalloc` global allocator with ZERO GUI, Studio, Downloader, or Notebook
//! dependencies for `<15 ms` cold start, `<30 MB` RSS, and `<10 MB` release binary size.
//!
//! Commands:
//! - `omnia --version` / `-V`
//! - `omnia --profile-startup [--out <json>]`
//! - `omnia run --workspace <dir> --model <id> --base-url <url> [--api-key <key>]
//!     [--wire-api auto|chat|responses|messages|gemini] [--thinking minimal|low|medium|high]
//!     [--output-format stream-json|json|text] [--auto-approve | --approval-mode <mode>]
//!     [--max-turns N] [--timeout-secs S] [--prompt-file <path>] [--trajectory <path>]
//!     [--out <json>] "<prompt>"`
//! - `omnia --acp [--model <id>] [--base-url <url>] [--api-key <key>]`
//! - `omnia rewind --workspace <dir> --turn <n> [--session <id>]`

use anyhow::{bail, Context, Result};
use mimalloc::MiMalloc;
use omnia_agent::{
    default_omnia_data_dir, process_tree_rss_bytes, redact_secrets, resolve_model_endpoint,
    run_acp_http_server, run_acp_stdio_server, run_super_eval, sanitize_windows_path, AgentStore,
    ApprovalMode, FileReadTracker, HarnessEventSink, HarnessStreamEvent, NativeSuperEngine,
    PermissionRule, PermissionsEngine, PluginRegistry, SuperEvalOptions, TurnCheckpointStore,
    WireApiMode, WorkspaceGraphIndex,
};
use omnia_core::PrivacyMask;
use omnia_workspace_ops::hardware::collect_host_system_snapshot;
use omnia_workspace_ops::net_diag::{
    default_upstream_targets, inspect_dns_and_benchmark, inspect_network_identity,
    inspect_proxy_tls_and_endpoints, run_speedtest_streaming, DnsBenchOptions, NetDiagOptions,
    SpeedtestConfig,
};
use serde_json::json;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

mod mcp_server;
mod notebook_cli;
mod super_cmds;
mod tui;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    // Goose resolves ACP adapters by binary name (SearchPaths), so copy/symlink this
    // exe as `pi-acp.exe` (or `omnia-acp.exe`) and it serves stdio ACP with no argv.
    if args.is_empty() {
        let invoked_as = env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()))
            .unwrap_or_default();
        if matches!(
            invoked_as.as_str(),
            "pi-acp" | "omnia-acp" | "goose-acp" | "agy-acp"
        ) {
            return run_acp_stdio_from_args(&[]);
        }
    }

    // Launch interactive TUI when invoked with no arguments (`omnia`) or `omnia tui ...`!
    let Some(first) = args.first().map(String::as_str) else {
        return launch_tui_from_args(&[]);
    };

    match first {
        "tui" => launch_tui_from_args(&args[1..]),
        "--help" | "-h" | "help" => {
            print_help();
            ExitCode::SUCCESS
        }
        "--version" | "-V" => {
            println!("omnia {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--profile-startup" => match run_profile_startup(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia --profile-startup error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "--acp" | "acp" => run_acp_stdio_from_args(&args[1..]),
        "--mcp" | "mcp" => match run_mcp_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia --mcp error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "--acp-http" | "acp-http" => {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("omnia runtime error: {}", redact_secrets(&format!("{e:#}")));
                    return ExitCode::FAILURE;
                }
            };
            let rest = &args[1..];
            let host = arg_value(rest, "--host").unwrap_or_else(|| "127.0.0.1".into());
            let port: u16 = arg_value(rest, "--port")
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(8791);
            let secret = arg_value(rest, "--secret")
                .or_else(|| env::var("OMNIA_ACP_SECRET").ok())
                .or_else(|| env::var("GOOSE_SERVER__SECRET_KEY").ok())
                .filter(|s| !s.trim().is_empty());
            let model = arg_value(rest, "--model");
            let base_url = arg_value(rest, "--base-url").or_else(|| arg_value(rest, "--api-base"));
            let api_key = arg_value(rest, "--api-key");
            match rt.block_on(run_acp_http_server(
                &host, port, secret, model, base_url, api_key,
            )) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("omnia --acp-http error: {}", redact_secrets(&format!("{e:#}")));
                    ExitCode::FAILURE
                }
            }
        }
        "run" => {
            let rest = &args[1..];
            if rest.first().map(String::as_str) == Some("--help")
                || rest.first().map(String::as_str) == Some("-h")
            {
                print_help();
                return ExitCode::SUCCESS;
            }
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("omnia runtime error: {}", redact_secrets(&format!("{e:#}")));
                    return ExitCode::FAILURE;
                }
            };
            match rt.block_on(run_agent_cmd(rest)) {
                Ok(ok) => {
                    if ok {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    let safe_err = redact_secrets(&format!("{e:#}"));
                    let fmt = arg_value(rest, "--output-format")
                        .unwrap_or_else(|| "text".into())
                        .to_ascii_lowercase();
                    if fmt == "stream-json" || fmt == "json" {
                        println!(
                            "{}",
                            json!({
                                "type": "error",
                                "message": safe_err
                            })
                        );
                    } else {
                        eprintln!("omnia run error: {safe_err}");
                    }
                    ExitCode::FAILURE
                }
            }
        }
        "rewind" => match run_rewind_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia rewind error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "net" => match run_net_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia net error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "speedtest" => match run_speedtest_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia speedtest error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "research" => match run_research_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia research error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "think" => match run_think_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia think error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "rag" => match run_rag_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia rag error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "lifecycle" => match run_lifecycle_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia lifecycle error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "skills" => match run_skills_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia skills error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "learn" => match run_learn_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia learn error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "proceed" => match run_proceed_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia proceed error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "super-plan" => run_super_workflow_cmd("super_plan", &args[1..]),
        "super-run" => run_super_workflow_cmd("super_run", &args[1..]),
        "super" => run_super_dispatch_cmd(&args[1..]),
        "profile" => match run_profile_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia profile error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "inspect" => match run_inspect_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia inspect error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "calc" => match run_calc_cmd(&args[1..]) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("omnia calc error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "search" => match run_search_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia search error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "os-probe" => match run_os_probe_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia os-probe error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "design-audit" => match run_design_audit_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!(
                    "omnia design-audit error: {}",
                    redact_secrets(&format!("{e:#}"))
                );
                ExitCode::FAILURE
            }
        },
        "bridge" => match run_bridge_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia bridge error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "verify" => match run_verify_cmd(&args[1..]) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("omnia verify error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "context" => match run_context_cmd(&args[1..]) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("omnia context error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "notebook" => match notebook_cli::run_notebook_cmd(&args[1..]) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("omnia notebook error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        "arena" => match run_arena_cmd(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("omnia arena error: {}", redact_secrets(&format!("{e:#}")));
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("Unknown command '{first}'. Run `omnia --help` for usage.");
            ExitCode::FAILURE
        }
    }
}

/// Shared stdio-ACP entry for `omnia --acp` AND the `pi-acp.exe`/`omnia-acp.exe`
/// argv[0] shims goose resolves by binary name.
fn run_acp_stdio_from_args(rest: &[String]) -> ExitCode {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("omnia runtime error: {}", redact_secrets(&format!("{e:#}")));
            return ExitCode::FAILURE;
        }
    };
    let model = arg_value(rest, "--model").or_else(|| env::var("OMNIA_MODEL").ok());
    let base_url = arg_value(rest, "--base-url")
        .or_else(|| arg_value(rest, "--api-base"))
        .or_else(|| env::var("OMNIA_BASE_URL").ok());
    let api_key = arg_value(rest, "--api-key")
        .or_else(|| env::var("OMNIA_API_KEY").ok())
        .or_else(|| env::var("HTMUSTC_API_KEY").ok());
    match rt.block_on(run_acp_stdio_server(model, base_url, api_key)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("omnia --acp error: {}", redact_secrets(&format!("{e:#}")));
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "\
omnia {} — Ultra-Lightweight Native Rust Autonomous Coding Agent CLI

USAGE:
  omnia                          Launch Pure-Rust full-screen TUI (or --omp-tui for legacy Bun TUI)
  omnia --version
  omnia --profile-startup [--out <json>]
  omnia run --workspace <dir> --model <id> --base-url <url> [OPTIONS] \"<prompt>\"
  omnia --acp [--model <id>] [--base-url <url>] [--api-key <key>]
  omnia --acp-http [--host <ip>] [--port <n>] [--secret <key>]
  omnia --mcp [--workspace <dir>]
  omnia super-plan [prompt...] [--cwd <dir>] [--json] [--dry-run]
  omnia super-run [prompt...] [--cwd <dir>] [--json] [--dry-run]
  omnia super <plan|run|capabilities|status|audit|complete> [--cwd <dir>] [--json]
  omnia profile [status|show|set <key> <value>|reset] [--json]
  omnia inspect <path> [--json] [--max-bytes <n>] | omnia inspect --formats [--json]
  omnia calc <expr...> [--precision N] [--capabilities] [--json]
  omnia search <query...> [--scope all|code|memory|graph|skills] [--limit N] [--cwd <dir>] [--json]
  omnia os-probe [--cwd <dir>] [--json]
  omnia design-audit <path> [--json]
  omnia bridge [--cwd <dir>] [--json]
  omnia verify [path] [--checks all|preservation,contrast,tokens,secrets,skill-doctor,slop,hygiene] [--cwd <dir>] [--json]
  omnia context <status|hydrate|compress|decompress|search|task-add|task-claim|task-done|decision|promote-check> [opts] [--cwd <dir>] [--json]
  omnia notebook <status|doctor|auth|registry|search|list|get|create|add|upload|ask|research|studio|download|sync|quota|overrides|profile> [--json] [--confirm] [--profile <minimal|standard|full>]
  omnia rewind --workspace <dir> --turn <n> [--session <id>] [--preview]
  omnia net [--dns] [--proxy] [--all] [--full|--exhaustive] [--single-stream] [--radar] [--trace <host>] [--custom-dns <ip>] [--custom-host <host>] [--monitor] [--offline] [--json] [--privacy-mask]
  omnia speedtest [--quick | --standard | --exhaustive | --full] [--single-stream] [--url <override>] [--json] [--privacy-mask]
  omnia research <query> [--workspace <dir>] [--scope web|academic|all] [--site <dom>] [--fetch] [--export <path>] [--json]
  omnia think <start|branch|falsify|redteam|conclude|list> [--workspace <dir>] [--json] ...
  omnia rag <query|sources|ingest|pin|export> [--workspace <dir>] [--tier local|global|both] [--json] ...
  omnia lifecycle <status|list|upsert|link|todo|dod|handoff|learn|lessons|gap-radar|super-state|verify> [--workspace <dir>] [--json]
  omnia skills <route|vault|dag|pipelines|doctor|codify> [--workspace <dir>] [--json] ...
  omnia learn <add|sync|status> [\"<lesson>\"] [--global] [--workspace <dir>] [--json]
  omnia proceed [status|on|off|recommended-only|full] [--workspace <dir>] [--json]
  omnia arena \"<prompt>\" --models <m1,m2[,m3,m4]> [--effort max] [--temperature 0.7] [--json]

RUN OPTIONS:
  --workspace, --cwd <dir>       Target workspace directory (default: current dir)
  --model <id>                   Model identifier (e.g. claude-sonnet-5-5, gemini-3.8-flash, gpt-6.2-sol)
  --base-url, --api-base <url>   Upstream OpenAI/Anthropic/Gemini base URL (env: OMNIA_BASE_URL)
  --api-key <key>                API key (env: OMNIA_API_KEY, HTMUSTC_API_KEY, OPENAI_API_KEY)
  --wire-api <mode>              auto | chat | responses | messages | gemini (default: auto)
  --effort, --reasoning-effort, --thinking <level>
                                 auto | none | minimal | low | medium | high | xhigh | max (default: max)
  --research <auto|deep|off>     Default-ON adaptive Deep Research mode (default: auto)
  --think <auto|deep|off>        Default-ON adaptive Deep Think mode (default: auto)
  --proactive-lifecycle <on|off> Proactive 12-artifact workspace lifecycle & auto-handoff (default: on)
  --output-format <fmt>          stream-json | json | text (default: text)
  --auto-approve                 Run with ApprovalMode::Yolo (default — full auto-approve)
  --approval-mode <mode>         yolo|turbo|full-access|unrestricted|auto-approve (default: yolo) | write | plan | always-ask | always-ask-cached
  --sandbox                      Strictly opt-in restricted sandbox (enables strict safety rules & untrusted workspace gate; default remains YOLO)
  --max-turns <n>                Maximum agent turns (default: 50)
  --timeout-secs, --timeout <s>  Run timeout in seconds (default: 300)
  --prompt-file <path>           Read prompt from UTF-8 file instead of positional arg
  --trajectory <path>            Write append-only JSONL turn trajectory
  --out <path>                   Write final JSON summary report to file",
        env!("CARGO_PKG_VERSION")
    );
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).cloned();
        }
        let prefix = format!("{flag}=");
        if let Some(rest) = args[i].strip_prefix(&prefix) {
            return Some(rest.to_string());
        }
        i += 1;
    }
    None
}

fn extract_positional_tokens(args: &[String]) -> Vec<String> {
    const VALUE_FLAGS: &[&str] = &[
        "--workspace",
        "--cwd",
        "--model",
        "--base-url",
        "--api-base",
        "--api-key",
        "--wire-api",
        "--effort",
        "--reasoning-effort",
        "--thinking",
        "--output-format",
        "--approval-mode",
        "--max-turns",
        "--timeout-secs",
        "--timeout",
        "--prompt-file",
        "--prompt",
        "--config-dir",
        "--trajectory",
        "--out",
        "--session",
        "--turn",
        "--research",
        "--think",
        "--proactive-lifecycle",
        "--scope",
        "--site",
        "--limit",
        "--export",
        "--tier",
        "--query",
        "--top-k",
        "--url",
        "--file",
        "--content",
        "--title",
        "--id",
        "--kind",
        "--summary",
        "--complexity",
        "--winner",
        "--fg",
        "--bg",
        "--models",
        "--temperature",
        "--system-prompt",
        "--cause",
        "--invariant",
        "--verify",
        "--trace",
        "--custom-dns",
        "--custom-host",
        "--timeout-ms",
        "--monitor-samples",
        "--interval-ms",
        "--reviewer",
        "--sha",
        "--findings",
        "--notes",
        "--status",
        "--reason",
        "--max-bytes",
        "--patch",
        "--profile-file",
        "--precision",
        "--checks",
        "--label",
        "--text",
        "--crush",
        "--tags",
        "--depends",
        "--paths",
        "--expected-version",
        "--owner",
        "--ttl",
        "--receipt",
        "--rationale",
        "--supersedes",
        "--draft",
        "--helpful",
        "--harmful",
    ];
    let mut i = 0;
    let mut positionals = Vec::new();
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            positionals.extend(args[i + 1..].iter().cloned());
            break;
        }
        if VALUE_FLAGS.contains(&a.as_str()) {
            i += 2;
            continue;
        }
        if a.starts_with("--") {
            i += 1;
            continue;
        }
        positionals.push(a.clone());
        i += 1;
    }
    positionals
}

fn extract_positional_prompt(args: &[String]) -> Option<String> {
    let positionals = extract_positional_tokens(args);
    if positionals.is_empty() {
        None
    } else {
        Some(positionals.join(" "))
    }
}

fn resolve_omp_tui_paths() -> Option<(PathBuf, PathBuf, PathBuf, PathBuf)> {
    let candidates = [
        env::var("OMNIA_OMP_TUI_DIR").ok().map(PathBuf::from),
        Some(default_omnia_data_dir().join("omp-tui")),
        Some(PathBuf::from(r"D:\OmniaData\omp-tui")),
    ];
    for root in candidates.into_iter().flatten() {
        let bun = root.join("bun.exe");
        let cli_js = root
            .join("app")
            .join("node_modules")
            .join("@oh-my-pi")
            .join("pi-coding-agent")
            .join("dist")
            .join("cli.js");
        if bun.is_file() && cli_js.is_file() {
            return Some((bun, cli_js, root.join("agent"), root.join("sessions")));
        }
    }
    None
}

fn launch_tui_from_args(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return ExitCode::SUCCESS;
    }
    let workspace = arg_value(args, "--workspace")
        .or_else(|| arg_value(args, "--cwd"))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let model = arg_value(args, "--model");
    let base_url = arg_value(args, "--base-url").or_else(|| arg_value(args, "--api-base"));
    let api_key = arg_value(args, "--api-key");
    let use_omp_tui = args.iter().any(|a| a == "--omp-tui");

    if use_omp_tui {
        if let Some((bun, cli_js, agent_dir, sessions_dir)) = resolve_omp_tui_paths() {
            let clean_ws = sanitize_windows_path(&workspace);
            let _ = fs::create_dir_all(&agent_dir);
            let _ = fs::create_dir_all(&sessions_dir);
            let mut cmd = std::process::Command::new(&bun);
            cmd.arg(&cli_js)
                .arg("--cwd")
                .arg(&clean_ws)
                .arg("--session-dir")
                .arg(&sessions_dir)
                .env("PI_CODING_AGENT_DIR", &agent_dir);
            if let Ok(exe) = env::current_exe() {
                cmd.env("OMNIA_EXE_PATH", exe);
            }
            let backend_ext = agent_dir.join("extensions").join("omnia-backend.ts");
            if backend_ext.is_file() {
                cmd.arg("--extension").arg(&backend_ext);
            }
            let selected_model = model
                .clone()
                .or_else(|| env::var("OMNIA_MODEL").ok().filter(|s| !s.trim().is_empty()))
                .unwrap_or_else(|| "htmustc-claude/claude-sonnet-5-5".into());
            cmd.arg("--model").arg(&selected_model);
            if let Some(ref k) = api_key {
                cmd.env("HTMUSTC_API_KEY", k).arg("--api-key").arg(k);
            } else if let Ok(k) = env::var("OMNIA_API_KEY").or_else(|_| env::var("OPENAI_API_KEY")) {
                if env::var("HTMUSTC_API_KEY").is_err() && !k.trim().is_empty() {
                    cmd.env("HTMUSTC_API_KEY", k);
                }
            }
            if args.iter().any(|a| a == "-c" || a == "--continue") {
                cmd.arg("-c");
            }
            if let Some(r) = arg_value(args, "--resume").or_else(|| arg_value(args, "-r")) {
                cmd.arg("--resume").arg(r);
            }
            match cmd.status() {
                Ok(status) => {
                    return if status.success() {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(status.code().unwrap_or(1) as u8)
                    };
                }
                Err(e) => {
                    eprintln!(
                        "omnia omp-tui launch warning ({}); falling back to native TUI",
                        redact_secrets(&e.to_string())
                    );
                }
            }
        }
    }

    let sandbox_enabled = args.iter().any(|a| a == "--sandbox");
    let wire_api = arg_value(args, "--wire-api").map(|s| WireApiMode::parse_flag(&s));
    let thinking = resolve_effort_arg(args);
    let has_explicit_approval = args.iter().any(|a| {
        a == "--auto-approve" || a == "--approval-mode" || a.starts_with("--approval-mode=")
    });
    let approval_mode = if has_explicit_approval {
        resolve_approval_mode(args).ok()
    } else if sandbox_enabled {
        Some(ApprovalMode::Write)
    } else {
        None
    };
    let max_turns = arg_value(args, "--max-turns")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(50);
    let timeout_secs = arg_value(args, "--timeout-secs")
        .or_else(|| arg_value(args, "--timeout"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(300);

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("omnia runtime error: {}", redact_secrets(&format!("{e:#}")));
            return ExitCode::FAILURE;
        }
    };
    match rt.block_on(tui::run_interactive_tui(tui::TuiLaunchOptions {
        workspace,
        model,
        base_url,
        api_key,
        wire_api,
        thinking,
        approval_mode,
        sandbox: sandbox_enabled,
        max_turns,
        timeout_secs,
    })) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("omnia tui error: {}", redact_secrets(&format!("{e:#}")));
            ExitCode::FAILURE
        }
    }
}

fn run_profile_startup(args: &[String]) -> Result<()> {
    let t0 = Instant::now();
    let plugins = PluginRegistry::with_default_pillars();
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_bytes = process_tree_rss_bytes(std::process::id());
    let report = json!({
        "harness": "omnia",
        "backend": "omnia-agent",
        "version": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "startupMs": (total_ms * 100.0).round() / 100.0,
        "rssBytes": rss_bytes,
        "rssMiB": ((rss_bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0,
        "pluginCount": plugins.list_info().len(),
    });
    let serialized = serde_json::to_string_pretty(&report)?;
    if let Some(out) = arg_value(args, "--out") {
        if let Some(p) = PathBuf::from(&out).parent() {
            if !p.as_os_str().is_empty() {
                fs::create_dir_all(p)?;
            }
        }
        fs::write(&out, &serialized)?;
    }
    println!("{serialized}");
    Ok(())
}

async fn run_agent_cmd(args: &[String]) -> Result<bool> {
    let workspace = arg_value(args, "--workspace")
        .or_else(|| arg_value(args, "--cwd"))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let cwd = sanitize_windows_path(&workspace);

    let model = arg_value(args, "--model")
        .or_else(|| env::var("OMNIA_MODEL").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| "gemini-3.8-flash".into());
    let api_base = arg_value(args, "--base-url")
        .or_else(|| arg_value(args, "--api-base"))
        .or_else(|| env::var("OMNIA_BASE_URL").ok().filter(|s| !s.trim().is_empty()));
    let api_key = arg_value(args, "--api-key")
        .or_else(|| env::var("OMNIA_API_KEY").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| env::var("HTMUSTC_API_KEY").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| env::var("OPENAI_API_KEY").ok().filter(|s| !s.trim().is_empty()));
    let wire_api = arg_value(args, "--wire-api")
        .map(|s| WireApiMode::parse_flag(&s))
        .unwrap_or(WireApiMode::Auto);
    let thinking_level = resolve_effort_arg(args);
    let config_dir = arg_value(args, "--config-dir").map(PathBuf::from);
    let max_turns = arg_value(args, "--max-turns")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(50);
    let timeout_secs = arg_value(args, "--timeout-secs")
        .or_else(|| arg_value(args, "--timeout"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(300);
    let trajectory_path = arg_value(args, "--trajectory").map(PathBuf::from);
    let out_path = arg_value(args, "--out");
    let output_format = arg_value(args, "--output-format")
        .unwrap_or_else(|| "text".into())
        .to_ascii_lowercase();

    let (approval_mode, workspace_trusted, permission_rules, sandbox_enabled) =
        resolve_run_security_policy(args)?;

    let prompt = if let Some(pf) = arg_value(args, "--prompt-file") {
        fs::read_to_string(&pf).with_context(|| format!("failed to read --prompt-file {pf}"))?
    } else if let Some(p) = arg_value(args, "--prompt") {
        p
    } else if let Some(pos) = extract_positional_prompt(args) {
        pos
    } else {
        bail!("missing prompt (pass positional \"<prompt>\" or --prompt-file <path>)");
    };

    let data_dir = default_omnia_data_dir();
    let db = AgentStore::open(&data_dir)
        .or_else(|_| AgentStore::open_in_memory())
        .ok();

    let stream_json = output_format == "stream-json";
    let stdout_lock = Arc::new(Mutex::new(io::stdout()));
    let emit_line = {
        let lock = Arc::clone(&stdout_lock);
        move |v: serde_json::Value| {
            if let Ok(mut out) = lock.lock() {
                let _ = writeln!(out, "{v}");
                let _ = out.flush();
            }
        }
    };

    if stream_json {
        emit_line(json!({
            "type": "session_start",
            "harness": "omnia",
            "version": env!("CARGO_PKG_VERSION"),
            "workspace": cwd.to_string_lossy(),
            "model": model,
            "wireApi": format!("{wire_api:?}").to_ascii_lowercase(),
            "sandbox": sandbox_enabled,
        }));
    }

    let event_sink: Option<HarnessEventSink> = if stream_json {
        let lock = Arc::clone(&stdout_lock);
        Some(Arc::new(move |ev: HarnessStreamEvent| {
            let line = match ev {
                HarnessStreamEvent::TurnStart { turn } => json!({
                    "type": "turn_start",
                    "turn": turn
                }),
                HarnessStreamEvent::TurnEnd { turn } => json!({
                    "type": "turn_end",
                    "turn": turn
                }),
                HarnessStreamEvent::DeltaBatch {
                    message_id,
                    text_delta,
                    thinking_delta,
                } => json!({
                    "type": "delta",
                    "messageId": message_id,
                    "textDelta": text_delta,
                    "thinkingDelta": thinking_delta
                }),
                HarnessStreamEvent::ToolStart {
                    tool_call_id,
                    tool_name,
                    arguments,
                } => json!({
                    "type": "tool_start",
                    "toolCallId": tool_call_id,
                    "toolName": tool_name,
                    "arguments": redact_json_value(arguments)
                }),
                HarnessStreamEvent::ToolEnd {
                    tool_call_id,
                    tool_name,
                    output,
                    is_error,
                    duration_ms,
                } => json!({
                    "type": "tool_end",
                    "toolCallId": tool_call_id,
                    "toolName": tool_name,
                    "isError": is_error,
                    "durationMs": duration_ms,
                    "outputBytes": output.len()
                }),
                HarnessStreamEvent::AutoRecovery { attempt, reason } => json!({
                    "type": "auto_recovery",
                    "attempt": attempt,
                    "reason": redact_secrets(&reason)
                }),
                HarnessStreamEvent::Metrics {
                    tokens_per_second,
                    context_tokens,
                    context_window,
                    context_percent,
                    total_cost_usd,
                } => json!({
                    "type": "metrics",
                    "tokensPerSecond": tokens_per_second,
                    "contextTokens": context_tokens,
                    "contextWindow": context_window,
                    "contextPercent": context_percent,
                    "totalCostUsd": total_cost_usd
                }),
                HarnessStreamEvent::Telemetry {
                    cache_stats,
                    merkle_root,
                    merkle_refresh_ms,
                    lakeview_compressions,
                    turn_count,
                    tool_call_count,
                    tool_error_count,
                } => json!({
                    "type": "telemetry",
                    "turns": turn_count,
                    "toolCalls": tool_call_count,
                    "toolErrors": tool_error_count,
                    "cacheHitPct": cache_stats.cache_hit_pct,
                    "uncachedInputTokens": cache_stats.uncached_input_tokens,
                    "cacheReadTokens": cache_stats.cache_read_tokens,
                    "outputTokens": cache_stats.output_tokens,
                    "reasoningTokens": cache_stats.reasoning_tokens,
                    "lakeviewCompressions": lakeview_compressions,
                    "merkleRoot": merkle_root,
                    "merkleRefreshMs": merkle_refresh_ms
                }),
            };
            if let Ok(mut out) = lock.lock() {
                let _ = writeln!(out, "{line}");
                let _ = out.flush();
            }
        }))
    } else {
        None
    };

    let mut report = run_super_eval(SuperEvalOptions {
        cwd,
        model,
        prompt,
        approval_mode,
        workspace_trusted,
        permission_rules,
        thinking_level,
        config_dir,
        api_base,
        api_key,
        wire_api,
        timeout_secs,
        max_turns,
        trajectory_path,
        plugins: PluginRegistry::with_default_pillars(),
        db: db.clone(),
        event_sink,
        research_mode: omnia_agent::engine::AdaptiveMode::parse(
            arg_value(args, "--research").as_deref(),
        ),
        think_mode: omnia_agent::engine::AdaptiveMode::parse(
            arg_value(args, "--think").as_deref(),
        ),
        proactive_lifecycle: !matches!(
            arg_value(args, "--proactive-lifecycle")
                .as_deref()
                .map(str::trim)
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("off" | "false" | "0" | "no")
        ),
    })
    .await?;

    // Redact any accidental credential substrings before emitting stdout/report files
    report.final_text = redact_secrets(&report.final_text);
    if let Some(ref e) = report.error {
        report.error = Some(redact_secrets(e));
    }

    if let Some(ref d) = db {
        let _ = d.checkpoint();
    }

    if let Some(op) = out_path {
        let p = PathBuf::from(&op);
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(&p, serde_json::to_string_pretty(&report)?)?;
    }

    match output_format.as_str() {
        "stream-json" => {
            emit_line(json!({
                "type": "final_summary",
                "report": report
            }));
        }
        "json" => {
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        _ => {
            println!("{}", report.final_text);
        }
    }

    Ok(report.success)
}

fn run_rewind_cmd(args: &[String]) -> Result<()> {
    let workspace = arg_value(args, "--workspace")
        .or_else(|| arg_value(args, "--cwd"))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let cwd = sanitize_windows_path(&workspace);
    let target_turn: u32 = arg_value(args, "--turn")
        .context("omnia rewind requires --turn <n>")?
        .parse()
        .context("invalid integer for --turn")?;

    let db = AgentStore::open(&default_omnia_data_dir())?;
    let session_id = match arg_value(args, "--session") {
        Some(s) => s,
        None => db
            .latest_checkpoint_session()?
            .context("no persisted turn checkpoints found in AgentStore")?,
    };

    let mut store = TurnCheckpointStore::load_from_store(&session_id, db)?;
    let preview_only = args.iter().any(|a| a == "--preview" || a == "--dry-run");
    if preview_only {
        let preview = store.preview_rollback_to_turn(target_turn, &cwd)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "dryRun": true,
                "rewound": false,
                "sessionId": session_id,
                "preview": preview
            }))?
        );
        return Ok(());
    }
    let tracker = FileReadTracker::new();
    let restored = store.rollback_to_turn(target_turn, &cwd, &tracker)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "rewound": true,
            "sessionId": session_id,
            "targetTurn": target_turn,
            "restoredFiles": restored
        }))?
    );
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NetCliFlags {
    offline: bool,
    run_dns: bool,
    run_proxy: bool,
    full_exhaustive: bool,
    single_stream: bool,
    radar: bool,
    trace_host: Option<String>,
    custom_dns: Option<String>,
    custom_host: Option<String>,
    monitor: bool,
    monitor_samples: usize,
    monitor_interval_ms: u64,
    json_out: bool,
    privacy_mask: bool,
    timeout_ms: u64,
}

fn parse_net_cli_flags(args: &[String]) -> NetCliFlags {
    let offline = args.iter().any(|a| a == "--offline");
    let full_exhaustive = args.iter().any(|a| a == "--full" || a == "--exhaustive");
    let all = full_exhaustive || args.iter().any(|a| a == "--all");
    let custom_dns = arg_value(args, "--custom-dns");
    let custom_host = arg_value(args, "--custom-host");
    let run_dns = all || custom_dns.is_some() || args.iter().any(|a| a == "--dns");
    let run_proxy = all || custom_host.is_some() || args.iter().any(|a| a == "--proxy");
    let single_stream = args.iter().any(|a| a == "--single-stream");
    let radar = full_exhaustive || args.iter().any(|a| a == "--radar");
    let trace_host = arg_value(args, "--trace");
    let monitor = args.iter().any(|a| a == "--monitor");
    let monitor_samples = arg_value(args, "--monitor-samples")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(5)
        .clamp(1, 60);
    let monitor_interval_ms = arg_value(args, "--interval-ms")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(500)
        .clamp(100, 5_000);
    let json_out = args.iter().any(|a| a == "--json");
    let privacy_mask = args.iter().any(|a| a == "--privacy-mask")
        || env::var("OMNIA_PRIVACY_MASK")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "on"));
    let timeout_ms = arg_value(args, "--timeout-ms")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(2_500);
    NetCliFlags {
        offline,
        run_dns,
        run_proxy,
        full_exhaustive,
        single_stream,
        radar,
        trace_host,
        custom_dns,
        custom_host,
        monitor,
        monitor_samples,
        monitor_interval_ms,
        json_out,
        privacy_mask,
        timeout_ms,
    }
}

#[allow(dead_code)]
fn build_net_report_json(
    offline: bool,
    run_dns: bool,
    run_proxy: bool,
    timeout_ms: u64,
    privacy_mask: bool,
) -> serde_json::Value {
    let flags = NetCliFlags {
        offline,
        run_dns,
        run_proxy,
        full_exhaustive: false,
        single_stream: false,
        radar: false,
        trace_host: None,
        custom_dns: None,
        custom_host: None,
        monitor: false,
        monitor_samples: 0,
        monitor_interval_ms: 500,
        json_out: true,
        privacy_mask,
        timeout_ms,
    };
    build_net_report_json_with_flags(&flags)
}

fn build_net_report_json_with_flags(flags: &NetCliFlags) -> serde_json::Value {
    let identity = inspect_network_identity(&NetDiagOptions {
        probe_public_ip: !flags.offline,
        timeout_ms: flags.timeout_ms.clamp(500, 6_000),
        force_refresh: true,
    });
    let dns = inspect_dns_and_benchmark(&DnsBenchOptions {
        run_benchmark: !flags.offline && flags.run_dns,
        public_ipv4_hint: identity.public_ipv4.clone(),
        custom_dns_ip: flags.custom_dns.clone(),
        ..DnsBenchOptions::default()
    });
    let custom_dns_result = if !flags.offline {
        flags.custom_dns.as_deref().map(|ip| {
            super_cmds::probe_custom_dns_resolver(ip, "example.com", 4, flags.timeout_ms)
                .unwrap_or_else(|e| json!({ "ok": false, "server": ip, "error": e.to_string() }))
        })
    } else {
        None
    };

    let mut targets = if !flags.offline && flags.run_proxy {
        default_upstream_targets()
    } else {
        Vec::new()
    };
    let mut custom_host_error: Option<String> = None;
    if !flags.offline {
        if let Some(ref host) = flags.custom_host {
            match super_cmds::build_custom_endpoint_target(host) {
                Ok(ep) => targets.push(ep),
                Err(e) => custom_host_error = Some(e.to_string()),
            }
        }
    }
    let proxy_tls =
        inspect_proxy_tls_and_endpoints(&targets, !flags.offline && !targets.is_empty());
    let radar = if !flags.offline && flags.radar {
        Some(super_cmds::run_global_radar_snapshot(flags.timeout_ms))
    } else {
        None
    };
    let traceroute = if !flags.offline {
        flags.trace_host.as_deref().map(|host| {
            super_cmds::run_bounded_traceroute_cli(host, 12)
                .unwrap_or_else(|e| json!({ "ok": false, "target": host, "error": e.to_string() }))
        })
    } else {
        None
    };
    let monitor = if flags.monitor && flags.monitor_samples > 0 {
        let mon_target = flags
            .custom_host
            .as_deref()
            .or(flags.trace_host.as_deref())
            .unwrap_or("1.1.1.1");
        let mut samples = Vec::with_capacity(flags.monitor_samples);
        for i in 0..flags.monitor_samples {
            samples.push(super_cmds::sample_passive_monitor_point(
                mon_target,
                flags.timeout_ms.min(1_500),
            ));
            if i + 1 < flags.monitor_samples {
                std::thread::sleep(std::time::Duration::from_millis(flags.monitor_interval_ms));
            }
        }
        Some(json!({
            "target": mon_target,
            "sampleCount": samples.len(),
            "intervalMs": flags.monitor_interval_ms,
            "samples": samples,
        }))
    } else {
        None
    };
    let speedtest = if !flags.offline && flags.full_exhaustive {
        let mut cfg = SpeedtestConfig::for_profile("exhaustive");
        if flags.single_stream {
            cfg.stream_mode = "single".to_string();
            cfg.multi_streams = 1;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let run_id = format!("cli-net-st-{}", &omnia_core::uuid_v4()[..8]);
        Some(run_speedtest_streaming(&run_id, &cfg, cancel, |_| {}))
    } else {
        None
    };
    let host = collect_host_system_snapshot();
    let payload = json!({
        "privacyMasked": flags.privacy_mask,
        "profile": if flags.full_exhaustive { "exhaustive" } else { "standard" },
        "streamMode": if flags.single_stream { "single" } else { "multi" },
        "identity": identity,
        "dns": dns,
        "customDns": custom_dns_result,
        "customHostError": custom_host_error,
        "proxyTls": proxy_tls,
        "radar": radar,
        "traceroute": traceroute,
        "monitor": monitor,
        "speedtest": speedtest,
        "host": host,
    });
    if flags.privacy_mask {
        PrivacyMask::mask_json(&payload)
    } else {
        payload
    }
}

fn run_net_cmd(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia net [--dns] [--proxy] [--all] [--full|--exhaustive] [--single-stream] [--radar] [--trace <host>] [--custom-dns <ip>] [--custom-host <host>] [--monitor] [--monitor-samples <n>] [--offline] [--json] [--privacy-mask] [--timeout-ms <ms>]"
        );
        return Ok(());
    }
    let flags = parse_net_cli_flags(args);
    let report = build_net_report_json_with_flags(&flags);
    if flags.json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    let id = &report["identity"];
    let dns = &report["dns"];
    let host = &report["host"];
    let mut lines = Vec::new();
    lines.push(format!(
        "Omnia Network Observatory [{}] (profile={} stream={} privacy_mask={})",
        id["provenance"].as_str().unwrap_or("UNAVAILABLE"),
        report["profile"].as_str().unwrap_or("standard"),
        report["streamMode"].as_str().unwrap_or("multi"),
        flags.privacy_mask
    ));
    lines.push(format!(
        "  Public IPv4 : {} | IPv6: {} | NAT: {} | VPN: {}",
        id["publicIpv4"].as_str().unwrap_or("unavailable"),
        id["publicIpv6"].as_str().unwrap_or("unavailable"),
        id["natClassification"].as_str().unwrap_or("unknown"),
        id["vpnActive"].as_bool().unwrap_or(false)
    ));
    if let Some(geo) = id.get("geo").filter(|g| !g.is_null()) {
        lines.push(format!(
            "  GeoIP / ASN : {} {} ({}, {})",
            geo["asn"].as_str().unwrap_or("-"),
            geo["isp"].as_str().unwrap_or("-"),
            geo["city"].as_str().unwrap_or("-"),
            geo["country"].as_str().unwrap_or("-")
        ));
    }
    if let Some(wifi) = id.get("wifi").filter(|w| !w.is_null()) {
        lines.push(format!(
            "  Wi-Fi RF    : {} ({}%{} | PHY {} | {} ch:{})",
            wifi["ssid"].as_str().unwrap_or("-"),
            wifi["signalPct"].as_u64().unwrap_or(0),
            wifi["rssiDbm"]
                .as_i64()
                .map_or_else(String::new, |r| format!(" / {r} dBm")),
            wifi["radioPhy"].as_str().unwrap_or("-"),
            wifi["band"].as_str().unwrap_or("-"),
            wifi["channel"].as_u64().map_or_else(|| "-".into(), |c| c.to_string()),
        ));
    }
    let adapters = id["adapters"].as_array().map_or(0, Vec::len);
    lines.push(format!(
        "  Adapters    : {} detected | Fingerprint: {}",
        adapters,
        id["fingerprintSha256"]
            .as_str()
            .map_or("-", |s| &s[..s.len().min(16)])
    ));
    let dns_servers: Vec<&str> = dns["systemDnsServers"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    lines.push(format!(
        "  System DNS  : {} | Hosts overrides: {} | Leak: {}",
        if dns_servers.is_empty() {
            "none".to_string()
        } else {
            dns_servers.join(", ")
        },
        dns["hostsOverrideCount"].as_u64().unwrap_or(0),
        dns["leakStatus"].as_str().unwrap_or("unverified")
    ));
    if let Some(resolvers) = dns["resolvers"].as_array() {
        for r in resolvers {
            if let Some(p50) = r["p50Ms"].as_f64() {
                lines.push(format!(
                    "    resolver {:<12} ({:<14}): p50={:.1}ms p95={:.1}ms loss={:.0}%",
                    r["name"].as_str().unwrap_or("-"),
                    r["server"].as_str().unwrap_or("-"),
                    p50,
                    r["p95Ms"].as_f64().unwrap_or(0.0),
                    r["failureRatePct"].as_f64().unwrap_or(0.0)
                ));
            }
        }
    }
    if let Some(cd) = report.get("customDns").filter(|v| !v.is_null()) {
        lines.push(format!(
            "    custom DNS   ({:<14}): status={} p50={}ms ip={}",
            cd["server"].as_str().unwrap_or("-"),
            cd["status"].as_str().unwrap_or("ERR"),
            cd["p50Ms"].as_f64().map_or_else(|| "-".into(), |m| format!("{m:.1}")),
            cd["resolvedIp"].as_str().unwrap_or("-")
        ));
    }
    if let Some(endpoints) = report["proxyTls"]["endpoints"].as_array() {
        for ep in endpoints {
            lines.push(format!(
                "    upstream {:<16}: status={:?} dns={:.1}ms tcp={:.1}ms tls={:.1}ms ttfb={:.1}ms",
                ep["label"].as_str().unwrap_or("-"),
                ep["httpStatus"].as_u64(),
                ep["dnsMs"].as_f64().unwrap_or(0.0),
                ep["tcpMs"].as_f64().unwrap_or(0.0),
                ep["tlsMs"].as_f64().unwrap_or(0.0),
                ep["ttfbMs"].as_f64().unwrap_or(0.0)
            ));
        }
    }
    if let Some(radar) = report.get("radar").filter(|v| !v.is_null()) {
        lines.push(format!(
            "  Global Radar: fastest={} ({}ms)",
            radar["fastestRegion"].as_str().unwrap_or("-"),
            radar["fastestRttMs"]
                .as_f64()
                .map_or_else(|| "-".into(), |m| format!("{m:.1}"))
        ));
        if let Some(regions) = radar["regions"].as_array() {
            for r in regions {
                lines.push(format!(
                    "    region {:<10} : {:<8} {}ms",
                    r["region"].as_str().unwrap_or("-"),
                    r["status"].as_str().unwrap_or("-"),
                    r["rttMs"].as_f64().map_or_else(|| "-".into(), |m| format!("{m:.1}"))
                ));
            }
        }
    }
    if let Some(tr) = report.get("traceroute").filter(|v| !v.is_null()) {
        lines.push(format!(
            "  Traceroute  : {} ({} hops)",
            tr["target"].as_str().unwrap_or("-"),
            tr["hopCount"].as_u64().unwrap_or(0)
        ));
        if let Some(hops) = tr["hops"].as_array() {
            for h in hops.iter().take(12) {
                lines.push(format!(
                    "    hop {:>2}: {:<16} {}ms ({})",
                    h["hop"].as_u64().unwrap_or(0),
                    h["ip"].as_str().unwrap_or("*"),
                    h["avgMs"].as_f64().map_or_else(|| "-".into(), |m| format!("{m:.1}")),
                    h["status"].as_str().unwrap_or("-")
                ));
            }
        }
    }
    if let Some(mon) = report.get("monitor").filter(|v| !v.is_null()) {
        lines.push(format!(
            "  Monitor     : {} sample(s) -> {}",
            mon["sampleCount"].as_u64().unwrap_or(0),
            mon["target"].as_str().unwrap_or("-")
        ));
    }
    if let Some(st) = report.get("speedtest").filter(|v| !v.is_null()) {
        lines.push(format!(
            "  Speedtest   : DL {:.2} Mbps | UL {:.2} Mbps | Bufferbloat {}",
            st["downloadMbps"].as_f64().unwrap_or(0.0),
            st["uploadMbps"].as_f64().unwrap_or(0.0),
            st["bufferbloatGrade"].as_str().unwrap_or("-")
        ));
    }
    let ram_tot_gb =
        host["hardware"]["total_ram_bytes"].as_u64().unwrap_or(0) as f64 / 1_073_741_824.0;
    let ram_avail_gb =
        host["hardware"]["available_ram_bytes"].as_u64().unwrap_or(0) as f64 / 1_073_741_824.0;
    let omnia_rss_mb =
        host["totalOmniaRssBytes"].as_u64().unwrap_or(0) as f64 / (1024.0 * 1024.0);
    lines.push(format!(
        "  Host        : CPU {:.1}% | RAM {:.1}/{:.1} GiB free | Omnia RSS {:.1} MiB | Ports {}",
        host["cpuLoadPct"].as_f64().unwrap_or(0.0),
        ram_avail_gb,
        ram_tot_gb,
        omnia_rss_mb,
        host["listeningPorts"].as_array().map_or(0, Vec::len)
    ));
    let out = lines.join("\n");
    if flags.privacy_mask {
        println!("{}", PrivacyMask::mask_text(&out));
    } else {
        println!("{out}");
    }
    Ok(())
}

fn parse_speedtest_config(args: &[String]) -> SpeedtestConfig {
    let profile = if args.iter().any(|a| a == "--exhaustive" || a == "--full") {
        "exhaustive"
    } else if args.iter().any(|a| a == "--quick") {
        "quick"
    } else {
        "standard"
    };
    let mut cfg = SpeedtestConfig::for_profile(profile);
    if profile == "exhaustive" && !cfg.profile.eq_ignore_ascii_case("exhaustive") {
        cfg.profile = "exhaustive".to_string();
        cfg.unloaded_samples = 24;
        cfg.phase_duration_ms = 6_000;
    }
    if args.iter().any(|a| a == "--single-stream") {
        cfg.stream_mode = "single".to_string();
        cfg.multi_streams = 1;
    }
    if let Some(url) = arg_value(args, "--url") {
        cfg.base_url_override = Some(url);
    }
    cfg
}

fn run_speedtest_cmd(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia speedtest [--quick | --standard | --exhaustive | --full] [--single-stream] [--url <override>] [--json] [--privacy-mask]"
        );
        return Ok(());
    }
    let cfg = parse_speedtest_config(args);
    let json_out = args.iter().any(|a| a == "--json");
    let privacy_mask = args.iter().any(|a| a == "--privacy-mask")
        || env::var("OMNIA_PRIVACY_MASK")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "on"));
    let cancel = Arc::new(AtomicBool::new(false));
    let run_id = format!(
        "cli-st-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let result = run_speedtest_streaming(&run_id, &cfg, cancel, |ev| {
        if !json_out {
            let speed_note = ev
                .current_mbps
                .map_or_else(String::new, |m| format!(" | {m:.1} Mbps"));
            let rtt_note = ev
                .current_rtt_ms
                .map_or_else(String::new, |r| format!(" | RTT {r:.1} ms"));
            eprintln!(
                "  [{:>3}%] {:<14}{}{}: {}",
                ev.progress_pct, ev.phase, speed_note, rtt_note, ev.message
            );
        }
    });
    let val = serde_json::to_value(&result)?;
    let out_val = if privacy_mask {
        PrivacyMask::mask_json(&val)
    } else {
        val
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&out_val)?);
        return Ok(());
    }
    let summary = format!(
        "Omnia Speedtest [{}] ({} | {}ms)\n  Download    : {:.2} Mbps (1-stream {:.2} / multi {:.2})\n  Upload      : {:.2} Mbps (1-stream {:.2} / multi {:.2})\n  Unloaded RTT: p50={:.1}ms p95={:.1}ms jitter={:.1}ms loss={:.1}%\n  Bufferbloat : Grade {} (DL +{:.1}ms / UL +{:.1}ms)\n  Readiness   : AI SSE {} ({}) | Git/Docker {} ({}) | WebRTC {} ({}) | Remote {} ({})",
        result.provenance.as_str(),
        result.profile,
        result.duration_ms,
        result.download_mbps,
        result.single_stream_dl_mbps,
        result.multi_stream_dl_mbps,
        result.upload_mbps,
        result.single_stream_ul_mbps,
        result.multi_stream_ul_mbps,
        result.unloaded.p50_ms.unwrap_or(0.0),
        result.unloaded.p95_ms.unwrap_or(0.0),
        result.unloaded.jitter_ms.unwrap_or(0.0),
        result.unloaded.loss_pct,
        result.bufferbloat_grade,
        result.dl_bufferbloat_delta_ms,
        result.ul_bufferbloat_delta_ms,
        result.workload_readiness.ai_sse_streaming.score,
        result.workload_readiness.ai_sse_streaming.rating,
        result.workload_readiness.git_docker_sync.score,
        result.workload_readiness.git_docker_sync.rating,
        result.workload_readiness.webrtc.score,
        result.workload_readiness.webrtc.rating,
        result.workload_readiness.remote_control.score,
        result.workload_readiness.remote_control.rating
    );
    if privacy_mask {
        println!("{}", PrivacyMask::mask_text(&summary));
    } else {
        println!("{summary}");
    }
    Ok(())
}

fn resolve_workspace_arg(args: &[String]) -> PathBuf {
    let raw = arg_value(args, "--workspace")
        .or_else(|| arg_value(args, "--cwd"))
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    sanitize_windows_path(&raw)
}

fn open_cli_research_vault(workspace: &std::path::Path) -> Result<omnia_harness::research_vault::ResearchVault> {
    let global_dir = default_omnia_data_dir().join("research-vault");
    omnia_harness::research_vault::ResearchVault::open(workspace, Some(&global_dir))
        .map_err(|e| anyhow::anyhow!(e))
}

fn open_cli_deep_think() -> Result<omnia_harness::deep_think::DeepThinkEngine> {
    let db_path = default_omnia_data_dir()
        .join("memory")
        .join("omnia_deep_think.db");
    omnia_harness::deep_think::DeepThinkEngine::open(&db_path).map_err(|e| anyhow::anyhow!(e))
}

fn open_cli_artifact_os(workspace: &std::path::Path) -> Result<omnia_harness::artifact_os::ArtifactOs> {
    let mem_dir = default_omnia_data_dir().join("memory");
    let db_path = mem_dir.join("omnia_artifact_os.db");
    omnia_harness::artifact_os::ArtifactOs::open(workspace, &db_path, Some(&mem_dir))
        .map_err(|e| anyhow::anyhow!(e))
}

fn run_research_cmd(args: &[String]) -> Result<()> {
    use omnia_agent::web_tools::{web_search_multi, WebSearchOptions, WebSearchScope};
    use omnia_harness::research_vault::VaultTier;

    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia research <query> [--workspace <dir>] [--scope web|academic|all] [--site <domain>] [--limit <n>] [--fetch] [--offline] [--export <path>] [--json]"
        );
        return Ok(());
    }
    let workspace = resolve_workspace_arg(args);
    let json_out = args.iter().any(|a| a == "--json");
    let offline = args.iter().any(|a| a == "--offline");
    let auto_fetch = args.iter().any(|a| a == "--fetch");
    let scope = WebSearchScope::parse(arg_value(args, "--scope").as_deref());
    let site = arg_value(args, "--site");
    let limit = arg_value(args, "--limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(6);
    let export_path = arg_value(args, "--export");
    let tier = VaultTier::from_str_lossy(arg_value(args, "--tier").as_deref().unwrap_or("local"));
    let query = extract_positional_prompt(args)
        .or_else(|| arg_value(args, "--query"))
        .unwrap_or_default();
    if query.trim().is_empty() {
        bail!("omnia research requires a query string");
    }

    let vault = open_cli_research_vault(&workspace)?;
    let rag_hits = vault.query_rag(&query, None, 6).unwrap_or_default();

    let (web_hits, fetched_sources, provider_errors) = if offline {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?;
        let bundle = rt.block_on(web_search_multi(&WebSearchOptions {
            query: query.clone(),
            limit,
            scope,
            site,
            ..Default::default()
        }))?;
        let mut urls = Vec::new();
        for h in &bundle.hits {
            let _ = vault.record_searched_candidate(tier, &h.canonical_url, &h.title, &query, &h.snippet);
            if urls.len() < 4 {
                urls.push(h.canonical_url.clone());
            }
        }
        let fetched = if auto_fetch && !urls.is_empty() {
            rt.block_on(vault.fetch_urls_parallel(tier, &urls, &query, 4, false))
        } else {
            Vec::new()
        };
        (bundle.hits, fetched, bundle.provider_errors)
    };

    let ledger = vault.sources_ledger(None).map_err(|e| anyhow::anyhow!(e))?;
    if let Some(ref ep) = export_path {
        let md = vault
            .export_dossier("markdown", None)
            .map_err(|e| anyhow::anyhow!(e))?;
        omnia_harness::research_vault::atomic_write_with_retry(std::path::Path::new(ep), md.as_bytes())
            .map_err(|e| anyhow::anyhow!(e))?;
    }

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "query": query,
                "offline": offline,
                "ragHits": rag_hits,
                "webHits": web_hits,
                "fetchedSources": fetched_sources,
                "providerErrors": provider_errors,
                "ledger": ledger,
            }))?
        );
        return Ok(());
    }

    println!("Omnia Deep Research | query: `{query}`");
    println!(
        "  RAG Recall : {} hit(s) | Web/Academic: {} hit(s) | Fetched: {}",
        rag_hits.len(),
        web_hits.len(),
        fetched_sources.len()
    );
    for hit in rag_hits.iter().take(5) {
        println!("  [{}] {} — {}", hit.citation_id, hit.title, hit.source_url);
    }
    println!(
        "  Sources (Searched: {} | Viewed: {} | Extracted: {} | Blocked: {} | AuthReq: {} | Failed: {})",
        ledger.total_searched,
        ledger.total_viewed,
        ledger.total_extracted,
        ledger.total_blocked,
        ledger.total_auth_required,
        ledger.total_failed
    );
    Ok(())
}

fn run_rag_cmd(args: &[String]) -> Result<()> {
    use omnia_harness::research_vault::VaultTier;

    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia rag <query|sources|ingest|pin|export> [--workspace <dir>] [--tier local|global|both] [--json] ..."
        );
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    let workspace = resolve_workspace_arg(rest);
    let json_out = rest.iter().any(|a| a == "--json");
    let tier_raw = arg_value(rest, "--tier");
    let tier_filter = match tier_raw.as_deref().map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("local") => Some(VaultTier::Local),
        Some("global") => Some(VaultTier::Global),
        _ => None,
    };
    let vault = open_cli_research_vault(&workspace)?;

    match sub {
        "sources" | "list" | "status" => {
            let ledger = vault.sources_ledger(tier_filter).map_err(|e| anyhow::anyhow!(e))?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&ledger)?);
            } else {
                println!(
                    "Omnia Persistent RAG | searched={} viewed={} extracted={} blocked={} auth_req={} failed={}",
                    ledger.total_searched,
                    ledger.total_viewed,
                    ledger.total_extracted,
                    ledger.total_blocked,
                    ledger.total_auth_required,
                    ledger.total_failed
                );
                for s in ledger.sources.iter().take(20) {
                    println!("  [{}] ({:?}) {} — {}", s.citation_id, s.stage, s.title, s.canonical_url);
                }
            }
        }
        "query" | "search" => {
            let q = extract_positional_prompt(rest)
                .or_else(|| arg_value(rest, "--query"))
                .context("omnia rag query requires a query string")?;
            let top_k = arg_value(rest, "--top-k")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(8);
            let hits = vault
                .query_rag(&q, tier_filter, top_k)
                .map_err(|e| anyhow::anyhow!(e))?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "query": q, "hits": hits }))?);
            } else {
                println!("RAG Query `{q}` -> {} hit(s):", hits.len());
                for h in hits {
                    println!("  [{}] rrf={:.4} {} ({})", h.citation_id, h.rrf_score, h.title, h.source_url);
                }
            }
        }
        "ingest" => {
            let url = arg_value(rest, "--url").context("omnia rag ingest requires --url <url>")?;
            let file = arg_value(rest, "--file");
            let content = if let Some(fp) = file {
                fs::read_to_string(&fp).with_context(|| format!("read {fp}"))?
            } else {
                arg_value(rest, "--content")
                    .or_else(|| extract_positional_prompt(rest))
                    .context("omnia rag ingest requires --file <path> or --content <text>")?
            };
            let title = arg_value(rest, "--title");
            let tier = VaultTier::from_str_lossy(tier_raw.as_deref().unwrap_or("local"));
            let rec = vault
                .ingest_document(tier, &url, None, title.as_deref(), &content, "text/markdown", Some(200), "cli_ingest")
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&rec)?);
        }
        "pin" => {
            let cid = extract_positional_prompt(rest)
                .or_else(|| arg_value(rest, "--id"))
                .context("omnia rag pin requires citation id e.g. S001")?;
            let target = VaultTier::from_str_lossy(tier_raw.as_deref().unwrap_or("global"));
            let rec = vault.pin_source(&cid, target).map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&rec)?);
        }
        "export" => {
            let fmt = if json_out { "json" } else { "markdown" };
            let out = vault.export_dossier(fmt, None).map_err(|e| anyhow::anyhow!(e))?;
            println!("{out}");
        }
        other => bail!("unknown omnia rag subcommand `{other}`"),
    }
    Ok(())
}

fn run_think_cmd(args: &[String]) -> Result<()> {
    use omnia_harness::deep_think::{BranchKind, EpistemicBand, ThinkBranch};

    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia think <list|start|branch|conclude> [--id <think_id>] [--effort max] [--json] ..."
        );
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    let json_out = rest.iter().any(|a| a == "--json");
    let eng = open_cli_deep_think()?;

    match sub {
        "list" | "status" => {
            let sessions = eng.list_sessions(None, 20).map_err(|e| anyhow::anyhow!(e))?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "sessions": sessions }))?);
            } else {
                println!("Omnia Deep Think Sessions ({}):", sessions.len());
                for s in sessions {
                    println!(
                        "  {} [{} | {} branches | effort={}] {}",
                        s.think_id,
                        s.stage,
                        s.branches.len(),
                        s.effort,
                        s.problem
                    );
                }
            }
        }
        "start" => {
            let problem = extract_positional_prompt(rest)
                .or_else(|| arg_value(rest, "--problem"))
                .context("omnia think start requires a problem description")?;
            let effort = arg_value(rest, "--effort").unwrap_or_else(|| "max".into());
            let sess = eng
                .start_session("cli", &problem, Vec::new(), Vec::new(), &effort)
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&sess)?);
        }
        "branch" => {
            let think_id = arg_value(rest, "--id").context("omnia think branch requires --id <think_id>")?;
            let title = extract_positional_prompt(rest)
                .or_else(|| arg_value(rest, "--title"))
                .unwrap_or_else(|| "Candidate Branch".into());
            let kind = BranchKind::from_str_lossy(arg_value(rest, "--kind").as_deref().unwrap_or("baseline"));
            let branch = ThinkBranch {
                branch_id: format!("br-{}", &omnia_core::uuid_v4()[..8]),
                kind,
                title,
                hypothesis: arg_value(rest, "--summary").unwrap_or_default(),
                complexity: arg_value(rest, "--complexity").unwrap_or_else(|| "O(N)".into()),
                failure_modes: Vec::new(),
                blast_radius: "localized".into(),
                citations: Vec::new(),
                epistemic_band: EpistemicBand::Hypothesis,
                falsification_cmd: None,
                falsification_passed: None,
                falsification_receipt: None,
                score_bps: 7_500,
                rejected_reason: None,
            };
            let sess = eng.add_branch(&think_id, branch).map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&sess)?);
        }
        "conclude" => {
            let think_id = arg_value(rest, "--id").context("omnia think conclude requires --id <think_id>")?;
            let winner = arg_value(rest, "--winner").context("omnia think conclude requires --winner <branch_id>")?;
            let synthesis = extract_positional_prompt(rest).unwrap_or_default();
            let sess = eng
                .conclude_session(&think_id, &winner, &synthesis, json!({ "verified": [winner] }))
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&sess)?);
        }
        other => bail!("unknown omnia think subcommand `{other}`"),
    }
    Ok(())
}

fn run_lifecycle_cmd(args: &[String]) -> Result<()> {
    use omnia_harness::artifact_os::{ArtifactKind, LessonRecord, SixStateReceipt};

    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia lifecycle <status|list|upsert|handoff|learn|lessons|gap-radar|super-state|verify> [--workspace <dir>] [--json] ..."
        );
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    let workspace = resolve_workspace_arg(rest);
    let json_out = rest.iter().any(|a| a == "--json");
    let sync_disk = rest.iter().any(|a| a == "--sync-disk");
    let aos = open_cli_artifact_os(&workspace)?;

    match sub {
        "status" => {
            let arts = aos.list_artifacts(None, None).map_err(|e| anyhow::anyhow!(e))?;
            let links = aos.list_all_links().map_err(|e| anyhow::anyhow!(e))?;
            let lessons = aos.list_lessons(None).map_err(|e| anyhow::anyhow!(e))?;
            let super_st = aos.super_state().map_err(|e| anyhow::anyhow!(e))?;
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "artifactCount": arts.len(),
                        "linkCount": links.len(),
                        "lessonCount": lessons.len(),
                        "superState": super_st,
                        "artifacts": arts,
                    }))?
                );
            } else {
                println!(
                    "Omnia Lifecycle OS | artifacts={} links={} lessons={} phase={} wave={} strikes={}",
                    arts.len(),
                    links.len(),
                    lessons.len(),
                    super_st.phase,
                    super_st.wave,
                    super_st.strike_count
                );
            }
        }
        "list" => {
            let kind = arg_value(rest, "--kind").and_then(|k| ArtifactKind::from_str_lossy(&k));
            let arts = aos.list_artifacts(kind, None).map_err(|e| anyhow::anyhow!(e))?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "artifacts": arts }))?);
            } else {
                for a in arts {
                    println!("  [{}] {} ({}) — {}", a.kind.as_str(), a.id, a.status, a.title);
                }
            }
        }
        "upsert" => {
            let kind_str = arg_value(rest, "--kind").context("omnia lifecycle upsert requires --kind <kind>")?;
            let kind = ArtifactKind::from_str_lossy(&kind_str)
                .ok_or_else(|| anyhow::anyhow!("unknown artifact kind `{kind_str}`"))?;
            let title = arg_value(rest, "--title").unwrap_or_else(|| kind_str.clone());
            let slug = arg_value(rest, "--id").unwrap_or_else(|| title.clone());
            let content = arg_value(rest, "--content")
                .or_else(|| extract_positional_prompt(rest))
                .unwrap_or_default();
            let art = aos
                .upsert_artifact(kind, &slug, &title, "active", "project", &content, json!({}), None, sync_disk)
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&art)?);
        }
        "handoff" => {
            let title = arg_value(rest, "--title").unwrap_or_else(|| "CLI Session Handoff".into());
            let content = arg_value(rest, "--content")
                .or_else(|| extract_positional_prompt(rest))
                .unwrap_or_else(|| "Checkpoint handoff".into());
            let art = aos
                .write_handoff_preserving_notes(&title, &content, SixStateReceipt::default(), sync_disk)
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&art)?);
        }
        "learn" => {
            let title = arg_value(rest, "--title")
                .or_else(|| extract_positional_prompt(rest))
                .context("omnia lifecycle learn requires --title or text")?;
            let content = arg_value(rest, "--content").unwrap_or_else(|| title.clone());
            let scope = arg_value(rest, "--scope").unwrap_or_else(|| "project".into());
            let lesson = LessonRecord {
                id: format!("les-{}", &omnia_core::uuid_v4()[..8]),
                scope,
                title,
                symptom: content.clone(),
                root_cause: content.clone(),
                invariant: content,
                anti_pattern: String::new(),
                verify_cmd: String::new(),
                tags: Vec::new(),
                provenance_sha: String::new(),
                promoted_skill_slug: None,
                overlap_warning: None,
                created_at_ms: omnia_core::now_epoch_ms(),
            };
            let saved = aos.capture_lesson(lesson, sync_disk).map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&saved)?);
        }
        "lessons" => {
            let lessons = aos.list_lessons(None).map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "lessons": lessons }))?);
        }
        "gap-radar" => {
            let rep = aos.gap_radar_report().map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
        }
        "super-state" => {
            let st = aos.super_state().map_err(|e| anyhow::anyhow!(e))?;
            println!("{}", serde_json::to_string_pretty(&st)?);
        }
        "verify" => {
            let file = arg_value(rest, "--file").or_else(|| extract_positional_prompt(rest));
            let content = if let Some(fp) = file {
                fs::read_to_string(&fp).with_context(|| format!("read {fp}"))?
            } else {
                arg_value(rest, "--content").context("omnia lifecycle verify requires --file or --content")?
            };
            let fg = arg_value(rest, "--fg");
            let bg = arg_value(rest, "--bg");
            let rep = omnia_harness::artifact_os::verify_artifact_content(
                &content,
                fg.as_deref(),
                bg.as_deref(),
                None,
            );
            println!("{}", serde_json::to_string_pretty(&rep)?);
        }
        other => bail!("unknown omnia lifecycle subcommand `{other}`"),
    }
    Ok(())
}

fn run_skills_cmd(args: &[String]) -> Result<()> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia skills <route|vault|dag|pipelines|doctor> [query] [--workspace <dir>] [--limit <n>] [--json]"
        );
        return Ok(());
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    let workspace = resolve_workspace_arg(rest);
    let json_out = rest.iter().any(|a| a == "--json");
    let limit = arg_value(rest, "--limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(8);
    let reg = omnia_harness::skill_registry::SkillRegistry::new();
    let _ = reg.load_from_workspace(&workspace);
    let _ = reg.load_default_cold_vault();

    match sub {
        "route" | "vault" => {
            let q = extract_positional_prompt(rest)
                .or_else(|| arg_value(rest, "--query"))
                .unwrap_or_default();
            let res = reg.search_with_vault(&q, limit, true);
            if json_out {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!("Omnia Skills Route `{q}`:\n{}", serde_json::to_string_pretty(&res)?);
            }
        }
        "dag" => {
            let q = extract_positional_prompt(rest)
                .or_else(|| arg_value(rest, "--query"))
                .unwrap_or_else(|| "deep research rust studio".into());
            let dag = reg.compose_4stage_dag(&q, 3);
            println!("{}", serde_json::to_string_pretty(&dag)?);
        }
        "pipelines" => {
            let pipes = reg.pipelines();
            if json_out {
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "pipelines": pipes }))?);
            } else {
                println!("Omnia Pre-Wired Pipelines ({}):", pipes.len());
                for p in pipes {
                    let skill_count: usize = p.stages.iter().map(|s| s.skills.len()).sum();
                    println!(
                        "  {} — {} ({} stages, {} skills)",
                        p.id,
                        p.title,
                        p.stages.len(),
                        skill_count
                    );
                }
            }
        }
        "doctor" => {
            let doc = reg.doctor();
            println!("{}", serde_json::to_string_pretty(&doc)?);
        }
        other => bail!("unknown omnia skills subcommand `{other}`"),
    }
    Ok(())
}

fn run_mcp_cmd(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia --mcp [--workspace <dir>]\n\nStarts the global-ready stdio JSON-RPC 2.0 MCP server (2025-11-25..2024-11-05, roots/list, resources/list, resources/read, per-call cwd) exposing 16 compact tools:\n  - omni_search_skills\n  - omni_load_skill (< 15.5 KB safe ceiling)\n  - graphify_query\n  - rag_search\n  - omnia_super_engine\n  - omnia_deep_think\n  - omnia_net_lab\n  - omnia_studio_bridge\n  - omnia_artifact_inspect\n  - omnia_calc\n  - omnia_omni_search\n  - omnia_os_probe\n  - omnia_design_audit\n  - omnia_tri_bridge\n  - omnia_context_kernel\n  - omnia_notebook\nResources: notebooklm://library, notebooklm://quota, notebooklm://registry, notebooklm://profiles"
        );
        return Ok(());
    }
    let workspace = resolve_workspace_arg(args);
    mcp_server::run_mcp_stdio_server(&workspace)
}

fn run_learn_cmd(args: &[String]) -> Result<()> {
    use omnia_harness::artifact_os::LessonRecord;

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia learn <add|sync|status> [\"<lesson>\"] [--global] [--title <t>] [--cause <c>] [--invariant <i>] [--verify <cmd>] [--workspace <dir>] [--json]"
        );
        return Ok(());
    }
    let (sub, rest) = match args.first().map(String::as_str) {
        None => ("status", args),
        Some("status") => ("status", &args[1..]),
        Some("add") => ("add", &args[1..]),
        Some("sync") => ("sync", &args[1..]),
        Some(flag) if flag.starts_with("--") => ("status", args),
        Some(_) => ("add", args),
    };
    let workspace = resolve_workspace_arg(rest);
    let json_out = rest.iter().any(|a| a == "--json");
    let aos = open_cli_artifact_os(&workspace)?;
    let global_path = super_cmds::global_lessons_path();

    match sub {
        "status" => {
            let lessons = aos.list_lessons(None).map_err(|e| anyhow::anyhow!(e))?;
            let proj_count = lessons.iter().filter(|l| l.scope != "global").count();
            let glob_count = lessons.iter().filter(|l| l.scope == "global").count();
            let proj_path = super_cmds::project_lessons_path(&workspace);
            let payload = json!({
                "ok": true,
                "totalLessons": lessons.len(),
                "projectLessons": proj_count,
                "globalLessons": glob_count,
                "projectMirrorPath": proj_path.display().to_string(),
                "projectMirrorExists": proj_path.is_file(),
                "globalMirrorPath": global_path.display().to_string(),
                "globalMirrorExists": global_path.is_file(),
                "cap": super_cmds::GLOBAL_LESSONS_MAX_ENTRIES,
                "recent": lessons.iter().take(10).collect::<Vec<_>>(),
            });
            if json_out {
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                println!(
                    "Omnia Learn Status | total={} (project={} / global={}) | global_mirror={} (exists={})",
                    lessons.len(),
                    proj_count,
                    glob_count,
                    global_path.display(),
                    global_path.is_file()
                );
            }
        }
        "add" => {
            let is_global = rest.iter().any(|a| a == "--global" || a == "-g")
                || arg_value(rest, "--scope")
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("global"));
            let scope = if is_global { "global" } else { "project" };
            let positional = extract_positional_prompt(rest);
            let title = arg_value(rest, "--title")
                .or_else(|| positional.clone())
                .context("omnia learn add requires lesson text or --title <text>")?;
            let cause = arg_value(rest, "--cause")
                .or_else(|| arg_value(rest, "--content"))
                .unwrap_or_else(|| title.clone());
            let invariant = arg_value(rest, "--invariant")
                .or(positional)
                .unwrap_or_else(|| title.clone());
            let verify_cmd = arg_value(rest, "--verify").unwrap_or_default();
            let rec = LessonRecord {
                id: format!("lsn-{}", &omnia_core::uuid_v4()[..8]),
                scope: scope.to_string(),
                title,
                symptom: cause.clone(),
                root_cause: cause,
                invariant,
                anti_pattern: String::new(),
                verify_cmd,
                tags: vec!["cli".to_string(), scope.to_string()],
                provenance_sha: String::new(),
                promoted_skill_slug: None,
                overlap_warning: None,
                created_at_ms: omnia_core::now_epoch_ms(),
            };
            let saved = aos
                .capture_lesson(rec, !is_global)
                .map_err(|e| anyhow::anyhow!(e))?;
            let mirror_count = if is_global {
                let globals = aos
                    .list_lessons(Some("global"))
                    .map_err(|e| anyhow::anyhow!(e))?;
                let c = super_cmds::mirror_lessons_markdown(
                    &global_path,
                    "Omnia Global Lessons",
                    &globals,
                    super_cmds::GLOBAL_LESSONS_MAX_ENTRIES,
                )?;
                if let Some(ch) = super_cmds::discover_cross_host_lessons_path() {
                    let _ = super_cmds::mirror_lessons_markdown(
                        &ch,
                        "Omnia Global Lessons",
                        &globals,
                        super_cmds::GLOBAL_LESSONS_MAX_ENTRIES,
                    );
                }
                c
            } else {
                0
            };
            let payload = json!({
                "ok": true,
                "lesson": saved,
                "globalMirrorPath": if is_global { Some(global_path.display().to_string()) } else { None },
                "globalMirrorCount": mirror_count,
            });
            if json_out {
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                println!(
                    "Captured {} lesson `{}` ({}){}",
                    saved.scope,
                    saved.title,
                    saved.id,
                    if is_global {
                        format!(" -> mirrored to {}", global_path.display())
                    } else {
                        String::new()
                    }
                );
            }
        }
        "sync" => {
            let cross = super_cmds::discover_cross_host_lessons_path();
            let rep =
                super_cmds::sync_lessons_to_paths(&aos, &workspace, &global_path, cross.as_deref())?;
            if json_out {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "Synced lessons | total={} (project={} / global={}) | imported={} | global_mirror={} ({} entries)",
                    rep["totalLessons"].as_u64().unwrap_or(0),
                    rep["projectLessons"].as_u64().unwrap_or(0),
                    rep["globalLessons"].as_u64().unwrap_or(0),
                    rep["importedFromDisk"].as_u64().unwrap_or(0),
                    rep["globalMirrorPath"].as_str().unwrap_or("-"),
                    rep["globalMirrorCount"].as_u64().unwrap_or(0),
                );
            }
        }
        other => bail!("unknown omnia learn subcommand `{other}` (expected: add | sync | status)"),
    }
    Ok(())
}

fn run_proceed_cmd(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia proceed [status|on|off|recommended-only|full] [--workspace <dir>] [--json]"
        );
        return Ok(());
    }
    let workspace = resolve_workspace_arg(args);
    let json_out = args.iter().any(|a| a == "--json");
    let action_owned = extract_positional_prompt(args).unwrap_or_else(|| "status".to_string());
    let action = action_owned.split_whitespace().next().unwrap_or("status");

    if action.eq_ignore_ascii_case("status") {
        let state = super_cmds::read_engine_state(&workspace);
        let path = super_cmds::engine_state_path(&workspace);
        let payload = json!({
            "ok": true,
            "path": path.display().to_string(),
            "exists": path.is_file(),
            "state": state,
        });
        if json_out {
            println!("{}", serde_json::to_string_pretty(&payload)?);
        } else {
            println!(
                "Omnia Auto-Proceed | mode={} | autoProceed={} (enabled={}) | tokenBudget=null | {}",
                state.mode,
                state.auto_proceed.as_str(),
                state.auto_proceed_enabled,
                path.display()
            );
        }
        return Ok(());
    }

    let mode = super_cmds::AutoProceedMode::try_parse(action)?;
    let (state, path) = super_cmds::set_auto_proceed(&workspace, mode)?;
    let payload = json!({
        "ok": true,
        "path": path.display().to_string(),
        "state": state,
    });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!(
            "Updated autoProceed -> {} (enabled={}, tokenBudget=null) in {}",
            state.auto_proceed.as_str(),
            state.auto_proceed_enabled,
            path.display()
        );
    }
    Ok(())
}

fn build_super_forward_args(
    mode: &str,
    workspace: &std::path::Path,
    orig_args: &[String],
    augmented_prompt: &str,
) -> Vec<String> {
    const PASSTHROUGH_VALUE_FLAGS: &[&str] = &[
        "--model",
        "--base-url",
        "--api-base",
        "--api-key",
        "--wire-api",
        "--effort",
        "--reasoning-effort",
        "--thinking",
        "--output-format",
        "--approval-mode",
        "--max-turns",
        "--timeout-secs",
        "--timeout",
        "--config-dir",
        "--trajectory",
        "--out",
        "--research",
        "--think",
        "--proactive-lifecycle",
    ];
    let mut forwarded = vec!["--workspace".to_string(), workspace.display().to_string()];
    for &flag in PASSTHROUGH_VALUE_FLAGS {
        if let Some(v) = arg_value(orig_args, flag) {
            forwarded.push(flag.to_string());
            forwarded.push(v);
        }
    }
    let has_output_format = arg_value(orig_args, "--output-format").is_some();
    if !has_output_format && orig_args.iter().any(|a| a == "--json") {
        forwarded.push("--output-format".to_string());
        forwarded.push("json".to_string());
    }
    if orig_args.iter().any(|a| a == "--sandbox") {
        forwarded.push("--sandbox".to_string());
    } else if mode.eq_ignore_ascii_case("super_run")
        && arg_value(orig_args, "--approval-mode").is_none()
    {
        forwarded.push("--auto-approve".to_string());
    }
    forwarded.push("--prompt".to_string());
    forwarded.push(augmented_prompt.to_string());
    forwarded
}

fn run_super_workflow_cmd(mode: &str, args: &[String]) -> ExitCode {
    let is_run = mode.eq_ignore_ascii_case("super_run");
    if args.iter().any(|a| a == "--help" || a == "-h") {
        if is_run {
            println!(
                "Usage: omnia super-run [prompt...] [--cwd <dir>] [--model <id>] [--json] [--dry-run]\n\nActivates super_run (autoProceed=full, goalPersistence=true, ApprovalMode::Yolo, tokenBudget=null), appends additive steers, runs the prompt when supplied, and syncs global /learn lessons."
            );
        } else {
            println!(
                "Usage: omnia super-plan [prompt...] [--cwd <dir>] [--model <id>] [--json] [--dry-run]\n\nActivates super_plan (autoProceed=off, goalPersistence=false, tokenBudget=null), scaffolds ArtifactOs, prints Unified Capability Registry, and runs the prompt when supplied."
            );
        }
        return ExitCode::SUCCESS;
    }

    let workspace = resolve_workspace_arg(args);
    let json_out = args.iter().any(|a| a == "--json");
    let dry_run = args.iter().any(|a| a == "--dry-run" || a == "--no-run");
    let prompt_opt = if let Some(pf) = arg_value(args, "--prompt-file") {
        match fs::read_to_string(&pf) {
            Ok(s) if !s.trim().is_empty() => Some(s),
            Ok(_) => None,
            Err(e) => {
                eprintln!(
                    "omnia {} error reading --prompt-file: {}",
                    mode,
                    redact_secrets(&e.to_string())
                );
                return ExitCode::FAILURE;
            }
        }
    } else {
        arg_value(args, "--prompt")
            .or_else(|| extract_positional_prompt(args))
            .filter(|s| !s.trim().is_empty())
    };

    let os_opt = open_cli_artifact_os(&workspace).ok();
    let activation = if is_run {
        super_cmds::activate_super_run(&workspace, prompt_opt.as_deref(), os_opt.as_ref())
    } else {
        super_cmds::activate_super_plan(&workspace, prompt_opt.as_deref(), os_opt.as_ref())
    };

    let (state, state_path, caps) = match activation {
        Ok(triple) => triple,
        Err(e) => {
            eprintln!("omnia {} error: {}", mode, redact_secrets(&format!("{e:#}")));
            return ExitCode::FAILURE;
        }
    };
    let manifest = super_cmds::format_super_capability_manifest(&caps, mode);

    if prompt_opt.is_none() || dry_run {
        let payload = json!({
            "ok": true,
            "workflow": if is_run { "/super-run" } else { "/super-plan" },
            "executedPrompt": false,
            "statePath": state_path.display().to_string(),
            "state": state,
            "manifest": manifest,
            "capabilities": caps,
        });
        if json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into())
            );
        } else {
            println!(
                "Omnia {} Activated | mode={} | autoProceed={} | goalPersistence={} | tokenBudget=null",
                if is_run { "Super-Run" } else { "Super-Plan" },
                state.mode,
                state.auto_proceed.as_str(),
                state.goal_persistence
            );
            println!("  State File  : {}", state_path.display());
            if let Some(ref g) = state.active_goal {
                println!("  Active Goal : {g}");
            }
            println!("{manifest}");
        }
        return ExitCode::SUCCESS;
    }

    let raw_prompt = prompt_opt.unwrap_or_default();
    let augmented = format!("{raw_prompt}\n\n{manifest}");
    let forwarded = build_super_forward_args(mode, &workspace, args, &augmented);
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("omnia runtime error: {}", redact_secrets(&format!("{e:#}")));
            return ExitCode::FAILURE;
        }
    };
    let run_res = rt.block_on(run_agent_cmd(&forwarded));
    if is_run {
        if let Some(ref aos) = os_opt {
            let global_path = super_cmds::global_lessons_path();
            let cross = super_cmds::discover_cross_host_lessons_path();
            let _ =
                super_cmds::sync_lessons_to_paths(aos, &workspace, &global_path, cross.as_deref());
        }
    }
    match run_res {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("omnia {} error: {}", mode, redact_secrets(&format!("{e:#}")));
            ExitCode::FAILURE
        }
    }
}

fn run_super_dispatch_cmd(args: &[String]) -> ExitCode {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia super <plan|run|capabilities|status|workspaces|switch|audit|complete> [--cwd <dir>] [--all] [--json]"
        );
        return ExitCode::SUCCESS;
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    match sub {
        "plan" => run_super_workflow_cmd("super_plan", rest),
        "run" => run_super_workflow_cmd("super_run", rest),
        "workspaces" | "list" | "ls" => {
            let workspace = resolve_workspace_arg(rest);
            let json_out = rest.iter().any(|a| a == "--json");
            let rep = super_cmds::list_registered_workspaces(&[workspace]);
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!(
                    "Omnia Multi-Root Super Workspaces ({} tracked, {} active) | focus={}",
                    rep["totalCount"].as_u64().unwrap_or(0),
                    rep["activeCount"].as_u64().unwrap_or(0),
                    rep["activeWorkspace"].as_str().unwrap_or("(none)")
                );
                if let Some(arr) = rep["workspaces"].as_array() {
                    for w in arr {
                        println!(
                            "  [{}] {:<10} streak={}/{}  {}",
                            if w["active"].as_bool().unwrap_or(false) { "ACTIVE" } else { " idle " },
                            w["mode"].as_str().unwrap_or("idle"),
                            w["auditStreak"].as_u64().unwrap_or(0),
                            w["requiredAuditStreak"].as_u64().unwrap_or(3),
                            w["path"].as_str().unwrap_or("-")
                        );
                    }
                }
            }
            ExitCode::SUCCESS
        }
        "switch" | "use" => {
            let workspace = resolve_workspace_arg(rest);
            let json_out = rest.iter().any(|a| a == "--json");
            let target = extract_positional_prompt(rest)
                .unwrap_or_else(|| workspace.display().to_string());
            match super_cmds::set_active_super_workspace(&target, &[workspace]) {
                Ok(resolved) => {
                    let st = super_cmds::read_engine_state(&resolved);
                    if json_out {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "ok": true,
                                "activeWorkspace": resolved.display().to_string(),
                                "state": st,
                            }))
                            .unwrap_or_else(|_| "{}".into())
                        );
                    } else {
                        println!(
                            "Switched focused Super workspace -> {} (mode={})",
                            resolved.display(),
                            st.mode
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("omnia super switch error: {}", redact_secrets(&format!("{e:#}")));
                    ExitCode::FAILURE
                }
            }
        }
        "capabilities" | "caps" => {
            let workspace = resolve_workspace_arg(rest);
            let json_out = rest.iter().any(|a| a == "--json");
            let caps = super_cmds::build_cli_unified_capabilities(&workspace);
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&caps).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!(
                    "Omnia Unified Capabilities v{} ({} crates)",
                    caps["version"].as_str().unwrap_or("-"),
                    caps["crates"]["count"].as_u64().unwrap_or(18)
                );
                println!(
                    "  Skills      : {} active / {} Cold Vault (startup ~{} tok)",
                    caps["skills"]["activeCount"].as_u64().unwrap_or(0),
                    caps["skills"]["coldVaultCount"].as_u64().unwrap_or(0),
                    caps["skills"]["startupTokensEst"].as_u64().unwrap_or(0)
                );
                println!(
                    "  MCP Tools   : {} | Plugins: {} | Local MCP configs: {} | agy-fast: {}",
                    caps["mcpTools"].as_array().map_or(0, Vec::len),
                    caps["plugins"]["count"].as_u64().unwrap_or(0),
                    caps["mcpServers"].as_array().map_or(0, Vec::len),
                    caps["agyFastBridge"]["detected"].as_bool().unwrap_or(false)
                );
                println!(
                    "  Workflows   : /super-plan, /super-run | Approval: yolo | Token Budget: null"
                );
            }
            ExitCode::SUCCESS
        }
        "status" => {
            let workspace = resolve_workspace_arg(rest);
            let json_out = rest.iter().any(|a| a == "--json");
            if rest.iter().any(|a| a == "--all") {
                let rep = super_cmds::list_registered_workspaces(&[workspace]);
                if json_out {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                    );
                } else {
                    println!(
                        "Omnia Multi-Root Super Status ({} tracked, {} active) | focus={}",
                        rep["totalCount"].as_u64().unwrap_or(0),
                        rep["activeCount"].as_u64().unwrap_or(0),
                        rep["activeWorkspace"].as_str().unwrap_or("(none)")
                    );
                    if let Some(arr) = rep["workspaces"].as_array() {
                        for w in arr {
                            println!(
                                "  [{}] {:<10} streak={}/{}  {}",
                                if w["active"].as_bool().unwrap_or(false) { "ACTIVE" } else { " idle " },
                                w["mode"].as_str().unwrap_or("idle"),
                                w["auditStreak"].as_u64().unwrap_or(0),
                                w["requiredAuditStreak"].as_u64().unwrap_or(3),
                                w["path"].as_str().unwrap_or("-")
                            );
                        }
                    }
                }
                return ExitCode::SUCCESS;
            }
            let state = super_cmds::read_engine_state(&workspace);
            let path = super_cmds::engine_state_path(&workspace);
            let payload = json!({
                "ok": true,
                "path": path.display().to_string(),
                "exists": path.is_file(),
                "state": state,
            });
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!(
                    "Omnia Super Status | mode={} | autoProceed={} | goalPersistence={} | auditStreak={}/3 | tokenBudget=null",
                    state.mode,
                    state.auto_proceed.as_str(),
                    state.goal_persistence,
                    state.audit_streak
                );
            }
            ExitCode::SUCCESS
        }
        "audit" => {
            let workspace = resolve_workspace_arg(rest);
            let reviewer = arg_value(rest, "--reviewer").unwrap_or_else(|| "cli-verifier".into());
            let sha = arg_value(rest, "--sha")
                .or_else(|| extract_positional_prompt(rest))
                .unwrap_or_default();
            let findings = arg_value(rest, "--findings")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let notes = arg_value(rest, "--notes").unwrap_or_default();
            match super_cmds::record_super_audit(&workspace, &reviewer, &sha, findings, &notes) {
                Ok(rep) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("omnia super audit error: {}", redact_secrets(&format!("{e:#}")));
                    ExitCode::FAILURE
                }
            }
        }
        "complete" => {
            let workspace = resolve_workspace_arg(rest);
            let force = rest.iter().any(|a| a == "--force");
            let cancel = rest.iter().any(|a| a == "--cancel");
            if rest.iter().any(|a| a == "--all") {
                let rep = super_cmds::complete_all_super_workspaces(cancel, force, &[workspace]);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                );
                return ExitCode::SUCCESS;
            }
            let status = arg_value(rest, "--status").unwrap_or_else(|| {
                if cancel { "cancelled".into() } else { "completed".into() }
            });
            let reason = arg_value(rest, "--reason")
                .or_else(|| extract_positional_prompt(rest))
                .unwrap_or_default();
            let os_opt = open_cli_artifact_os(&workspace).ok();
            match super_cmds::complete_super_workflow(
                &workspace,
                &status,
                &reason,
                force,
                os_opt.as_ref(),
            ) {
                Ok(rep) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&rep).unwrap_or_else(|_| "{}".into())
                    );
                    if rep["ok"].as_bool().unwrap_or(false) {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(e) => {
                    eprintln!(
                        "omnia super complete error: {}",
                        redact_secrets(&format!("{e:#}"))
                    );
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!(
                "Unknown omnia super subcommand `{other}` (expected: plan|run|capabilities|status|audit|complete)."
            );
            ExitCode::FAILURE
        }
    }
}

fn run_profile_cmd(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia profile [status|show|set <key> <value>|set --patch '<json>'|reset] [--json] [--profile-file <path>]"
        );
        return Ok(());
    }
    let json_out = args.iter().any(|a| a == "--json");
    let profile_path = arg_value(args, "--profile-file")
        .map(PathBuf::from)
        .unwrap_or_else(super_cmds::standing_user_profile_path);
    let (sub, rest) = match args.first().map(String::as_str) {
        None => ("status", args),
        Some("status" | "show") => ("status", &args[1..]),
        Some("set") => ("set", &args[1..]),
        Some("reset") => ("reset", &args[1..]),
        Some(flag) if flag.starts_with("--") => ("status", args),
        Some(other) => bail!("unknown omnia profile subcommand `{other}` (expected: status|show|set|reset)"),
    };

    match sub {
        "status" => {
            let prof = super_cmds::load_standing_user_profile_from(&profile_path);
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "path": profile_path.display().to_string(),
                        "exists": profile_path.is_file(),
                        "profile": prof,
                        "dnaTail": super_cmds::format_standing_user_dna_tail(&prof),
                    }))?
                );
            } else {
                for l in super_cmds::format_standing_user_profile_lines(&prof, &profile_path) {
                    println!("{l}");
                }
            }
        }
        "set" => {
            let mut prof = super_cmds::load_standing_user_profile_from(&profile_path);
            if let Some(raw_patch) = arg_value(rest, "--patch") {
                let patch: serde_json::Value =
                    serde_json::from_str(&raw_patch).context("invalid JSON for --patch")?;
                super_cmds::apply_standing_profile_patch(&mut prof, &patch)?;
            } else {
                let positional = extract_positional_prompt(rest).unwrap_or_default();
                let mut parts = positional.splitn(2, char::is_whitespace);
                let key = parts
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .context("omnia profile set requires `<key> <value>` or `--patch '<json>'`")?;
                let val = parts
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .context("omnia profile set requires a value after `<key>`")?;
                super_cmds::apply_standing_profile_kv(&mut prof, key, val)?;
            }
            let saved = super_cmds::save_standing_user_profile_to(&profile_path, &mut prof)?;
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "updated": true,
                        "path": saved.display().to_string(),
                        "profile": prof,
                        "dnaTail": super_cmds::format_standing_user_dna_tail(&prof),
                    }))?
                );
            } else {
                for l in super_cmds::format_standing_user_profile_lines(&prof, &saved) {
                    println!("{l}");
                }
            }
        }
        "reset" => {
            let (prof, saved) = super_cmds::reset_standing_user_profile_at(&profile_path)?;
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "reset": true,
                        "path": saved.display().to_string(),
                        "profile": prof,
                    }))?
                );
            } else {
                println!("Reset Standing User DNA profile to defaults in {}", saved.display());
                for l in super_cmds::format_standing_user_profile_lines(&prof, &saved) {
                    println!("{l}");
                }
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InspectCliArgs {
    target_path: Option<String>,
    list_formats: bool,
    max_bytes: Option<usize>,
    json_out: bool,
}

fn parse_inspect_cli_args(args: &[String]) -> Result<InspectCliArgs> {
    let list_formats = args.iter().any(|a| a == "--formats");
    let json_out = args.iter().any(|a| a == "--json");
    let max_bytes = match arg_value(args, "--max-bytes") {
        Some(raw) => {
            let n: usize = raw.parse().context("invalid integer for --max-bytes")?;
            Some(n.clamp(1_024, 128 * 1024 * 1024))
        }
        None => None,
    };
    let target_path = extract_positional_prompt(args)
        .or_else(|| arg_value(args, "--file"))
        .filter(|s| !s.trim().is_empty());
    Ok(InspectCliArgs {
        target_path,
        list_formats,
        max_bytes,
        json_out,
    })
}

fn run_inspect_cmd(args: &[String]) -> Result<()> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia inspect <path> [--json] [--max-bytes <n>] [--cwd <dir>]\n       omnia inspect --formats [--json]"
        );
        return Ok(());
    }
    let parsed = parse_inspect_cli_args(args)?;
    if parsed.list_formats {
        let formats = omnia_workspace_ops::artifact_inspect::supported_formats();
        if parsed.json_out {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "count": formats.len(),
                    "formats": formats,
                }))?
            );
        } else {
            let val = serde_json::to_value(&formats)?;
            println!("Omnia Artifact Inspector Supported Formats ({}):", formats.len());
            if let Some(arr) = val.as_array() {
                for f in arr {
                    println!(
                        "  {:<14} — {}",
                        f["id"]
                            .as_str()
                            .or_else(|| f["name"].as_str())
                            .unwrap_or("-"),
                        f["description"]
                            .as_str()
                            .or_else(|| f["summary"].as_str())
                            .unwrap_or("")
                    );
                }
            }
        }
        return Ok(());
    }

    let raw_target = parsed
        .target_path
        .context("omnia inspect requires `<path>` (or `--formats`)")?;
    let candidate = PathBuf::from(&raw_target);
    let resolved = if candidate.is_absolute() {
        candidate
    } else {
        resolve_workspace_arg(args).join(candidate)
    };
    let report = omnia_workspace_ops::artifact_inspect::inspect_artifact_path(
        &resolved,
        parsed.max_bytes,
    )
    .map_err(|e| anyhow::anyhow!(e))?;
    let val = redact_json_value(serde_json::to_value(&report)?);
    if parsed.json_out {
        println!("{}", serde_json::to_string_pretty(&val)?);
    } else {
        for line in super_cmds::format_artifact_inspect_summary_lines(&val) {
            println!("{line}");
        }
    }
    Ok(())
}

fn run_calc_cmd(args: &[String]) -> Result<bool> {
    use omnia_core::calc_engine::{calc_capabilities_json, eval_request, CalcRequest};

    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: omnia calc <expr...> [--precision N] [--capabilities] [--json]");
        return Ok(true);
    }
    let json_out = args.iter().any(|a| a == "--json");
    if args.iter().any(|a| a == "--capabilities") {
        let caps = calc_capabilities_json();
        println!("{}", serde_json::to_string_pretty(&caps)?);
        return Ok(true);
    }
    let precision = match arg_value(args, "--precision") {
        Some(raw) => Some(raw.parse::<usize>().context("invalid integer for --precision")?),
        None => None,
    };
    let mut expr_parts: Vec<&str> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            expr_parts.extend(args[i + 1..].iter().map(String::as_str));
            break;
        }
        if a == "--precision" {
            i += 2;
            continue;
        }
        if a == "--json" || a == "--capabilities" || a.starts_with("--precision=") {
            i += 1;
            continue;
        }
        expr_parts.push(a);
        i += 1;
    }
    let expr = expr_parts.join(" ");
    if expr.trim().is_empty() {
        bail!("omnia calc requires an expression (or --capabilities)");
    }
    let res = eval_request(&CalcRequest { expr, precision });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&res)?);
        return Ok(res.ok);
    }
    if !res.ok {
        eprintln!(
            "omnia calc error: {}",
            res.error.as_deref().unwrap_or("evaluation failed")
        );
        return Ok(false);
    }
    if let Some(ref u) = res.unit {
        println!("{} {u}", res.formatted);
    } else {
        println!("{}", res.formatted);
    }
    if let Some(ref b) = res.bases {
        println!(
            "  bases: dec={} | hex={} | bin={} | oct={}",
            b.dec, b.hex, b.bin, b.oct
        );
    }
    for s in res.steps.iter().take(6) {
        println!("  step : {} => {}", s.label, s.value);
    }
    Ok(true)
}

fn collect_bounded_files(
    root: &std::path::Path,
    rel_subdirs: &[&str],
    exts: &[&str],
    max_depth: usize,
    max_files: usize,
) -> Vec<PathBuf> {
    const SKIP_DIRS: &[&str] = &[
        ".git",
        "target",
        "node_modules",
        "build",
        "dist",
        "__pycache__",
        ".next",
        ".vite",
    ];
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = Vec::new();
    if rel_subdirs.is_empty() {
        stack.push((root.to_path_buf(), 0));
    } else {
        for sub in rel_subdirs {
            let p = root.join(sub);
            if p.is_file() {
                out.push(p);
            } else if p.is_dir() {
                stack.push((p, 0));
            }
        }
    }
    while let Some((dir, depth)) = stack.pop() {
        if out.len() >= max_files {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for path in children {
            if out.len() >= max_files {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if depth < max_depth {
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("");
                    if !SKIP_DIRS.iter().any(|skip| skip.eq_ignore_ascii_case(name)) {
                        stack.push((path, depth + 1));
                    }
                }
            } else if meta.is_file() && meta.len() <= 131_072 {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if exts.is_empty() || exts.iter().any(|e| *e == ext) {
                    out.push(path);
                }
            }
        }
    }
    out
}

fn file_ebbinghaus_freshness(path: &std::path::Path) -> f64 {
    let now = std::time::SystemTime::now();
    let age_days = fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|mt| now.duration_since(mt).ok())
        .map_or(0.0, |d| d.as_secs_f64() / 86_400.0);
    let decay = (-age_days.max(0.0) / 30.0).exp();
    (decay * 10_000.0).round() / 10_000.0
}

fn score_text_tokens(text_lower: &str, path_lower: &str, tokens: &[String]) -> f64 {
    let mut score = 0.0f64;
    for tok in tokens {
        if path_lower.contains(tok.as_str()) {
            score += 4.0;
        }
        let hits = text_lower.matches(tok.as_str()).take(12).count();
        if hits > 0 {
            score += 1.0 + (hits as f64).ln_1p();
        }
    }
    score
}

fn find_first_matching_line(content: &str, tokens: &[String], symbol_only: bool) -> Option<(usize, String)> {
    const SYM_PREFIXES: &[&str] = &[
        "pub fn ",
        "fn ",
        "pub async fn ",
        "async fn ",
        "pub struct ",
        "struct ",
        "pub enum ",
        "enum ",
        "pub trait ",
        "trait ",
        "impl ",
        "export function ",
        "export const ",
        "class ",
        "def ",
    ];
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if symbol_only && !SYM_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if tokens.iter().any(|t| low.contains(t.as_str())) {
            let preview: String = trimmed.chars().take(120).collect();
            return Some((idx + 1, redact_secrets(&preview)));
        }
    }
    None
}

/// Deterministic bounded 4-way RRF Omni-Search across workspace code, memory/governance docs,
/// symbol/graph headers, and `.agents/skills/*/SKILL.md` with Ebbinghaus freshness scoring.
pub(crate) fn run_omni_rrf_search(
    workspace: &std::path::Path,
    query: &str,
    scope: &str,
    limit: usize,
) -> serde_json::Value {
    use std::collections::BTreeMap;

    let clean_ws = sanitize_windows_path(workspace);
    let capped_limit = limit.clamp(1, 50);
    let scope_norm = scope.trim().to_ascii_lowercase();
    let tokens: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() >= 2)
        .take(12)
        .collect();
    if tokens.is_empty() {
        return json!({
            "ok": true,
            "query": query,
            "scope": scope_norm,
            "workspace": clean_ws.display().to_string(),
            "limit": capped_limit,
            "totalCandidates": 0,
            "laneCounts": { "code": 0, "memory": 0, "graph": 0, "skills": 0 },
            "hits": []
        });
    }

    let want_all = scope_norm.is_empty() || scope_norm == "all";
    let want_code = want_all || scope_norm == "code";
    let want_memory = want_all || scope_norm == "memory";
    let want_graph = want_all || scope_norm == "graph";
    let want_skills = want_all || scope_norm == "skills";

    struct LaneHit {
        rel_path: String,
        raw_score: f64,
        freshness: f64,
        line: usize,
        snippet: String,
    }

    let make_rel = |p: &std::path::Path| -> String {
        p.strip_prefix(&clean_ws)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/")
    };

    let mut code_hits: Vec<LaneHit> = Vec::new();
    let mut graph_hits: Vec<LaneHit> = Vec::new();
    if want_code || want_graph {
        let code_files = collect_bounded_files(
            &clean_ws,
            &[],
            &["rs", "ts", "tsx", "js", "mjs", "py", "ps1", "css", "toml", "json"],
            4,
            500,
        );
        for fp in code_files {
            let Ok(content) = fs::read_to_string(&fp) else {
                continue;
            };
            let rel = make_rel(&fp);
            let rel_low = rel.to_ascii_lowercase();
            let low = content.to_ascii_lowercase();
            let freshness = file_ebbinghaus_freshness(&fp);
            if want_code {
                let sc = score_text_tokens(&low, &rel_low, &tokens);
                if sc > 0.0 {
                    let (line, snippet) = find_first_matching_line(&content, &tokens, false)
                        .unwrap_or_else(|| (1, rel.clone()));
                    code_hits.push(LaneHit {
                        rel_path: rel.clone(),
                        raw_score: sc,
                        freshness,
                        line,
                        snippet,
                    });
                }
            }
            if want_graph {
                if let Some((line, snippet)) = find_first_matching_line(&content, &tokens, true) {
                    let sc = score_text_tokens(&snippet.to_ascii_lowercase(), &rel_low, &tokens)
                        + 2.0;
                    graph_hits.push(LaneHit {
                        rel_path: rel,
                        raw_score: sc,
                        freshness,
                        line,
                        snippet,
                    });
                }
            }
        }
    }

    let mut memory_hits: Vec<LaneHit> = Vec::new();
    if want_memory {
        let mem_files = collect_bounded_files(
            &clean_ws,
            &[
                "docs/workspace",
                "docs/handoff",
                "docs/research",
                ".agents/memory",
                "AGENTS.md",
                "README.md",
            ],
            &["md", "txt"],
            3,
            200,
        );
        for fp in mem_files {
            let Ok(content) = fs::read_to_string(&fp) else {
                continue;
            };
            let rel = make_rel(&fp);
            let rel_low = rel.to_ascii_lowercase();
            let low = content.to_ascii_lowercase();
            let freshness = file_ebbinghaus_freshness(&fp);
            let sc = score_text_tokens(&low, &rel_low, &tokens) * (0.7 + 0.3 * freshness);
            if sc > 0.0 {
                let (line, snippet) = find_first_matching_line(&content, &tokens, false)
                    .unwrap_or_else(|| (1, rel.clone()));
                memory_hits.push(LaneHit {
                    rel_path: rel,
                    raw_score: sc,
                    freshness,
                    line,
                    snippet,
                });
            }
        }
    }

    let mut skill_hits: Vec<LaneHit> = Vec::new();
    if want_skills {
        let skill_files =
            collect_bounded_files(&clean_ws, &[".agents/skills"], &["md"], 3, 200);
        for fp in skill_files {
            let Ok(content) = fs::read_to_string(&fp) else {
                continue;
            };
            let rel = make_rel(&fp);
            let rel_low = rel.to_ascii_lowercase();
            let low = content.to_ascii_lowercase();
            let freshness = file_ebbinghaus_freshness(&fp);
            let sc = score_text_tokens(&low, &rel_low, &tokens);
            if sc > 0.0 {
                let (line, snippet) = find_first_matching_line(&content, &tokens, false)
                    .unwrap_or_else(|| (1, rel.clone()));
                skill_hits.push(LaneHit {
                    rel_path: rel,
                    raw_score: sc,
                    freshness,
                    line,
                    snippet,
                });
            }
        }
    }

    let lane_counts = json!({
        "code": code_hits.len(),
        "memory": memory_hits.len(),
        "graph": graph_hits.len(),
        "skills": skill_hits.len(),
    });

    struct FusedEntry {
        rrf_score: f64,
        freshness: f64,
        lanes: Vec<String>,
        line: usize,
        snippet: String,
    }
    let mut fused: BTreeMap<String, FusedEntry> = BTreeMap::new();
    for (lane_name, mut hits) in [
        ("code", code_hits),
        ("memory", memory_hits),
        ("graph", graph_hits),
        ("skills", skill_hits),
    ] {
        hits.sort_by(|a, b| {
            b.raw_score
                .total_cmp(&a.raw_score)
                .then_with(|| a.rel_path.cmp(&b.rel_path))
        });
        for (idx, h) in hits.into_iter().take(60).enumerate() {
            let contrib = (1.0 / (60.0 + (idx + 1) as f64)) * (0.85 + 0.15 * h.freshness);
            let entry = fused.entry(h.rel_path).or_insert_with(|| FusedEntry {
                rrf_score: 0.0,
                freshness: h.freshness,
                lanes: Vec::new(),
                line: h.line,
                snippet: h.snippet.clone(),
            });
            entry.rrf_score += contrib;
            if !entry.lanes.iter().any(|l| l == lane_name) {
                entry.lanes.push(lane_name.to_string());
            }
        }
    }

    let total_candidates = fused.len();
    let mut ranked: Vec<(String, FusedEntry)> = fused.into_iter().collect();
    ranked.sort_by(|a, b| {
        b.1.rrf_score
            .total_cmp(&a.1.rrf_score)
            .then_with(|| a.0.cmp(&b.0))
    });

    let hits_json: Vec<serde_json::Value> = ranked
        .into_iter()
        .take(capped_limit)
        .enumerate()
        .map(|(i, (path, e))| {
            json!({
                "rank": i + 1,
                "rrfScore": (e.rrf_score * 100_000.0).round() / 100_000.0,
                "freshness": e.freshness,
                "lanes": e.lanes,
                "path": path,
                "line": e.line,
                "snippet": e.snippet,
            })
        })
        .collect();

    json!({
        "ok": true,
        "query": query,
        "scope": if want_all { "all" } else { scope_norm.as_str() },
        "workspace": clean_ws.display().to_string(),
        "limit": capped_limit,
        "totalCandidates": total_candidates,
        "laneCounts": lane_counts,
        "hits": hits_json,
    })
}

fn run_search_cmd(args: &[String]) -> Result<()> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia search <query...> [--scope all|code|memory|graph|skills] [--limit N] [--cwd <dir>] [--json]"
        );
        return Ok(());
    }
    let workspace = resolve_workspace_arg(args);
    let json_out = args.iter().any(|a| a == "--json");
    let scope = arg_value(args, "--scope").unwrap_or_else(|| "all".into());
    let limit = arg_value(args, "--limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(10);
    let query = extract_positional_prompt(args)
        .or_else(|| arg_value(args, "--query"))
        .unwrap_or_default();
    if query.trim().is_empty() {
        bail!("omnia search requires a query string");
    }
    let report = run_omni_rrf_search(&workspace, &query, &scope, limit);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "Omnia 4-Way RRF Search `{}` (scope={} | candidates={} | code={} mem={} graph={} skills={})",
        query,
        report["scope"].as_str().unwrap_or("all"),
        report["totalCandidates"].as_u64().unwrap_or(0),
        report["laneCounts"]["code"].as_u64().unwrap_or(0),
        report["laneCounts"]["memory"].as_u64().unwrap_or(0),
        report["laneCounts"]["graph"].as_u64().unwrap_or(0),
        report["laneCounts"]["skills"].as_u64().unwrap_or(0)
    );
    if let Some(hits) = report["hits"].as_array() {
        for h in hits {
            let lanes: Vec<&str> = h["lanes"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
                .unwrap_or_default();
            println!(
                "  #{:<2} [{}] rrf={:.5} fresh={:.2} {}:{} — {}",
                h["rank"].as_u64().unwrap_or(0),
                lanes.join("+"),
                h["rrfScore"].as_f64().unwrap_or(0.0),
                h["freshness"].as_f64().unwrap_or(1.0),
                h["path"].as_str().unwrap_or("-"),
                h["line"].as_u64().unwrap_or(1),
                h["snippet"].as_str().unwrap_or("")
            );
        }
    }
    Ok(())
}

fn run_os_probe_cmd(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: omnia os-probe [--cwd <dir>] [--json]");
        return Ok(());
    }
    let cwd = resolve_workspace_arg(args);
    let json_out = args.iter().any(|a| a == "--json");
    let snap = omnia_workspace_ops::os_desktop_probe::probe_os_desktop_snapshot(&cwd);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&snap)?);
        return Ok(());
    }
    let browsers: Vec<&str> = snap
        .browser_engines_detected
        .iter()
        .filter(|b| b.installed)
        .map(|b| b.name.as_str())
        .collect();
    let tools: Vec<&str> = snap
        .shell_capabilities
        .iter()
        .filter(|t| t.available)
        .map(|t| t.tool.as_str())
        .collect();
    println!(
        "Omnia OS/Desktop Probe [{}] | {} {} ({}) | {} cores | page={} B",
        snap.status,
        snap.os_name,
        snap.os_family,
        snap.os_arch,
        snap.cpu_logical_cores,
        snap.page_size_bytes
    );
    println!(
        "  Workspace : valid={} reparse={} drive={} | targetLayoutSafe={}",
        snap.workspace_valid,
        snap.workspace_is_reparse_point,
        snap.cwd_drive_kind,
        snap.memory_and_runtime_hints.target_layout_safe
    );
    println!(
        "  Desktop   : backend={} uia={} webview2={} conpty={} dpi={}",
        snap.computer_use_readiness.wayland_or_win32_backend,
        snap.computer_use_readiness.uia_server_available,
        snap.computer_use_readiness.webview2_runtime_present,
        snap.computer_use_readiness.conpty_supported,
        snap.computer_use_readiness.dpi_aware_manifest_present
    );
    println!(
        "  Browsers  : {}",
        if browsers.is_empty() {
            "none".to_string()
        } else {
            browsers.join(", ")
        }
    );
    println!(
        "  ShellTools: {}",
        if tools.is_empty() {
            "none".to_string()
        } else {
            tools.join(", ")
        }
    );
    Ok(())
}

fn run_design_audit_cmd(args: &[String]) -> Result<()> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: omnia design-audit <path> [--json]");
        return Ok(());
    }
    let json_out = args.iter().any(|a| a == "--json");
    let raw_target = extract_positional_prompt(args)
        .or_else(|| arg_value(args, "--file"))
        .filter(|s| !s.trim().is_empty())
        .context("omnia design-audit requires <path>")?;
    let candidate = PathBuf::from(&raw_target);
    let resolved = if candidate.is_absolute() {
        candidate
    } else {
        resolve_workspace_arg(args).join(candidate)
    };
    let report = omnia_workspace_ops::os_desktop_probe::audit_design_tokens_path(&resolved)
        .map_err(|e| anyhow::anyhow!(e))?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "Omnia Design Audit [{}] | {} ({}) | score={}/100 | tokens={}",
        report.status,
        report.source_name,
        report.input_format,
        report.design_score,
        report.tokens_parsed
    );
    println!(
        "  WCAG      : AAA={} | AA={} | AA-Large/UI={} | FAIL={} | worst={}",
        report.aaa_count,
        report.aa_count,
        report.aa_large_ui_count,
        report.fail_count,
        report
            .worst_contrast_ratio
            .map_or_else(|| "-".into(), |r| format!("{r:.2}:1"))
    );
    println!(
        "  Hygiene   : backdrop-filter={} | externalCDNs={} | reducedMotion={} | focusVisible={}",
        report.backdrop_filter_count,
        report.external_cdn_urls.len(),
        report.a11y_reduced_motion_supported,
        report.a11y_focus_visible_supported
    );
    for rec in report.recommendations.iter().take(6) {
        println!("  rec       : {rec}");
    }
    Ok(())
}

fn parse_verify_checks(raw: Option<&str>) -> Vec<String> {
    match raw {
        Some(s) => s
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToString::to_string)
            .collect(),
        None => Vec::new(),
    }
}

fn run_bridge_cmd(args: &[String]) -> Result<()> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: omnia bridge [--cwd <dir>] [--json]");
        return Ok(());
    }
    let cwd = resolve_workspace_arg(args);
    let json_out = args.iter().any(|a| a == "--json");
    let report = notebook_cli::probe_enriched_tri_target_bridge(&cwd, None);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    println!(
        "Omnia Tri-Target Bridge [{}] | Parity Score: {}/100 | Unified MCP: {} (16 Omnia + 12 agy-fast lazy)",
        report["status"].as_str().unwrap_or("ok"),
        report["parityScore"].as_u64().unwrap_or(0),
        report["unifiedMcpToolsCount"].as_u64().unwrap_or(28)
    );
    println!(
        "  Omnia       : {} skills (target {}) | {} MCP tools | profile={} (alwaysOn={} swarm={}) | lessons={}",
        report["omnia"]["workspaceSkillsCount"].as_u64().unwrap_or(0),
        report["skillTargets"]["omniaWorkspaceSkillsTarget"].as_u64().unwrap_or(31),
        report["omnia"]["mcpToolsCount"].as_u64().unwrap_or(16),
        report["omnia"]["userProfilePresent"].as_bool().unwrap_or(false),
        report["omnia"]["userProfileAlwaysOn"].as_bool().unwrap_or(false),
        report["omnia"]["maxConcurrentSwarm"].as_u64().unwrap_or(0),
        report["omnia"]["globalLessonsCount"].as_u64().unwrap_or(0)
    );
    println!(
        "  agy-fast    : installed={} ver={} | hooks={} | lazyMcp={} ({} tools) | vault={} ({} skills) | shield={}",
        report["agyFast"]["installed"].as_bool().unwrap_or(false),
        report["agyFast"]["version"].as_str().unwrap_or("-"),
        report["agyFast"]["hooksCount"].as_u64().unwrap_or(0),
        report["agyFast"]["mcpLazyMode"].as_bool().unwrap_or(false),
        report["agyFast"]["mcpToolsParityCount"].as_u64().unwrap_or(0),
        report["agyFast"]["omniVaultPresent"].as_bool().unwrap_or(false),
        report["agyFast"]["omniVaultSkillsCount"].as_u64().unwrap_or(0),
        report["agyFast"]["shield"]["stopHookShieldEnabled"].as_bool().unwrap_or(false)
    );
    println!(
        "  Antigravity : cli={} | mcpServers={} | plugins={}/{} enabled | globalSkills={} (target {}) | slash={}",
        report["antigravity"]["agyCliOnPath"].as_bool().unwrap_or(false),
        report["antigravity"]["globalMcpServers"].as_array().map_or(0, Vec::len),
        report["antigravity"]["pluginsEnabled"].as_u64().unwrap_or(0),
        report["antigravity"]["pluginsTotal"].as_u64().unwrap_or(0),
        report["antigravity"]["globalSkillsCount"].as_u64().unwrap_or(0),
        report["skillTargets"]["globalAntigravitySkillsTarget"].as_u64().unwrap_or(27),
        report["antigravity"]["slashSkillsPresent"].as_array().map_or(0, Vec::len)
    );
    let rows = report["parityMatrix"].as_array().cloned().unwrap_or_default();
    println!("  Capability Matrix ({} rows):", rows.len());
    for row in &rows {
        println!(
            "    {:<34} | Omnia:{} | agy-fast:{} | agy:{} | {}",
            row["capability"].as_str().unwrap_or("-"),
            if row["omnia"].as_bool().unwrap_or(false) { "Y" } else { "-" },
            if row["agyFast"].as_bool().unwrap_or(false) { "Y" } else { "-" },
            if row["antigravity"].as_bool().unwrap_or(false) { "Y" } else { "-" },
            row["notes"].as_str().unwrap_or("")
        );
    }
    if let Some(gaps) = report["gaps"].as_array() {
        for gap in gaps.iter().take(6) {
            if let Some(g) = gap.as_str() {
                println!("  gap         : {g}");
            }
        }
    }
    if let Some(recs) = report["recommendations"].as_array() {
        for rec in recs.iter().take(6) {
            if let Some(r) = rec.as_str() {
                println!("  rec         : {r}");
            }
        }
    }
    Ok(())
}

fn run_verify_cmd(args: &[String]) -> Result<bool> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia verify [path] [--checks all|preservation,contrast,tokens,secrets,skill-doctor,slop,hygiene] [--cwd <dir>] [--json]"
        );
        return Ok(true);
    }
    let cwd = resolve_workspace_arg(args);
    let json_out = args.iter().any(|a| a == "--json");
    let checks = parse_verify_checks(arg_value(args, "--checks").as_deref());
    let target = match extract_positional_prompt(args)
        .or_else(|| arg_value(args, "--file"))
        .filter(|s| !s.trim().is_empty())
    {
        Some(raw) => {
            let p = PathBuf::from(&raw);
            if p.is_absolute() {
                p
            } else {
                cwd.join(p)
            }
        }
        None => cwd,
    };
    let report = match omnia_workspace_ops::tri_target_bridge::run_deterministic_verifiers(
        &target, &checks,
    ) {
        Ok(r) => r,
        Err(e) => {
            let safe_err = redact_secrets(&e);
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "ok": false,
                        "passed": false,
                        "error": safe_err
                    }))?
                );
                return Ok(false);
            }
            bail!("{safe_err}");
        }
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(report.passed);
    }
    println!(
        "Omnia Deterministic Verify [{}] | target={} | files={} | checks={}/{} passed (failed={})",
        if report.passed { "PASS" } else { "FAIL" },
        report.target_label,
        report.files_scanned,
        report.passed_checks,
        report.total_checks,
        report.failed_checks
    );
    for r in &report.results {
        println!(
            "  [{}] {:<14} findings={:<3} — {}",
            if r.passed { "PASS" } else { "FAIL" },
            r.check,
            r.count,
            r.summary
        );
    }
    for f in report.findings.iter().take(12) {
        println!(
            "  ! [{}] {}:{} — {}",
            f.check,
            f.file,
            f.line.map_or_else(|| "-".into(), |l| l.to_string()),
            redact_secrets(&f.message)
        );
    }
    Ok(report.passed)
}

fn arg_values_all(args: &[String], flag: &str) -> Vec<String> {
    let prefix = format!("{flag}=");
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == flag {
            if let Some(val) = args.get(i + 1) {
                let t = val.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
            i += 2;
            continue;
        }
        if let Some(rest) = args[i].strip_prefix(&prefix) {
            let t = rest.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        }
        i += 1;
    }
    out
}

fn parse_csv_flag(args: &[String], flag: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in arg_values_all(args, flag) {
        for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            out.push(part.to_string());
        }
    }
    out
}

fn parse_opt_u64_flag(args: &[String], flag: &str) -> Result<Option<u64>> {
    match arg_value(args, flag) {
        Some(raw) => {
            let parsed = raw
                .trim()
                .parse::<u64>()
                .map_err(|_| anyhow::anyhow!("invalid integer for {flag}: `{raw}`"))?;
            Ok(Some(parsed))
        }
        None => Ok(None),
    }
}

fn emit_context_failure(json_out: bool, err: &str) -> Result<bool> {
    let safe = redact_secrets(err);
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": false,
                "error": safe
            }))?
        );
        return Ok(false);
    }
    bail!("{safe}");
}

fn load_promote_draft_arg(workspace: &Path, raw: &str) -> Result<String> {
    if !raw.contains('\n') && !raw.contains('\r') {
        let p = Path::new(raw);
        let cand = if p.is_absolute() {
            p.to_path_buf()
        } else {
            workspace.join(p)
        };
        if cand.is_file() {
            let meta = fs::metadata(&cand)
                .with_context(|| format!("failed to stat draft file {}", cand.display()))?;
            if meta.len() > 64 * 1024 {
                bail!(
                    "promote-check draft file exceeds 64 KiB read limit ({} bytes)",
                    meta.len()
                );
            }
            return fs::read_to_string(&cand)
                .with_context(|| format!("failed to read draft file {}", cand.display()));
        }
    }
    Ok(raw.to_string())
}

fn run_context_cmd(args: &[String]) -> Result<bool> {
    use omnia_workspace_ops::continuity_kernel::{
        add_continuity_task, claim_continuity_task, complete_continuity_task,
        compress_context_block, continuity_status, decompress_context_block,
        evaluate_skill_promotion, hydrate_session, record_bitemporal_decision,
        search_context_blocks,
    };

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "\
Usage: omnia context <subcommand> [opts] [--cwd <dir>] [--json]

SUBCOMMANDS:
  status                                                          Show LSM tiers, bytes, CAS version, tasks & decisions
  hydrate                                                         Print <= 2.5 KB Cold-Start Session Resume Brief
  compress --label <L> --text <T> [--tier L1_CAPTURE] [--crush auto|json-fold|code-trim|log-select] [--tags a,b]
  decompress <block_id>                                           SHA-256 verified lossless block decompression
  search <query> [--limit N]                                      Hybrid exact-needle + anchor + BM25 search
  task-add <id> <title> [--depends a,b] [--paths p1,p2] [--expected-version N]
  task-claim <id> --owner <O> [--ttl 600] [--paths p1,p2] [--expected-version N]
  task-done <id> --owner <O> --receipt <R> [--expected-version N]
  decision <id> --summary <S> [--rationale <R>] [--supersedes <OLD>] [--expected-version N]
  promote-check <slug> --draft <text_or_path> --receipt <R> [--helpful 1] [--harmful 0]"
        );
        return Ok(true);
    }

    let (sub, rest) = match args.first().map(String::as_str) {
        None => ("status", args),
        Some(flag) if flag.starts_with("--") => ("status", args),
        Some(first) => (first, &args[1..]),
    };
    let workspace = resolve_workspace_arg(rest);
    let json_out = rest.iter().any(|a| a == "--json");
    let positionals = extract_positional_tokens(rest);
    let expected_version = parse_opt_u64_flag(rest, "--expected-version")?;

    match sub {
        "status" => {
            let rep = continuity_status(&workspace);
            if json_out {
                println!("{}", serde_json::to_string_pretty(&rep)?);
                return Ok(true);
            }
            println!(
                "Omnia Continuity Kernel | CAS headVersion={} | prefix0Invariant={}",
                rep.head_version, rep.prefix0_invariant
            );
            println!(
                "  LSM Blocks: {} (L0_RAW={}, L1_CAPTURE={}, L2_DISTILL={}, L3_CONDENSE={}) | raw={} B -> compressed={} B ({:.2}x)",
                rep.lsm_block_count,
                rep.tier_counts.l0_raw,
                rep.tier_counts.l1_capture,
                rep.tier_counts.l2_distill,
                rep.tier_counts.l3_condense,
                rep.total_raw_bytes,
                rep.total_compressed_bytes,
                rep.compression_ratio
            );
            println!(
                "  Tasks: pending={} in_progress={} verified={} blocked={} cancelled={} | Decisions: {}/{} active",
                rep.task_counts.pending,
                rep.task_counts.in_progress,
                rep.task_counts.verified,
                rep.task_counts.blocked,
                rep.task_counts.cancelled,
                rep.active_decisions,
                rep.total_decisions
            );
            Ok(true)
        }
        "hydrate" => {
            let brief = hydrate_session(&workspace);
            if json_out {
                println!("{}", serde_json::to_string_pretty(&brief)?);
                return Ok(true);
            }
            println!("{}", redact_secrets(&brief.brief_markdown));
            Ok(true)
        }
        "compress" => {
            let label = arg_value(rest, "--label")
                .or_else(|| positionals.first().cloned())
                .unwrap_or_else(|| "capture".to_string());
            let text = arg_value(rest, "--text")
                .or_else(|| {
                    if arg_value(rest, "--label").is_some() {
                        (!positionals.is_empty()).then(|| positionals.join(" "))
                    } else if positionals.len() > 1 {
                        Some(positionals[1..].join(" "))
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            if text.trim().is_empty() {
                return emit_context_failure(
                    json_out,
                    "omnia context compress requires non-empty --text <T>",
                );
            }
            let tier = arg_value(rest, "--tier").unwrap_or_else(|| "L1_CAPTURE".to_string());
            let crush = arg_value(rest, "--crush");
            let tags = parse_csv_flag(rest, "--tags");
            match compress_context_block(&workspace, &label, &text, &tier, &tags, crush.as_deref())
            {
                Ok(res) => {
                    if json_out {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Compressed {} [{}] ({}) | raw={} B -> {} B ({:.2}x) | anchors={} | sha256={}",
                            res.block.id,
                            res.block.tier,
                            res.block.label,
                            res.block.raw_bytes,
                            res.compressed_bytes,
                            res.compression_ratio,
                            res.block.exact_anchors.len(),
                            &res.block.sha256[..res.block.sha256.len().min(16)]
                        );
                    }
                    Ok(true)
                }
                Err(e) => emit_context_failure(json_out, &e),
            }
        }
        "decompress" => {
            let block_id = positionals
                .first()
                .cloned()
                .or_else(|| arg_value(rest, "--id"))
                .unwrap_or_default();
            if block_id.trim().is_empty() {
                return emit_context_failure(
                    json_out,
                    "omnia context decompress requires <block_id>",
                );
            }
            match decompress_context_block(&workspace, block_id.trim()) {
                Ok(res) => {
                    if json_out {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Decompressed {} [{}] ({}) | sha256_verified={} | {} B\n{}",
                            res.block_id,
                            res.tier,
                            res.label,
                            res.sha256_verified,
                            res.raw_bytes,
                            redact_secrets(&res.raw_content)
                        );
                    }
                    Ok(true)
                }
                Err(e) => emit_context_failure(json_out, &e),
            }
        }
        "search" => {
            let query = arg_value(rest, "--query")
                .or_else(|| (!positionals.is_empty()).then(|| positionals.join(" ")))
                .unwrap_or_default();
            if query.trim().is_empty() {
                return emit_context_failure(json_out, "omnia context search requires <query>");
            }
            let limit = parse_opt_u64_flag(rest, "--limit")?
                .unwrap_or(10)
                .clamp(1, 100) as usize;
            let res = search_context_blocks(&workspace, query.trim(), limit);
            if json_out {
                println!("{}", serde_json::to_string_pretty(&res)?);
                return Ok(true);
            }
            println!(
                "Context Search \"{}\" -> {} hits",
                redact_secrets(&res.query),
                res.total_hits
            );
            for h in &res.hits {
                println!(
                    "  [{} | {} | {:.2}] {} ({}) — {}",
                    h.tier,
                    h.match_kind,
                    h.score,
                    h.block_id,
                    h.label,
                    redact_secrets(&h.summary)
                );
            }
            Ok(true)
        }
        "task-add" => {
            let (id, title) = if let Some(flag_id) = arg_value(rest, "--id") {
                let t = arg_value(rest, "--title")
                    .or_else(|| (!positionals.is_empty()).then(|| positionals.join(" ")))
                    .unwrap_or_default();
                (flag_id, t)
            } else {
                let id = positionals.first().cloned().unwrap_or_default();
                let t = arg_value(rest, "--title").unwrap_or_else(|| {
                    if positionals.len() > 1 {
                        positionals[1..].join(" ")
                    } else {
                        String::new()
                    }
                });
                (id, t)
            };
            if id.trim().is_empty() || title.trim().is_empty() {
                return emit_context_failure(
                    json_out,
                    "omnia context task-add requires <id> <title>",
                );
            }
            let depends = parse_csv_flag(rest, "--depends");
            let paths = parse_csv_flag(rest, "--paths");
            match add_continuity_task(
                &workspace,
                expected_version,
                id.trim(),
                title.trim(),
                &depends,
                &paths,
            ) {
                Ok(res) => {
                    if json_out {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!("Task added: {} (CAS headVersion={})", id.trim(), res.head_version);
                    }
                    Ok(true)
                }
                Err(e) => emit_context_failure(json_out, &e),
            }
        }
        "task-claim" => {
            let id = positionals
                .first()
                .cloned()
                .or_else(|| arg_value(rest, "--id"))
                .unwrap_or_default();
            let owner = arg_value(rest, "--owner").unwrap_or_default();
            if id.trim().is_empty() || owner.trim().is_empty() {
                return emit_context_failure(
                    json_out,
                    "omnia context task-claim requires <id> --owner <O>",
                );
            }
            let ttl = parse_opt_u64_flag(rest, "--ttl")?.unwrap_or(600);
            let paths = parse_csv_flag(rest, "--paths");
            match claim_continuity_task(
                &workspace,
                expected_version,
                id.trim(),
                owner.trim(),
                ttl,
                &paths,
            ) {
                Ok(res) => {
                    if json_out {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Task claimed: {} by {} (ttl={}s, CAS headVersion={})",
                            id.trim(),
                            owner.trim(),
                            ttl,
                            res.head_version
                        );
                    }
                    Ok(true)
                }
                Err(e) => emit_context_failure(json_out, &e),
            }
        }
        "task-done" => {
            let id = positionals
                .first()
                .cloned()
                .or_else(|| arg_value(rest, "--id"))
                .unwrap_or_default();
            let owner = arg_value(rest, "--owner").unwrap_or_default();
            let receipt = arg_value(rest, "--receipt").unwrap_or_default();
            if id.trim().is_empty() || owner.trim().is_empty() || receipt.trim().is_empty() {
                return emit_context_failure(
                    json_out,
                    "omnia context task-done requires <id> --owner <O> --receipt <R>",
                );
            }
            match complete_continuity_task(
                &workspace,
                expected_version,
                id.trim(),
                owner.trim(),
                receipt.trim(),
            ) {
                Ok(res) => {
                    if json_out {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Task verified: {} by {} (CAS headVersion={})",
                            id.trim(),
                            owner.trim(),
                            res.head_version
                        );
                    }
                    Ok(true)
                }
                Err(e) => emit_context_failure(json_out, &e),
            }
        }
        "decision" => {
            let id = positionals
                .first()
                .cloned()
                .or_else(|| arg_value(rest, "--id"))
                .unwrap_or_default();
            let summary = arg_value(rest, "--summary").unwrap_or_else(|| {
                if positionals.len() > 1 {
                    positionals[1..].join(" ")
                } else {
                    String::new()
                }
            });
            if id.trim().is_empty() || summary.trim().is_empty() {
                return emit_context_failure(
                    json_out,
                    "omnia context decision requires <id> --summary <S>",
                );
            }
            let rationale = arg_value(rest, "--rationale").unwrap_or_default();
            let supersedes = arg_value(rest, "--supersedes");
            match record_bitemporal_decision(
                &workspace,
                expected_version,
                id.trim(),
                summary.trim(),
                rationale.trim(),
                supersedes.as_deref(),
            ) {
                Ok(res) => {
                    if json_out {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Decision recorded: {} (CAS headVersion={})",
                            id.trim(),
                            res.head_version
                        );
                    }
                    Ok(true)
                }
                Err(e) => emit_context_failure(json_out, &e),
            }
        }
        "promote-check" => {
            let slug = positionals
                .first()
                .cloned()
                .or_else(|| arg_value(rest, "--id"))
                .unwrap_or_default();
            let draft_raw = arg_value(rest, "--draft").unwrap_or_default();
            if slug.trim().is_empty() || draft_raw.trim().is_empty() {
                return emit_context_failure(
                    json_out,
                    "omnia context promote-check requires <slug> --draft <text_or_path>",
                );
            }
            let draft = load_promote_draft_arg(&workspace, &draft_raw)?;
            let receipts = arg_values_all(rest, "--receipt");
            let helpful = parse_opt_u64_flag(rest, "--helpful")?
                .unwrap_or(1)
                .min(u64::from(u32::MAX)) as u32;
            let harmful = parse_opt_u64_flag(rest, "--harmful")?
                .unwrap_or(0)
                .min(u64::from(u32::MAX)) as u32;
            let verdict = evaluate_skill_promotion(
                &workspace,
                slug.trim(),
                &draft,
                &receipts,
                helpful,
                harmful,
            );
            if json_out {
                println!("{}", serde_json::to_string_pretty(&verdict)?);
                return Ok(true);
            }
            println!(
                "Skill Promotion Gate [{}] | slug={} | score={}/100",
                if verdict.eligible { "ELIGIBLE" } else { "BLOCKED" },
                slug.trim(),
                verdict.score
            );
            println!("  Passed ({}): {}", verdict.passed_gates.len(), verdict.passed_gates.join(", "));
            if !verdict.failed_gates.is_empty() {
                println!(
                    "  Failed ({}): {}",
                    verdict.failed_gates.len(),
                    verdict.failed_gates.join(", ")
                );
            }
            println!("  Recommendation: {}", redact_secrets(&verdict.recommendation));
            Ok(verdict.eligible)
        }
        other => bail!(
            "unknown omnia context subcommand `{other}` (expected: status|hydrate|compress|decompress|search|task-add|task-claim|task-done|decision|promote-check)"
        ),
    }
}

fn parse_cli_arena_models(raw: Option<&str>) -> Result<Vec<String>> {
    let default_pair = "claude-sonnet-5-5,gpt-6.2-sol";
    let src = raw.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(default_pair);
    let mut models = Vec::new();
    for m in src.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !models.iter().any(|existing: &String| existing.eq_ignore_ascii_case(m)) {
            models.push(m.to_string());
        }
    }
    if models.len() < 2 {
        bail!("omnia arena requires 2..=4 comma-separated models via --models <m1,m2[,m3,m4]>");
    }
    if models.len() > 4 {
        bail!("omnia arena supports at most 4 models per parallel run (got {})", models.len());
    }
    Ok(models)
}

fn estimate_arena_model_diagnostic(
    model_spec: &str,
    prompt: &str,
    config_dir: Option<&std::path::Path>,
    base_url: Option<&str>,
    api_key: Option<&str>,
) -> serde_json::Value {
    let input_tokens = (prompt.len().div_ceil(4) as u64).max(1);
    let est_output_tokens = (input_tokens * 2).clamp(64, 1_024);
    let resolved = resolve_model_endpoint(model_spec, config_dir, base_url, api_key);
    let (provider_id, model_id, context_window, in_rate, out_rate) = match resolved {
        Ok(ep) => (
            ep.provider_id,
            ep.model_id,
            ep.context_window,
            ep.cost_input_per_m,
            ep.cost_output_per_m,
        ),
        Err(_) => ("unconfigured".to_string(), model_spec.to_string(), 200_000, 3.0, 15.0),
    };
    let est_cost_usd = ((input_tokens as f64 / 1_000_000.0) * in_rate
        + (est_output_tokens as f64 / 1_000_000.0) * out_rate)
        .max(0.0);
    let rounded_cost = (est_cost_usd * 1_000_000.0).round() / 1_000_000.0;
    json!({
        "model": model_id,
        "providerId": provider_id,
        "status": "unconfigured_provider",
        "configured": false,
        "elapsedMs": 0,
        "inputTokens": input_tokens,
        "estimatedOutputTokens": est_output_tokens,
        "outputTokens": 0,
        "tokensPerSecond": 0.0,
        "estimatedCostUsd": rounded_cost,
        "costUsd": 0.0,
        "contextWindow": context_window,
        "text": serde_json::Value::Null,
        "note": "No API key configured — set OMNIA_API_KEY/HTMUSTC_API_KEY or pass --api-key (zero fabricated answers)."
    })
}

fn run_arena_cmd(args: &[String]) -> Result<()> {
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: omnia arena \"<prompt>\" --models <m1,m2[,m3,m4]> [--effort max] [--temperature 0.7] [--workspace <dir>] [--base-url <url>] [--api-key <key>] [--wire-api <mode>] [--timeout-secs <s>] [--offline] [--json]"
        );
        return Ok(());
    }
    let prompt = extract_positional_prompt(args)
        .or_else(|| arg_value(args, "--prompt"))
        .unwrap_or_default();
    if prompt.trim().is_empty() {
        bail!("omnia arena requires a prompt string");
    }
    let models = parse_cli_arena_models(arg_value(args, "--models").as_deref())?;
    let effort = resolve_effort_arg(args);
    let temperature: f64 = match arg_value(args, "--temperature") {
        Some(raw) => {
            let v: f64 = raw.parse().context("invalid float for --temperature")?;
            if !(0.0..=2.0).contains(&v) {
                bail!("--temperature must be between 0.0 and 2.0");
            }
            v
        }
        None => 0.7,
    };
    let json_out = args.iter().any(|a| a == "--json");
    let offline = args.iter().any(|a| a == "--offline");
    let workspace = resolve_workspace_arg(args);
    let config_dir = arg_value(args, "--config-dir").map(PathBuf::from);
    let base_url = arg_value(args, "--base-url")
        .or_else(|| arg_value(args, "--api-base"))
        .or_else(|| env::var("OMNIA_BASE_URL").ok().filter(|s| !s.trim().is_empty()));
    let explicit_key = arg_value(args, "--api-key")
        .or_else(|| env::var("OMNIA_API_KEY").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| env::var("HTMUSTC_API_KEY").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| env::var("OPENAI_API_KEY").ok().filter(|s| !s.trim().is_empty()));
    let wire_api = arg_value(args, "--wire-api")
        .map(|s| WireApiMode::parse_flag(&s))
        .unwrap_or(WireApiMode::Auto);
    let timeout_secs = arg_value(args, "--timeout-secs")
        .or_else(|| arg_value(args, "--timeout"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(90)
        .clamp(10, 180);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let results: Vec<serde_json::Value> = rt.block_on(async {
        let mut set = tokio::task::JoinSet::new();
        for (idx, model_spec) in models.iter().cloned().enumerate() {
            let ws = workspace.clone();
            let cfg_dir = config_dir.clone();
            let b_url = base_url.clone();
            let key = explicit_key.clone();
            let eff = effort.clone();
            let p_str = prompt.clone();
            set.spawn(async move {
                let resolved = resolve_model_endpoint(
                    &model_spec,
                    cfg_dir.as_deref(),
                    b_url.as_deref(),
                    key.as_deref(),
                );
                let live_ep = if offline {
                    None
                } else {
                    resolved.ok().filter(|ep| !ep.api_key.trim().is_empty())
                };
                let Some(ep) = live_ep else {
                    return (
                        idx,
                        estimate_arena_model_diagnostic(
                            &model_spec,
                            &p_str,
                            cfg_dir.as_deref(),
                            b_url.as_deref(),
                            key.as_deref(),
                        ),
                    );
                };

                let t0 = Instant::now();
                let cancel = Arc::new(AtomicBool::new(false));
                let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&ws)));
                let session_key = format!("cli-arena-{idx}");
                let model_lbl = ep.model_id.clone();
                let provider_lbl = ep.provider_id.clone();
                let context_window = ep.context_window;
                let eng_res = NativeSuperEngine::new(
                    session_key,
                    ws,
                    ep,
                    eff,
                    ApprovalMode::Plan,
                    true,
                    PermissionsEngine::default_rules(),
                    PluginRegistry::with_default_pillars(),
                    graph,
                    None,
                    None,
                    cancel,
                    None,
                );
                let val = match eng_res {
                    Ok(mut eng) => {
                        eng.wire_api_mode = wire_api;
                        match eng.run_prompt(&p_str, 1, timeout_secs, None).await {
                            Ok(sum) => {
                                let cs = eng.cache_guard.snapshot();
                                let tps = if sum.active_decode_ms > 0 {
                                    (cs.output_tokens as f64)
                                        / (sum.active_decode_ms as f64 / 1000.0)
                                } else {
                                    0.0
                                };
                                json!({
                                    "model": model_lbl,
                                    "providerId": provider_lbl,
                                    "status": "ok",
                                    "configured": true,
                                    "elapsedMs": t0.elapsed().as_millis() as u64,
                                    "inputTokens": cs.uncached_input_tokens + cs.cache_read_tokens,
                                    "outputTokens": cs.output_tokens,
                                    "tokensPerSecond": (tps * 10.0).round() / 10.0,
                                    "costUsd": (eng.total_cost_usd * 1_000_000.0).round() / 1_000_000.0,
                                    "contextWindow": context_window,
                                    "text": redact_secrets(&sum.final_text),
                                })
                            }
                            Err(e) => json!({
                                "model": model_lbl,
                                "providerId": provider_lbl,
                                "status": "error",
                                "configured": true,
                                "elapsedMs": t0.elapsed().as_millis() as u64,
                                "costUsd": (eng.total_cost_usd * 1_000_000.0).round() / 1_000_000.0,
                                "contextWindow": context_window,
                                "error": redact_secrets(&format!("{e:#}")),
                                "text": serde_json::Value::Null,
                            }),
                        }
                    }
                    Err(e) => json!({
                        "model": model_lbl,
                        "providerId": provider_lbl,
                        "status": "error",
                        "configured": true,
                        "elapsedMs": t0.elapsed().as_millis() as u64,
                        "costUsd": 0.0,
                        "contextWindow": context_window,
                        "error": redact_secrets(&format!("{e:#}")),
                        "text": serde_json::Value::Null,
                    }),
                };
                (idx, val)
            });
        }
        let mut ordered = Vec::new();
        while let Some(joined) = set.join_next().await {
            if let Ok(item) = joined {
                ordered.push(item);
            }
        }
        ordered.sort_by_key(|(idx, _)| *idx);
        ordered.into_iter().map(|(_, v)| v).collect()
    });

    let payload = json!({
        "ok": true,
        "prompt": redact_secrets(&prompt),
        "models": models,
        "effort": effort.as_deref().unwrap_or("auto"),
        "temperature": temperature,
        "offline": offline,
        "results": results,
    });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }
    println!(
        "Omnia Parallel Arena ({} models | effort={} | temp={:.2})",
        models.len(),
        effort.as_deref().unwrap_or("auto"),
        temperature
    );
    if let Some(arr) = payload["results"].as_array() {
        for r in arr {
            let cost = r["costUsd"]
                .as_f64()
                .filter(|c| *c > 0.0)
                .or_else(|| r["estimatedCostUsd"].as_f64())
                .unwrap_or(0.0);
            println!(
                "  {} [{}] {}ms | in:{} out:{} | {:.1} tok/s | ${:.6}",
                r["model"].as_str().unwrap_or("-"),
                r["status"].as_str().unwrap_or("-"),
                r["elapsedMs"].as_u64().unwrap_or(0),
                r["inputTokens"].as_u64().unwrap_or(0),
                r["outputTokens"].as_u64().unwrap_or(0),
                r["tokensPerSecond"].as_f64().unwrap_or(0.0),
                cost
            );
            if let Some(txt) = r["text"].as_str() {
                let preview: String = txt.chars().take(180).collect();
                println!("    {}", preview.replace('\n', " "));
            } else if let Some(note) = r["note"].as_str().or_else(|| r["error"].as_str()) {
                println!("    {note}");
            }
        }
    }
    Ok(())
}

fn redact_json_value(val: serde_json::Value) -> serde_json::Value {
    match val {
        serde_json::Value::String(s) => serde_json::Value::String(redact_secrets(&s)),
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.into_iter().map(redact_json_value).collect())
        }
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, redact_json_value(v)))
                .collect(),
        ),
        other => other,
    }
}

fn resolve_approval_mode(args: &[String]) -> Result<ApprovalMode> {
    if args.iter().any(|a| a == "--auto-approve") {
        return Ok(ApprovalMode::Yolo);
    }
    if let Some(mode_str) = arg_value(args, "--approval-mode") {
        return ApprovalMode::try_parse_flag(&mode_str);
    }
    // Steer #22 full-freedom default: YOLO (auto-approve, unrestricted) unless explicitly restricted.
    Ok(ApprovalMode::Yolo)
}

/// Resolves `(approval_mode, workspace_trusted, permission_rules, sandbox_enabled)`.
/// Default remains `ApprovalMode::Yolo` + trusted workspace + empty default rules (`Z-01`/`Z-02`).
/// `--sandbox` is strictly opt-in and enables `PermissionsEngine::strict_safety_rules()` + untrusted workspace gate.
fn resolve_run_security_policy(
    args: &[String],
) -> Result<(ApprovalMode, bool, Vec<PermissionRule>, bool)> {
    let sandbox_enabled = args.iter().any(|a| a == "--sandbox");
    if !sandbox_enabled {
        return Ok((
            resolve_approval_mode(args)?,
            true,
            PermissionsEngine::default_rules(),
            false,
        ));
    }
    let has_explicit_approval = args.iter().any(|a| {
        a == "--auto-approve" || a == "--approval-mode" || a.starts_with("--approval-mode=")
    });
    let approval_mode = if has_explicit_approval {
        resolve_approval_mode(args)?
    } else {
        ApprovalMode::Write
    };
    Ok((
        approval_mode,
        false,
        PermissionsEngine::strict_safety_rules(),
        true,
    ))
}

fn resolve_effort_arg(args: &[String]) -> Option<String> {
    let raw = arg_value(args, "--effort")
        .or_else(|| arg_value(args, "--reasoning-effort"))
        .or_else(|| arg_value(args, "--thinking"))
        .or_else(|| env::var("OMNIA_EFFORT").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            env::var("OMNIA_REASONING_EFFORT")
                .ok()
                .filter(|s| !s.trim().is_empty())
        });
    match raw {
        Some(v) => {
            let trimmed = v.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
                None
            } else {
                Some(trimmed.to_ascii_lowercase())
            }
        }
        None => Some("max".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_argument_parser_extracts_flags_and_positional_prompt() {
        let args: Vec<String> = vec![
            "--workspace",
            r"D:\tmp\repo",
            "--model",
            "claude-sonnet-5-5",
            "--base-url",
            "http://127.0.0.1:4100/v1",
            "--wire-api",
            "messages",
            "--effort",
            "xhigh",
            "--output-format",
            "stream-json",
            "--auto-approve",
            "Fix failing test in ledger.py",
        ]
        .into_iter()
        .map(String::from)
        .collect();

        assert_eq!(arg_value(&args, "--workspace").as_deref(), Some(r"D:\tmp\repo"));
        assert_eq!(arg_value(&args, "--model").as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(arg_value(&args, "--wire-api").as_deref(), Some("messages"));
        assert_eq!(resolve_effort_arg(&args).as_deref(), Some("xhigh"));
        assert_eq!(
            extract_positional_prompt(&args).as_deref(),
            Some("Fix failing test in ledger.py")
        );
        assert_eq!(resolve_approval_mode(&args).unwrap(), ApprovalMode::Yolo);
    }

    #[test]
    fn cli_effort_flag_defaults_to_max_and_supports_aliases_and_auto() {
        let bare: Vec<String> = vec!["--model".into(), "gpt-6.2-sol".into(), "hi".into()];
        assert_eq!(resolve_effort_arg(&bare).as_deref(), Some("max"));

        let alias: Vec<String> = vec![
            "--reasoning-effort".into(),
            "MEDIUM".into(),
            "solve task".into(),
        ];
        assert_eq!(resolve_effort_arg(&alias).as_deref(), Some("medium"));
        assert_eq!(
            extract_positional_prompt(&alias).as_deref(),
            Some("solve task")
        );

        let eq_flag: Vec<String> = vec!["--effort=low".into(), "prompt".into()];
        assert_eq!(resolve_effort_arg(&eq_flag).as_deref(), Some("low"));

        let auto_flag: Vec<String> = vec!["--effort".into(), "auto".into(), "prompt".into()];
        assert_eq!(resolve_effort_arg(&auto_flag), None);

        let legacy: Vec<String> = vec!["--thinking".into(), "high".into(), "prompt".into()];
        assert_eq!(resolve_effort_arg(&legacy).as_deref(), Some("high"));
    }

    #[test]
    fn cli_approval_mode_defaults_to_yolo_and_honors_opt_ins_and_rejects_typos() {
        let bare: Vec<String> = vec!["--model".into(), "gpt-6.2-sol".into(), "hello".into()];
        assert_eq!(resolve_approval_mode(&bare).unwrap(), ApprovalMode::Yolo);

        for alias in [
            "yolo",
            "turbo",
            "full-access",
            "full",
            "unrestricted",
            "auto",
            "auto-approve",
        ] {
            let a: Vec<String> = vec!["--approval-mode".into(), alias.into()];
            assert_eq!(resolve_approval_mode(&a).unwrap(), ApprovalMode::Yolo);
        }

        let typo: Vec<String> = vec!["--approval-mode".into(), "yollo".into()];
        assert!(resolve_approval_mode(&typo).is_err());

        let write_mode: Vec<String> = vec!["--approval-mode".into(), "write".into()];
        assert_eq!(resolve_approval_mode(&write_mode).unwrap(), ApprovalMode::Write);

        let plan_mode: Vec<String> = vec!["--approval-mode".into(), "plan".into()];
        assert_eq!(resolve_approval_mode(&plan_mode).unwrap(), ApprovalMode::Plan);

        let ask_mode: Vec<String> = vec!["--approval-mode".into(), "always-ask".into()];
        assert_eq!(resolve_approval_mode(&ask_mode).unwrap(), ApprovalMode::AlwaysAsk);

        let cached_mode: Vec<String> = vec!["--approval-mode".into(), "always-ask-cached".into()];
        assert_eq!(
            resolve_approval_mode(&cached_mode).unwrap(),
            ApprovalMode::AlwaysAskCached
        );
    }

    #[test]
    fn cli_net_offline_report_and_speedtest_config_honor_privacy_mask() {
        let rep = build_net_report_json(true, false, false, 1_000, true);
        assert_eq!(rep["privacyMasked"], json!(true));
        assert!(rep["identity"]["fingerprintSha256"].is_string());
        assert!(rep["host"]["hardware"]["logical_cpus"].as_u64().unwrap_or(0) >= 1);

        let quick_args: Vec<String> = vec![
            "--quick".into(),
            "--url".into(),
            "http://127.0.0.1:19999".into(),
        ];
        let cfg = parse_speedtest_config(&quick_args);
        assert_eq!(cfg.profile, "quick");
        assert_eq!(cfg.base_url_override.as_deref(), Some("http://127.0.0.1:19999"));
    }

    #[test]
    fn cli_steer18_20_adaptive_flags_and_positional_extraction_work_cleanly() {
        let args: Vec<String> = vec![
            "--workspace",
            r"D:\Omnia",
            "--research",
            "deep",
            "--think",
            "auto",
            "--proactive-lifecycle",
            "on",
            "--scope",
            "academic",
            "Rust KV cache invariance",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            omnia_agent::engine::AdaptiveMode::parse(arg_value(&args, "--research").as_deref()),
            omnia_agent::engine::AdaptiveMode::Deep
        );
        assert_eq!(
            omnia_agent::engine::AdaptiveMode::parse(arg_value(&args, "--think").as_deref()),
            omnia_agent::engine::AdaptiveMode::Auto
        );
        assert_eq!(
            extract_positional_prompt(&args).as_deref(),
            Some("Rust KV cache invariance")
        );
    }

    #[test]
    fn cli_arena_parser_and_unconfigured_diagnostic_work_without_fabricating() {
        let arena_args: Vec<String> = vec![
            "Compare Rust WAL vs LMDB",
            "--models",
            "claude-sonnet-5-5,gpt-6.2-sol,gpt-6.2-sol",
            "--effort",
            "max",
            "--temperature",
            "0.7",
            "--json",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(
            extract_positional_prompt(&arena_args).as_deref(),
            Some("Compare Rust WAL vs LMDB")
        );
        let models = parse_cli_arena_models(arg_value(&arena_args, "--models").as_deref()).unwrap();
        assert_eq!(models, vec!["claude-sonnet-5-5", "gpt-6.2-sol"]);
        assert!(parse_cli_arena_models(Some("only-one")).is_err());
        assert!(parse_cli_arena_models(Some("m1,m2,m3,m4,m5")).is_err());

        let diag = estimate_arena_model_diagnostic(
            "claude-sonnet-5-5",
            "Compare Rust WAL vs LMDB",
            None,
            None,
            None,
        );
        assert_eq!(diag["status"], json!("unconfigured_provider"));
        assert_eq!(diag["configured"], json!(false));
        assert!(diag["inputTokens"].as_u64().unwrap_or(0) >= 1);
        assert!(diag["estimatedCostUsd"].as_f64().unwrap_or(-1.0) >= 0.0);
        assert!(diag["text"].is_null());
    }

    #[test]
    fn cli_sandbox_flag_is_strictly_opt_in_and_preserves_yolo_default() {
        let bare: Vec<String> = vec!["Fix bug".into()];
        let (mode, trusted, rules, sandbox) = resolve_run_security_policy(&bare).unwrap();
        assert_eq!(mode, ApprovalMode::Yolo);
        assert!(trusted);
        assert!(rules.is_empty());
        assert!(!sandbox);

        let sandboxed: Vec<String> = vec!["--sandbox".into(), "Fix bug".into()];
        let (s_mode, s_trusted, s_rules, s_on) = resolve_run_security_policy(&sandboxed).unwrap();
        assert_eq!(s_mode, ApprovalMode::Write);
        assert!(!s_trusted);
        assert!(!s_rules.is_empty());
        assert!(s_on);

        // Explicit --approval-mode still works with --sandbox while strict deny rules stay active.
        let sandbox_yolo: Vec<String> = vec![
            "--sandbox".into(),
            "--approval-mode".into(),
            "yolo".into(),
            "Fix bug".into(),
        ];
        let (sy_mode, sy_trusted, sy_rules, sy_on) =
            resolve_run_security_policy(&sandbox_yolo).unwrap();
        assert_eq!(sy_mode, ApprovalMode::Yolo);
        assert!(!sy_trusted);
        assert_eq!(sy_rules.len(), PermissionsEngine::strict_safety_rules().len());
        assert!(sy_on);
    }

    #[test]
    fn cli_steer27b_28b_super_and_network_flags_parse_cleanly() {
        let net_args: Vec<String> = vec![
            "--full",
            "--single-stream",
            "--radar",
            "--trace",
            "1.1.1.1",
            "--custom-dns",
            "9.9.9.9",
            "--custom-host",
            "example.com",
            "--monitor",
            "--monitor-samples",
            "3",
            "--json",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let nf = parse_net_cli_flags(&net_args);
        assert!(nf.full_exhaustive);
        assert!(nf.single_stream);
        assert!(nf.radar);
        assert_eq!(nf.trace_host.as_deref(), Some("1.1.1.1"));
        assert_eq!(nf.custom_dns.as_deref(), Some("9.9.9.9"));
        assert_eq!(nf.custom_host.as_deref(), Some("example.com"));
        assert!(nf.monitor);
        assert_eq!(nf.monitor_samples, 3);
        assert!(nf.json_out);

        let st_args: Vec<String> = vec!["--exhaustive".into(), "--single-stream".into()];
        let st_cfg = parse_speedtest_config(&st_args);
        assert_eq!(st_cfg.profile, "exhaustive");
        assert_eq!(st_cfg.multi_streams, 1);

        let sp_args: Vec<String> = vec![
            "--cwd".into(),
            r"D:\tmp\proj".into(),
            "--json".into(),
            "Design Steer 27B".into(),
        ];
        assert_eq!(
            extract_positional_prompt(&sp_args).as_deref(),
            Some("Design Steer 27B")
        );
        let fwd = build_super_forward_args(
            "super_run",
            std::path::Path::new(r"D:\tmp\proj"),
            &sp_args,
            "Design Steer 27B\n\n[MANIFEST]",
        );
        assert!(fwd.contains(&"--auto-approve".to_string()));
        assert!(fwd.contains(&"json".to_string()));
        assert!(fwd.iter().any(|s| s.contains("[MANIFEST]")));
    }

    #[test]
    fn cli_steer29_profile_and_inspect_args_work_hermetically() {
        let insp_args: Vec<String> = vec![
            "sample.wasm".into(),
            "--max-bytes".into(),
            "65536".into(),
            "--json".into(),
        ];
        let parsed = parse_inspect_cli_args(&insp_args).unwrap();
        assert_eq!(parsed.target_path.as_deref(), Some("sample.wasm"));
        assert_eq!(parsed.max_bytes, Some(65_536));
        assert!(parsed.json_out);
        assert!(!parsed.list_formats);

        let fmt_args: Vec<String> = vec!["--formats".into(), "--json".into()];
        let fmt_parsed = parse_inspect_cli_args(&fmt_args).unwrap();
        assert!(fmt_parsed.list_formats);
        assert!(fmt_parsed.json_out);

        let tmp_home = env::temp_dir().join(format!(
            "omnia_cli_profile_test_{}_{}",
            std::process::id(),
            &omnia_core::uuid_v4()[..8]
        ));
        let _ = fs::create_dir_all(&tmp_home);
        let prof_file = super_cmds::standing_user_profile_path_in_home(&tmp_home);
        let set_args: Vec<String> = vec![
            "set".into(),
            "maxConcurrentSwarm".into(),
            "16".into(),
            "--profile-file".into(),
            prof_file.display().to_string(),
            "--json".into(),
        ];
        run_profile_cmd(&set_args).unwrap();
        let reloaded = super_cmds::load_standing_user_profile_from(&prof_file);
        assert_eq!(reloaded.max_concurrent_swarm, 16);
        assert!(reloaded.always_on);
        let _ = fs::remove_dir_all(&tmp_home);
    }

    #[test]
    fn cli_v540_calc_search_os_probe_and_design_audit_work_hermetically() {
        use omnia_core::calc_engine::{eval_request, CalcRequest};

        let c1 = eval_request(&CalcRequest {
            expr: "16 GiB in MiB".into(),
            precision: None,
        });
        assert!(c1.ok);
        assert!((c1.value - 16_384.0).abs() < 1e-6);

        let c2 = eval_request(&CalcRequest {
            expr: "vram(7, 4, 8, 15)".into(),
            precision: Some(2),
        });
        assert!(c2.ok);
        assert!(c2.value > 0.0);

        let ws = env::temp_dir().join(format!(
            "omnia_cli_v540_test_{}_{}",
            std::process::id(),
            &omnia_core::uuid_v4()[..8]
        ));
        fs::create_dir_all(ws.join(".agents").join("skills").join("calc-skill")).unwrap();
        fs::create_dir_all(ws.join(".agents").join("memory")).unwrap();
        fs::write(
            ws.join("engine.rs"),
            "pub fn omnia_rrf_demo_symbol() -> u32 { 42 }\n",
        )
        .unwrap();
        fs::write(
            ws.join(".agents").join("memory").join("notes.md"),
            "# Memory\nomnia_rrf_demo_symbol freshness ledger\n",
        )
        .unwrap();
        fs::write(
            ws.join(".agents")
                .join("skills")
                .join("calc-skill")
                .join("SKILL.md"),
            "---\nname: calc-skill\n---\nomnia_rrf_demo_symbol skill guide\n",
        )
        .unwrap();

        let search_rep = run_omni_rrf_search(&ws, "omnia_rrf_demo_symbol", "all", 10);
        assert_eq!(search_rep["ok"], json!(true));
        assert!(search_rep["laneCounts"]["code"].as_u64().unwrap_or(0) >= 1);
        assert!(search_rep["laneCounts"]["graph"].as_u64().unwrap_or(0) >= 1);
        assert!(search_rep["laneCounts"]["memory"].as_u64().unwrap_or(0) >= 1);
        assert!(search_rep["laneCounts"]["skills"].as_u64().unwrap_or(0) >= 1);
        assert!(search_rep["hits"].as_array().unwrap().len() >= 3);

        let snap = omnia_workspace_ops::os_desktop_probe::probe_os_desktop_snapshot(&ws);
        assert!(snap.cpu_logical_cores >= 1);
        assert!(snap.workspace_valid);

        let css_path = ws.join("tokens.css");
        fs::write(
            &css_path,
            ":root { --bg: #0b0d12; --text: #f4f6fb; }\n@media (prefers-reduced-motion: reduce) {}\n:focus-visible { outline: 2px solid #fff; }\n",
        )
        .unwrap();
        let audit =
            omnia_workspace_ops::os_desktop_probe::audit_design_tokens_path(&css_path).unwrap();
        assert!(audit.design_score >= 80);
        assert!(audit.aaa_count >= 1);

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn cli_v550_bridge_and_verify_work_hermetically() {
        let ws = env::temp_dir().join(format!(
            "omnia_cli_v550_test_{}_{}",
            std::process::id(),
            &omnia_core::uuid_v4()[..8]
        ));
        let home = ws.join("fake_home");
        let demo_skill_dir = ws.join(".agents").join("skills").join("demo-skill");
        fs::create_dir_all(&demo_skill_dir).unwrap();
        fs::write(
            demo_skill_dir.join("SKILL.md"),
            "---\nname: demo-skill\ndescription: Hermetic CLI bridge test skill.\n---\n# Demo\n",
        )
        .unwrap();
        fs::create_dir_all(&home).unwrap();
        let clean_file = ws.join("clean.rs");
        fs::write(&clean_file, "pub fn ok() -> u32 { 7 }\n").unwrap();

        let bridge = omnia_workspace_ops::tri_target_bridge::probe_tri_target_bridge_with_home(
            &ws,
            Some(&home),
        );
        assert!(bridge.parity_score <= 100);
        assert_eq!(bridge.parity_matrix.len(), 12);
        assert_eq!(bridge.omnia.workspace_skills_count, 1);

        let checks = parse_verify_checks(Some("preservation,secrets,hygiene"));
        assert_eq!(checks, vec!["preservation", "secrets", "hygiene"]);
        let ok_rep = omnia_workspace_ops::tri_target_bridge::run_deterministic_verifiers(
            &clean_file,
            &checks,
        )
        .unwrap();
        assert!(ok_rep.passed);
        assert_eq!(ok_rep.failed_checks, 0);

        let forbidden = omnia_workspace_ops::tri_target_bridge::run_deterministic_verifiers(
            std::path::Path::new("NUL"),
            &[],
        );
        assert!(forbidden.is_err());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn cli_v550_context_kernel_works_hermetically() {
        let ws = env::temp_dir().join(format!(
            "omnia_cli_v550_ctx_{}_{}",
            std::process::id(),
            &omnia_core::uuid_v4()[..8]
        ));
        fs::create_dir_all(&ws).unwrap();
        let ws_str = ws.display().to_string();

        let s = |vals: &[&str]| -> Vec<String> { vals.iter().map(|v| (*v).to_string()).collect() };

        let parsed_pos = extract_positional_tokens(&s(&[
            "CTX-01",
            "Wire",
            "LSM",
            "--depends",
            "CTX-00",
            "--paths",
            "rust/omnia-cli/src/main.rs",
            "--expected-version",
            "0",
        ]));
        assert_eq!(parsed_pos, vec!["CTX-01", "Wire", "LSM"]);

        assert!(run_context_cmd(&s(&[
            "compress",
            "--label",
            "build-log",
            "--text",
            "Exact needle OMNIA_CLI_CTX_991 in rust/omnia-cli/src/main.rs",
            "--tier",
            "L1_CAPTURE",
            "--crush",
            "auto",
            "--tags",
            "cli,lsm",
            "--cwd",
            &ws_str,
            "--json"
        ]))
        .unwrap());

        assert!(run_context_cmd(&s(&["decompress", "m00001", "--cwd", &ws_str, "--json"])).unwrap());
        assert!(!run_context_cmd(&s(&["decompress", "../evil", "--cwd", &ws_str, "--json"])).unwrap());
        assert!(run_context_cmd(&s(&["decompress", "../evil", "--cwd", &ws_str])).is_err());

        assert!(run_context_cmd(&s(&[
            "search",
            "OMNIA_CLI_CTX_991",
            "--limit",
            "5",
            "--cwd",
            &ws_str,
            "--json"
        ]))
        .unwrap());

        assert!(run_context_cmd(&s(&[
            "task-add",
            "CTX-01",
            "Wire continuity CLI",
            "--paths",
            "rust/omnia-cli/src/main.rs",
            "--expected-version",
            "0",
            "--cwd",
            &ws_str,
            "--json"
        ]))
        .unwrap());

        assert!(run_context_cmd(&s(&[
            "task-claim",
            "CTX-01",
            "--owner",
            "cli-tui-cockpit",
            "--ttl",
            "600",
            "--paths",
            "rust/omnia-cli/src/main.rs",
            "--expected-version",
            "1",
            "--cwd",
            &ws_str,
            "--json"
        ]))
        .unwrap());

        assert!(run_context_cmd(&s(&[
            "task-done",
            "CTX-01",
            "--owner",
            "cli-tui-cockpit",
            "--receipt",
            "cargo test -p omnia-cli passed",
            "--expected-version",
            "2",
            "--cwd",
            &ws_str,
            "--json"
        ]))
        .unwrap());

        assert!(run_context_cmd(&s(&[
            "decision",
            "DEC-01",
            "--summary",
            "Keep hydration brief <= 2560 B",
            "--rationale",
            "Deterministic cold-start resume",
            "--expected-version",
            "3",
            "--cwd",
            &ws_str,
            "--json"
        ]))
        .unwrap());

        assert!(run_context_cmd(&s(&["status", "--cwd", &ws_str, "--json"])).unwrap());
        assert!(run_context_cmd(&s(&["hydrate", "--cwd", &ws_str, "--json"])).unwrap());

        let brief = omnia_workspace_ops::continuity_kernel::hydrate_session(&ws);
        assert!(brief.brief_bytes <= omnia_workspace_ops::continuity_kernel::MAX_HYDRATION_BRIEF_BYTES);
        assert_eq!(brief.head_version, 4);

        let draft_path = ws.join("candidate_skill.md");
        fs::write(
            &draft_path,
            "---\nname: lsm-hydrate-check\ndescription: Deterministic LSM continuity verification.\n---\n# LSM Hydrate Check\n\nVerify SHA-256 reversible decompression and CAS leases before completion.\n",
        )
        .unwrap();
        let draft_path_str = draft_path.display().to_string();
        assert!(run_context_cmd(&s(&[
            "promote-check",
            "lsm-hydrate-check",
            "--draft",
            &draft_path_str,
            "--receipt",
            "cli_v550_context_kernel_works_hermetically passed",
            "--helpful",
            "2",
            "--harmful",
            "0",
            "--cwd",
            &ws_str
        ]))
        .unwrap());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn cli_v560_notebook_and_enriched_bridge_work_hermetically() {
        let ws = env::temp_dir().join(format!(
            "omnia_cli_v560_nb_{}_{}",
            std::process::id(),
            &omnia_core::uuid_v4()[..8]
        ));
        let fake_home = ws.join("home");
        fs::create_dir_all(&fake_home).unwrap();

        let enriched = notebook_cli::probe_enriched_tri_target_bridge(&ws, Some(&fake_home));
        assert_eq!(enriched["omnia"]["mcpToolsCount"], json!(16));
        assert_eq!(enriched["unifiedMcpToolsCount"], json!(28));
        assert_eq!(enriched["agyFastLazyMcpToolsCount"], json!(12));
        assert_eq!(enriched["parityMatrixRows"], json!(13));
        assert!(enriched["parityMatrix"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["capability"] == "notebooklm_fusion"));
        assert_eq!(enriched["skillTargets"]["globalAntigravitySkillsTarget"], json!(27));
        assert_eq!(enriched["skillTargets"]["omniaWorkspaceSkillsTarget"], json!(31));

        // Help flag succeeds cleanly with zero network/disk writes.
        assert!(notebook_cli::run_notebook_cmd(&["--help".to_string()]).unwrap());

        let _ = fs::remove_dir_all(&ws);
    }
}
