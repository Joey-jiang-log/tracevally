use std::path::Path;

use core_model::{redact_text, SessionOutcome, SessionRecord};

use crate::home::role_meta;

use super::SubtaskExecutionMode;

// Pure helpers: slugs, percentiles, folder derivation, verdict & fact extraction
// ============================================================================

/// Strictly validate a skill directory slug:
/// non-empty, <=64 ASCII bytes, only `[a-z0-9-]`, starts and ends with `[a-z0-9]`.
pub fn is_valid_skill_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_alnum(bytes[0]) || !is_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|&b| is_alnum(b) || b == b'-')
}

/// Normalize arbitrary task/skill names into a strict `[a-z0-9-]` slug.
pub fn normalize_skill_slug(raw: &str, fallback_hint: Option<&str>) -> String {
    fn clean_one(input: &str) -> String {
        let mut out = String::with_capacity(input.len().min(48));
        let mut prev_dash = true;
        for ch in input.chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
                prev_dash = false;
            } else if !prev_dash {
                out.push('-');
                prev_dash = true;
            }
            if out.len() >= 48 {
                break;
            }
        }
        out.trim_matches('-').to_string()
    }

    let primary = clean_one(raw);
    if primary.len() >= 3 && is_valid_skill_slug(&primary) {
        return primary;
    }
    if let Some(hint) = fallback_hint {
        let secondary = clean_one(hint);
        if secondary.len() >= 3 && is_valid_skill_slug(&secondary) {
            return secondary;
        }
    }
    "task-workflow-skill".into()
}

/// Collapse whitespace and clamp string length strictly to `max_chars` Unicode scalar values.
pub fn clamp_chars(s: &str, max_chars: usize) -> String {
    let compact: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if max_chars == 0 {
        return String::new();
    }
    if compact.chars().count() <= max_chars {
        compact
    } else if max_chars == 1 {
        "…".into()
    } else {
        let mut out: String = compact.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

pub(super) fn clean_yaml_quoted(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('"', "'")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Derive a stable folder-based Task grouping key & human-readable Task name.
/// Folderless conversations group by role and are marked `is_folderless = true`.
pub fn derive_task_folder(s: &SessionRecord) -> (String, String, Option<String>) {
    if let Some(dir) = &s.directory {
        let trimmed = dir.trim().trim_end_matches('/');
        if !trimmed.is_empty() && trimmed != "/" {
            let base = Path::new(trimmed)
                .file_name()
                .and_then(|x| x.to_str())
                .unwrap_or(trimmed);
            if !base.is_empty() && base != "Users" {
                return (
                    format!("dir:{}", trimmed),
                    base.to_string(),
                    Some(trimmed.to_string()),
                );
            }
        }
    }

    if let Some(idx) = s.source_path.find("/.grok/sessions/") {
        let rest = &s.source_path[idx + "/.grok/sessions/".len()..];
        if let Some(seg) = rest.split('/').next() {
            let decoded = percent_decode(seg);
            let trimmed = decoded.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                let base = Path::new(trimmed)
                    .file_name()
                    .and_then(|x| x.to_str())
                    .unwrap_or(trimmed);
                if !base.is_empty() {
                    return (
                        format!("dir:{}", trimmed),
                        base.to_string(),
                        Some(trimmed.to_string()),
                    );
                }
            }
        }
    }

    if let Some(idx) = s.source_path.find("/.claude/projects/") {
        let rest = &s.source_path[idx + "/.claude/projects/".len()..];
        if let Some(seg) = rest.split('/').next() {
            if !seg.is_empty() {
                let pretty = seg
                    .trim_start_matches('-')
                    .rsplit('-')
                    .take(2)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("-");
                return (
                    format!("proj:{}", seg),
                    if pretty.is_empty() {
                        seg.to_string()
                    } else {
                        pretty
                    },
                    None,
                );
            }
        }
    }

    let role_id = s.cluster_id.as_deref().unwrap_or("general");
    let (role_title, _) = role_meta(role_id);
    (
        format!("role:{}", role_id),
        format!("{} · 无项目目录", role_title),
        None,
    )
}

/// Absolute paths a raw tool-call record writes to: `file_path` (Claude Code, Cursor), `Path` / `TargetFile`
/// (Antigravity, whose values are JSON-quoted twice) and `*** Add File:` / `*** Update File:` (Codex patches).
/// ponytail: a key scan, not a per-Agent parse; a read in the same record can slip in.
pub(crate) fn written_paths(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in [
        "\"file_path\"",
        "\"Path\"",
        "\"TargetFile\"",
        "*** Add File: ",
        "*** Update File: ",
    ] {
        let mut rest = raw;
        while let Some(i) = rest.find(key) {
            rest = &rest[i + key.len()..];
            let v = rest.trim_start_matches([':', ' ', '"', '\\']);
            let p = &v[..v.find(['"', '\\', '\n']).unwrap_or(v.len())];
            if p.len() > 1 && p.starts_with('/') && !out.iter().any(|x| x == p) {
                out.push(p.to_string());
            }
        }
    }
    out
}

pub fn is_interactive_session(s: &SessionRecord) -> bool {
    !s.is_subagent && s.session_kind == "interactive" && (s.turn_count + s.queued_count) > 0
}

pub fn classify_execution_mode(s: &SessionRecord) -> SubtaskExecutionMode {
    let verdict = effective_verdict_label(s);
    if verdict == "failed" || matches!(s.outcome, SessionOutcome::Unresolved) {
        return SubtaskExecutionMode::Unresolved;
    }
    if verdict == "recovered" {
        return SubtaskExecutionMode::ErrorRecovered;
    }
    if s.turn_count <= 1 && s.user_correction_count == 0 && s.agent_error_count == 0 {
        return SubtaskExecutionMode::OneShot;
    }
    if s.user_correction_count > 0 || s.user_interrupt_count > 0 {
        return SubtaskExecutionMode::HumanIterated;
    }
    if s.turn_count >= 2 && s.agent_error_count == 0 {
        return SubtaskExecutionMode::MultiTurnSmooth;
    }
    SubtaskExecutionMode::OneShot
}

pub fn effective_verdict_label(s: &SessionRecord) -> &'static str {
    if !is_interactive_session(s) {
        return "unknown";
    }
    match s.verdict_label.as_str() {
        "smooth" => "smooth",
        "recovered" => "recovered",
        "failed" => "failed",
        // `ongoing` too: still being worked on is not judged yet, for every count and success rate.
        _ => "unknown",
    }
}

pub fn effective_verdict_source(s: &SessionRecord) -> &'static str {
    match s.verdict_source.as_str() {
        "human" => "human",
        "llm" => "llm",
        _ => "rule",
    }
}

pub fn factual_verdict_reason(s: &SessionRecord) -> String {
    let label = effective_verdict_label(s);
    let source = effective_verdict_source(s);
    if source == "human" {
        return match label {
            "smooth" => "人工改判：顺利".into(),
            "recovered" => "人工改判：先错后对".into(),
            "failed" => "人工改判：翻车".into(),
            _ if s.verdict_label == "ongoing" => "人工改判：还在做".into(),
            _ => "人工改判：看不出".into(),
        };
    }
    if source == "llm" {
        return match label {
            "smooth" => "AI 判：顺利".into(),
            "recovered" => "AI 判：先错后对".into(),
            "failed" => "AI 判：翻车".into(),
            _ if s.verdict_label == "ongoing" => "AI 判：还在做".into(),
            _ => "AI 判：说不准".into(),
        };
    }
    match label {
        "smooth" => format!("{} 句收口，结尾确认且无新纠偏", s.turn_count.max(1)),
        "recovered" => {
            let fixes = s.user_correction_count + s.user_interrupt_count;
            if fixes > 0 {
                format!("经历 {} 次纠偏/打断后修复收口", fixes)
            } else {
                "中途遇阻后修复收口".into()
            }
        }
        "failed" => {
            let mut parts = Vec::new();
            if s.user_correction_count > 0 {
                parts.push(format!("纠偏 {} 次未解决", s.user_correction_count));
            }
            if s.agent_error_count > 0 {
                parts.push(format!("Agent 错 {} 次", s.agent_error_count));
            }
            if parts.is_empty() {
                "结尾未闭环或中途放弃".into()
            } else {
                parts.join(" · ")
            }
        }
        _ => "无明确强信号，暂不硬判".into(),
    }
}

pub(super) fn clean_session_duration_secs(started_at_ms: i64, ended_at_ms: i64) -> Option<i64> {
    if started_at_ms <= 0 || ended_at_ms <= started_at_ms {
        return None;
    }
    let secs = (ended_at_ms - started_at_ms) / 1000;
    if secs > 0 && secs <= 4 * 3600 {
        Some(secs)
    } else {
        None
    }
}

pub(super) fn effective_active_secs(s: &SessionRecord) -> i64 {
    if s.active_duration_secs > 0 {
        s.active_duration_secs
    } else {
        clean_session_duration_secs(s.started_at_ms, s.ended_at_ms).unwrap_or(0)
    }
}

pub(super) fn percentile_u64(values: &[u64], pct: f64) -> u64 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let idx = (((sorted.len() - 1) as f64) * pct).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub(super) fn percentile_i64(values: &[i64], pct: f64) -> i64 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let idx = (((sorted.len() - 1) as f64) * pct).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub(super) fn percentile_f64_1dp(values: &[i64], pct: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let idx = (((sorted.len() - 1) as f64) * pct).round() as usize;
    (sorted[idx.min(sorted.len() - 1)] as f64 * 10.0).round() / 10.0
}

pub(super) fn goal_mentions_file_path(goal: &str) -> bool {
    let g = goal.trim();
    if g.is_empty() {
        return false;
    }
    let exts = [
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".swift", ".md", ".json", ".toml", ".sql",
        ".css", ".html", ".sh", ".yaml", ".yml",
    ];
    g.contains('/') || exts.iter().any(|e| g.contains(e)) || g.contains('`')
}

pub(super) fn is_readonly_tool(tool_name: &str) -> bool {
    let t = tool_name.to_ascii_lowercase();
    t.contains("read")
        || t.contains("grep")
        || t.contains("glob")
        || t.contains("find")
        || t.contains("list")
        || t.contains("search")
        || t.contains("view")
        || t.contains("ls")
        || t.contains("inspect")
}

pub(crate) fn is_write_tool(tool_name: &str) -> bool {
    let t = tool_name.to_ascii_lowercase();
    t.contains("write")
        || t.contains("edit")
        || t.contains("patch")
        || t.contains("create")
        || t.contains("replace")
}

pub(super) fn looks_like_correction_text(text: &str) -> bool {
    let lc = text.to_ascii_lowercase();
    let signals = [
        "不对",
        "错了",
        "不是",
        "别改",
        "不要",
        "回滚",
        "撤销",
        "错了呀",
        "显示是错误",
        "还是不行",
        "依然报错",
        "又挂了",
        "重新",
        "搞错了",
        "漏了",
        "没修好",
        "还在",
        "wrong",
        "don't",
        "do not",
        "revert",
        "still broken",
        "not what i",
        "broken",
    ];
    signals.iter().any(|k| lc.contains(k))
}

/// Strip inline image/attachment bracket placeholders (e.g. `[Image: original 2612x...]`).
fn strip_inline_placeholders(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(s) = rest.find('[') {
        out.push_str(&rest[..s]);
        let after_l = &rest[s + 1..];
        let lower_prefix: String = after_l
            .chars()
            .take(12)
            .collect::<String>()
            .to_ascii_lowercase();
        let is_placeholder = lower_prefix.starts_with("image:")
            || lower_prefix.starts_with("image ")
            || lower_prefix.starts_with("attachment:")
            || lower_prefix.starts_with("request interrupted");
        if is_placeholder {
            if let Some(e) = after_l.find(']') {
                rest = &after_l[e + 1..];
                out.push(' ');
                continue;
            } else {
                // Unclosed truncated `[Image: original 2612x` at end of summary
                rest = "";
                break;
            }
        }
        out.push('[');
        rest = after_l;
    }
    out.push_str(rest);
    out
}

/// Detect tool dumps, JSON/YAML metadata, timestamps, exit codes, stack traces, or image placeholders
/// that should never pollute human-facing turning-point quotes or recurring correction samples.
pub fn is_noisy_quote(raw: &str) -> bool {
    let stripped = strip_inline_placeholders(raw);
    let compact: String = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() < 6 {
        return true;
    }
    let lc = compact.to_ascii_lowercase();

    // Strong noise prefixes / signatures
    let bad_prefixes = [
        "{",
        "[",
        "---",
        "#!/",
        "http/1.",
        "http/2",
        "exit code",
        "command exited",
        "created at:",
        "updated at:",
        "timestamp:",
        "stdout:",
        "stderr:",
        "traceback (",
        "diff --git",
        "@@ -",
        "select ",
        "insert ",
        "create table",
        "<command-",
        "<task-notification",
        "<system-reminder",
        "<local-command",
        "base directory for this skill",
        "tool_result",
        "error:",
        "warning:",
    ];
    if bad_prefixes.iter().any(|p| lc.starts_with(p)) {
        return true;
    }

    let bad_contains = [
        "command-metadata.json",
        "\"source_path\"",
        "\"byte_offset\"",
        "created at: 20",
        "exit code 1",
        "exit code 2",
        "exit code 127",
        "--- name:",
        "<command-name>",
        "<command-message>",
        "<system-reminder>",
        "<task-notification>",
        "traceback (most recent",
    ];
    if bad_contains.iter().any(|p| lc.contains(p)) {
        return true;
    }

    // Reject ISO-8601 timestamp blobs like `2026-12-09T08:12:34Z` dominating a short snippet
    if (lc.contains("2025-") || lc.contains("2026-") || lc.contains("2027-"))
        && lc.contains('t')
        && lc.contains(':')
        && compact.chars().count() < 90
    {
        let cjk_cnt = compact
            .chars()
            .filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c))
            .count();
        if cjk_cnt < 4 {
            return true;
        }
    }

    // Require meaningful natural prose density (reject raw code/JSON/CLI tables)
    let mut prose_chars = 0usize;
    let mut non_space = 0usize;
    let mut punct_or_digit = 0usize;
    for ch in compact.chars() {
        if ch.is_whitespace() {
            continue;
        }
        non_space += 1;
        if ('\u{4E00}'..='\u{9FFF}').contains(&ch) || ch.is_ascii_alphabetic() {
            prose_chars += 1;
        } else if ch.is_ascii_digit()
            || matches!(
                ch,
                '{' | '}' | '[' | ']' | ':' | ';' | '=' | '/' | '\\' | '|' | '<' | '>' | '"' | '\''
            )
        {
            punct_or_digit += 1;
        }
    }
    if prose_chars < 6 || non_space == 0 {
        return true;
    }
    if (punct_or_digit as f64 / non_space as f64) > 0.42 {
        return true;
    }
    false
}

/// Strip XML wrapper blocks (`<external_codex_apps_open_page>...</external_codex_apps_open_page>`,
/// `<system-reminder>...</system-reminder>`, etc.) and bare XML tag shells.
fn strip_xml_shells(raw: &str) -> String {
    let mut s = raw.to_string();
    // Strip paired metadata wrapper blocks completely
    for tag in [
        "external_codex_apps_open_page",
        "system-reminder",
        "task-notification",
        "command-name",
        "command-message",
        "command-args",
        "local-command-caveat",
        "local-command-stdout",
        "environment_context",
        "turn_aborted",
        "INSTRUCTIONS",
    ] {
        let open_prefix = format!("<{}", tag);
        let close_tag = format!("</{}>", tag);
        while let Some(start) = s.find(&open_prefix) {
            if let Some(rel_end) = s[start..].find(&close_tag) {
                let end = start + rel_end + close_tag.len();
                s.replace_range(start..end, " ");
            } else if let Some(rel_gt) = s[start..].find('>') {
                s.replace_range(start..=(start + rel_gt), " ");
            } else {
                break;
            }
        }
    }
    // Strip bare wrapper tags like `<user_request>`, `</user_request>`, `<context>`
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let after = &rest[lt + 1..];
        if let Some(gt) = after.find('>') {
            let inside = &after[..gt];
            let looks_like_xml_tag = !inside.is_empty()
                && inside.len() <= 48
                && !inside.contains(' ')
                && inside
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'/' | b':'));
            if looks_like_xml_tag {
                out.push(' ');
                rest = &after[gt + 1..];
                continue;
            }
        }
        out.push('<');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Markdown links read as their text: `[说明](https://…)` → `说明`, `![图](a.png)` → `图`, so neither the URL nor a
/// `file://` path reaches a card. A link cut off mid-URL loses the rest of the URL; any other `[` stays as it is.
fn unwrap_markdown_links(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(s) = rest.find('[') {
        let (before, after_l) = (&rest[..s], &rest[s + 1..]);
        let link = after_l.find(']').and_then(|e| {
            let text = &after_l[..e];
            let url = after_l[e + 1..].strip_prefix('(')?;
            let end = url
                .find(|c: char| c == ')' || c.is_whitespace())
                .unwrap_or(url.len());
            let next = url[end..].strip_prefix(')').unwrap_or(&url[end..]);
            (!text.contains('[')).then_some((text, next))
        });
        match link {
            Some((text, next)) => {
                out.push_str(before.strip_suffix('!').unwrap_or(before));
                out.push_str(text);
                rest = next;
            }
            None => {
                out.push_str(before);
                out.push('[');
                rest = after_l;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A home path (`/Users/alice/site/BRIEF.md`) reads as its file name (`BRIEF.md`), the home folder alone as `~`:
/// the redaction would otherwise drop the whole path and leave "Read and , plus …". A path ends where
/// core-model's home-path rule ends it: at whitespace or one of `,;:'"`)]`.
fn home_paths_to_file_names(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = ["/Users/", "/home/"]
        .iter()
        .filter_map(|p| rest.find(p))
        .min()
    {
        let (before, from) = rest.split_at(at);
        let end = from
            .find(|c: char| c.is_whitespace() || ",;:'\"`)]".contains(c))
            .unwrap_or(from.len());
        let parts: Vec<&str> = from[..end].split('/').filter(|s| !s.is_empty()).collect();
        out.push_str(before.strip_suffix("file://").unwrap_or(before));
        let name = if parts.len() > 2 {
            parts[parts.len() - 1]
        } else {
            "~"
        };
        out.push_str(name);
        rest = &from[end..];
    }
    out.push_str(rest);
    out
}

/// Clean human-facing goal / deliverable text: unwraps markdown links, names home paths by their file, redacts
/// secrets, strips XML shells, inline `[Image: ...]` placeholders, and leading URLs when substantive text follows.
pub fn clean_display_text(raw: &str, max_chars: usize) -> String {
    let redacted = redact_text(&home_paths_to_file_names(&unwrap_markdown_links(raw))).redacted;
    let no_xml = strip_xml_shells(&redacted);
    let no_img = strip_inline_placeholders(&no_xml);
    let compact: String = no_img.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut cleaned = compact.as_str();

    // Strip leading `http://...` / `https://...` URLs when followed by substantive human intent
    loop {
        let trimmed = cleaned.trim_start();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            if let Some(sp) = trimmed.find(char::is_whitespace) {
                let after = trimmed[sp..].trim();
                if after.chars().count() >= 4 {
                    cleaned = after;
                    continue;
                }
            }
        }
        break;
    }

    // Lightly clean markdown: emphasis prefixes, bold, code ticks, and `###` heading marks mid-text
    let mut owned = cleaned
        .trim_start_matches(['#', '>', '*', '-', ' '])
        .replace("**", "")
        .replace('`', "")
        .replace("<LOCAL_PATH>", "")
        .split_whitespace()
        .filter(|w| !w.chars().all(|c| c == '#'))
        .collect::<Vec<_>>()
        .join(" ");
    for prefix in ["中途纠偏：", "用户纠偏：", "纠偏："] {
        if let Some(rest) = owned.strip_prefix(prefix) {
            owned = rest.trim().to_string();
        }
    }
    clamp_chars(&owned, max_chars)
}

/// Normalize text for prefix/echo comparison (lowercase, strip whitespace & punctuation).
fn normalize_for_echo_check(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || ('\u{4E00}'..='\u{9FFF}').contains(c))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Returns true if a turning-point candidate merely echoes the opening `goal`
/// (e.g. shares the first 18 normalized chars or >=75% prefix overlap).
pub fn is_quote_echoing_goal(quote: &str, goal: &str) -> bool {
    let nq = normalize_for_echo_check(quote);
    let ng = normalize_for_echo_check(goal);
    if nq.is_empty() || ng.is_empty() {
        return false;
    }
    if nq == ng {
        return true;
    }
    let g18: String = ng.chars().take(18).collect();
    let q18: String = nq.chars().take(18).collect();
    if g18.chars().count() >= 8 && (nq.starts_with(&g18) || nq.contains(&g18)) {
        return true;
    }
    if q18.chars().count() >= 8 && (ng.starts_with(&q18) || ng.contains(&q18)) {
        return true;
    }
    let prefix_len = nq
        .chars()
        .zip(ng.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let min_len = nq.chars().count().min(ng.chars().count()).max(1);
    prefix_len >= 12 || (prefix_len as f64 / min_len as f64) >= 0.72
}

/// Sanitize and return a clean natural-language quote if it passes noise filtering.
pub fn clean_natural_quote(raw: &str, max_chars: usize) -> Option<String> {
    if is_noisy_quote(raw) {
        return None;
    }
    let cleaned = clean_display_text(raw, max_chars.max(120));
    if is_noisy_quote(&cleaned) {
        return None;
    }
    Some(clamp_chars(&cleaned, max_chars))
}

pub(super) fn short_session_tag(session_id: &str) -> String {
    let tail: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if tail.is_empty() {
        "#s".into()
    } else {
        format!("#{}", tail.to_ascii_lowercase())
    }
}
