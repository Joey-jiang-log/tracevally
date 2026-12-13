use std::collections::BTreeSet;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

use core_model::AgentKind::*;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use walkdir::WalkDir;

use super::events::Run;
use super::{brief, LiveSources, Observation, State, LOOKBACK};
use crate::parsers::parse_ts_ms;

const HEAD: u64 = 128 * 1024;
const TAIL: u64 = 256 * 1024;

pub(super) struct FileCursor {
    inode: u64,
    modified_ns: i64,
    len: u64,
    offset: u64,
    run: Run,
}

fn modified_ns(m: &Metadata) -> i64 {
    m.mtime() * 1_000_000_000 + m.mtime_nsec()
}

impl FileCursor {
    fn read(&mut self, path: &Path, m: &Metadata) -> io::Result<()> {
        if self.len == m.len() && self.modified_ns == modified_ns(m) {
            return Ok(());
        }
        let mut file = File::open(path)?;
        let modified = modified_ns(m) / 1_000_000;
        // Start with identity + opening prompt, then only read the latest events.
        // An oversized tool payload must never bring the entire file into memory.
        if self.offset == 0 && m.len() > TAIL {
            self.chunk(&mut file, 0, HEAD, modified)?;
        }
        let start = self.offset.max(m.len().saturating_sub(TAIL));
        if start > self.offset {
            // Part of the log goes unread, so a turn seen before the gap may not be the latest one.
            self.run.row.turn_started_ms = 0;
        }
        self.chunk(&mut file, start, m.len() - start, modified)?;
        self.len = m.len();
        self.modified_ns = modified_ns(m);
        self.run.row.log_size_mb = (m.len() / (1024 * 1024)) as u32;
        Ok(())
    }

    fn chunk(&mut self, f: &mut File, start: u64, size: u64, modified: i64) -> io::Result<()> {
        f.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::with_capacity(size as usize);
        f.take(size).read_to_end(&mut buf)?;
        let mut offset = start;
        for line in buf.split_inclusive(|b| *b == b'\n') {
            // Ignore the cut first line after a seek and retry an unfinished last line on append.
            if offset != start || start == self.offset {
                match serde_json::from_slice::<Value>(line) {
                    Ok(v) => self.run.apply(&v, modified),
                    Err(_) if !line.ends_with(b"\n") => break,
                    Err(_) if line.iter().all(u8::is_ascii_whitespace) => {}
                    Err(_) => self.run.row.mark(State::Quiet, modified, "记录不完整"),
                }
            }
            offset += line.len() as u64;
        }
        self.offset = offset;
        Ok(())
    }
}

impl LiveSources {
    // The user prompt may lie far outside the rollout tail. Index entries
    // are appended on rename, so prefer the last title for each thread.
    pub(super) fn load_titles(&mut self, home: &Path) -> io::Result<()> {
        let path = home.join(".codex/session_index.jsonl");
        if !path.try_exists()? {
            self.codex_index = None;
            return Ok(());
        }
        let m = fs::symlink_metadata(&path)?;
        if !m.is_file()
            || self
                .codex_index
                .as_ref()
                .is_some_and(|(stamp, _)| *stamp == modified_ns(&m))
        {
            return Ok(());
        }
        let mut file = File::open(path)?;
        let start = m.len().saturating_sub(TAIL);
        file.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::new();
        file.take(TAIL).read_to_end(&mut buf)?;
        let mut titles = std::collections::HashMap::new();
        for line in buf.split(|b| *b == b'\n') {
            if let Ok(v) = serde_json::from_slice::<Value>(line) {
                if let (Some(id), Some(title)) = (v["id"].as_str(), v["thread_name"].as_str()) {
                    if !title.trim().is_empty() {
                        titles.insert(format!("codex:{id}"), title.to_owned());
                    }
                }
            }
        }
        self.codex_index = Some((modified_ns(&m), titles));
        Ok(())
    }

    pub(super) fn collect(
        &mut self,
        home: &Path,
        now: i64,
        unavailable: &mut BTreeSet<&'static str>,
        mut emit: impl FnMut(Observation),
    ) {
        // Enumerate only the directories that own run files. Don't descend into
        // worktrees, attachments, Claude's subagents or Antigravity's artifacts.
        let mut old = std::mem::take(&mut self.files);
        for (agent, root, depth) in [
            (Codex, ".codex/sessions", 6),
            (ClaudeCode, ".claude/projects", 2),
            (Cursor, ".cursor/projects", 4),
            (Antigravity, ".gemini/antigravity/brain", 1),
            (Antigravity, ".gemini/antigravity-cli/brain", 1),
            (Grok, ".grok/sessions", 2),
        ] {
            let dir = home.join(root);
            let entries = WalkDir::new(&dir)
                .min_depth(1)
                .max_depth(depth)
                .into_iter()
                .filter_entry(|e| {
                    agent != Cursor || e.depth() != 2 || e.file_name() == "agent-transcripts"
                });
            for entry in entries {
                let e = match entry {
                    Ok(e) => e,
                    Err(err)
                        if err
                            .io_error()
                            .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
                    {
                        continue
                    }
                    Err(_) => {
                        unavailable.insert(agent.as_str());
                        continue;
                    }
                };
                let (path, id) = match agent {
                    Antigravity if e.file_type().is_dir() => {
                        let logs = e.path().join(".system_generated/logs");
                        let compact = logs.join("transcript.jsonl");
                        let path = if compact.is_file() {
                            compact
                        } else {
                            logs.join("transcript_full.jsonl")
                        };
                        (path, e.file_name().to_string_lossy())
                    }
                    Grok if e.depth() == 2 && e.file_type().is_dir() => (
                        e.path().join("chat_history.jsonl"),
                        e.file_name().to_string_lossy(),
                    ),
                    Codex | ClaudeCode | Cursor
                        if e.file_type().is_file()
                            && e.path().extension().is_some_and(|ext| ext == "jsonl") =>
                    {
                        (
                            e.path().to_path_buf(),
                            e.path().file_stem().unwrap_or_default().to_string_lossy(),
                        )
                    }
                    _ => continue,
                };
                let m = match fs::symlink_metadata(&path) {
                    Ok(m) if m.is_file() && modified_ns(&m) / 1_000_000 >= now - LOOKBACK => m,
                    Ok(_) => continue,
                    Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => {
                        unavailable.insert(agent.as_str());
                        continue;
                    }
                };
                let mut cursor = old
                    .remove(&path)
                    .filter(|c| {
                        c.inode == m.ino()
                            && (m.len() > c.len
                                || (m.len() == c.len && c.modified_ns == modified_ns(&m)))
                    })
                    .unwrap_or_else(|| FileCursor {
                        inode: m.ino(),
                        modified_ns: 0,
                        len: 0,
                        offset: 0,
                        run: Run::new(&agent, &id),
                    });
                if cursor.read(&path, &m).is_err() {
                    unavailable.insert(agent.as_str());
                    continue;
                }
                if !cursor.run.excluded && cursor.run.row.updated_ms > 0 {
                    emit(cursor.run.row.clone());
                }
                self.files.insert(path, cursor);
            }
        }
        if claude_status(home, now, &mut emit).is_err() {
            unavailable.insert(ClaudeCode.as_str());
        }
        if opencode(home, now, &mut emit).is_err() {
            unavailable.insert(OpenCode.as_str());
        }
    }
}

// Claude Code publishes permission waits here even when the transcript doesn't change.
fn claude_status(home: &Path, now: i64, emit: &mut impl FnMut(Observation)) -> io::Result<()> {
    let dir = home.join(".claude/sessions");
    if !dir.try_exists()? {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() || !entry.file_name().to_string_lossy().ends_with(".json")
        {
            continue;
        }
        let v: Value = serde_json::from_reader(File::open(entry.path())?.take(64 * 1024))?;
        let Some(id) = v["sessionId"].as_str() else {
            continue;
        };
        let t = parse_ts_ms(v.get("statusUpdatedAt").or(v.get("updatedAt")));
        if t < now - LOOKBACK {
            continue;
        }
        let mut s = Observation::new(&ClaudeCode, id);
        s.directory(v["cwd"].as_str().unwrap_or_default());
        s.title = brief(v["name"].as_str().unwrap_or_default());
        match v["status"].as_str() {
            Some("busy" | "working") => s.mark(State::Working, t, "正在处理任务"),
            Some("waiting" | "waiting_for_input" | "needs_input" | "permission" | "blocked") => {
                s.mark(State::Waiting, t, "需要你确认")
            }
            Some("idle") => s.mark(State::Quiet, t, "等待新任务"),
            _ => continue,
        }
        emit(s);
    }
    Ok(())
}

fn opencode(
    home: &Path,
    now: i64,
    emit: &mut impl FnMut(Observation),
) -> Result<(), Box<dyn std::error::Error>> {
    let path = home.join(".local/share/opencode/opencode.db");
    if !path.try_exists()? {
        return Ok(());
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_millis(100))?;
    let mut stmt = db.prepare(
        "SELECT id,title,directory,time_busy,time_idle,idle_outcome,time_updated
         FROM session_v2 WHERE time_archived IS NULL AND parent_id IS NULL AND time_updated >= ?1",
    )?;
    let mut rows = stmt.query([now - LOOKBACK])?;
    while let Some(row) = rows.next()? {
        let mut s = Observation::new(&OpenCode, &row.get::<_, String>(0)?);
        s.title = brief(&row.get::<_, Option<String>>(1)?.unwrap_or_default());
        s.directory(&row.get::<_, String>(2)?);
        let busy = row.get::<_, Option<i64>>(3)?.unwrap_or(0);
        let idle = row.get::<_, Option<i64>>(4)?.unwrap_or(0);
        if busy > idle {
            s.mark(
                State::Working,
                row.get::<_, i64>(6)?.max(busy),
                "正在处理任务",
            );
        } else if idle > 0 {
            match row.get::<_, Option<String>>(5)?.as_deref() {
                Some("succeeded") => s.mark(State::Done, idle, "已结束"),
                Some("failed" | "cancelled" | "interrupted") => {
                    s.mark(State::Stopped, idle, "没有完成")
                }
                _ => s.mark(State::Quiet, idle, "没有明确结果"),
            }
        }
        emit(s);
    }
    Ok(())
}
