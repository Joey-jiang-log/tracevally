use jieba_rs::Jieba;
use std::collections::HashSet;
use std::sync::LazyLock;

static JIEBA: LazyLock<Jieba> = LazyLock::new(Jieba::new);

static STOPWORDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        // English boilerplate
        "the",
        "and",
        "for",
        "with",
        "that",
        "this",
        "from",
        "have",
        "will",
        "into",
        "your",
        "are",
        "was",
        "were",
        "been",
        "not",
        "but",
        "can",
        "all",
        "any",
        "one",
        "out",
        "use",
        "using",
        "used",
        "when",
        "then",
        "also",
        "just",
        "only",
        "more",
        "some",
        "what",
        "how",
        "why",
        "please",
        "help",
        "make",
        "need",
        "want",
        "check",
        "look",
        "file",
        "code",
        "trace",
        "traces",
        "agent",
        "https",
        "http",
        "www",
        "com",
        "true",
        "false",
        "null",
        // Chinese generic filler
        "我们",
        "你们",
        "他们",
        "这个",
        "那个",
        "一个",
        "一下",
        "一些",
        "已经",
        "可以",
        "需要",
        "应该",
        "进行",
        "通过",
        "使用",
        "时候",
        "因为",
        "所以",
        "如果",
        "但是",
        "还是",
        "或者",
        "没有",
        "不是",
        "就是",
        "然后",
        "现在",
        "这里",
        "那里",
        "什么",
        "怎么",
        "为什么",
        "帮我",
        "请你",
        "一下吧",
        "好吧",
        "谢谢",
        "目前",
        "直接",
        "继续",
    ]
    .into_iter()
    .collect()
});

#[derive(Debug, Clone)]
pub struct TokenizedText {
    /// Ordered sequence of meaningful tokens (preserves adjacency for phrase checking!).
    pub ordered: Vec<String>,
    /// Unique set of tokens for IDF / coverage math.
    pub unique: HashSet<String>,
    /// Adjacent word bigrams (`"term_a\u{1f}term_b"`) for Hivemind's phrase gate.
    pub phrases: HashSet<String>,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
    )
}

fn clean_token(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim_matches(|c: char| !c.is_alphanumeric() && !is_cjk(c) && c != '_' && c != '-')
        .to_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let has_cjk = trimmed.chars().any(is_cjk);
    if has_cjk {
        if trimmed.chars().count() < 2 {
            return None;
        }
    } else if trimmed.len() < 2 {
        return None;
    }
    if STOPWORDS.contains(trimmed.as_str()) {
        return None;
    }
    // Filter pure short digits (keep error codes like 503 / 404 / 429)
    if trimmed.chars().all(|c| c.is_ascii_digit()) && trimmed.len() != 3 {
        return None;
    }
    Some(trimmed)
}

/// Bilingual tokenizer: uses `jieba-rs` for natural Chinese word boundaries while preserving
/// English identifiers, error codes (503/404), and dotted/underscored symbols.
pub fn tokenize_query(text: &str) -> TokenizedText {
    let mut ordered = Vec::new();
    for raw in JIEBA.cut_for_search(text, true) {
        if let Some(tok) = clean_token(raw) {
            // Avoid consecutive duplicates from jieba search-mode sub-token expansion
            if ordered.last().map(|s: &String| s.as_str()) != Some(tok.as_str()) {
                ordered.push(tok);
            }
        }
    }
    let unique: HashSet<String> = ordered.iter().cloned().collect();
    let mut phrases = HashSet::new();
    for win in ordered.windows(2) {
        if win[0] != win[1] {
            phrases.insert(format!("{}\x1f{}", win[0], win[1]));
        }
    }
    TokenizedText {
        ordered,
        unique,
        phrases,
    }
}

/// Produce a space-delimited token stream ideal for SQLite FTS5 indexing (exact bilingual match).
pub fn tokenize_for_fts(text: &str) -> String {
    tokenize_query(text).ordered.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_chinese_and_english_error_codes() {
        let t = tokenize_query("排查本地接口 503 超时问题，怀疑 Cursor state.vscdb 阻塞导致");
        assert!(t.unique.contains("503"));
        assert!(t.unique.contains("超时"));
        assert!(t.unique.contains("cursor"));
        assert!(t.unique.contains("阻塞"));
        assert!(!t.phrases.is_empty());
    }
}
