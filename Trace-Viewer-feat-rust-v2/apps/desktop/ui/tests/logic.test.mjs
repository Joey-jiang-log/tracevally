import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const logic = require("../logic.js");

test("normalizeTaskSummary preserves single-truth counts and AI card flags", () => {
  const s = logic.normalizeTaskSummary({
    task_id: "ai-card:ui-polish",
    task_name: "界面与体验打磨",
    is_ai_card: true,
    card_status: "active",
    source_folders: ["investmind-langgraph"],
    smooth_count: 2,
    recovered_count: 4,
    failed_count: 2,
    unknown_count: 3,
    output_tokens_total: 125000
  });
  assert.equal(s.is_ai_card, true);
  assert.equal(s.is_folderless, false);
  assert.equal(s.interactive_count, 11);
  assert.equal(s.judged_count, 8);
  assert.equal(s.success_rate_pct, 75);
  assert.equal(s.token_source, "usage");
});

test("isDistinctTurningQuote suppresses opening goal echoes", () => {
  assert.equal(
    logic.isDistinctTurningQuote(
      "清除缓存，iOS 模拟器 是不是也可以删除一些。",
      "清除缓存，iOS 模拟器 是不是也可以删除一些。"
    ),
    false
  );
  assert.equal(
    logic.isDistinctTurningQuote(
      "有点太艺术了，还是要讲一下产品功能",
      "你来看一下这个我们现在做的官网，但我觉得太丑了"
    ),
    true
  );
});

test("computeMatchedPlanets respects short ASCII word boundaries and role titles", () => {
  const planets = logic.computeMatchedPlanets(
    [
      { role_id: "r1", role_title: "个股研究员", role_subtitle: "分析研报与估值", session_count: 20 },
      { role_id: "r2", role_title: "智能体开发者", role_subtitle: "调试 Agent 和 MCP", session_count: 30 }
    ],
    [
      { task_id: "t1", task_name: "daily", interactive_count: 14, is_folderless: false },
      { task_id: "t2", task_name: "investmind-langgraph", interactive_count: 11, is_folderless: false }
    ],
    new Set(["planet-research"])
  );

  const agent = planets.find((p) => p.id === "planet-agent");
  const research = planets.find((p) => p.id === "planet-research");
  const eng = planets.find((p) => p.id === "planet-eng");

  // `daily` must NOT falsely trigger short keyword `ai` or `智能体`
  assert.equal(agent.matchedTasks.some((t) => t.task_name === "daily"), false);
  assert.equal(agent.matchedRoles[0].name, "智能体开发者");
  assert.equal(research.joined, true);
  assert.equal(research.matchedRoles[0].name, "个股研究员");
  // `智能体开发者` must NOT falsely trigger engineering planet
  assert.equal(eng.matchedRoles.length, 0);
});

test("computeMatchedPlanets deduplicates repeated tasks across today cards and tasks list", () => {
  const planets = logic.computeMatchedPlanets(
    [{ role_id: "r1", role_title: "界面与体验设计", session_count: 12 }],
    [
      { task_id: "ai-card:mingrui", task_name: "打磨明睿应用并准备上架", source_folders: ["mingrui_ios"], interactive_count: 21, is_folderless: false },
      { task_id: "ai-card:mingrui", task_name: "打磨明睿应用并准备上架", source_folders: ["mingrui_ios"], interactive_count: 21, is_folderless: false },
      { task_id: "folder:mingrui", task_name: "打磨明睿应用并准备上架", source_folders: ["mingrui_ios"], interactive_count: 18, is_folderless: false }
    ],
    new Set()
  );
  const prod = planets.find((p) => p.id === "planet-product");
  assert.equal(prod.matchedTasks.length, 1);
  assert.equal(prod.matchReason.split("打磨明睿应用并准备上架").length - 1, 1);
});

test("formatters output clean human-readable Chinese labels", () => {
  assert.equal(logic.fmtSecs(150), "2 分 30 秒");
  assert.equal(logic.fmtTokens(1_520_000), "1.5M");
  assert.equal(logic.fmtRelativeMins(10_000, 10_000 + 5 * 60_000), "5 分钟前");
  assert.equal(logic.fmtRelativeMins(10_000, 10_000 + 20_000), "刚刚");
});

test("Apple fluid physics helpers project momentum, rubberband boundaries, and settle springs", () => {
  // Exponential projection matches WWDC formula: (1000/1000) * 0.998 / 0.002 = 499
  const proj = logic.projectMomentum(1000, 0.998);
  assert.ok(Math.abs(proj - 499) < 0.01);

  // Rubberband resists overshoot progressively and never exceeds dimension
  const rbSmall = logic.rubberband(40, 400);
  const rbLarge = logic.rubberband(800, 400);
  assert.ok(rbSmall > 0 && rbSmall < 40);
  assert.ok(rbLarge > rbSmall && rbLarge < 400);

  // Critically damped spring converges cleanly without overshoot
  let x = 400;
  let v = 0;
  let minX = x;
  let settled = false;
  for (let i = 0; i < 120; i++) {
    const next = logic.stepSpring(x, v, 0, 1 / 60, 1.0, 0.34);
    x = next.value;
    v = next.velocity;
    if (x < minX) minX = x;
    if (next.settled) {
      settled = true;
      break;
    }
  }
  assert.equal(settled, true);
  assert.equal(x, 0);
  assert.ok(minX >= -0.5, `critically damped spring should not overshoot: minX=${minX}`);
});

test("SPEC §8 pure helpers: escHtml blocks XSS, fillPlaceholders substitutes facts safely", () => {
  const xss = '<img src=x onerror=alert(1)>';
  const escaped = logic.escHtml(xss);
  assert.equal(escaped, "&lt;img src=x onerror=alert(1)&gt;");
  assert.equal(escaped.includes("<img"), false);

  assert.equal(
    logic.fillPlaceholders("你在场 {you_h} 小时，共 {sessions} 个会话（保留 {missing}）", {
      you_h: 44.7,
      sessions: 69
    }),
    "你在场 44.7 小时，共 69 个会话（保留 {missing}）"
  );
  assert.equal(logic.fmt1(44.74), "44.7");
  assert.equal(logic.fmt1(12.0), "12");
  assert.equal(logic.fmtHours(44.7), "44.7 h");
  assert.equal(logic.fmtHours(12.0), "12 h");
  assert.equal(logic.fmtHours(0.04), "<0.1 h");
  assert.equal(logic.trunc("这是一段非常长的测试标题文字内容", 8), "这是一段非常长…");
});

test("SPEC §8 vitalFlagMeta and taskQualityLabel enforce threshold and small-sample honesty", () => {
  assert.deepEqual(logic.vitalFlagMeta("high", "up"), { tone: "warn", label: "高于常态" });
  assert.deepEqual(logic.vitalFlagMeta("high", "neutral"), { tone: "gold", label: "高于常态" });
  assert.deepEqual(logic.vitalFlagMeta("low", "up"), { tone: "good", label: "低于常态" });
  assert.deepEqual(logic.vitalFlagMeta("low", "neutral"), { tone: "muted", label: "低于常态" });
  assert.deepEqual(logic.vitalFlagMeta("low_sample", "up"), { tone: "muted", label: "样本少，不判" });
  assert.deepEqual(logic.vitalFlagMeta("not_recorded", "up"), { tone: "muted", label: "不记录" });
  // Keyword-estimated corrections are never judged against a range (SPEC §3.5 rule 7)
  assert.deepEqual(logic.vitalFlagMeta("rough", "up"), { tone: "muted", label: "粗估" });

  // <10 human messages must return null (no quality badge)
  assert.equal(logic.taskQualityLabel(9, 2, 1), null);
  assert.equal(logic.taskQualityLabel(20, 0, 0).key, "good");
  assert.equal(logic.taskQualityLabel(20, 1, 0).key, "mid");
  assert.equal(logic.taskQualityLabel(20, 2, 1).key, "bad");
});

test("mapStripBins reads the server's strip string, one symbol per bin", () => {
  const bins = logic.mapStripBins("UQ.ICTE");
  assert.equal(bins.length, 7);
  assert.equal(bins[0].fill, "var(--you)");
  assert.equal(bins[1].opacity, 0.45);
  assert.equal(bins[2].isIdle, true);
  assert.equal(bins[3].fill, "var(--intr)");
  assert.equal(bins[4].fill, "var(--corr)");
  assert.equal(bins[5].isIdle, false);
  assert.equal(bins[6].fill, "var(--warn)");
  assert.equal(logic.mapStripBins(undefined).length, 0);
});

test("fmtSpan counts days once a session stays open past two days", () => {
  assert.equal(logic.fmtSpan(0.8), "0.8 h");
  assert.equal(logic.fmtSpan(46.6), "46.6 h");
  assert.equal(logic.fmtSpan(585.4), "24.4 天");
});

test("describeAiText distinguishes not_generated from ready honestly", () => {
  assert.equal(logic.describeAiText({ status: "not_generated", text: null }).isReady, false);
  const ready = logic.describeAiText({ status: "ready", text: "共 {sessions} 次" }, { sessions: 69 });
  assert.equal(ready.isReady, true);
  assert.equal(ready.text, "共 69 次");
});

test("partitionAgentCheckup folds low-sample agents when active agents exist, keeps all otherwise", () => {
  const mixed = logic.partitionAgentCheckup([
    { agent_id: "claude-code", msgs: 187, sample_sufficient: true },
    { agent_id: "antigravity", msgs: 613, sample_sufficient: true },
    { agent_id: "codex", msgs: 30, sample_sufficient: false }
  ]);
  assert.deepEqual(mixed.active.map((a) => a.agent_id), ["claude-code", "antigravity"]);
  assert.deepEqual(mixed.lowSample.map((a) => a.agent_id), ["codex"]);

  const allSmall = logic.partitionAgentCheckup([
    { agent_id: "codex", msgs: 12, sample_sufficient: false }
  ]);
  assert.deepEqual(allSmall.active.map((a) => a.agent_id), ["codex"]);
  assert.deepEqual(allSmall.lowSample, []);
});

const farmRow = (over = {}) =>
  logic.normalizeFarmSession({
    session_id: "s",
    agent_id: "claude-code",
    ended_at_ms: Date.UTC(2026, 11, 11, 4),
    turns: 4,
    queued: 1,
    folder_id: "dir:/a",
    folder_name: "a",
    verdict: "unknown",
    verdict_source: "rule",
    ...over
  });

test("normalizeFarmSession counts 句 with 插话 and maps verdicts", () => {
  const s = farmRow({ verdict: "recovered", verdict_source: "human", task_id: "ai-card:x", interrupts: 2 });
  assert.equal(s.msgs, 5);
  assert.equal(s.outcome, "r");
  assert.equal(s.source, "human");
  assert.equal(s.taskId, "ai-card:x");
  assert.equal(logic.farmGoodVerdict(s), "recovered");
  assert.equal(logic.farmGoodVerdict(farmRow()), "smooth");
  assert.equal(farmRow({ verdict: "weird", verdict_source: "" }).outcome, "u");
  const ai = farmRow({ verdict: "ongoing", verdict_source: "llm", ai_score: 40, ai_quote: "先这样", ai_event: "e9" });
  assert.deepEqual([ai.outcome, ai.source, ai.score, ai.quote, ai.event], ["o", "llm", 40, "先这样", "e9"]);
  assert.equal(farmRow().score, null, "no AI score on the rule's calls");
  assert.equal(farmRow({ verdict_source: "" }).source, "rule");
});

test("farm heights are quintile steps; 成功率 counts only judged plants", () => {
  const rows = Array.from({ length: 10 }, (_, i) => farmRow({ session_id: `s${i}`, turns: i + 1, queued: 0 }));
  const cuts = logic.farmCuts(rows, "t");
  assert.deepEqual(cuts, [3, 5, 7, 9]);
  assert.equal(logic.farmStage(rows[0], "t", cuts), 0);
  assert.equal(logic.farmStage(rows[2], "t", cuts), 1);
  assert.equal(logic.farmStage(rows[9], "t", cuts), 4);
  assert.deepEqual(logic.farmCuts([], "t"), []);
  assert.deepEqual(logic.farmRate({ s: 1, r: 1, f: 1, u: 5 }), { pct: 67, judged: 3 });
  const t = logic.farmTally([farmRow({ verdict: "ongoing" }), farmRow({ verdict: "smooth" }), farmRow()]);
  assert.deepEqual(t, { s: 1, r: 0, o: 1, f: 0, u: 1 });
  assert.deepEqual(logic.farmRate(t), { pct: 100, judged: 1 }, "还在做 is not judged yet");
  assert.equal(logic.farmRate({ s: 0, r: 0, f: 0, u: 4 }), null);
});

test("farmPlots folds small folders and sends unknown tasks to 没归进任务", () => {
  const rows = [];
  for (let f = 0; f < 20; f++) for (let k = 0; k <= f; k++) rows.push(farmRow({ session_id: `s${f}-${k}`, folder_id: `dir:/${f}`, folder_name: `${f}` }));
  const byFolder = logic.farmPlots(rows, [], "folder", "t");
  assert.equal(byFolder.length, 16);
  assert.equal(byFolder[0].name, "19");
  const other = byFolder.find((p) => p.kind === "rest");
  assert.equal(other.name, "其他 5 个文件夹");
  assert.equal(other.sessions.length, 1 + 2 + 3 + 4 + 5);
  const tasks = [{ task_id: "ai-card:a", title: "A" }];
  const byTask = logic.farmPlots(
    [farmRow({ session_id: "x", task_id: "ai-card:a" }), farmRow({ session_id: "y", task_id: "ai-card:gone" }), farmRow({ session_id: "z" })],
    tasks,
    "task",
    "t"
  );
  assert.deepEqual(byTask.map((p) => [p.name, p.sessions.length]), [["没归进任务", 2], ["A", 1]]);
});

test("farm harvest round: at most 3, 主菜 first, then tallest, skipped last, yours never", () => {
  const now = new Date(2026, 11, 11, 9, 30).getTime();
  const end = new Date(2026, 11, 11, 8).getTime();
  const rows = [
    farmRow({ session_id: "big", turns: 40, task_id: "side", ended_at_ms: end }),
    farmRow({ session_id: "main-small", turns: 5, task_id: "m", ended_at_ms: end }),
    farmRow({ session_id: "mid", turns: 20, task_id: "side", ended_at_ms: end }),
    farmRow({ session_id: "small", turns: 4, task_id: "side", ended_at_ms: end }),
    farmRow({ session_id: "mine", turns: 50, verdict: "failed", verdict_source: "human", ended_at_ms: end })
  ];
  const main = new Set(["m"]);
  assert.deepEqual(logic.farmHarvestRound(rows, now, { mainTaskIds: main }), ["main-small", "big", "mid"]);
  assert.deepEqual(logic.farmHarvestRound(rows, now, { mainTaskIds: main, skipped: new Set(["big", "main-small"]) }), ["mid", "small", "main-small"]);
  assert.deepEqual(logic.farmHarvestRound(rows, now, {}), ["big", "mid", "main-small"]);
});

test("farmSpillItems: your opening, a turn and the last line, then written files, at most 5", () => {
  const pins = [
    { moment_kind: "first", label: "开场", quote: "做首页", event_id: "e1" },
    { moment_kind: "turn", label: "中途插话", quote: "加个按钮", event_id: "e2" },
    { moment_kind: "correction", label: "首次纠偏", quote: "不对", event_id: "e3" },
    { moment_kind: "interrupt", label: "打断（Esc）", quote: "按 Esc 打断了 Agent", event_id: "e4" },
    { moment_kind: "turn", label: "收口", quote: "好了", event_id: "e5" }
  ];
  const files = [{ path: "/a/b/app.js", event_id: "w1" }, { path: "/a/style.css", event_id: "w2" }, { path: "/a/c.md", event_id: "w3" }];
  const items = logic.farmSpillItems({ pins }, files);
  assert.deepEqual(items.map((x) => x.text), ["做首页", "不对", "好了", "app.js", "style.css"]);
  assert.deepEqual([items[3].kind, items[3].tip, items[3].eventId], ["file", "/a/b/app.js", "w1"]);
  assert.deepEqual(logic.farmSpillItems({ pins: pins.slice(0, 2) }, []).map((x) => x.eventId), ["e1", "e2"]);
  assert.deepEqual(logic.farmSpillItems(null, null), []);
});

test("farmWhen says the one day or the days a session spanned", () => {
  const at = (d, h, m = 0) => new Date(2026, 11, d, h, m).getTime();
  assert.equal(logic.farmWhen(at(11, 2, 25), at(11, 3, 15)), "12-11 02:25–03:15");
  assert.equal(logic.farmWhen(at(2, 4, 14), at(11, 8, 48)), "12-02 开始，12-11 08:48 结束");
  assert.equal(logic.farmWhen(0, at(11, 8, 48)), "12-11 08:48 结束");
});

test("farm harvest list, streak and calendar use local days", () => {
  const now = new Date(2026, 11, 11, 9, 30).getTime();
  const at = (d, h = 10) => new Date(2026, 11, d, h).getTime();
  const rows = [
    farmRow({ session_id: "old", ended_at_ms: at(9, 23) }),
    farmRow({ session_id: "y", ended_at_ms: at(10, 1) }),
    farmRow({ session_id: "short", ended_at_ms: at(11, 8), turns: 1, queued: 1 })
  ];
  assert.deepEqual(logic.farmHarvestList(rows, now).map((s) => s.id), ["y"]);
  assert.deepEqual(logic.farmStreak([at(8), at(9), at(10)], now), { days: 3, today: false });
  assert.deepEqual(logic.farmStreak([at(9), at(11, 8)], now), { days: 1, today: true });
  assert.deepEqual(logic.farmStreak([], now), { days: 0, today: false });
  const cal = logic.farmCalendar(rows, [at(10)], now, true);
  assert.equal(cal.month, 12);
  assert.equal(cal.lead, 1); // 2026-12-01 is a Tuesday
  assert.equal(cal.cells.length, 13); // up to Sunday the 13th
  assert.deepEqual([cal.cells[9].n, cal.cells[9].harvested, cal.cells[10].today, cal.cells[12].future], [1, true, true, true]);
  assert.equal(logic.farmWindowStart(now, 1), new Date(2026, 11, 11).getTime());
  assert.equal(logic.farmWindowStart(now, 7), now - 7 * 86400000);
});

test("farmStreak steps whole local days across a DST change", () => {
  const prev = process.env.TZ;
  process.env.TZ = "America/New_York"; // clocks jump forward on 2026-03-08
  try {
    const at = (d, h) => new Date(2026, 2, d, h).getTime();
    assert.deepEqual(logic.farmStreak([at(7, 23), at(8, 0), at(9, 1)], at(9, 12)), { days: 3, today: true });
  } finally {
    if (prev === undefined) delete process.env.TZ;
    else process.env.TZ = prev;
  }
});

test("farmPackBeds fits every field without overlap, piles last", () => {
  const fields = [120, 60, 40, 30, 20, 10, 8, 5, 3].map((n) => ({ n, pile: false })).concat([{ n: 51, pile: true }]);
  for (const [W, H, compact] of [[860, 640, false], [520, 440, true]]) {
    const L = logic.farmPackBeds(fields, W, H, compact);
    assert.ok(L, `fits in ${W}×${H}`);
    assert.equal(L.beds.length, fields.length);
    const box = (b) => ({ x0: b.x, x1: b.x + b.w, y0: b.y, y1: b.y + b.sign + b.h });
    L.beds.forEach((b, i) => {
      const a = box(b);
      assert.ok(a.x0 >= -0.01 && a.x1 <= W + 0.01 && a.y0 >= 0 && a.y1 <= H + 0.01, `bed ${i} inside`);
      L.beds.slice(i + 1).forEach((c, j) => {
        const o = box(c);
        assert.ok(a.x1 <= o.x0 + 0.01 || o.x1 <= a.x0 + 0.01 || a.y1 <= o.y0 + 0.01 || o.y1 <= a.y0 + 0.01, `beds ${i} and ${i + j + 1} overlap`);
      });
    });
    const last = L.beds[fields.length - 1];
    assert.ok(L.beds.every((b) => b.y <= last.y), "the pile is placed last");
  }
  assert.equal(logic.farmPackBeds([{ n: 5000, pile: false }], 60, 40, true), null);
});

test("farmWalkField spaces a field out to walk in: a plant's width apart, an aisle between rows, tallest at the back", () => {
  const { PW } = logic.FARM_WALK;
  for (const n of [1, 2, 3, 5, 11, 16, 40, 261]) {
    const F = logic.farmWalkField(n);
    const at = `${n} plants`;
    assert.equal(F.plants.length, n, at);
    assert.deepEqual(F.plants.map((p) => p.k), [...Array(n).keys()], at);
    const { x0, x1, z0, z1 } = F.bed;
    for (const p of F.plants) assert.ok(p.x - x0 >= 0.9 && x1 - p.x >= 0.9 && p.z - z0 >= 0.9 && z1 - p.z >= 0.9, `${at}: soil round every plant`);
    for (const a of F.plants) {
      for (const b of F.plants) {
        if (a === b) continue;
        if (a.z === b.z) assert.ok(Math.abs(a.x - b.x) >= 2 * PW - 1e-9, `${at}: a plant's width of soil between neighbours`);
        else assert.ok(Math.abs(a.z - b.z) >= 0.5 + 1.25 + 1e-9, `${at}: the mascot fits in the aisle between rows`);
      }
    }
    assert.equal(F.plants[0].z, Math.max(...F.plants.map((p) => p.z)), `${at}: the first (tallest) plant stands in the back row`);
    assert.ok(new Set(F.plants.map((p) => p.x.toFixed(6))).size <= F.cols, `${at}: one column grid, so the gaps line up into paths`);
    if (n >= 4) assert.ok((x1 - x0) / (z1 - z0) < 2.5 && (z1 - z0) / (x1 - x0) < 2.5, `${at}: a field, not a strip`);
  }
});

test("farmWalkView stands off a field: the bed fits with grass round it, the front row keeps its pixel size", () => {
  const { PH, BED } = logic.FARM_WALK;
  for (const [W, H, top] of [[241, 216, 15], [236, 215, 21], [361, 324, 22]]) {
    for (const n of [1, 5, 16, 40, 261]) {
      const field = logic.farmWalkField(n);
      const cam = logic.farmWalkView(field, W, H, top);
      const at = `${n} plants on ${W}×${H}`;
      const P = (x, y, z) => logic.farmWalkProject(cam, x, y, z);
      const { x0, x1, z0, z1 } = field.bed;
      const corners = [[x0, z0], [x1, z0], [x0, z1], [x1, z1]].map(([x, z]) => P(x, 0, z));
      for (const c of corners) assert.ok(c[2] > 0 && c[1] > top, `${at}: the bed lies in front, under the bar`);
      assert.ok(cam.hY > top && cam.hY < H / 2, `${at}: a strip of sky and trees under the bar`);
      const size = (p) => (PH * cam.F) / P(p.x, BED, p.z)[2];
      const zf = Math.min(...field.plants.map((p) => p.z));
      const zb = Math.max(...field.plants.map((p) => p.z));
      const front = field.plants.filter((p) => p.z === zf);
      const back = field.plants.filter((p) => p.z === zb);
      const mid = front[Math.floor(front.length / 2)];
      assert.ok(size(mid) >= 28 * 0.8, `${at}: the front row near its own pixel size`);
      if (n <= 40) {
        assert.ok(front.every((p) => size(p) >= 28 * 0.7), `${at}: all of the front row`);
        for (const c of corners) assert.ok(c[0] > 0 && c[0] < W && c[1] < H, `${at}: grass on both sides and below`);
        assert.ok(back.every((p) => size(p) >= 13), `${at}: the back row at about half size or more, stems still there`);
      }
      if (n === 1) assert.ok(Math.max(...corners.map((c) => c[0])) - Math.min(...corners.map((c) => c[0])) < W / 3, `${at}: a small field looks small`);
    }
  }
});

test("farmWalkMove keeps a walker out of the plants and on the farm", () => {
  const field = logic.farmWalkField(16);
  const box = { x0: -20, x1: 20, z0: -20, z1: 20 };
  const q = field.plants[5];
  let p = { x: q.x, z: q.z - 2 };
  for (let i = 0; i < 40; i++) p = logic.farmWalkMove(p, 0, 0.1, field.plants, box);
  assert.ok(Math.hypot(p.x - q.x, p.z - q.z) >= 0.5 - 1e-6, "walking straight at a plant stops at it");
  let r = { x: 0, z: 0 };
  for (let i = 0; i < 400; i++) r = logic.farmWalkMove(r, 0.2, 0.13, field.plants, box);
  assert.ok(r.x <= box.x1 && r.z <= box.z1, "the farm has an edge");
});

test("farmWalkAhead: 第一视角 stops you at a plant while it is whole and faced, and leaves the lanes open", () => {
  const box = { x0: -20, x1: 20, z0: -20, z1: 20 };
  const [gone, whole, reach, v] = [1.2, 2, 2.8, 0.05]; // app.js: FW_NEAR, the reach of FW.aim, a step
  const walk = (field) => { // W held from the gate, as fwUpdate does it
    let p = { x: 0, z: field.bed.z0 - 1.5 };
    for (let i = 0; i < 600 && logic.farmWalkAhead(p, 0, field.plants, gone, whole + v) < 0; i++) {
      p = logic.farmWalkMove(p, 0, v, field.plants, box);
    }
    return p;
  };
  const three = logic.farmWalkField(3); // one row of three: the gate faces the middle one
  const p = walk(three);
  const d = three.plants[1].z - p.z;
  assert.ok(d >= whole - 1e-9 && d < whole + v + 1e-9, `stops where the plant is whole, not up against it (${d})`);
  assert.equal(logic.farmWalkAhead(p, 0, three.plants, gone, reach), 1, "and faces it, so 空格 / 回车 act on it");
  const field = logic.farmWalkField(16); // six columns: the middle is a lane
  assert.ok(walk(field).z > field.rows[0], "walks the lane past the back row");
});

test("farmWalkRoute takes the mascot along the paths to the spot it waters a plant from", () => {
  const field = logic.farmWalkField(16);
  const starts = [{ x: field.bed.x1 - 1, z: field.bed.z0 - 0.8 }, { x: 0, z: field.rows[1] - 1 }];
  for (const from of starts) {
    for (const k of [0, 7, 15]) {
      for (const side of [-1, 1]) {
        const route = logic.farmWalkRoute(from, field, k, side);
        const q = field.plants[k];
        const end = route[route.length - 1];
        assert.ok(Math.abs(end.x - q.x) < 0.8 && end.z < q.z && q.z - end.z <= 1.2, "ends just in front of the plant");
        let a = from;
        for (const b of route) {
          for (let t = 0; t <= 1; t += 0.02) {
            const x = a.x + (b.x - a.x) * t;
            const z = a.z + (b.z - a.z) * t;
            for (const p of field.plants) assert.ok(Math.hypot(x - p.x, z - p.z) >= 0.45, `the way to plant ${k} goes round plant ${p.k}`);
          }
          a = b;
        }
      }
    }
  }
});

const boardTask = (over = {}) => ({
  task_id: "ai-card:site",
  title: "改版官网",
  summary: "首页在改第三版",
  latest_deliverable: "中英文首页预览",
  ai_status: "active",
  folders: ["site"],
  settings: { task_id: "ai-card:site", stage: "", posture: "", energy: "", ack_sig: "" },
  you_week_min: 120,
  idle_days: 0,
  last_judged: [],
  days: [],
  review: null,
  lessons: [],
  ...over
});

test("boardSuggest: 主菜 is never guessed (time spent is not importance); 收官 and 破局 only on their signals", () => {
  assert.deepEqual(logic.boardSuggest(boardTask()), { energy: { key: "side", why: "这周你在场约 2 小时" } });
  assert.equal(logic.boardSuggest(boardTask({ you_week_min: 900 })).energy.key, "side");
  assert.deepEqual(logic.boardSuggest(boardTask({ idle_days: 4, you_week_min: 900 })).energy, { key: "fridge", why: "4 天没动了" });
  assert.equal(logic.boardSuggest(boardTask({ idle_days: null })).energy.key, "fridge");
  const done = logic.boardSuggest(boardTask({ ai_status: "done", last_judged: ["failed", "failed"] }));
  assert.equal(done.stage.key, "done");
  assert.equal(done.posture.key, "stuck");
  assert.equal(logic.boardSuggest(boardTask({ last_judged: ["failed", "smooth"] })).posture, undefined);
});

test("boardAsk: only 主菜 are asked, while an answer is missing or a rule newly disagrees", () => {
  // Unanswered, 顺手 and 搁置 tasks never take your attention.
  assert.equal(logic.boardAsk(boardTask()).ask, false);
  assert.equal(logic.boardAsk(boardTask({ settings: { energy: "side" }, ai_status: "done" })).ask, false);

  const main = { stage: "", posture: "", energy: "main", ack_sig: "" };
  const fresh = logic.boardAsk(boardTask({ settings: main }));
  assert.deepEqual(fresh.missing, ["stage", "posture"]);
  assert.equal(fresh.ask, true);
  const answered = { ...main, stage: "halfway", posture: "building" };
  assert.equal(logic.boardAsk(boardTask({ settings: answered })).ask, false, "answered and the rules agree");

  // The organizer calls it done: ask once; 「对，就这样」 stores the signature and it stops.
  const says = boardTask({ settings: answered, ai_status: "done" });
  assert.equal(logic.boardAsk(says).sig, "stage:done");
  assert.equal(logic.boardAsk(says).ask, true);
  assert.equal(logic.boardAsk({ ...says, settings: { ...answered, ack_sig: "stage:done" } }).ask, false);
  assert.equal(logic.boardAsk(boardTask({ settings: answered, last_judged: ["failed", "failed"] })).sig, "posture:stuck");
  // A 主菜 left alone or eating the week is not a question: the morning pick revisits it.
  assert.equal(logic.boardAsk(boardTask({ settings: answered, idle_days: 9, you_week_min: 2000 })).ask, false);
  assert.equal(logic.boardAsk(boardTask({ settings: { ...answered, stage: "done" }, ai_status: "active" })).ask, false);
});

test("boardGroups, boardDeck and the morning pick of today's 3", () => {
  const a = boardTask({ task_id: "a", you_week_min: 600 }); // unanswered: the rule says 顺手, never 主菜
  const b = boardTask({ task_id: "b", settings: { stage: "", posture: "building", energy: "main", ack_sig: "" }, you_week_min: 60 });
  const c = boardTask({
    task_id: "c",
    idle_days: 6,
    review: { cards: [{ title: "先写清要留的", saved: "" }, { title: "已收", saved: "confirmed" }] }
  });
  const d = boardTask({ task_id: "d", settings: { stage: "done" }, review: { cards: [{ title: "x", saved: "" }] } });
  const all = [a, b, c, d];
  assert.deepEqual(
    logic.boardGroups(all).map((g) => [g.key, g.tasks.map((t) => t.task_id)]),
    [["main", ["b"]], ["side", ["a"]], ["fridge", ["c"]], ["done", ["d"]]]
  );
  assert.deepEqual(logic.boardDeck(all), [
    { kind: "align", id: "b" },
    { kind: "lesson", id: "c", idx: 0 }
  ]);
  assert.deepEqual(logic.boardDeck(all, true)[0], { kind: "pick" }, "the pick comes first when it is due");
  assert.deepEqual(logic.boardDeck([d], true), [], "nothing to pick from");

  assert.deepEqual(logic.boardPickList(all).map((t) => t.task_id), ["a", "c", "b"]);
  // Picked → 主菜; a 主菜 left out goes back to the rule; the rest keep what they had.
  assert.deepEqual(logic.boardPickWrites(all, ["a", "c"]), [
    { task_id: "a", energy: "main" },
    { task_id: "c", energy: "main" },
    { task_id: "b", energy: "" }
  ]);
  assert.deepEqual(logic.boardPickWrites(all, ["b"]), [], "the same pick writes nothing");
  assert.equal(logic.BOARD_MAIN_CAP, 3);
});

test("boardStrip and boardHandoff: 14 days ending today; the note carries only your answers", () => {
  const t = boardTask({
    days: [
      { date: "2026-12-11", msgs: 40, corr: 6, intr: 2, sessions: [{ last_line: "已打开三张预览图" }] },
      { date: "2026-12-12", msgs: 4, corr: 0, intr: 0, sessions: [] }
    ],
    lessons: [{ title: "带版本号谈改动", do_this: "预览图标上版本号", avoid: "只说改好看点" }]
  });
  const strip = logic.boardStrip(t, "2026-12-12");
  assert.equal(strip.length, 14);
  assert.equal(strip[0].date, "2026-11-29");
  assert.deepEqual(strip.slice(-2).map((c) => c.q), ["bad", "few"]);
  assert.equal(strip[5].q, "none");
  assert.equal(logic.boardDayWord("2026-12-11", "2026-12-12"), "昨天");

  const draft = logic.boardHandoff(t, "12-11");
  assert.doesNotMatch(draft, /做到哪了|主菜|顺手|最重要|请/, "nothing you didn't answer, never a rule guess");
  assert.match(draft, /现在到哪了（12-11 整理）：首页在改第三版/);
  assert.match(draft, /- 12-11：已打开三张预览图/);
  assert.match(draft, /- 带版本号谈改动：预览图标上版本号（别这样：只说改好看点）/);

  const set = logic.boardHandoff({ ...t, settings: { stage: "finishing", posture: "polishing", energy: "fridge" } });
  assert.match(set, /现在：收口打磨中。请只修细节和验收，别顺手加需求或大改。/);
  assert.match(set, /做到哪了：快收尾了/);
  assert.match(set, /这件事先放着：别主动扩大范围/);
  assert.match(logic.boardHandoff({ ...t, settings: { energy: "main" } }), /这是我眼下最重要的 3 件事之一。/);
});

test("the AI judge reads only plants nobody has called, newest first, and sums up its calls", () => {
  const rows = [
    farmRow({ session_id: "old", ended_at_ms: 1000 }),
    farmRow({ session_id: "mine", verdict: "failed", verdict_source: "human", ended_at_ms: 5000 }),
    farmRow({ session_id: "ai", verdict: "smooth", verdict_source: "llm", ended_at_ms: 4000 }),
    farmRow({ session_id: "new", verdict: "failed", ended_at_ms: 3000 })
  ];
  assert.deepEqual(logic.farmJudgeIds(rows), ["new", "old"]);
  assert.deepEqual(logic.farmJudgeIds(rows, 1), ["new"]);
  const said = ["smooth", "recovered", "ongoing", "failed", "unknown", "smooth"].map((label) => ({ label }));
  assert.equal(logic.farmJudgeSummary(said), "成了 3 · 还在做 1 · 翻车 1 · 说不准 1");
  assert.equal(logic.farmJudgeSummary([{ label: "ongoing" }]), "还在做 1");
  assert.equal(logic.farmJudgeSummary([]), "");
});

test("设置 › AI 订阅 groups the server's AIs and every analysis uses the saved pick while it is available", () => {
  // the server's order: CLIs, then API keys, then the rule engine
  const providers = [
    { kind: "codex_cli", available: true, label: "本机 Codex CLI" },
    { kind: "gemini_cli", available: false, label: "本机 Gemini CLI" },
    { kind: "claude_cli", available: true, label: "本机 Claude Code CLI" },
    { kind: "open_ai_api", available: false, label: "OpenAI / 兼容 API" },
    { kind: "gemini_api", available: true, label: "Gemini API" },
    { kind: "grok_api", available: true, label: "Grok API" }, // a kind the UI doesn't know yet
    { kind: "offline_heuristic", available: true, label: "本机零费用规则草稿" }
  ];
  const groups = logic.aiSourceGroups(providers);
  assert.deepEqual(groups.map((g) => g.key), ["sub", "key", "none"]);
  assert.deepEqual(groups[0].rows.map((r) => r.name), ["ChatGPT", "Gemini", "Claude"]);
  assert.deepEqual(groups[1].rows.map((r) => r.name), ["OpenAI API", "Gemini API", "Grok API"], "an unknown kind is shown, not dropped");
  assert.equal(groups[2].rows[0].name, "离线规则");
  assert.deepEqual(logic.aiSourceGroups([{ kind: "offline_heuristic", available: true }]).map((g) => g.key), ["none"], "empty groups are left out");

  assert.equal(logic.pickProvider(providers, "claude_cli"), "claude_cli");
  assert.equal(logic.pickProvider(providers, "gemini_cli"), "codex_cli", "a pick that is not installed falls back to the first that is");
  assert.equal(logic.pickProvider(providers, null), "codex_cli");
  assert.equal(logic.pickProvider([{ kind: "codex_cli", available: false }], "codex_cli"), "offline_heuristic");
  assert.equal(logic.pickProvider([], null), "offline_heuristic");

  // Any AI the user can pick writes text that carries the AI tag; the rule engine's never does.
  for (const k of ["codex_cli", "claude_cli", "gemini_cli", "open_ai_api", "anthropic_api", "gemini_api"]) assert.equal(logic.writtenByAi(k), true, k);
  for (const k of ["offline_heuristic", "rules", "", null, undefined]) assert.equal(logic.writtenByAi(k), false, String(k));
});

test("boardDayEntries: newest first, each session listed once on its last day, earlier days only count it", () => {
  const days = [
    { date: "2026-12-09", msgs: 50, sessions: [{ session_id: "long", msgs: 30, last_line: "" }, { session_id: "a", msgs: 20, last_line: "a 做完了" }] },
    { date: "2026-12-10", msgs: 33, sessions: [{ session_id: "long", msgs: 33, last_line: "" }] },
    { date: "2026-12-11", msgs: 2, sessions: [{ session_id: "long", msgs: 2, last_line: "全套跑完了" }] }
  ];
  const e = logic.boardDayEntries(days);
  assert.deepEqual(e.map((d) => d.date), ["2026-12-11", "2026-12-10", "2026-12-09"]);
  assert.deepEqual(e.map((d) => d.ended.map((s) => s.session_id)), [["long"], [], ["a"]]);
  assert.deepEqual(e.map((d) => d.carried), [0, 1, 1]);
  assert.equal(e[0].ended[0].last_line, "全套跑完了");
  assert.equal(e[1].msgs, 33, "the day's own counts stay");
  assert.deepEqual(logic.boardDayEntries(undefined), []);
});

test("traceRows: a day line, a long-break line, and each bar on the session's time axis", () => {
  const at = (mo, d, h, m) => new Date(2026, mo - 1, d, h, m).getTime();
  const trace = {
    active_ms: 1000,
    turns: [
      { from: 0, to: 400, start_ms: at(11, 29, 4, 21), end_ms: at(11, 29, 5, 0), items: [] },
      { from: 400, to: 401, start_ms: at(11, 29, 5, 10), end_ms: at(11, 29, 5, 11), items: [] },
      { from: 500, to: 900, start_ms: at(11, 29, 10, 20), end_ms: at(11, 29, 11, 0), items: [] },
      { from: 900, to: 999, start_ms: 0, end_ms: 0, items: [] },
      { from: 999, to: 1000, start_ms: at(12, 5, 16, 32), end_ms: at(12, 5, 16, 40), items: [] }
    ]
  };
  const rows = logic.traceRows(trace);
  assert.deepEqual(rows.map((r) => r.sep), ["11/29 周日", "", "隔了 5 小时", "", "12/5 周六 · 隔了 6 天"]);
  assert.deepEqual([rows[0].left, rows[0].width], [0, 40]);
  assert.equal(rows[1].width, 0.8, "a turn of a few seconds still shows");
  assert.ok(rows[4].left + rows[4].width <= 100, "a bar stays inside the track");
  assert.deepEqual(logic.traceRows(undefined), []);
  // An opened turn zooms into its own span.
  assert.deepEqual(logic.traceItemSpan({ from: 100, to: 300 }, { from: 150, to: 200 }), { left: 25, width: 25 });
});

test("traceLocate / traceRowOf / traceMoreFrom: where a jump lands", () => {
  const trace = {
    turns: [
      { first_row: 0, rows: 5, ask: { event_id: "e0", row: 0 }, items: [{ kind: "read", first_row: 1, rows: 2, event_id: "e1" }, { kind: "say", first_row: 4, rows: 1, event_id: "e4" }], reply: { event_id: "e4", row: 4, text: "改好了" } },
      { first_row: 5, rows: 3, ask: { event_id: "e5", row: 5 }, items: [], reply: null }
    ]
  };
  assert.deepEqual(logic.traceLocate(trace, 2), { t: 0, i: 0, more: false });
  assert.deepEqual(logic.traceLocate(trace, 0), { t: 0, i: -1, more: false }, "the line you said is the row itself");
  assert.deepEqual(logic.traceLocate(trace, 6), { t: 1, i: -1, more: false });
  assert.deepEqual(logic.traceLocate(trace, 9), { t: -1, i: -1, more: false });
  // A turn listed only up to row 13: rows after it are its unlisted tail, the line you said is not.
  const capped = { turns: [{ first_row: 10, rows: 20, more: 7, ask: { event_id: "a", row: 10 }, items: [{ kind: "read", first_row: 11, rows: 3 }] }] };
  assert.equal(logic.traceMoreFrom(capped.turns[0]), 14);
  assert.deepEqual(logic.traceLocate(capped, 20), { t: 0, i: -1, more: true });
  assert.deepEqual(logic.traceLocate(capped, 10), { t: 0, i: -1, more: false });
  assert.equal(logic.traceMoreFrom({ first_row: 4, items: [] }), 5, "nothing listed: the tail starts after the line you said");
  assert.equal(logic.traceRowOf(trace, "e5"), 5);
  assert.equal(logic.traceRowOf(trace, "e4"), 4);
  assert.equal(logic.traceRowOf(trace, "e1"), null, "a tool call's row needs the server's focus lookup");
});

test("traceOverviewCols / traceTurnAt: the overview strip's columns and the row a click on it lands on", () => {
  const cols = logic.traceOverviewCols([{ n: 0 }, { n: 1 }, { n: 100, kind: "edit" }]);
  assert.deepEqual(cols.map((c) => c.h), [0, 0.12, 1], "empty, a sliver, the busiest");
  assert.equal(cols[2].kind, "edit");
  assert.deepEqual(logic.traceOverviewCols(undefined), []);
  const trace = { turns: [{ to: 100 }, { to: 400 }, { to: 900 }] };
  assert.equal(logic.traceTurnAt(trace, 50), 0);
  assert.equal(logic.traceTurnAt(trace, 250), 1, "a quiet stretch goes to the row that came next");
  assert.equal(logic.traceTurnAt(trace, 5000), 2, "past the end: the last row");
  assert.equal(logic.traceTurnAt({ turns: [] }, 5), -1);
});
