use std::sync::Arc;
use std::time::Instant;

use core_miner::{
    collect_taxonomy_portfolio, discover_personal_role_taxonomy, generate_evidence_task_review,
    organize_semantic_task_cards, ProviderKind,
};
use core_store::tasks::EvidenceTaskReview;
use core_store::Store;
use serde_json::json;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::http::{
    await_with_real_elapsed, parse_window_days, send_sse_event, write_sse_headers, HttpRequest,
};
use crate::AppState;

fn provider_stream_label(pref: Option<ProviderKind>, fallback: &'static str) -> &'static str {
    match pref {
        Some(ProviderKind::CodexCli) => "Codex CLI",
        Some(ProviderKind::GeminiCli) => "Gemini CLI",
        Some(ProviderKind::ClaudeCli) => "Claude CLI",
        Some(ProviderKind::GeminiApi) => "Gemini API",
        Some(ProviderKind::OpenAiApi) => "OpenAI API",
        Some(ProviderKind::AnthropicApi) => "Anthropic API",
        _ => fallback,
    }
}

pub fn format_human_stream_text(rev: &EvidenceTaskReview) -> String {
    let mut lines: Vec<String> = rev
        .human_takeaways
        .iter()
        .enumerate()
        .map(|(idx, item)| format!("{}. {}", idx + 1, item))
        .collect();
    if !rev.human_prompt_upgrade.trim().is_empty() {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(rev.human_prompt_upgrade.trim().to_string());
    }
    lines.join("\n")
}

pub async fn handle_task_review_stream<W: AsyncWrite + Unpin>(
    state: Arc<AppState>,
    req: HttpRequest,
    stream: &mut W,
) {
    if write_sse_headers(stream).await.is_err() {
        return;
    }
    let started = Instant::now();
    let Some(task_id) = req.query.get("id").cloned().filter(|s| !s.is_empty()) else {
        let _ = send_sse_event(stream, "error_msg", &json!({ "error": "缺少 task id" })).await;
        return;
    };
    let window_days = parse_window_days(&req.query);
    let force = req
        .query
        .get("force")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false);
    let provider_str = req
        .query
        .get("provider")
        .cloned()
        .unwrap_or_else(|| "offline".into());
    let pref = ProviderKind::parse(&provider_str);

    let _ = send_sse_event(
        stream,
        "stage",
        &json!({
            "step": 1,
            "total": 3,
            "label": "提取真实转折点与报错证据包",
            "elapsed_ms": started.elapsed().as_millis() as u64
        }),
    )
    .await;

    let pkt_res = Store::open(&state.db_path)
        .and_then(|s| s.build_task_evidence_packet(&task_id, window_days));
    match pkt_res {
        Ok(Some(pkt)) => {
            let ev_count: usize = pkt.sessions.iter().map(|s| s.events.len()).sum();
            let _ = send_sse_event(
                stream,
                "log",
                &json!({
                    "text": format!(
                        "证据包就绪（{}）：抽取 {} 条代表会话 / {} 条真实事件摘录（input_hash={}）",
                        pkt.task_name,
                        pkt.sessions.len(),
                        ev_count,
                        &pkt.input_hash[..pkt.input_hash.len().min(8)]
                    ),
                    "elapsed_ms": started.elapsed().as_millis() as u64
                }),
            )
            .await;
        }
        Ok(None) => {
            let _ =
                send_sse_event(stream, "error_msg", &json!({ "error": "找不到该大任务" })).await;
            return;
        }
        Err(e) => {
            let _ = send_sse_event(stream, "error_msg", &json!({ "error": e.to_string() })).await;
            return;
        }
    }

    let prov_label = provider_stream_label(pref, "本机零费用证据汇总");
    let _ = send_sse_event(
        stream,
        "stage",
        &json!({
            "step": 2,
            "total": 3,
            "label": format!("使用 {} 执行证据复盘并校验引用", prov_label),
            "elapsed_ms": started.elapsed().as_millis() as u64
        }),
    )
    .await;

    let db_path = state.db_path.clone();
    let tid_clone = task_id.clone();
    let Some(rev_res) = await_with_real_elapsed(
        stream,
        generate_evidence_task_review(&db_path, &tid_clone, window_days, pref, force),
        started,
    )
    .await
    else {
        return;
    };

    match rev_res {
        Ok(rev) => {
            let _ = send_sse_event(
                stream,
                "stage",
                &json!({
                    "step": 3,
                    "total": 3,
                    "label": if rev.cached {
                        "命中本地缓存，直接输出已校验复盘"
                    } else {
                        "复盘完成并落库缓存"
                    },
                    "elapsed_ms": started.elapsed().as_millis() as u64
                }),
            )
            .await;

            let human_preview = format_human_stream_text(&rev);
            if !human_preview.is_empty()
                && send_sse_event(stream, "human_delta", &json!({ "text": human_preview }))
                    .await
                    .is_err()
            {
                return;
            }

            let _ = send_sse_event(
                stream,
                "done",
                &json!({
                    "review": rev,
                    "cached": rev.cached,
                    "elapsed_ms": started.elapsed().as_millis() as u64
                }),
            )
            .await;
        }
        Err(e) => {
            let _ = send_sse_event(
                stream,
                "error_msg",
                &json!({
                    "error": e.to_string(),
                    "elapsed_ms": started.elapsed().as_millis() as u64
                }),
            )
            .await;
        }
    }
    let _ = stream.shutdown().await;
}

pub async fn handle_discover_roles_stream(
    state: Arc<AppState>,
    req: HttpRequest,
    stream: &mut TcpStream,
) {
    if write_sse_headers(stream).await.is_err() {
        return;
    }
    let started = Instant::now();
    let provider_str = req
        .query
        .get("provider")
        .cloned()
        .unwrap_or_else(|| "codex_cli".into());
    let pref = ProviderKind::parse(&provider_str);

    let _ = send_sse_event(
        stream,
        "stage",
        &json!({
            "step": 1,
            "total": 3,
            "label": "汇总本机工作目录与交互会话",
            "elapsed_ms": started.elapsed().as_millis() as u64
        }),
    )
    .await;

    match collect_taxonomy_portfolio(&state.db_path) {
        Ok(p) => {
            let _ = send_sse_event(
                stream,
                "log",
                &json!({
                    "text": format!(
                        "扫描到 {} 条有效会话：{} 个项目目录 + {} 条无目录对话",
                        p.total_substantive, p.folder_groups.len(), p.folderless_goals.len()
                    ),
                    "elapsed_ms": started.elapsed().as_millis() as u64
                }),
            )
            .await;
        }
        Err(e) => {
            let _ = send_sse_event(stream, "error_msg", &json!({ "error": e.to_string() })).await;
            return;
        }
    }

    let prov_label = provider_stream_label(pref, "本机目录聚类");
    let _ = send_sse_event(
        stream,
        "stage",
        &json!({
            "step": 2,
            "total": 3,
            "label": format!("调用 {} 归纳工作主题", prov_label),
            "elapsed_ms": started.elapsed().as_millis() as u64
        }),
    )
    .await;

    let _guard = state.write_lock.lock().await;
    let db_path = state.db_path.clone();
    let Some(res) = await_with_real_elapsed(
        stream,
        discover_personal_role_taxonomy(&db_path, pref),
        started,
    )
    .await
    else {
        return;
    };

    match res {
        Ok((report, used_prov)) => {
            let _ = send_sse_event(
                stream,
                "stage",
                &json!({
                    "step": 3,
                    "total": 3,
                    "label": format!("归纳完成：{} 个主题", report.roles_saved),
                    "elapsed_ms": started.elapsed().as_millis() as u64
                }),
            )
            .await;
            for r in &report.roles {
                if send_sse_event(stream, "role", &json!(r)).await.is_err() {
                    return;
                }
            }
            let _ = send_sse_event(
                stream,
                "done",
                &json!({
                    "report": report,
                    "provider": used_prov,
                    "elapsed_ms": started.elapsed().as_millis() as u64
                }),
            )
            .await;
        }
        Err(e) => {
            let _ = send_sse_event(
                stream,
                "error_msg",
                &json!({ "error": e.to_string(), "elapsed_ms": started.elapsed().as_millis() as u64 }),
            )
            .await;
        }
    }
    let _ = stream.shutdown().await;
}

/// Real streaming Agent semantic task card organizer (no fake tokens).
pub async fn handle_organize_tasks_stream(
    state: Arc<AppState>,
    req: HttpRequest,
    stream: &mut TcpStream,
) {
    if write_sse_headers(stream).await.is_err() {
        return;
    }
    let started = Instant::now();
    let provider_str = req
        .query
        .get("provider")
        .cloned()
        .unwrap_or_else(|| "codex_cli".into());
    let window = parse_window_days(&req.query);
    let pref = ProviderKind::parse(&provider_str);
    let provider_label = provider_stream_label(pref, "本机语义规则");

    let _ = send_sse_event(
        stream,
        "stage",
        &json!({
            "step": "collect",
            "label": format!("正在读取近 {} 天真实交互会话并按主题归组…", if window > 0 { window } else { 30 }),
            "elapsed_ms": started.elapsed().as_millis() as u64,
        }),
    )
    .await;

    let _guard = state.write_lock.lock().await;
    let _ = send_sse_event(
        stream,
        "stage",
        &json!({
            "step": "llm",
            "label": format!("正在调用 {} 总结你的 AI 任务卡片（自动拆分混杂目录）…", provider_label),
            "elapsed_ms": started.elapsed().as_millis() as u64,
        }),
    )
    .await;

    let db_path = state.db_path.clone();
    let result = await_with_real_elapsed(
        stream,
        organize_semantic_task_cards(&db_path, pref, window),
        started,
    )
    .await;

    match result {
        Some(Ok(report)) => {
            let _ = send_sse_event(
                stream,
                "done",
                &json!({
                    "report": report,
                    "elapsed_ms": started.elapsed().as_millis() as u64,
                }),
            )
            .await;
        }
        Some(Err(e)) => {
            let _ = send_sse_event(
                stream,
                "error",
                &json!({
                    "error": e.to_string(),
                    "elapsed_ms": started.elapsed().as_millis() as u64,
                }),
            )
            .await;
        }
        None => return,
    }
    let _ = stream.shutdown().await;
}

pub async fn handle_live_stream<W: AsyncWrite + Unpin>(state: Arc<AppState>, stream: &mut W) {
    if write_sse_headers(stream).await.is_err() {
        return;
    }
    let mut rx = state.live.subscribe();
    let initial = serde_json::to_value(state.live.snapshot()).unwrap_or_else(|_| json!({}));
    if send_sse_event(stream, "snapshot", &initial).await.is_err() {
        return;
    }

    let mut keepalive = tokio::time::interval(std::time::Duration::from_secs(15));
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    keepalive.tick().await;

    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(json_payload) => {
                        let frame = format!("event: snapshot\ndata: {}\n\n", json_payload);
                        if stream.write_all(frame.as_bytes()).await.is_err() {
                            break;
                        }
                        if stream.flush().await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let snap =
                            serde_json::to_value(state.live.snapshot()).unwrap_or_else(|_| json!({}));
                        if send_sse_event(stream, "snapshot", &snap).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = keepalive.tick() => {
                if stream.write_all(b": ping\n\n").await.is_err() {
                    break;
                }
                let _ = stream.flush().await;
            }
        }
    }
    let _ = stream.shutdown().await;
}
