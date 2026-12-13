# Trace Valley

> *Let your agent learn from the best agent online.*

**Trace Valley** 是一款纯本地优先（Local-First）的 macOS 原生 AI 协作复盘与记忆桌面应用，基于 **Rust + SQLite/FTS5 + Swift/AppKit** 构建，零外部运行时依赖（无需 Python、Electron 或外部前端打包器）。

它自动增量读取本机主流 Coding Agent（Claude Code、Codex、Cursor、Antigravity、Grok、OpenCode）的真实交互轨迹，每 30 分钟静默更新一次个人总览，用统一的《星露谷 / 牧场物语》暖羊皮纸手账语言帮助你发现协作卡点、沉淀可复用记忆，并一键安全同步回项目 `CLAUDE.md` / `AGENTS.md`、Hook 或 Skill。

## 核心能力

- **今天（近 7/30 天牧场周报手账）**
  1. **牧场手账刊头与像素作物田垄**：顶部天空与草地内嵌按真实协作质量生长的像素作物精灵；以 10 分钟时间格实测**你在场时长**、**AI 并行跑动时长**、**顺畅度**与**参与对话/中途插话数**，自动剥离交叉审查、守护任务、子代理与定时触发等后台自动运行；同版并列 **7 日出勤节律柱图**与**双会话 120 格轨迹条带对照**（点击节点直达原会话事件）。
  2. **田块收成（领域田块 + 双栏任务台账）**：按你在场时长展示各工作领域占比，并在同一张手账页内以双栏横线台账呈现 AI 拆分的真实任务（顺畅率、耗时、轮次、卡点标记一键跳转复盘）。
  3. **工具协作体检（4 周个人基线对照）**：按每个 Agent 独立对照**你自己过去 4 周的常态区间**（纠偏率、打断率、中途插话占比、长会话占比），低样本工具自动折叠为单行备注，并分 Agent 防辛普森悖论检测会话长度失速点。
  4. **记忆笔记 & 目录足迹**：左栏管理待确认草稿与已生效经验卡，右栏按原始目录列出各 Agent 会话足迹与纯后台运行目录。
- **任务（牧场田块看板 + 证据包复盘沉淀）**
  - 左侧为带迷你收成条的田块列表；右侧顶部呈现田块长势横幅、AI 任务判断卡、收成分布与内联双轨迹对照。
  - 下方列出每次交互会话，支持展开卡点原话、零拷贝查看磁盘原始事件与人工一键改判；切至**复盘沉淀**即可基于真实转折点证据提炼候选卡，或打包 `≤ 500 token` 的 `SKILL.md` 安装至项目或全局目录。
- **记忆（三态个人记忆库 + 受管同步）**
  - 清晰的「已生效 / 待确认 / 已归档」三视图管理与 `⌘K` 毫秒级双语检索，支持将 `≤ 300 token` 常驻协作画像与 Claude Hook 通过完整 Diff 预览安全写入并支持无损回滚。
- **社区（待上线 · Trace 星球本地匹配预览）**
  - 按本机真实工作领域动态匹配同类 Trace 星球，支持本机预约与分享前隐私脱敏逐条预览。
- **原生 macOS 桌面壳**
  - 无边框窗口、菜单栏矢量状态图标，以及支持多显示器位置记忆、外接屏热插拔归位与可选开机自启的暖玉陶瓷悬浮桌宠。
  - 按 **⌘W** 收起主窗口。**单击桌宠**展开「会话进度」，再点一次收起，双击打开主窗口。你可以把编程工具最小化，拖动桌宠到屏幕一角，保持 Trace Valley 运行。

### 桌宠怎么看进度

有问题或授权请求的会话排在最前面。每条会话显示工具、项目、最近动作和时间。Agent 写入任务清单时才显示进度条，分数代表清单里完成的项数。工具调用次数只统计读到的记录，长日志可能只覆盖部分步骤。

系统通知在需要你输入、本轮结束时出现。允许 macOS 系统通知后可收到横幅，面板里的铃铛单独控制提示音。点「已看」不会替你批准操作。「切过去」对可识别的 Codex 桌面会话使用会话链接，其他工具尝试激活应用或终端，多个窗口时可能需要手动切换。

桌宠独立于每 30 分钟更新的历史总览。它只读本机可见的 Codex、Claude Code、Cursor、Antigravity、Grok 日志和 OpenCode 的 `session_v2` 记录。未落盘的审批框、仅存在于远端的会话和无法辨认的格式可能无法及时显示。Claude Code 可选「设置 Claude 审批提醒」，预览改动并确认后才会修改配置。长时间没有新记录时显示「暂无活动」。本轮完成只表示 Agent 结束这轮回复，任务结果仍由你判断。

## 仓库结构

```text
.
├── Cargo.toml                      # Rust workspace 根配置（6 个 crate，零冗余外部依赖）
├── crates/
│   ├── core-model/                 # 统一轨迹模型、单源信号规则 (`signals.rs`)、脱敏器、双语分词
│   ├── core-ingest/                # 增量并行日志扫描、稳定 `{sid}@{offset}` event_id、去噪与 4 类判定
│   │   └── src/parsers/            # claude / codex / cursor / antigravity 解析器
│   ├── core-store/                 # SQLite v4 (WAL) + FTS5 存储、单一口径分析 (`analytics.rs`)、4-Gate 召回
│   │   ├── src/home/               # mod / taxonomy / today / memory（领域分类、牧场周报、记忆总览）
│   │   └── src/tasks/              # mod / text / skill / store（文本清洗、Skill 打包、单源任务聚合）
│   ├── core-miner/                 # 本机 CLI/API 模型调用、领域发现、语义任务整理、证据复盘与经验卡挖掘
│   ├── recall-cli/                 # <5ms BM25 + 4-Gate + Not-When 否决检索 CLI 与 Claude Code Hook
│   └── trace-server/               # 环回 HTTP + SSE 服务（`main` / `routes` / `streams` / `http` / `deploy`）
├── apps/desktop/
│   ├── macos/                      # TraceValleyApp.swift（原生壳 + 悬浮桌宠）与 generate_icon.swift
│   └── ui/                         # 零构建内嵌前端（index.html / style.css / logic.js / app.js + tests）
├── scripts/
│   └── build-macos.sh              # 一键构建 Trace Valley.app、AppIcon.icns、可选 DMG / ZIP 与校验和
├── docs/
│   └── ARCHITECTURE.md             # 系统架构、核心不变量与模块职责说明
├── AGENTS.md                       # 仓库工程规范与验证门禁
└── .github/workflows/              # Rust + 前端单测 CI 与 macOS 打包流水线
```

## 快速开始

### 环境要求

- macOS 13+（Apple Silicon 或 Intel）
- Rust 工具链（`cargo` / `rustc` 1.80+）
- Xcode Command Line Tools（`swiftc`、`iconutil`、`codesign`、`hdiutil`）
- Node.js 20+（用于前端语法校验与纯逻辑单元测试）

### 构建与运行 macOS 桌面应用

```bash
# 离线构建独立 Trace Valley.app（依赖已缓存时默认离线极速编译，输出到 dist/Trace Valley.app）
bash scripts/build-macos.sh

# 首次拉取依赖或同时打包 DMG / ZIP 安装包
# --dmg 同时打 Apple Silicon 和 Intel 两种芯片，第一次需先运行 rustup target add x86_64-apple-darwin
# 安装包没有经过苹果公证，在别的 Mac 上第一次打开会被拦；DMG 里附了「打不开先看这里.txt」说明怎么放行
bash scripts/build-macos.sh --online --dmg

# 启动桌面应用
open "dist/Trace Valley.app"
```

### 本地开发与命令行工具

```bash
# 启动本地开发服务（热读取 apps/desktop/ui 静态资源并开启 30 分钟后台增量扫描）
cargo run -p trace-server -- --port 48236 --ui-dir apps/desktop/ui --auto-ingest

# 使用 recall-cli 执行增量采集、总览查看、毫秒级检索或导出 Markdown Wiki
cargo run -p recall-cli -- ingest
cargo run -p recall-cli -- overview
cargo run -p recall-cli -- search "SQLite database is locked"
cargo run -p recall-cli -- export-wiki
```

### 全量验证门禁

```bash
# Rust 格式、锁文件一致性编译检查与全量单测
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked

# 前端语法检查与纯函数单测
node --check apps/desktop/ui/logic.js
node --check apps/desktop/ui/app.js
node --test apps/desktop/ui/tests/logic.test.mjs
```

## 隐私与安全边界

- **纯本地存储**：所有原始会话日志与 SQLite 数据库（新装默认位于 `~/Library/Application Support/Trace Valley/engine.sqlite3`，自动兼容继承旧版 `Trace Viewer v2/engine.sqlite3`）均只保存在本机磁盘。
- **严格环回隔离**：`trace-server` 仅绑定 `127.0.0.1` 并强制校验 `Host`、`Origin` 与 `Sec-Fetch-Site`，拒绝任何跨站请求。
- **零静默外部改写**：写入 `CLAUDE.md`、`AGENTS.md`、Claude Hook 或安装 `SKILL.md` 前均校验符号链接与路径穿越，仅更新 `<!-- trace:managed:start -->` 受管区块，提供 Diff 预览并支持一键无损还原。
