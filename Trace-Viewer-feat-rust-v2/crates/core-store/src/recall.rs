use std::collections::{HashMap, HashSet};
use std::time::Instant;

use core_model::{
    now_ms, redact_text, tokenize_query, PlaybookBody, PlaybookCard, PlaybookEvidence,
    PlaybookStatus, RecallVerdict, SessionOutcome, SessionRecord,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::db::{Store, StoreError};

/// Conservative token estimator for CJK + English mixed markdown (`<=300` profile / `<=500` SKILL.md).
pub fn estimate_tokens(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut ascii_words = 0usize;
    let mut in_word = false;
    for ch in text.chars() {
        if ('\u{4E00}'..='\u{9FFF}').contains(&ch)
            || ('\u{3400}'..='\u{4DBF}').contains(&ch)
            || ('\u{3000}'..='\u{303F}').contains(&ch)
            || ('\u{FF00}'..='\u{FFEF}').contains(&ch)
        {
            cjk += 1;
            in_word = false;
        } else if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            if !in_word {
                ascii_words += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    cjk + ((ascii_words as f64) * 1.3).ceil() as usize
}

/// Wilson score 95% confidence interval (`z = 1.96`) returned in `[0.0, 1.0]`.
pub fn wilson_bounds(successes: usize, total: usize) -> (f64, f64) {
    if total == 0 {
        return (0.0, 0.0);
    }
    let n = total as f64;
    let p = (successes.min(total) as f64) / n;
    let z = 1.96_f64;
    let z2 = z * z;
    let denom = 1.0 + z2 / n;
    let center = (p + z2 / (2.0 * n)) / denom;
    let margin = (z * ((p * (1.0 - p) + z2 / (4.0 * n)) / n).sqrt()) / denom;
    (
        (center - margin).clamp(0.0, 1.0),
        (center + margin).clamp(0.0, 1.0),
    )
}

/// Wilson 95% lower bound in `[0.0, 1.0]` used for proven promotion & cautious ranking.
pub fn wilson_lower_bound(successes: usize, total: usize) -> f64 {
    wilson_bounds(successes, total).0
}

/// Wilson 95% interval rounded to integer percentages `[0..=100]`.
pub fn wilson_interval_pct(successes: usize, total: usize) -> (u8, u8) {
    let (lo, hi) = wilson_bounds(successes, total);
    ((lo * 100.0).round() as u8, (hi * 100.0).round() as u8)
}

/// Positive searchable text of a Playbook card — strictly EXCLUDES `dont_use_when`
/// so exclusion boundaries can never contribute positive BM25 / FTS recall scores.
pub fn positive_playbook_text(body: &PlaybookBody) -> String {
    format!(
        "{} {} {} {}",
        body.title, body.when_to_use, body.do_this, body.avoid
    )
}

/// Hivemind-inspired 4-gate relevance thresholds (local BM25, zero embeddings).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateConfig {
    /// Minimum distinct shared tokens (Hivemind default: 3 for failure/prompt auto-triggers).
    pub min_matched_terms: usize,
    /// Minimum IDF-weighted coverage of query terms (Hivemind default: 0.45).
    pub min_idf_coverage: f64,
    /// Minimum IDF value required on at least one shared term (filters generic words).
    pub rare_idf_threshold: f64,
    /// Minimum shared adjacent word pairs (Hivemind default: 2).
    pub min_phrase_matches: usize,
}

impl GateConfig {
    pub fn strict_error_trigger() -> Self {
        Self {
            min_matched_terms: 3,
            min_idf_coverage: 0.45,
            rare_idf_threshold: 1.35,
            min_phrase_matches: 2,
        }
    }

    pub fn interactive_search() -> Self {
        Self {
            min_matched_terms: 2,
            min_idf_coverage: 0.35,
            rare_idf_threshold: 1.15,
            min_phrase_matches: 1,
        }
    }
}

impl Default for GateConfig {
    fn default() -> Self {
        Self::interactive_search()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateReport {
    pub passed: bool,
    pub matched_terms: Vec<String>,
    pub idf_coverage: f64,
    pub max_term_idf: f64,
    pub has_rare_term: bool,
    pub phrase_matches: usize,
    pub fail_reasons: Vec<String>,
    #[serde(default)]
    pub not_when_vetoed: bool,
    #[serde(default)]
    pub not_when_matched: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybookHit {
    pub card: PlaybookCard,
    pub evidence: Vec<PlaybookEvidence>,
    pub score: f64,
    pub gate: GateReport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionHit {
    pub session: SessionRecord,
    pub score: f64,
    pub gate: GateReport,
    pub matched_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallQuery {
    pub text: String,
    /// Multi-collection filter (`["local"]` today, `["local", "planet:..."]` in future).
    pub collections: Vec<String>,
    pub limit_playbooks: usize,
    pub limit_sessions: usize,
    pub gate: GateConfig,
    /// Include non-gate-passing lower-confidence results for interactive human browsing.
    pub include_below_gate: bool,
}

impl RecallQuery {
    pub fn local_interactive(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            collections: vec!["local".to_string()],
            limit_playbooks: 5,
            limit_sessions: 6,
            gate: GateConfig::interactive_search(),
            include_below_gate: true,
        }
    }

    pub fn local_auto_trigger(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            collections: vec!["local".to_string()],
            limit_playbooks: 2,
            limit_sessions: 3,
            gate: GateConfig::strict_error_trigger(),
            include_below_gate: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallResponse {
    pub query: String,
    pub elapsed_ms: f64,
    pub query_terms: Vec<String>,
    pub playbooks: Vec<PlaybookHit>,
    pub sessions: Vec<SessionHit>,
    /// Ready-to-copy <250-word redacted starter snippet compiled from top gate-passed playbooks.
    pub copy_snippet: String,
    pub copy_snippet_redaction_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReconcileReport {
    pub checked: usize,
    pub resolved_no_rework: usize,
    pub resolved_reworked: usize,
    pub promoted_to_proven: Vec<String>,
    pub retired_to_archived: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecallStatsSummary {
    pub hits_7d: i64,
    pub shadow_hits_7d: i64,
    pub active_hits_7d: i64,
    pub saved_7d: i64,
    pub false_triggers_7d: i64,
    pub shadow_ready_to_promote: i64,
    pub total_outcomes: i64,
}

fn build_fts_or_query(terms: &[String]) -> String {
    terms
        .iter()
        .take(24)
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" OR ")
}

fn evaluate_gates(
    query_terms: &HashSet<String>,
    query_phrases: &HashSet<String>,
    doc_terms: &HashSet<String>,
    doc_phrases: &HashSet<String>,
    idf_map: &HashMap<String, f64>,
    cfg: &GateConfig,
) -> (GateReport, f64) {
    let mut matched: Vec<String> = query_terms.intersection(doc_terms).cloned().collect();
    matched.sort();

    let total_query_idf: f64 = query_terms
        .iter()
        .map(|t| idf_map.get(t).copied().unwrap_or(1.5))
        .sum::<f64>()
        .max(1e-6);

    let matched_idf: f64 = matched
        .iter()
        .map(|t| idf_map.get(t).copied().unwrap_or(1.5))
        .sum();

    let idf_coverage = matched_idf / total_query_idf;
    let max_term_idf = matched
        .iter()
        .map(|t| idf_map.get(t).copied().unwrap_or(1.5))
        .fold(0.0_f64, f64::max);
    let has_rare_term = max_term_idf >= cfg.rare_idf_threshold;
    let phrase_matches = query_phrases.intersection(doc_phrases).count();

    // Adapt phrase requirement cleanly when the user types a 1-2 word short query
    let eff_min_terms = cfg.min_matched_terms.min(query_terms.len().max(1));
    let eff_min_phrases = if query_phrases.is_empty() {
        0
    } else {
        cfg.min_phrase_matches.min(query_phrases.len())
    };

    let mut fail_reasons = Vec::new();
    if matched.len() < eff_min_terms {
        fail_reasons.push(format!("命中词数 {} < {}", matched.len(), eff_min_terms));
    }
    if idf_coverage < cfg.min_idf_coverage {
        fail_reasons.push(format!(
            "权重覆盖 {:.0}% < {:.0}%",
            idf_coverage * 100.0,
            cfg.min_idf_coverage * 100.0
        ));
    }
    if !has_rare_term {
        fail_reasons.push("缺少区分度高的具体词".to_string());
    }
    if phrase_matches < eff_min_phrases {
        fail_reasons.push(format!("短语匹配 {} < {}", phrase_matches, eff_min_phrases));
    }

    let passed = fail_reasons.is_empty();
    let bm25_like = matched_idf + (phrase_matches as f64) * 0.75 + idf_coverage * 2.0;

    (
        GateReport {
            passed,
            matched_terms: matched,
            idf_coverage: (idf_coverage * 1000.0).round() / 1000.0,
            max_term_idf: (max_term_idf * 100.0).round() / 100.0,
            has_rare_term,
            phrase_matches,
            fail_reasons,
            not_when_vetoed: false,
            not_when_matched: Vec::new(),
        },
        bm25_like,
    )
}

/// Evaluate `dont_use_when` strictly as a VETO / DEMOTION gate (never positive recall).
/// Returns `(hard_veto, matched_exclusion_terms, score_multiplier)`.
fn evaluate_not_when_veto(
    query_terms: &HashSet<String>,
    query_phrases: &HashSet<String>,
    positive_terms: &HashSet<String>,
    positive_phrases: &HashSet<String>,
    dont_use_when: &str,
    idf_map: &HashMap<String, f64>,
) -> (bool, Vec<String>, f64) {
    let trimmed = dont_use_when.trim();
    if trimmed.is_empty() {
        return (false, Vec::new(), 1.0);
    }
    let neg_tok = tokenize_query(trimmed);
    if neg_tok.unique.is_empty() {
        return (false, Vec::new(), 1.0);
    }

    let neg_only_terms: HashSet<String> =
        neg_tok.unique.difference(positive_terms).cloned().collect();
    let mut matched_neg: Vec<String> = query_terms.intersection(&neg_only_terms).cloned().collect();
    matched_neg.sort();

    let neg_only_phrases: HashSet<String> = neg_tok
        .phrases
        .difference(positive_phrases)
        .cloned()
        .collect();
    let matched_neg_phrases = query_phrases.intersection(&neg_only_phrases).count();

    if matched_neg.is_empty() && matched_neg_phrases == 0 {
        return (false, Vec::new(), 1.0);
    }

    let max_neg_idf = matched_neg
        .iter()
        .map(|t| idf_map.get(t).copied().unwrap_or(1.5))
        .fold(0.0_f64, f64::max);
    let neg_cov = matched_neg.len() as f64 / neg_only_terms.len().max(1) as f64;

    let hard_veto = matched_neg_phrases >= 1
        || matched_neg.len() >= 2
        || (matched_neg.len() == 1 && neg_cov >= 0.45 && max_neg_idf >= 1.15);

    if hard_veto {
        (true, matched_neg, 0.15)
    } else {
        // Soft demotion when a single exclusion term overlaps weakly
        (false, matched_neg, 0.65)
    }
}

impl Store {
    /// Execute local `<5ms` BM25 + Hivemind 4-Gate + Not-When veto recall across `playbooks` and `sessions`.
    pub fn recall(&self, req: &RecallQuery) -> Result<RecallResponse, StoreError> {
        let start = Instant::now();
        let qtok = tokenize_query(&req.text);
        if qtok.unique.is_empty() {
            return Ok(RecallResponse {
                query: req.text.clone(),
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
                query_terms: Vec::new(),
                playbooks: Vec::new(),
                sessions: Vec::new(),
                copy_snippet: String::new(),
                copy_snippet_redaction_count: 0,
            });
        }

        let fts_expr = build_fts_or_query(&qtok.ordered);

        // 1) Candidate playbooks via FTS5 (positive fields only)
        let mut pb_candidates = self.fts_playbook_candidates(&fts_expr, &req.collections, 64)?;
        // Fallback small scan if FTS matched 0 on tiny local library (< 80 cards)
        if pb_candidates.is_empty() {
            let all = self.list_playbooks(&req.collections, None, 80)?;
            pb_candidates = all
                .into_iter()
                .filter(|c| c.status != PlaybookStatus::Archived)
                .collect();
        }

        // Compute IDF across local corpus (sessions + positive playbook fields only)
        let total_docs = (self.count_sessions()? + pb_candidates.len() as i64).max(1) as f64;
        let mut df_map: HashMap<String, usize> = HashMap::new();
        let mut pb_tokenized = Vec::with_capacity(pb_candidates.len());
        for card in pb_candidates {
            let tok = tokenize_query(&positive_playbook_text(&card.body));
            for term in &tok.unique {
                *df_map.entry(term.clone()).or_insert(0) += 1;
            }
            pb_tokenized.push((card, tok));
        }

        // 2) Candidate sessions via FTS5
        let sess_candidates = self.fts_session_candidates(&fts_expr, 80)?;
        let mut sess_tokenized = Vec::with_capacity(sess_candidates.len());
        for s in sess_candidates {
            let mut text = s.clean_goal.clone();
            if let Some(d) = &s.digest {
                text.push(' ');
                text.push_str(&d.summary);
                text.push(' ');
                text.push_str(&d.key_turning_point);
                for ef in &d.errors_and_fixes {
                    text.push(' ');
                    text.push_str(&ef.error_signal);
                    text.push(' ');
                    text.push_str(&ef.fix_action);
                }
            }
            let tok = tokenize_query(&text);
            for term in &tok.unique {
                *df_map.entry(term.clone()).or_insert(0) += 1;
            }
            sess_tokenized.push((s, tok));
        }

        let corpus_n = (pb_tokenized.len() + sess_tokenized.len()).max(2) as f64;
        let effective_n = total_docs.min(corpus_n * 8.0).max(corpus_n);
        let idf_map: HashMap<String, f64> = qtok
            .unique
            .iter()
            .map(|t| {
                let df = *df_map.get(t).unwrap_or(&0) as f64;
                let idf = ((effective_n - df + 0.5) / (df + 0.5) + 1.0).ln().max(0.5);
                (t.clone(), idf)
            })
            .collect();

        // Score playbooks with Hivemind 4-gate + Not-When Veto + verification quality multiplier
        let mut playbook_hits = Vec::new();
        for (card, tok) in pb_tokenized {
            if card.status == PlaybookStatus::Archived {
                continue;
            }
            let (mut gate, raw_score) = evaluate_gates(
                &qtok.unique,
                &qtok.phrases,
                &tok.unique,
                &tok.phrases,
                &idf_map,
                &req.gate,
            );
            if gate.matched_terms.is_empty() {
                continue;
            }

            let (vetoed, neg_matched, neg_mult) = evaluate_not_when_veto(
                &qtok.unique,
                &qtok.phrases,
                &tok.unique,
                &tok.phrases,
                &card.body.dont_use_when,
                &idf_map,
            );
            if vetoed {
                gate.passed = false;
                gate.not_when_vetoed = true;
                gate.not_when_matched = neg_matched.clone();
                let tag = if neg_matched.is_empty() {
                    "短语命中".to_string()
                } else {
                    neg_matched.join(" / ")
                };
                gate.fail_reasons
                    .push(format!("命中不适用边界（Not-When 否决：{}）", tag));
            } else if !neg_matched.is_empty() {
                gate.not_when_matched = neg_matched;
            }

            if !gate.passed && !req.include_below_gate {
                continue;
            }
            let status_boost = match card.status {
                PlaybookStatus::Proven => 1.35,
                PlaybookStatus::Confirmed => 1.18,
                PlaybookStatus::Candidate => 1.0,
                PlaybookStatus::Archived => 0.0,
            };
            let total_reuses = (card.reuse_count + card.peer_reuse_count).max(0) as usize;
            let total_no_rework =
                (card.no_rework_count + card.peer_no_rework_count).max(0) as usize;
            let verify_boost = if total_reuses > 0 {
                1.0 + 0.30 * wilson_lower_bound(total_no_rework, total_reuses)
            } else {
                1.0
            };
            let score =
                ((raw_score * status_boost * verify_boost * neg_mult) * 100.0).round() / 100.0;
            let evidence = self.get_playbook_evidence(&card.card_id)?;
            playbook_hits.push(PlaybookHit {
                card,
                evidence,
                score,
                gate,
            });
        }
        playbook_hits.sort_by(|a, b| {
            b.gate
                .passed
                .cmp(&a.gate.passed)
                .then_with(|| a.gate.not_when_vetoed.cmp(&b.gate.not_when_vetoed))
                .then_with(|| b.score.total_cmp(&a.score))
        });
        playbook_hits.truncate(req.limit_playbooks);

        // Score sessions
        let mut session_hits = Vec::new();
        for (session, tok) in sess_tokenized {
            let (gate, raw_score) = evaluate_gates(
                &qtok.unique,
                &qtok.phrases,
                &tok.unique,
                &tok.phrases,
                &idf_map,
                &req.gate,
            );
            if gate.matched_terms.is_empty() {
                continue;
            }
            if !gate.passed && !req.include_below_gate {
                continue;
            }
            let outcome_boost = match session.outcome {
                SessionOutcome::Recovered => 1.25,
                SessionOutcome::Smooth => 1.15,
                SessionOutcome::Unresolved => 0.95,
                SessionOutcome::Unknown => 0.9,
            };
            let matched_errors = session
                .digest
                .as_ref()
                .map(|d| {
                    d.errors_and_fixes
                        .iter()
                        .map(|ef| format!("{} -> {}", ef.error_signal, ef.fix_action))
                        .collect()
                })
                .unwrap_or_default();
            let score = ((raw_score * outcome_boost) * 100.0).round() / 100.0;
            session_hits.push(SessionHit {
                session,
                score,
                gate,
                matched_errors,
            });
        }
        session_hits.sort_by(|a, b| {
            b.gate
                .passed
                .cmp(&a.gate.passed)
                .then_with(|| b.score.total_cmp(&a.score))
        });
        session_hits.truncate(req.limit_sessions);

        // Build compact <250-word redacted starter prompt ONLY from non-vetoed confident playbooks (max 2)
        let mut snippet_parts = Vec::new();
        for hit in playbook_hits
            .iter()
            .filter(|h| !h.gate.not_when_vetoed)
            .take(2)
        {
            if hit.gate.passed || hit.gate.idf_coverage >= 0.35 {
                snippet_parts.push(hit.card.body.to_prompt_snippet());
            }
        }
        let raw_snippet = if snippet_parts.is_empty() {
            String::new()
        } else {
            format!("【开工前避坑参考】\n{}", snippet_parts.join("\n\n"))
        };
        let red = redact_text(&raw_snippet);

        Ok(RecallResponse {
            query: req.text.clone(),
            elapsed_ms: (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
            query_terms: qtok.ordered,
            playbooks: playbook_hits,
            sessions: session_hits,
            copy_snippet: red.redacted,
            copy_snippet_redaction_count: red.hits.len(),
        })
    }

    /// 24-hour closed-loop outcome reconciliation for injected / shadow-matched cards:
    /// 1. Matches each pending `recall_outcomes` row (`outcome='unknown'`) to its `follow_up_session_id`
    ///    (either already linked by hook, or discovered within 24h on the same topic).
    /// 2. Checks whether that follow-up session suffered corrections/failure OR was reopened on the
    ///    same topic within 24h after ending.
    /// 3. Writes back `no_rework` / `reworked`, updates card reuse counters, promotes cards whose
    ///    Wilson 95% lower bound crosses threshold to `proven`, and retires cards failing 3 times in a row.
    pub fn reconcile_recall_outcomes(&mut self) -> Result<ReconcileReport, StoreError> {
        let now = now_ms();
        let lookback_ms = 14_i64 * 24 * 3600 * 1000;
        let window_24h_ms = 24_i64 * 3600 * 1000;

        #[derive(Debug)]
        struct PendingRow {
            id: String,
            card_id: String,
            query_text: String,
            follow_up_session_id: Option<String>,
            created_at_ms: i64,
        }

        let pending: Vec<PendingRow> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT id, card_id, query_text, follow_up_session_id, created_at_ms
                 FROM recall_outcomes
                 WHERE outcome = 'unknown' AND created_at_ms >= ?1
                 ORDER BY created_at_ms ASC LIMIT 200",
            )?;
            let rows = stmt.query_map([now - lookback_ms], |r| {
                Ok(PendingRow {
                    id: r.get(0)?,
                    card_id: r.get(1)?,
                    query_text: r.get(2)?,
                    follow_up_session_id: r.get(3)?,
                    created_at_ms: r.get(4)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };

        if pending.is_empty() {
            return Ok(ReconcileReport::default());
        }

        let sessions = self.list_sessions(&crate::db::SessionFilter {
            include_subagents: false,
            since_ms: Some(now - lookback_ms - window_24h_ms),
            limit: 2000,
            ..Default::default()
        })?;
        let sess_by_id: HashMap<&str, &SessionRecord> = sessions
            .iter()
            .map(|s| (s.session_id.as_str(), s))
            .collect();
        let sess_tokens: HashMap<&str, HashSet<String>> = sessions
            .iter()
            .map(|s| (s.session_id.as_str(), tokenize_query(&s.clean_goal).unique))
            .collect();

        let mut report = ReconcileReport {
            checked: pending.len(),
            ..Default::default()
        };
        let mut updates: Vec<(String, String, String, RecallVerdict)> = Vec::new();
        let mut touched_cards: HashSet<String> = HashSet::new();

        for row in pending {
            let q_terms = tokenize_query(&row.query_text).unique;

            // Find the target follow-up session (explicitly attached by hook, or matching topic within 24h)
            let matched_sess: Option<&SessionRecord> = row
                .follow_up_session_id
                .as_deref()
                .and_then(|sid| sess_by_id.get(sid).copied())
                .or_else(|| {
                    sessions
                        .iter()
                        .filter(|s| {
                            s.ended_at_ms >= row.created_at_ms
                                && s.started_at_ms <= row.created_at_ms + window_24h_ms
                                && s.turn_count > 0
                        })
                        .filter(|s| {
                            if q_terms.is_empty() {
                                return false;
                            }
                            let st = sess_tokens
                                .get(s.session_id.as_str())
                                .map(|x| x.intersection(&q_terms).count())
                                .unwrap_or(0);
                            st >= 2.min(q_terms.len())
                        })
                        .min_by_key(|s| (s.started_at_ms - row.created_at_ms).abs())
                });

            let Some(sess) = matched_sess else {
                continue;
            };

            // Check signal 1: session itself had user correction or ended failed/unresolved
            let session_had_friction = sess.verdict_label == "failed"
                || sess.user_correction_count > 0
                || matches!(sess.outcome, SessionOutcome::Unresolved);

            // Check signal 2: same topic reopened within 24h after this session ended
            let target_terms = sess_tokens
                .get(sess.session_id.as_str())
                .filter(|t| !t.is_empty())
                .unwrap_or(&q_terms);
            let reopened_within_24h = sessions.iter().any(|other| {
                other.session_id != sess.session_id
                    && other.started_at_ms > sess.ended_at_ms
                    && other.started_at_ms <= sess.ended_at_ms + window_24h_ms
                    && other.turn_count > 0
                    && other.directory == sess.directory
                    && !target_terms.is_empty()
                    && sess_tokens
                        .get(other.session_id.as_str())
                        .map(|ot| {
                            ot.intersection(target_terms).count() >= 2.min(target_terms.len())
                        })
                        .unwrap_or(false)
            });

            let verdict = if session_had_friction || reopened_within_24h {
                report.resolved_reworked += 1;
                RecallVerdict::Reworked
            } else {
                report.resolved_no_rework += 1;
                RecallVerdict::NoRework
            };

            touched_cards.insert(row.card_id.clone());
            updates.push((row.id, row.card_id, sess.session_id.clone(), verdict));
        }

        if updates.is_empty() {
            return Ok(report);
        }

        let tx = self.conn_mut().transaction()?;
        for (oid, _card_id, follow_sid, verdict) in &updates {
            tx.execute(
                "UPDATE recall_outcomes SET follow_up_session_id = ?2, outcome = ?3 WHERE id = ?1",
                params![oid, follow_sid, verdict.as_str()],
            )?;
        }

        // Recompute exact resolved counters & evaluate promotion/retirement per touched card
        for card_id in touched_cards {
            let (resolved_total, resolved_ok): (i64, i64) = tx.query_row(
                "SELECT COUNT(*), COALESCE(SUM(CASE WHEN outcome = 'no_rework' THEN 1 ELSE 0 END), 0)
                 FROM recall_outcomes
                 WHERE card_id = ?1 AND outcome IN ('no_rework', 'reworked')",
                [&card_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            tx.execute(
                "UPDATE playbooks
                 SET reuse_count = ?2,
                     no_rework_count = ?3,
                     updated_at_ms = ?4
                 WHERE card_id = ?1",
                params![&card_id, resolved_total, resolved_ok, now],
            )?;

            let status_str: Option<String> = tx
                .query_row(
                    "SELECT status FROM playbooks WHERE card_id = ?1",
                    [&card_id],
                    |r| r.get(0),
                )
                .ok();
            let Some(status_str) = status_str else {
                continue;
            };
            if status_str == "archived" {
                continue;
            }

            // Check last 3 resolved outcomes for consecutive failures
            let mut recent_stmt = tx.prepare(
                "SELECT outcome FROM recall_outcomes
                 WHERE card_id = ?1 AND outcome IN ('no_rework', 'reworked')
                 ORDER BY created_at_ms DESC LIMIT 3",
            )?;
            let recent: Vec<String> = recent_stmt
                .query_map([&card_id], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            drop(recent_stmt);

            if recent.len() == 3 && recent.iter().all(|o| o == "reworked") {
                tx.execute(
                    "UPDATE playbooks SET status = 'archived', updated_at_ms = ?2 WHERE card_id = ?1",
                    params![&card_id, now],
                )?;
                report.retired_to_archived.push(card_id);
                continue;
            }

            // Auto-promote confirmed -> proven when reuse >= 3 and Wilson 95% lower bound >= 0.40
            // (e.g. 3/3 = 0.438, 4/4 = 0.510, 5/6 = 0.436)
            if status_str == "confirmed"
                && resolved_total >= 3
                && wilson_lower_bound(resolved_ok.max(0) as usize, resolved_total as usize) >= 0.40
            {
                tx.execute(
                    "UPDATE playbooks SET status = 'proven', updated_at_ms = ?2 WHERE card_id = ?1",
                    params![&card_id, now],
                )?;
                report.promoted_to_proven.push(card_id);
            }
        }
        tx.commit()?;
        Ok(report)
    }

    /// Summarize recall / shadow / saved telemetry for Today & Memory Overview views.
    pub fn recall_stats_summary(&self) -> Result<RecallStatsSummary, StoreError> {
        let cutoff_7d = now_ms() - 7_i64 * 24 * 3600 * 1000;
        let conn = self.conn_ref();
        let total_outcomes: i64 =
            conn.query_row("SELECT COUNT(*) FROM recall_outcomes", [], |r| r.get(0))?;
        let hits_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM recall_outcomes WHERE created_at_ms >= ?1",
            [cutoff_7d],
            |r| r.get(0),
        )?;
        let shadow_hits_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM recall_outcomes WHERE mode = 'shadow' AND created_at_ms >= ?1",
            [cutoff_7d],
            |r| r.get(0),
        )?;
        let active_hits_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM recall_outcomes WHERE mode IN ('on', 'manual_copy') AND created_at_ms >= ?1",
            [cutoff_7d],
            |r| r.get(0),
        )?;
        let saved_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM recall_outcomes WHERE outcome = 'no_rework' AND created_at_ms >= ?1",
            [cutoff_7d],
            |r| r.get(0),
        )?;
        let false_triggers_7d: i64 = conn.query_row(
            "SELECT COUNT(*) FROM recall_outcomes WHERE outcome = 'reworked' AND created_at_ms >= ?1",
            [cutoff_7d],
            |r| r.get(0),
        )?;
        let shadow_ready_to_promote: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT card_id) FROM recall_outcomes
             WHERE mode = 'shadow' AND outcome = 'no_rework'",
            [],
            |r| r.get(0),
        )?;

        Ok(RecallStatsSummary {
            hits_7d,
            shadow_hits_7d,
            active_hits_7d,
            saved_7d,
            false_triggers_7d,
            shadow_ready_to_promote,
            total_outcomes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{new_id, RecallMode, RecallOutcome, TriageBucket};

    fn mk_card(
        title: &str,
        when: &str,
        do_this: &str,
        avoid: &str,
        dont_use_when: &str,
    ) -> PlaybookCard {
        let mut card = PlaybookCard::new_local_candidate(
            PlaybookBody {
                title: title.into(),
                when_to_use: when.into(),
                do_this: do_this.into(),
                avoid: avoid.into(),
                dont_use_when: dont_use_when.into(),
            },
            Some("agent-engineering".into()),
        );
        card.status = PlaybookStatus::Confirmed;
        card
    }

    #[test]
    fn not_when_never_gives_positive_recall_and_vetoes_exclusion_match() {
        let mut store = Store::open_in_memory().unwrap();
        let card = mk_card(
            "SQLite WAL 锁表排查",
            "SQLite database is locked 报错写入冲突时",
            "开启 busy_timeout 并收拢事务写入锁",
            "不要在长事务里做网络请求",
            "前端 CSS 样式排版或纯文案修改",
        );
        store.upsert_playbook(&card, &[]).unwrap();

        // 1) Query ONLY matching `dont_use_when` must NOT recall the card
        let only_neg = store
            .recall(&RecallQuery::local_interactive("前端 CSS 样式排版"))
            .unwrap();
        assert!(
            only_neg.playbooks.is_empty(),
            "Not-When terms must never trigger positive recall"
        );

        // 2) Query matching BOTH positive body AND `dont_use_when` must be VETOED
        let mixed_strict = store
            .recall(&RecallQuery::local_auto_trigger(
                "SQLite database locked 前端 CSS 样式排版",
            ))
            .unwrap();
        assert!(
            mixed_strict.playbooks.is_empty(),
            "Strict recall must drop Not-When vetoed cards"
        );

        let mixed_browse = store
            .recall(&RecallQuery::local_interactive(
                "SQLite database locked 前端 CSS 样式排版",
            ))
            .unwrap();
        let hit = mixed_browse
            .playbooks
            .iter()
            .find(|h| h.card.card_id == card.card_id)
            .expect("interactive browse shows demoted vetoed hit for transparency");
        assert!(hit.gate.not_when_vetoed);
        assert!(!hit.gate.passed);
        assert!(mixed_browse.copy_snippet.is_empty());

        // 3) Clean positive query passes normally
        let clean = store
            .recall(&RecallQuery::local_interactive(
                "SQLite database locked 写入冲突",
            ))
            .unwrap();
        assert_eq!(clean.playbooks.len(), 1);
        assert!(!clean.playbooks[0].gate.not_when_vetoed);
    }

    #[test]
    fn follow_up_reconciliation_promotes_proven_and_retires_consecutive_failures() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();

        // Card A: 3 smooth follow-up sessions -> should promote confirmed -> proven
        let card_a = mk_card(
            "契约先行防返工",
            "修改 Rust API 字段和接口契约时",
            "先对齐字段再实现并跑离线单测",
            "不要未确认直接改",
            "纯概念问答",
        );
        store.upsert_playbook(&card_a, &[]).unwrap();

        // Card B: 3 failed/corrected follow-up sessions -> should retire confirmed -> archived
        let card_b = mk_card(
            "过期构建脚本套路",
            "构建旧版脚本打包失败时",
            "清空缓存重跑旧脚本",
            "不要跳步",
            "纯文档修改",
        );
        store.upsert_playbook(&card_b, &[]).unwrap();

        let mut sessions = Vec::new();
        for i in 0..3 {
            // Space distinct successful uses 36h apart so they are separate tasks, not 24h reopens
            let t0 = now - (3 - i) * 36 * 3_600_000;
            let sid_ok = format!("sess-ok-{}", i);
            sessions.push(SessionRecord {
                session_id: sid_ok.clone(),
                agent_id: "claude-code".into(),
                source_path: format!("/tmp/{}.jsonl", sid_ok),
                directory: Some("/tmp/repo-a".into()),
                started_at_ms: t0 + 10_000,
                ended_at_ms: t0 + 120_000,
                event_count: 6,
                turn_count: 2,
                error_count: 0,
                user_correction_count: 0,
                is_subagent: false,
                triage_score: 0.9,
                triage_bucket: TriageBucket::HighValue,
                triage_reasons: vec![],
                cluster_id: Some("agent-engineering".into()),
                clean_goal: format!("修改 Rust API 字段和接口契约第 {} 项", i),
                outcome: SessionOutcome::Smooth,
                digest: None,
                updated_at_ms: t0 + 120_000,
                session_kind: "interactive".into(),
                verdict_label: "smooth".into(),
                ..Default::default()
            });
            store
                .record_recall_outcome(&RecallOutcome {
                    id: new_id(),
                    card_id: card_a.card_id.clone(),
                    mode: RecallMode::On,
                    query_text: "修改 Rust API 字段和接口契约".into(),
                    matched_score: 4.2,
                    follow_up_session_id: Some(sid_ok),
                    outcome: RecallVerdict::Unknown,
                    created_at_ms: t0,
                })
                .unwrap();

            let sid_bad = format!("sess-bad-{}", i);
            sessions.push(SessionRecord {
                session_id: sid_bad.clone(),
                agent_id: "claude-code".into(),
                source_path: format!("/tmp/{}.jsonl", sid_bad),
                directory: Some("/tmp/repo-b".into()),
                started_at_ms: t0 + 10_000,
                ended_at_ms: t0 + 120_000,
                event_count: 10,
                turn_count: 4,
                error_count: 2,
                user_correction_count: 2,
                is_subagent: false,
                triage_score: 0.8,
                triage_bucket: TriageBucket::HighValue,
                triage_reasons: vec![],
                cluster_id: Some("release-engineering".into()),
                clean_goal: "构建旧版脚本打包失败".into(),
                outcome: SessionOutcome::Unresolved,
                digest: None,
                updated_at_ms: t0 + 120_000,
                session_kind: "interactive".into(),
                verdict_label: "failed".into(),
                ..Default::default()
            });
            store
                .record_recall_outcome(&RecallOutcome {
                    id: new_id(),
                    card_id: card_b.card_id.clone(),
                    mode: RecallMode::On,
                    query_text: "构建旧版脚本打包失败".into(),
                    matched_score: 3.8,
                    follow_up_session_id: Some(sid_bad),
                    outcome: RecallVerdict::Unknown,
                    created_at_ms: t0,
                })
                .unwrap();
        }
        store.upsert_ingest_batch(&[], &sessions, &[], &[]).unwrap();

        let rep = store.reconcile_recall_outcomes().unwrap();
        assert_eq!(rep.resolved_no_rework, 3);
        assert_eq!(rep.resolved_reworked, 3);
        assert!(rep.promoted_to_proven.contains(&card_a.card_id));
        assert!(rep.retired_to_archived.contains(&card_b.card_id));

        let active_cards = store.list_playbooks(&["local".into()], None, 20).unwrap();
        let archived_cards = store
            .list_playbooks(&["local".into()], Some(PlaybookStatus::Archived), 20)
            .unwrap();
        let got_a = active_cards
            .iter()
            .find(|c| c.card_id == card_a.card_id)
            .unwrap();
        let got_b = archived_cards
            .iter()
            .find(|c| c.card_id == card_b.card_id)
            .unwrap();
        assert_eq!(got_a.status, PlaybookStatus::Proven);
        assert_eq!(got_a.reuse_count, 3);
        assert_eq!(got_a.no_rework_count, 3);
        assert_eq!(got_b.status, PlaybookStatus::Archived);
        assert_eq!(got_b.reuse_count, 3);
        assert_eq!(got_b.no_rework_count, 0);
    }

    #[test]
    fn wilson_interval_behaves_sensibly() {
        assert_eq!(wilson_interval_pct(0, 0), (0, 0));
        let (lo, hi) = wilson_interval_pct(27, 41);
        assert!((50..=53).contains(&lo), "lo={}", lo);
        assert!((78..=80).contains(&hi), "hi={}", hi);
        assert!(wilson_lower_bound(3, 3) > 0.40);
    }
}
