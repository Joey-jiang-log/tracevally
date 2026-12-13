use std::io::Read;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use core_ingest::{run_incremental_ingest, IngestConfig};
use core_miner::{
    detect_providers, discover_personal_role_taxonomy, mine_offline_bootstrap, mine_sliding_window,
    ProviderKind,
};
use core_model::{new_id, now_ms, RecallMode, RecallOutcome, RecallVerdict};
use core_store::{
    default_db_path, read_raw_payload, GateConfig, RecallQuery, ReviewAction, SessionFilter, Store,
};
use serde_json::json;

#[derive(Parser)]
#[command(
    name = "recall-cli",
    about = "Trace Valley — 超轻 Rust 本地轨迹采集、复盘与毫秒级召回引擎"
)]
struct Cli {
    /// SQLite database path (defaults to ~/Library/Application Support/Trace Valley/engine.sqlite3)
    #[arg(long, global = true)]
    db: Option<PathBuf>,

    /// Output compact JSON for scripting / hooks
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run parallel incremental ingest across all local agents (Claude Code, Codex, Antigravity, Grok, Cursor/OpenCode bridge)
    Ingest {
        #[arg(long)]
        no_bridge: bool,
        #[arg(long)]
        include_subagents: bool,
    },
    /// Show Onboarding funnel summary, workstream clusters & DB stats
    Overview,
    /// Show EverMe/EverOS-inspired Top-Level Role Home Atlas
    Home,
    /// Export readable Markdown Knowledge Wiki (roles + playbooks)
    ExportWiki {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// List top sessions (defaults to high_value + candidate)
    Sessions {
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        bucket: Option<String>,
        #[arg(long)]
        cluster: Option<String>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Run 10-session sliding-window playbook mining
    Mine {
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Provider: auto | offline | openai | anthropic | gemini | claude-cli | codex-cli | gemini-cli
        #[arg(long, default_value = "offline")]
        provider: String,
    },
    /// <5ms local BM25 + Hivemind 4-Gate + Not-When veto recall across playbooks & sessions
    Search {
        query: String,
        /// Enforce strict 4-gate threshold (for automated shadow/on error hooks)
        #[arg(long)]
        strict: bool,
        /// Comma-separated namespaces (e.g. "local" or "local,planet:product-design")
        #[arg(long, default_value = "local")]
        collections: String,
        /// Record recall telemetry mode: none | manual | shadow | on
        #[arg(long, default_value = "none")]
        log_mode: String,
        /// Optional follow-up session_id to link this recall event for 24h closed-loop verification
        #[arg(long)]
        session_id: Option<String>,
    },
    /// Claude Code UserPromptSubmit hook entrypoint (reads JSON payload from stdin)
    Hook {
        /// Hook mode: shadow (log hits only, inject nothing) | on (inject max 2 gate-passed cards)
        #[arg(long, default_value = "shadow")]
        mode: String,
        /// Target agent hook schema (default: claude-code)
        #[arg(long, default_value = "claude-code")]
        agent: String,
    },
    /// Reconcile pending recall outcomes against 24h follow-up sessions (promote proven / retire failed)
    Reconcile,
    /// List Playbook cards
    Playbooks {
        #[arg(long, default_value = "local")]
        collections: String,
    },
    /// Annotation Queue 1-key review action: confirm | archive | prove
    Review {
        card_id: String,
        action: String,
        #[arg(long)]
        note: Option<String>,
    },
    /// Zero-copy seek raw payload on disk for a single event_id
    ReadRaw { event_id: String },
    /// AI-discover personalized occupational roles from your real local folders & tasks
    DiscoverRoles {
        #[arg(long, default_value = "codex-cli")]
        provider: String,
    },
    /// Claude Code lifecycle hook forwarder to local trace-server live monitor
    LiveHook {
        /// Hook event name (UserPromptSubmit | PreToolUse | PostToolUse | PermissionRequest | Notification | Stop | SessionEnd)
        #[arg(long)]
        event: String,
    },
    /// Show available local model providers (APIs + host CLIs)
    Providers,
}

fn parse_provider(s: &str) -> Option<ProviderKind> {
    ProviderKind::parse(s)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let db_path = cli.db.unwrap_or_else(default_db_path);

    match cli.cmd {
        Cmd::LiveHook { event } => {
            forward_live_hook(&db_path, &event);
        }
        Cmd::Providers => {
            let list = detect_providers();
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                for p in list {
                    println!(
                        "[{}] {:<22} — {}",
                        if p.available { "OK" } else { "--" },
                        p.label,
                        p.detail
                    );
                }
            }
        }
        Cmd::Ingest {
            no_bridge,
            include_subagents,
        } => {
            let mut store = Store::open(&db_path)?;
            let mut cfg = IngestConfig::default_macos();
            cfg.include_traces_db_bridge = !no_bridge;
            cfg.include_subagents = include_subagents;
            let report = run_incremental_ingest(&mut store, &cfg)?;
            let _ = store.reclassify_with_saved_taxonomy();
            let _ = store.reconcile_recall_outcomes();
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Ingest 完成: {:.1} ms | 发现 {} 源 (跳过未变 {} / 增量解析 {}) | 写入会话 {} (高价值 {} / 候选 {} / 噪声 {}) | 瘦事件 {} | 桥接 {} | 库体积 {:.2} MB",
                    report.elapsed_ms,
                    report.files_discovered,
                    report.files_skipped_unchanged,
                    report.files_parsed,
                    report.sessions_upserted,
                    report.high_value_sessions,
                    report.candidate_sessions,
                    report.noise_sessions,
                    report.events_inserted,
                    report.bridge_traces_ingested,
                    report.db_size_bytes as f64 / (1024.0 * 1024.0)
                );
            }
        }
        Cmd::Overview => {
            let store = Store::open(&db_path)?;
            let stats = store.overview_stats()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
            } else {
                println!(
                    "总主会话: {} (近30天 {}) | 高价值 {} / 候选 {} / 噪声 {} | 瘦事件 {} | 经验卡 {} (待审 {} / 已确认 {} / 实测 {}) | 热库 {:.2} MB",
                    stats.total_sessions,
                    stats.recent_30d_sessions,
                    stats.high_value_sessions,
                    stats.candidate_sessions,
                    stats.noise_sessions,
                    stats.total_events_core,
                    stats.total_playbooks,
                    stats.pending_review_playbooks,
                    stats.confirmed_playbooks,
                    stats.proven_playbooks,
                    stats.db_size_bytes as f64 / (1024.0 * 1024.0)
                );
                println!("\n来源分布:");
                for (agent, cnt) in &stats.agent_counts {
                    println!("  - {:<14} {}", agent, cnt);
                }
                println!("\n近期工作流聚类:");
                for w in &stats.workstreams {
                    println!(
                        "  - {:<18} {} 条 (高价值 {} / 含报错 {} / 纠正 {} 次)",
                        w.label,
                        w.session_count,
                        w.high_value_count,
                        w.error_sessions,
                        w.correction_total
                    );
                }
            }
        }
        Cmd::Home => {
            let store = Store::open(&db_path)?;
            let wiki_dir = db_path
                .parent()
                .map(|p| p.join("wiki"))
                .unwrap_or_else(|| PathBuf::from("/tmp/trace-craft-wiki"));
            let atlas = store.home_atlas(&wiki_dir)?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&atlas)?);
            } else {
                println!("=== 工作总览（Home Atlas） ===");
                println!("洞察: {}", atlas.brief.headline_insight);
                println!("摩擦: {}\n", atlas.brief.friction_callout);
                for r in &atlas.roles {
                    println!(
                        "[{} | 精力 {:.1}% | 重点 {} / 高价值 {} | 报错 {} 纠偏 {} | 经验卡 {}]",
                        r.role_title,
                        r.energy_share_pct,
                        r.session_count,
                        r.high_value_count,
                        r.error_count,
                        r.correction_count,
                        r.playbook_count
                    );
                    for t in &r.main_threads {
                        println!("  • [{}] {}", t.agent_id, t.title);
                    }
                }
            }
        }
        Cmd::ExportWiki { out } => {
            let store = Store::open(&db_path)?;
            let dir = out.unwrap_or_else(|| {
                db_path
                    .parent()
                    .map(|p| p.join("wiki"))
                    .unwrap_or_else(|| PathBuf::from("/tmp/trace-craft-wiki"))
            });
            let rep = store.export_markdown_wiki(&dir)?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "已导出 EverOS 风格 Markdown Wiki 到 {}（共 {} 个文件：{} 个职业角色页 + {} 张经验卡）",
                    rep.wiki_dir, rep.files_written, rep.roles_written, rep.playbooks_written
                );
            }
        }
        Cmd::Sessions {
            agent,
            bucket,
            cluster,
            limit,
        } => {
            let store = Store::open(&db_path)?;
            let list = store.list_sessions(&SessionFilter {
                agent_id: agent,
                bucket,
                cluster_id: cluster,
                include_subagents: false,
                since_ms: None,
                query: None,
                limit,
            })?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                for s in list {
                    println!(
                        "[{:<10} | {:<11} | score={:>4.1}] {} — {}",
                        s.triage_bucket.as_str(),
                        s.agent_id,
                        s.triage_score,
                        s.clean_goal,
                        s.triage_reasons.join(" · ")
                    );
                }
            }
        }
        Cmd::Mine { limit, provider } => {
            let mut store = Store::open(&db_path)?;
            let pref = parse_provider(&provider);
            let report = if matches!(pref, Some(ProviderKind::OfflineHeuristic)) {
                mine_offline_bootstrap(&mut store, limit)?
            } else {
                mine_sliding_window(&mut store, limit, pref).await?
            };
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Mine 完成 ({:?}) in {:.1} ms | 检视 {} 条高价值会话 (降噪后 {} 字) | KEEP={} MERGE={} REPLACE={} SKIP={}",
                    report.provider_used,
                    report.elapsed_ms,
                    report.sessions_inspected,
                    report.stripped_chars,
                    report.kept,
                    report.merged,
                    report.replaced,
                    report.skipped
                );
            }
        }
        Cmd::Search {
            query,
            strict,
            collections,
            log_mode,
            session_id,
        } => {
            let mut store = Store::open(&db_path)?;
            let cols: Vec<String> = collections
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let req = RecallQuery {
                text: query.clone(),
                collections: cols,
                limit_playbooks: if strict { 2 } else { 5 },
                limit_sessions: 5,
                gate: if strict {
                    GateConfig::strict_error_trigger()
                } else {
                    GateConfig::interactive_search()
                },
                include_below_gate: !strict,
            };
            let res = store.recall(&req)?;

            let maybe_mode = match log_mode.as_str() {
                "manual" => Some(RecallMode::ManualCopy),
                "shadow" => Some(RecallMode::Shadow),
                "on" => Some(RecallMode::On),
                _ => None,
            };
            if let Some(mode) = maybe_mode {
                for hit in res.playbooks.iter().take(2) {
                    if (hit.gate.passed && !hit.gate.not_when_vetoed)
                        || (mode == RecallMode::ManualCopy && !hit.gate.not_when_vetoed)
                    {
                        store.record_recall_outcome(&RecallOutcome {
                            id: new_id(),
                            card_id: hit.card.card_id.clone(),
                            mode,
                            query_text: query.clone(),
                            matched_score: hit.score,
                            follow_up_session_id: session_id.clone(),
                            outcome: RecallVerdict::Unknown,
                            created_at_ms: now_ms(),
                        })?;
                    }
                }
            }

            if cli.json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!(
                    "检索耗时 {:.2} ms | 分词: [{}] | 命中经验卡 {} / 历史会话 {}",
                    res.elapsed_ms,
                    res.query_terms.join(", "),
                    res.playbooks.len(),
                    res.sessions.len()
                );
                for h in &res.playbooks {
                    println!(
                        "  [CARD {} | score={:.2} | cov={:.0}% | phrases={}] {}",
                        if h.gate.not_when_vetoed {
                            "VETO"
                        } else if h.gate.passed {
                            "PASS"
                        } else {
                            "WEAK"
                        },
                        h.score,
                        h.gate.idf_coverage * 100.0,
                        h.gate.phrase_matches,
                        h.card.body.title
                    );
                }
                for s in &res.sessions {
                    println!(
                        "  [SESS {} | score={:.2} | {}] {}",
                        if s.gate.passed { "PASS" } else { "WEAK" },
                        s.score,
                        s.session.agent_id,
                        s.session.clean_goal
                    );
                }
                if !res.copy_snippet.is_empty() {
                    println!("\n{}", res.copy_snippet);
                }
            }
        }
        Cmd::Hook { mode, agent } => {
            let mut raw_stdin = String::new();
            let _ = std::io::stdin().read_to_string(&mut raw_stdin);
            let (prompt_text, sess_id) = parse_hook_stdin(&raw_stdin);
            if prompt_text.trim().is_empty() {
                println!("{{}}");
                return Ok(());
            }
            let mut store = Store::open(&db_path)?;
            let req = RecallQuery::local_auto_trigger(prompt_text.clone());
            let res = store.recall(&req)?;
            let recall_mode = if mode.eq_ignore_ascii_case("on") {
                RecallMode::On
            } else {
                RecallMode::Shadow
            };

            let passed_cards: Vec<_> = res
                .playbooks
                .iter()
                .filter(|h| h.gate.passed && !h.gate.not_when_vetoed)
                .take(2)
                .collect();
            for hit in &passed_cards {
                let _ = store.record_recall_outcome(&RecallOutcome {
                    id: new_id(),
                    card_id: hit.card.card_id.clone(),
                    mode: recall_mode,
                    query_text: prompt_text.clone(),
                    matched_score: hit.score,
                    follow_up_session_id: sess_id.clone(),
                    outcome: RecallVerdict::Unknown,
                    created_at_ms: now_ms(),
                });
            }
            let _ = store.reconcile_recall_outcomes();

            let out = build_hook_output(
                &agent,
                recall_mode,
                &res.copy_snippet,
                !passed_cards.is_empty(),
            );
            println!("{}", out);
        }
        Cmd::Reconcile => {
            let mut store = Store::open(&db_path)?;
            let rep = store.reconcile_recall_outcomes()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "回写完成: 检查 {} 条 | 救回 {} | 仍返工 {} | 晋升已证实 {} | 退役 {}",
                    rep.checked,
                    rep.resolved_no_rework,
                    rep.resolved_reworked,
                    rep.promoted_to_proven.len(),
                    rep.retired_to_archived.len()
                );
            }
        }
        Cmd::Playbooks { collections } => {
            let store = Store::open(&db_path)?;
            let cols: Vec<String> = collections
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let cards = store.list_playbooks(&cols, None, 100)?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&cards)?);
            } else {
                for c in cards {
                    println!(
                        "[{} | {} | {}字] {} (证据 {} 条)\n  适用: {}\n  做法: {}\n  避坑: {}\n  别乱用: {}\n",
                        c.status.as_str(),
                        c.collection_id,
                        c.body.char_count(),
                        c.body.title,
                        c.evidence_count,
                        c.body.when_to_use,
                        c.body.do_this,
                        c.body.avoid,
                        c.body.dont_use_when
                    );
                }
            }
        }
        Cmd::Review {
            card_id,
            action,
            note,
        } => {
            let mut store = Store::open(&db_path)?;
            let act = match action.as_str() {
                "confirm" | "y" => ReviewAction::Confirm,
                "archive" | "n" => ReviewAction::Archive,
                "prove" | "p" => ReviewAction::Prove,
                other => {
                    return Err(
                        format!("未知操作 '{}': 请用 confirm | archive | prove", other).into(),
                    )
                }
            };
            let updated = store.review_playbook(&card_id, act, note.as_deref())?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!("已更新 {} -> {}", updated.card_id, updated.status.as_str());
            }
        }
        Cmd::DiscoverRoles { provider } => {
            let pref = match provider.to_ascii_lowercase().as_str() {
                "offline" => Some(ProviderKind::OfflineHeuristic),
                "openai" => Some(ProviderKind::OpenAiApi),
                "anthropic" => Some(ProviderKind::AnthropicApi),
                "gemini" | "gemini-api" => Some(ProviderKind::GeminiApi),
                "claude-cli" | "claude" => Some(ProviderKind::ClaudeCli),
                "codex-cli" | "codex" => Some(ProviderKind::CodexCli),
                "gemini-cli" => Some(ProviderKind::GeminiCli),
                _ => None,
            };
            let (rep, used) = discover_personal_role_taxonomy(&db_path, pref).await?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&rep)?);
            } else {
                println!(
                    "AI 个人职业图谱发现完成 ({})：生成 {} 个专属角色，重分类 {} 条会话，杂项兜底率 {:.1}% -> {:.1}%",
                    used,
                    rep.roles_saved,
                    rep.sessions_reclassified,
                    rep.general_before_pct,
                    rep.general_after_pct
                );
                for r in &rep.roles {
                    println!(
                        "  - [{}] {} ({}) | 目录数={} | 关键词={}",
                        r.role_id,
                        r.role_title,
                        r.plot_label,
                        r.folder_keys.len(),
                        r.keywords
                            .iter()
                            .take(6)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("、")
                    );
                }
            }
        }
        Cmd::ReadRaw { event_id } => {
            let store = Store::open(&db_path)?;
            let ev = store
                .get_event(&event_id)?
                .ok_or_else(|| format!("找不到事件 {}", event_id))?;
            let raw = read_raw_payload(&ev.pointer)?;
            println!("{}", raw);
        }
    }
    Ok(())
}

fn parse_hook_stdin(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        let prompt = val
            .get("prompt")
            .or_else(|| val.get("user_prompt"))
            .or_else(|| val.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let sess_id = val
            .get("session_id")
            .or_else(|| val.get("sessionId"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        return (prompt, sess_id);
    }
    (trimmed.to_string(), None)
}

/// Build hook JSON strictly following Claude Code `UserPromptSubmit` contract:
/// `additionalContext` MUST be nested under `hookSpecificOutput` (top-level is silently ignored).
fn build_hook_output(
    _agent: &str,
    mode: RecallMode,
    snippet: &str,
    has_passed_cards: bool,
) -> serde_json::Value {
    if mode != RecallMode::On || !has_passed_cards || snippet.trim().is_empty() {
        return json!({});
    }
    let ctx = format!(
        "<trace-valley-recall>\n{}\n</trace-valley-recall>",
        snippet.trim()
    );
    json!({
        "hookSpecificOutput": {
            "hookEventName": "UserPromptSubmit",
            "additionalContext": ctx
        }
    })
}

// The monitor reads titles from the transcript. Never relay command arguments,
// file contents, prompts, or tool results to a port saved by an earlier launch.
fn live_payload(input: &serde_json::Value) -> Option<serde_json::Value> {
    let session_id = input["session_id"].as_str().filter(|s| !s.is_empty())?;
    let mut payload = json!({"session_id":session_id});
    for key in ["tool_name", "notification_type"] {
        if let Some(value) = input[key].as_str() {
            payload[key] = json!(value);
        }
    }
    if let Some(folder) = input["cwd"]
        .as_str()
        .and_then(|s| std::path::Path::new(s).file_name())
    {
        payload["cwd"] = json!(folder.to_string_lossy());
    }
    if let Some(todos) = input["tool_input"]["todos"].as_array() {
        let states: Vec<_> = todos
            .iter()
            .map(|todo| json!({"status":todo["status"].as_str()}))
            .collect();
        payload["tool_input"] = json!({"todos":states});
    }
    Some(payload)
}

fn forward_live_hook(db_path: &std::path::Path, event: &str) {
    use std::io::Write;
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let Some(parent) = db_path.parent() else {
        return;
    };
    let port_file = parent.join("live.port");
    let Ok(port_str) = std::fs::read_to_string(&port_file) else {
        return;
    };
    let Ok(port) = port_str.trim().parse::<u16>() else {
        return;
    };

    let Ok(input) = serde_json::from_reader(std::io::stdin().lock().take(4 * 1024 * 1024)) else {
        eprintln!("Trace Valley: unreadable live hook input");
        return;
    };
    let Some(payload) = live_payload(&input) else {
        eprintln!("Trace Valley: missing hook session id");
        return;
    };
    let body = json!({"event":event, "payload":payload}).to_string();

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let req = format!(
        "POST /api/live/event HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        port,
        body.len()
    );
    if let Err(e) = stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.write_all(body.as_bytes()))
    {
        eprintln!("Trace Valley: live event could not be sent: {e}");
        return;
    }
    let mut drain = [0u8; 256];
    let _ = stream.read(&mut drain);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_forwarder_drops_dialogue_and_commands() {
        let payload = live_payload(&json!({
            "session_id":"abc", "cwd":"/work/field", "tool_name":"TodoWrite",
            "message":"private","prompt":"private","tool_response":"private",
            "tool_input":{"command":"private","todos":[{"content":"private","status":"completed"}]}
        }))
        .unwrap();
        assert_eq!(
            payload,
            json!({
                "session_id":"abc","cwd":"field","tool_name":"TodoWrite",
                "tool_input":{"todos":[{"status":"completed"}]}
            })
        );
        assert!(live_payload(&json!({})).is_none());
    }

    #[test]
    fn claude_hook_output_nests_additional_context_under_hook_specific_output() {
        let shadow = build_hook_output("claude-code", RecallMode::Shadow, "rule", true);
        assert_eq!(shadow, json!({}));

        let active = build_hook_output("claude-code", RecallMode::On, "rule body", true);
        assert!(active.get("additionalContext").is_none());
        assert_eq!(
            active["hookSpecificOutput"]["hookEventName"].as_str(),
            Some("UserPromptSubmit")
        );
        let ctx = active["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(ctx.contains("rule body"));
        assert!(ctx.contains("<trace-valley-recall>"));
    }

    #[test]
    fn hook_stdin_parses_claude_code_payload() {
        let (p, sid) = parse_hook_stdin(r#"{"prompt":"fix sqlite lock","session_id":"abc-123"}"#);
        assert_eq!(p, "fix sqlite lock");
        assert_eq!(sid.as_deref(), Some("abc-123"));
    }
}
