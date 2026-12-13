use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Duration, Local, NaiveDate};
use core_model::{now_ms, redact_text, PlaybookBody, SessionRecord};
use rusqlite::OptionalExtension;

use crate::analytics::{format_local_ymd, BIN_MINUTES, WINDOW_DAYS};
use crate::db::{Store, StoreError};

use super::text::{clean_display_text, effective_verdict_label, is_interactive_session};
use super::{
    AiTaskCardRecord, BoardDay, BoardDaySession, BoardLesson, BoardReview, BoardReviewCard,
    BoardTask, EvidenceCandidateCard, EvidenceTaskReview, TaskBoard, TaskSettings,
};

/// Days of day rows on the board (two weeks of strip).
pub const BOARD_DAYS: i64 = 14;

fn days_between(from: &str, to: NaiveDate) -> Option<i64> {
    NaiveDate::parse_from_str(from, "%Y-%m-%d")
        .ok()
        .map(|d| (to - d).num_days())
}

impl Store {
    /// `GET /api/board`. Read-only: the numbers come from `compute_window_analytics` (per-message
    /// time, fork dedup, injected lines left out), split per local day.
    pub fn task_board(&self) -> Result<TaskBoard, StoreError> {
        let today = Local::now().date_naive();
        let week_key = (today - Duration::days(WINDOW_DAYS - 1))
            .format("%Y-%m-%d")
            .to_string();

        let cards = self.list_ai_task_card_records()?;
        let all = self.list_all_sessions(None, false)?;
        let analytics =
            self.compute_window_analytics(BOARD_DAYS, &all, &self.list_role_taxonomy()?)?;
        let stats = &analytics.session_window_stats;
        let by_id: HashMap<&str, &SessionRecord> =
            all.iter().map(|s| (s.session_id.as_str(), s)).collect();
        let mut settings: HashMap<String, TaskSettings> = self
            .list_task_settings()?
            .into_iter()
            .map(|t| (t.task_id.clone(), t))
            .collect();
        let mut reviews = self.board_reviews(&cards)?;
        let lessons = self.board_lessons()?;
        let minutes = |bins: &HashSet<i64>| bins.len() as i64 * BIN_MINUTES;

        let mut held: HashSet<&str> = HashSet::new();
        let mut tasks = Vec::with_capacity(cards.len());
        for c in &cards {
            let sessions: Vec<&SessionRecord> = c
                .session_ids
                .iter()
                .filter_map(|id| by_id.get(id.as_str()).copied())
                .filter(|s| is_interactive_session(s))
                .collect();
            held.extend(sessions.iter().map(|s| s.session_id.as_str()));

            let mut days: BTreeMap<&str, (BoardDay, HashSet<i64>)> = BTreeMap::new();
            let mut week_bins: HashSet<i64> = HashSet::new();
            for s in &sessions {
                let Some(st) = stats.get(&s.session_id) else {
                    continue;
                };
                let said: Vec<_> = st.days.iter().filter(|(_, d)| d.human_msgs() > 0).collect();
                let Some(last_day) = said.last().map(|(d, _)| d.as_str()) else {
                    continue;
                };
                let last_line = self
                    .session_last_assistant_line(&s.session_id)?
                    .unwrap_or_default();
                for (d, dc) in said {
                    let (row, bins) = days.entry(d.as_str()).or_insert_with(|| {
                        (
                            BoardDay {
                                date: d.clone(),
                                msgs: 0,
                                queued: 0,
                                corr: 0,
                                intr: 0,
                                you_min: 0,
                                sessions: Vec::new(),
                            },
                            HashSet::new(),
                        )
                    });
                    row.msgs += dc.human_msgs();
                    row.queued += dc.queued;
                    row.corr += dc.corr;
                    row.intr += dc.intr;
                    bins.extend(&dc.bins);
                    if d.as_str() >= week_key.as_str() {
                        week_bins.extend(&dc.bins);
                    }
                    row.sessions.push(BoardDaySession {
                        session_id: s.session_id.clone(),
                        agent_id: s.agent_id.clone(),
                        goal: clean_display_text(&s.clean_goal, 80),
                        msgs: dc.human_msgs(),
                        corr: dc.corr,
                        intr: dc.intr,
                        last_line: if d == last_day {
                            last_line.clone()
                        } else {
                            String::new()
                        },
                    });
                }
            }
            let days: Vec<BoardDay> = days
                .into_values()
                .map(|(mut row, bins)| {
                    row.you_min = minutes(&bins);
                    row.sessions.sort_by_key(|x| std::cmp::Reverse(x.msgs));
                    row
                })
                .collect();

            let idle_days = match days.last() {
                Some(d) => days_between(&d.date, today),
                None => sessions
                    .iter()
                    .map(|s| s.ended_at_ms)
                    .max()
                    .and_then(|ms| days_between(&format_local_ymd(ms), today)),
            };
            let mut ended: Vec<&&SessionRecord> = sessions
                .iter()
                .filter(|s| effective_verdict_label(s) != "unknown")
                .collect();
            ended.sort_by_key(|s| std::cmp::Reverse(s.ended_at_ms));
            let mut agents: Vec<(String, usize)> = Vec::new();
            for s in &sessions {
                match agents.iter_mut().find(|(a, _)| *a == s.agent_id) {
                    Some((_, n)) => *n += 1,
                    None => agents.push((s.agent_id.clone(), 1)),
                }
            }
            agents.sort_by_key(|a| std::cmp::Reverse(a.1));
            let ids: HashSet<&str> = c.session_ids.iter().map(String::as_str).collect();

            tasks.push(BoardTask {
                task_id: c.card_id.clone(),
                title: c.title.clone(),
                summary: c.summary.clone(),
                latest_deliverable: c.latest_deliverable.clone(),
                ai_status: c.status.clone(),
                provider: c.provider.clone(),
                folders: c.source_folders.clone(),
                agents,
                settings: settings.remove(&c.card_id).unwrap_or_else(|| TaskSettings {
                    task_id: c.card_id.clone(),
                    ..Default::default()
                }),
                you_week_min: minutes(&week_bins),
                idle_days,
                last_judged: ended
                    .iter()
                    .take(2)
                    .map(|s| effective_verdict_label(s).to_string())
                    .collect(),
                days,
                review: reviews.remove(&c.card_id),
                lessons: lessons
                    .iter()
                    .filter(|(_, sids)| sids.iter().any(|s| ids.contains(s.as_str())))
                    .map(|(l, _)| l.clone())
                    .collect(),
            });
        }

        let mut all_week: HashSet<i64> = HashSet::new();
        let mut loose_week: HashSet<i64> = HashSet::new();
        let mut loose_sessions = 0;
        for (sid, st) in stats {
            let loose = st.human_msgs() > 0 && !held.contains(sid.as_str());
            loose_sessions += usize::from(loose);
            for (d, dc) in &st.days {
                if d.as_str() >= week_key.as_str() {
                    all_week.extend(&dc.bins);
                    if loose {
                        loose_week.extend(&dc.bins);
                    }
                }
            }
        }

        Ok(TaskBoard {
            now_ms: now_ms(),
            today: today.format("%Y-%m-%d").to_string(),
            days: BOARD_DAYS,
            organized_at_ms: cards.iter().map(|c| c.updated_at_ms).max().unwrap_or(0),
            organized_by: cards
                .first()
                .map(|c| c.provider.clone())
                .unwrap_or_default(),
            you_week_min: minutes(&all_week),
            loose_sessions,
            loose_week_min: minutes(&loose_week),
            tasks,
        })
    }

    /// Each card's cached review. A review saved under an id from before ids were carried
    /// forward goes to the card holding most of the sessions it cites.
    fn board_reviews(
        &self,
        cards: &[AiTaskCardRecord],
    ) -> Result<HashMap<String, BoardReview>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT task_id, review_json, updated_at_ms FROM task_review_cache
             ORDER BY updated_at_ms DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let ids: HashSet<&str> = cards.iter().map(|c| c.card_id.as_str()).collect();
        let mut picked: HashMap<String, (EvidenceTaskReview, i64)> = HashMap::new();
        let mut orphans = Vec::new();
        for (tid, js, upd) in rows {
            let Ok(r) = serde_json::from_str::<EvidenceTaskReview>(&js) else {
                continue;
            };
            if ids.contains(tid.as_str()) {
                picked.entry(tid).or_insert((r, upd));
            } else {
                orphans.push((r, upd));
            }
        }
        for (r, upd) in orphans {
            let cited: HashSet<&str> = r
                .good_points
                .iter()
                .chain(&r.bad_points)
                .flat_map(|p| p.refs.iter().map(|x| x.session_id.as_str()))
                .chain(
                    r.candidate_cards
                        .iter()
                        .flat_map(|c| c.evidence.iter().map(|e| e.session_id.as_str())),
                )
                .collect();
            let best = cards
                .iter()
                .map(|c| {
                    let n = c
                        .session_ids
                        .iter()
                        .filter(|s| cited.contains(s.as_str()))
                        .count();
                    (n, c.card_id.clone())
                })
                .max_by_key(|(n, _)| *n);
            if let Some((_, id)) = best.filter(|(n, _)| *n > 0) {
                picked.entry(id).or_insert((r, upd));
            }
        }

        let mut out = HashMap::new();
        for (id, (r, upd)) in picked {
            let mut cards = Vec::new();
            for card in r.candidate_cards {
                let saved = self.saved_status(&card)?;
                cards.push(BoardReviewCard { card, saved });
            }
            out.insert(
                id,
                BoardReview {
                    updated_at_ms: upd,
                    provider: r.provider,
                    takeaways: r.human_takeaways,
                    prompt_upgrade: r.human_prompt_upgrade,
                    cards,
                },
            );
        }
        Ok(out)
    }

    /// Status of the memory card `POST /api/playbooks/save` made from this candidate (same
    /// redaction, same hash), archived ones included: an archived card is a 「不用」.
    fn saved_status(&self, c: &EvidenceCandidateCard) -> Result<String, StoreError> {
        let hash = PlaybookBody {
            title: redact_text(&c.title).redacted,
            when_to_use: redact_text(&c.when_to_use).redacted,
            do_this: redact_text(&c.do_this).redacted,
            avoid: redact_text(&c.avoid).redacted,
            dont_use_when: redact_text(&c.dont_use_when).redacted,
        }
        .content_hash();
        Ok(self
            .conn_ref()
            .query_row(
                "SELECT status FROM playbooks WHERE collection_id = 'local' AND content_hash = ?1
                 ORDER BY updated_at_ms DESC LIMIT 1",
                [hash],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or_default())
    }

    /// Confirmed or proven local memory cards with the sessions their evidence comes from.
    fn board_lessons(&self) -> Result<Vec<(BoardLesson, HashSet<String>)>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT p.card_id, p.title, p.do_this, p.avoid, p.status, e.session_id
             FROM playbooks p JOIN playbook_evidence e ON e.card_id = p.card_id
             WHERE p.collection_id = 'local' AND p.status IN ('confirmed', 'proven')
             ORDER BY p.updated_at_ms DESC, p.card_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                BoardLesson {
                    card_id: r.get(0)?,
                    title: r.get(1)?,
                    do_this: r.get(2)?,
                    avoid: r.get(3)?,
                    status: r.get(4)?,
                },
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out: Vec<(BoardLesson, HashSet<String>)> = Vec::new();
        for row in rows {
            let (lesson, sid) = row?;
            match out.last_mut() {
                Some((l, sids)) if l.card_id == lesson.card_id => {
                    sids.insert(sid);
                }
                _ => out.push((lesson, HashSet::from([sid]))),
            }
        }
        Ok(out)
    }
}
