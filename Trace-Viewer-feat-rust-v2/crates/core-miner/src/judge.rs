//! The farm's AI judge. You no longer remember what a session was for, so a fast model reads it for you:
//! your key lines and the Agent's last words, then calls it 成了 / 还在做 / 翻车 / 说不准 with a 0–100
//! score and the line of yours it rests on. The quote is taken from the session, never from the model.

use std::collections::HashSet;
use std::path::Path;

use core_store::tasks::{clamp_chars, AiVerdict, JudgeDigest};
use core_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::miner::MineError;
use crate::provider::{extract_json_object, fast_model_label, invoke_fast_json, ProviderKind};

/// Sessions per model call; the calls run side by side.
const JUDGE_BATCH: usize = 10;
/// At most this many sessions per run (one field); the rest wait for the next one.
pub const JUDGE_MAX: usize = 40;

#[derive(Debug, Clone, Serialize)]
pub struct JudgeRun {
    pub verdicts: Vec<AiVerdict>,
    pub provider: ProviderKind,
    /// The model asked for, e.g. `gpt-6.2-sol · ultrafast`.
    pub model: String,
    /// Batches that failed, with the provider's error; the others still count.
    pub errors: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawOutput {
    verdicts: Vec<RawVerdict>,
}

#[derive(Debug, Deserialize)]
struct RawVerdict {
    s: String,
    status: String,
    #[serde(default)]
    detour: bool,
    #[serde(default)]
    score: i64,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    cite: String,
}

fn judge_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["verdicts"],
        "properties": {
            "verdicts": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["s", "status", "detour", "score", "reason", "cite"],
                    "properties": {
                        "s": { "type": "string" },
                        "status": { "type": "string", "enum": ["done", "ongoing", "failed", "unclear"] },
                        "detour": { "type": "boolean" },
                        "score": { "type": "integer" },
                        "reason": { "type": "string" },
                        "cite": { "type": "string" }
                    }
                }
            }
        }
    })
}

fn judge_prompt(batch: &[JudgeDigest]) -> String {
    let data = serde_json::to_string(batch).unwrap_or_else(|_| "[]".into());
    format!(
        r#"你在帮一个人回看他和 AI 编程助手（Agent）的会话。他已经记不清每个会话在干什么，请你替他判断每个会话做得怎么样。

每个会话给了：他说的几句关键的话（开场、纠偏、打断、插话、收口、最后一句，每句有编号）、Agent 最后说的话、他一共说了几句（said）、纠偏次数（corrections）、打断次数（interrupts）、时长（minutes）。

要判断的是这个会话里，他这次要的事做得怎么样，不是整个项目有没有做完：项目以后还要接着做，不影响这个会话算 done。

对每个会话给出：
- status：
  - done：他这次要的做好了：他说了好、可以、谢谢，或者满意地接着提下一件事；或者 Agent 交付了，他没有再表示不满；
  - ongoing：会话停在半路，他这次要的还没做完：比如 Agent 卡住了、还在等他确认，或者他说先这样、回头再弄；
  - failed：他反复说不对、不好，最后没解决就结束了，或者放弃了；
  - unclear：只在材料确实不够时用，比如看不到 Agent 做了什么。
- detour：只对 done 有意义，中途被他纠偏或打断过、走了弯路才做成，填 true。
- score：0 到 100，他这次要的做成了多少、做得多好。他最后一句是不满或纠正、之后没再表态的，还没确认做好，score 不超过 60。
- reason：一句话说为什么，20 个字以内，写给他本人看：称呼他用「你」，称呼 AI 编程助手用「Agent」，用平实的中文，不用术语。计数说「句」，会话就说「会话」，不要用「轮」「场」「追问」「消息」「返工」这些词。
- cite：最能支撑你判断的那一句他说的话的编号（比如 S3.2）；没有合适的填空字符串。

只根据给出的材料判断，不要猜。每个会话输出一条，s 填会话编号。只返回 JSON：{{"verdicts":[{{"s":"S1","status":"done","detour":false,"score":80,"reason":"……","cite":"S1.3"}}]}}

会话：
{data}"#
    )
}

/// The model's calls checked against what it was shown: unknown or repeated sessions are dropped, the
/// score is clamped, and the quote is your own line, looked up by the cited key (none if the key is made up).
fn hydrate(batch: &[JudgeDigest], raw: &str) -> Result<Vec<AiVerdict>, serde_json::Error> {
    let out: RawOutput = serde_json::from_str(extract_json_object(raw))?;
    let mut seen = HashSet::new();
    let mut verdicts = Vec::new();
    for v in out.verdicts {
        let Some(d) = batch.iter().find(|d| d.key == v.s.trim()) else {
            continue;
        };
        if !seen.insert(d.key.as_str()) {
            continue;
        }
        let label = match (v.status.trim(), v.detour) {
            ("done", true) => "recovered",
            ("done", false) => "smooth",
            ("ongoing", _) => "ongoing",
            ("failed", _) => "failed",
            _ => "unknown",
        };
        let line = d.lines.iter().find(|l| l.key == v.cite.trim());
        verdicts.push(AiVerdict {
            session_id: d.session_id.clone(),
            label: label.into(),
            score: v.score.clamp(0, 100),
            reason: clamp_chars(v.reason.trim(), 40),
            quote: line.map(|l| l.text.clone()).unwrap_or_default(),
            event_id: line.map(|l| l.event_id.clone()).unwrap_or_default(),
        });
    }
    Ok(verdicts)
}

/// Reads the sessions (read-only) and asks the fast model, `JUDGE_BATCH` at a time and side by side.
/// Saving is the caller's (`Store::save_ai_verdicts`), under the server's write lock.
pub async fn judge_sessions(
    db_path: &Path,
    session_ids: &[String],
    preferred: ProviderKind,
) -> Result<JudgeRun, MineError> {
    let ids: Vec<String> = session_ids.iter().take(JUDGE_MAX).cloned().collect();
    let digests = Store::open(db_path)?.judge_digests(&ids)?;
    let mut set = tokio::task::JoinSet::new();
    for batch in digests.chunks(JUDGE_BATCH) {
        let batch = batch.to_vec();
        set.spawn(async move {
            let prompt = judge_prompt(&batch);
            let res = invoke_fast_json(Some(preferred), &prompt, judge_schema()).await;
            (batch, res)
        });
    }
    let mut verdicts = Vec::new();
    let mut errors = Vec::new();
    while let Some(joined) = set.join_next().await {
        let Ok((batch, res)) = joined else {
            errors.push("一批会话没判完（任务中断）".into());
            continue;
        };
        match res.map_err(|e| e.to_string()).and_then(|(raw, _)| {
            hydrate(&batch, &raw).map_err(|e| format!("AI 返回的格式不对：{e}"))
        }) {
            Ok(v) => verdicts.extend(v),
            Err(e) => errors.push(e),
        }
    }
    if verdicts.is_empty() && !errors.is_empty() {
        return Err(MineError::Provider(
            crate::provider::ProviderError::BadOutput(errors.join("；")),
        ));
    }
    Ok(JudgeRun {
        verdicts,
        provider: preferred,
        model: fast_model_label(preferred),
        errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_store::tasks::JudgeLine;

    fn digest(key: &str, sid: &str) -> JudgeDigest {
        JudgeDigest {
            key: key.into(),
            session_id: sid.into(),
            agent: "codex".into(),
            folder: "Traces".into(),
            said: 9,
            corrections: 1,
            interrupts: 0,
            minutes: 30,
            lines: vec![
                JudgeLine {
                    key: format!("{key}.1"),
                    kind: "开场".into(),
                    text: "帮我把首页改好看".into(),
                    event_id: format!("{sid}@1"),
                },
                JudgeLine {
                    key: format!("{key}.2"),
                    kind: "收口".into(),
                    text: "好的，就这样".into(),
                    event_id: format!("{sid}@2"),
                },
            ],
            agent_last: "改完了".into(),
        }
    }

    #[test]
    fn hydrate_keeps_known_sessions_and_takes_quotes_from_the_session() {
        let batch = vec![digest("S1", "a"), digest("S2", "b"), digest("S3", "c")];
        let raw = r#"Sure: {"verdicts":[
            {"s":"S1","status":"done","detour":true,"score":130,"reason":" 纠偏后做成了 ","cite":"S1.2"},
            {"s":"S2","status":"ongoing","detour":false,"score":40,"reason":"停在半路","cite":"S9.9"},
            {"s":"S1","status":"failed","detour":false,"score":0,"reason":"重复的","cite":""},
            {"s":"S7","status":"done","detour":false,"score":90,"reason":"没这个会话","cite":""},
            {"s":"S3","status":"maybe","detour":false,"score":-5,"reason":"","cite":"S3.1"}
        ]}"#;
        let v = hydrate(&batch, raw).unwrap();
        assert_eq!(v.len(), 3, "the repeat and the unknown session are dropped");
        assert_eq!(
            (v[0].session_id.as_str(), v[0].label.as_str(), v[0].score),
            ("a", "recovered", 100)
        );
        assert_eq!(v[0].reason, "纠偏后做成了");
        assert_eq!(
            (v[0].quote.as_str(), v[0].event_id.as_str()),
            ("好的，就这样", "a@2")
        );
        assert_eq!(
            (v[1].label.as_str(), v[1].quote.as_str()),
            ("ongoing", ""),
            "a made-up cite gives no quote"
        );
        assert_eq!(
            (v[2].label.as_str(), v[2].score),
            ("unknown", 0),
            "an unknown status is 说不准"
        );
        assert_eq!(v[2].quote, "帮我把首页改好看");
    }

    #[test]
    fn the_prompt_carries_the_line_keys_but_not_the_session_ids() {
        let p = judge_prompt(&[digest("S1", "secret-session-id")]);
        assert!(p.contains("\"S1.2\"") && p.contains("好的，就这样"));
        assert!(!p.contains("secret-session-id") && !p.contains("@2"));
    }
}
