use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_ingest::{run_incremental_ingest, IngestConfig};
use core_miner::{
    detect_providers, generate_catchup_brief, judge_sessions, organize_semantic_task_cards,
    package_task_skill, CatchupCandidate, ProviderKind,
};
use core_model::{
    new_id, now_ms, redact_text, PlaybookBody, PlaybookCard, PlaybookEvidence, PlaybookStatus,
    RecallMode, RecallOutcome, RecallVerdict,
};
use core_store::recall::estimate_tokens;
use core_store::tasks::DEFAULT_WINDOW_DAYS;
use core_store::{read_raw_payload, GateConfig, RecallQuery, ReviewAction, Store, StoreError};
use serde::Deserialize;
use serde_json::json;

use crate::deploy::{
    detect_deployment_status, install_skill_to_dir, recall_cli_command_path, reject_if_symlink,
    remove_claude_hook_json, remove_claude_live_hooks_json, remove_managed_block,
    resolve_deploy_target_path, resolve_skill_roots, simple_unified_diff, upsert_claude_hook_json,
    upsert_claude_live_hooks_json, upsert_managed_block,
};
use crate::http::{check_loopback_headers, parse_window_days, HttpRequest, HttpResponse};
use crate::live::{LiveHookEventInput, LiveStatus};
use crate::{AppState, CachedCatchup};

const EMBED_INDEX: &str = include_str!("../../../apps/desktop/ui/index.html");
const EMBED_LIVE_HUD: &str = include_str!("../../../apps/desktop/ui/live-hud.html");
const EMBED_CSS: &str = include_str!("../../../apps/desktop/ui/style.css");
const EMBED_LOGIC: &str = include_str!("../../../apps/desktop/ui/logic.js");
const EMBED_JS: &str = include_str!("../../../apps/desktop/ui/app.js");

fn load_asset(state: &AppState, name: &str, embedded: &'static str) -> String {
    if let Some(dir) = &state.ui_dir {
        if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
            return text;
        }
    }
    embedded.to_string()
}

fn resolve_home_dir() -> Result<PathBuf, HttpResponse> {
    match std::env::var("HOME") {
        Ok(h) if !h.trim().is_empty() => Ok(PathBuf::from(h)),
        _ => Err(HttpResponse::err(500, "无法解析本机 HOME 目录")),
    }
}

fn default_provider_str() -> String {
    "offline".into()
}

fn default_window_opt() -> i64 {
    DEFAULT_WINDOW_DAYS
}

fn default_install_agent() -> String {
    "codex".into()
}

fn default_install_scope() -> String {
    "global".into()
}

fn default_hook_mode() -> String {
    "shadow".into()
}

#[derive(Deserialize)]
struct ReviewBody {
    card_id: String,
    action: String,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
struct RecallBody {
    query: String,
    #[serde(default)]
    strict: bool,
    #[serde(default)]
    collections: Vec<String>,
    #[serde(default)]
    log_mode: String,
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Deserialize)]
struct RedactBody {
    text: String,
}

#[derive(Deserialize)]
struct EvidenceItemInput {
    session_id: String,
    #[serde(default)]
    event_id: Option<String>,
    #[serde(default)]
    event_seq: Option<i64>,
    #[serde(default)]
    quote_excerpt: String,
    #[serde(default)]
    quote: String,
}

#[derive(Deserialize)]
struct SavePlaybookBody {
    title: String,
    when_to_use: String,
    do_this: String,
    avoid: String,
    dont_use_when: String,
    #[serde(default)]
    workstream: Option<String>,
    #[serde(default)]
    evidence: Vec<EvidenceItemInput>,
}

/// `POST /api/board/task`: a field left out keeps its answer, `""` clears it.
#[derive(Deserialize)]
struct BoardTaskBody {
    task_id: String,
    stage: Option<String>,
    posture: Option<String>,
    energy: Option<String>,
    ack_sig: Option<String>,
}

/// The `meta` key holding 设置 › AI 订阅's pick, a `ProviderKind` in its snake_case form.
const AI_PROVIDER_META: &str = "ai_provider";

#[derive(Deserialize)]
struct SettingsBody {
    ai_provider: String,
}

#[derive(Deserialize)]
struct ProviderTestBody {
    provider: String,
}

#[derive(Deserialize)]
struct FarmJudgeBody {
    provider: String,
    session_ids: Vec<String>,
}

#[derive(Deserialize, Default)]
struct CatchupBody {
    #[serde(default)]
    away_minutes: u32,
    #[serde(default)]
    force: bool,
    #[serde(default)]
    provider: Option<String>,
}

#[derive(Deserialize)]
struct SessionVerdictBody {
    session_id: String,
    label: String, // "smooth" | "recovered" | "ongoing" | "failed" | "unknown"
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
struct PackageSkillBody {
    task_id: String,
    #[serde(default)]
    card_ids: Vec<String>,
    #[serde(default = "default_window_opt")]
    window_days: i64,
    #[serde(default = "default_provider_str")]
    provider: String,
}

#[derive(Deserialize)]
struct InstallSkillBody {
    skill_name: String,
    skill_markdown: String,
    #[serde(default = "default_install_agent")]
    agent: String, // "claude-code" | "codex" | "both"
    #[serde(default = "default_install_scope")]
    scope: String, // "project" | "global"
    #[serde(default)]
    project_dir: Option<String>,
}

#[derive(Deserialize)]
struct OrganizeTasksBody {
    #[serde(default = "default_provider_str")]
    provider: String,
    #[serde(default = "default_window_opt")]
    window_days: i64,
}

#[derive(Deserialize)]
struct DeployBody {
    target: String, // "claude_md" | "agents_md" | "claude_hook" | "claude_live_hook"
    #[serde(default = "default_install_scope")]
    scope: String, // "project" | "global"
    #[serde(default)]
    project_dir: Option<String>,
    #[serde(default = "default_hook_mode")]
    mode: String, // "shadow" | "on"
    #[serde(default)]
    profile_markdown: Option<String>,
}

type DeployPreviewTuple = (PathBuf, String, String, bool, usize, String);

fn prepare_deploy_content(
    state: &AppState,
    home: &Path,
    body: &DeployBody,
) -> Result<DeployPreviewTuple, (u16, String)> {
    let target_path =
        resolve_deploy_target_path(home, &body.target, &body.scope, body.project_dir.as_deref())?;
    reject_if_symlink(&target_path)?;
    let existing = match std::fs::read_to_string(&target_path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err((500, format!("无法读取现有配置，未做更改。{err}"))),
    };

    if body.target == "claude_hook" {
        let mode = if body.mode.eq_ignore_ascii_case("on") {
            "on".to_string()
        } else {
            "shadow".to_string()
        };
        let bin = recall_cli_command_path();
        let db = state.db_path.to_string_lossy();
        let cmd = format!("\"{}\" hook --mode {} --db \"{}\"", bin, mode, db);
        let (after, has_managed) = upsert_claude_hook_json(&existing, &cmd)?;
        Ok((target_path, existing, after, has_managed, 0, mode))
    } else if body.target == "claude_live_hook" {
        if body.mode == "remove" {
            let (after, managed) = remove_claude_live_hooks_json(&existing)?;
            return Ok((target_path, existing, after, managed, 0, body.mode.clone()));
        }
        let bin = recall_cli_command_path();
        let db = state.db_path.to_string_lossy();
        let (after, has_managed) = upsert_claude_live_hooks_json(&existing, &bin, &db)?;
        Ok((target_path, existing, after, has_managed, 0, "live".into()))
    } else {
        let inner = if let Some(custom) = body
            .profile_markdown
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            redact_text(custom).redacted
        } else {
            let store = Store::open(&state.db_path).map_err(|e| (500, e.to_string()))?;
            let dep = detect_deployment_status(home, body.project_dir.as_deref());
            let mem = store
                .memory_overview(DEFAULT_WINDOW_DAYS, dep)
                .map_err(|e| (500, e.to_string()))?;
            mem.profile.markdown
        };
        let tok_est = estimate_tokens(&inner);
        if tok_est > 320 {
            return Err((
                400,
                format!(
                    "常驻画像为 {} token，超过 300 token 上限，请精简后再写入",
                    tok_est
                ),
            ));
        }
        let (after, has_managed) = upsert_managed_block(&existing, &inner);
        Ok((
            target_path,
            existing,
            after,
            has_managed,
            tok_est,
            "managed".into(),
        ))
    }
}

pub(crate) async fn route(state: Arc<AppState>, req: HttpRequest, port: u16) -> HttpResponse {
    if !check_loopback_headers(&req, port) {
        return HttpResponse::err(403, "仅允许本机环回访问。");
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => HttpResponse::text(
            200,
            "text/html; charset=utf-8",
            load_asset(&state, "index.html", EMBED_INDEX),
        ),
        ("GET", "/live-hud.html") => HttpResponse::text(
            200,
            "text/html; charset=utf-8",
            load_asset(&state, "live-hud.html", EMBED_LIVE_HUD),
        ),
        ("GET", "/style.css") => HttpResponse::text(
            200,
            "text/css; charset=utf-8",
            load_asset(&state, "style.css", EMBED_CSS),
        ),
        ("GET", "/logic.js") => HttpResponse::text(
            200,
            "application/javascript; charset=utf-8",
            load_asset(&state, "logic.js", EMBED_LOGIC),
        ),
        ("GET", "/app.js") => HttpResponse::text(
            200,
            "text/javascript; charset=utf-8",
            load_asset(&state, "app.js", EMBED_JS),
        ),
        ("GET", "/api/health") => HttpResponse::json(
            200,
            &json!({ "service": "trace-valley-v2-rust", "ok": true }),
        ),
        ("GET", "/api/providers") => {
            HttpResponse::json(200, &json!({ "providers": detect_providers() }))
        }
        // 设置 › AI 订阅: the one AI every analysis uses. It lives in `meta`, not the page's localStorage, because
        // the app serves on a new port each launch and the page's storage goes with the old origin.
        ("GET", "/api/settings") => {
            match Store::open(&state.db_path).and_then(|s| s.get_meta(AI_PROVIDER_META)) {
                Ok(ai) => HttpResponse::json(200, &json!({ "ai_provider": ai })),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/settings") => {
            let Ok(body) = serde_json::from_slice::<SettingsBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let Some(ai) = ProviderKind::parse(&body.ai_provider)
                .and_then(|k| serde_json::to_value(k).ok())
                .and_then(|v| v.as_str().map(str::to_string))
            else {
                return HttpResponse::err(400, "不认识这个 AI");
            };
            let _guard = state.write_lock.lock().await;
            match Store::open(&state.db_path).and_then(|mut s| s.set_meta(AI_PROVIDER_META, &ai)) {
                Ok(()) => HttpResponse::json(200, &json!({ "ai_provider": ai })),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        // 试一下: one tiny request through that AI, so 设置 can say whether it answers (it spends a little quota).
        // A failed call is still a 200: the answer to "does it work" is no, with the reason.
        ("POST", "/api/providers/test") => {
            let Ok(body) = serde_json::from_slice::<ProviderTestBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let Some(kind) = ProviderKind::parse(&body.provider)
                .filter(|k| *k != ProviderKind::OfflineHeuristic)
            else {
                return HttpResponse::err(400, "离线规则不调用 AI，不用试");
            };
            // Codex answers only through an output schema (without one it gets the miner's), so ask for {reply}.
            let schema = json!({
                "type": "object",
                "properties": { "reply": { "type": "string" } },
                "required": ["reply"],
                "additionalProperties": false
            });
            let started = std::time::Instant::now();
            let res = core_miner::provider::invoke_text_model_with_schema(
                Some(kind),
                "只回复一个字：好",
                Some(schema),
            )
            .await;
            let elapsed_ms = started.elapsed().as_millis() as u64;
            match res {
                Ok((raw, _)) => {
                    let reply = serde_json::from_str::<serde_json::Value>(raw.trim())
                        .ok()
                        .and_then(|v| v.get("reply")?.as_str().map(str::to_string))
                        .unwrap_or(raw);
                    let reply: String = reply.trim().chars().take(40).collect();
                    HttpResponse::json(
                        200,
                        &json!({ "ok": true, "reply": reply, "elapsed_ms": elapsed_ms }),
                    )
                }
                Err(e) => HttpResponse::json(
                    200,
                    &json!({ "ok": false, "error": e.to_string(), "elapsed_ms": elapsed_ms }),
                ),
            }
        }
        ("GET", "/api/overview") => {
            match Store::open(&state.db_path).and_then(|s| s.overview_stats()) {
                Ok(stats) => HttpResponse::json(200, &stats),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/today") => {
            let window = parse_window_days(&req.query);
            match Store::open(&state.db_path).and_then(|s| s.today_summary(window)) {
                Ok(today) => HttpResponse::json(200, &today),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/farm") => match Store::open(&state.db_path).and_then(|s| s.farm_board()) {
            Ok(farm) => HttpResponse::json(200, &farm),
            Err(e) => HttpResponse::err(500, e.to_string()),
        },
        ("GET", "/api/board") => match Store::open(&state.db_path).and_then(|s| s.task_board()) {
            Ok(board) => HttpResponse::json(200, &board),
            Err(e) => HttpResponse::err(500, e.to_string()),
        },
        ("POST", "/api/board/task") => {
            let Ok(b) = serde_json::from_slice::<BoardTaskBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let _guard = state.write_lock.lock().await;
            match Store::open(&state.db_path).and_then(|s| {
                s.set_task_settings(
                    &b.task_id,
                    b.stage.as_deref(),
                    b.posture.as_deref(),
                    b.energy.as_deref(),
                    b.ack_sig.as_deref(),
                )
            }) {
                Ok(saved) => HttpResponse::json(200, &saved),
                Err(e @ StoreError::Invalid(_)) => HttpResponse::err(400, e.to_string()),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/memory/overview") => {
            let window = parse_window_days(&req.query);
            let home = std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("/tmp"));
            let proj = req.query.get("project_dir").map(|s| s.as_str());
            let dep = detect_deployment_status(&home, proj);
            match Store::open(&state.db_path).and_then(|s| s.memory_overview(window, dep)) {
                Ok(mem) => HttpResponse::json(200, &mem),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/home") => {
            let wiki_dir = state
                .db_path
                .parent()
                .map(|p| p.join("wiki"))
                .unwrap_or_else(|| PathBuf::from("/tmp/trace-valley-wiki"));
            match Store::open(&state.db_path).and_then(|s| s.home_atlas(&wiki_dir)) {
                Ok(atlas) => HttpResponse::json(200, &atlas),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/tasks") => {
            let role = req
                .query
                .get("role")
                .map(|s| s.as_str())
                .filter(|s| !s.is_empty());
            let window = parse_window_days(&req.query);
            let limit = req
                .query
                .get("limit")
                .and_then(|v| v.parse().ok())
                .unwrap_or(80);
            let req_mode = req
                .query
                .get("mode")
                .map(|s| s.as_str())
                .unwrap_or("folder");
            let res = Store::open(&state.db_path).and_then(|s| {
                let (ai_count, ai_updated_ms, ai_provider) = s.ai_task_cards_meta()?;
                let effective_mode = match req_mode {
                    "ai" => "ai",
                    "auto" if ai_count > 0 => "ai",
                    _ => "folder",
                };
                let tasks = if effective_mode == "ai" {
                    s.list_ai_task_groups_windowed(role, window, limit)?
                } else {
                    s.list_task_groups_windowed(role, window, limit)?
                };
                Ok((tasks, effective_mode, ai_count, ai_updated_ms, ai_provider))
            });
            match res {
                Ok((tasks, mode, ai_cards_count, ai_cards_updated_at_ms, ai_cards_provider)) => {
                    HttpResponse::json(
                        200,
                        &json!({
                            "window_days": window,
                            "mode": mode,
                            "tasks": tasks,
                            "ai_cards_count": ai_cards_count,
                            "ai_cards_updated_at_ms": ai_cards_updated_at_ms,
                            "ai_cards_provider": ai_cards_provider,
                        }),
                    )
                }
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/tasks/organize") => {
            let body: OrganizeTasksBody =
                serde_json::from_slice(&req.body).unwrap_or(OrganizeTasksBody {
                    provider: "offline".into(),
                    window_days: DEFAULT_WINDOW_DAYS,
                });
            let pref = ProviderKind::parse(&body.provider);
            let _guard = state.write_lock.lock().await;
            match organize_semantic_task_cards(&state.db_path, pref, body.window_days).await {
                Ok(rep) => HttpResponse::json(200, &rep),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/task") => {
            let Some(tid) = req.query.get("id") else {
                return HttpResponse::err(400, "缺少 task id");
            };
            let window = parse_window_days(&req.query);
            match Store::open(&state.db_path).and_then(|s| s.task_report(tid, window)) {
                Ok(Some(detail)) => HttpResponse::json(200, &detail),
                Ok(None) => HttpResponse::err(404, "当前时间窗内找不到该任务分组"),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/today/review") => {
            let bad = req
                .query
                .get("bad")
                .map(|s| s.as_str())
                .filter(|s| !s.is_empty());
            let good = req
                .query
                .get("good")
                .map(|s| s.as_str())
                .filter(|s| !s.is_empty());
            let task_id = req
                .query
                .get("task_id")
                .map(|s| s.as_str())
                .filter(|s| !s.is_empty());
            let window = req
                .query
                .get("window_days")
                .or_else(|| req.query.get("days"))
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(7);
            let res = Store::open(&state.db_path).and_then(|s| match (bad, good, task_id) {
                (Some(b), Some(g), _) => s.build_contrast_review_for_ids(b, g, None),
                (_, _, Some(tid)) => Ok(s.task_report(tid, window)?.and_then(|d| d.contrast_pair)),
                _ => Ok(s.today_summary(window)?.featured_contrast),
            });
            match res {
                Ok(pair) => HttpResponse::json(200, &json!({ "contrast": pair })),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        // Return-to-work catch-up brief (`回来接着干`): combines live sessions, recent traces,
        // and active Playbooks so you recover context in 5 seconds after stepping away.
        ("POST", "/api/catchup") => {
            let body: CatchupBody = serde_json::from_slice(&req.body).unwrap_or_default();
            let preferred = body
                .provider
                .as_deref()
                .and_then(ProviderKind::parse)
                .or_else(|| {
                    Store::open(&state.db_path)
                        .ok()
                        .and_then(|s| s.get_meta(AI_PROVIDER_META).ok().flatten())
                        .and_then(|v| ProviderKind::parse(&v))
                });
            let pref_key = preferred
                .and_then(|k| serde_json::to_value(k).ok())
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_else(|| "auto".into());

            // Never block the catch-up response behind a full-disk ingest lock; kick off a background refresh if idle.
            if body.force || body.away_minutes > 0 {
                let bg = Arc::clone(&state);
                tokio::spawn(async move {
                    if let Ok(_guard) = bg.write_lock.try_lock() {
                        let db_path = bg.db_path.clone();
                        let _ = tokio::task::spawn_blocking(move || {
                            if let Ok(mut store) = Store::open(&db_path) {
                                let _ = run_incremental_ingest(
                                    &mut store,
                                    &IngestConfig::default_macos(),
                                );
                            }
                        })
                        .await;
                    }
                });
            }

            let snap = state.live.snapshot();
            let candidates: Vec<CatchupCandidate> = snap
                .sessions
                .into_iter()
                .map(|s| {
                    let st_str = match s.status {
                        LiveStatus::NeedsInput => "needs_input",
                        LiveStatus::Working => "working",
                        LiveStatus::Done => "done",
                        LiveStatus::Idle => "idle",
                    };
                    CatchupCandidate {
                        session_id: s.session_id,
                        agent_id: s.agent_id,
                        agent_label: s.agent_label,
                        project_name: s.project_name,
                        directory: s.directory,
                        live_status: Some(st_str.into()),
                        live_summary: s.summary,
                        live_detail: s.detail,
                        recent_actions: s.recent_actions,
                        edited_files: s.edited_files,
                        todo_done: s.todo_done,
                        todo_total: s.todo_total,
                        todo_step: s.todo_step,
                        updated_at_ms: s.updated_at_ms,
                        unread: s.unread,
                    }
                })
                .collect();

            let db_latest = Store::open(&state.db_path)
                .ok()
                .and_then(|s| {
                    s.list_sessions(&core_store::SessionFilter {
                        agent_id: None,
                        bucket: None,
                        cluster_id: None,
                        include_subagents: false,
                        since_ms: None,
                        query: None,
                        limit: 4,
                    })
                    .ok()
                })
                .unwrap_or_default();
            let mut fp = String::new();
            for c in candidates.iter().take(6) {
                fp.push_str(&format!(
                    "L:{}:{}:{}|",
                    c.session_id,
                    c.live_status.as_deref().unwrap_or(""),
                    c.updated_at_ms
                ));
            }
            for s in db_latest.iter().take(4) {
                fp.push_str(&format!(
                    "D:{}:{}:{}|",
                    s.session_id, s.ended_at_ms, s.event_count
                ));
            }

            let now = now_ms();
            if !body.force {
                let cache = state.catchup_cache.lock().await;
                if let Some(hit) = cache.as_ref() {
                    if hit.fingerprint == fp
                        && hit.provider == pref_key
                        && now - hit.generated_at_ms < 5 * 60_000
                    {
                        let mut brief = hit.brief.clone();
                        if body.away_minutes > 0 {
                            brief.away_minutes = body.away_minutes;
                        }
                        return HttpResponse::json(200, &json!({ "brief": brief, "cached": true }));
                    }
                }
            }

            let started = std::time::Instant::now();
            match generate_catchup_brief(&state.db_path, &candidates, body.away_minutes, preferred)
                .await
            {
                Ok(brief) => {
                    let mut cache = state.catchup_cache.lock().await;
                    *cache = Some(CachedCatchup {
                        fingerprint: fp,
                        provider: pref_key,
                        generated_at_ms: now_ms(),
                        brief: brief.clone(),
                    });
                    HttpResponse::json(
                        200,
                        &json!({
                            "brief": brief,
                            "cached": false,
                            "elapsed_ms": started.elapsed().as_millis() as u64,
                        }),
                    )
                }
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        // The farm's AI judge: a fast model calls each session 成了 / 还在做 / 翻车 / 说不准. The model runs
        // outside the write lock; only saving the calls takes it. Your own calls are never overwritten.
        ("POST", "/api/farm/judge") => {
            let Ok(body) = serde_json::from_slice::<FarmJudgeBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let Some(kind) = ProviderKind::parse(&body.provider)
                .filter(|k| *k != ProviderKind::OfflineHeuristic)
            else {
                return HttpResponse::err(
                    400,
                    "离线规则不会读会话，在 设置 › AI 订阅 换成一个 AI 再试",
                );
            };
            let started = std::time::Instant::now();
            let run = match judge_sessions(&state.db_path, &body.session_ids, kind).await {
                Ok(run) => run,
                Err(e) => return HttpResponse::err(502, e.to_string()),
            };
            let _guard = state.write_lock.lock().await;
            match Store::open(&state.db_path)
                .and_then(|mut s| s.save_ai_verdicts(&run.verdicts, &run.model))
            {
                Ok(_) => HttpResponse::json(
                    200,
                    &json!({
                        "verdicts": run.verdicts,
                        "model": run.model,
                        "errors": run.errors,
                        "elapsed_ms": started.elapsed().as_millis() as u64,
                    }),
                ),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/session/verdict") => {
            let Ok(body) = serde_json::from_slice::<SessionVerdictBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let valid_label = matches!(
                body.label.as_str(),
                "smooth" | "recovered" | "ongoing" | "failed" | "unknown"
            );
            if body.session_id.trim().is_empty() || !valid_label {
                return HttpResponse::err(
                    400,
                    "无效参数：label 必须为 smooth | recovered | ongoing | failed | unknown",
                );
            }
            let _guard = state.write_lock.lock().await;
            match Store::open(&state.db_path).and_then(|mut s| {
                s.set_human_verdict(&body.session_id, &body.label, body.note.as_deref())
            }) {
                Ok(updated) => HttpResponse::json(
                    200,
                    &json!({
                        "ok": true,
                        "session_id": updated.session_id,
                        "verdict_label": updated.verdict_label,
                        "verdict_source": updated.verdict_source,
                        "verdict_confidence": updated.verdict_confidence
                    }),
                ),
                Err(e) => HttpResponse::err(400, e.to_string()),
            }
        }
        ("POST", "/api/wiki/export") => {
            let wiki_dir = state
                .db_path
                .parent()
                .map(|p| p.join("wiki"))
                .unwrap_or_else(|| PathBuf::from("/tmp/trace-valley-wiki"));
            match Store::open(&state.db_path).and_then(|s| s.export_markdown_wiki(&wiki_dir)) {
                Ok(rep) => HttpResponse::json(200, &rep),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/session") => {
            let Some(sid) = req.query.get("id") else {
                return HttpResponse::err(400, "缺少 session id");
            };
            let prefix = req.query.get("prefix").map(|s| s.as_str());
            let limit = req
                .query
                .get("limit")
                .and_then(|v| v.parse().ok())
                .unwrap_or(250);
            let offset = req
                .query
                .get("offset")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            match Store::open(&state.db_path).and_then(|s| {
                let sess = s.get_session(sid)?;
                let evs = s.get_session_events(sid, prefix, limit, offset)?;
                Ok((sess, evs))
            }) {
                Ok((sess, evs)) => {
                    HttpResponse::json(200, &json!({ "session": sess, "events": evs }))
                }
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        // One session's rhythm strip, the lines where it turned (开场 / 纠偏 / 打断 / 插话 / 收口) and the
        // files its Agent wrote: what helps you recall it before you judge it, or when you water it.
        ("GET", "/api/session/strip") => {
            let Some(sid) = req.query.get("id") else {
                return HttpResponse::err(400, "缺少 session id");
            };
            match Store::open(&state.db_path).and_then(|s| match s.get_session(sid)? {
                Some(sess) => Ok(Some((
                    s.build_session_strip(&sess, "", "")?,
                    s.session_written_files(sid, 6)?,
                ))),
                None => Ok(None),
            }) {
                Ok(Some((strip, files))) => {
                    HttpResponse::json(200, &json!({ "strip": strip, "files": files }))
                }
                Ok(None) => HttpResponse::err(404, "找不到这个会话"),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        // The session drawer: a row per line you said with what the Agent did until the next one, built from
        // the whole session; `focus` (an event id) finds the row a jump lands on.
        ("GET", "/api/session/trace") => {
            let Some(sid) = req.query.get("id") else {
                return HttpResponse::err(400, "缺少 session id");
            };
            let focus = req.query.get("focus").map(|f| f.as_str());
            match Store::open(&state.db_path).and_then(|s| match s.get_session(sid)? {
                Some(sess) => Ok(Some((
                    s.build_session_trace(&sess, focus)?,
                    s.session_written_files(sid, 8)?,
                    sess,
                ))),
                None => Ok(None),
            }) {
                Ok(Some((trace, files, session))) => HttpResponse::json(
                    200,
                    &json!({ "session": session, "trace": trace, "files": files }),
                ),
                Ok(None) => HttpResponse::err(404, "找不到这个会话"),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/event/raw") => {
            let Some(eid) = req.query.get("id") else {
                return HttpResponse::err(400, "缺少 event id");
            };
            match Store::open(&state.db_path).and_then(|s| s.get_event(eid)) {
                Ok(Some(ev)) => match read_raw_payload(&ev.pointer) {
                    Ok(raw) => HttpResponse::json(200, &json!({ "event_id": eid, "raw": raw })),
                    Err(e) => HttpResponse::err(404, e.to_string()),
                },
                Ok(None) => HttpResponse::err(404, "找不到该事件"),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("GET", "/api/playbooks") => {
            let cols: Vec<String> = req
                .query
                .get("collections")
                .map(|s| {
                    s.split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect()
                })
                .unwrap_or_else(|| vec!["local".to_string()]);
            match Store::open(&state.db_path).and_then(|s| {
                let cards = s.list_playbooks(&cols, None, 120)?;
                let mut bundled = Vec::with_capacity(cards.len());
                for c in cards {
                    let ev = s.get_playbook_evidence(&c.card_id)?;
                    bundled.push(json!({ "card": c, "evidence": ev }));
                }
                Ok(bundled)
            }) {
                Ok(bundled) => HttpResponse::json(200, &json!({ "cards": bundled })),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/ingest") => {
            let _guard = state.write_lock.lock().await;
            let db_path = state.db_path.clone();
            let res = tokio::task::spawn_blocking(move || {
                let started = now_ms();
                let mut store = Store::open(&db_path)?;
                let cfg = IngestConfig::default_macos();
                match run_incremental_ingest(&mut store, &cfg) {
                    Ok(rep) => {
                        let mut err_parts: Vec<String> = Vec::new();
                        if let Err(e) = store.reclassify_with_saved_taxonomy() {
                            err_parts.push(format!("领域重算失败: {}", e));
                        }
                        if let Err(e) = store.reconcile_recall_outcomes() {
                            err_parts.push(format!("记忆对账失败: {}", e));
                        }
                        let err_msg = if err_parts.is_empty() {
                            None
                        } else {
                            Some(err_parts.join("；"))
                        };
                        let _ = store.record_numbers_refresh(
                            "click",
                            started,
                            now_ms(),
                            err_msg.as_deref(),
                        );
                        Ok::<_, core_store::StoreError>(rep)
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let _ =
                            store.record_numbers_refresh("click", started, now_ms(), Some(&msg));
                        Err(core_store::StoreError::NotFound(msg))
                    }
                }
            })
            .await;
            match res {
                Ok(Ok(report)) => HttpResponse::json(200, &report),
                Ok(Err(e)) => HttpResponse::err(500, e.to_string()),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/playbooks/review") => {
            let Ok(body) = serde_json::from_slice::<ReviewBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let act = match body.action.as_str() {
                "confirm" | "y" => ReviewAction::Confirm,
                "archive" | "n" => ReviewAction::Archive,
                "prove" | "p" => ReviewAction::Prove,
                _ => return HttpResponse::err(400, "无效的 review action"),
            };
            let _guard = state.write_lock.lock().await;
            match Store::open(&state.db_path)
                .and_then(|mut s| s.review_playbook(&body.card_id, act, body.note.as_deref()))
            {
                Ok(card) => HttpResponse::json(200, &card),
                Err(e) => HttpResponse::err(400, e.to_string()),
            }
        }
        ("POST", "/api/recall") => {
            let Ok(body) = serde_json::from_slice::<RecallBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let cols = if body.collections.is_empty() {
                vec!["local".to_string()]
            } else {
                body.collections
            };
            let q = RecallQuery {
                text: body.query.clone(),
                collections: cols,
                limit_playbooks: if body.strict { 2 } else { 6 },
                limit_sessions: 6,
                gate: if body.strict {
                    GateConfig::strict_error_trigger()
                } else {
                    GateConfig::interactive_search()
                },
                include_below_gate: !body.strict,
            };
            match Store::open(&state.db_path) {
                Ok(mut store) => match store.recall(&q) {
                    Ok(res) => {
                        let maybe_mode = match body.log_mode.as_str() {
                            "manual" => Some(RecallMode::ManualCopy),
                            "shadow" => Some(RecallMode::Shadow),
                            "on" => Some(RecallMode::On),
                            _ => None,
                        };
                        if let Some(mode) = maybe_mode {
                            for hit in res
                                .playbooks
                                .iter()
                                .filter(|h| !h.gate.not_when_vetoed)
                                .take(2)
                            {
                                if hit.gate.passed || mode == RecallMode::ManualCopy {
                                    let _ = store.record_recall_outcome(&RecallOutcome {
                                        id: new_id(),
                                        card_id: hit.card.card_id.clone(),
                                        mode,
                                        query_text: body.query.clone(),
                                        matched_score: hit.score,
                                        follow_up_session_id: body.session_id.clone(),
                                        outcome: RecallVerdict::Unknown,
                                        created_at_ms: now_ms(),
                                    });
                                }
                            }
                        }
                        HttpResponse::json(200, &res)
                    }
                    Err(e) => HttpResponse::err(500, e.to_string()),
                },
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/playbooks/save") => {
            let Ok(body) = serde_json::from_slice::<SavePlaybookBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let clean_ev: Vec<EvidenceItemInput> = body
                .evidence
                .into_iter()
                .filter(|e| !e.session_id.trim().is_empty())
                .collect();
            if clean_ev.is_empty() {
                return HttpResponse::err(
                    400,
                    "候选卡必须附带至少 1 条真实会话证据（session_id + quote），拒绝无证据空卡",
                );
            }
            let _guard = state.write_lock.lock().await;
            let pb_body = PlaybookBody {
                title: redact_text(&body.title).redacted,
                when_to_use: redact_text(&body.when_to_use).redacted,
                do_this: redact_text(&body.do_this).redacted,
                avoid: redact_text(&body.avoid).redacted,
                dont_use_when: redact_text(&body.dont_use_when).redacted,
            };
            if pb_body.title.trim().is_empty() || pb_body.do_this.trim().is_empty() {
                return HttpResponse::err(400, "卡片标题与做法不能为空");
            }

            // Always enter as `Candidate` (NEVER auto-confirmed) and deduplicate by `content_hash`
            let mut card = PlaybookCard::new_local_candidate(pb_body, body.workstream);
            card.status = PlaybookStatus::Candidate;
            card.evidence_count = clean_ev.len() as i64;

            let ev_rows: Vec<PlaybookEvidence> = clean_ev
                .into_iter()
                .map(|e| {
                    let raw_q = if !e.quote_excerpt.trim().is_empty() {
                        e.quote_excerpt
                    } else {
                        e.quote
                    };
                    PlaybookEvidence {
                        card_id: card.card_id.clone(),
                        session_id: e.session_id.trim().to_string(),
                        event_id: e.event_id,
                        event_seq: e.event_seq,
                        quote_excerpt: redact_text(&raw_q).redacted,
                    }
                })
                .collect();

            match Store::open(&state.db_path).and_then(|mut s| {
                let existed = s
                    .find_playbook_by_hash("local", &card.content_hash)?
                    .is_some();
                let final_id = s.upsert_playbook(&card, &ev_rows)?;
                let final_card = s.get_playbook(&final_id)?.unwrap_or(card);
                Ok((final_card, existed))
            }) {
                Ok((saved, deduped)) => HttpResponse::json(
                    200,
                    &json!({ "card": saved, "deduped": deduped, "xp_awarded": 0 }),
                ),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/skills/package") => {
            let Ok(body) = serde_json::from_slice::<PackageSkillBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let pref = ProviderKind::parse(&body.provider);
            match package_task_skill(
                &state.db_path,
                &body.task_id,
                &body.card_ids,
                body.window_days,
                pref,
            )
            .await
            {
                Ok(pkg) => HttpResponse::json(200, &pkg),
                Err(e) => HttpResponse::err(500, e.to_string()),
            }
        }
        ("POST", "/api/skills/install") => {
            let Ok(body) = serde_json::from_slice::<InstallSkillBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let home = match resolve_home_dir() {
                Ok(h) => h,
                Err(resp) => return resp,
            };
            let roots = match resolve_skill_roots(
                &home,
                &body.agent,
                &body.scope,
                body.project_dir.as_deref(),
            ) {
                Ok(r) => r,
                Err((status, msg)) => return HttpResponse::err(status, msg),
            };
            let _guard = state.write_lock.lock().await;
            let mut written_paths = Vec::with_capacity(roots.len());
            let mut written_bytes = 0usize;
            for root in roots {
                match install_skill_to_dir(&root, &body.skill_name, &body.skill_markdown) {
                    Ok((path, bytes)) => {
                        written_paths.push(path.to_string_lossy().into_owned());
                        written_bytes = bytes;
                    }
                    Err((status, msg)) => return HttpResponse::err(status, msg),
                }
            }
            let primary = written_paths.first().cloned().unwrap_or_default();
            HttpResponse::json(
                200,
                &json!({
                    "ok": true,
                    "skill_name": body.skill_name,
                    "path": primary,
                    "paths": written_paths,
                    "bytes": written_bytes,
                    "agent": body.agent,
                    "scope": body.scope
                }),
            )
        }
        ("POST", "/api/deploy/preview") => {
            let Ok(body) = serde_json::from_slice::<DeployBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let home = match resolve_home_dir() {
                Ok(h) => h,
                Err(resp) => return resp,
            };
            match prepare_deploy_content(&state, &home, &body) {
                Ok((target_path, existing, after, has_managed, tok_est, mode)) => {
                    let label = target_path.to_string_lossy().into_owned();
                    let diff = simple_unified_diff(&label, &existing, &after);
                    HttpResponse::json(
                        200,
                        &json!({
                            "target": body.target,
                            "path": label,
                            "exists": target_path.exists(),
                            "has_managed": has_managed,
                            "token_estimate": tok_est,
                            "diff": diff,
                            "after_preview": after,
                            "mode": mode
                        }),
                    )
                }
                Err((status, msg)) => HttpResponse::err(status, msg),
            }
        }
        ("POST", "/api/deploy/apply") => {
            let Ok(body) = serde_json::from_slice::<DeployBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let home = match resolve_home_dir() {
                Ok(h) => h,
                Err(resp) => return resp,
            };
            let _guard = state.write_lock.lock().await;
            match prepare_deploy_content(&state, &home, &body) {
                Ok((target_path, _existing, after, _has_managed, tok_est, mode)) => {
                    if let Some(parent) = target_path.parent() {
                        if let Err(e) = std::fs::create_dir_all(parent) {
                            return HttpResponse::err(500, format!("创建目标目录失败: {}", e));
                        }
                    }
                    if let Err((st, msg)) = reject_if_symlink(&target_path) {
                        return HttpResponse::err(st, msg);
                    }
                    if let Err(e) = std::fs::write(&target_path, after.as_bytes()) {
                        return HttpResponse::err(500, format!("写入目标文件失败: {}", e));
                    }
                    HttpResponse::json(
                        200,
                        &json!({
                            "ok": true,
                            "target": body.target,
                            "path": target_path.to_string_lossy(),
                            "mode": mode,
                            "token_estimate": tok_est,
                            "bytes": after.len()
                        }),
                    )
                }
                Err((status, msg)) => HttpResponse::err(status, msg),
            }
        }
        ("POST", "/api/deploy/revert") => {
            let Ok(body) = serde_json::from_slice::<DeployBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let home = match resolve_home_dir() {
                Ok(h) => h,
                Err(resp) => return resp,
            };
            let target_path = match resolve_deploy_target_path(
                &home,
                &body.target,
                &body.scope,
                body.project_dir.as_deref(),
            ) {
                Ok(p) => p,
                Err((st, msg)) => return HttpResponse::err(st, msg),
            };
            if let Err((st, msg)) = reject_if_symlink(&target_path) {
                return HttpResponse::err(st, msg);
            }
            let _guard = state.write_lock.lock().await;
            let existing = match std::fs::read_to_string(&target_path) {
                Ok(text) => text,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    return HttpResponse::json(
                        200,
                        &json!({ "ok": true, "target": body.target, "path": target_path.to_string_lossy(), "removed": false }),
                    )
                }
                Err(err) => {
                    return HttpResponse::err(500, format!("无法读取现有配置，未做更改。{err}"))
                }
            };
            let res = if body.target == "claude_hook" {
                remove_claude_hook_json(&existing)
            } else if body.target == "claude_live_hook" {
                remove_claude_live_hooks_json(&existing)
            } else {
                Ok(remove_managed_block(&existing))
            };
            match res {
                Ok((cleaned, removed)) => {
                    if removed {
                        if let Err(e) = std::fs::write(&target_path, cleaned.as_bytes()) {
                            return HttpResponse::err(500, format!("撤销写入失败: {}", e));
                        }
                    }
                    HttpResponse::json(
                        200,
                        &json!({
                            "ok": true,
                            "target": body.target,
                            "path": target_path.to_string_lossy(),
                            "removed": removed
                        }),
                    )
                }
                Err((st, msg)) => HttpResponse::err(st, msg),
            }
        }
        ("GET", "/api/live/sessions") => {
            let snap = state.live.snapshot();
            HttpResponse::json(200, &snap)
        }
        ("POST", "/api/live/event") => {
            let Ok(body) = serde_json::from_slice::<LiveHookEventInput>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            if !crate::deploy::CLAUDE_LIVE_HOOK_EVENTS.contains(&body.event.as_str())
                || !body.payload["session_id"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 256)
            {
                return HttpResponse::err(400, "未知的会话或事件");
            }
            let snap = state.live.ingest_hook_event(body);
            HttpResponse::json(200, &snap)
        }
        ("POST", "/api/live/ack") => {
            #[derive(Deserialize)]
            struct AckBody {
                #[serde(default)]
                session_id: Option<String>,
                #[serde(default)]
                all: bool,
            }
            let Ok(body) = serde_json::from_slice::<AckBody>(&req.body) else {
                return HttpResponse::err(400, "无法识别已读请求");
            };
            if body.all
                == body
                    .session_id
                    .as_ref()
                    .is_some_and(|s| !s.trim().is_empty())
            {
                return HttpResponse::err(400, "请选择一个会话或全部标为已读");
            }
            let snap = state.live.acknowledge(body.session_id.as_deref(), body.all);
            HttpResponse::json(200, &snap)
        }
        ("POST", "/api/redact") => {
            let Ok(body) = serde_json::from_slice::<RedactBody>(&req.body) else {
                return HttpResponse::err(400, "请求 JSON 格式无效");
            };
            let diff = redact_text(&body.text);
            HttpResponse::json(200, &diff)
        }
        _ => HttpResponse::err(404, "未找到该路由"),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::deploy::{detect_hook_mode_in_json, MANAGED_END, MANAGED_START};
    use crate::streams::handle_task_review_stream;
    use tokio::sync::Mutex;

    #[test]
    fn install_skill_writes_valid_slug_and_rejects_traversal() {
        let root = std::env::temp_dir().join(format!("trace-skill-install-test-{}", new_id()));
        let md = "---\nname: demo-skill\ndescription: Clean workflow.\n---\n\n# Demo\n";

        let (written, bytes) = install_skill_to_dir(&root, "demo-skill", md).expect("install ok");
        assert_eq!(bytes, md.len());
        assert!(written.ends_with("demo-skill/SKILL.md"));
        assert_eq!(std::fs::read_to_string(&written).unwrap(), md);

        for bad_slug in [
            "",
            "../escape",
            "..\\escape",
            "a/b",
            "a\\b",
            ".hidden",
            "-leading",
            "trailing-",
            "UpperCase",
            "with space",
            "bad_underscore",
        ] {
            let err = install_skill_to_dir(&root, bad_slug, md).unwrap_err();
            assert_eq!(
                err.0, 400,
                "slug `{}` should be rejected with 400",
                bad_slug
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn managed_block_upsert_diff_and_lossless_revert() {
        let original = "# My Project\n\nExisting team notes.\n";
        let (applied, had) = upsert_managed_block(original, "## Trace Valley\n- Rule 1");
        assert!(!had);
        assert!(applied.contains("Existing team notes."));
        assert!(applied.contains(MANAGED_START));
        assert!(applied.contains("- Rule 1"));
        assert!(applied.contains(MANAGED_END));

        let diff = simple_unified_diff("CLAUDE.md", original, &applied);
        assert!(diff.contains("+ <!-- trace:managed:start -->"));
        assert!(diff.contains("+ - Rule 1"));

        let (updated, had2) = upsert_managed_block(&applied, "## Trace Valley\n- Rule 2");
        assert!(had2);
        assert!(!updated.contains("- Rule 1"));
        assert!(updated.contains("- Rule 2"));
        assert!(updated.contains("Existing team notes."));

        let (reverted, removed) = remove_managed_block(&updated);
        assert!(removed);
        assert_eq!(reverted, original);
    }

    #[test]
    fn claude_hook_upsert_and_revert_preserve_user_hooks() {
        let existing = r#"{
  "permissions": { "allow": ["Read"] },
  "hooks": {
    "UserPromptSubmit": [
      { "hooks": [{ "type": "command", "command": "echo user-hook" }] }
    ]
  }
}"#;
        let cmd_shadow = "\"/usr/local/bin/recall-cli\" hook --mode shadow --db \"/tmp/a.sqlite3\"";
        let (after_shadow, had) = upsert_claude_hook_json(existing, cmd_shadow).unwrap();
        assert!(!had);
        assert_eq!(detect_hook_mode_in_json(&after_shadow), "shadow");
        assert!(after_shadow.contains("echo user-hook"));

        let cmd_on = "\"/usr/local/bin/recall-cli\" hook --mode on --db \"/tmp/a.sqlite3\"";
        let (after_on, had2) = upsert_claude_hook_json(&after_shadow, cmd_on).unwrap();
        assert!(had2);
        assert_eq!(detect_hook_mode_in_json(&after_on), "on");
        assert!(after_on.contains("echo user-hook"));
        let parsed: serde_json::Value = serde_json::from_str(&after_on).unwrap();
        assert_eq!(
            parsed["hooks"]["UserPromptSubmit"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        let (reverted, removed) = remove_claude_hook_json(&after_on).unwrap();
        assert!(removed);
        assert_eq!(detect_hook_mode_in_json(&reverted), "off");
        assert!(reverted.contains("echo user-hook"));
        assert!(reverted.contains("permissions"));
    }

    #[tokio::test]
    async fn ai_provider_setting_round_trips_in_canonical_form_and_rejects_unknown() {
        let dir = std::env::temp_dir().join(format!("trace-settings-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("engine.sqlite3");
        let _ = Store::open(&db_path).unwrap();
        let state = Arc::new(AppState {
            db_path: db_path.clone(),
            ui_dir: None,
            write_lock: Mutex::new(()),
            live: crate::live::LiveMonitor::new(PathBuf::from("/tmp/nonexistent-tv-test")),
            catchup_cache: Mutex::new(None),
        });
        let call = |method: &str, path: &str, body: &str| {
            route(
                Arc::clone(&state),
                HttpRequest {
                    method: method.into(),
                    path: path.into(),
                    query: HashMap::new(),
                    headers: HashMap::new(),
                    body: body.as_bytes().to_vec(),
                },
                48236,
            )
        };
        let json_of =
            |r: &HttpResponse| serde_json::from_slice::<serde_json::Value>(&r.body).unwrap();

        let r0 = call("GET", "/api/settings", "").await;
        assert_eq!(r0.status, 200);
        assert!(json_of(&r0)["ai_provider"].is_null(), "nothing picked yet");

        // an alias is stored as the kind every AI call parses back
        let r1 = call("POST", "/api/settings", r#"{"ai_provider":"codex"}"#).await;
        assert_eq!(r1.status, 200);
        assert_eq!(json_of(&r1)["ai_provider"], "codex_cli");
        let saved = call("GET", "/api/settings", "").await;
        assert_eq!(json_of(&saved)["ai_provider"], "codex_cli");

        let bad = call("POST", "/api/settings", r#"{"ai_provider":"bogus"}"#).await;
        assert_eq!(bad.status, 400);
        let kept = call("GET", "/api/settings", "").await;
        assert_eq!(json_of(&kept)["ai_provider"], "codex_cli");

        // the rule engine has nothing to try, and no model is called for it
        let offline = r#"{"provider":"offline_heuristic"}"#;
        let t = call("POST", "/api/providers/test", offline).await;
        assert_eq!(t.status, 400);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn save_playbook_requires_evidence_defaults_to_candidate_and_deduplicates() {
        let dir = std::env::temp_dir().join(format!("trace-save-dedup-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("engine.sqlite3");
        let _ = Store::open(&db_path).unwrap();

        let state = Arc::new(AppState {
            db_path: db_path.clone(),
            ui_dir: None,
            write_lock: Mutex::new(()),
            live: crate::live::LiveMonitor::new(PathBuf::from("/tmp/nonexistent-tv-test")),
            catchup_cache: Mutex::new(None),
        });

        let bad_req = HttpRequest {
            method: "POST".into(),
            path: "/api/playbooks/save".into(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: br#"{"title":"t","when_to_use":"w","do_this":"d","avoid":"a","dont_use_when":"n","evidence":[]}"#.to_vec(),
        };
        assert_eq!(route(Arc::clone(&state), bad_req, 48236).await.status, 400);

        let payload = r#"{"title":"先跑只读检查","when_to_use":"改 SQLite 迁移前","do_this":"先查现有列再 ALTER","avoid":"不要盲改","dont_use_when":"纯文案","evidence":[{"session_id":"s1","quote_excerpt":"报错 no such column"}]}"#.as_bytes();
        let r1 = route(
            Arc::clone(&state),
            HttpRequest {
                method: "POST".into(),
                path: "/api/playbooks/save".into(),
                query: HashMap::new(),
                headers: HashMap::new(),
                body: payload.to_vec(),
            },
            48236,
        )
        .await;
        assert_eq!(r1.status, 200);
        let v1: serde_json::Value = serde_json::from_slice(&r1.body).unwrap();
        assert_eq!(v1["card"]["status"], "candidate");
        assert_eq!(v1["deduped"], false);
        assert_eq!(v1["xp_awarded"], 0);

        let r2 = route(
            Arc::clone(&state),
            HttpRequest {
                method: "POST".into(),
                path: "/api/playbooks/save".into(),
                query: HashMap::new(),
                headers: HashMap::new(),
                body: payload.to_vec(),
            },
            48236,
        )
        .await;
        assert_eq!(r2.status, 200);
        let v2: serde_json::Value = serde_json::from_slice(&r2.body).unwrap();
        assert_eq!(v2["deduped"], true);
        assert_eq!(v2["card"]["card_id"], v1["card"]["card_id"]);

        let store = Store::open(&db_path).unwrap();
        let all = store.list_playbooks(&["local".into()], None, 20).unwrap();
        assert_eq!(all.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn task_review_stream_emits_real_stages_and_caches_result() {
        let dir = std::env::temp_dir().join(format!("trace-sse-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("engine.sqlite3");
        let now = now_ms();
        {
            let mut store = Store::open(&db_path).unwrap();
            let sess = core_model::SessionRecord {
                session_id: "sess-1".into(),
                agent_id: "codex".into(),
                source_path: "/tmp/demo/chat.jsonl".into(),
                directory: Some("/tmp/demo-app".into()),
                started_at_ms: now - 60_000,
                ended_at_ms: now - 10_000,
                event_count: 4,
                turn_count: 2,
                error_count: 0,
                user_correction_count: 1,
                is_subagent: false,
                triage_score: 0.9,
                triage_bucket: core_model::TriageBucket::HighValue,
                triage_reasons: vec![],
                cluster_id: Some("agent-engineering".into()),
                clean_goal: "先定 tasks.rs 字段再补单测".into(),
                outcome: core_model::SessionOutcome::Recovered,
                digest: None,
                updated_at_ms: now,
                session_kind: "interactive".into(),
                verdict_label: "recovered".into(),
                verdict_source: "rule".into(),
                ..Default::default()
            };
            store.upsert_ingest_batch(&[], &[sess], &[], &[]).unwrap();
        }

        let state = Arc::new(AppState {
            db_path: db_path.clone(),
            ui_dir: None,
            write_lock: Mutex::new(()),
            live: crate::live::LiveMonitor::new(PathBuf::from("/tmp/nonexistent-tv-test")),
            catchup_cache: Mutex::new(None),
        });
        let mut query = HashMap::new();
        query.insert("id".into(), "dir:/tmp/demo-app".into());
        query.insert("provider".into(), "offline_heuristic".into());

        let mut buf1: Vec<u8> = Vec::new();
        handle_task_review_stream(
            Arc::clone(&state),
            HttpRequest {
                method: "GET".into(),
                path: "/api/task/review/stream".into(),
                query: query.clone(),
                headers: HashMap::new(),
                body: Vec::new(),
            },
            &mut buf1,
        )
        .await;
        let out1 = String::from_utf8(buf1).unwrap();
        assert!(out1.contains("event: stage\n"));
        assert!(out1.contains("event: human_delta\n"));
        assert!(out1.contains("event: done\n"));
        assert!(out1.contains("\"provider\":\"offline_heuristic\""));

        let mut buf2: Vec<u8> = Vec::new();
        handle_task_review_stream(
            state,
            HttpRequest {
                method: "GET".into(),
                path: "/api/task/review/stream".into(),
                query,
                headers: HashMap::new(),
                body: Vec::new(),
            },
            &mut buf2,
        )
        .await;
        let out2 = String::from_utf8(buf2).unwrap();
        assert!(out2.contains("\"cached\":true"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn skills_install_route_rejects_bad_slug_via_http_router() {
        let dir = std::env::temp_dir().join(format!("trace-route-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("engine.sqlite3");
        let _ = Store::open(&db_path).unwrap();

        let state = Arc::new(AppState {
            db_path,
            ui_dir: None,
            write_lock: Mutex::new(()),
            live: crate::live::LiveMonitor::new(PathBuf::from("/tmp/nonexistent-tv-test")),
            catchup_cache: Mutex::new(None),
        });
        let req = HttpRequest {
            method: "POST".into(),
            path: "/api/skills/install".into(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: br##"{"skill_name":"../escape","skill_markdown":"# bad"}"##.to_vec(),
        };
        let resp = route(state, req, 48236).await;
        assert_eq!(resp.status, 400);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_live_hook_upsert_and_revert_preserve_recall_and_user_hooks() {
        let existing = r#"{
  "hooks": {
    "UserPromptSubmit": [
      { "hooks": [{ "type": "command", "command": "echo user-hook" }] },
      { "hooks": [{ "type": "command", "command": "\"/usr/local/bin/recall-cli\" hook --mode shadow --db \"/tmp/a.sqlite3\"" }] }
    ]
  }
}"#;
        let (after, had) =
            upsert_claude_live_hooks_json(existing, "/usr/local/bin/recall-cli", "/tmp/a.sqlite3")
                .unwrap();
        assert!(!had);
        assert!(after.contains("echo user-hook"));
        assert!(after.contains("hook --mode shadow"));
        assert!(after.contains("live-hook --event PermissionRequest"));
        assert!(after.contains("live-hook --event Stop"));
        let (updated, had) =
            upsert_claude_live_hooks_json(&after, "/usr/local/bin/recall-cli", "/tmp/a.sqlite3")
                .unwrap();
        assert!(had);
        assert_eq!(updated, after);
        let mut mixed: serde_json::Value = serde_json::from_str(&after).unwrap();
        mixed["hooks"]["Stop"][0]["hooks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"command","command":"echo keep-me"}));
        let after = mixed.to_string();

        let (reverted, removed) = remove_claude_live_hooks_json(&after).unwrap();
        assert!(removed);
        assert!(reverted.contains("echo user-hook"));
        assert!(reverted.contains("hook --mode shadow"));
        assert!(!reverted.contains("live-hook"));
        assert!(reverted.contains("echo keep-me"));
    }

    #[tokio::test]
    async fn catchup_route_builds_grounded_brief_and_caches_by_fingerprint() {
        let dir = std::env::temp_dir().join(format!("trace-catchup-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("engine.sqlite3");
        {
            let mut store = Store::open(&db_path).unwrap();
            let now = now_ms();
            let sess = core_model::SessionRecord {
                session_id: "codex:catchup-1".into(),
                agent_id: "codex".into(),
                source_path: "/tmp/catchup.jsonl".into(),
                directory: Some("/tmp/quant_research".into()),
                started_at_ms: now - 900_000,
                ended_at_ms: now - 300_000,
                event_count: 14,
                turn_count: 4,
                error_count: 1,
                user_correction_count: 1,
                is_subagent: false,
                triage_score: 0.8,
                triage_bucket: core_model::TriageBucket::HighValue,
                triage_reasons: vec![],
                cluster_id: Some("dir:/tmp/quant_research".into()),
                clean_goal: "修复 gamma_robust.py 回测滑点".into(),
                verdict_label: "ongoing".into(),
                verdict_source: "rule".into(),
                ..Default::default()
            };
            store.upsert_ingest_batch(&[], &[sess], &[], &[]).unwrap();
        }
        let state = Arc::new(AppState {
            db_path,
            ui_dir: None,
            write_lock: Mutex::new(()),
            live: crate::live::LiveMonitor::new(PathBuf::from("/tmp/nonexistent-tv-test")),
            catchup_cache: Mutex::new(None),
        });

        let req1 = HttpRequest {
            method: "POST".into(),
            path: "/api/catchup".into(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: br#"{"away_minutes":10,"provider":"offline_heuristic"}"#.to_vec(),
        };
        let r1 = route(Arc::clone(&state), req1, 48236).await;
        assert_eq!(r1.status, 200);
        let v1: serde_json::Value = serde_json::from_slice(&r1.body).unwrap();
        assert_eq!(v1["cached"], false);
        assert_eq!(v1["brief"]["away_minutes"], 10);
        assert_eq!(v1["brief"]["items"].as_array().unwrap().len(), 1);
        assert_eq!(v1["brief"]["items"][0]["session_id"], "codex:catchup-1");
        assert!(!v1["brief"]["items"][0]["suggestions"]
            .as_array()
            .unwrap()
            .is_empty());

        let req2 = HttpRequest {
            method: "POST".into(),
            path: "/api/catchup".into(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: br#"{"away_minutes":14,"provider":"offline_heuristic"}"#.to_vec(),
        };
        let r2 = route(state, req2, 48236).await;
        assert_eq!(r2.status, 200);
        let v2: serde_json::Value = serde_json::from_slice(&r2.body).unwrap();
        assert_eq!(v2["cached"], true);
        assert_eq!(v2["brief"]["away_minutes"], 14);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
