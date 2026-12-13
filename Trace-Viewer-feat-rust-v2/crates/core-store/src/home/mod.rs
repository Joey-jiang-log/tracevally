pub mod memory;
pub mod taxonomy;
pub mod today;

use core_model::{PlaybookCard, PlaybookEvidence};
use serde::{Deserialize, Serialize};

use crate::db::{Store, StoreError};

pub use memory::{
    AgentPerfItem, CorrectionCluster, DeploymentStatus, MemoryFunnel, MemoryOverview,
    ResidentProfileBlock, TaskTypePerf,
};
pub use taxonomy::{
    role_meta, HomeAtlas, HomeBrief, RoleCard, RoleTaxonomyItem, RoleThread, TaxonomyApplyReport,
    WikiExportReport,
};
pub use today::{
    DetectedAgentItem, FocusAreaItem, NoiseFunnelStats, TodayAiSettingsMeta, TodayRefreshMeta,
    TodaySummary, WeeklyHarvestSummary,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledPlaybookCard {
    pub card: PlaybookCard,
    pub evidence: Vec<PlaybookEvidence>,
}

pub fn agent_display_label(agent_id: &str) -> &'static str {
    match agent_id {
        "claude-code" => "Claude Code",
        "codex" => "Codex",
        "cursor" => "Cursor",
        "antigravity" => "Antigravity",
        "grok" => "Grok",
        "opencode" => "OpenCode",
        _ => "其他 Agent",
    }
}

impl Store {
    pub(super) fn bundle_cards(
        &self,
        cards: Vec<PlaybookCard>,
    ) -> Result<Vec<BundledPlaybookCard>, StoreError> {
        let mut out = Vec::with_capacity(cards.len());
        for card in cards {
            let evidence = self.get_playbook_evidence(&card.card_id)?;
            out.push(BundledPlaybookCard { card, evidence });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use core_model::{
        now_ms, EventCore, PayloadPointer, PlaybookBody, PlaybookStatus, SessionOutcome,
        SessionRecord, TriageBucket,
    };

    #[test]
    fn today_and_memory_overview_compute_real_funnel_corrections_and_300tok_profile() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let mut sessions = Vec::new();
        let mut events = Vec::new();
        let ptr = PayloadPointer {
            source_path: "/tmp/s.jsonl".into(),
            byte_offset: 0,
            byte_len: 10,
            external_ref: None,
        };
        for i in 0..6 {
            let sid = format!("s-{}", i);
            let verdict = if i < 4 { "smooth" } else { "failed" };
            sessions.push(SessionRecord {
                session_id: sid.clone(),
                agent_id: "claude-code".into(),
                source_path: format!("/tmp/{}.jsonl", sid),
                directory: Some("/tmp/my-repo".into()),
                started_at_ms: now - 3_600_000,
                ended_at_ms: now - 1_000_000,
                event_count: 2,
                turn_count: 2,
                user_correction_count: if verdict == "failed" { 1 } else { 0 },
                cluster_id: Some("agent-engineering".into()),
                clean_goal: "修改后端路由".into(),
                outcome: if verdict == "smooth" {
                    SessionOutcome::Smooth
                } else {
                    SessionOutcome::Unresolved
                },
                session_kind: "interactive".into(),
                verdict_label: verdict.into(),
                verdict_source: "rule".into(),
                updated_at_ms: now,
                ..Default::default()
            });
            if verdict == "failed" {
                events.push(EventCore {
                    event_id: format!("ev-u1-{}", i),
                    session_id: sid.clone(),
                    agent_id: "claude-code".into(),
                    dotted_order: "turn001.seq0001".into(),
                    seq: 1,
                    ts_ms: now - 3_000_000,
                    kind: core_model::EventKind::User,
                    tool_name: None,
                    is_error: false,
                    short_summary: "修改后端路由".into(),
                    pointer: ptr.clone(),
                    user_origin: Some("typed".into()),
                });
                events.push(EventCore {
                    event_id: format!("ev-u2-{}", i),
                    session_id: sid.clone(),
                    agent_id: "claude-code".into(),
                    dotted_order: "turn002.seq0002".into(),
                    seq: 2,
                    ts_ms: now - 2_000_000,
                    kind: core_model::EventKind::User,
                    tool_name: None,
                    is_error: false,
                    short_summary: "不对，没验证就说修好了，测试还是失败".into(),
                    pointer: ptr.clone(),
                    user_origin: Some("typed".into()),
                });
            }
        }
        store
            .upsert_ingest_batch(&[], &sessions, &events, &[])
            .unwrap();

        let mut card = PlaybookCard::new_local_candidate(
            PlaybookBody {
                title: "交付前必须跑单测".into(),
                when_to_use: "改完 Rust 代码准备汇报时".into(),
                do_this: "先跑 cargo test --offline 确认 0 error".into(),
                avoid: "不要凭猜测宣称通过".into(),
                dont_use_when: "纯概念问答".into(),
            },
            Some("agent-engineering".into()),
        );
        card.status = PlaybookStatus::Confirmed;
        store.upsert_playbook(&card, &[]).unwrap();

        let today = store.today_summary(30).unwrap();
        assert_eq!(today.noise_funnel.interactive_sessions, 6);
        assert_eq!(today.pending_review_count, 1);
        assert_eq!(today.learned_memories.len(), 1);
        assert_eq!(today.weekly_harvest.outcome_xp, 0);

        let mem = store
            .memory_overview(30, DeploymentStatus::default())
            .unwrap();
        assert_eq!(mem.funnel.confirmed, 1);
        assert!(!mem.top_corrections.is_empty());
        assert_eq!(mem.top_corrections[0].label, "没验证就说修好了");
        assert!(mem.profile.token_estimate <= 300);
        assert_eq!(mem.agent_performance.len(), 1);
        assert!(mem.agent_performance[0].sample_sufficient);
        assert_eq!(mem.agent_performance[0].success_rate_pct, Some(67));
    }

    #[test]
    fn home_atlas_never_mixes_stale_default_roles_when_custom_taxonomy_exists() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let custom_roles = vec![
            RoleTaxonomyItem {
                role_id: "equity-research".into(),
                role_title: "个股研究员".into(),
                role_subtitle: "研究科技与生物股".into(),
                plot_label: "研究田".into(),
                folder_keys: vec!["tech_database".into()],
                keywords: vec!["财报".into(), "个股".into()],
                source: "ai".into(),
                updated_at_ms: now,
            },
            RoleTaxonomyItem {
                role_id: "product-design".into(),
                role_title: "产品体验设计师".into(),
                role_subtitle: "打磨页面与交互".into(),
                plot_label: "体验田".into(),
                folder_keys: vec!["mingrui_ios".into()],
                keywords: vec!["页面".into(), "布局".into()],
                source: "ai".into(),
                updated_at_ms: now,
            },
        ];
        store.apply_role_taxonomy(&custom_roles).unwrap();

        let stale_sess = SessionRecord {
            session_id: "s-stale".into(),
            agent_id: "codex".into(),
            source_path: "/tmp/s-stale.jsonl".into(),
            directory: Some("/tmp/tech_database".into()),
            started_at_ms: now - 5000,
            ended_at_ms: now - 1000,
            event_count: 4,
            turn_count: 2,
            triage_bucket: TriageBucket::HighValue,
            cluster_id: Some("agent-workflow".into()),
            clean_goal: "整理科技股财报数据".into(),
            outcome: SessionOutcome::Smooth,
            session_kind: "interactive".into(),
            verdict_label: "smooth".into(),
            updated_at_ms: now,
            ..Default::default()
        };
        store
            .upsert_ingest_batch(&[], &[stale_sess], &[], &[])
            .unwrap();

        let atlas = store.home_atlas(Path::new("/tmp/wiki-test")).unwrap();
        assert!(
            atlas
                .roles
                .iter()
                .all(|r| r.role_id != "agent-workflow" && r.role_id != "ui-design"),
            "stale default role leaked into home_atlas: {:?}",
            atlas.roles.iter().map(|r| &r.role_id).collect::<Vec<_>>()
        );
        assert!(atlas.roles.iter().any(|r| r.role_id == "equity-research"));
    }

    #[test]
    fn top_user_corrections_filters_out_tool_paste_noise_and_keeps_natural_quotes() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let ptr = PayloadPointer {
            source_path: "/tmp/n.jsonl".into(),
            byte_offset: 0,
            byte_len: 10,
            external_ref: None,
        };
        let sess = SessionRecord {
            session_id: "s-noisy".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/n.jsonl".into(),
            directory: Some("/tmp/app".into()),
            started_at_ms: now - 10_000,
            ended_at_ms: now - 1_000,
            event_count: 4,
            turn_count: 3,
            user_correction_count: 1,
            clean_goal: "修复导出按钮".into(),
            outcome: SessionOutcome::Recovered,
            session_kind: "interactive".into(),
            verdict_label: "recovered".into(),
            updated_at_ms: now,
            ..Default::default()
        };
        let evs = vec![
            EventCore {
                event_id: "e1".into(),
                session_id: "s-noisy".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn001.seq0001".into(),
                seq: 1,
                ts_ms: now - 9_000,
                kind: core_model::EventKind::User,
                tool_name: None,
                is_error: false,
                short_summary: "Created At: 2026-12-09T10:00:00Z".into(),
                pointer: ptr.clone(),
                user_origin: Some("typed".into()),
            },
            EventCore {
                event_id: "e2".into(),
                session_id: "s-noisy".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn002.seq0002".into(),
                seq: 2,
                ts_ms: now - 7_000,
                kind: core_model::EventKind::User,
                tool_name: None,
                is_error: false,
                short_summary: "[Image: original 2612x1440]".into(),
                pointer: ptr.clone(),
                user_origin: Some("typed".into()),
            },
            EventCore {
                event_id: "e3".into(),
                session_id: "s-noisy".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn003.seq0003".into(),
                seq: 3,
                ts_ms: now - 5_000,
                kind: core_model::EventKind::Error,
                tool_name: Some("bash".into()),
                is_error: true,
                short_summary: "Exit code 1 --- name: command-metadata.json".into(),
                pointer: ptr.clone(),
                user_origin: None,
            },
            EventCore {
                event_id: "e4".into(),
                session_id: "s-noisy".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn003.seq0004".into(),
                seq: 4,
                ts_ms: now - 3_000,
                kind: core_model::EventKind::User,
                tool_name: None,
                is_error: false,
                short_summary: "不对，你把无关的菜单范围也改坏了，请回滚".into(),
                pointer: ptr,
                user_origin: Some("typed".into()),
            },
        ];
        store.upsert_ingest_batch(&[], &[sess], &evs, &[]).unwrap();

        let corrs = store.top_user_corrections(30).unwrap();
        assert_eq!(corrs.len(), 1);
        assert_eq!(corrs[0].label, "改动超出约定范围");
        assert!(corrs[0].sample_quote.contains("无关的菜单范围"));
        assert!(!corrs[0].sample_quote.contains("Created At"));
        assert!(!corrs[0].sample_quote.contains("Exit code"));
        assert!(!corrs[0].sample_quote.contains("[Image:"));
    }
}
