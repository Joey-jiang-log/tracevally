/* ============================================================================
 * Trace Valley — Pure UI Domain Logic (Browser + Node.js Testable)
 * Single source of truth for task normalization, quote de-echoing,
 * Trace Planet matching, and compact formatting.
 * ============================================================================ */

(function (root, factory) {
  const api = factory();
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  }
  if (root) {
    root.TraceValleyLogic = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  function fmtBytes(bytes) {
    if (!bytes || bytes <= 0) return "0 KB";
    if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(0) + " KB";
    return (bytes / (1024 * 1024)).toFixed(2) + " MB";
  }

  function fmtTokens(n) {
    const v = Number(n || 0);
    if (!v || v <= 0) return "0";
    if (v >= 1_000_000) return `${(v / 1_000_000).toFixed(1)}M`;
    if (v >= 10_000) return `${Math.round(v / 1000)}k`;
    if (v >= 1000) return `${(v / 1000).toFixed(1)}k`;
    return String(Math.round(v));
  }

  function fmtSecs(sec) {
    const s = Number(sec || 0);
    if (!s || s <= 0) return "--";
    if (s < 60) return `${Math.round(s)} 秒`;
    if (s < 3600) {
      const m = Math.floor(s / 60);
      const r = Math.round(s % 60);
      return r > 0 && m < 10 ? `${m} 分 ${r} 秒` : `${m} 分`;
    }
    const h = Math.floor(s / 3600);
    const m = Math.round((s % 3600) / 60);
    return m > 0 ? `${h} 时 ${m} 分` : `${h} 时`;
  }

  function fmtRelativeMins(tsMs, nowMs = Date.now()) {
    const t = Number(tsMs || 0);
    if (!t || t <= 0) return "尚未刷新";
    const diffSec = Math.max(0, Math.floor((nowMs - t) / 1000));
    if (diffSec < 60) return "刚刚";
    const mins = Math.floor(diffSec / 60);
    if (mins < 60) return `${mins} 分钟前`;
    const hours = Math.floor(mins / 60);
    if (hours < 24) return `${hours} 小时前`;
    return `${Math.floor(hours / 24)} 天前`;
  }

  function escHtml(s) {
    return String(s ?? "")
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;")
      .replaceAll("'", "&#39;");
  }

  function fmt1(n) {
    const v = Math.round(Number(n || 0) * 10) / 10;
    return v.toFixed(1).replace(/\.0$/, "");
  }

  function fmtHours(h) {
    const n = Number(h || 0);
    if (!Number.isFinite(n) || n <= 0) return "0 h";
    if (n < 0.1) return "<0.1 h";
    return `${fmt1(n)} h`;
  }

  // How long a session stayed open, first line to last: past two days, count days.
  function fmtSpan(h) {
    const n = Number(h || 0);
    return n >= 48 ? `${fmt1(n / 24)} 天` : fmtHours(n);
  }

  function trunc(s, n = 48) {
    const chars = Array.from(String(s ?? "").trim());
    if (chars.length <= n) return chars.join("");
    if (n <= 1) return chars.slice(0, Math.max(0, n)).join("");
    return `${chars.slice(0, n - 1).join("")}…`;
  }

  function fillPlaceholders(text, facts) {
    const src = String(text ?? "");
    if (!facts || typeof facts !== "object") return src;
    return src.replace(/\{([a-zA-Z0-9_.-]+)\}/g, (match, key) => {
      if (Object.prototype.hasOwnProperty.call(facts, key) && facts[key] != null) {
        return String(facts[key]);
      }
      return match;
    });
  }

  function vitalFlagMeta(flag, worseWhen = "up") {
    const f = String(flag || "");
    const neutral = worseWhen === "neutral";
    switch (f) {
      case "high":
      case "above":
      case "above_neutral":
        return { tone: neutral || f === "above_neutral" ? "gold" : "warn", label: "高于常态" };
      case "slightly_high":
      case "slightly_above":
        return { tone: "muted", label: "略高于常态" };
      case "normal":
        return { tone: "muted", label: "在常态内" };
      case "slightly_low":
      case "slightly_below":
        return { tone: "muted", label: "略低于常态" };
      case "low":
      case "below":
      case "below_good":
        return { tone: neutral ? "muted" : "good", label: "低于常态" };
      case "low_sample":
      case "sample_small":
        return { tone: "muted", label: "样本少，不判" };
      case "no_baseline":
        return { tone: "muted", label: "参考不足" };
      case "not_recorded":
        return { tone: "muted", label: "不记录" };
      case "rough":
        return { tone: "muted", label: "粗估" };
      default:
        return { tone: "muted", label: f || "—" };
    }
  }

  function taskQualityLabel(humanMsgs, corrCount, intrCount) {
    const msgs = Number(humanMsgs || 0);
    if (!Number.isFinite(msgs) || msgs < 10) return null;
    const friction = ((Number(corrCount || 0) + Number(intrCount || 0)) / msgs) * 10;
    const rounded = Math.round(friction * 100) / 100;
    if (friction < 0.5) return { key: "good", label: "较顺", frictionPer10: rounded };
    if (friction <= 1.0) return { key: "mid", label: "一般", frictionPer10: rounded };
    return { key: "bad", label: "坎坷", frictionPer10: rounded };
  }

  const STRIP_KIND_SPEC = {
    U: { height: 24, fill: "var(--you)", opacity: 1, tip: "你打字" },
    Q: { height: 24, fill: "var(--you)", opacity: 0.45, tip: "插话（Agent 干活时你打的）" },
    C: { height: 40, fill: "var(--corr)", opacity: 1, tip: "纠偏（关键词识别）" },
    I: { height: 40, fill: "var(--intr)", opacity: 1, tip: "打断（Esc）" },
    T: { height: 9, fill: "var(--act)", opacity: 1, tip: "Agent 在调工具" },
    E: { height: 12, fill: "var(--warn)", opacity: 0.72, tip: "工具报错" },
    A: { height: 9, fill: "var(--act)", opacity: 1, tip: "Agent 在说话" },
    S: { height: 9, fill: "var(--act)", opacity: 1, tip: "系统消息" }
  };

  // One symbol per bin, picked by the server (`strip`). Its `bins` cells only carry counts, so they cannot say tool / error / idle.
  function mapStripBins(strip) {
    return Array.from(String(strip || "")).map((ch) => {
      const spec = STRIP_KIND_SPEC[ch] || null;
      return {
        kind: ch,
        isIdle: !spec,
        height: spec ? spec.height : 2,
        fill: spec ? spec.fill : "var(--idle)",
        opacity: spec ? spec.opacity : 1,
        tip: spec ? spec.tip : "空闲"
      };
    });
  }

  function describeAiText(aiObj, facts = null) {
    if (typeof aiObj === "string") {
      const t = aiObj.trim();
      return t
        ? { status: "ready", text: fillPlaceholders(t, facts), isReady: true }
        : { status: "not_generated", text: "", isReady: false };
    }
    if (!aiObj || typeof aiObj !== "object") {
      return { status: "not_generated", text: "", isReady: false };
    }
    const status = String(aiObj.status || "not_generated");
    const rawText = aiObj.text ? fillPlaceholders(aiObj.text, facts) : "";
    return {
      status,
      text: rawText,
      isReady: (status === "ready" || status === "stale") && Boolean(rawText.trim()),
      error: aiObj.error || null,
      provider: aiObj.provider || null
    };
  }

  function normalizeVerdict(raw) {
    const v = String(raw || "").toLowerCase();
    if (v === "smooth" || v === "good" || v === "success") return "smooth";
    if (v === "recovered" || v === "neutral") return "recovered";
    if (v === "failed" || v === "bad" || v === "unresolved") return "failed";
    return "unknown";
  }

  function normalizeTaskSummary(raw) {
    if (!raw) return null;
    const smooth = Number(raw.smooth_count ?? raw.good_count ?? 0);
    const recovered = Number(raw.recovered_count ?? raw.neutral_count ?? 0);
    const failed = Number(raw.failed_count ?? raw.bad_count ?? 0);
    const unknown = Number(raw.unknown_count ?? 0);
    const interactive = Number(
      raw.interactive_count ?? raw.subtask_count ?? smooth + recovered + failed + unknown
    );
    const judged = Number(raw.judged_count ?? smooth + recovered + failed);
    const excluded = Number(
      raw.excluded_non_interactive_count ?? raw.excluded_count ?? raw.non_interactive_count ?? 0
    );
    const successRate =
      raw.success_rate_pct != null
        ? Number(raw.success_rate_pct)
        : judged > 0
        ? Math.round(((smooth + recovered) / judged) * 100)
        : null;

    return {
      ...raw,
      task_id: raw.task_id,
      task_name: raw.task_name || "未命名任务",
      folder_path: raw.folder_path || null,
      is_folderless: Boolean(
        !raw.is_ai_card &&
          (raw.is_folderless || (!raw.folder_path && String(raw.task_id || "").startsWith("role:")))
      ),
      is_ai_card: Boolean(raw.is_ai_card || String(raw.task_id || "").startsWith("ai-card:")),
      card_status: raw.card_status || "",
      source_folders: Array.isArray(raw.source_folders) ? raw.source_folders : [],
      card_provider: raw.card_provider || "",
      smooth_count: smooth,
      recovered_count: recovered,
      failed_count: failed,
      unknown_count: unknown,
      interactive_count: interactive,
      judged_count: judged,
      excluded_count: excluded,
      success_rate_pct: successRate,
      wilson_low_pct: raw.success_ci_low_pct ?? raw.wilson_low_pct ?? null,
      wilson_high_pct: raw.success_ci_high_pct ?? raw.wilson_high_pct ?? null,
      trend_delta_pt: raw.prev_window_delta_pct ?? raw.prev_delta_pct ?? raw.trend_delta_pt ?? null,
      turns_median: raw.turns_median ?? raw.avg_turns ?? 0,
      turns_p90: raw.turns_p90 ?? null,
      total_turns: Number(raw.total_turns ?? 0),
      total_queued: Number(raw.total_queued ?? 0),
      active_secs_median: raw.active_secs_median ?? raw.avg_duration_secs ?? null,
      active_secs_p90: raw.active_secs_p90 ?? null,
      active_secs_total: raw.active_secs_total ?? null,
      tokens_median: raw.output_tokens_median ?? raw.tokens_median ?? null,
      tokens_p90: raw.output_tokens_p90 ?? raw.tokens_p90 ?? null,
      tokens_total: raw.output_tokens_total ?? raw.tokens_total ?? raw.est_output_tokens ?? 0,
      input_tokens_total: raw.input_tokens_total ?? 0,
      cache_tokens_total: raw.cache_tokens_total ?? 0,
      token_source: raw.token_source || (raw.output_tokens_total > 0 ? "usage" : "estimated"),
      feature_comparisons: Array.isArray(raw.feature_comparisons) ? raw.feature_comparisons : []
    };
  }

  function normalizeSubtask(sub) {
    const verdict = normalizeVerdict(sub.verdict_label || sub.case_verdict);
    const source = sub.verdict_source || "rule";
    const tokens = Number(sub.real_output_tokens || sub.output_tokens || sub.est_output_tokens || 0);
    const dur = sub.active_duration_secs ?? sub.duration_secs ?? null;
    return {
      ...sub,
      verdict_label: verdict,
      verdict_source: source,
      verdict_reason: sub.verdict_reason || sub.case_reason || "",
      turning_quote: sub.turning_point_quote || sub.turning_quote || sub.key_turning_point || "",
      display_tokens: tokens,
      queued_count: Number(sub.queued_count ?? 0),
      token_source: sub.token_source || (sub.real_output_tokens > 0 ? "usage" : "estimated"),
      active_duration_secs: dur
    };
  }

  function isDistinctTurningQuote(quote, goal) {
    const q = String(quote || "").trim();
    if (!q) return false;
    const g = String(goal || "").trim();
    if (!g) return true;
    const norm = (s) => s.replace(/[\s\p{P}\p{S}]+/gu, "").toLowerCase();
    const nq = norm(q);
    const ng = norm(g);
    if (!nq) return false;
    const probe = nq.slice(0, Math.min(14, nq.length));
    if (probe.length >= 6 && ng.includes(probe)) return false;
    return true;
  }

  const TRACE_PLANETS = [
    {
      id: "planet-research",
      name: "投研与深度分析星球",
      host: "基本面研究主理人（筹备中）",
      tagline: "聚焦财报拆解、纪要交叉验证与模型复盘，专治 AI 编数据、漏出处。",
      accent: "#B87A19",
      ring: "#F2C66D",
      core: "#E49B2A",
      keywords: [
        "研究", "投研", "个股", "分析", "财报", "估值", "宏观", "券商",
        "research", "invest", "stock", "mkt", "equity", "finance", "macro", "bio"
      ],
      topics: ["财报数据出处核验", "专家纪要交叉对比", "估值模型防幻觉"],
      samples: [
        {
          kind: "顺手模板",
          title: "要求 AI 先列数据出处和口径，再输出研报结论",
          note: "把「无出处数字一律标待核实」写进首轮约束，显著减少返工"
        },
        {
          kind: "避坑清单",
          title: "多份纪要冲突时禁止自动平均，必须单独列出分歧点",
          note: "防止模型把不同口径的数字悄悄揉在一起"
        },
        {
          kind: "Skill 方向",
          title: "财报与纪要核验包（上线后一键装进项目）",
          note: "附带脱敏 Trace 对照与反例说明"
        }
      ]
    },
    {
      id: "planet-agent",
      name: "AI 智能体开发星球",
      host: "Agent 工程主理人（筹备中）",
      tagline: "拆解多步工具调用、上下文裁剪与编排排错，让 Agent 稳定收口。",
      accent: "#2D7A36",
      ring: "#8BD47E",
      core: "#3D9A48",
      keywords: [
        "智能体", "大模型", "agent", "langgraph", "mcp", "codex", "claude", "cursor", "llm",
        "trace", "workflow", "skill", "prompt", "eval", "rag", "openai", "gemini", "swarm"
      ],
      topics: ["多步工具排错", "上下文与记忆裁剪", "评估基准防回归"],
      samples: [
        {
          kind: "顺手模板",
          title: "改 Agent 编排前先锁一条最小复现输入，改完跑真实链路",
          note: "避免只看单测通过，真实工具调用却卡死"
        },
        {
          kind: "避坑清单",
          title: "连续两轮同类报错时立刻停下查前提，禁止盲打补丁",
          note: "高频长会话翻车大多来自错误前提越补越深"
        },
        {
          kind: "Skill 方向",
          title: "MCP 与多代理调试排错包（上线后开放互换）",
          note: "收录高胜率排错路径与不适用场景边界"
        }
      ]
    },
    {
      id: "planet-product",
      name: "产品体验与界面打磨星球",
      host: "设计工程师主理人（筹备中）",
      tagline: "消灭 AI 模板味、布局遮挡与生硬文案，把原型一次打磨到顺眼。",
      accent: "#C14E1A",
      ring: "#F4A478",
      core: "#DF6A34",
      keywords: [
        "产品", "设计", "体验", "界面", "交互", "原型", "视觉", "前端",
        "ui", "ux", "design", "frontend", "ios", "swift", "app", "web", "css", "html"
      ],
      topics: ["消灭 AI 模板味", "桌面与移动端排版", "人话文案润色"],
      samples: [
        {
          kind: "顺手模板",
          title: "改界面前先定视口尺寸与视觉参照，改完截图肉眼验收",
          note: "直接堵住元素重叠、滚动条溢出和按钮高低不齐"
        },
        {
          kind: "避坑清单",
          title: "禁止把内部需求黑话直接当界面标题，用用户日常语言写按钮",
          note: "让非工程用户一眼看懂每个区块要干嘛"
        },
        {
          kind: "Skill 方向",
          title: "去模板味视觉验收包（上线后开放互换）",
          note: "覆盖桌面端与移动端的高频界面返工坑"
        }
      ]
    },
    {
      id: "planet-eng",
      name: "全栈工程与发布运维星球",
      host: "系统与发布主理人（筹备中）",
      tagline: "沉淀构建排错、数据库迁移、环境漂移与上线检查的实战 Trace。",
      accent: "#355C8C",
      ring: "#8DB6E6",
      core: "#4874AB",
      keywords: [
        "开发与发布", "发布维护", "全栈", "发布", "维护", "工程", "后端", "运维", "数据库", "脚本", "架构",
        "rust", "deploy", "db", "database", "sql", "docker", "cloud", "server", "cli", "release", "infra"
      ],
      topics: ["根因排查路径", "环境漂移与发布核对", "重构不破契约"],
      samples: [
        {
          kind: "顺手模板",
          title: "发版前先核对真实返回与环境变量差异，不把退出码 0 当验收",
          note: "把线上事故拦截在本地预检阶段"
        },
        {
          kind: "避坑清单",
          title: "共享模块改 bug 先全局搜调用方，禁止只修单点留暗雷",
          note: "减少修完一处另一处统计口径漂移"
        },
        {
          kind: "Skill 方向",
          title: "发布与排错核对清单包（上线后开放互换）",
          note: "沉淀团队通用上线守则与回滚路径"
        }
      ]
    },
    {
      id: "planet-content",
      name: "内容创作与传播星球",
      host: "专栏编辑主理人（筹备中）",
      tagline: "交换选题筛选、去 AI 腔大白话改写与图文排版的真实协作流程。",
      accent: "#7D4A8C",
      ring: "#CFA5DC",
      core: "#9760A8",
      keywords: [
        "内容", "编辑", "传播", "写作", "文章", "专栏", "图文", "小红书", "公众号", "文案", "精选",
        "content", "newsletter", "article", "copy", "blog", "daily", "slide", "deck", "flyer"
      ],
      topics: ["去 AI 腔大白话", "选题与素材提炼", "多端图文导出"],
      samples: [
        {
          kind: "顺手模板",
          title: "先定禁用黑话清单和目标读者，再让 AI 逐段改写润色",
          note: "避免满篇学术词、硬译英文和空洞总分总"
        },
        {
          kind: "避坑清单",
          title: "导出竖图或 PDF 后必须逐页检查裁切和字号，不能盲信代码",
          note: "防止文字挤出画布或标题断行难看"
        },
        {
          kind: "Skill 方向",
          title: "大白话写作与排版检查包（上线后开放互换）",
          note: "适合资讯精选、研究解读和社媒长图文"
        }
      ]
    },
    {
      id: "planet-indie",
      name: "独立产品与商业化星球",
      host: "独立开发者主理人（筹备中）",
      tagline: "面向一人团队：交换需求验证、冷启动文案、定价页与用户反馈复盘。",
      accent: "#28747A",
      ring: "#86CDD2",
      core: "#3A949B",
      keywords: [
        "独立", "商业", "增长", "定价", "冷启动", "融资", "路演",
        "startup", "yc", "saas", "growth", "launch", "landing", "pricing"
      ],
      topics: ["需求验证访谈", "冷启动增长实验", "单人提效工作流"],
      samples: [
        {
          kind: "顺手模板",
          title: "用用户真实截图和原话驱动改版，一次只解决最痛的 3 个点",
          note: "避免自我感动式堆功能，越做越重"
        },
        {
          kind: "避坑清单",
          title: "核心路径跑通前不做重平台化抽象，先用最小闭环验证留存",
          note: "把有限的算力和精力花在真正影响复购的体验上"
        },
        {
          kind: "Skill 方向",
          title: "独立开发冷启动复盘包（上线后开放互换）",
          note: "整理真实产品迭代 Trace 与避坑要点"
        }
      ]
    }
  ];

  function matchesPlanetKeyword(hay, kw) {
    if (/^[a-z0-9]{1,3}$/i.test(kw)) {
      return new RegExp(`(^|[^a-z0-9])${kw}([^a-z0-9]|$)`, "i").test(hay);
    }
    return hay.includes(kw);
  }

  function computeMatchedPlanets(rolesInput, tasksInput, joinedSet) {
    const roles = (rolesInput || []).filter((r) => r && r.role_id !== "general" && r.role_id !== "other");
    const tasks = (tasksInput || []).filter((t) => t && !t.is_folderless);
    const joined = joinedSet instanceof Set ? joinedSet : new Set(joinedSet || []);

    const scored = TRACE_PLANETS.map((planet) => {
      const kws = planet.keywords.map((k) => k.toLowerCase());
      const matchedRoles = [];
      const matchedTasks = [];
      let roleSessions = 0;

      for (const r of roles) {
        const hay = `${r.role_title || r.role_name || ""} ${r.role_subtitle || r.description || ""}`.toLowerCase();
        if (kws.some((kw) => matchesPlanetKeyword(hay, kw))) {
          matchedRoles.push({
            name: r.role_title || r.role_name || r.role_id,
            sessions: Number(r.session_count || r.sessions || 0)
          });
          roleSessions += Number(r.session_count || r.sessions || 0);
        }
      }

      const seenTaskKeys = new Set();
      for (const t of tasks) {
        const dedupKey = String(t.task_id || t.task_name || "").trim().toLowerCase();
        const nameKey = String(t.task_name || "").trim().toLowerCase();
        if ((dedupKey && seenTaskKeys.has(dedupKey)) || (nameKey && seenTaskKeys.has(`name:${nameKey}`))) {
          continue;
        }
        const hay = `${t.task_name || ""} ${t.folder_path || ""} ${t.task_summary || ""} ${(t.source_folders || []).join(" ")}`.toLowerCase();
        if (kws.some((kw) => matchesPlanetKeyword(hay, kw))) {
          if (dedupKey) seenTaskKeys.add(dedupKey);
          if (nameKey) seenTaskKeys.add(`name:${nameKey}`);
          matchedTasks.push({
            task_id: t.task_id,
            task_name: t.task_name,
            count: Number(t.interactive_count || 0)
          });
        }
      }

      matchedTasks.sort((a, b) => b.count - a.count);
      const matchScore =
        matchedRoles.length * 45 +
        Math.min(matchedTasks.length, 4) * 18 +
        Math.min(roleSessions, 60) * 0.25;
      const matchLevel =
        matchScore >= 45 || (matchedRoles.length > 0 && matchedTasks.length > 0)
          ? "high"
          : matchScore > 0
          ? "related"
          : "explore";

      let matchReason = "适合拓展同类 Agent 实战经验";
      if (matchedRoles.length && matchedTasks.length) {
        matchReason = `命中「${matchedRoles[0].name}」与 ${matchedTasks.slice(0, 2).map((x) => x.task_name).join("、")}`;
      } else if (matchedRoles.length) {
        matchReason = `命中你本机识别的工作领域「${matchedRoles.slice(0, 2).map((x) => x.name).join("、")}」`;
      } else if (matchedTasks.length) {
        matchReason = `命中你的活跃任务 ${matchedTasks.slice(0, 2).map((x) => x.task_name).join("、")}`;
      }

      return {
        ...planet,
        matchedRoles,
        matchedTasks: matchedTasks.slice(0, 4),
        matchScore,
        matchLevel,
        matchReason,
        joined: joined.has(planet.id)
      };
    });

    scored.sort((a, b) => b.matchScore - a.matchScore);
    return scored;
  }

  // Apple WWDC "Designing Fluid Interfaces" pure motion physics
  function projectMomentum(initialVelocityPxPerSec, decelerationRate = 0.998) {
    const v = Number(initialVelocityPxPerSec || 0);
    const d = Math.min(0.9995, Math.max(0.5, Number(decelerationRate || 0.998)));
    return (v / 1000) * (d / (1 - d));
  }

  function rubberband(overshoot, dimension, constant = 0.55) {
    const o = Number(overshoot || 0);
    const dim = Math.max(1, Number(dimension || 1));
    const c = Math.max(0.01, Number(constant || 0.55));
    return (o * dim * c) / (dim + c * Math.abs(o));
  }

  function stepSpring(value, velocity, target, dtSec, dampingRatio = 1.0, response = 0.34) {
    const dt = Math.min(0.05, Math.max(0.001, Number(dtSec || 0.016)));
    const resp = Math.max(0.05, Number(response || 0.34));
    const zeta = Math.max(0.1, Number(dampingRatio || 1.0));
    const omega = (2 * Math.PI) / resp;
    const stiffness = omega * omega;
    const damping = 2 * zeta * omega;

    // Symplectic Euler with small substeps for ProMotion 120Hz / 60Hz stability
    const subSteps = 4;
    const h = dt / subSteps;
    let x = Number(value || 0);
    let v = Number(velocity || 0);
    const dest = Number(target || 0);
    for (let i = 0; i < subSteps; i++) {
      const accel = -stiffness * (x - dest) - damping * v;
      v += accel * h;
      x += v * h;
    }
    const settled = Math.abs(x - dest) < 0.35 && Math.abs(v) < 4.0;
    return settled ? { value: dest, velocity: 0, settled: true } : { value: x, velocity: v, settled: false };
  }

  // ---- Home farm: one plant per interactive session (rows from GET /api/farm) ----
  // Verdicts, 句 and tokens come per session from the server (the task page's rows); the farm only adds
  // them up for the window and the field on screen.

  const FARM_OUTCOME = { smooth: "s", recovered: "r", ongoing: "o", failed: "f" }; // anything else is 待判 "u"
  const FARM_METRIC = { t: (s) => s.msgs, act: (s) => s.act, k: (s) => s.tokens };
  const FARM_DAY_MS = 86400000;

  function normalizeFarmSession(raw) {
    const r = raw || {};
    const n = (v) => Math.max(0, Number(v) || 0);
    return {
      id: String(r.session_id || ""),
      agent: String(r.agent_id || ""),
      endedAt: Number(r.ended_at_ms) || 0,
      act: n(r.active_secs),
      msgs: n(r.turns) + n(r.queued), // 句: everything you said, 插话 included (the task page's count)
      queued: n(r.queued),
      esc: n(r.interrupts),
      corr: n(r.corrections),
      tokens: n(r.tokens),
      goal: String(r.goal || ""),
      last: String(r.deliverable || ""),
      folderId: String(r.folder_id || ""),
      folderName: String(r.folder_name || ""),
      taskId: r.task_id ? String(r.task_id) : "",
      outcome: FARM_OUTCOME[r.verdict] || "u",
      source: r.verdict_source === "human" || r.verdict_source === "llm" ? r.verdict_source : "rule",
      reason: String(r.verdict_reason || ""), // why the rule, or the AI, called it so
      // The AI judge's 完成度 (0–100) and the line of yours it rested on; only on the AI's calls.
      score: r.ai_score == null ? null : Number(r.ai_score),
      quote: String(r.ai_quote || ""),
      event: String(r.ai_event || "")
    };
  }

  // What a watered plant shakes out (at most 5 slips): your lines — the opening, a turn and the last — then the
  // files its Agent wrote, newest first. Each keeps the event it opens in the conversation.
  function farmSpillItems(strip, files, max = 5) {
    const lines = ((strip && strip.pins) || []).filter((q) => q.moment_kind !== "interrupt" && q.quote);
    const turn = lines.find((q, i) => i > 0 && q.moment_kind === "correction") || lines[1];
    const pick = lines.length > 3 ? [...new Set([lines[0], turn, lines[lines.length - 1]])] : lines;
    const out = pick.map((q) => ({ kind: "line", text: String(q.quote), tip: String(q.label || ""), eventId: String(q.event_id || "") }));
    for (const f of files || []) {
      const path = String((f && f.path) || "");
      if (path) out.push({ kind: "file", text: path.split("/").filter(Boolean).pop() || path, tip: path, eventId: String(f.event_id || "") });
    }
    return out.slice(0, max);
  }

  // When a session ran, for a card: one day → "12-11 02:25–03:15"; across days → "12-02 开始，12-11 08:48 结束".
  function farmWhen(startMs, endMs) {
    const p2 = (n) => String(n).padStart(2, "0");
    const md = (d) => `${p2(d.getMonth() + 1)}-${p2(d.getDate())}`;
    const hm = (d) => `${p2(d.getHours())}:${p2(d.getMinutes())}`;
    const b = new Date(endMs);
    if (!(startMs > 0) || startMs > endMs) return `${md(b)} ${hm(b)} 结束`;
    const a = new Date(startMs);
    return md(a) === md(b) ? `${md(b)} ${hm(a)}–${hm(b)}` : `${md(a)} 开始，${md(b)} ${hm(b)} 结束`;
  }

  function farmDayKey(ms) {
    const d = new Date(ms);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  // 今天 = since local midnight; 7 / 30 天 = the task page's cutoff (now − N × 24 h), so the counts agree.
  function farmWindowStart(now, days) {
    if (days > 1) return now - days * FARM_DAY_MS;
    const d = new Date(now);
    d.setHours(0, 0, 0, 0);
    return d.getTime();
  }

  // Height = rank in five steps (quintile cut points), so every metric spreads the same way.
  function farmCuts(sessions, metric) {
    const get = FARM_METRIC[metric] || FARM_METRIC.t;
    const v = (sessions || []).map(get).sort((a, b) => a - b);
    return v.length ? [0.2, 0.4, 0.6, 0.8].map((p) => v[Math.floor(v.length * p)]) : [];
  }

  function farmStage(session, metric, cuts) {
    const v = (FARM_METRIC[metric] || FARM_METRIC.t)(session);
    let st = 0;
    while (st < cuts.length && v >= cuts[st]) st++;
    return st;
  }

  function farmTally(sessions) {
    const t = { s: 0, r: 0, o: 0, f: 0, u: 0 };
    for (const s of sessions || []) t[s.outcome] += 1;
    return t;
  }

  // What the AI judge reads when you walk into a field (POST /api/farm/judge): the plants nobody has called yet,
  // neither you nor the AI, newest first; the server reads at most 40 a run.
  function farmJudgeIds(sessions, max = 40) {
    return (sessions || [])
      .filter((s) => s.source === "rule")
      .sort((a, b) => b.endedAt - a.endedAt)
      .slice(0, max)
      .map((s) => s.id);
  }

  // The AI judge's calls in one line: "成了 3 · 还在做 2 · 翻车 1 · 说不准 1" (empty kinds left out).
  function farmJudgeSummary(verdicts) {
    const n = { 成了: 0, 还在做: 0, 翻车: 0, 说不准: 0 };
    for (const v of verdicts || []) {
      const l = v && v.label;
      n[l === "smooth" || l === "recovered" ? "成了" : l === "ongoing" ? "还在做" : l === "failed" ? "翻车" : "说不准"] += 1;
    }
    return Object.entries(n)
      .filter(([, c]) => c)
      .map(([k, c]) => `${k} ${c}`)
      .join(" · ");
  }

  // 成功率 = (顺利 + 先错后对) ÷ 已判, as on the task page; null while nothing is judged.
  function farmRate(t) {
    const judged = t.s + t.r + t.f;
    return judged ? { pct: Math.round(((t.s + t.r) / judged) * 100), judged } : null;
  }

  function farmQuality(sessions) {
    let msgs = 0;
    let corr = 0;
    let esc = 0;
    for (const s of sessions || []) {
      msgs += s.msgs;
      corr += s.corr;
      esc += s.esc;
    }
    return taskQualityLabel(msgs, corr, esc);
  }

  // 「成了」 is 先错后对 when the session had any 纠偏 or 打断, else 顺利.
  function farmGoodVerdict(s) {
    return s.corr + s.esc > 0 ? "recovered" : "smooth";
  }

  // 等你收: sessions that ended since yesterday's midnight in which you said at least 3 句.
  function farmHarvestList(sessions, now) {
    const d = new Date(now);
    d.setHours(0, 0, 0, 0);
    d.setDate(d.getDate() - 1);
    const from = d.getTime();
    return (sessions || []).filter((s) => s.endedAt >= from && s.msgs >= 3);
  }

  // One harvest round: at most 3 plants, few enough to finish. Sessions of the tasks you picked as 主菜 come
  // first, then the tallest by 高矮; ones you skipped wait until nothing else is left; ones you judged never.
  const FARM_ROUND = 3;
  function farmHarvestRound(sessions, now, opts = {}) {
    const get = FARM_METRIC[opts.metric] || FARM_METRIC.t;
    const main = opts.mainTaskIds || new Set();
    const skipped = opts.skipped || new Set();
    const rank = (s) => (skipped.has(s.id) ? 2 : 0) + (main.has(s.taskId) ? 0 : 1);
    return farmHarvestList(sessions, now)
      .filter((s) => s.source !== "human")
      .sort((a, b) => rank(a) - rank(b) || get(b) - get(a))
      .slice(0, FARM_ROUND)
      .map((s) => s.id);
  }

  // Days in a row on which you judged at least one session, ending today, or yesterday while today is still open.
  // ponytail: the payload keeps about 30 days of judgments, so a longer streak reads as about 30.
  function farmStreak(judgedAtMs, now) {
    const days = new Set((judgedAtMs || []).map(farmDayKey));
    const d = new Date(now);
    d.setHours(12, 0, 0, 0); // stepping back from noon never skips or repeats a date across a DST change
    const today = days.has(farmDayKey(d.getTime()));
    if (!today) d.setDate(d.getDate() - 1);
    let n = 0;
    while (days.has(farmDayKey(d.getTime()))) {
      n += 1;
      d.setDate(d.getDate() - 1);
    }
    return { days: n, today };
  }

  // Fields: one per task card plus 没归进任务, or one per folder (the 15 biggest, the rest folded into one).
  // Biggest first; a field keeps its place when 高矮 changes. Inside a field the tallest plants come first.
  function farmPlots(sessions, tasks, mode, metric) {
    let list;
    if (mode === "folder") {
      const by = new Map();
      for (const s of sessions || []) {
        if (!by.has(s.folderId)) {
          by.set(s.folderId, { key: `f:${s.folderId}`, name: s.folderName || "（没有文件夹）", kind: "folder", taskId: s.folderId, sessions: [] });
        }
        by.get(s.folderId).sessions.push(s);
      }
      list = [...by.values()].sort((a, b) => b.sessions.length - a.sessions.length);
      if (list.length > 16) {
        const rest = list.splice(15);
        list.push({ key: "f-other", name: `其他 ${rest.length} 个文件夹`, kind: "rest", sessions: rest.flatMap((p) => p.sessions) });
      }
    } else {
      const byTask = new Map(
        (tasks || []).map((t) => [t.task_id, { key: `t:${t.task_id}`, name: t.title, kind: "task", taskId: t.task_id, task: t, sessions: [] }])
      );
      const rest = { key: "t-rest", name: "没归进任务", kind: "rest", sessions: [] };
      for (const s of sessions || []) (byTask.get(s.taskId) || rest).sessions.push(s);
      list = [...byTask.values(), rest];
    }
    const get = FARM_METRIC[metric] || FARM_METRIC.t;
    list = list.filter((p) => p.sessions.length).sort((a, b) => b.sessions.length - a.sessions.length);
    for (const p of list) p.sessions.sort((a, b) => get(b) - get(a));
    return list;
  }

  // Overview: each field a tilled bed sized to its crops, at one pixel scale (u) for the whole farm, stacked in
  // k garden columns; the biggest scale that fits wins. `fields` come in display order ({ n, pile }); piles go
  // last. Returns { beds (same order as `fields`), dy } or null when even the smallest scale overflows.
  function farmPackBeds(fields, W, H, compact) {
    const GAP = compact ? 10 : 14;
    const SIGN = compact ? 20 : 22; // the sign board above each bed
    const SG = 3;
    const order = fields.map((f, i) => ({ ...f, i }));
    order.sort((a, b) => Number(a.pile) - Number(b.pile) || a.i - b.i);
    const layout = (k, u, capH) => {
      const colW = (W - (k - 1) * GAP) / k;
      const cw = 14 * u;
      const p = 16 * u;
      const head = 11 * u;
      const pad = Math.max(4, 2 * u);
      const tops = Array(k).fill(0);
      const beds = [];
      for (const f of order) {
        let pick = null;
        for (let s = 1; s <= k && !pick; s++) {
          const w = s * colW + (s - 1) * GAP;
          const c = Math.floor((w - 2 * pad) / cw);
          if (c < 1) continue;
          let rows = Math.ceil(f.n / c);
          if (capH) rows = Math.min(rows, Math.max(1, Math.floor((capH - SIGN - SG - head - 2 * pad) / p)));
          const h = SIGN + SG + rows * p + head + 2 * pad;
          if (s < k && (h > H * 0.6 || h - SIGN - SG > w)) continue; // a bed taller than wide takes more columns
          for (let a = 0; a + s <= k; a++) {
            const top = Math.max(...tops.slice(a, a + s));
            if (!pick || top < pick.top) pick = { s, a, top, w, c, rows, h };
          }
        }
        if (!pick) return null;
        const cap = pick.rows * pick.c;
        const m = Math.min(f.n, cap);
        const cols = Math.ceil(m / Math.ceil(m / pick.c));
        const bw = cols * cw + 2 * pad;
        const x = pick.a * (colW + GAP) + (pick.w - bw) / 2;
        beds[f.i] = { u, cw, p, head, pad, cols, cap, w: bw, h: pick.h - SIGN - SG, x, y: pick.top, room: pick.w - (pick.w - bw) / 2, sign: SIGN + SG };
        for (let a = pick.a; a < pick.a + pick.s; a++) tops[a] = pick.top + pick.h + GAP;
      }
      const used = Math.max(...tops) - GAP;
      return used <= H ? { beds, dy: (H - used) / 2 } : null;
    };
    for (const u of compact ? [2, 1.5, 1] : [3, 2.5, 2, 1.5, 1]) {
      for (const k of compact ? [2, 3, 4] : [3, 4, 2]) {
        const L = layout(k, u);
        if (L) return L;
      }
    }
    for (const f of [0.45, 0.3, 0.2]) {
      for (const k of [3, 4, 5]) {
        const L = layout(k, 1, H * f); // past the smallest scale, the shortest rows go behind +N
        if (L) return L;
      }
    }
    return null;
  }

  // 逐块: one field to walk in. World units: 16 sprite pixels = 1, so a plant sprite (14×28) is PW × PH and the
  // mascot (20×20) 1.25 across; the bed's soil lies BED above the grass; +z runs away from where you start.
  const FARM_WALK = { PW: 0.875, PH: 1.75, BED: 0.25, SX: 1.75, SZ: 3, MX: 1.1, MZ: 1.3 };

  // Plants a plant's width apart in rows across x and an aisle the mascot fits in between rows, every row on one
  // column grid so the gaps line up into paths; the first ones (farmPlots puts the tallest first) in the back row,
  // the short row at the front. Returns { plants: [{ k, x, z }], rows (z, back to front), cols, bed, sx, sz }.
  function farmWalkField(n) {
    const { SX, SZ, MX, MZ } = FARM_WALK;
    const R = Math.max(1, Math.round(Math.sqrt((n * SX) / SZ)));
    const C = Math.max(1, Math.ceil(n / R));
    const plants = [];
    const rows = [];
    for (let i = 0; i < R; i++) {
      const z = ((R - 1) / 2 - i) * SZ;
      const c = i < R - 1 ? C : n - C * (R - 1);
      const j0 = Math.floor((C - c) / 2);
      rows.push(z);
      for (let j = 0; j < c; j++) plants.push({ k: plants.length, x: (j0 + j - (C - 1) / 2) * SX, z });
    }
    const hx = ((C - 1) / 2) * SX + MX;
    const hz = ((R - 1) / 2) * SZ + MZ;
    return { plants, rows, cols: C, bed: { x0: -hx, x1: hx, z0: -hz, z1: hz }, sx: SX, sz: SZ };
  }

  // A level camera { x, z, h (eye height), yaw (0 looks along +z), F (focal length, px), cx (screen centre),
  // hY (horizon row) } whose horizon may sit off centre, so standing things stay upright. [screen x, y, depth].
  function farmWalkProject(c, x, y, z) {
    const dx = x - c.x;
    const dz = z - c.z;
    const s = Math.sin(c.yaw);
    const k = Math.cos(c.yaw);
    const d = dx * s + dz * k;
    return [c.cx + ((dx * k - dz * s) * c.F) / d, c.hY + ((c.h - y) * c.F) / d, d];
  }

  // 全景: where to stand to see the whole field before walking in. Off its front right looking down ~23°, the bed's
  // centre a little below the middle of the W×H screen (`top` rows sit under the view bar) and centred across it (a
  // shift of the lens, so standing things stay upright); backed off until the bed fits with grass round it, but
  // never so far that the front row drops much under its own pixel size (a big field then runs on past the edges
  // and toward the horizon), nor closer than the size a plant is drawn at.
  function farmWalkView(field, W, H, top) {
    const { PH, BED } = FARM_WALK;
    const F = W;
    const yaw = -0.36;
    const tanE = 0.42;
    const hY = top + 0.6 * (H - top) - F * tanE;
    const s = Math.sin(yaw);
    const k = Math.cos(yaw);
    const { x0, x1, z0, z1 } = field.bed;
    const mx = (x0 + x1) / 2;
    const mz = (z0 + z1) / 2;
    const at = (D) => ({ x: mx - s * D, z: mz - k * D, h: BED + D * tanE, yaw, F, cx: W / 2, hY });
    const span = (c) => { // the bed on screen: [left, right, bottom], or null when part of it is behind you
      const q = [Infinity, -Infinity, -Infinity];
      for (const [x, z] of [[x0, z0], [x1, z0], [x0, z1], [x1, z1]]) {
        const [px, py, d] = farmWalkProject(c, x, 0, z);
        if (d < 0.5) return null;
        q[0] = Math.min(q[0], px);
        q[1] = Math.max(q[1], px);
        q[2] = Math.max(q[2], py);
      }
      return q;
    };
    let lo = 1;
    let hi = 500;
    for (let i = 0; i < 40; i++) {
      const m = (lo + hi) / 2;
      const q = span(at(m));
      if (q && q[1] - q[0] < W * 0.88 && q[2] < H * 0.96) hi = m;
      else lo = m;
    }
    const one = (F * PH) / 28; // the depth a plant is drawn at its own size
    const far = one / 0.82 - (field.rows[field.rows.length - 1] - mz) * k; // the front row at 0.82×
    const c = at(Math.min(Math.max(hi, one), far));
    const q = span(c);
    c.cx = W - (q[0] + q[1]) / 2;
    return c;
  }

  // One step of walking by (dx, dz), pushed clear of every plant and kept inside `box`.
  function farmWalkMove(p, dx, dz, plants, box, r = 0.22) {
    const m = r + 0.28;
    let x = p.x + dx;
    let z = p.z + dz;
    for (const q of plants) {
      const ex = x - q.x;
      const ez = z - q.z;
      const d = Math.hypot(ex, ez);
      if (d >= m) continue;
      x = q.x + (d > 1e-9 ? ex / d : 0) * m;
      z = q.z + (d > 1e-9 ? ez / d : -1) * m;
    }
    return { x: Math.min(box.x1, Math.max(box.x0, x)), z: Math.min(box.z1, Math.max(box.z0, z)) };
  }

  // 第一视角: the nearest plant straight ahead of a walker at p facing `yaw` (within `cone`, its offset to the side
  // over its depth: 0.32 is about 18° either way) whose depth is in (near, far); -1 when there is none.
  function farmWalkAhead(p, yaw, plants, near, far, cone = 0.32) {
    const s = Math.sin(yaw);
    const k = Math.cos(yaw);
    let best = -1;
    plants.forEach((q, i) => {
      const dx = q.x - p.x;
      const dz = q.z - p.z;
      const d = dx * s + dz * k;
      if (d > near && d < far && Math.abs(dx * k - dz * s) < cone * d) {
        far = d;
        best = i;
      }
    });
    return best;
  }

  // The mascot's way to plant k: along its aisle to the gap beside the plant's column (on `side`, ±1), down the
  // gap to the plant's aisle, then to the spot just in front of the plant that it waters from.
  function farmWalkRoute(from, field, k, side) {
    const q = field.plants[k];
    const spot = { x: q.x + side * 0.45, z: q.z - 1.05 };
    const gx = q.x + (side * field.sx) / 2;
    if (Math.abs(from.z - spot.z) < 0.05) return [spot];
    return [{ x: gx, z: from.z }, { x: gx, z: spot.z }, spot];
  }

  // This month, one cell per day: shade = sessions that ended that day; harvested = you judged something that day.
  // `untilWeekEnd` stops at the end of this week (the small window).
  function farmCalendar(sessions, judgedAtMs, now, untilWeekEnd) {
    const counts = new Map();
    for (const s of sessions || []) {
      const k = farmDayKey(s.endedAt);
      counts.set(k, (counts.get(k) || 0) + 1);
    }
    const stamps = new Set((judgedAtMs || []).map(farmDayKey));
    const d0 = new Date(now);
    const y = d0.getFullYear();
    const mo = d0.getMonth();
    const days = new Date(y, mo + 1, 0).getDate();
    const lead = (new Date(y, mo, 1).getDay() + 6) % 7; // weeks start on Monday
    const today = farmDayKey(now);
    const last = untilWeekEnd ? Math.min(days, d0.getDate() + 6 - ((d0.getDay() + 6) % 7)) : days;
    const cells = [];
    for (let day = 1; day <= last; day++) {
      const key = farmDayKey(new Date(y, mo, day).getTime());
      const n = key > today ? 0 : counts.get(key) || 0;
      cells.push({
        day,
        key,
        n,
        level: n === 0 ? 0 : n <= 5 ? 1 : n <= 10 ? 2 : n <= 20 ? 3 : 4,
        future: key > today,
        today: key === today,
        harvested: stamps.has(key)
      });
    }
    return { month: mo + 1, lead, cells };
  }

  function partitionAgentCheckup(agentCards) {
    const list = Array.isArray(agentCards) ? agentCards : [];
    const active = [];
    const lowSample = [];
    for (const ag of list) {
      const msgs = Number(ag?.msgs ?? ag?.human_msgs ?? 0);
      const sufficient = ag?.sample_sufficient != null ? Boolean(ag.sample_sufficient) : msgs >= 50;
      if (sufficient) active.push(ag);
      else lowSample.push(ag);
    }
    if (!active.length) {
      return { active: list.slice(), lowSample: [] };
    }
    return { active, lowSample };
  }

  // ---- 任务 board (GET /api/board): your three answers per task, the rule suggestions, the 待你点头 deck ----
  const BOARD_STAGES = [
    { key: "starting", label: "刚起步", pct: 20, desc: "刚理出头绪，还在搭架子或找资料" },
    { key: "halfway", label: "雏形已通", pct: 55, desc: "主干跑通了，正在定关键方案和体验" },
    { key: "finishing", label: "快收尾了", pct: 85, desc: "主体做完了，就差细节或最后验收" },
    { key: "done", label: "已收官", pct: 100, desc: "收进已收官，不再出现在这周的事里" }
  ];
  const BOARD_POSTURES = [
    { key: "exploring", short: "想方向", label: "还在想方向", cue: "先给方案对比和盲区提醒，不急着大改代码" },
    { key: "building", short: "闷头干", label: "正在闷头推进", cue: "少发散，按定好的方案推进，每一步都实际跑一遍" },
    { key: "polishing", short: "收口打磨", label: "收口打磨中", cue: "只修细节和验收，别顺手加需求或大改" },
    { key: "stuck", short: "破局", label: "卡住了，帮我破局", cue: "先别打补丁，只读排查前提，给最小的破局选项" }
  ];
  // 主菜 is only ever your pick: today's most important things, at most 3. Time spent is not importance.
  const BOARD_ENERGIES = [
    { key: "main", short: "主菜", desc: "眼下最重要的事，最多挑 3 件" },
    { key: "side", short: "顺手", desc: "顺手做，做没做完都不要紧" },
    { key: "fridge", short: "搁置", desc: "先放着，不占今天的注意力" }
  ];
  const BOARD_MAIN_CAP = 3;
  // ponytail: 4 天没动就建议搁置，这条线是拍的；看过真实反馈再调
  const BOARD_IDLE_FRIDGE = 4;

  function boardDuration(min) {
    const m = Math.max(0, Math.round(Number(min || 0)));
    if (m < 60) return `${m} 分钟`;
    const h = m / 60;
    return `${h >= 10 ? Math.round(h) : fmt1(h)} 小时`;
  }

  // What the rules would answer, each with its reason (规则判). 做到哪了 only when the organizer called the
  // task done; 什么状态 only 破局, after two judged sessions in a row went 翻车; 精力 always, but only 顺手
  // or 搁置: 主菜 is yours to pick.
  function boardSuggest(t) {
    const idle = t.idle_days;
    const sug = {};
    if (t.ai_status === "done") sug.stage = { key: "done", why: "AI 整理时标成了做完" };
    if (idle == null || idle >= BOARD_IDLE_FRIDGE) {
      sug.energy = { key: "fridge", why: idle == null ? "最近没动" : `${idle} 天没动了` };
    } else {
      sug.energy = { key: "side", why: `这周你在场约 ${boardDuration(t.you_week_min)}` };
    }
    const lj = t.last_judged || [];
    if (lj.length >= 2 && lj[0] === "failed" && lj[1] === "failed") {
      sug.posture = { key: "stuck", why: "最近两个判过的会话都翻车了" };
    }
    return sug;
  }

  // Whether the deck asks about a task. Only 主菜 are asked (the rest don't need your attention): while
  // 做到哪了 or 什么状态 is missing, or when a rule now disagrees with your answer and you haven't already
  // answered 「对，就这样」 to that same disagreement (ack_sig). 精力 itself is revisited by the morning pick.
  function boardAsk(t, sug = boardSuggest(t)) {
    const s = t.settings || {};
    if (s.stage === "done" || s.energy !== "main") return { missing: [], conflicts: [], sig: "", ask: false };
    const missing = ["stage", "posture"].filter((k) => !s[k]);
    const conflicts = [];
    if (s.stage && sug.stage && sug.stage.key !== s.stage) conflicts.push({ field: "stage", ...sug.stage });
    if (s.posture && sug.posture && sug.posture.key !== s.posture) conflicts.push({ field: "posture", ...sug.posture });
    const sig = conflicts.map((c) => `${c.field}:${c.key}`).sort().join("|");
    return { missing, conflicts, sig, ask: missing.length > 0 || (sig !== "" && sig !== (s.ack_sig || "")) };
  }

  // 主菜 / 顺手 / 搁置 by your answer, else by the rule; 已收官 last. Heaviest week first.
  function boardGroups(tasks) {
    const order = ["main", "side", "fridge", "done"];
    const by = Object.fromEntries(order.map((k) => [k, []]));
    for (const t of tasks || []) {
      const s = t.settings || {};
      by[s.stage === "done" ? "done" : s.energy || boardSuggest(t).energy.key].push(t);
    }
    return order
      .map((key) => ({ key, tasks: by[key].sort((a, b) => Number(b.you_week_min || 0) - Number(a.you_week_min || 0)) }))
      .filter((g) => g.tasks.length);
  }

  // The 待你点头 deck: the morning pick of today's 3 when it is due, then 主菜 to (re)answer, heaviest week
  // first, then AI-review lessons never saved or dropped.
  function boardDeck(tasks, pickDue = false) {
    const list = boardPickList(tasks);
    const pick = pickDue && list.length ? [{ kind: "pick" }] : [];
    const align = list
      .filter((t) => boardAsk(t).ask)
      .sort((a, b) => Number(b.you_week_min || 0) - Number(a.you_week_min || 0))
      .map((t) => ({ kind: "align", id: t.task_id }));
    const lessons = list.flatMap((t) =>
      (t.review?.cards || []).map((c, idx) => (c.saved ? null : { kind: "lesson", id: t.task_id, idx })).filter(Boolean)
    );
    return [...pick, ...align, ...lessons];
  }

  // What the morning pick offers: every task not 已收官, most time this week first.
  function boardPickList(tasks) {
    return (tasks || [])
      .filter((t) => (t.settings || {}).stage !== "done")
      .sort((a, b) => Number(b.you_week_min || 0) - Number(a.you_week_min || 0));
  }

  // What confirming the pick writes: picked → 主菜; a 主菜 left out goes back to the rule ("" clears it);
  // every other answer stays.
  function boardPickWrites(tasks, picked) {
    const on = new Set(picked);
    return boardPickList(tasks).flatMap((t) => {
      const cur = (t.settings || {}).energy || "";
      const next = on.has(t.task_id) ? "main" : cur === "main" ? "" : cur;
      return next === cur ? [] : [{ task_id: t.task_id, energy: next }];
    });
  }

  function boardShiftDay(ymd, n) {
    const d = new Date(`${ymd}T12:00:00`);
    d.setDate(d.getDate() + n);
    return farmDayKey(d.getTime());
  }

  // One cell per day, oldest first, ending today: 句数 and 较顺 / 一般 / 坎坷 (under 10 句 not judged).
  function boardStrip(t, today, n = 14) {
    const byDate = new Map((t.days || []).map((d) => [d.date, d]));
    return Array.from({ length: n }, (_, i) => {
      const date = boardShiftDay(today, i - (n - 1));
      const d = byDate.get(date);
      if (!d) return { date, msgs: 0, q: "none", label: "没动" };
      const q = taskQualityLabel(d.msgs, d.corr, d.intr);
      return { date, msgs: d.msgs, q: q ? q.key : "few", label: q ? q.label : "句少不判" };
    });
  }

  function boardDayWord(date, today) {
    if (date === today) return "今天";
    if (date === boardShiftDay(today, -1)) return "昨天";
    return "周" + "日一二三四五六"[new Date(`${date}T12:00:00`).getDay()];
  }

  // The farm panel's 每天, newest first. A session spoken in over several days is listed once, on the last of
  // them (where its last line is), so a long one doesn't repeat down the list; the days before only count it
  // in `carried`. `days` come oldest first, as GET /api/board sends them.
  function boardDayEntries(days) {
    const last = new Map();
    for (const d of days || []) for (const s of d.sessions || []) last.set(s.session_id, d.date);
    return (days || [])
      .slice()
      .reverse()
      .map((d) => {
        const ss = d.sessions || [];
        const ended = ss.filter((s) => last.get(s.session_id) === d.date);
        return { ...d, ended, carried: ss.length - ended.length };
      });
  }

  // The 交接本 you copy to the next Agent: only what you answered (never a rule guess), the organizer's
  // summary, the Agents' last lines, and the confirmed memory cards drawn from this task's sessions.
  function boardHandoff(t, organizedDay = "") {
    const s = t.settings || {};
    const st = BOARD_STAGES.find((x) => x.key === s.stage);
    const po = BOARD_POSTURES.find((x) => x.key === s.posture);
    const en = BOARD_ENERGIES.find((x) => x.key === s.energy);
    const L = [`# 交接本：${t.title}`];
    if (st) L.push(`做到哪了：${st.label}`);
    if (po) L.push(`现在：${po.label}。请${po.cue}。`);
    if (st?.key !== "done" && en) {
      L.push(
        {
          main: `这是我眼下最重要的 ${BOARD_MAIN_CAP} 件事之一。`,
          side: "这件事是顺手做的：别扩大范围。",
          fridge: "这件事先放着：别主动扩大范围，只做我明说的。"
        }[en.key]
      );
    }
    const facts = [];
    if (t.summary) facts.push(`现在到哪了${organizedDay ? `（${organizedDay} 整理）` : ""}：${t.summary}`);
    if (t.latest_deliverable) facts.push(`最近交付：${t.latest_deliverable}`);
    if (facts.length) L.push("", ...facts);
    const said = (t.days || [])
      .flatMap((d) => (d.sessions || []).filter((x) => x.last_line).map((x) => `- ${d.date.slice(5)}：${x.last_line}`))
      .slice(-2)
      .reverse();
    if (said.length) L.push("", "## 最近 Agent 交代的", ...said);
    if ((t.lessons || []).length) {
      L.push("", "## 这件事的经验", ...t.lessons.map((l) => `- ${l.title}：${l.do_this}${l.avoid ? `（别这样：${l.avoid}）` : ""}`));
    }
    if ((t.folders || []).length) L.push("", `常在这些目录：${t.folders.join("、")}`);
    return L.join("\n");
  }

  // Every AI the server can report (core-miner ProviderKind). `sub`: a CLI that runs on a subscription you are
  // signed in to; `key`: an API billed per use against a key in the environment; `none`: the rule engine.
  // `name` is what 设置 › AI 订阅 calls it, `label` what a badge or a tip calls it.
  const AI_SOURCES = {
    codex_cli: { group: "sub", name: "ChatGPT", label: "Codex CLI" },
    claude_cli: { group: "sub", name: "Claude", label: "Claude Code" },
    gemini_cli: { group: "sub", name: "Gemini", label: "Gemini CLI" },
    open_ai_api: { group: "key", name: "OpenAI API", label: "OpenAI API", env: "OPENAI_API_KEY" },
    anthropic_api: { group: "key", name: "Anthropic API", label: "Anthropic API", env: "ANTHROPIC_API_KEY" },
    gemini_api: { group: "key", name: "Gemini API", label: "Gemini API", env: "GEMINI_API_KEY" },
    offline_heuristic: { group: "none", name: "离线规则", label: "离线规则" }
  };
  const AI_GROUPS = [
    ["sub", "用你已有的订阅"],
    ["key", "用 API Key（按用量另付费）"],
    ["none", "不用 AI"]
  ];

  // 设置 › AI 订阅's rows: the server's providers in three groups (server order inside each), empty groups left out.
  // A kind this table doesn't know yet is shown under the keys by its own label rather than dropped.
  function aiSourceGroups(providers) {
    return AI_GROUPS.map(([key, title]) => ({
      key,
      title,
      rows: (providers || [])
        .filter((p) => (AI_SOURCES[p.kind]?.group || "key") === key)
        .map((p) => ({ ...p, name: AI_SOURCES[p.kind]?.name || p.label || p.kind, src: AI_SOURCES[p.kind] || {} }))
    })).filter((g) => g.rows.length);
  }

  // The AI every analysis uses: the saved pick while it is available, else the first available in the server's
  // order (a CLI before the keys, the rule engine last), else the rule engine.
  function pickProvider(providers, saved) {
    const ok = (providers || []).filter((p) => p.available);
    if (saved && ok.some((p) => p.kind === saved)) return saved;
    return ok[0]?.kind || "offline_heuristic";
  }

  // Text a model wrote (a task card's summary) carries the AI tag: only an AI from AI_SOURCES, never the rule engine
  // or a name this table doesn't know, so rule text can never pass as AI.
  function writtenByAi(provider) {
    const g = AI_SOURCES[provider]?.group;
    return g === "sub" || g === "key";
  }

  // ---- The session drawer's trace (GET /api/session/trace) ----
  // A row per line you said, with a bar for what the Agent did until your next one. Bars sit on the session's time
  // axis (the server caps idle gaps), so rows line up like a waterfall; an opened row zooms into its own span.
  const TRACE_KIND_LABEL = {
    read: "读文件",
    research: "搜索",
    edit: "改文件",
    run: "跑命令",
    verify: "跑测试",
    browser: "用浏览器",
    plan: "安排",
    other: "其他工具"
  };
  const TRACE_ASK_TAG = { first: "开场", correction: "纠偏", queued: "插话" };
  const TRACE_BREAK_MS = 60 * 60 * 1000; // a pause this long gets a line of its own
  const TRACE_MIN_PCT = 0.8; // a turn of a few seconds still shows a bar

  function traceGapWord(ms) {
    if (ms < 3_600_000) return `${Math.max(1, Math.round(ms / 60_000))} 分钟`;
    if (ms < 86_400_000) return `${Math.round(ms / 3_600_000)} 小时`;
    return `${Math.round(ms / 86_400_000)} 天`;
  }

  function traceDayWord(ms) {
    const d = new Date(ms);
    return `${d.getMonth() + 1}/${d.getDate()} 周${"日一二三四五六"[d.getDay()]}`;
  }

  // `from`..`to` as left / width percent of `span`, kept inside the track.
  function traceSpan(from, to, base, span) {
    const s = Math.max(1, span);
    const left = Math.min(100 - TRACE_MIN_PCT, Math.max(0, ((from - base) / s) * 100));
    return { left, width: Math.min(100 - left, Math.max(TRACE_MIN_PCT, ((to - from) / s) * 100)) };
  }

  // Each turn as a row: `sep` is the line above it ("12/05 周五 · 隔了 5 天", or ""), its bar on the session axis.
  function traceRows(trace) {
    let prevDay = "";
    let prevEnd = 0;
    return (trace?.turns || []).map((t, idx) => {
      const sep = [];
      if (t.start_ms > 0) {
        const day = farmDayKey(t.start_ms);
        if (day !== prevDay) sep.push(traceDayWord(t.start_ms));
        if (prevEnd > 0 && t.start_ms - prevEnd >= TRACE_BREAK_MS) sep.push(`隔了 ${traceGapWord(t.start_ms - prevEnd)}`);
        prevDay = day;
      }
      if (t.end_ms > 0) prevEnd = Math.max(prevEnd, t.end_ms);
      return { idx, sep: sep.join(" · "), ...traceSpan(t.from, t.to, 0, trace.active_ms) };
    });
  }

  // A step inside an opened turn, on the turn's own span.
  function traceItemSpan(turn, item) {
    return traceSpan(item.from, item.to, turn.from, turn.to - turn.from);
  }

  // The overview strip's slices (trace.overview) as columns: height by how busy, on a square root so one busy slice
  // doesn't flatten the rest, and at least a sliver where anything ran.
  function traceOverviewCols(bins) {
    const top = Math.max(1, ...(bins || []).map((b) => b.n));
    return (bins || []).map((b) => ({ ...b, h: b.n ? Math.max(0.12, Math.sqrt(b.n / top)) : 0 }));
  }

  // The row running at a point of the time axis, else the next one to start, else the last.
  function traceTurnAt(trace, at) {
    const turns = trace?.turns || [];
    const i = turns.findIndex((t) => t.to >= at);
    return i < 0 ? turns.length - 1 : i;
  }

  // The first row of a turn's tail past its listed items (the server lists at most 160 a turn).
  function traceMoreFrom(turn) {
    const last = turn.items[turn.items.length - 1];
    return last ? last.first_row + last.rows : turn.first_row + 1;
  }

  // Which turn holds an event row and which of its items (-1: none, e.g. the line you said); `more`: the row lies in
  // the turn's unlisted tail.
  function traceLocate(trace, row) {
    const turns = trace?.turns || [];
    const t = turns.findIndex((x) => row >= x.first_row && row < x.first_row + x.rows);
    if (t < 0) return { t, i: -1, more: false };
    const turn = turns[t];
    const i = turn.items.findIndex((it) => row >= it.first_row && row < it.first_row + it.rows);
    return { t, i, more: i < 0 && turn.more > 0 && row >= traceMoreFrom(turn) };
  }

  // The row of an event the trace already holds (a line you said, or the Agent's words); null otherwise.
  function traceRowOf(trace, eventId) {
    for (const t of trace?.turns || []) {
      if (t.ask?.event_id === eventId) return t.ask.row;
      if (t.reply?.event_id === eventId) return t.reply.row;
      const it = t.items.find((x) => x.kind === "say" && x.event_id === eventId);
      if (it) return it.first_row;
    }
    return null;
  }

  return {
    TRACE_KIND_LABEL,
    TRACE_ASK_TAG,
    traceRows,
    traceItemSpan,
    traceOverviewCols,
    traceTurnAt,
    traceMoreFrom,
    traceLocate,
    traceRowOf,
    AI_SOURCES,
    aiSourceGroups,
    pickProvider,
    writtenByAi,
    fmtBytes,
    fmtTokens,
    fmtSecs,
    fmtRelativeMins,
    escHtml,
    fmt1,
    fmtHours,
    fmtSpan,
    trunc,
    fillPlaceholders,
    vitalFlagMeta,
    taskQualityLabel,
    BOARD_STAGES,
    BOARD_POSTURES,
    BOARD_ENERGIES,
    BOARD_MAIN_CAP,
    BOARD_IDLE_FRIDGE,
    boardDuration,
    boardSuggest,
    boardAsk,
    boardGroups,
    boardDeck,
    boardPickList,
    boardPickWrites,
    boardShiftDay,
    boardStrip,
    boardDayWord,
    boardDayEntries,
    boardHandoff,
    mapStripBins,
    describeAiText,
    partitionAgentCheckup,
    normalizeFarmSession,
    farmDayKey,
    farmWindowStart,
    farmCuts,
    farmStage,
    farmTally,
    farmJudgeIds,
    farmJudgeSummary,
    farmRate,
    farmQuality,
    farmGoodVerdict,
    farmHarvestList,
    farmHarvestRound,
    FARM_ROUND,
    farmWhen,
    farmSpillItems,
    farmStreak,
    farmPlots,
    farmPackBeds,
    FARM_WALK,
    farmWalkField,
    farmWalkProject,
    farmWalkView,
    farmWalkMove,
    farmWalkAhead,
    farmWalkRoute,
    farmCalendar,
    normalizeVerdict,
    normalizeTaskSummary,
    normalizeSubtask,
    isDistinctTurningQuote,
    TRACE_PLANETS,
    matchesPlanetKeyword,
    computeMatchedPlanets,
    projectMomentum,
    rubberband,
    stepSpring
  };
});
