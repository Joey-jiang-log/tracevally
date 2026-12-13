# AGENTS.md — Trace Valley Repository Guidelines

## Scope & Architecture

- Pure Rust + Swift/AppKit macOS desktop app (`Trace Valley.app`) with a zero-build embedded web UI (`apps/desktop/ui/`). Do not introduce Python, Electron, or external bundler dependencies.
- See `docs/ARCHITECTURE.md` for crate boundaries, HTTP/SSE routes, and data flow.

## Invariants

1. **Single-Truth Metrics & Honest AI Envelopes**: Never cache verdict/token/turn aggregates inside `ai_task_cards` or duplicate counting logic in UI code. Task counts flow from `core-store/src/tasks/store.rs`; homepage presence, 4-week per-Agent baselines, fork deduplication, and contrast strips flow from `core-store/src/analytics.rs` into `core-store/src/home/today.rs`. Never disguise rule templates as AI prose (`AiText` must stay `not_generated` until real AI generation runs).
2. **Database Path Compatibility**: Always resolve the default DB through `core_store::default_db_path()`, which preserves existing `~/Library/Application Support/Trace Viewer v2/engine.sqlite3` databases while using `Trace Valley/engine.sqlite3` for fresh installs.
3. **Zero Silent External Writes**: Configuration deployments (`CLAUDE.md`, `AGENTS.md`, Claude Hook) and Skill installs must always go through `trace-server/src/deploy.rs` with symlink rejection, managed-block markers (`<!-- trace:managed:start -->`), and explicit user diff preview/apply.
4. **Pure Logic Separation & XSS Hygiene**: Keep pure frontend data normalization, HTML escaping (`escHtml`), flag/quality mapping, agent checkup partitioning, strip bin mapping, planet matching, and formatters (`fmt1`) in `apps/desktop/ui/logic.js` with matching tests in `apps/desktop/ui/tests/logic.test.mjs`. Every user, session, or path string interpolated into HTML must pass through `escHtml`.
5. **UI & Copy Discipline**: Use plain Chinese in UI copy (no internal engineering/PRD jargon, no emoji), maintain a unified Stardew/Harvest-Moon field-journal (`牧场周报`手账风) aesthetic across `农场` and `任务`, ban AI-slop flourishes (no colored `border-left` / `border-top` stripes, no decorative `↗` card arrows, no diagonal pastel gradients), and keep a `100vh` desktop shell with zero outer page scroll.

## Verification Commands

```bash
cargo fmt --all -- --check
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
node --check apps/desktop/ui/logic.js
node --check apps/desktop/ui/app.js
node --test apps/desktop/ui/tests/logic.test.mjs
swiftc -parse-as-library apps/desktop/macos/LiveSessions.swift apps/desktop/macos/tests/LiveSessionsTests.swift -o /tmp/trace-check-live && /tmp/trace-check-live
bash scripts/build-macos.sh
```
