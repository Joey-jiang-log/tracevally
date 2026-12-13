mod deploy;
mod http;
mod live;
mod routes;
mod streams;

use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use core_ingest::{run_incremental_ingest, IngestConfig};
use core_miner::{organize_semantic_task_cards, CatchupBrief, ProviderKind};
use core_model::now_ms;
use core_store::tasks::DEFAULT_WINDOW_DAYS;
use core_store::{default_db_path, Store};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

use crate::http::{check_loopback_headers, read_http_request, write_http_response, HttpResponse};
use crate::streams::{
    handle_discover_roles_stream, handle_live_stream, handle_organize_tasks_stream,
    handle_task_review_stream,
};

#[derive(Parser)]
#[command(
    name = "trace-server",
    about = "Trace Valley local Rust HTTP + embedded UI server"
)]
struct Args {
    #[arg(long, default_value_t = 48236)]
    port: u16,

    #[arg(long)]
    db: Option<PathBuf>,

    /// Optional UI directory override for live asset reload during development
    #[arg(long)]
    ui_dir: Option<PathBuf>,

    /// Auto-run incremental ingest in background right after server starts
    #[arg(long)]
    auto_ingest: bool,
}

pub(crate) struct CachedCatchup {
    pub(crate) fingerprint: String,
    pub(crate) provider: String,
    pub(crate) generated_at_ms: i64,
    pub(crate) brief: CatchupBrief,
}

pub(crate) struct AppState {
    pub(crate) db_path: PathBuf,
    pub(crate) ui_dir: Option<PathBuf>,
    pub(crate) write_lock: Mutex<()>,
    pub(crate) live: Arc<live::LiveMonitor>,
    pub(crate) catchup_cache: Mutex<Option<CachedCatchup>>,
}

fn spawn_background_refresher(bg: Arc<AppState>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30 * 60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut first_tick = true;
        loop {
            interval.tick().await;
            let trigger = if first_tick {
                first_tick = false;
                "startup"
            } else {
                "timer"
            };
            let _guard = bg.write_lock.lock().await;
            let db_path = bg.db_path.clone();
            let trig = trigger.to_string();
            let should_seed_cards = tokio::task::spawn_blocking(move || {
                let started = now_ms();
                let Ok(mut store) = Store::open(&db_path) else {
                    return false;
                };
                let mut err_parts: Vec<String> = Vec::new();
                let upserted =
                    match run_incremental_ingest(&mut store, &IngestConfig::default_macos()) {
                        Ok(r) => r.sessions_upserted,
                        Err(e) => {
                            err_parts.push(format!("扫描失败: {}", e));
                            0
                        }
                    };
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
                let _ = store.record_numbers_refresh(&trig, started, now_ms(), err_msg.as_deref());
                let (ai_cnt, _, ai_prov) =
                    store.ai_task_cards_meta().unwrap_or((0, 0, String::new()));
                // Seed initial 0-token semantic cards if none exist yet, or refresh offline cards when new sessions arrive.
                // Never overwrite user's LLM-organized cards with offline heuristics automatically.
                err_parts.is_empty()
                    && (ai_cnt == 0 || (upserted > 0 && ai_prov == "offline_heuristic"))
            })
            .await
            .unwrap_or(false);

            if should_seed_cards {
                let _ = organize_semantic_task_cards(
                    &bg.db_path,
                    Some(ProviderKind::OfflineHeuristic),
                    DEFAULT_WINDOW_DAYS,
                )
                .await;
            }
        }
    });
}

async fn handle_connection(mut stream: TcpStream, state: Arc<AppState>, actual_port: u16) {
    let Some(req) = read_http_request(&mut stream).await else {
        return;
    };
    if !check_loopback_headers(&req, actual_port) {
        write_http_response(&mut stream, HttpResponse::err(403, "仅允许本机环回访问。")).await;
        return;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/task/review/stream") => {
            handle_task_review_stream(state, req, &mut stream).await;
        }
        ("GET", "/api/roles/discover/stream") => {
            handle_discover_roles_stream(state, req, &mut stream).await;
        }
        ("GET", "/api/tasks/organize/stream") => {
            handle_organize_tasks_stream(state, req, &mut stream).await;
        }
        ("GET", "/api/live/stream") => {
            handle_live_stream(state, &mut stream).await;
        }
        _ => {
            let resp = routes::route(state, req, actual_port).await;
            write_http_response(&mut stream, resp).await;
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let db_path = args.db.unwrap_or_else(default_db_path);
    {
        let _ = Store::open(&db_path)?;
    }

    tokio::task::spawn_blocking(|| {
        let _ = core_model::tokenize_query("warmup 初始化分词");
    });

    let listener = TcpListener::bind(("127.0.0.1", args.port)).await?;
    let actual_port = listener.local_addr()?.port();
    if let Some(parent) = db_path.parent() {
        // Replace the port hint atomically. Never follow an existing symlink.
        let pending = parent.join(format!(".live-{}", core_model::new_id()));
        if let Err(err) = std::fs::write(&pending, actual_port.to_string())
            .and_then(|_| std::fs::rename(&pending, parent.join("live.port")))
        {
            eprintln!("Unable to advertise live hook port: {err}");
        }
    }
    println!("http://127.0.0.1:{}/", actual_port);

    let home_dir = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"));
    let live_monitor = live::LiveMonitor::new(home_dir);
    live::spawn_live_monitor_loop(Arc::clone(&live_monitor));

    let state = Arc::new(AppState {
        db_path,
        ui_dir: args.ui_dir,
        write_lock: Mutex::new(()),
        live: live_monitor,
        catchup_cache: Mutex::new(None),
    });

    if args.auto_ingest {
        spawn_background_refresher(Arc::clone(&state));
    }

    loop {
        let (stream, _) = listener.accept().await?;
        let st = Arc::clone(&state);
        tokio::spawn(handle_connection(stream, st, actual_port));
    }
}
