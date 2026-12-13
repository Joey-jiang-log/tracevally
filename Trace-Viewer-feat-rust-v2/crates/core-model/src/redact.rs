use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

use crate::types::PlaybookBody;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RedactHit {
    pub rule: String,
    pub matched: String,
    pub replacement: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RedactDiff {
    pub original: String,
    pub redacted: String,
    pub hits: Vec<RedactHit>,
}

struct RedactRule {
    name: &'static str,
    regex: Regex,
    replacement: &'static str,
}

static RULES: LazyLock<Vec<RedactRule>> = LazyLock::new(|| {
    vec![
        RedactRule {
            name: "api_secret_token",
            regex: Regex::new(
                r"\b(?:sk-[A-Za-z0-9_-]{16,}|ghp_[A-Za-z0-9]{20,}|gho_[A-Za-z0-9]{20,}|xox[baprs]-[A-Za-z0-9-]{10,}|AIza[0-9A-Za-z_-]{30,}|Bearer\s+[A-Za-z0-9._-]{20,})\b",
            )
            .unwrap(),
            replacement: "<REDACTED_SECRET>",
        },
        RedactRule {
            name: "macos_home_path",
            regex: Regex::new(r#"/Users/[A-Za-z0-9._-]+(?:/[^\s,;:'"`)\]]+)*"#).unwrap(),
            replacement: "<LOCAL_PATH>",
        },
        RedactRule {
            name: "linux_home_path",
            regex: Regex::new(r#"/home/[A-Za-z0-9._-]+(?:/[^\s,;:'"`)\]]+)*"#).unwrap(),
            replacement: "<LOCAL_PATH>",
        },
        RedactRule {
            name: "email",
            regex: Regex::new(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b").unwrap(),
            replacement: "<EMAIL>",
        },
        RedactRule {
            name: "private_ip_port",
            regex: Regex::new(r"\b(?:10|192\.168|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}(?::\d{2,5})?\b").unwrap(),
            replacement: "<INTERNAL_IP>",
        },
        RedactRule {
            name: "uuid_session_id",
            regex: Regex::new(r"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b").unwrap(),
            replacement: "<SESSION_ID>",
        },
    ]
});

/// Local privacy redaction gate: used both before copying prompts out and before
/// any future community/Planet sharing.
pub fn redact_text(input: &str) -> RedactDiff {
    let mut current = input.to_string();
    let mut hits = Vec::new();
    for rule in RULES.iter() {
        let mut rule_hits = Vec::new();
        let replaced = rule.regex.replace_all(&current, |caps: &regex::Captures| {
            let m = caps.get(0).map(|x| x.as_str()).unwrap_or("").to_string();
            rule_hits.push(RedactHit {
                rule: rule.name.to_string(),
                matched: m,
                replacement: rule.replacement.to_string(),
            });
            rule.replacement
        });
        if !rule_hits.is_empty() {
            current = replaced.into_owned();
            hits.extend(rule_hits);
        }
    }
    RedactDiff {
        original: input.to_string(),
        redacted: current,
        hits,
    }
}

pub fn redact_playbook_card(body: &PlaybookBody) -> (PlaybookBody, Vec<RedactHit>) {
    let d1 = redact_text(&body.title);
    let d2 = redact_text(&body.when_to_use);
    let d3 = redact_text(&body.do_this);
    let d4 = redact_text(&body.avoid);
    let d5 = redact_text(&body.dont_use_when);
    let mut hits = Vec::new();
    hits.extend(d1.hits);
    hits.extend(d2.hits);
    hits.extend(d3.hits);
    hits.extend(d4.hits);
    hits.extend(d5.hits);
    (
        PlaybookBody {
            title: d1.redacted,
            when_to_use: d2.redacted,
            do_this: d3.redacted,
            avoid: d4.redacted,
            dont_use_when: d5.redacted,
        },
        hits,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_paths_secrets_and_emails() {
        let raw = "排查 /Users/liwentao/Desktop/secret/app.py 里的 sk-1234567890abcdef1234 报错并通知 alice@example.com";
        let diff = redact_text(raw);
        assert!(!diff.redacted.contains("liwentao"));
        assert!(!diff.redacted.contains("sk-1234"));
        assert!(!diff.redacted.contains("alice@example.com"));
        assert_eq!(diff.hits.len(), 3);
    }
}
