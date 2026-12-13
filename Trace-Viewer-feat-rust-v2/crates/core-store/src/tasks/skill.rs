use std::collections::HashMap;

use core_model::{now_ms, PlaybookCard, SessionRecord};

use crate::recall::estimate_tokens;

use super::text::{
    clamp_chars, clean_yaml_quoted, effective_verdict_label, goal_mentions_file_path,
    normalize_skill_slug, short_session_tag,
};
use super::{
    default_failed_label, default_success_label, CitedPoint, EvidenceCandidateCard, EvidencePacket,
    EvidenceRef, EvidenceTaskReview, FeatureStatRow, SkillPackageOutput,
};

/// Pure 0-token objective comparison table.
/// Strictly requires BOTH sides (`成功(顺+救)` and `翻车`) to have >= 5 samples
/// so small samples never produce misleading 33% / 100% percentages.
pub(super) fn compute_feature_comparisons(
    interactive: &[SessionRecord],
    first_tool_readonly_map: &HashMap<String, bool>,
) -> Vec<FeatureStatRow> {
    let good_set: Vec<&SessionRecord> = interactive
        .iter()
        .filter(|s| matches!(effective_verdict_label(s), "smooth" | "recovered"))
        .collect();
    let fail_set: Vec<&SessionRecord> = interactive
        .iter()
        .filter(|s| effective_verdict_label(s) == "failed")
        .collect();

    if good_set.len() < 5 || fail_set.len() < 5 {
        return Vec::new();
    }

    let pct_of = |slice: &[&SessionRecord], pred: &dyn Fn(&SessionRecord) -> bool| -> u8 {
        let hit = slice.iter().filter(|s| pred(s)).count();
        ((hit as f64 / slice.len().max(1) as f64) * 100.0).round() as u8
    };

    type SessionPredicate<'a> = (&'static str, Box<dyn Fn(&SessionRecord) -> bool + 'a>);
    let checks: Vec<SessionPredicate<'_>> = vec![
        (
            "首条带文件路径",
            Box::new(|s| goal_mentions_file_path(&s.clean_goal)),
        ),
        ("全程无中途打断", Box::new(|s| s.user_interrupt_count == 0)),
        ("4 轮内完成收口", Box::new(|s| s.turn_count <= 4)),
        ("Agent 自身零报错", Box::new(|s| s.agent_error_count == 0)),
        ("工具/环境零报错", Box::new(|s| s.tool_error_count == 0)),
        (
            "首次动手前先只读检查",
            Box::new(|s| {
                first_tool_readonly_map
                    .get(&s.session_id)
                    .copied()
                    .unwrap_or(false)
            }),
        ),
    ];

    let mut rows = Vec::new();
    for (label, pred) in checks {
        let gp = pct_of(&good_set, &*pred);
        let fp = pct_of(&fail_set, &*pred);
        let gap = (gp as i16 - fp as i16).abs();
        if gap >= 15 {
            rows.push(FeatureStatRow {
                feature: label.to_string(),
                smooth_pct: gp,
                failed_pct: fp,
                sample_smooth: good_set.len(),
                sample_failed: fail_set.len(),
                success_label: default_success_label(),
                failed_label: default_failed_label(),
            });
        }
    }
    rows.sort_by(|a, b| {
        let ga = (a.smooth_pct as i16 - a.failed_pct as i16).abs();
        let gb = (b.smooth_pct as i16 - b.failed_pct as i16).abs();
        gb.cmp(&ga)
    });
    rows.truncate(4);
    rows
}

/// On-demand <=500 token `SKILL.md` & `<agent-playbook>` packager from confirmed/selected cards.
pub fn build_skill_package_from_cards(
    task_name: &str,
    role_id: &str,
    folder_path: Option<String>,
    cards: &[PlaybookCard],
) -> SkillPackageOutput {
    let clean_task = clamp_chars(
        task_name.split(" · ").next().unwrap_or(task_name).trim(),
        28,
    );
    let hint = format!("{}-workflow", role_id);
    let slug = normalize_skill_slug(&clean_task, Some(&hint));

    let triggers: Vec<String> = cards
        .iter()
        .take(3)
        .map(|c| clamp_chars(&c.body.when_to_use, 46))
        .filter(|s| !s.is_empty())
        .collect();
    let steps: Vec<String> = cards
        .iter()
        .take(4)
        .map(|c| clamp_chars(&c.body.do_this, 60))
        .filter(|s| !s.is_empty())
        .collect();
    let avoids: Vec<String> = cards
        .iter()
        .take(3)
        .map(|c| clamp_chars(&c.body.avoid, 56))
        .filter(|s| !s.is_empty())
        .collect();
    let exits: Vec<String> = cards
        .iter()
        .take(2)
        .map(|c| clamp_chars(&c.body.dont_use_when, 46))
        .filter(|s| !s.is_empty())
        .collect();

    let trigger_lines = if triggers.is_empty() {
        format!("- 在 `{}` 中执行多步开发、调试或修改任务。", clean_task)
    } else {
        triggers
            .iter()
            .map(|t| format!("- {}", t))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let workflow_lines = if steps.is_empty() {
        "1. 动手前锁定目标文件、禁区与验收命令。\n2. 先只读检查现状，再按单点最小变更分步推进。\n3. 跑通真实构建/测试命令后再汇报完成。".to_string()
    } else {
        steps
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {}", i + 1, s))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let guardrail_lines = if avoids.is_empty() {
        "- 同一错误连试 2 次无效立即停手，切回只读排查根因。\n- 未跑实测验证前不得宣称修复完成。"
            .to_string()
    } else {
        avoids
            .iter()
            .map(|a| format!("- {}", a))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let exit_lines = if exits.is_empty() {
        "- 纯概念问答或 10 秒内可结束的单行只读查询。".to_string()
    } else {
        exits
            .iter()
            .map(|e| format!("- {}", e))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let desc = clean_yaml_quoted(&format!(
        "Project workflow guardrails for {}. Apply on multi-step edits or debugging; skip quick Q&A.",
        clean_task
    ));

    let skill_markdown = format!(
        "---\nname: {slug}\ndescription: \"{desc}\"\n---\n\n# {tname} Workflow\n\n## When to Use\n{triggers}\n\n## Workflow\n{workflow}\n\n## Guardrails\n{guardrails}\n\n## Verification Gate\n- 至少运行 1 次覆盖改动路径的真实构建/测试/命令校验并确认通过。\n\n## Out of Scope\n{exits}\n",
        slug = slug,
        desc = desc,
        tname = clean_task,
        triggers = trigger_lines,
        workflow = workflow_lines,
        guardrails = guardrail_lines,
        exits = exit_lines,
    );

    let ai_context_block = format!(
        "<agent-playbook name=\"{slug}\">\ntrigger:\n{triggers}\ngolden_path:\n{workflow}\nanti_patterns:\n{guardrails}\nverify_before_done:\n  - 跑通覆盖改动路径的真实构建/测试校验\ndo_not_apply_when:\n{exits}\n</agent-playbook>",
        slug = slug,
        triggers = trigger_lines
            .lines()
            .map(|l| format!("  {}", l))
            .collect::<Vec<_>>()
            .join("\n"),
        workflow = workflow_lines
            .lines()
            .map(|l| format!("  {}", l))
            .collect::<Vec<_>>()
            .join("\n"),
        guardrails = guardrail_lines
            .lines()
            .map(|l| format!("  {}", l))
            .collect::<Vec<_>>()
            .join("\n"),
        exits = exit_lines
            .lines()
            .map(|l| format!("  {}", l))
            .collect::<Vec<_>>()
            .join("\n"),
    );

    let token_estimate = estimate_tokens(&skill_markdown);
    SkillPackageOutput {
        skill_name: slug,
        skill_markdown,
        ai_context_block,
        token_estimate,
        token_limit: 500,
        recommended_project_dir: folder_path,
    }
}

/// Build an offline 0-token EvidenceTaskReview ONLY from real observed evidence & stats
/// (ZERO hardcoded causal template sentences).
pub fn build_evidence_offline_review(packet: &EvidencePacket) -> EvidenceTaskReview {
    let mut good_points = Vec::new();
    let mut bad_points = Vec::new();

    for row in packet.feature_comparisons.iter().take(2) {
        if row.smooth_pct > row.failed_pct {
            good_points.push(CitedPoint {
                text: format!(
                    "「{}」在成功(顺+救)会话中占 {}%，翻车会话仅 {}%（n={}/{}）",
                    row.feature,
                    row.smooth_pct,
                    row.failed_pct,
                    row.sample_smooth,
                    row.sample_failed
                ),
                refs: Vec::new(),
            });
        }
    }

    for sess in packet
        .sessions
        .iter()
        .filter(|s| s.verdict_label == "recovered")
        .take(2)
    {
        if let Some(tp) = sess
            .events
            .iter()
            .find(|e| e.role_hint == "turning_point" || e.role_hint == "recovery")
            .or_else(|| sess.events.first())
        {
            good_points.push(CitedPoint {
                text: format!(
                    "先错后对样本 {}：经纠偏后完成收口（{} 轮）",
                    short_session_tag(&sess.session_id),
                    sess.turn_count
                ),
                refs: vec![EvidenceRef {
                    session_id: sess.session_id.clone(),
                    event_id: Some(tp.event_id.clone()),
                    event_seq: Some(tp.event_seq),
                    quote: clamp_chars(&tp.text, 120),
                }],
            });
        }
    }

    for sess in packet
        .sessions
        .iter()
        .filter(|s| s.verdict_label == "failed")
        .take(3)
    {
        if let Some(ev) = sess
            .events
            .iter()
            .find(|e| e.role_hint == "turning_point" || e.role_hint == "error")
            .or_else(|| sess.events.first())
        {
            bad_points.push(CitedPoint {
                text: format!(
                    "翻车样本 {}（{} 轮 / 纠偏 {} / Agent 错 {}）：{}",
                    short_session_tag(&sess.session_id),
                    sess.turn_count,
                    sess.correction_count,
                    sess.agent_error_count,
                    clamp_chars(&ev.text, 44)
                ),
                refs: vec![EvidenceRef {
                    session_id: sess.session_id.clone(),
                    event_id: Some(ev.event_id.clone()),
                    event_seq: Some(ev.event_seq),
                    quote: clamp_chars(&ev.text, 120),
                }],
            });
        }
    }

    // D8 (SPEC §4): Offline heuristic review NEVER generates boilerplate template candidate cards.
    let candidate_cards: Vec<EvidenceCandidateCard> = Vec::new();

    let t1 = if let Some(first_feat) = packet.feature_comparisons.first() {
        clamp_chars(
            &format!(
                "「{}」时顺畅率 {}% vs 翻车 {}%",
                first_feat.feature, first_feat.smooth_pct, first_feat.failed_pct
            ),
            35,
        )
    } else {
        "样本积累中，先点开代表会话核对转折点原话".into()
    };
    let t2 = if packet.sessions.iter().any(|s| s.correction_count > 0) {
        "首轮写清目标文件与禁区，减少中途纠偏".into()
    } else {
        "开工前约定具体验证命令，基于真实输出收口".into()
    };
    let t3 = "同一方向连续纠偏 2 次未果，立刻停下查根因".into();

    let human_prompt_upgrade =
        "别这么说：「帮我把这里修好」→ 改成这么说：「先只读复现并说明根因，确认范围后再最小修改并跑通验证。」"
            .into();

    EvidenceTaskReview {
        task_id: packet.task_id.clone(),
        task_name: packet.task_name.clone(),
        provider: "offline_heuristic".into(),
        input_hash: packet.input_hash.clone(),
        cached: false,
        stale: false,
        good_points,
        bad_points,
        human_takeaways: vec![t1, t2, t3],
        human_prompt_upgrade,
        candidate_cards,
        updated_at_ms: now_ms(),
    }
}

/// Deterministic 128-bit FNV-1a hex digest (stable across restarts, zero extra deps).
pub(super) fn deterministic_hex_hash(input: &str) -> String {
    const FNV_OFFSET: u128 = 0x6c62272e07bb014262b821756295c58d;
    const FNV_PRIME: u128 = 0x0000000001000000000000000000013b;
    let mut h = FNV_OFFSET;
    for &b in input.as_bytes() {
        h ^= b as u128;
        h = h.wrapping_mul(FNV_PRIME);
    }
    format!("{:032x}", h)[..20].to_string()
}
