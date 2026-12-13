use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use core_model::new_id;
use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("No model provider available: {0}")]
    Unavailable(String),
    #[error("HTTP provider failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("CLI execution failed: {0}")]
    Cli(String),
    #[error("Invalid model output: {0}")]
    BadOutput(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    OpenAiApi,
    AnthropicApi,
    GeminiApi,
    ClaudeCli,
    CodexCli,
    GeminiCli,
    OfflineHeuristic,
}

impl ProviderKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "offline" | "offline_heuristic" => Some(Self::OfflineHeuristic),
            "openai" | "open_ai_api" => Some(Self::OpenAiApi),
            "anthropic" | "anthropic_api" => Some(Self::AnthropicApi),
            "gemini-api" | "gemini_api" => Some(Self::GeminiApi),
            "claude-cli" | "claude_cli" | "claude" => Some(Self::ClaudeCli),
            "codex-cli" | "codex_cli" | "codex" => Some(Self::CodexCli),
            "gemini-cli" | "gemini_cli" | "gemini" => Some(Self::GeminiCli),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub kind: ProviderKind,
    pub label: String,
    pub available: bool,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
}

/// A Mac app doesn't get the shell's PATH, so every common place people install the AI CLIs is listed here.
fn enriched_path() -> String {
    let mut dirs: Vec<String> = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        for rel in [
            ".local/bin",
            ".npm-global/bin",
            ".cargo/bin",
            ".volta/bin",
            "Library/pnpm",
            ".bun/bin",
            ".asdf/shims",
            ".local/share/mise/shims",
            ".local/share/fnm/aliases/default/bin",
            "Library/Application Support/fnm/aliases/default/bin",
            // Claude Code's older per-user install.
            ".claude/local",
        ] {
            dirs.push(format!("{}/{}", home, rel));
        }
        dirs.extend(nvm_bin_dirs(Path::new(&home)));
    }
    dirs.push("/opt/homebrew/bin".into());
    dirs.push("/opt/homebrew/sbin".into());
    dirs.push("/usr/local/bin".into());
    dirs.push("/usr/bin".into());
    dirs.push("/bin".into());
    if let Ok(existing) = std::env::var("PATH") {
        for part in existing.split(':') {
            if !part.is_empty() && !dirs.iter().any(|d| d == part) {
                dirs.push(part.to_string());
            }
        }
    }
    dirs.join(":")
}

/// nvm keeps one bin folder per Node version (`~/.nvm/versions/node/v22.1.0/bin`), searched newest first.
fn nvm_bin_dirs(home: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<u64>, String)> = entries
        .flatten()
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let version = name
                .trim_start_matches('v')
                .split('.')
                .map(|p| p.parse().unwrap_or(0))
                .collect();
            (version, e.path().join("bin").to_string_lossy().into_owned())
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, dir)| dir).collect()
}

fn find_binary(name: &str) -> Option<PathBuf> {
    let path_str = enriched_path();
    for dir in std::env::split_paths(&path_str) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Detect all usable model providers on this Mac (direct HTTP APIs + host CLIs + offline fallback).
pub fn detect_providers() -> Vec<ProviderInfo> {
    let mut out = Vec::new();

    for (kind, bin, label) in [
        (ProviderKind::CodexCli, "codex", "本机 Codex CLI"),
        (ProviderKind::GeminiCli, "gemini", "本机 Gemini CLI"),
        (ProviderKind::ClaudeCli, "claude", "本机 Claude Code CLI"),
    ] {
        let found = find_binary(bin);
        out.push(ProviderInfo {
            kind,
            label: label.into(),
            available: found.is_some(),
            detail: found
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("未检测到 {}", bin)),
            binary_path: found.map(|p| p.to_string_lossy().into_owned()),
        });
    }

    let has_openai = std::env::var("OPENAI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    out.push(ProviderInfo {
        kind: ProviderKind::OpenAiApi,
        label: "OpenAI / 兼容 API".into(),
        available: has_openai,
        detail: if has_openai {
            std::env::var("TRACE_OPENAI_MODEL").unwrap_or_else(|_| "gpt-4.1-mini".into())
        } else {
            "设置 OPENAI_API_KEY 即可启用".into()
        },
        binary_path: None,
    });

    let has_anthropic = std::env::var("ANTHROPIC_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    out.push(ProviderInfo {
        kind: ProviderKind::AnthropicApi,
        label: "Anthropic API".into(),
        available: has_anthropic,
        detail: if has_anthropic {
            std::env::var("TRACE_ANTHROPIC_MODEL").unwrap_or_else(|_| "claude-haiku-4-5".into())
        } else {
            "设置 ANTHROPIC_API_KEY 即可启用".into()
        },
        binary_path: None,
    });

    let has_gemini_key = std::env::var("GEMINI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    out.push(ProviderInfo {
        kind: ProviderKind::GeminiApi,
        label: "Gemini API".into(),
        available: has_gemini_key,
        detail: if has_gemini_key {
            std::env::var("TRACE_GEMINI_MODEL").unwrap_or_else(|_| "gemini-2.5-flash".into())
        } else {
            "设置 GEMINI_API_KEY 即可启用".into()
        },
        binary_path: None,
    });

    out.push(ProviderInfo {
        kind: ProviderKind::OfflineHeuristic,
        label: "本机零费用规则草稿".into(),
        available: true,
        detail: "纯本地运行，直接从真实纠偏与报错修复对提炼候选卡（不发外网）".into(),
        binary_path: None,
    });

    out
}

/// Strict JSON Schema for Codex `--output-schema` (guarantees valid `MinerBatchOutput`).
fn miner_output_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["decisions"],
        "properties": {
            "decisions": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": [
                        "action",
                        "target_card_id",
                        "workstream",
                        "source_session_ids",
                        "quote_excerpt",
                        "reason",
                        "card"
                    ],
                    "properties": {
                        "action": { "type": "string", "enum": ["KEEP", "MERGE", "REPLACE", "SKIP"] },
                        "target_card_id": { "type": ["string", "null"] },
                        "workstream": {
                            "type": ["string", "null"],
                            "enum": ["ui-design", "debug-ops", "research-writing", "data-backend", "agent-workflow", "general", null]
                        },
                        "source_session_ids": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "quote_excerpt": { "type": "string" },
                        "reason": { "type": "string" },
                        "card": {
                            "type": ["object", "null"],
                            "additionalProperties": false,
                            "required": ["title", "when_to_use", "do_this", "avoid", "dont_use_when"],
                            "properties": {
                                "title": { "type": "string" },
                                "when_to_use": { "type": "string" },
                                "do_this": { "type": "string" },
                                "avoid": { "type": "string" },
                                "dont_use_when": { "type": "string" }
                            }
                        }
                    }
                }
            }
        }
    })
}

struct TempWorkDir(PathBuf);

impl TempWorkDir {
    fn new(prefix: &str) -> Result<Self, ProviderError> {
        let dir = std::env::temp_dir().join(format!("{}-{}", prefix, new_id()));
        std::fs::create_dir_all(&dir)
            .map_err(|e| ProviderError::Cli(format!("创建临时工作目录失败: {}", e)))?;
        Ok(Self(dir))
    }
}

impl Drop for TempWorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Extract the outermost JSON object `{...}` from a model output that may wrap JSON
/// in markdown fences or brief commentary.
pub(crate) fn extract_json_object(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if end >= start {
            return &trimmed[start..=end];
        }
    }
    trimmed
}

pub async fn invoke_text_model(
    preferred: Option<ProviderKind>,
    prompt: &str,
) -> Result<(String, ProviderKind), ProviderError> {
    invoke_text_model_with_schema(preferred, prompt, None).await
}

pub async fn invoke_text_model_with_schema(
    preferred: Option<ProviderKind>,
    prompt: &str,
    custom_schema: Option<serde_json::Value>,
) -> Result<(String, ProviderKind), ProviderError> {
    invoke(preferred, prompt, custom_schema, false).await
}

/// The same call on the fastest model the CLI offers (the farm's AI judge, run while you walk a field):
/// Codex on `codex_fast()`, Gemini CLI on `gemini_fast()`. The HTTP APIs keep their own models.
pub async fn invoke_fast_json(
    preferred: Option<ProviderKind>,
    prompt: &str,
    schema: serde_json::Value,
) -> Result<(String, ProviderKind), ProviderError> {
    invoke(preferred, prompt, Some(schema), true).await
}

/// The model a fast call asks for, as the farm shows it.
pub fn fast_model_label(kind: ProviderKind) -> String {
    match kind {
        // After the account turned the fast model down, the verdicts came from its own model; say so.
        ProviderKind::CodexCli if CODEX_FAST_REFUSED.load(Ordering::Relaxed) => {
            "Codex CLI 默认模型".into()
        }
        ProviderKind::CodexCli => {
            let (model, tier) = codex_fast();
            format!("{model} · {tier}")
        }
        ProviderKind::GeminiCli => {
            let model = gemini_fast();
            if model.is_empty() {
                "Gemini CLI 默认模型".into()
            } else {
                model
            }
        }
        _ => String::new(),
    }
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

// ponytail: the user's pick on 2026-12-12, GPT-6.2-Sol on the Ultrafast service tier (both listed in
// ~/.codex/models_cache.json). Override with TRACE_CODEX_FAST_MODEL / TRACE_CODEX_FAST_TIER; read the
// models cache for a model offering `ultrafast` if this name goes stale.
fn codex_fast() -> (String, String) {
    (
        env_or("TRACE_CODEX_FAST_MODEL", "gpt-6.2-sol"),
        env_or("TRACE_CODEX_FAST_TIER", "ultrafast"),
    )
}

// ponytail: no Gemini model is known to be fast here (the CLI could not reach its API when this was built), so a
// fast call runs the CLI's own configured model unless TRACE_GEMINI_CLI_FAST_MODEL names one.
fn gemini_fast() -> String {
    env_or("TRACE_GEMINI_CLI_FAST_MODEL", "")
}

async fn invoke(
    preferred: Option<ProviderKind>,
    prompt: &str,
    custom_schema: Option<serde_json::Value>,
    fast: bool,
) -> Result<(String, ProviderKind), ProviderError> {
    let providers = detect_providers();
    let chosen = if let Some(kind) = preferred {
        providers
            .into_iter()
            .find(|p| p.kind == kind && p.available)
            .ok_or_else(|| ProviderError::Unavailable(format!("{:?} 不可用", kind)))?
    } else {
        providers
            .into_iter()
            .find(|p| p.available && p.kind != ProviderKind::OfflineHeuristic)
            .ok_or_else(|| {
                ProviderError::Unavailable("未配置 API Key 且未检测到可用的外部 CLI".into())
            })?
    };

    let raw = match chosen.kind {
        ProviderKind::OpenAiApi => call_openai_api(prompt).await?,
        ProviderKind::AnthropicApi => call_anthropic_api(prompt).await?,
        ProviderKind::GeminiApi => call_gemini_api(prompt).await?,
        ProviderKind::ClaudeCli => {
            let bin = chosen.binary_path.as_deref().unwrap_or("claude");
            call_claude_cli(bin, prompt).await?
        }
        ProviderKind::CodexCli => {
            let bin = chosen.binary_path.as_deref().unwrap_or("codex");
            call_codex_cli(bin, prompt, custom_schema, fast).await?
        }
        ProviderKind::GeminiCli => {
            let bin = chosen.binary_path.as_deref().unwrap_or("gemini");
            call_gemini_cli(bin, prompt, fast).await?
        }
        ProviderKind::OfflineHeuristic => {
            return Err(ProviderError::Unavailable(
                "offline mode handled directly".into(),
            ));
        }
    };

    Ok((raw, chosen.kind))
}

/// `--safe-mode` keeps the user's CLAUDE.md, skills, plugins, hooks and MCP servers out of these one-shot answers.
/// Login, the endpoint and token set in their Claude settings file, and the model still apply.
/// Measured 2026-12-12: 31 child processes and 19.8 s down to 6 and 6.4 s.
/// A CLI too old to know the flag fails at once on the flag itself, so that one case is asked again without it.
async fn call_claude_cli(bin: &str, prompt: &str) -> Result<String, ProviderError> {
    let work = TempWorkDir::new("trace-claude")?;
    // Without --no-session-persistence Claude Code saves every call as a session, and ingest then reads it back as
    // one of the user's own. Both flags are newer than `-p`; --safe-mode, the newest, goes last.
    let mut args = vec![
        "-p",
        "--output-format",
        "text",
        "--no-session-persistence",
        "--safe-mode",
    ];
    loop {
        match run_cli(bin, &args, prompt, &work.0, 150, &[]).await {
            // A CLI too old for a flag: "error: unknown option '--safe-mode'", sometimes followed by "(Did you
            // mean …?)". Ask again without the flag it names, or without the newest when only the hint is left.
            Err(ProviderError::Cli(e))
                if args.len() > 3
                    && (e.contains("unknown option") || e.contains("Did you mean")) =>
            {
                let named = args[3..].iter().rposition(|f| e.contains(f));
                args.remove(named.map_or(args.len() - 1, |i| i + 3));
            }
            other => return other,
        }
    }
}

/// These calls want one JSON answer, so Codex starts without the user's plugins, hooks, MCP servers, login-shell
/// setup or notify command. Otherwise every call starts all of them (about 40 processes here, 2026-12-12), runs
/// the user's hooks, and anything among them that reads Desktop, Documents or Downloads makes macOS ask in
/// Trace Valley's name. The user's login, model provider and other settings still load.
/// `-c features.x=…` only warns on a name an older or newer Codex doesn't know, where `--disable x` fails the call.
fn codex_lean_args(config_toml: &str) -> Vec<String> {
    let mut sets: Vec<String> = [
        "features.plugins=false",
        "features.hooks=false",
        "features.shell_snapshot=false",
        "notify=[]",
    ]
    .map(String::from)
    .to_vec();
    // `-c mcp_servers={}` merges into the user's table and keeps every server, so each one is switched off by name.
    sets.extend(
        codex_mcp_server_names(config_toml)
            .into_iter()
            .map(|n| format!("mcp_servers.{n}.enabled=false")),
    );
    sets.into_iter()
        .flat_map(|s| ["-c".to_string(), s])
        .collect()
}

fn codex_config_text() -> String {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".codex")));
    home.and_then(|h| std::fs::read_to_string(h.join("config.toml")).ok())
        .unwrap_or_default()
}

/// The MCP server names in a Codex config.toml, from its `[mcp_servers.<name>…]` headers, each once.
// ponytail: a line scan, not a TOML parser. Codex only accepts names of [A-Za-z0-9_-]; a server written as an
// inline table under `[mcp_servers]` is missed and still starts.
fn codex_mcp_server_names(config_toml: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in config_toml.lines() {
        let Some(rest) = line.trim_start().strip_prefix("[mcp_servers.") else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Set once this account turned the fast Codex model down, so later calls skip straight to the account's own model.
static CODEX_FAST_REFUSED: AtomicBool = AtomicBool::new(false);

async fn call_codex_cli(
    bin: &str,
    prompt: &str,
    custom_schema: Option<serde_json::Value>,
    fast: bool,
) -> Result<String, ProviderError> {
    let work = TempWorkDir::new("trace-codex")?;
    let schema_path = work.0.join("schema.json");
    let out_path = work.0.join("result.json");
    let schema_val = custom_schema.unwrap_or_else(miner_output_schema);
    let schema_bytes =
        serde_json::to_vec(&schema_val).map_err(|e| ProviderError::Cli(e.to_string()))?;
    std::fs::write(&schema_path, schema_bytes)
        .map_err(|e| ProviderError::Cli(format!("写入 schema.json 失败: {}", e)))?;

    let schema_str = schema_path.to_string_lossy().into_owned();
    let out_str = out_path.to_string_lossy().into_owned();
    let work_str = work.0.to_string_lossy().into_owned();

    let mut args = vec![
        "exec".to_string(),
        "--ephemeral".to_string(),
        "--skip-git-repo-check".to_string(),
        "--sandbox".to_string(),
        "read-only".to_string(),
        "-c".to_string(),
        "model_reasoning_effort=\"low\"".to_string(),
        "--output-schema".to_string(),
        schema_str,
        "--output-last-message".to_string(),
        out_str,
        "-C".to_string(),
        work_str,
    ];
    args.extend(codex_lean_args(&codex_config_text()));
    let base_len = args.len();
    let use_fast = fast && !CODEX_FAST_REFUSED.load(Ordering::Relaxed);
    if use_fast {
        let (model, tier) = codex_fast();
        args.extend([
            "--model".to_string(),
            model,
            "-c".to_string(),
            format!("service_tier=\"{tier}\""),
        ]);
    } else if let Ok(model) = std::env::var("TRACE_CODEX_MODEL") {
        if !model.trim().is_empty() {
            args.push("--model".to_string());
            args.push(model.trim().to_string());
        }
    }
    args.push("-".to_string());

    let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let stdout = match run_cli(bin, &arg_refs, prompt, &work.0, 150, &[]).await {
        // The fast model is this app's pick, not the user's. An account that can't use it fails at once, worded like
        // "The 'x' model is not supported when using Codex with a ChatGPT account" (measured 2026-12-12); it gets
        // its own model instead, now and for the rest of this run.
        Err(ProviderError::Cli(e)) if use_fast && e.contains("model") => {
            let mut plain = arg_refs[..base_len].to_vec();
            plain.push("-");
            let out = run_cli(bin, &plain, prompt, &work.0, 150, &[]).await?;
            CODEX_FAST_REFUSED.store(true, Ordering::Relaxed);
            out
        }
        other => other?,
    };

    if let Ok(file_text) = std::fs::read_to_string(&out_path) {
        if !file_text.trim().is_empty() {
            return Ok(file_text);
        }
    }
    if !stdout.trim().is_empty() {
        return Ok(stdout);
    }
    Err(ProviderError::BadOutput(
        "Codex CLI 未返回有效 JSON 结果".into(),
    ))
}

async fn call_gemini_cli(bin: &str, prompt: &str, fast: bool) -> Result<String, ProviderError> {
    let work = TempWorkDir::new("trace-gemini")?;
    let mut args = vec!["-o".to_string(), "json".to_string()];
    let model = if fast {
        gemini_fast()
    } else {
        std::env::var("TRACE_GEMINI_CLI_MODEL").unwrap_or_default()
    };
    if !model.trim().is_empty() {
        args.push("-m".to_string());
        args.push(model.trim().to_string());
    }
    // Pass short directive as positional prompt while full data comes cleanly over stdin
    args.push("请严格只分析标准输入里提供的会话文本，禁止调用任何工具或读取本地文件，直接返回符合要求的纯 JSON。".to_string());

    let arg_refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    // Node 24/26 native fetch requires NODE_USE_ENV_PROXY=1 to respect HTTPS_PROXY!
    let extra_env = [("NODE_USE_ENV_PROXY", "1")];
    let stdout = run_cli(bin, &arg_refs, prompt, &work.0, 150, &extra_env).await?;

    // Gemini CLI `-o json` wraps the assistant text in `{"response": "...", "stats": ...}`.
    // Some startup messages may precede `{`, so locate the outer JSON object cleanly.
    if let Some(start) = stdout.find('{') {
        if let Some(end) = stdout.rfind('}') {
            if let Ok(envelope) = serde_json::from_str::<serde_json::Value>(&stdout[start..=end]) {
                if let Some(err) = envelope.get("error") {
                    let code = err.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
                    let msg = err
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Gemini CLI 返回错误");
                    if code == 403 {
                        return Err(ProviderError::Cli(
                            "Gemini CLI 返回 403 PERMISSION_DENIED：当前 GEMINI_API_KEY 无权访问 generativelanguage.googleapis.com（或受代理地区限制），请更换有效 Key 或运行 `gemini` 完成 Google OAuth 登录。".into(),
                        ));
                    }
                    if code == 41 {
                        return Err(ProviderError::Cli(
                            "Gemini CLI 尚未配置登录方式：请在终端运行一次 `gemini` 完成登录，或设置有效的 GEMINI_API_KEY。".into(),
                        ));
                    }
                    return Err(ProviderError::Cli(format!(
                        "Gemini CLI 错误 ({}): {}",
                        code, msg
                    )));
                }
                if let Some(resp_text) = envelope.get("response").and_then(|v| v.as_str()) {
                    return Ok(resp_text.to_string());
                }
            }
        }
    }
    Ok(stdout)
}

async fn run_cli(
    bin: &str,
    args: &[&str],
    stdin_data: &str,
    cwd: &Path,
    timeout_secs: u64,
    extra_env: &[(&str, &str)],
) -> Result<String, ProviderError> {
    let mut cmd = Command::new(Path::new(bin));
    cmd.args(args)
        .current_dir(cwd)
        .env("PATH", enriched_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| ProviderError::Cli(format!("启动 {} 失败: {}", bin, e)))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(stdin_data.as_bytes())
            .await
            .map_err(|e| ProviderError::Cli(format!("写入 stdin 失败: {}", e)))?;
        // Explicit drop closes stdin EOF so headless CLIs don't hang waiting for input!
        drop(stdin);
    }

    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
        .await
        .map_err(|_| ProviderError::Cli(format!("{} 调用超时 ({}s)", bin, timeout_secs)))?
        .map_err(|e| ProviderError::Cli(e.to_string()))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let out = String::from_utf8_lossy(&output.stdout);
        let detail = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .or_else(|| out.lines().rev().find(|l| !l.trim().is_empty()))
            .unwrap_or("unknown");
        return Err(ProviderError::Cli(format!(
            "{} 退出码 {:?}: {}",
            bin,
            output.status.code(),
            detail
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

async fn call_openai_api(prompt: &str) -> Result<String, ProviderError> {
    let key = std::env::var("OPENAI_API_KEY").unwrap_or_default();
    let base =
        std::env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".into());
    let model = std::env::var("TRACE_OPENAI_MODEL").unwrap_or_else(|_| "gpt-4.1-mini".into());

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()?;
    let body = json!({
        "model": model,
        "temperature": 0.2,
        "response_format": { "type": "json_object" },
        "messages": [
            {"role": "system", "content": "你是一个严格输出 JSON 的本地 AI 轨迹经验提炼器，只说大白话，禁用黑话。"},
            {"role": "user", "content": prompt}
        ]
    });
    let resp = client
        .post(format!("{}/chat/completions", base.trim_end_matches('/')))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await?
        .error_for_status()?;
    let val: serde_json::Value = resp.json().await?;
    val.pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| ProviderError::BadOutput("OpenAI 响应缺少 content".into()))
}

async fn call_anthropic_api(prompt: &str) -> Result<String, ProviderError> {
    let key = std::env::var("ANTHROPIC_API_KEY").unwrap_or_default();
    let model =
        std::env::var("TRACE_ANTHROPIC_MODEL").unwrap_or_else(|_| "claude-haiku-4-5".into());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()?;
    let body = json!({
        "model": model,
        "max_tokens": 2500,
        "messages": [{"role": "user", "content": prompt}]
    });
    let resp = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await?
        .error_for_status()?;
    let val: serde_json::Value = resp.json().await?;
    val.pointer("/content/0/text")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| ProviderError::BadOutput("Anthropic 响应缺少 text".into()))
}

async fn call_gemini_api(prompt: &str) -> Result<String, ProviderError> {
    let key = std::env::var("GEMINI_API_KEY").unwrap_or_default();
    let model = std::env::var("TRACE_GEMINI_MODEL").unwrap_or_else(|_| "gemini-2.5-flash".into());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .build()?;
    // Always pass API key in x-goog-api-key header (never in URL query!) so keys never leak in logs.
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
        model
    );
    let body = json!({
        "contents": [{"parts": [{"text": prompt}]}],
        "generationConfig": {"responseMimeType": "application/json", "temperature": 0.2}
    });
    let resp = client
        .post(url)
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(ProviderError::Cli(format!(
            "Gemini API 返回 HTTP {}（请检查 GEMINI_API_KEY 权限、模型名 {} 或代理地区）",
            status.as_u16(),
            model
        )));
    }
    let val: serde_json::Value = resp.json().await?;
    val.pointer("/candidates/0/content/parts/0/text")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| ProviderError::BadOutput("Gemini 响应缺少 text".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn run_cli_kills_child_process_on_timeout() {
        let work = std::env::temp_dir();
        let t0 = std::time::Instant::now();
        let res = run_cli("/bin/sleep", &["30"], "", &work, 1, &[]).await;
        assert!(res.is_err(), "expected timeout error");
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "timed-out child must be killed promptly via kill_on_drop(true)"
        );
    }

    #[test]
    fn extract_json_object_strips_markdown_fences_and_surrounding_prose() {
        let wrapped = "Here is the JSON:\n```json\n{\"ok\":true,\"items\":[1,2]}\n```\nDone.";
        assert_eq!(
            extract_json_object(wrapped),
            "{\"ok\":true,\"items\":[1,2]}"
        );
        assert_eq!(extract_json_object("  plain text  "), "plain text");
    }

    #[tokio::test]
    async fn claude_cli_calls_are_not_saved_and_older_clis_are_asked_again() {
        // A saved call would come back through ingest as one of the user's own sessions.
        assert_eq!(
            claude_args_seen_by(&[]).await,
            "-p --output-format text --no-session-persistence --safe-mode"
        );
        assert_eq!(
            claude_args_seen_by(&["--safe-mode"]).await,
            "-p --output-format text --no-session-persistence"
        );
        assert_eq!(
            claude_args_seen_by(&["--safe-mode", "--no-session-persistence"]).await,
            "-p --output-format text"
        );
    }

    // Stands in for a Claude CLI that lacks the `missing` flags: it turns each down the way the real one words it,
    // otherwise it echoes the args it was started with.
    async fn claude_args_seen_by(missing: &[&str]) -> String {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("trace-old-claude-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("claude");
        let rejects: String = missing
            .iter()
            .map(|f| format!("  [ \"$a\" = {f} ] && {{ echo \"error: unknown option '{f}'\" >&2; exit 1; }}\n"))
            .collect();
        std::fs::write(
            &bin,
            format!(
                "#!/bin/sh\nfor a in \"$@\"; do\n{rejects}  :\ndone\ncat >/dev/null\necho \"$@\"\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = call_claude_cli(bin.to_str().unwrap(), "x").await;
        std::fs::remove_dir_all(&dir).ok();
        out.unwrap().trim().to_string()
    }

    #[tokio::test]
    async fn codex_account_without_the_fast_model_gets_its_own_model() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("trace-codex-nofast-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("codex");
        // Turns --model down the way Codex words it for a ChatGPT account; otherwise writes the answer where asked.
        std::fs::write(
            &bin,
            "#!/bin/sh\nprev=\nfor a in \"$@\"; do\n  [ \"$a\" = --model ] && { echo \"ERROR: The 'gpt-x' model is not supported when using Codex with a ChatGPT account.\" >&2; exit 1; }\n  [ \"$prev\" = --output-last-message ] && out=$a\n  prev=$a\ndone\ncat >/dev/null\nprintf '{\"ok\":true}' > \"$out\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = call_codex_cli(
            bin.to_str().unwrap(),
            "x",
            Some(json!({"type": "object"})),
            true,
        )
        .await;
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(out.unwrap(), "{\"ok\":true}");
        // The farm's label then names the model that really answered.
        assert_eq!(
            fast_model_label(ProviderKind::CodexCli),
            "Codex CLI 默认模型"
        );
    }

    #[test]
    fn nvm_node_versions_are_searched_newest_first() {
        let home = std::env::temp_dir().join(format!("trace-nvm-{}", new_id()));
        for v in ["v9.11.2", "v22.1.0", "v20.18.3"] {
            std::fs::create_dir_all(home.join(".nvm/versions/node").join(v).join("bin")).unwrap();
        }
        let dirs = nvm_bin_dirs(&home);
        std::fs::remove_dir_all(&home).ok();
        let versions: Vec<&str> = dirs.iter().map(|d| d.rsplit('/').nth(1).unwrap()).collect();
        assert_eq!(versions, ["v22.1.0", "v20.18.3", "v9.11.2"]);
        assert!(nvm_bin_dirs(Path::new("/nonexistent-home")).is_empty());
    }

    #[test]
    fn codex_lean_args_switch_off_each_configured_mcp_server_once() {
        let config = "model = \"x\"\n[mcp_servers.playwright]\ncommand = \"npx\"\n[mcp_servers.playwright.tools.browser_tabs]\n  [mcp_servers.tech-kb]\n[mcp_servers_extra]\n[model_providers.openai_http]\n";
        assert_eq!(codex_mcp_server_names(config), ["playwright", "tech-kb"]);
        let args = codex_lean_args(config);
        assert!(args.chunks(2).all(|p| p[0] == "-c"));
        let sets: Vec<&str> = args.iter().skip(1).step_by(2).map(String::as_str).collect();
        assert!(sets.contains(&"features.plugins=false") && sets.contains(&"notify=[]"));
        assert!(sets.ends_with(&[
            "mcp_servers.playwright.enabled=false",
            "mcp_servers.tech-kb.enabled=false"
        ]));
        assert_eq!(codex_lean_args("").len(), 8);
    }
}
