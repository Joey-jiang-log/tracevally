use std::path::{Component, Path, PathBuf};

use core_store::home::DeploymentStatus;
use core_store::tasks::is_valid_skill_slug;
use serde_json::json;

pub const MANAGED_START: &str = "<!-- trace:managed:start -->";
pub const MANAGED_END: &str = "<!-- trace:managed:end -->";

// ============================================================================
// Safe Deployment Engine: Managed Blocks, Claude UserPromptSubmit Hook & Skills
// ============================================================================

pub fn validate_existing_project_dir(raw: &str) -> Result<PathBuf, (u16, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err((400, "缺少有效的 project_dir".into()));
    }
    let p = Path::new(trimmed);
    if !p.is_absolute() {
        return Err((400, "project_dir 必须是绝对路径".into()));
    }
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err((400, "project_dir 禁止包含路径穿越组件 `..`".into()));
    }
    let meta = std::fs::metadata(p).map_err(|_| (400, "project_dir 目录不存在".into()))?;
    if !meta.is_dir() {
        return Err((400, "project_dir 不是有效目录".into()));
    }
    std::fs::canonicalize(p).map_err(|e| (400, format!("解析 project_dir 失败: {}", e)))
}

pub fn reject_if_symlink(path: &Path) -> Result<(), (u16, String)> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err((
                400,
                format!("目标路径为软链接，拒绝写入: {}", path.display()),
            ));
        }
    }
    Ok(())
}

pub fn install_skill_to_dir(
    skills_root: &Path,
    skill_name: &str,
    skill_markdown: &str,
) -> Result<(PathBuf, usize), (u16, String)> {
    if !is_valid_skill_slug(skill_name) {
        return Err((
            400,
            "无效的 skill_name：仅允许 [a-z0-9-] 且首尾必须为字母或数字，禁止路径穿越".into(),
        ));
    }
    let mut comps = Path::new(skill_name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => {}
        _ => return Err((400, "非法的 skill_name 路径组件".into())),
    }
    if skill_markdown.trim().is_empty() {
        return Err((400, "skill_markdown 不能为空".into()));
    }
    if skill_markdown.len() > 128 * 1024 {
        return Err((400, "skill_markdown 超过 128KB 上限".into()));
    }

    std::fs::create_dir_all(skills_root)
        .map_err(|e| (500, format!("创建 Skills 根目录失败: {}", e)))?;
    let canonical_root = std::fs::canonicalize(skills_root)
        .map_err(|e| (500, format!("解析 Skills 根目录失败: {}", e)))?;

    let target_dir = canonical_root.join(skill_name);
    if target_dir.parent() != Some(canonical_root.as_path()) {
        return Err((400, "检测到路径越界，已拒绝写入".into()));
    }
    reject_if_symlink(&target_dir)?;
    std::fs::create_dir_all(&target_dir)
        .map_err(|e| (500, format!("创建目标 Skill 目录失败: {}", e)))?;
    let canonical_target = std::fs::canonicalize(&target_dir)
        .map_err(|e| (500, format!("解析目标 Skill 目录失败: {}", e)))?;
    if !canonical_target.starts_with(&canonical_root) || canonical_target == canonical_root {
        return Err((400, "目标路径越界，已拒绝写入".into()));
    }

    let skill_file = canonical_target.join("SKILL.md");
    reject_if_symlink(&skill_file)?;
    let bytes = skill_markdown.as_bytes();
    std::fs::write(&skill_file, bytes).map_err(|e| (500, format!("写入 SKILL.md 失败: {}", e)))?;
    Ok((skill_file, bytes.len()))
}

pub fn resolve_skill_roots(
    home: &Path,
    agent: &str,
    scope: &str,
    project_dir: Option<&str>,
) -> Result<Vec<PathBuf>, (u16, String)> {
    let base_dir = if scope.eq_ignore_ascii_case("project") {
        let Some(pd) = project_dir.filter(|s| !s.trim().is_empty()) else {
            return Err((400, "项目级安装需要有效的 project_dir".into()));
        };
        validate_existing_project_dir(pd)?
    } else {
        home.to_path_buf()
    };

    let roots = match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => vec![base_dir.join(".claude").join("skills")],
        "both" | "all" => vec![
            base_dir.join(".claude").join("skills"),
            base_dir.join(".agents").join("skills"),
        ],
        _ => vec![base_dir.join(".agents").join("skills")],
    };
    Ok(roots)
}

pub fn upsert_managed_block(existing: &str, inner_body: &str) -> (String, bool) {
    let block = format!("{}\n{}\n{}", MANAGED_START, inner_body.trim(), MANAGED_END);
    if let Some(s_idx) = existing.find(MANAGED_START) {
        if let Some(rel_e) = existing[s_idx..].find(MANAGED_END) {
            let e_idx = s_idx + rel_e + MANAGED_END.len();
            let mut out = String::with_capacity(existing.len() + block.len());
            out.push_str(&existing[..s_idx]);
            out.push_str(&block);
            out.push_str(&existing[e_idx..]);
            if !out.ends_with('\n') {
                out.push('\n');
            }
            return (out, true);
        }
    }
    if existing.trim().is_empty() {
        (format!("{}\n", block), false)
    } else {
        (format!("{}\n\n{}\n", existing.trim_end(), block), false)
    }
}

pub fn remove_managed_block(existing: &str) -> (String, bool) {
    if let Some(s_idx) = existing.find(MANAGED_START) {
        if let Some(rel_e) = existing[s_idx..].find(MANAGED_END) {
            let e_idx = s_idx + rel_e + MANAGED_END.len();
            let before = existing[..s_idx].trim_end_matches('\n');
            let after = existing[e_idx..].trim_start_matches('\n');
            let combined = match (before.is_empty(), after.is_empty()) {
                (true, true) => String::new(),
                (true, false) => format!("{}\n", after.trim_end()),
                (false, true) => format!("{}\n", before),
                (false, false) => format!("{}\n\n{}\n", before, after.trim_end()),
            };
            return (combined, true);
        }
    }
    (existing.to_string(), false)
}

pub fn is_trace_valley_hook_entry(entry: &serde_json::Value) -> bool {
    if let Some(arr) = entry.get("hooks").and_then(|v| v.as_array()) {
        return arr.iter().any(|h| {
            h.get("command")
                .and_then(|c| c.as_str())
                .map(|c| c.contains("recall-cli") && c.contains("hook --mode"))
                .unwrap_or(false)
        });
    }
    entry
        .get("command")
        .and_then(|c| c.as_str())
        .map(|c| c.contains("recall-cli") && c.contains("hook --mode"))
        .unwrap_or(false)
}

pub fn detect_hook_mode_in_json(raw: &str) -> &'static str {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return "off";
    };
    let Some(arr) = val
        .pointer("/hooks/UserPromptSubmit")
        .and_then(|v| v.as_array())
    else {
        return "off";
    };
    for entry in arr {
        if let Some(hooks) = entry.get("hooks").and_then(|v| v.as_array()) {
            for h in hooks {
                if let Some(cmd) = h.get("command").and_then(|c| c.as_str()) {
                    if cmd.contains("recall-cli") && cmd.contains("hook --mode on") {
                        return "on";
                    }
                    if cmd.contains("recall-cli") && cmd.contains("hook --mode shadow") {
                        return "shadow";
                    }
                }
            }
        }
    }
    "off"
}

pub fn upsert_claude_hook_json(
    existing_json: &str,
    cmd: &str,
) -> Result<(String, bool), (u16, String)> {
    let mut root: serde_json::Value = if existing_json.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(existing_json)
            .map_err(|e| (400, format!("现有 Claude settings.json 解析失败: {}", e)))?
    };
    let Some(obj) = root.as_object_mut() else {
        return Err((400, "settings.json 根节点不是 JSON 对象".into()));
    };
    let hooks_obj = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| (400, "settings.json 的 hooks 字段不是对象".into()))?;
    let ups = hooks_obj
        .entry("UserPromptSubmit")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| (400, "UserPromptSubmit 字段不是数组".into()))?;

    let had_existing = ups.iter().any(is_trace_valley_hook_entry);
    ups.retain(|e| !is_trace_valley_hook_entry(e));
    ups.push(json!({
        "hooks": [
            {
                "type": "command",
                "command": cmd,
                "timeout": 5
            }
        ]
    }));

    let mut pretty = serde_json::to_string_pretty(&root)
        .map_err(|e| (500, format!("序列化 settings.json 失败: {}", e)))?;
    pretty.push('\n');
    Ok((pretty, had_existing))
}

pub const CLAUDE_LIVE_HOOK_EVENTS: &[&str] = &[
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Notification",
    "Stop",
    "SessionEnd",
];

pub fn is_trace_valley_live_hook_entry(entry: &serde_json::Value) -> bool {
    if let Some(arr) = entry.get("hooks").and_then(|v| v.as_array()) {
        return arr.iter().any(is_trace_valley_live_hook_entry);
    }
    entry
        .get("command")
        .and_then(|c| c.as_str())
        .is_some_and(|c| {
            c.ends_with(" # trace-valley:live")
                || (c.starts_with('"')
                    && c.contains("recall-cli\" live-hook --event ")
                    && c.contains(" --db \""))
        })
}

// A matcher can contain commands from other tools as well as our own.
fn remove_live_commands(entries: &mut Vec<serde_json::Value>) -> bool {
    let mut changed = false;
    entries.retain_mut(|entry| {
        if let Some(group) = entry.get_mut("hooks").and_then(|v| v.as_array_mut()) {
            let original = group.len();
            group.retain(|hook| !is_trace_valley_live_hook_entry(hook));
            changed |= original != group.len();
            original == 0 || !group.is_empty()
        } else {
            let ours = is_trace_valley_live_hook_entry(entry);
            changed |= ours;
            !ours
        }
    });
    changed
}

pub fn detect_claude_live_hook_installed(home: &Path) -> bool {
    let settings = home.join(".claude").join("settings.json");
    let Ok(raw) = std::fs::read_to_string(&settings) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    let Some(hooks) = val.get("hooks").and_then(|v| v.as_object()) else {
        return false;
    };
    ["PermissionRequest", "Stop"].iter().all(|ev| {
        hooks
            .get(*ev)
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().any(is_trace_valley_live_hook_entry))
            .unwrap_or(false)
    })
}

pub fn upsert_claude_live_hooks_json(
    existing_json: &str,
    recall_bin: &str,
    db_path: &str,
) -> Result<(String, bool), (u16, String)> {
    let mut root: serde_json::Value = if existing_json.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(existing_json)
            .map_err(|e| (400, format!("现有 Claude settings.json 解析失败: {}", e)))?
    };
    let Some(obj) = root.as_object_mut() else {
        return Err((400, "settings.json 根节点不是 JSON 对象".into()));
    };
    let hooks_obj = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| (400, "settings.json 的 hooks 字段不是对象".into()))?;

    let mut had_existing = false;
    for ev in CLAUDE_LIVE_HOOK_EVENTS {
        let arr = hooks_obj
            .entry(*ev)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| (400, format!("{} 字段不是数组", ev)))?;
        had_existing |= remove_live_commands(arr);
        let quote = |path: &str| format!("'{}'", path.replace('\'', "'\\''"));
        let cmd = format!(
            "{} live-hook --event {} --db {} # trace-valley:live",
            quote(recall_bin),
            ev,
            quote(db_path)
        );
        arr.push(json!({
            "hooks": [
                {
                    "type": "command",
                    "command": cmd,
                    "timeout": 3
                }
            ]
        }));
    }

    let mut pretty = serde_json::to_string_pretty(&root)
        .map_err(|e| (500, format!("序列化 settings.json 失败: {}", e)))?;
    pretty.push('\n');
    Ok((pretty, had_existing))
}

pub fn remove_claude_live_hooks_json(existing_json: &str) -> Result<(String, bool), (u16, String)> {
    if existing_json.trim().is_empty() {
        return Ok((String::new(), false));
    }
    let mut root: serde_json::Value = serde_json::from_str(existing_json)
        .map_err(|e| (400, format!("现有 Claude settings.json 解析失败: {}", e)))?;
    let mut removed = false;
    if let Some(hooks_obj) = root.get_mut("hooks").and_then(|v| v.as_object_mut()) {
        for ev in CLAUDE_LIVE_HOOK_EVENTS {
            if let Some(arr) = hooks_obj.get_mut(*ev).and_then(|v| v.as_array_mut()) {
                removed |= remove_live_commands(arr);
            }
        }
    }
    let mut pretty = serde_json::to_string_pretty(&root)
        .map_err(|e| (500, format!("序列化 settings.json 失败: {}", e)))?;
    pretty.push('\n');
    Ok((pretty, removed))
}

pub fn remove_claude_hook_json(existing_json: &str) -> Result<(String, bool), (u16, String)> {
    if existing_json.trim().is_empty() {
        return Ok((String::new(), false));
    }
    let mut root: serde_json::Value = serde_json::from_str(existing_json)
        .map_err(|e| (400, format!("现有 Claude settings.json 解析失败: {}", e)))?;
    let mut removed = false;
    if let Some(ups) = root
        .pointer_mut("/hooks/UserPromptSubmit")
        .and_then(|v| v.as_array_mut())
    {
        let before = ups.len();
        ups.retain(|e| !is_trace_valley_hook_entry(e));
        removed = ups.len() != before;
    }
    let mut pretty = serde_json::to_string_pretty(&root)
        .map_err(|e| (500, format!("序列化 settings.json 失败: {}", e)))?;
    pretty.push('\n');
    Ok((pretty, removed))
}

pub fn simple_unified_diff(path_label: &str, before: &str, after: &str) -> String {
    if before == after {
        return format!("--- a/{p}\n+++ b/{p}\n(无变化)\n", p = path_label);
    }
    let b_lines: Vec<&str> = before.lines().collect();
    let a_lines: Vec<&str> = after.lines().collect();
    let mut out = format!("--- a/{p}\n+++ b/{p}\n", p = path_label);

    // Common prefix
    let mut pre = 0usize;
    while pre < b_lines.len() && pre < a_lines.len() && b_lines[pre] == a_lines[pre] {
        pre += 1;
    }
    // Common suffix
    let mut suf = 0usize;
    while suf < (b_lines.len() - pre)
        && suf < (a_lines.len() - pre)
        && b_lines[b_lines.len() - 1 - suf] == a_lines[a_lines.len() - 1 - suf]
    {
        suf += 1;
    }

    let ctx_start = pre.saturating_sub(2);
    for l in &b_lines[ctx_start..pre] {
        out.push_str("  ");
        out.push_str(l);
        out.push('\n');
    }
    for l in &b_lines[pre..(b_lines.len() - suf)] {
        out.push_str("- ");
        out.push_str(l);
        out.push('\n');
    }
    for l in &a_lines[pre..(a_lines.len() - suf)] {
        out.push_str("+ ");
        out.push_str(l);
        out.push('\n');
    }
    let suf_start = b_lines.len() - suf;
    for l in &b_lines[suf_start..(suf_start + 2).min(b_lines.len())] {
        out.push_str("  ");
        out.push_str(l);
        out.push('\n');
    }
    out
}

pub fn recall_cli_command_path() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("recall-cli");
            if sibling.is_file() {
                return sibling.to_string_lossy().into_owned();
            }
        }
    }
    "recall-cli".to_string()
}

pub fn resolve_deploy_target_path(
    home: &Path,
    target: &str,
    scope: &str,
    project_dir: Option<&str>,
) -> Result<PathBuf, (u16, String)> {
    let is_project = scope.eq_ignore_ascii_case("project");
    let root = if is_project {
        let Some(pd) = project_dir.filter(|s| !s.trim().is_empty()) else {
            return Err((400, "项目级部署需要有效的 project_dir".into()));
        };
        validate_existing_project_dir(pd)?
    } else {
        home.to_path_buf()
    };

    match target {
        "claude_md" => {
            if is_project {
                Ok(root.join("CLAUDE.md"))
            } else {
                Ok(root.join(".claude").join("CLAUDE.md"))
            }
        }
        "agents_md" => {
            if is_project {
                Ok(root.join("AGENTS.md"))
            } else {
                Ok(root.join(".codex").join("AGENTS.md"))
            }
        }
        "claude_hook" | "claude_live_hook" => {
            if is_project {
                Ok(root.join(".claude").join("settings.local.json"))
            } else {
                Ok(root.join(".claude").join("settings.json"))
            }
        }
        _ => Err((
            400,
            "无效的 target：仅支持 claude_md | agents_md | claude_hook | claude_live_hook".into(),
        )),
    }
}

pub fn detect_deployment_status(home: &Path, project_dir: Option<&str>) -> DeploymentStatus {
    let valid_proj = project_dir
        .filter(|s| !s.trim().is_empty())
        .and_then(|s| validate_existing_project_dir(s).ok());

    let claude_md = valid_proj
        .as_ref()
        .map(|p| p.join("CLAUDE.md"))
        .unwrap_or_else(|| home.join(".claude").join("CLAUDE.md"));
    let agents_md = valid_proj
        .as_ref()
        .map(|p| p.join("AGENTS.md"))
        .unwrap_or_else(|| home.join(".codex").join("AGENTS.md"));
    let hook_file = valid_proj
        .as_ref()
        .map(|p| p.join(".claude").join("settings.local.json"))
        .unwrap_or_else(|| home.join(".claude").join("settings.json"));

    let claude_installed = std::fs::read_to_string(&claude_md)
        .map(|t| t.contains(MANAGED_START) && t.contains(MANAGED_END))
        .unwrap_or(false);
    let agents_installed = std::fs::read_to_string(&agents_md)
        .map(|t| t.contains(MANAGED_START) && t.contains(MANAGED_END))
        .unwrap_or(false);
    let hook_mode = std::fs::read_to_string(&hook_file)
        .map(|t| detect_hook_mode_in_json(&t))
        .unwrap_or("off")
        .to_string();

    DeploymentStatus {
        claude_md_installed: claude_installed,
        claude_md_path: claude_md.to_string_lossy().into_owned(),
        agents_md_installed: agents_installed,
        agents_md_path: agents_md.to_string_lossy().into_owned(),
        hook_mode,
        hook_path: hook_file.to_string_lossy().into_owned(),
    }
}
