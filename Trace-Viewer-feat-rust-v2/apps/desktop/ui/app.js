"use strict";

const {
  fmtBytes,
  fmtTokens,
  fmtSecs,
  fmtRelativeMins,
  fmt1,
  escHtml,
  fmtSpan,
  trunc,
  vitalFlagMeta,
  taskQualityLabel,
  BOARD_STAGES,
  BOARD_POSTURES,
  BOARD_ENERGIES,
  boardDuration,
  boardSuggest,
  boardAsk,
  boardGroups,
  boardDeck,
  BOARD_MAIN_CAP,
  boardPickList,
  boardPickWrites,
  boardStrip,
  boardDayWord,
  boardDayEntries,
  boardHandoff,
  mapStripBins,
  describeAiText,
  partitionAgentCheckup,
  normalizeFarmSession,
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
  computeMatchedPlanets: computeMatchedPlanetsPure,
  projectMomentum,
  rubberband,
  stepSpring,
  AI_SOURCES,
  aiSourceGroups,
  pickProvider,
  writtenByAi,
  TRACE_KIND_LABEL,
  TRACE_ASK_TAG,
  traceRows,
  traceItemSpan,
  traceOverviewCols,
  traceTurnAt,
  traceMoreFrom,
  traceLocate,
  traceRowOf
} = window.TraceValleyLogic;

const byId = (id) => document.getElementById(id);

const prefersReducedMotion = () =>
  typeof window !== "undefined" &&
  window.matchMedia &&
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

// Symmetrical Apple Modal Materialization (interruptible open/close)
const modalCloseTimers = new WeakMap();

function openModalEl(el) {
  if (!el) return;
  const prev = modalCloseTimers.get(el);
  if (prev) {
    clearTimeout(prev);
    modalCloseTimers.delete(el);
  }
  el.classList.remove("is-closing");
  el.hidden = false;
}

function closeModalEl(el) {
  if (!el || el.hidden) return;
  if (prefersReducedMotion()) {
    el.classList.remove("is-closing");
    el.hidden = true;
    return;
  }
  el.classList.add("is-closing");
  const prev = modalCloseTimers.get(el);
  if (prev) clearTimeout(prev);
  const tid = setTimeout(() => {
    el.hidden = true;
    el.classList.remove("is-closing");
    modalCloseTimers.delete(el);
  }, 150);
  modalCloseTimers.set(el, tid);
}

// Interruptible Apple Spring Slide-Over Drawer (1:1 pointer drag + momentum projection)
const drawerMotion = {
  isOpen: false,
  x: 900,
  vx: 0,
  targetX: 900,
  rafId: 0,
  lastTs: 0,
  damping: 1.0,
  response: 0.34,
  dragging: false,
  pointerId: null,
  startClientX: 0,
  startX: 0,
  samples: []
};

function drawerWidthPx() {
  const panel = byId("drawer-panel");
  return Math.max(320, panel?.getBoundingClientRect().width || 840);
}

function applyDrawerPresentation(x) {
  const panel = byId("drawer-panel");
  const scrim = byId("drawer-scrim");
  const shell = document.querySelector(".app-shell");
  const w = drawerWidthPx();
  const clampedProgress = Math.max(0, Math.min(1, 1 - x / w));
  if (panel) panel.style.transform = `translate3d(${x.toFixed(2)}px, 0, 0)`;
  if (scrim) scrim.style.opacity = clampedProgress.toFixed(3);
  if (shell && !prefersReducedMotion()) {
    const scale = 1 - 0.014 * clampedProgress;
    shell.style.transform = clampedProgress > 0.002 ? `scale(${scale.toFixed(4)})` : "";
  }
}

function runDrawerSpring(targetX, opts = {}) {
  const drawer = byId("drawer");
  if (!drawer) return;
  if (drawerMotion.rafId) {
    cancelAnimationFrame(drawerMotion.rafId);
    drawerMotion.rafId = 0;
  }
  drawerMotion.targetX = targetX;
  drawerMotion.damping = opts.damping ?? 1.0;
  drawerMotion.response = opts.response ?? 0.34;
  if (typeof opts.velocity === "number") drawerMotion.vx = opts.velocity;

  if (prefersReducedMotion()) {
    drawerMotion.x = targetX;
    drawerMotion.vx = 0;
    applyDrawerPresentation(targetX);
    if (opts.hideOnSettle) {
      drawer.hidden = true;
      drawerMotion.isOpen = false;
    }
    return;
  }

  drawerMotion.lastTs = performance.now();
  const tick = (now) => {
    const dt = Math.min(0.04, Math.max(0.001, (now - drawerMotion.lastTs) / 1000));
    drawerMotion.lastTs = now;
    const next = stepSpring(
      drawerMotion.x,
      drawerMotion.vx,
      drawerMotion.targetX,
      dt,
      drawerMotion.damping,
      drawerMotion.response
    );
    drawerMotion.x = next.value;
    drawerMotion.vx = next.velocity;
    applyDrawerPresentation(drawerMotion.x);
    if (next.settled) {
      drawerMotion.rafId = 0;
      if (opts.hideOnSettle && drawerMotion.targetX > 0) {
        drawer.hidden = true;
        drawerMotion.isOpen = false;
        const shell = document.querySelector(".app-shell");
        if (shell) shell.style.transform = "";
      }
      return;
    }
    drawerMotion.rafId = requestAnimationFrame(tick);
  };
  drawerMotion.rafId = requestAnimationFrame(tick);
}

function openDrawerAnimated() {
  const drawer = byId("drawer");
  if (!drawer) return;
  const wasHidden = drawer.hidden;
  drawer.hidden = false;
  drawerMotion.isOpen = true;
  if (wasHidden) {
    drawerMotion.x = drawerWidthPx() + 24;
    drawerMotion.vx = 0;
    applyDrawerPresentation(drawerMotion.x);
  }
  runDrawerSpring(0, { damping: 1.0, response: 0.34 });
}

function closeDrawerAnimated(initialVelocity = 0) {
  const drawer = byId("drawer");
  if (!drawer || drawer.hidden) return;
  drawerMotion.isOpen = false;
  if (state.drawerPlant) { // a plant's conversation: the plant is no longer picked out in the field
    state.drawerPlant = "";
    farmUnselect();
  }
  runDrawerSpring(drawerWidthPx() + 28, {
    velocity: initialVelocity,
    damping: 1.0,
    response: 0.28,
    hideOnSettle: true
  });
}

const OB_SEEN_KEY = "trace-valley-ob-seen-v3";
const MASCOT_KEY = "trace-craft-v2-mascot";
const REVIEW_DAILY_KEY = "trace-valley-reviewed-daily";

// ============================================================================
// Hand-crafted 16-bit Pixel Art SVG Sprite Library (ZERO emoji!)
// ============================================================================

const SPRITES = {
  farmhouse: `<svg viewBox="0 0 24 24" width="38" height="38" shape-rendering="crispEdges" aria-hidden="true">
    <rect x="16" y="3" width="3" height="6" fill="#7D4E2D"/>
    <rect x="17" y="1" width="2" height="2" fill="#FFFFFF" opacity="0.8"/>
    <rect x="10" y="3" width="4" height="2" fill="#B5382B"/>
    <rect x="7" y="5" width="10" height="2" fill="#C94435"/>
    <rect x="4" y="7" width="16" height="2" fill="#B5382B"/>
    <rect x="2" y="9" width="20" height="2" fill="#8C261C"/>
    <rect x="4" y="11" width="16" height="10" fill="#F2D7A0"/>
    <rect x="4" y="11" width="2" height="10" fill="#B87D44"/>
    <rect x="18" y="11" width="2" height="10" fill="#B87D44"/>
    <rect x="10" y="15" width="4" height="6" fill="#6E3F1C"/>
    <rect x="13" y="18" width="1" height="1" fill="#F6D04D"/>
    <rect x="6" y="13" width="3" height="3" fill="#4A2B13"/>
    <rect x="7" y="14" width="1" height="1" fill="#FFE875"/>
    <rect x="15" y="13" width="3" height="3" fill="#4A2B13"/>
    <rect x="16" y="14" width="1" height="1" fill="#FFE875"/>
    <rect x="2" y="21" width="20" height="2" fill="#4A2B13"/>
  </svg>`,
  farmer: `<svg viewBox="0 0 20 20" width="28" height="28" shape-rendering="crispEdges" aria-hidden="true">
    <rect x="6" y="1" width="8" height="1" fill="#5A3716"/>
    <rect x="5" y="2" width="1" height="2" fill="#5A3716"/>
    <rect x="14" y="2" width="1" height="2" fill="#5A3716"/>
    <rect x="6" y="2" width="8" height="2" fill="#E6B63F"/>
    <rect x="6" y="2" width="4" height="1" fill="#F9DE78"/>
    <rect x="6" y="3" width="3" height="1" fill="#F9DE78"/>
    <rect x="13" y="3" width="1" height="1" fill="#C99224"/>
    <rect x="4" y="4" width="1" height="1" fill="#5A3716"/>
    <rect x="15" y="4" width="1" height="1" fill="#5A3716"/>
    <rect x="5" y="4" width="10" height="1" fill="#C8462C"/>
    <rect x="6" y="4" width="3" height="1" fill="#E4654B"/>
    <rect x="13" y="4" width="2" height="1" fill="#9E2F1B"/>
    <rect x="2" y="5" width="1" height="1" fill="#5A3716"/>
    <rect x="17" y="5" width="1" height="1" fill="#5A3716"/>
    <rect x="3" y="5" width="14" height="1" fill="#E6B63F"/>
    <rect x="3" y="5" width="5" height="1" fill="#F9DE78"/>
    <rect x="15" y="5" width="2" height="1" fill="#C99224"/>
    <rect x="2" y="6" width="16" height="1" fill="#5A3716"/>
    <rect x="4" y="6" width="12" height="1" fill="#9E6C1C"/>
    <rect x="4" y="7" width="1" height="4" fill="#5A3716"/>
    <rect x="15" y="7" width="1" height="4" fill="#5A3716"/>
    <rect x="5" y="7" width="10" height="4" fill="#FAD2A7"/>
    <rect x="5" y="7" width="2" height="1" fill="#7D4C24"/>
    <rect x="13" y="7" width="2" height="1" fill="#7D4C24"/>
    <rect x="7" y="7" width="6" height="1" fill="#ECBA89"/>
    <rect x="6" y="8" width="2" height="2" fill="#2A170B"/>
    <rect x="12" y="8" width="2" height="2" fill="#2A170B"/>
    <rect x="6" y="8" width="1" height="1" fill="#FFFDF5"/>
    <rect x="12" y="8" width="1" height="1" fill="#FFFDF5"/>
    <rect x="5" y="10" width="2" height="1" fill="#F19889"/>
    <rect x="13" y="10" width="2" height="1" fill="#F19889"/>
    <rect x="9" y="10" width="2" height="1" fill="#A5593E"/>
    <rect x="5" y="11" width="1" height="1" fill="#5A3716"/>
    <rect x="14" y="11" width="1" height="1" fill="#5A3716"/>
    <rect x="6" y="11" width="8" height="1" fill="#C8462C"/>
    <rect x="7" y="11" width="3" height="1" fill="#E4654B"/>
    <rect x="4" y="12" width="1" height="1" fill="#5A3716"/>
    <rect x="15" y="12" width="1" height="1" fill="#5A3716"/>
    <rect x="5" y="12" width="10" height="1" fill="#FFF4DC"/>
    <rect x="6" y="12" width="1" height="1" fill="#3B6EA5"/>
    <rect x="13" y="12" width="1" height="1" fill="#3B6EA5"/>
    <rect x="8" y="12" width="4" height="1" fill="#C8462C"/>
    <rect x="3" y="13" width="1" height="2" fill="#5A3716"/>
    <rect x="16" y="13" width="1" height="2" fill="#5A3716"/>
    <rect x="4" y="13" width="1" height="1" fill="#F2DFBA"/>
    <rect x="15" y="13" width="1" height="1" fill="#F2DFBA"/>
    <rect x="4" y="14" width="1" height="1" fill="#FAD2A7"/>
    <rect x="15" y="14" width="1" height="1" fill="#FAD2A7"/>
    <rect x="5" y="13" width="10" height="3" fill="#3B6EA5"/>
    <rect x="6" y="13" width="3" height="2" fill="#5187C0"/>
    <rect x="6" y="13" width="1" height="1" fill="#F8D55B"/>
    <rect x="13" y="13" width="1" height="1" fill="#F8D55B"/>
    <rect x="8" y="14" width="4" height="1" fill="#2D5784"/>
    <rect x="4" y="15" width="1" height="2" fill="#5A3716"/>
    <rect x="15" y="15" width="1" height="2" fill="#5A3716"/>
    <rect x="9" y="15" width="2" height="1" fill="#274B73"/>
    <rect x="5" y="16" width="4" height="1" fill="#2D5784"/>
    <rect x="11" y="16" width="4" height="1" fill="#2D5784"/>
    <rect x="9" y="16" width="2" height="2" fill="#5A3716"/>
    <rect x="4" y="17" width="1" height="1" fill="#5A3716"/>
    <rect x="15" y="17" width="1" height="1" fill="#5A3716"/>
    <rect x="5" y="17" width="4" height="1" fill="#7D4921"/>
    <rect x="11" y="17" width="4" height="1" fill="#7D4921"/>
    <rect x="5" y="17" width="1" height="1" fill="#A06130"/>
    <rect x="11" y="17" width="1" height="1" fill="#A06130"/>
    <rect x="4" y="18" width="6" height="1" fill="#4A2811"/>
    <rect x="10" y="18" width="6" height="1" fill="#4A2811"/>
  </svg>`,
  sprout: `<svg viewBox="0 0 16 16" width="16" height="16" shape-rendering="crispEdges" aria-hidden="true">
    <rect x="7" y="8" width="2" height="5" fill="#2D7A36"/>
    <rect x="4" y="5" width="4" height="3" fill="#5BB849"/>
    <rect x="8" y="4" width="4" height="3" fill="#3E963F"/>
    <rect x="5" y="6" width="1" height="1" fill="#B6F08A"/>
    <rect x="5" y="13" width="6" height="2" fill="#4A2B13"/>
  </svg>`,
  crop: `<svg viewBox="0 0 16 16" width="16" height="16" shape-rendering="crispEdges" aria-hidden="true">
    <rect x="7" y="2" width="2" height="4" fill="#3E963F"/>
    <rect x="5" y="3" width="2" height="2" fill="#5BB849"/>
    <rect x="9" y="3" width="2" height="2" fill="#5BB849"/>
    <rect x="5" y="6" width="6" height="5" fill="#F2B138"/>
    <rect x="6" y="11" width="4" height="3" fill="#D9822B"/>
    <rect x="6" y="7" width="2" height="2" fill="#FFE68A"/>
  </svg>`,
  goldStar: `<svg viewBox="0 0 16 16" width="16" height="16" shape-rendering="crispEdges" aria-hidden="true">
    <rect x="7" y="1" width="2" height="3" fill="#EAB308"/>
    <rect x="2" y="5" width="12" height="2" fill="#FACC15"/>
    <rect x="4" y="7" width="8" height="3" fill="#EAB308"/>
    <rect x="3" y="10" width="4" height="3" fill="#CA8A04"/>
    <rect x="9" y="10" width="4" height="3" fill="#CA8A04"/>
    <rect x="7" y="5" width="2" height="2" fill="#FEF9C3"/>
  </svg>`,
  pest: `<svg viewBox="0 0 16 16" width="15" height="15" shape-rendering="crispEdges" aria-hidden="true">
    <rect x="5" y="4" width="6" height="2" fill="#2C1A0D"/>
    <rect x="4" y="6" width="8" height="6" fill="#D93B3B"/>
    <rect x="7" y="6" width="2" height="6" fill="#4A1A1A"/>
    <rect x="5" y="8" width="1" height="1" fill="#2C1A0D"/>
    <rect x="10" y="8" width="1" height="1" fill="#2C1A0D"/>
    <rect x="2" y="7" width="2" height="1" fill="#2C1A0D"/>
    <rect x="12" y="7" width="2" height="1" fill="#2C1A0D"/>
    <rect x="2" y="10" width="2" height="1" fill="#2C1A0D"/>
    <rect x="12" y="10" width="2" height="1" fill="#2C1A0D"/>
  </svg>`,
  vSmooth: `<svg class="px-ico" viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2.2 6.3l2.4 2.5 5.2-5.4"/></svg>`,
  vRecovered: `<svg class="px-ico" viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.6 4.4A4 4 0 0 0 2.5 5M2.4 7.6a4 4 0 0 0 7.1-.6M9.8 2.2v2.4H7.4M2.2 9.8V7.4h2.4"/></svg>`,
  vFailed: `<svg class="px-ico" viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><path d="M3 3l6 6M9 3L3 9"/></svg>`,
  vUnknown: `<svg class="px-ico" viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true"><circle cx="6" cy="6" r="4"/></svg>`
};

const MASCOTS = {
  farmer: {
    id: "farmer",
    name: "稻草帽农夫",
    sub: "田园守护者",
    svg: SPRITES.farmer
  },
  shiba: {
    id: "shiba",
    name: "像素柴犬",
    sub: "踩坑哨兵",
    svg: `<svg viewBox="0 0 20 20" width="28" height="28" shape-rendering="crispEdges" aria-hidden="true">
      <rect x="4" y="1" width="1" height="1" fill="#5A3214"/>
      <rect x="15" y="1" width="1" height="1" fill="#5A3214"/>
      <rect x="3" y="2" width="1" height="2" fill="#5A3214"/>
      <rect x="5" y="2" width="1" height="1" fill="#5A3214"/>
      <rect x="14" y="2" width="1" height="1" fill="#5A3214"/>
      <rect x="16" y="2" width="1" height="2" fill="#5A3214"/>
      <rect x="4" y="2" width="1" height="2" fill="#DF8A2E"/>
      <rect x="15" y="2" width="1" height="2" fill="#DF8A2E"/>
      <rect x="6" y="3" width="1" height="1" fill="#5A3214"/>
      <rect x="13" y="3" width="1" height="1" fill="#5A3214"/>
      <rect x="5" y="3" width="1" height="1" fill="#FFEBC7"/>
      <rect x="14" y="3" width="1" height="1" fill="#FFEBC7"/>
      <rect x="2" y="4" width="1" height="4" fill="#5A3214"/>
      <rect x="17" y="4" width="1" height="4" fill="#5A3214"/>
      <rect x="7" y="4" width="6" height="1" fill="#5A3214"/>
      <rect x="3" y="4" width="2" height="1" fill="#DF8A2E"/>
      <rect x="15" y="4" width="2" height="1" fill="#DF8A2E"/>
      <rect x="5" y="4" width="2" height="1" fill="#F8D5A3"/>
      <rect x="13" y="4" width="2" height="1" fill="#F8D5A3"/>
      <rect x="3" y="5" width="14" height="3" fill="#E69436"/>
      <rect x="7" y="5" width="6" height="1" fill="#F5B252"/>
      <rect x="6" y="6" width="2" height="1" fill="#FFF7E4"/>
      <rect x="12" y="6" width="2" height="1" fill="#FFF7E4"/>
      <rect x="6" y="7" width="2" height="1" fill="#FFF5DF"/>
      <rect x="12" y="7" width="2" height="1" fill="#FFF5DF"/>
      <rect x="1" y="8" width="1" height="2" fill="#5A3214"/>
      <rect x="18" y="8" width="1" height="2" fill="#5A3214"/>
      <rect x="2" y="8" width="16" height="2" fill="#FFF5DF"/>
      <rect x="2" y="8" width="2" height="1" fill="#DF8A2E"/>
      <rect x="16" y="8" width="2" height="1" fill="#DF8A2E"/>
      <rect x="2" y="9" width="1" height="1" fill="#DF8A2E"/>
      <rect x="17" y="9" width="1" height="1" fill="#DF8A2E"/>
      <rect x="9" y="8" width="2" height="1" fill="#F0A74B"/>
      <rect x="5" y="8" width="2" height="2" fill="#26150B"/>
      <rect x="13" y="8" width="2" height="2" fill="#26150B"/>
      <rect x="5" y="8" width="1" height="1" fill="#FFFFFF"/>
      <rect x="13" y="8" width="1" height="1" fill="#FFFFFF"/>
      <rect x="3" y="9" width="2" height="1" fill="#F4A296"/>
      <rect x="15" y="9" width="2" height="1" fill="#F4A296"/>
      <rect x="2" y="10" width="1" height="1" fill="#5A3214"/>
      <rect x="17" y="10" width="1" height="1" fill="#5A3214"/>
      <rect x="3" y="10" width="14" height="1" fill="#FFF5DF"/>
      <rect x="9" y="10" width="2" height="1" fill="#26150B"/>
      <rect x="3" y="11" width="1" height="1" fill="#5A3214"/>
      <rect x="16" y="11" width="1" height="1" fill="#5A3214"/>
      <rect x="4" y="11" width="12" height="1" fill="#FFF5DF"/>
      <rect x="8" y="11" width="1" height="1" fill="#6E3E22"/>
      <rect x="11" y="11" width="1" height="1" fill="#6E3E22"/>
      <rect x="9" y="11" width="2" height="1" fill="#E8847B"/>
      <rect x="4" y="12" width="1" height="5" fill="#5A3214"/>
      <rect x="15" y="12" width="1" height="5" fill="#5A3214"/>
      <rect x="5" y="12" width="10" height="1" fill="#C94127"/>
      <rect x="6" y="12" width="3" height="1" fill="#E65F44"/>
      <rect x="5" y="13" width="10" height="3" fill="#E69436"/>
      <rect x="6" y="13" width="8" height="1" fill="#C94127"/>
      <rect x="7" y="14" width="6" height="2" fill="#FFF5DF"/>
      <rect x="9" y="13" width="2" height="1" fill="#FACC15"/>
      <rect x="9" y="13" width="1" height="1" fill="#FFF8B8"/>
      <rect x="9" y="14" width="2" height="1" fill="#D99B16"/>
      <rect x="5" y="16" width="10" height="1" fill="#FFF5DF"/>
      <rect x="8" y="16" width="4" height="1" fill="#EDD6B2"/>
      <rect x="5" y="17" width="10" height="1" fill="#5A3214"/>
    </svg>`
  },
  cat: {
    id: "cat",
    name: "像素黑猫",
    sub: "深夜排错搭档",
    svg: `<svg viewBox="0 0 20 20" width="28" height="28" shape-rendering="crispEdges" aria-hidden="true">
      <rect x="3" y="1" width="1" height="1" fill="#14121C"/>
      <rect x="16" y="1" width="1" height="1" fill="#14121C"/>
      <rect x="3" y="2" width="1" height="1" fill="#14121C"/>
      <rect x="4" y="2" width="1" height="1" fill="#2B2738"/>
      <rect x="5" y="2" width="1" height="1" fill="#14121C"/>
      <rect x="14" y="2" width="1" height="1" fill="#14121C"/>
      <rect x="15" y="2" width="1" height="1" fill="#2B2738"/>
      <rect x="16" y="2" width="1" height="1" fill="#14121C"/>
      <rect x="2" y="3" width="1" height="7" fill="#14121C"/>
      <rect x="17" y="3" width="1" height="7" fill="#14121C"/>
      <rect x="6" y="3" width="1" height="1" fill="#14121C"/>
      <rect x="13" y="3" width="1" height="1" fill="#14121C"/>
      <rect x="3" y="3" width="1" height="2" fill="#2B2738"/>
      <rect x="16" y="3" width="1" height="2" fill="#2B2738"/>
      <rect x="4" y="3" width="2" height="2" fill="#EA92A7"/>
      <rect x="14" y="3" width="2" height="2" fill="#EA92A7"/>
      <rect x="7" y="4" width="6" height="1" fill="#14121C"/>
      <rect x="6" y="4" width="1" height="1" fill="#2B2738"/>
      <rect x="13" y="4" width="1" height="1" fill="#2B2738"/>
      <rect x="3" y="5" width="14" height="5" fill="#2B2738"/>
      <rect x="6" y="5" width="6" height="1" fill="#46405B"/>
      <rect x="5" y="6" width="3" height="1" fill="#3D3750"/>
      <rect x="5" y="7" width="3" height="2" fill="#FACC15"/>
      <rect x="12" y="7" width="3" height="2" fill="#FACC15"/>
      <rect x="6" y="7" width="1" height="2" fill="#15131E"/>
      <rect x="13" y="7" width="1" height="2" fill="#15131E"/>
      <rect x="5" y="7" width="1" height="1" fill="#FFFEE2"/>
      <rect x="12" y="7" width="1" height="1" fill="#FFFEE2"/>
      <rect x="3" y="9" width="1" height="1" fill="#56506B"/>
      <rect x="16" y="9" width="1" height="1" fill="#56506B"/>
      <rect x="9" y="9" width="2" height="1" fill="#F09BB0"/>
      <rect x="3" y="10" width="1" height="1" fill="#14121C"/>
      <rect x="16" y="10" width="1" height="1" fill="#14121C"/>
      <rect x="4" y="10" width="12" height="1" fill="#2B2738"/>
      <rect x="9" y="10" width="2" height="1" fill="#635B7A"/>
      <rect x="4" y="11" width="1" height="6" fill="#14121C"/>
      <rect x="15" y="11" width="1" height="6" fill="#14121C"/>
      <rect x="5" y="11" width="10" height="1" fill="#2D7A36"/>
      <rect x="6" y="11" width="3" height="1" fill="#4DA854"/>
      <rect x="9" y="11" width="2" height="1" fill="#FACC15"/>
      <rect x="5" y="12" width="10" height="4" fill="#2B2738"/>
      <rect x="9" y="12" width="2" height="1" fill="#D99B16"/>
      <rect x="6" y="12" width="2" height="2" fill="#3E3852"/>
      <rect x="9" y="14" width="2" height="1" fill="#4A4360"/>
      <rect x="16" y="12" width="2" height="1" fill="#14121C"/>
      <rect x="17" y="13" width="1" height="3" fill="#14121C"/>
      <rect x="16" y="13" width="1" height="3" fill="#2B2738"/>
      <rect x="15" y="15" width="1" height="1" fill="#2B2738"/>
      <rect x="16" y="16" width="1" height="1" fill="#14121C"/>
      <rect x="5" y="16" width="3" height="1" fill="#EDEAF6"/>
      <rect x="12" y="16" width="3" height="1" fill="#EDEAF6"/>
      <rect x="8" y="16" width="4" height="1" fill="#211E2B"/>
      <rect x="5" y="17" width="10" height="1" fill="#14121C"/>
    </svg>`
  },
  bot: {
    id: "bot",
    name: "像素小机",
    sub: "终端极客搭档",
    svg: `<svg viewBox="0 0 20 20" width="28" height="28" shape-rendering="crispEdges" aria-hidden="true">
      <rect x="8" y="1" width="4" height="1" fill="#232E3E"/>
      <rect x="8" y="2" width="1" height="1" fill="#232E3E"/>
      <rect x="11" y="2" width="1" height="1" fill="#232E3E"/>
      <rect x="9" y="2" width="2" height="1" fill="#F5B335"/>
      <rect x="9" y="2" width="1" height="1" fill="#FFF3AD"/>
      <rect x="9" y="3" width="2" height="1" fill="#526278"/>
      <rect x="4" y="4" width="12" height="1" fill="#232E3E"/>
      <rect x="3" y="5" width="1" height="6" fill="#232E3E"/>
      <rect x="16" y="5" width="1" height="6" fill="#232E3E"/>
      <rect x="4" y="5" width="12" height="6" fill="#687A90"/>
      <rect x="4" y="5" width="11" height="1" fill="#92A5BC"/>
      <rect x="4" y="10" width="12" height="1" fill="#55667B"/>
      <rect x="5" y="10" width="3" height="1" fill="#7D90A7"/>
      <rect x="1" y="7" width="1" height="2" fill="#232E3E"/>
      <rect x="18" y="7" width="1" height="2" fill="#232E3E"/>
      <rect x="2" y="6" width="1" height="1" fill="#232E3E"/>
      <rect x="17" y="6" width="1" height="1" fill="#232E3E"/>
      <rect x="2" y="9" width="1" height="1" fill="#232E3E"/>
      <rect x="17" y="9" width="1" height="1" fill="#232E3E"/>
      <rect x="2" y="7" width="1" height="1" fill="#F0A842"/>
      <rect x="17" y="7" width="1" height="1" fill="#F0A842"/>
      <rect x="2" y="8" width="1" height="1" fill="#C9741E"/>
      <rect x="17" y="8" width="1" height="1" fill="#C9741E"/>
      <rect x="5" y="6" width="10" height="4" fill="#1A2433"/>
      <rect x="6" y="7" width="2" height="2" fill="#63DF70"/>
      <rect x="12" y="7" width="2" height="2" fill="#63DF70"/>
      <rect x="6" y="7" width="1" height="1" fill="#E0FFE4"/>
      <rect x="12" y="7" width="1" height="1" fill="#E0FFE4"/>
      <rect x="9" y="9" width="2" height="1" fill="#63DF70"/>
      <rect x="4" y="11" width="12" height="1" fill="#232E3E"/>
      <rect x="8" y="11" width="4" height="1" fill="#415064"/>
      <rect x="4" y="12" width="1" height="1" fill="#232E3E"/>
      <rect x="15" y="12" width="1" height="1" fill="#232E3E"/>
      <rect x="3" y="13" width="1" height="2" fill="#232E3E"/>
      <rect x="16" y="13" width="1" height="2" fill="#232E3E"/>
      <rect x="4" y="13" width="1" height="2" fill="#7D90A7"/>
      <rect x="15" y="13" width="1" height="2" fill="#7D90A7"/>
      <rect x="5" y="12" width="10" height="4" fill="#687A90"/>
      <rect x="5" y="12" width="3" height="1" fill="#92A5BC"/>
      <rect x="5" y="15" width="10" height="1" fill="#4D5E73"/>
      <rect x="7" y="13" width="6" height="2" fill="#1A2433"/>
      <rect x="8" y="13" width="1" height="1" fill="#63DF70"/>
      <rect x="9" y="13" width="2" height="1" fill="#F5B335"/>
      <rect x="11" y="13" width="1" height="1" fill="#63DF70"/>
      <rect x="4" y="15" width="1" height="1" fill="#232E3E"/>
      <rect x="15" y="15" width="1" height="1" fill="#232E3E"/>
      <rect x="5" y="16" width="1" height="1" fill="#232E3E"/>
      <rect x="8" y="16" width="4" height="1" fill="#232E3E"/>
      <rect x="14" y="16" width="1" height="1" fill="#232E3E"/>
      <rect x="6" y="16" width="2" height="1" fill="#415064"/>
      <rect x="12" y="16" width="2" height="1" fill="#415064"/>
      <rect x="6" y="16" width="1" height="1" fill="#D9862B"/>
      <rect x="12" y="16" width="1" height="1" fill="#D9862B"/>
      <rect x="5" y="17" width="4" height="1" fill="#232E3E"/>
      <rect x="11" y="17" width="4" height="1" fill="#232E3E"/>
    </svg>`
  }
};

const OB_SUNRISE_SVG = `<svg class="ob-pixel-scene" viewBox="0 0 320 72" preserveAspectRatio="xMidYMax slice" shape-rendering="crispEdges" aria-hidden="true">
  <rect x="0" y="0" width="320" height="24" fill="#6BB6DF"/>
  <rect x="0" y="24" width="320" height="18" fill="#A5D8EE"/>
  <rect x="0" y="42" width="320" height="16" fill="#F6D59B"/>
  <rect x="0" y="58" width="320" height="14" fill="#FCE5B0"/>
  <rect x="148" y="26" width="24" height="4" fill="#FFE675"/>
  <rect x="144" y="30" width="32" height="16" fill="#FFD147"/>
  <rect x="148" y="32" width="24" height="10" fill="#FFF3A8"/>
  <rect x="24" y="14" width="22" height="5" fill="#FFFBF0" opacity="0.92"/>
  <rect x="28" y="10" width="12" height="4" fill="#FFFBF0" opacity="0.92"/>
  <rect x="234" y="12" width="30" height="5" fill="#FFFBF0" opacity="0.9"/>
  <rect x="242" y="8" width="14" height="4" fill="#FFFBF0" opacity="0.9"/>
  <rect x="0" y="52" width="76" height="20" fill="#6AA852"/>
  <rect x="12" y="48" width="44" height="6" fill="#6AA852"/>
  <rect x="220" y="50" width="100" height="22" fill="#5D9A47"/>
  <rect x="244" y="45" width="52" height="7" fill="#5D9A47"/>
  <rect x="0" y="58" width="320" height="14" fill="#4E8E3B"/>
  <rect x="0" y="64" width="320" height="8" fill="#3C762F"/>
  <rect x="38" y="44" width="4" height="14" fill="#3D6B2E"/>
  <rect x="34" y="48" width="12" height="6" fill="#3D6B2E"/>
  <rect x="278" y="42" width="4" height="16" fill="#325D26"/>
  <rect x="274" y="47" width="12" height="7" fill="#325D26"/>
  <rect x="248" y="52" width="16" height="10" fill="#A63428"/>
  <rect x="250" y="48" width="12" height="4" fill="#C44335"/>
  <rect x="253" y="45" width="6" height="3" fill="#8C261C"/>
  <rect x="254" y="56" width="4" height="6" fill="#5E3C1E"/>
  <rect x="250" y="54" width="2" height="2" fill="#FFE675"/>
</svg>`;

const VERDICT_META = {
  smooth: { label: "顺利", cls: "tag-good", rowCls: "v-smooth", icon: SPRITES.vSmooth },
  recovered: { label: "先错后对", cls: "tag-gold", rowCls: "v-recovered", icon: SPRITES.vRecovered },
  failed: { label: "翻车", cls: "tag-warn", rowCls: "v-failed", icon: SPRITES.vFailed },
  unknown: { label: "待判", cls: "tag-unknown", rowCls: "v-unknown", icon: SPRITES.vUnknown }
};

function loadSavedMascot() {
  try {
    const m = localStorage.getItem(MASCOT_KEY);
    return MASCOTS[m] ? m : "farmer";
  } catch {
    return "farmer";
  }
}

function getDailyReviewCount() {
  try {
    const today = new Date().toISOString().slice(0, 10);
    const raw = JSON.parse(localStorage.getItem(REVIEW_DAILY_KEY) || "{}");
    return raw.date === today ? Number(raw.count || 0) : 0;
  } catch {
    return 0;
  }
}

function bumpDailyReviewCount() {
  try {
    const today = new Date().toISOString().slice(0, 10);
    const next = getDailyReviewCount() + 1;
    localStorage.setItem(REVIEW_DAILY_KEY, JSON.stringify({ date: today, count: next }));
    return next;
  } catch {
    return 0;
  }
}

function postDesktopBridge(cmd, extra = {}) {
  try {
    if (window.webkit?.messageHandlers?.desktop) {
      window.webkit.messageHandlers.desktop.postMessage({ cmd, ...extra });
      return true;
    }
  } catch {
    /* browser preview */
  }
  return false;
}

const JOINED_PLANETS_KEY = "tv_joined_planets_v1";

function loadJoinedPlanets() {
  try {
    const raw = JSON.parse(localStorage.getItem(JOINED_PLANETS_KEY) || "[]");
    if (Array.isArray(raw)) return new Set(raw.map(String));
  } catch {
    /* ignore */
  }
  return new Set();
}

function saveJoinedPlanets() {
  try {
    localStorage.setItem(JOINED_PLANETS_KEY, JSON.stringify(Array.from(state.joinedPlanets)));
  } catch {
    /* ignore */
  }
}

// ============================================================================
// Application State
// ============================================================================

const state = {
  view: "today", // "today" | "tasks" | "memory" | "community"
  mascot: loadSavedMascot(),
  joinedPlanets: loadJoinedPlanets(),
  communityFilter: "all", // "all" | "matched" | "joined"
  selectedPlanetId: "",
  overview: null,
  homeAtlas: null,
  todayData: null,
  memoryOverview: null,
  tasks: [],
  tasksMode: "auto", // "auto" | "ai" | "folder"
  effectiveTasksMode: "folder",
  aiCardsCount: 0,
  aiCardsUpdatedAt: 0,
  aiCardsProvider: "",
  tasksWindowDays: 30, // 30 | 0 (all)
  todayWindowDays: 7, // /api/today window: 需要你看一眼 and the contrast review
  // The home farm (/api/farm). Plants are keyed by session id, so a refresh never loses the deck or the card.
  farm: {
    data: null, // { sessions, byId, tasks, judgedAt }
    error: "",
    mode: "task", // "task" | "folder"
    win: 7, // 1 | 7 | 30
    sort: "t", // "t" 句数 | "act" 时长 | "k" token
    menu: false, // the 视图 panel (mode, sort) is open
    view: "all", // "all" overview | "one" a single field
    focus: "", // the field shown in "one"
    list: [], // fields on screen
    compact: false, // measured: the small window
    anim: "", // "zin" | "fade" for the next field render
    zoomFrom: null,
    sel: "", // the plant whose conversation is open
    popId: "", // the plant that just changed, to bounce once
    deck: null, // one harvest round: { ids (≤ 3), k, picks: [{ id, v, label, prev }], writes, anim, timer, settled }
    skipped: new Set(), // skipped this visit: later rounds take them last
    judging: false, // the AI judge is reading a field (farmJudgeField)
    judgingIds: new Set(), // plants the AI judge is reading now (a field's or one opened), so none goes twice
    plantQueue: [], // opened plants waiting for the AI judge: one call at a time, the ones that waited go together
    plantJudging: false, // that call is running
    plantNotes: new Map(), // session id → why the AI didn't judge it when it was opened
    noteTimer: 0,
    recall: new Map() // session id → { strip } | { error } | { loading }: the lines that help you recall it
  },
  // The 任务 board (/api/board): what you set on each AI task, its day rows, the 待你点头 deck.
  board: {
    data: null, // the payload plus byId
    error: "",
    dayLimit: 5, // day rows shown before 看更早
    deck: null // { items: [{ kind: "align"|"lesson", id, idx }], k, draft, busy, aligned, kept, dropped, skipped }
  },
  tasksStale: false, // a verdict was written from the farm; the task list reloads on its next visit
  todayContrastOpen: false,
  todayContrastPair: null,
  todayContrastLoading: false,
  activeRoleFilter: "",
  selectedTaskId: "",
  tasksRightTab: "detail", // "detail" (成绩单) | "review" (复盘沉淀)
  activeTaskDetail: null,
  taskDetailLoading: false,
  subtaskVerdictFilter: "", // "" | "smooth" | "recovered" | "failed" | "unknown"
  expandedSubtasks: new Set(),
  taskReviewMap: {},
  skillPackMap: {},
  skillPackLoading: false,
  taskReviewLoading: false,
  taskReviewStream: null,
  taskReviewEventSource: null,
  organizingTasks: false,
  discoveringRoles: false,
  liveJob: null, // { kind: "organize" | "roles", stepIdx: 0|1|2, stageLabel, elapsedMs, providerLabel, es }
  reviewAiMode: "cards", // "cards" | "skill"
  reviewSkillFormat: "block", // "block" | "skill"
  skillInstallTarget: "project_claude", // "project_claude" | "project_codex" | "project_both" | "global_claude" | "global_codex"
  installingSkill: false,
  installedSkills: new Set(),
  savedCandHashes: new Set(),
  playbooks: [],
  memoryDeckFilter: "active", // "active" | "pending" | "archived"
  showFullPortrait: false,
  expandedPlaybooks: new Set(),
  providers: [],
  aiProvider: null, // 设置 › AI 订阅's saved pick (GET /api/settings); selectedProvider() is what every call uses
  settingsPane: "ai", // "ai" | "mascot" | "agents" | "about"
  aiTests: {}, // 试一下, per provider kind: { busy } | { ok, reply, error, ms }
  organize: { phase: "idle", msg: "", count: 0 }, // the AI 整理 window: "idle" | "run" | "done" | "error"
  recallQuery: "",
  recallStrict: false,
  recallResult: null,
  deployModal: {
    target: "claude_md", // "claude_md" | "agents_md" | "claude_hook"
    scope: "project", // "project" | "global"
    mode: "shadow", // "shadow" | "on"
    projectDir: "",
    loading: false,
    preview: null,
    error: ""
  },
  obStep: 1,
  obProjectId: "",
  obProjectDetail: null,
  obAdoptedFirst: false,
  obShadowPreview: null,
  obShadowEnabled: true,
  lastIngestReport: null,
  busy: false,
  redactCopyText: "",
  toastTimer: null,
  // The session drawer: the trace it shows, which rows and steps are open, the records read for each step.
  drawer: { session: null, trace: null, files: [], open: new Set(), stepOpen: new Set(), steps: new Map() },
  drawerToken: 0,
  drawerPlant: "", // the farm plant whose conversation the drawer shows (its row sits on top), else ""
  // Home stage Return-to-Work Catch-up Brief (`回来接着干`)
  catchup: {
    brief: null,
    loading: false,
    error: "",
    mode: "strip", // "strip" | "expanded" | "collapsed"
    focusIdx: 0,
    awayMinutes: 0,
    token: 0
  },
  returnIdleMin: (() => {
    if (typeof window !== "undefined" && typeof window.__TV_RETURN_IDLE_MIN === "number") {
      return window.__TV_RETURN_IDLE_MIN;
    }
    try {
      const saved = localStorage.getItem("tv_return_idle_min");
      if (saved != null) return Math.max(0, Number(saved) || 0);
    } catch { /* ignore */ }
    return 10;
  })()
};

const esc = escHtml;

function fmtTime(ms) {
  if (!ms || ms <= 0) return "";
  try {
    return new Intl.DateTimeFormat("zh-CN", {
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit"
    }).format(new Date(ms));
  } catch {
    return "";
  }
}

// How a badge or a tip names an AI (logic.js AI_SOURCES knows every kind the server reports); instant_rule is the
// first rule draft, never an AI.
function providerBadgeLabel(prov) {
  if (!prov || prov === "instant_rule") return "规则初稿";
  return AI_SOURCES[prov]?.label || prov;
}

function verdictSourceLabel(src) {
  if (src === "human" || src === "local_human") return "人工";
  if (src === "llm") return "LLM";
  return "规则";
}

function tokenSourceLabel(src) {
  if (src === "usage") return "真实 usage";
  if (src === "mixed") return "混合 usage";
  if (src === "estimated") return "估算";
  return "无用量";
}

function fmtShortRefId(rawId, shortId) {
  const s = String(shortId || "").trim().replace(/^#+/, "");
  if (s) return `#${s}`;
  const id = String(rawId || "").trim().replace(/^#+/, "");
  if (!id) return "#?";
  const tail = id.includes(":") ? id.split(":").pop() : id;
  return `#${(tail || id).slice(0, 6)}`;
}

function showToast(msg) {
  const el = byId("toast");
  byId("toast-msg").textContent = msg;
  el.hidden = false;
  clearTimeout(state.toastTimer);
  state.toastTimer = setTimeout(() => {
    el.hidden = true;
  }, 4200);
}

async function apiGet(path, params = {}) {
  const qs = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== undefined && v !== null && v !== "") qs.set(k, String(v));
  }
  const url = qs.toString() ? `${path}?${qs.toString()}` : path;
  const res = await fetch(url, { cache: "no-store" });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `请求失败 (${res.status})`);
  return data;
}

async function apiPost(path, body = {}) {
  const res = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    cache: "no-store"
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `操作失败 (${res.status})`);
  return data;
}

async function apiGetOptional(path, params = {}) {
  try {
    return await apiGet(path, params);
  } catch {
    return null;
  }
}

async function copyText(text, label = "已复制到剪贴板") {
  try {
    await navigator.clipboard.writeText(text);
    showToast(label);
  } catch {
    showToast("浏览器限制了剪贴板访问，请手动选中复制");
  }
}

// ============================================================================
// Desktop Bridge & Mascot Selection
// ============================================================================

function setMascot(kind, syncNative = true) {
  const valid = MASCOTS[kind] ? kind : "farmer";
  state.mascot = valid;
  try {
    localStorage.setItem(MASCOT_KEY, valid);
  } catch {
    /* ignore */
  }
  if (syncNative) postDesktopBridge("setMascot", { mascot: valid });
  renderFarmerCard();
  if (!byId("onboarding-modal").hidden) renderOnboarding();
  renderSettings();
  const webSp = byId("web-mascot-sprite");
  if (webSp) webSp.innerHTML = MASCOTS[valid].svg;
}

window.__tcSetMascot = (kind) => setMascot(kind, false);
window.__tcDesktopAction = (act) => {
  if (act === "recall") openRecallModal();
  else if (act === "settings") openSettings();
  else if (act === "sync") triggerSync();
  else if (act === "goto:today") switchView("today");
  else if (act === "goto:tasks") switchView("tasks");
  else if (act === "goto:memory") switchView("memory");
  else if (act === "goto:community") switchView("community");
};

window.__tcOnReturnedFromAway = (awayMinutes) => {
  const mins = Math.max(1, Number(awayMinutes) || 10);
  state.catchup.awayMinutes = mins;
  state.catchup.mode = "expanded";
  if (state.view !== "today" && !state.farm.deck && !state.board.deck) {
    switchView("today");
  }
  loadCatchupBrief({ awayMinutes: mins, force: true });
};

window.__tcOpenCatchup = (awayMinutes) => {
  const mins = Number(awayMinutes) || state.catchup.awayMinutes || 0;
  if (mins > 0) state.catchup.awayMinutes = mins;
  state.catchup.mode = "expanded";
  postDesktopBridge("clearReturnBadge", {});
  if (state.view !== "today") switchView("today");
  else renderCatchupUI();
  loadCatchupBrief({ awayMinutes: mins, force: !state.catchup.brief || mins > 0 });
};

// ============================================================================
// Data Loading & Live AI Stream Organizers
// ============================================================================

async function loadAllData(opts = {}) {
  const taskParams = { limit: 120, window: state.tasksWindowDays, mode: state.tasksMode };
  if (state.activeRoleFilter) taskParams.role = state.activeRoleFilter;

  const [overview, homeAtlas, todayRes, memRes, tasksRes, playbooksRes, providersRes, settingsRes] = await Promise.all([
    apiGet("/api/overview"),
    apiGetOptional("/api/home"),
    apiGetOptional("/api/today", { window: state.todayWindowDays }),
    apiGetOptional("/api/memory/overview", { window: 30 }),
    apiGet("/api/tasks", taskParams),
    apiGet("/api/playbooks", { collections: "local" }),
    apiGet("/api/providers"),
    apiGet("/api/settings"),
    loadFarm(),
    loadBoard()
  ]);

  state.overview = overview;
  state.homeAtlas = homeAtlas;
  state.todayData = todayRes;
  state.memoryOverview = memRes;
  state.tasks = (tasksRes.tasks || []).map(normalizeTaskSummary);
  state.effectiveTasksMode = tasksRes.mode || (state.tasksMode === "ai" ? "ai" : "folder");
  state.aiCardsCount = Number(tasksRes.ai_cards_count ?? (todayRes?.ai_task_cards?.length || 0));
  state.aiCardsUpdatedAt = Number(tasksRes.ai_cards_updated_at_ms ?? todayRes?.overview_updated_at_ms ?? 0);
  state.aiCardsProvider = tasksRes.ai_cards_provider || "";
  state.playbooks = memRes?.cards || playbooksRes.cards || [];
  state.providers = providersRes.providers || [];
  state.aiProvider = settingsRes.ai_provider || null;

  syncAiTip();
  updateChromeCounters();
  if (!opts.silent || state.view === "today") {
    renderActiveView();
  }
}

// The farm's own failure shows on the farm (not as an empty field), so it never fails the other pages' load.
async function loadFarm() {
  const f = state.farm;
  try {
    const res = await apiGet("/api/farm");
    const sessions = (res.sessions || []).map(normalizeFarmSession);
    f.data = {
      sessions,
      byId: new Map(sessions.map((s) => [s.id, s])),
      tasks: Array.isArray(res.tasks) ? res.tasks : [],
      judgedAt: (res.harvested_at_ms || []).map(Number)
    };
    f.error = "";
  } catch (e) {
    f.error = e.message;
  }
}

// Like the farm, the board's own failure shows on the board and never fails the other pages' load.
async function loadBoard() {
  const b = state.board;
  try {
    const res = await apiGet("/api/board");
    res.byId = new Map((res.tasks || []).map((t) => [t.task_id, t]));
    b.data = res;
    b.error = "";
  } catch (e) {
    b.error = e.message;
  }
}

async function loadTasksList() {
  const params = { limit: 120, window: state.tasksWindowDays, mode: state.tasksMode };
  if (state.activeRoleFilter) params.role = state.activeRoleFilter;

  const res = await apiGet("/api/tasks", params);
  state.tasks = (res.tasks || []).map(normalizeTaskSummary);
  state.effectiveTasksMode = res.mode || (state.tasksMode === "ai" ? "ai" : "folder");
  state.aiCardsCount = Number(res.ai_cards_count ?? state.aiCardsCount);
  state.aiCardsUpdatedAt = Number(res.ai_cards_updated_at_ms ?? state.aiCardsUpdatedAt);
  state.aiCardsProvider = res.ai_cards_provider || state.aiCardsProvider;
  if (state.tasks.length > 0) {
    const stillValid = state.tasks.some((t) => t.task_id === state.selectedTaskId) || (boardOn() && !!boardTask());
    const nextId = stillValid ? state.selectedTaskId : defaultTaskId();
    state.selectedTaskId = nextId;
    await openTaskDetail(nextId, { silent: true, keepTab: true });
  } else {
    state.selectedTaskId = "";
    state.activeTaskDetail = null;
  }
}

function cancelLiveJob() {
  const job = state.liveJob;
  if (!job) return;
  try { job.es?.close(); } catch { /* ignore */ }
  state.liveJob = null;
  state.organizingTasks = false;
  state.discoveringRoles = false;
  hideLiveStreamBar();
  renderActiveView();
  showToast("已取消当前整理任务");
}

function updateLiveJobClock(elapsedMs) {
  if (state.liveJob) state.liveJob.elapsedMs = elapsedMs;
  const formatted = `${((elapsedMs || 0) / 1000).toFixed(1)}s`;
  const barClock = byId("live-stream-clock");
  if (barClock) barClock.textContent = formatted;
  const inlineClock = byId("tv-live-job-clock");
  if (inlineClock) inlineClock.textContent = formatted;
  const orgClock = byId("org-clock");
  if (orgClock) orgClock.textContent = formatted;
}

// While an organize runs, the top bar's AI 整理 reads 整理中… (a click opens its window, which shows the run); off
// the 任务 page the bar under the top bar shows how far it got.
function syncOrganizeChrome() {
  const b = byId("btn-ai-organize");
  if (b) b.querySelector(".tb-btn-lbl").textContent = state.organizingTasks ? "整理中…" : "AI 整理";
  const j = state.liveJob;
  if (state.organizingTasks && j?.kind === "organize" && state.view !== "tasks") showLiveStreamBar(j.stageLabel, `${j.providerLabel} 在整理，好了会刷新`, j.elapsedMs);
  renderOrganizeModal();
}

function triggerOrganizeTasksStream() {
  if (state.organizingTasks) return;
  if (state.liveJob) cancelLiveJob();
  state.organizingTasks = true;
  const prov = selectedProvider();
  const provLbl = providerBadgeLabel(prov);
  const qs = new URLSearchParams({
    provider: prov,
    window: String(state.tasksWindowDays || 30)
  });

  const es = new EventSource(`/api/tasks/organize/stream?${qs.toString()}`);
  state.liveJob = {
    kind: "organize",
    stepIdx: 0,
    stageLabel: "正在读取近 30 天真实交互会话…",
    elapsedMs: 0,
    providerLabel: provLbl,
    es
  };
  syncOrganizeChrome();
  if (state.view === "tasks") renderActiveView();

  const finish = () => {
    try { es.close(); } catch { /* ignore */ }
    state.organizingTasks = false;
    if (state.liveJob?.kind === "organize") state.liveJob = null;
    hideLiveStreamBar();
    syncOrganizeChrome();
  };

  es.addEventListener("stage", (ev) => {
    try {
      const d = JSON.parse(ev.data);
      if (state.liveJob?.kind === "organize") {
        state.liveJob.stepIdx = d.step === "llm" ? 1 : d.step === "collect" ? 0 : 2;
        state.liveJob.stageLabel = d.label || "正在整理任务卡片…";
        state.liveJob.elapsedMs = d.elapsed_ms || state.liveJob.elapsedMs;
        syncOrganizeChrome();
        if (state.view === "tasks") renderActiveView();
      }
    } catch { /* ignore */ }
  });
  es.addEventListener("tick", (ev) => {
    try {
      const d = JSON.parse(ev.data);
      updateLiveJobClock(d.elapsed_ms || 0);
    } catch { /* ignore */ }
  });
  es.addEventListener("done", async (ev) => {
    if (state.liveJob?.kind === "organize") {
      state.liveJob.stepIdx = 2;
      state.liveJob.stageLabel = "正在写入任务卡片并刷新体检…";
      syncOrganizeChrome();
      if (state.view === "tasks") renderActiveView();
    }
    // The AI 整理 window, when open, shows the result; the toast is for when it was closed.
    const windowShut = () => byId("organize-modal").hidden;
    try {
      const d = JSON.parse(ev.data);
      const rep = d.report || {};
      state.tasksMode = "ai";
      state.organize = { phase: "done", msg: "", count: rep.cards_count || 0, who: providerBadgeLabel(rep.provider || prov) };
      finish();
      await loadAllData();
      if (!state.organize.count) state.organize.count = state.aiCardsCount;
      if (state.tasks.length > 0) {
        await openTaskDetail(defaultTaskId(), { silent: true, keepTab: false });
      }
      renderActiveView();
      renderOrganizeModal();
      if (windowShut()) showToast(`已更新 ${rep.cards_count || state.aiCardsCount} 张 AI 任务卡片（${providerBadgeLabel(rep.provider || prov)}）`);
    } catch (e) {
      state.organize = { phase: "error", msg: "整理好了，但刷新页面没成功：" + e.message, count: 0 };
      finish();
      renderActiveView();
      if (windowShut()) showToast("刷新总览失败：" + e.message);
    }
  });
  es.addEventListener("error", (ev) => {
    let msg = "AI 整理任务中断";
    try {
      if (ev.data) msg = JSON.parse(ev.data).error || msg;
    } catch { /* ignore */ }
    state.organize = { phase: "error", msg, count: 0 };
    finish();
    renderActiveView();
    if (byId("organize-modal").hidden) showToast(msg);
  });
}

function triggerDiscoverRolesStream() {
  if (state.discoveringRoles) return;
  if (state.liveJob) cancelLiveJob();
  state.discoveringRoles = true;
  const prov = selectedProvider();
  const provLbl = providerBadgeLabel(prov);
  const qs = new URLSearchParams({ provider: prov });

  const es = new EventSource(`/api/roles/discover/stream?${qs.toString()}`);
  state.liveJob = {
    kind: "roles",
    stepIdx: 0,
    stageLabel: "正在收集近期目录与对话主题…",
    elapsedMs: 0,
    providerLabel: provLbl,
    es
  };
  renderActiveView();

  const finish = () => {
    try { es.close(); } catch { /* ignore */ }
    state.discoveringRoles = false;
    if (state.liveJob?.kind === "roles") state.liveJob = null;
    hideLiveStreamBar();
  };

  es.addEventListener("stage", (ev) => {
    try {
      const d = JSON.parse(ev.data);
      if (state.liveJob?.kind === "roles") {
        state.liveJob.stepIdx = d.step === "llm" ? 1 : d.step === "apply" ? 2 : 0;
        state.liveJob.stageLabel = d.label || "正在梳理工作领域…";
        state.liveJob.elapsedMs = d.elapsed_ms || state.liveJob.elapsedMs;
        renderActiveView();
      }
    } catch { /* ignore */ }
  });
  es.addEventListener("tick", (ev) => {
    try {
      const d = JSON.parse(ev.data);
      updateLiveJobClock(d.elapsed_ms || 0);
    } catch { /* ignore */ }
  });
  es.addEventListener("done", async (ev) => {
    try {
      const d = JSON.parse(ev.data);
      const count = d.report?.roles?.length || 0;
      finish();
      await loadAllData();
      showToast(`已梳理 ${count} 个专属工作领域`);
    } catch (e) {
      finish();
      renderActiveView();
      showToast("加载领域失败：" + e.message);
    }
  });
  es.addEventListener("error", (ev) => {
    let msg = "AI 梳理领域中断";
    try {
      if (ev.data) msg = JSON.parse(ev.data).error || msg;
    } catch { /* ignore */ }
    finish();
    renderActiveView();
    showToast(msg);
  });
}

async function openTaskDetail(taskId, opts = {}) {
  state.selectedTaskId = taskId;
  state.subtaskVerdictFilter = "";
  state.expandedSubtasks.clear();
  if (!opts.keepTab) state.tasksRightTab = "detail";
  state.taskDetailLoading = true;
  if (!opts.silent) renderTasksView();
  try {
    const raw = await apiGet("/api/task", { id: taskId, window: state.tasksWindowDays });
    const summary = normalizeTaskSummary(raw.report || raw.summary);
    const subtasks = (raw.subtasks || raw.sessions || []).map(normalizeSubtask);
    state.activeTaskDetail = {
      ...raw,
      summary,
      subtasks,
      feature_comparisons: raw.feature_comparisons || raw.feature_contrasts || summary.feature_comparisons || [],
      representative_sessions: raw.representative_sessions || [],
      instant_review: raw.cached_review || raw.instant_review || null
    };
  } catch (e) {
    // A board card with no session in the window has no 成绩单; its board sections still show.
    if (!opts.silent && !(boardOn() && boardTask(taskId))) showToast(e.message);
    state.activeTaskDetail = null;
  } finally {
    state.taskDetailLoading = false;
    if (!opts.silent) {
      renderBreadcrumb();
      renderTasksView();
    }
  }
}

// The AI every analysis uses (整理, 复盘, the farm's judge): 设置 › AI 订阅's pick while it is available.
function selectedProvider() {
  return pickProvider(state.providers, state.aiProvider);
}

// AI 整理 doesn't show which AI it runs, so its tip names it.
function syncAiTip() {
  const b = byId("btn-ai-organize");
  if (!b || !state.providers.length) return;
  const kind = selectedProvider();
  b.dataset.tip = kind === "offline_heuristic" ? "按离线规则把近 30 天的会话归进各件事" : `让 ${providerBadgeLabel(kind)} 读近 30 天的会话，归进各件事`;
}

// ============================================================================
// 设置: AI 订阅 · 桌宠 · 本机 Agent · 关于
// ============================================================================

function openSettings(pane = state.settingsPane) {
  state.settingsPane = pane;
  openModalEl(byId("settings-modal"));
  renderSettings();
}

function closeSettings() {
  closeModalEl(byId("settings-modal"));
}

function renderSettings() {
  const modal = byId("settings-modal");
  if (!modal || modal.hidden) return;
  modal.querySelectorAll("[data-set-pane]").forEach((b) => b.setAttribute("aria-current", String(b.dataset.setPane === state.settingsPane)));
  const pane = { ai: settingsAiHtml, mascot: settingsMascotHtml, agents: settingsAgentsHtml, about: settingsAboutHtml }[state.settingsPane] || settingsAiHtml;
  byId("set-pane").innerHTML = pane();
}

const setHead = (title, sub) => `<header class="set-h"><h3>${title}</h3>${sub ? `<p>${sub}</p>` : ""}</header>`;

// One row per AI the server reports: pick it (saved at once), 试一下 it, and see whether it is there at all.
function settingsAiHtml() {
  const using = selectedProvider();
  const savedGone = state.aiProvider && state.aiProvider !== using;
  const note = !state.providers.length
    ? "还没读到本机有哪些 AI，点下面的「重新检测」。"
    : savedGone
      ? `你选的 ${providerBadgeLabel(state.aiProvider)} 现在用不了，先用着 ${providerBadgeLabel(using)}。`
      : !state.aiProvider
        ? `还没选过，先用着 ${providerBadgeLabel(using)}。点一个就记住。`
        : "";
  const status = (p) => {
    if (p.src.group === "sub") return `${p.src.label} · ${p.available ? "已装在本机" : "本机没装"}`;
    if (p.src.group === "key") return p.available ? `Key 已设好 · ${p.detail || ""}` : `还没设 ${p.src.env || "API Key"}`;
    if (p.kind === "offline_heuristic") return "只按规则粗分，不调用 AI、不花额度";
    return p.detail || "";
  };
  const testLine = (t) =>
    !t || t.busy ? "" : t.ok ? `<p class="ai-test ok">能用，${fmt1(t.ms / 1000)} 秒回了「${esc(t.reply)}」</p>` : `<p class="ai-test bad">没成功：${esc(t.error)}</p>`;
  const row = (p) => {
    const t = state.aiTests[p.kind];
    const on = p.kind === using;
    const testable = p.available && p.kind !== "offline_heuristic";
    return `
      <div class="ai-row${on ? " is-on" : ""}${p.available ? "" : " is-off"}">
        <label class="ai-pick">
          <input type="radio" name="ai-provider" value="${esc(p.kind)}" data-ai-pick="1"${on ? " checked" : ""}${p.available ? "" : " disabled"}>
          <span class="ai-txt"><strong>${esc(p.name)}</strong>${on ? '<em class="ai-using">正在用</em>' : ""}<small>${esc(status(p))}</small></span>
        </label>
        ${testable ? `<button type="button" class="btn btn-secondary btn-xs" data-ai-test="${esc(p.kind)}"${t?.busy ? " disabled" : ""} data-tip="发一句很短的话给它，看它能不能回。CLI 要先启动，可能要等半分钟，会用掉一点额度">${t?.busy ? "在试…" : "试一下"}</button>` : ""}
        ${testLine(t)}
      </div>`;
  };
  return `
    ${setHead("AI 订阅", "整理任务、写复盘、判断收成，都用这里选的一个。只在你点了才会用，花的是它自己的额度。")}
    ${note ? `<p class="set-note">${esc(note)}</p>` : ""}
    ${aiSourceGroups(state.providers)
      .map((g) => {
        // A Key comes only from the environment, which an app opened from the Dock or Finder doesn't share with
        // the terminal: with none found, one line says so instead of three rows that can't be picked.
        const noKeys = g.key === "key" && !g.rows.some((p) => p.available);
        const body = noKeys
          ? `<p class="ai-keys-off" data-tip="${esc(g.rows.map((p) => p.src.env).filter(Boolean).join(" / "))}">没读到 API Key。只在终端里设的 Key，从程序坞或访达打开 Trace Valley 时读不到。</p>`
          : g.rows.map(row).join("");
        return `<section class="ai-group"><h4>${esc(g.title)}</h4>${body}</section>`;
      })
      .join("")}
    <footer class="set-foot"><button type="button" class="btn btn-secondary btn-sm" data-ai-redetect="1">重新检测</button><span>装好或登录了新的 CLI 之后点一下</span></footer>`;
}

async function saveAiProvider(kind) {
  try {
    const res = await apiPost("/api/settings", { ai_provider: kind });
    state.aiProvider = res.ai_provider || kind;
  } catch (e) {
    showToast("没存上：" + e.message);
  }
  syncAiTip();
  renderSettings();
}

async function testAiProvider(kind) {
  state.aiTests[kind] = { busy: true };
  renderSettings();
  try {
    const r = await apiPost("/api/providers/test", { provider: kind });
    const err = String(r.error || "").split("\n")[0].slice(0, 120);
    state.aiTests[kind] = { ok: !!r.ok, reply: String(r.reply || "").slice(0, 20), error: err, ms: Number(r.elapsed_ms || 0) };
  } catch (e) {
    state.aiTests[kind] = { ok: false, error: e.message, ms: 0 };
  }
  renderSettings();
}

async function redetectProviders() {
  try {
    state.providers = (await apiGet("/api/providers")).providers || [];
  } catch (e) {
    showToast("没检测成：" + e.message);
  }
  syncAiTip();
  renderSettings();
}

function setReturnIdleMinutes(mins) {
  const clean = [0, 5, 10, 15].includes(Number(mins)) ? Number(mins) : 10;
  state.returnIdleMin = clean;
  try {
    localStorage.setItem("tv_return_idle_min", String(clean));
  } catch { /* ignore */ }
  postDesktopBridge("setReturnIdleMinutes", { minutes: clean });
  renderCatchupUI();
  renderSettings();
  showToast(clean > 0 ? `离开电脑满 ${clean} 分钟回来后，首页将自动整理接续建议` : "已关闭离开自动弹出，仍可随时在首页手动整理");
}

function settingsMascotHtml() {
  const cards = Object.values(MASCOTS)
    .map((m) => {
      const on = state.mascot === m.id;
      return `<button type="button" class="set-mascot${on ? " is-on" : ""}" data-pick-mascot="${m.id}" aria-pressed="${on}">
        <span class="set-mascot-sprite">${m.svg}</span><strong>${esc(m.name)}</strong><small>${esc(m.sub)}</small></button>`;
    })
    .join("");
  const hint = window.__TV_NATIVE_MAC
    ? "按 ⌘W 收起主窗口。单击桌宠查看各个会话的进度，双击回到农场。需要你输入或完成时，桌宠会提醒你。"
    : "点左上角的红点收起窗口，再点桌宠回来。";
  const idleOpts = [
    [5, "5 分钟"],
    [10, "10 分钟（默认）"],
    [15, "15 分钟"],
    [0, "关闭自动弹出"]
  ]
    .map(([v, label]) => `<button type="button" class="fm-idle-opt${state.returnIdleMin === v ? " is-on" : ""}" data-set-return-idle="${v}" aria-pressed="${state.returnIdleMin === v}">${label}</button>`)
    .join("");
  return `${setHead("桌宠", hint)}<div class="set-mascots">${cards}</div>
    <div class="set-idle-box">
      <div class="set-idle-head"><strong>离开回来自动整理「接着刚才干」</strong><span>检测整机键鼠无操作时长，回来时在首页帮你快速接上进度</span></div>
      <div class="fm-idle-seg" role="group" aria-label="离开自动整理时长">${idleOpts}</div>
    </div>`;
}

// The agents whose logs are on this Mac, with how many sessions each (the same list 引导 shows).
function detectedAgents() {
  const d = state.todayData?.detected_agents;
  return d?.length
    ? d.map((a) => (Array.isArray(a) ? a : [a.agent_id || a.label || a.name, a.sessions ?? a.session_count ?? a.count ?? 0]))
    : state.overview?.agent_counts || [];
}

function settingsAgentsHtml() {
  const rows = detectedAgents()
    .map(([id, n]) => `<li><strong>${esc(AGENT_NAME[id] || id)}</strong><span class="tnum">${esc(String(n))} 个会话</span></li>`)
    .join("");
  return `
    ${setHead("本机 Agent", "这些 Agent 的对话记录在这台 Mac 上。Trace Valley 每 30 分钟读一次新的，只读不改。")}
    ${rows ? `<ul class="set-agents">${rows}</ul>` : '<p class="set-note">还没读到任何 Agent 的对话。</p>'}
    <footer class="set-foot"><button type="button" class="btn btn-secondary btn-sm" data-action="sync"${state.busy ? " disabled" : ""}>${state.busy ? "在读…" : "现在就读一次"}</button><span>也可以按 ⌘R</span></footer>`;
}

function settingsAboutHtml() {
  const ov = state.overview || {};
  return `
    ${setHead("关于", "")}
    <dl class="set-about">
      <dt>数据</dt><dd>都在这台 Mac 上，不上传 · ${esc(fmtBytes(ov.db_size_bytes || 0))}</dd>
      <dt>会话</dt><dd class="tnum">${Number(ov.total_sessions || 0).toLocaleString("en-US")} 个</dd>
      <dt>AI</dt><dd>只在你点了 AI 整理、复盘或走进地里时才调用，用的是 AI 订阅里选的那个</dd>
    </dl>
    <footer class="set-foot"><button type="button" class="btn btn-secondary btn-sm" data-ob-step="1">再看一遍引导</button></footer>`;
}

// ============================================================================
// AI 整理 window: what it will do and with which AI, then progress and the result in the same place
// ============================================================================

function openOrganizeModal() {
  if (!state.organizingTasks) state.organize = { phase: "idle", msg: "", count: 0 };
  openModalEl(byId("organize-modal"));
  renderOrganizeModal();
}

function closeOrganizeModal() {
  closeModalEl(byId("organize-modal"));
  syncOrganizeChrome(); // a run that goes on shows in the bar under the top bar
}

function renderOrganizeModal() {
  const m = byId("organize-modal");
  if (!m || m.hidden) return;
  const o = state.organize;
  const kind = selectedProvider();
  const who = providerBadgeLabel(kind);
  const offline = kind === "offline_heuristic";
  const j = state.organizingTasks && state.liveJob?.kind === "organize" ? state.liveJob : null;
  let body;
  let foot;
  if (j) {
    const steps = ["读近 30 天的会话", offline ? "按规则归进各件事" : `${j.providerLabel} 归进各件事、写现状`, "写进任务"];
    body = `
      <ol class="org-steps">${steps.map((s, i) => `<li class="${i < j.stepIdx ? "done" : i === j.stepIdx ? "now" : ""}">${esc(s)}</li>`).join("")}</ol>
      <p class="org-now"><span>${esc(j.stageLabel)}</span><span class="mono" id="org-clock">${((j.elapsedMs || 0) / 1000).toFixed(1)}s</span></p>`;
    foot = `<button type="button" class="btn btn-secondary btn-sm" data-org="stop">停下</button><button type="button" class="btn btn-primary btn-sm" data-org="close">放到后台</button>`;
  } else if (o.phase === "done") {
    body = `<p class="org-result">整理好了，一共 <b class="tnum">${o.count}</b> 件事</p><p class="org-sub">用的是 ${esc(o.who)}。每件事现在到哪了，在任务页看。</p>`;
    foot = `<button type="button" class="btn btn-secondary btn-sm" data-org="close">好</button><button type="button" class="btn btn-primary btn-sm" data-org="tasks">去任务页看</button>`;
  } else if (o.phase === "error") {
    body = `<p class="org-result">这次没整理成</p><p class="org-sub">${esc(o.msg)}</p>`;
    foot = `<button type="button" class="btn btn-secondary btn-sm" data-org="settings">换个 AI</button><button type="button" class="btn btn-primary btn-sm" data-org="start">再试一次</button>`;
  } else {
    const last = state.aiCardsUpdatedAt
      ? `上次整理是 ${fmtRelativeMins(state.aiCardsUpdatedAt)}${state.aiCardsProvider ? `，用的 ${providerBadgeLabel(state.aiCardsProvider)}` : ""}，整理出 ${state.aiCardsCount} 件事。`
      : "还没整理过。";
    body = `
      <p class="org-lead">${offline ? "按离线规则把" : "让 AI 读"}近 30 天的会话（含今天），归进各件事，写好每件事现在到哪了。</p>
      <div class="org-who">
        <span class="org-ai"><b>${esc(AI_SOURCES[kind]?.name || who)}</b><small>${esc(who)}</small></span>
        <button type="button" class="ghost-link-btn" data-org="settings">换一个</button>
      </div>
      <p class="org-sub">${offline ? "不调用 AI，不花额度。" : "会用掉它一点额度。整理时可以关掉这个窗口，好了会告诉你。"}</p>
      <p class="org-sub">${esc(last)}</p>`;
    foot = `<button type="button" class="btn btn-secondary btn-sm" data-org="close">取消</button><button type="button" class="btn btn-primary btn-sm" data-org="start">开始整理</button>`;
  }
  byId("org-card").innerHTML = `
    <div class="org-head">
      <h2 id="org-title">AI 整理</h2>
      <button type="button" class="set-close" data-org="close" aria-label="关闭"><svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg></button>
    </div>
    <div class="org-body">${body}</div>
    <div class="org-foot">${foot}</div>`;
}

function organizeModalAction(act) {
  if (act === "start") {
    state.organize = { phase: "run", msg: "", count: 0 };
    triggerOrganizeTasksStream();
  } else if (act === "stop") {
    cancelLiveJob();
    closeOrganizeModal();
  } else if (act === "close") {
    closeOrganizeModal();
  } else if (act === "tasks") {
    closeOrganizeModal();
    switchView("tasks");
  } else if (act === "settings") {
    closeOrganizeModal();
    openSettings("ai");
  }
}

function showLiveStreamBar(stageText, hintText = "", elapsedMs = 0) {
  const bar = byId("live-stream-bar");
  if (!bar) return;
  bar.hidden = false;
  byId("live-stream-stage").textContent = stageText;
  byId("live-stream-hint").textContent = hintText;
  byId("live-stream-clock").textContent = `${(elapsedMs / 1000).toFixed(1)}s`;
}

function hideLiveStreamBar() {
  const bar = byId("live-stream-bar");
  if (bar) bar.hidden = true;
}

// ============================================================================
// Outcome-Driven Farmer Card & Chrome Counters (NO Click-Farming XP!)
// ============================================================================

function computeMemoryStages() {
  const mo = state.memoryOverview;
  const f = mo?.funnel || mo?.counts;
  const ws = mo?.week_stats || state.todayData?.weekly_harvest;
  const cards = state.playbooks || [];
  const candidate = f?.candidate ?? cards.filter((p) => p.card.status === "candidate").length;
  const confirmed = f?.confirmed ?? cards.filter((p) => p.card.status === "confirmed").length;
  const shadow = f?.deployed_shadow ?? f?.shadow ?? 0;
  const active = f?.deployed_active ?? f?.active ?? 0;
  const proven = f?.proven ?? cards.filter((p) => p.card.status === "proven").length;
  const retired = f?.retired ?? cards.filter((p) => p.card.status === "archived" || p.card.status === "retired").length;
  const weekHits = ws?.hits_7d ?? ws?.hits ?? 0;
  const weekSaves = ws?.saved_7d ?? ws?.saves ?? 0;
  const weekFalsePos = ws?.false_triggers_7d ?? ws?.false_positives ?? 0;
  return { candidate, confirmed, shadow, active, proven, retired, weekHits, weekSaves, weekFalsePos };
}

function renderFarmerCard() {
  const box = byId("farmer-card");
  if (!box) return;
  const st = computeMemoryStages();
  const wh = state.todayData?.weekly_harvest;
  const outcomeXp = wh?.outcome_xp != null
    ? Number(wh.outcome_xp)
    : st.proven * 100 + st.weekSaves * 40 + Math.min(5, getDailyReviewCount()) * 10;
  const level = Math.max(1, Math.floor(outcomeXp / 200) + 1);
  const intoLevel = outcomeXp % 200;
  const pct = Math.min(100, Math.round((intoLevel / 200) * 100));
  const rank =
    level >= 10 ? "金星大农主" : level >= 6 ? "丰收农场主" : level >= 3 ? "熟练耕作者" : "见习牧场主";

  const todoTasks =
    state.todayData?.pending_review_count ??
    state.tasks.filter((t) => t.failed_count > 0 || t.recovered_count > 0).slice(0, 5).length;
  const totalBadge = st.candidate + (st.candidate === 0 ? Math.min(3, todoTasks) : 0);
  postDesktopBridge("setBadge", { count: totalBadge });

  // One line: who you are and how far to the next level; the numbers behind it are in the tip. What waits for you
  // is on the 任务 / 记忆 badges below, so the card carries no counts of its own.
  const mascotObj = MASCOTS[state.mascot] || MASCOTS.farmer;
  box.dataset.tip = `经验 ${outcomeXp}，离 Lv.${level + 1} 还差 ${200 - intoLevel}。记忆被验证管用、每天复盘，都会长经验。`;
  box.innerHTML = `
    <button type="button" class="farmer-avatar" id="btn-pick-mascot" aria-label="换桌宠形象" data-tip="换桌宠形象（现在是${esc(mascotObj.name)}）">${mascotObj.svg}</button>
    <span class="farmer-name">${rank}</span>
    <span class="farmer-lv mono">Lv.${level}</span>
    <span class="xp-bar-track" aria-hidden="true"><span class="xp-bar-fill" style="width:${Math.max(6, pct)}%"></span></span>`;
}

function updateChromeCounters() {
  const ov = state.overview;
  const st = computeMemoryStages();
  const taskBadge = byId("nav-task-count");
  if (taskBadge) {
    const asks = boardOn() ? boardDeckItems().length : 0; // the rail shows the number; the words live in the tip
    taskBadge.textContent = String(asks || state.tasks.length);
    taskBadge.classList.toggle("is-ask", asks > 0);
    // The tip sits on the nav button, not the badge: the tip handlers look from the target upward, so keyboard focus finds it.
    taskBadge.closest("button").dataset.tip = asks ? `${asks} 件事等你点头` : `一共 ${state.tasks.length} 件事`;
  }
  const qBadge = byId("nav-queue-count");
  if (qBadge) {
    qBadge.textContent = String(st.candidate);
    qBadge.hidden = st.candidate === 0;
    const memBtn = qBadge.closest("button");
    if (st.candidate) memBtn.dataset.tip = `${st.candidate} 条新建议等你确认`;
    else delete memBtn.dataset.tip;
  }
  if (ov) byId("rail-db-size").textContent = fmtBytes(ov.db_size_bytes);
  renderFarmerCard();
  renderBreadcrumb();
}

// ============================================================================
// Breadcrumb & 3-Entry Navigation
// ============================================================================

function renderBreadcrumb() {
  const nav = byId("topbar-breadcrumb");
  if (!nav) return;
  const items = [];
  // Every crumb but the last is a level above you; the last link is also where Esc goes (navUp).
  const pushLink = (label, action, tip = "") => {
    items.push(`<button type="button" class="crumb-btn" data-crumb="${esc(action)}"${tip ? ` data-tip="${esc(tip)}"` : ""}>${esc(label)}</button>`);
  };
  const pushCurrent = (label) => {
    items.push(`<span class="crumb-current" title="${esc(label)}">${esc(label)}</span>`);
  };

  if (state.view === "today") {
    const f = state.farm;
    const field = f.view === "one" && f.list.find((p) => p.key === f.focus);
    if (state.todayContrastOpen) {
      pushLink("农场", "today-root", "回到农场（Esc）");
      pushCurrent("轨迹对照复盘");
    } else if (field && FW.mode === "fp") {
      pushLink("农场", "farm-all", "回到总览");
      pushLink(field.name, "farm-one", "回到这块地（Esc）");
      pushCurrent("第一视角");
    } else if (field) {
      pushLink("农场", "farm-all", "回到总览（Esc）");
      pushCurrent(field.name);
    } else {
      pushCurrent("农场");
    }
  } else if (state.view === "tasks") {
    pushLink("任务", "tasks-root", "回到任务页的开头");
    const taskName = state.activeTaskDetail?.summary?.task_name || boardTask()?.title;
    if (taskName && state.tasksRightTab === "review") {
      pushLink(taskName, "tasks-detail", "回到任务看板（Esc）");
      pushCurrent("复盘沉淀");
    } else if (taskName) {
      pushCurrent(taskName);
    } else {
      pushCurrent(state.tasksWindowDays > 0 ? `最近 ${state.tasksWindowDays} 天` : "全部时间");
    }
  } else if (state.view === "memory") {
    const tab = { pending: "待确认", archived: "已归档" }[state.memoryDeckFilter];
    if (tab) {
      pushLink("记忆", "memory", "回到已生效（Esc）");
      pushCurrent(tab);
    } else {
      pushCurrent("记忆");
    }
  } else if (state.view === "community") {
    pushLink("社区", "community");
    const matched = computeMatchedPlanets();
    const active = matched.find((p) => p.id === state.selectedPlanetId) || matched[0];
    pushCurrent(active ? `${active.name} · 待上线` : "Trace 星球 · 待上线");
  }

  nav.innerHTML = items.join(`<span class="crumb-sep" aria-hidden="true">›</span>`);
}

// Going up a level. The breadcrumb's links, Esc (navUp) and the sidebar item of the section you're in all come here.
function crumbGo(act) {
  if (act === "today-root") {
    state.todayContrastOpen = false;
    renderBreadcrumb();
    renderTodayView();
  } else if (act === "farm-all" || act === "farm-one") {
    farmGoUp(act === "farm-all" ? "all" : "one");
  } else if (act === "tasks-root") {
    // The 任务 page as it first opens: the first task's board, the list at its top.
    const id = defaultTaskId();
    state.tasksRightTab = "detail";
    if (id) openTaskDetail(id);
    else renderTasksView();
    const list = document.querySelector("#view-tasks .hm-plot-list");
    if (list) list.scrollTop = 0;
    renderBreadcrumb();
  } else if (act === "tasks-detail") {
    state.tasksRightTab = "detail";
    switchView("tasks");
  } else if (act === "memory") {
    state.memoryDeckFilter = "active";
    switchView("memory");
  } else if (act === "community") {
    state.selectedPlanetId = "";
    switchView("community");
  }
}

// Esc once no layer (modal, drawer) is open: one level up, to the breadcrumb's last link.
function navUp() {
  if (state.view === "today") {
    if (state.todayContrastOpen) crumbGo("today-root");
    else farmEscape();
  } else if (state.view === "tasks" && state.tasksRightTab === "review") crumbGo("tasks-detail");
  else if (state.view === "memory" && state.memoryDeckFilter !== "active") crumbGo("memory");
}

function switchView(view) {
  if (!["today", "tasks", "memory", "community"].includes(view)) return;
  const changed = state.view !== view;
  if (changed && state.farm.deck) { // leaving mid-harvest closes the deck; 接着收 picks up the rest
    clearTimeout(state.farm.deck.timer);
    state.farm.deck = null;
  }
  if (changed && state.board.deck) boardCloseDeck();
  state.view = view;
  document.querySelectorAll(".nav-item[data-view]").forEach((btn) => {
    btn.setAttribute("aria-current", btn.dataset.view === view ? "page" : "false");
  });
  ["today", "tasks", "memory", "community"].forEach((v) => {
    const el = byId(`view-${v}`);
    if (!el) return;
    el.hidden = v !== view;
    if (v === view && changed) {
      el.classList.remove("is-entering");
      void el.offsetWidth;
      el.classList.add("is-entering");
    }
  });
  document.querySelector(".topbar")?.classList.remove("is-scrolled");
  byId("rail").classList.remove("open");
  renderBreadcrumb();

  if (view === "tasks" && state.tasksStale) {
    // Verdicts written on the farm change the task page's counts: reload before showing it.
    state.tasksStale = false;
    renderActiveView();
    Promise.all([loadTasksList(), loadBoard()])
      .then(() => {
        updateChromeCounters();
        if (state.view === "tasks") renderTasksView();
      })
      .catch((e) => showToast("刷新任务失败：" + e.message));
  } else if (view === "tasks" && state.tasks.length > 0 && !state.activeTaskDetail && !boardTask()) {
    openTaskDetail(defaultTaskId()).catch(() => {});
  } else {
    renderActiveView();
  }
  if (view === "today" && changed) {
    // Verdicts written on the task page show on the farm too.
    loadFarm().then(() => {
      if (state.view === "today" && !state.farm.deck && !state.todayContrastOpen) renderTodayView();
    });
  }
}

function renderActiveView() {
  if (state.view === "today") renderTodayView();
  else if (state.view === "tasks") renderTasksView();
  else if (state.view === "memory") renderMemoryView();
  else if (state.view === "community") renderCommunityView();
}

// ============================================================================
// View 1: 农场 (the home) — a field per task or folder, a plant per session; and the contrast review
// ============================================================================

// The Agents the server reads. Each has its logo in style.css (.ag-logo.ag-<id>); the name is its tip.
const AGENT_NAME = {
  "claude-code": "Claude Code",
  antigravity: "Antigravity",
  codex: "Codex",
  cursor: "Cursor",
  grok: "Grok",
  opencode: "OpenCode"
};

const AGENT_DOT_COLOR = {
  "claude-code": "#B86B22",
  antigravity: "#2B6D87",
  codex: "#6B5B4A"
};

// Which Agent ran a session: its logo, named in the tip (the user, 12-12: CC / AG letters were hard to read).
// An Agent without a logo yet shows its name.
function agentBadgeHtml(agentId) {
  const name = AGENT_NAME[agentId];
  return name
    ? `<span class="ag-logo ag-${agentId}" role="img" aria-label="${esc(name)}" data-tip="${esc(name)}"></span>`
    : `<span class="ov-ag-badge">${esc(agentId || "Agent")}</span>`;
}

function renderStardewLoadingScene({
  stageLabel,
  elapsedMs = 0,
  steps = ["收集近期轨迹", "AI 按目标梳理", "生成总览与体检"],
  activeStepIdx = 0,
  showCancel = true,
  clockId = "tv-live-job-clock"
}) {
  const mascot = MASCOTS[state.mascot] || MASCOTS.farmer;
  const pct = activeStepIdx <= 0 ? 28 : activeStepIdx === 1 ? 66 : 92;
  const plotsHtml = steps
    .map((lbl, idx) => {
      const cls = idx < activeStepIdx ? "is-done" : idx === activeStepIdx ? "is-active" : "is-waiting";
      const sprite = idx < activeStepIdx ? SPRITES.goldStar : idx === activeStepIdx ? SPRITES.crop : SPRITES.sprout;
      const drops =
        idx === activeStepIdx
          ? `<div class="sdv-water-drops" aria-hidden="true"><span class="sdv-water-drop"></span><span class="sdv-water-drop"></span></div>`
          : "";
      return `<div class="sdv-load-plot ${cls}" title="${esc(lbl)}">${drops}<span class="sdv-load-plot-crop">${sprite}</span></div>`;
    })
    .join("");
  const pillsHtml = steps
    .map((lbl, idx) => {
      const cls = idx < activeStepIdx ? "is-done" : idx === activeStepIdx ? "is-active" : "";
      const mark = idx < activeStepIdx ? "✓" : `${idx + 1}.`;
      return `<span class="sdv-step-pill ${cls}"><span class="mono">${mark}</span>${esc(lbl)}</span>`;
    })
    .join("");

  return `
    <div class="sdv-load-card" role="status" aria-live="polite">
      <div class="sdv-load-scene">
        <div class="sdv-load-mascot">${mascot.svg}</div>
        <div class="sdv-load-plots">${plotsHtml}</div>
      </div>
      <div class="sdv-load-body">
        <div class="sdv-load-head">
          <div class="sdv-load-title">
            <span class="ov-pulse" aria-hidden="true"></span>
            <span>${esc(stageLabel || "正在整理牧场收获…")}</span>
          </div>
          <div class="sdv-load-clock-wrap">
            <span class="sdv-load-clock mono" id="${esc(clockId)}">${((elapsedMs || 0) / 1000).toFixed(1)}s</span>
            ${showCancel ? `<button type="button" class="ghost-link-btn" id="btn-cancel-live-job">取消</button>` : ""}
          </div>
        </div>
        <div class="sdv-progress-track"><div class="sdv-progress-fill" style="width:${pct}%"></div></div>
        <div class="sdv-load-steps">${pillsHtml}</div>
      </div>
    </div>`;
}

function renderStardewMiniLoading(title, sub = "") {
  const mascot = MASCOTS[state.mascot] || MASCOTS.farmer;
  return `
    <div class="sdv-load-mini" role="status" aria-live="polite">
      <span class="sdv-sprout-bob">${mascot.svg}</span>
      <div class="sdv-load-mini-title">${esc(title)}</div>
      ${sub ? `<div class="sdv-load-mini-sub">${esc(sub)}</div>` : ""}
    </div>`;
}

function renderOrganizeLoadingPanel(job) {
  return renderStardewLoadingScene({
    stageLabel: job.stageLabel || "正在读取近期交互并归组任务…",
    elapsedMs: job.elapsedMs || 0,
    steps: ["读取近期会话", `${job.providerLabel || "AI"} 按目标归组`, "生成任务卡与体检"],
    activeStepIdx: job.stepIdx || 0,
    showCancel: true,
    clockId: "tv-live-job-clock"
  });
}

// Session rhythm strip ("坎坷 vs 较顺"): one bar per time bin; 纠偏 / 打断 stand tallest, then what you typed, then Agent work.
function renderSessionStripSvg(sess, opts = {}) {
  const mapped = mapStripBins(sess?.strip);
  if (!mapped.length) return "";
  const n = mapped.length;
  if (!opts.compact) {
    // Bars stretch with the column (one unit per bin); the numbered pins are HTML, so they stay readable at any width.
    const bars = mapped
      .map((b, i) => {
        const h = b.isIdle ? 2 : b.height;
        const op = b.opacity < 1 ? ` fill-opacity="${b.opacity}"` : "";
        return `<g data-tip="${esc(b.tip)}"><rect x="${i}" y="0" width="1" height="40" fill="transparent"/><rect x="${i + 0.14}" y="${40 - h}" width="0.72" height="${h}" fill="${b.fill}"${op}/></g>`;
      })
      .join("");
    const rowEnd = [-99, -99]; // two rows of pins; a pin that finds both rows taken here moves right of the crowd
    const pins = (sess.pins || [])
      .map((p, idx) => {
        let bin = Math.min(n - 4, Math.max(3, Number(p.bin || 0))); // keep a pin's full circle inside the strip
        const row = rowEnd[0] <= bin - 7 ? 0 : rowEnd[1] <= bin - 7 ? 1 : rowEnd[0] <= rowEnd[1] ? 0 : 1;
        bin = Math.max(bin, rowEnd[row] + 7);
        rowEnd[row] = bin;
        const ev = p.event_id ? ` data-open-event="${esc(p.event_id)}"` : "";
        const tip = `第 ${Number(p.msg_index)} 句 · ${p.label}`;
        return `<button type="button" class="cx-tick${row ? " is-low" : ""}" style="left:clamp(9px, ${(((Math.min(bin, n - 1) + 0.5) / n) * 100).toFixed(2)}%, calc(100% - 9px))" data-open-session="${esc(sess.session_id)}"${ev} data-tip="${esc(tip)}">${idx + 1}</button>`;
      })
      .join("");
    return `<div class="cx-strip">${pins}<svg class="ov-strip" viewBox="0 0 ${n} 40" preserveAspectRatio="none" role="img" aria-label="会话节奏条">${bars}</svg></div>`;
  }
  const cellW = 3.2;
  const h = 44;
  const base = 40;
  const W = Math.max(120, Math.round(n * cellW));
  let svg = `<svg class="ov-strip is-compact" viewBox="0 0 ${W} ${h}" role="img" aria-label="会话节奏条">`;
  svg += `<line x1="0" x2="${W}" y1="${base + 0.5}" y2="${base + 0.5}" stroke="var(--border-soft)" stroke-width="1"/>`;
  mapped.forEach((b, i) => {
    const X = i * cellW;
    svg += `<g data-tip="${esc(b.tip)}"><rect x="${X.toFixed(1)}" y="0" width="${cellW}" height="${h}" fill="transparent"/>`;
    if (!b.isIdle) {
      const barH = Math.max(3, Math.round(b.height * 0.56));
      const extra = b.opacity < 1 ? ` fill-opacity="${b.opacity}" stroke="${b.fill}" stroke-width="0.8"` : "";
      svg += `<rect x="${(X + 0.4).toFixed(1)}" y="${base - barH}" width="${(cellW - 0.8).toFixed(1)}" height="${barH}" rx="1.4" fill="${b.fill}"${extra}/>`;
    } else {
      svg += `<rect x="${(X + 0.8).toFixed(1)}" y="${base - 2}" width="${(cellW - 1.6).toFixed(1)}" height="2" fill="var(--idle)"/>`;
    }
    svg += "</g>";
  });
  return svg + "</svg>";
}

// "坎坷 vs 较顺": one measured table, then each session's rhythm and the lines where it turned.
// The block sizes off its own width (container query), so Today, the task pane and a narrow column share one layout.
function renderContrastReviewHtml(pair, opts = {}) {
  if (!pair || !pair.bad || !pair.good) return "";
  const b = pair.bad;
  const g = pair.good;
  const num = (v) => Number(v || 0).toLocaleString("en-US");
  const sub = (label, v) => (Number(v) ? `<small>${label} ${num(v)}</small>` : "");
  const rows = [
    ["你说的", `${num(b.human_msgs)} 句${sub("插话", b.queued_msgs)}`, `${num(g.human_msgs)} 句${sub("插话", g.queued_msgs)}`],
    ["纠偏", num(b.corr_count), num(g.corr_count)],
    ["打断（Esc）", num(b.intr_count), num(g.intr_count)],
    ["工具调用", `${num(b.tool_calls)}${sub("报错", b.tool_errors)}`, `${num(g.tool_calls)}${sub("报错", g.tool_errors)}`],
    ["前后跨度", esc(fmtSpan(b.span_hours)), esc(fmtSpan(g.span_hours))]
  ]
    // Head to head: the label sits in the middle, so each side's number is close to the other and above its own track.
    .map(([k, x, y]) => `<tr><td class="l">${x}</td><th scope="row">${k}</th><td>${y}</td></tr>`)
    .join("");

  const analysis = pair.analysis && pair.analysis.status === "ready" ? pair.analysis : null;
  const aiRows = (Array.isArray(analysis?.rows) ? analysis.rows : [])
    .map((r) => `<tr><td class="l">${esc(r.bad_text)}</td><th scope="row">${esc(r.dimension)}</th><td>${esc(r.good_text)}</td></tr>`)
    .join("");
  const lessons = (Array.isArray(analysis?.lessons) ? analysis.lessons : [])
    .map(
      (l) => `
        <li><div>
          <b>${esc(l.title)}</b>
          <p>${esc(l.detail)}</p>
          ${
            l.linked_card_title
              ? `<span class="ov-linkmem">已在记忆库：${esc(l.linked_card_title)}（${l.linked_card_status === "candidate" ? "候选" : l.linked_card_status === "proven" ? "金星已证实" : "已采纳"}）</span>`
              : ""
          }
        </div></li>`
    )
    .join("");

  const track = (x) => {
    const moments = (x.pins || [])
      .map(
        (p, idx) => `
          <li><button type="button" class="cx-mo" data-open-session="${esc(x.session_id)}"${p.event_id ? ` data-open-event="${esc(p.event_id)}"` : ""} title="打开原对话的这一句">
            <span class="cx-pin">${idx + 1}</span>
            <span class="cx-mtxt"><span class="cx-mtag">第 ${Number(p.msg_index)} 句${p.moment_kind === "interrupt" ? "后" : ""}${p.is_queued && !String(p.label || "").includes("插话") ? " · 插话" : ""} · ${esc(p.label)}</span><q>${esc(p.quote)}</q></span>
          </button></li>`
      )
      .join("");
    // The opening line is moment 1 already; repeat it as a title only when the server found no opening moment.
    const opener = (x.pins || []).some((p) => p.moment_kind === "first") ? "" : `<p class="cx-open" title="${esc(x.title)}">「${esc(x.title)}」</p>`;
    return `
      <section class="cx-sess">
        <div class="cx-sess-top">
          <span class="ov-q ${esc(x.quality_class)}">${esc(x.quality_label)}</span>
          ${agentBadgeHtml(x.agent_id)}
          <span class="cx-when mono">${esc(x.start_label)} → ${esc(x.end_label)}</span>
          <button type="button" class="ov-go" data-open-session="${esc(x.session_id)}">看原对话 →</button>
        </div>
        ${opener}
        ${x.display_dir ? `<div class="cx-dir mono" title="${esc(x.display_dir)}">${esc(x.display_dir)}</div>` : ""}
        ${renderSessionStripSvg(x)}
        ${moments ? `<ol class="cx-moments">${moments}</ol>` : ""}
      </section>`;
  };

  const legend = [
    ["var(--you)", 1, "你打字"],
    ["var(--you)", 0.45, "插话"],
    ["var(--corr)", 1, "纠偏"],
    ["var(--intr)", 1, "打断（Esc）"],
    ["var(--warn)", 0.72, "工具报错"],
    ["var(--act)", 1, "Agent 在干活"]
  ]
    .map(([c, op, lbl]) => `<span><span class="ov-sw" style="background:${c};opacity:${op}"></span>${lbl}</span>`)
    .join("");

  return `
    <div class="ov-contrast-wrap">
      ${opts.showBack ? `<button type="button" class="ov-go cx-back" data-close-today-contrast="1">← 回到农场</button>` : ""}
      <div class="cx-head">
        <h2>${esc(pair.headline || "一条坎坷，一条较顺：差在哪里？")}</h2>
        <span class="cx-src"><span class="ov-chip is-real">实测</span><span class="ov-chip is-rough">纠偏是关键词粗估</span></span>
      </div>
      ${pair.subtitle ? `<p class="cx-sub">${esc(pair.subtitle)}</p>` : ""}
      <table class="cx-tbl">
        <thead><tr><th class="l"><span class="ov-q ${esc(b.quality_class)}">${esc(b.quality_label)}</span></th><th></th><th><span class="ov-q ${esc(g.quality_class)}">${esc(g.quality_label)}</span></th></tr></thead>
        <tbody>${rows}</tbody>
        ${aiRows ? `<tbody class="cx-ai"><tr><th colspan="3"><span class="ov-chip is-ai">AI 对照</span></th></tr>${aiRows}</tbody>` : ""}
      </table>
      <div class="cx-pair">${track(b)}${track(g)}</div>
      <div class="ov-legend">${legend}</div>
      ${pair.caveat ? `<p class="cx-note">${esc(pair.caveat)}</p>` : ""}
      ${
        lessons
          ? `<section class="cx-lessons">
               <div class="cx-head"><h3>可以学到什么</h3><span class="cx-src"><span class="ov-chip is-ai">AI 对照提炼</span></span></div>
               <ol class="ov-lessons">${lessons}</ol>
             </section>`
          : "" /* SPEC §8: no J3 text yet, so no slot and no placeholder */
      }
    </div>`;
}

async function openTodayContrastPair(badId = "", goodId = "") {
  state.todayContrastOpen = true;
  if (badId && goodId) {
    state.todayContrastLoading = true;
    renderBreadcrumb();
    renderTodayView();
    try {
      const res = await apiGet("/api/today/review", {
        bad: badId,
        good: goodId,
        window_days: state.todayWindowDays || 7
      });
      state.todayContrastPair = res.contrast || res.pair || state.todayData?.featured_contrast || null;
    } catch (e) {
      state.todayContrastPair = state.todayData?.featured_contrast || null;
      showToast("加载对照轨迹失败：" + e.message);
    } finally {
      state.todayContrastLoading = false;
      renderBreadcrumb();
      renderTodayView();
      byId("view-today")?.querySelector(".tv-home-shell")?.scrollTo({ top: 0, behavior: "smooth" });
    }
  } else {
    state.todayContrastPair = state.todayData?.featured_contrast || null;
    renderBreadcrumb();
    renderTodayView();
    byId("view-today")?.querySelector(".tv-home-shell")?.scrollTo({ top: 0, behavior: "smooth" });
  }
}

function renderTodayView() {
  const root = byId("view-today");
  // Subview: the full-width two-session review (the task page's 全屏对照 opens it here too).
  if (state.todayContrastOpen) {
    const contrast = state.todayContrastPair || state.todayData?.featured_contrast || null;
    if (state.todayContrastLoading) {
      root.innerHTML = `<div class="tv-home-shell"><div class="ov-inner">${renderStardewMiniLoading("正在对齐两条会话的完整轨迹…", "从本机数据库实时读取时间分布与转折点")}</div></div>`;
      return;
    }
    if (contrast) {
      root.innerHTML = `
        <div class="tv-home-shell">
          <div class="ov-inner">
            ${renderContrastReviewHtml(contrast, { showBack: true })}
          </div>
        </div>`;
      return;
    }
  }
  renderFarm();
}

// ---- Farm: pixel plants. Species = Agent, height = length, marks = outcome (side view on the fields) ----
const FARM_ART = (() => {
  const R = (x, y, w, h, c) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${c}"/>`;
  const TOT = [4, 8, 12, 16, 21];
  const GOODP = ["#F7BE1E", "#FBD443", "#E9A915", "#7A4A1E", "#5A3414", "#9C6A35", "#FFF0A0"];
  function bloom(big, x, y) { // an open head, facing you
    const P = GOODP;
    if (big) return R(x + 2, y, 4, 1, P[0]) + R(x + 1, y + 1, 6, 1, P[1]) + R(x, y + 2, 8, 4, P[0]) + R(x + 1, y + 6, 6, 1, P[1]) + R(x + 2, y + 7, 4, 1, P[2]) + R(x + 2, y + 2, 4, 4, P[3]) + R(x + 3, y + 3, 2, 2, P[4]) + R(x + 2, y + 2, 1, 1, P[5]) + R(x + 2, y, 1, 1, P[6]);
    return R(x + 1, y, 3, 1, P[1]) + R(x, y + 1, 5, 3, P[0]) + R(x + 1, y + 4, 3, 1, P[2]) + R(x + 1, y + 1, 3, 3, P[3]) + R(x + 2, y + 2, 1, 1, P[4]) + R(x + 1, y, 1, 1, P[6]);
  }
  const leafPal = (bad) => (bad ? ["#7C6A35", "#9A8545", "#B9A564", "#6F5E2E"] : ["#3E8E3A", "#4CAF50", "#A5E08A", "#2E7D32"]);
  // 翻车 plants keep their height (height = length) but change shape: heads hang, leaves droop, fruit lies on the ground.
  function sunflower(st, bad) {
    const [stem, lf, lfHi, lfD] = leafPal(bad);
    const ytop = 25 - TOT[st];
    const big = st >= 3;
    if (st === 0) return R(6, ytop + 1, 2, 24 - ytop, stem) + (bad
      ? R(4, ytop + 1, 2, 1, lf) + R(3, ytop + 2, 1, 2, lfD) + R(8, ytop + 1, 2, 1, lf) + R(10, ytop + 2, 1, 2, lfD)
      : R(3, ytop, 3, 2, lf) + R(8, ytop, 3, 2, lf) + R(3, ytop, 1, 1, lfHi) + R(10, ytop, 1, 1, lfD) + R(5, ytop - 2, 4, 3, "#F7BE1E") + R(6, ytop - 1, 2, 1, "#7A4A1E"));
    if (bad) { // the neck arcs over and a shrunken head hangs face-down, petals dangling
      const n = ytop + 1;
      let r = R(6, n + 1, 2, 24 - n, stem) + R(6, n + 1, 1, 24 - n, "#9A8545");
      for (let y = 23, k = 0; y > n + (big ? 9 : 6); y -= 4, k++) {
        r += k % 2 === 0 ? R(4, y - 1, 2, 1, lf) + R(3, y, 2, 1, lf) + R(3, y + 1, 1, 1, lfD) : R(8, y - 1, 2, 1, lf) + R(9, y, 2, 1, lf) + R(10, y + 1, 1, 1, lfD);
      }
      return r + (big
        ? R(7, n, 3, 1, stem) + R(10, n + 1, 2, 1, stem) + R(11, n + 2, 1, 1, stem)
          + R(9, n + 3, 5, 1, "#8C6B3A") + R(9, n + 4, 5, 1, "#A8864F") + R(10, n + 5, 3, 1, "#4A3520")
          + R(9, n + 5, 1, 2, "#A8864F") + R(13, n + 5, 1, 2, "#A8864F") + R(11, n + 6, 1, 2, "#A8864F")
        : R(7, n, 2, 1, stem) + R(9, n + 1, 1, 1, stem)
          + R(8, n + 2, 4, 1, "#8C6B3A") + R(9, n + 3, 2, 1, "#4A3520") + R(8, n + 3, 1, 1, "#A8864F") + R(11, n + 3, 1, 1, "#A8864F") + R(10, n + 4, 1, 1, "#A8864F"));
    }
    const sy = ytop + (big ? 8 : 5);
    let r = R(6, sy, 2, 25 - sy, stem) + R(6, sy, 1, 25 - sy, "#66BB6A");
    for (let y = 23, k = 0; y > sy + 1; y -= 4, k++) {
      r += k % 2 === 0 ? R(3, y - 1, 3, 2, lf) + R(3, y - 1, 1, 1, lfHi) + R(5, y, 1, 1, lfD) : R(8, y - 1, 3, 2, lf) + R(10, y - 1, 1, 1, lfHi) + R(8, y, 1, 1, lfD);
    }
    return r + bloom(big, big ? 3 : 4, ytop);
  }
  function tomato(st, bad) {
    const [stem, lf, lfHi, lfD] = leafPal(bad);
    const ytop = 25 - TOT[st];
    let r = R(6, ytop + 2, 2, 23 - ytop, stem);
    for (let y = 24; y > ytop + 3; y -= 3) {
      r += bad
        ? R(3, y - 1, 3, 1, lf) + R(3, y, 1, 1, lfD) + R(8, y - 1, 3, 1, lf) + R(10, y, 1, 1, lfD)
        : R(3, y - 1, 3, 1, lf) + R(4, y - 2, 2, 1, lfHi) + R(8, y - 1, 3, 1, lf) + R(8, y - 2, 2, 1, lfD);
    }
    r += bad
      ? R(5, ytop + 1, 4, 1, lf) + R(6, ytop, 2, 1, lfHi) + R(4, ytop + 2, 1, 2, lfD) + R(9, ytop + 2, 1, 2, lfD)
      : R(4, ytop + 1, 6, 2, lf) + R(5, ytop, 4, 1, lfHi) + R(3, ytop + 2, 1, 1, lfD) + R(10, ytop + 2, 1, 1, lfD);
    if (bad) {
      for (let k = 0; k < Math.max(1, st); k++) {
        const x = [1, 11, 3, 9][k];
        r += R(x, 23, 2, 2, "#7B5A3C") + R(x, 23, 1, 1, "#9C7A55") + R(x + 1, 24, 1, 1, "#3E2723");
      }
      return r;
    }
    if (st === 0) return r + R(9, ytop + 2, 2, 2, "#E53935") + R(9, ytop + 2, 1, 1, "#FF8A80");
    const sz = st >= 3 ? 3 : 2;
    for (let k = 0; k < st; k++) {
      const x = k % 2 === 0 ? (sz === 3 ? 2 : 3) : 9;
      const y = ytop + 4 + Math.floor(k / 2) * (sz + 2);
      r += R(x, y, sz, sz, "#E53935") + R(x, y, 1, 1, "#FF8A80") + R(x + 1, y - 1, 1, 1, "#2E7D32");
    }
    return r;
  }
  function blueberry(st, bad) {
    const wood = "#6D4C41";
    const lf = bad ? "#9A8545" : "#3F9A4A";
    const lfHi = bad ? "#B9A564" : "#79C37A";
    const lfD = bad ? "#6F5E2E" : "#2C6E35";
    const trunk = st ? 2 : 1;
    const top = 25 - TOT[st];
    const gap = bad && st ? 2 : 0; // a wilting bush keeps its height in bare twigs
    const H = TOT[st] - trunk - gap;
    const W = [4, 8, 10, 12, 14][st] - (bad ? 2 : 0);
    let r = R(6, 25 - trunk, 2, trunk, wood) + (gap ? R(5, top, 1, 2, wood) + R(8, top, 1, 1, wood) + R(9, top + 1, 1, 1, wood) : "");
    for (let y = 0; y < H; y++) { // a round canopy centred on x = 7
      const t = ((y + 0.5) / H) * 2 - 1;
      const w = Math.max(2, 2 * Math.round((W / 2) * Math.sqrt(1 - 0.8 * t * t)));
      r += R(7 - w / 2, top + gap + y, w, 1, t < 0.1 ? lf : lfD);
    }
    for (let y = 1; y < H - 1; y += 3) r += R(7 - Math.floor(W / 4) + (y % 2) * Math.floor(W / 3), top + gap + y, 1, 1, lfHi);
    const n = st ? [0, 2, 3, 5, 7][st] : 1;
    if (bad) {
      for (let k = 0; k < n; k++) r += R([1, 11, 3, 9, 0, 12, 4][k], 24, 2, 1, "#5D4037");
      return r;
    }
    const pts = [[0.3, 0.3], [0.65, 0.25], [0.5, 0.55], [0.2, 0.65], [0.78, 0.6], [0.38, 0.82], [0.66, 0.85]];
    for (let k = 0; k < n; k++) {
      const [px, py] = pts[k];
      const x = Math.round(7 - W / 2 + px * (W - 2));
      const y = top + Math.round(py * (H - 2));
      r += R(x, y, 2, 2, "#3949AB") + R(x, y, 1, 1, "#8C9EFF");
    }
    return r;
  }
  function cactus(st, bad) {
    const b = bad ? "#9E9D24" : "#3E8E4A";
    const hi = bad ? "#C0CA33" : "#66BB6A";
    const dk = bad ? "#827717" : "#2E6B35";
    const ytop = 25 - TOT[st];
    const by = ytop + 2;
    let r = R(5, by, 4, 25 - by, b) + R(5, by, 1, 25 - by, hi) + R(8, by, 1, 25 - by, dk);
    if (st >= 2) {
      r += bad
        ? R(2, by + 5, 3, 2, b) + R(2, by + 7, 2, 3, b) + R(9, by + 7, 3, 2, b) + R(10, by + 9, 2, 3, b)
        : R(2, by + 5, 3, 2, b) + R(2, by + 3, 2, 2, b) + R(9, by + 7, 3, 2, b) + R(10, by + 5, 2, 2, b);
    }
    if (bad) return r + R(6, ytop + 1, 2, 1, "#8D6E63") + (st >= 2 ? R(6, by + 2, 1, 1, "#6D4C41") + R(7, by + 5, 1, 1, "#6D4C41") : "");
    return r + R(6, ytop, 2, 2, "#EC407A") + R(5, ytop + 1, 1, 1, "#F48FB1") + R(8, ytop + 1, 1, 1, "#F48FB1") + R(6, ytop + 1, 1, 1, "#FFEB3B");
  }
  const DRAW = { ag: sunflower, cc: tomato, cx: blueberry, gk: cactus };
  // 金星 = 顺利, a stake = 先错后对 (propped back up), a water drop = 还在做, a red bug on a wilted plant = 翻车
  function mark(st, o) {
    if (o === "s") {
      const y = Math.max(0, 22 - TOT[st]);
      return R(11, y, 1, 3, "#FFB300") + R(10, y + 1, 3, 1, "#FFB300") + R(11, y + 1, 1, 1, "#FFF8E1");
    }
    if (o === "r") {
      const top = 25 - Math.max(5, Math.round(TOT[st] * 0.7));
      return R(11, top, 1, 25 - top, "#C8A165") + R(11, top, 1, 1, "#EAD3A2") + R(8, top + 2, 3, 1, "#F3E5C0");
    }
    if (o === "f") return R(10, 22, 2, 1, "#D32F2F") + R(10, 22, 1, 1, "#3E2723");
    if (o === "o") {
      const y = Math.max(0, 21 - TOT[st]);
      return R(11, y, 1, 1, "#4FC3F7") + R(10, y + 1, 3, 2, "#29B6F6") + R(11, y + 1, 1, 1, "#E1F5FE");
    }
    return "";
  }
  const plant = (agent, st, o) =>
    `<svg viewBox="0 0 14 28" shape-rendering="crispEdges" aria-hidden="true">${R(3, 26, 8, 2, "#5A3716")}${R(4, 25, 6, 1, "#7D4E2D")}${(DRAW[farmPlant(agent).key] || tomato)(st, o === "f")}${mark(st, o)}</svg>`;

  // The same plants from above, small: the counts' icons.
  const RAD = [1.7, 2.5, 3.2, 3.9, 4.7];
  function disc(cx, cy, r, c) {
    let s = "";
    for (let y = 0; y < 10; y++) {
      const dy = y + 0.5 - cy;
      if (Math.abs(dy) >= r) continue;
      const hw = Math.sqrt(r * r - dy * dy);
      const x0 = Math.max(0, Math.round(cx - hw));
      const x1 = Math.min(10, Math.round(cx + hw));
      if (x1 > x0) s += R(x0, y, x1 - x0, 1, c);
    }
    return s;
  }
  function pix(fn) { // fn(x, y) -> colour or null over a 10×10 grid, merged into row runs
    let g = "";
    for (let y = 0; y < 10; y++) {
      let x0 = 0;
      let cur = fn(0, y);
      for (let x = 1; x <= 10; x++) {
        const c = x < 10 ? fn(x, y) : null;
        if (c !== cur) {
          if (cur) g += R(x0, y, x - x0, 1, cur);
          x0 = x;
          cur = c;
        }
      }
    }
    return g;
  }
  function sunTop(st, dead) { // a sunflower head from above: petal tips around a seed disc
    const R0 = [2.1, 2.9, 3.7, 4.4, 5][st];
    const rc = R0 * 0.46;
    const P = dead ? ["#A1887F", "#BCAAA4", "#8D6E63", "#3E2723", "#5D4037"] : ["#F7BE1E", "#FFE16B", "#E09A0B", "#5A3414", "#8D5A2B"];
    if (st === 0) return R(4, 3, 2, 4, dead ? "#9A8545" : "#5BB04F") + R(3, 4, 4, 2, dead ? "#9A8545" : "#5BB04F") + R(4, 4, 2, 2, dead ? P[2] : P[1]);
    if (st === 1) return R(4, 2, 2, 6, P[0]) + R(2, 4, 6, 2, P[0]) + R(3, 3, 4, 4, P[1]) + R(4, 4, 2, 2, P[3]);
    if (st === 2) {
      return pix((x, y) => {
        const dx = x + 0.5 - 5;
        const dy = y + 0.5 - 5;
        const d = Math.hypot(dx, dy);
        if (d < 1.7) return P[3];
        if (d < 3.3) return dx + dy < -1.5 ? P[1] : dx + dy > 1.5 ? P[2] : P[0];
        return d < 3.9 && Math.cos(4 * Math.atan2(dy, dx)) > 0.5 ? P[0] : null;
      });
    }
    return pix((x, y) => {
      const dx = x + 0.5 - 5;
      const dy = y + 0.5 - 5;
      const d = Math.hypot(dx, dy);
      if (d < rc) return st >= 3 && (x + 2 * y) % 3 === 0 ? P[4] : P[3];
      if (d < R0 * (0.8 + 0.2 * Math.cos(8 * Math.atan2(dy, dx)))) return dx + dy < -1.5 ? P[1] : dx + dy > 1.5 ? P[2] : P[0];
      return null;
    });
  }
  function top(agent, st, o) {
    const a = farmPlant(agent).key;
    const dead = o === "f";
    const r = RAD[st];
    let g;
    if (a === "ag") g = sunTop(st, dead);
    else if (a === "gk") {
      g = (dead ? disc(5, 5, r, "#827717") + disc(5, 5, r - 0.8, "#9E9D24") : disc(5, 5, r, "#2E6B35") + disc(5, 5, r - 0.8, "#3E8E4A") + disc(4.4, 4.4, r * 0.45, "#66BB6A"))
        + (dead ? R(4, 4, 2, 2, "#6D4C41") : R(4, 4, 2, 2, "#EC407A") + R(4, 4, 1, 1, "#F48FB1"));
    } else { // tomato / blueberry: a leafy round with fruit on top
      g = dead ? disc(5, 5, r, "#6F5E2E") + disc(5, 5, r - 0.7, "#9A8545") : disc(5, 5, r, "#2E7D32") + disc(5, 5, r - 0.7, "#4CAF50");
      const tom = a === "cc";
      const pts = tom ? [[4, 3], [6, 5], [3, 6], [5, 7], [6, 2]] : [[3, 3], [6, 3], [4, 5], [7, 6], [2, 6], [5, 7]];
      const n = tom ? st + 1 : st + 2;
      const sz = tom && st >= 2 ? 2 : 1;
      const fc = dead ? ["#5D4037", "#5D4037"] : tom ? ["#E53935", "#FF8A80"] : ["#3949AB", "#8C9EFF"];
      for (let k = 0; k < Math.min(n, pts.length); k++) {
        const [x, y] = pts[k];
        if (Math.hypot(x + sz / 2 - 5, y + sz / 2 - 5) < r - 0.3) g += R(x, y, sz, sz, fc[0]) + R(x, y, 1, 1, fc[1]);
      }
      if (st === 0 && !dead) g += R(4, 4, 2, 2, fc[0]);
    }
    if (o === "s") g += R(8, 0, 1, 3, "#FFB300") + R(7, 1, 3, 1, "#FFB300") + R(8, 1, 1, 1, "#FFF8E1");
    if (o === "r") g += R(8, 6, 1, 4, "#C8A165") + R(8, 6, 1, 1, "#EAD3A2") + R(7, 7, 1, 1, "#F3E5C0");
    if (o === "f") g += R(1, 7, 2, 1, "#D32F2F") + R(1, 7, 1, 1, "#3E2723");
    if (o === "o") g += R(8, 0, 1, 1, "#4FC3F7") + R(7, 1, 3, 2, "#29B6F6") + R(8, 1, 1, 1, "#E1F5FE");
    return `<svg viewBox="0 0 10 10" shape-rendering="crispEdges" aria-hidden="true">${g}</svg>`;
  }

  function flame(on, size = 14) {
    const P = on ? ["#FFE082", "#FFB300", "#FB8C00", "#E64A19"] : ["#EEEEEE", "#C9C1B6", "#B0A699", "#9A8F80"];
    return `<svg viewBox="0 0 10 12" width="${Math.round((size * 10) / 12)}" height="${size}" shape-rendering="crispEdges" aria-hidden="true">${R(4, 0, 2, 2, P[1])}${R(3, 2, 4, 2, P[1])}${R(2, 4, 6, 2, P[2])}${R(1, 6, 8, 4, P[3])}${R(3, 5, 4, 4, P[1])}${R(4, 6, 2, 3, P[0])}${R(2, 10, 6, 2, P[3])}</svg>`;
  }
  const STAMP = `<svg class="fm-stamp" viewBox="0 0 7 7" shape-rendering="crispEdges" aria-hidden="true">${R(3, 0, 1, 1, "#E9A915")}${R(2, 1, 3, 1, "#F7BE1E")}${R(0, 2, 7, 2, "#FBD443")}${R(1, 4, 5, 1, "#F7BE1E")}${R(1, 5, 2, 2, "#E9A915")}${R(4, 5, 2, 2, "#E9A915")}</svg>`;
  return { plant, top, flame, STAMP };
})();

const FARM_PLANTS = {
  antigravity: { key: "ag", plant: "向日葵" },
  "claude-code": { key: "cc", plant: "番茄" },
  codex: { key: "cx", plant: "蓝莓" },
  grok: { key: "gk", plant: "仙人掌" }
};
// ponytail: other Agents (Cursor, OpenCode…) borrow the tomato until one shows up here and gets a plant of its own.
function farmPlant(agent) {
  return FARM_PLANTS[agent] || FARM_PLANTS["claude-code"];
}
const FARM_AGENT_ORDER = ["antigravity", "claude-code", "codex", "grok"]; // fixed, so a plant keeps its place in the head
const farmAgentName = (agent) => AGENT_NAME[agent] || agent || "Agent";
const FARM_KEY = { smooth: "s", recovered: "r", ongoing: "o", failed: "f", unknown: "u" };
const FARM_OUT = { s: VERDICT_META.smooth.label, r: VERDICT_META.recovered.label, o: "还在做", f: VERDICT_META.failed.label, u: VERDICT_META.unknown.label };
const FARM_TONE = { s: "good", r: "mid", o: "wait", f: "bad", u: "none" }; // the task page's pill colours (.ov-q)
const FARM_NO_GOAL = "（无明确起始指令）";
const FARM_METRICS = {
  t: { label: "句数", get: (s) => s.msgs, fmt: (s) => `${s.msgs} 句` },
  act: { label: "时长", get: (s) => s.act, fmt: (s) => fmtSecs(s.act) },
  k: { label: "token", get: (s) => s.tokens, fmt: (s) => fmtTokens(s.tokens) }
};

const farmP2 = (n) => String(n).padStart(2, "0");
function farmTime(ms) {
  const d = new Date(ms);
  return `${farmP2(d.getMonth() + 1)}-${farmP2(d.getDate())} ${farmP2(d.getHours())}:${farmP2(d.getMinutes())}`;
}
function farmInWindow() {
  const f = state.farm;
  const from = farmWindowStart(Date.now(), f.win);
  return f.data.sessions.filter((s) => s.endedAt >= from);
}
const farmStageOf = (s) => farmStage(s, state.farm.sort, state.farm.cuts);
const farmIsReady = (s) => s.source !== "human" && state.farm.harvestIds.has(s.id);
function farmSourceLabel(s) {
  if (s.source === "human") return "你判";
  if (s.source === "llm") return "AI判";
  return s.outcome === "u" ? "" : "规则判";
}
function farmPlotName(s) {
  const f = state.farm;
  if (f.mode === "folder") return s.folderName || "（没有文件夹）";
  return f.data.tasks.find((t) => t.task_id === s.taskId)?.title || "没归进任务";
}
function farmTip(s) {
  return `${farmPlant(s.agent).plant} · ${FARM_OUT[s.outcome]} · 「${s.goal || FARM_NO_GOAL}」 · ${FARM_METRICS[state.farm.sort].fmt(s)}`;
}
function farmFacts(s) {
  return `<div class="fm-facts tnum"><span>${s.msgs} 句</span><span>${fmtSecs(s.act)}</span><span>${fmtTokens(s.tokens)} token</span>${s.queued ? `<span>插话 ${s.queued}</span>` : ""}${s.corr ? `<span>纠偏 ${s.corr}</span>` : ""}${s.esc ? `<span>打断 ${s.esc}</span>` : ""}</div>`;
}
function farmSeg(key, opts) {
  return `<span class="fm-seg" role="group">${opts
    .map(([v, l]) => `<button type="button" data-fm-k="${key}" data-fm-v="${v}" aria-pressed="${String(state.farm[key]) === String(v)}">${l}</button>`)
    .join("")}</span>`;
}
const farmChip = (agent, o, n) => `<span class="${o}" data-tip="${FARM_OUT[o]} ${n}">${FARM_ART.top(agent, 3, o)}${FARM_OUT[o]} <b>${n}</b></span>`;
function farmMainAgent(sessions) {
  const c = new Map();
  for (const s of sessions) c.set(s.agent, (c.get(s.agent) || 0) + 1);
  return [...c.keys()].sort((a, b) => c.get(b) - c.get(a))[0] || "antigravity";
}

function renderFarm() {
  const root = byId("view-today");
  const f = state.farm;
  if (!root.querySelector(":scope > .fm")) {
    root.innerHTML = `
      <div class="fm" id="fm">
        <header class="fm-head" id="fm-head"></header>
        <section class="fm-resume" id="fm-resume" aria-label="接着刚才干"></section>
        <div class="fm-body">
          <div class="fm-farm"><div class="fm-vbar" id="fm-vbar"></div><div class="fm-stage" id="fm-stage" aria-label="农场"></div><div class="fm-judge" id="fm-judge" role="status" aria-live="polite" hidden></div></div>
          <aside class="fm-panel" id="fm-panel" aria-label="收成"></aside>
        </div>
        <div class="fm-spill" id="fm-spill"></div>
        <div class="fm-modal" id="fm-modal" hidden></div>
        <div class="fm-cu-overlay" id="fm-cu-overlay" hidden></div>
      </div>`;
  }
  observeFarmSize();
  if (!root.clientWidth) return; // a hidden pane has no size; the ResizeObserver lays the farm out once it shows
  f.compact = root.clientWidth < 960 || root.clientHeight < 680;
  byId("fm").classList.toggle("is-compact", f.compact);
  farmUnselect();
  if (!f.data) {
    byId("fm-head").innerHTML = farmTitleHtml();
    renderCatchupUI();
    byId("fm-vbar").innerHTML = "";
    byId("fm-stage").innerHTML = `<div class="fm-empty">${f.error ? `农场没读出来：${esc(f.error)}` : "正在读取农场…"}</div>`;
    byId("fm-panel").innerHTML = "";
    return;
  }
  const now = Date.now();
  f.cuts = farmCuts(f.data.sessions.filter((s) => s.endedAt >= farmWindowStart(now, 30)), f.sort);
  f.harvestIds = new Set(farmHarvestList(f.data.sessions, now).map((s) => s.id));
  renderFarmHead();
  renderCatchupUI();
  renderFarmField();
  renderFarmPanel();
  renderFarmDeck();
}

// ---- Home Stage Return-to-Work Catch-up (`回来接着干`) ----
const CATCHUP_KIND_LABEL = { decide: "拍板", resume: "续推", verify: "验收", followup: "延伸" };

function catchupAgentLogoHtml(agentId, label) {
  const norm = String(agentId || "").toLowerCase().replace(/_/g, "-");
  const known = new Set(["claude-code", "codex", "antigravity", "cursor", "grok", "opencode"]);
  if (known.has(norm)) {
    return `<span class="fm-cu-logo"><span class="ag-logo ag-${esc(norm)}" aria-label="${esc(label || norm)}"></span></span>`;
  }
  const ch = String(label || agentId || "A").slice(0, 1).toUpperCase();
  return `<span class="fm-cu-logo fm-cu-logo-ch">${esc(ch)}</span>`;
}

function catchupAgoText(mins) {
  const m = Number(mins) || 0;
  if (m < 1) return "刚刚";
  if (m < 60) return `${m} 分钟前`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h} 小时前`;
  return `${Math.floor(h / 24)} 天前`;
}

async function loadCatchupBrief(opts = {}) {
  const c = state.catchup;
  const token = ++c.token;
  c.loading = true;
  c.error = "";
  if (typeof opts.awayMinutes === "number" && opts.awayMinutes > 0) {
    c.awayMinutes = opts.awayMinutes;
  }
  renderCatchupUI();
  try {
    const provider = selectedProvider();
    const res = await apiPost("/api/catchup", {
      away_minutes: c.awayMinutes || 0,
      force: Boolean(opts.force),
      provider: provider || undefined
    });
    if (token !== c.token) return;
    c.brief = res.brief || null;
    if (c.focusIdx >= (c.brief?.items?.length || 1)) c.focusIdx = 0;
    c.loading = false;
    renderCatchupUI();
  } catch (e) {
    if (token !== c.token) return;
    c.loading = false;
    c.error = e?.message || "暂时没生成出接续建议";
    renderCatchupUI();
  }
}

function catchupJumpToItem(item, promptText = "") {
  if (!item) return;
  const doJump = () => {
    const jumped = postDesktopBridge("jumpSession", {
      session_id: item.session_id,
      agent_id: item.agent_id,
      agent_label: item.agent_label,
      project_name: item.project_name,
      directory: item.directory || ""
    });
    if (promptText) {
      showToast(jumped ? `已复制下一步指令，正在切去 ${item.agent_label}…` : `已复制给 ${item.agent_label} 的下一步指令，粘贴即可继续`);
    } else {
      showToast(jumped ? `正在切去 ${item.agent_label}…` : `请切回 ${item.agent_label} 继续 ${item.project_name}`);
    }
  };
  if (promptText) {
    copyText(promptText, "").then(doJump).catch(doJump);
  } else {
    doJump();
  }
}

function renderCatchupUI() {
  const strip = byId("fm-resume");
  const overlay = byId("fm-cu-overlay");
  if (!strip || !overlay) return;
  const c = state.catchup;
  const brief = c.brief;
  const items = brief?.items || [];
  const petSvg = (MASCOTS[state.mascot] || MASCOTS.farmer).svg;

  // 1. Sleek Single-Row Home Action Bar (between sky header & farm fields)
  if (c.mode === "collapsed") {
    strip.className = "fm-resume is-collapsed";
    strip.innerHTML = `
      <div class="fm-rs-bar">
        <span class="fm-rs-pet">${petSvg}</span>
        <strong>接着刚才干</strong>
        <span class="fm-rs-head-line">${esc(brief?.headline || "点开快速接上刚才做到一半或刚交付的任务")}</span>
        <div class="fm-rs-tools">
          <button type="button" class="fm-rs-btn" data-cu-act="strip">展开</button>
          <button type="button" class="fm-rs-btn is-ink" data-cu-act="expand">打开简报</button>
        </div>
      </div>`;
  } else {
    strip.className = "fm-resume";
    const awayBadge = c.awayMinutes > 0 ? `<span class="fm-cu-away">离开 ${c.awayMinutes} 分钟</span>` : "";
    let middleHtml = "";
    if (c.loading && !brief) {
      middleHtml = `<div class="fm-rs-inline-msg"><span class="fm-cadence"><i></i><i></i><i></i></span><span>正在整理最近会话的断点与下一步建议…</span></div>`;
    } else if (items.length === 0) {
      middleHtml = `<div class="fm-rs-inline-msg"><span>${esc(c.error || "最近 48 小时暂无未收尾会话，开启 Coding Agent 后回来这里即可一键接续")}</span></div>`;
    } else {
      const maxPills = state.farm.compact ? 2 : 3;
      middleHtml = `<div class="fm-rs-pills">${items.slice(0, maxPills).map((it, idx) => `
        <button type="button" class="fm-rs-pill" data-cu-open-idx="${idx}" data-tip="${esc(it.where_you_left_off)}">
          ${catchupAgentLogoHtml(it.agent_id, it.agent_label)}
          <span class="fm-rs-pill-ttl">${esc(it.title)}</span>
          <span class="fm-cu-dot is-${esc(it.state)}"></span>
          <span class="fm-rs-pill-st">${esc(it.state_label)}</span>
        </button>`).join("")}</div>`;
    }

    strip.innerHTML = `
      <div class="fm-rs-bar">
        <span class="fm-rs-pet">${petSvg}</span>
        <strong>接着刚才干</strong>
        ${awayBadge}
        ${middleHtml}
        <div class="fm-rs-tools">
          ${c.loading && brief ? `<span class="fm-cadence" title="正在更新建议"><i></i><i></i><i></i></span>` : ""}
          <button type="button" class="fm-rs-btn is-ink" data-cu-act="expand">接续简报${items.length ? ` (${items.length})` : ""}</button>
          <button type="button" class="fm-rs-icon" data-cu-act="collapse" title="收起" aria-label="收起">×</button>
        </div>
      </div>`;
  }

  // 2. Expanded Return-to-Work Editorial Sheet (Single-Column Focus Accordion)
  const open = c.mode === "expanded";
  overlay.hidden = !open;
  if (!open) {
    overlay.innerHTML = "";
    return;
  }

  const focusIdx = Math.min(Math.max(0, c.focusIdx || 0), Math.max(0, items.length - 1));
  const titleText = c.awayMinutes > 0 ? "欢迎回来" : "接着刚才干";
  const awayPill = c.awayMinutes > 0 ? `<span class="fm-cu-away">离开约 ${c.awayMinutes} 分钟</span>` : "";
  const subText = brief?.headline || (c.loading ? "正在回看你刚才的对话断点与改动，整理下一步建议…" : "选一件顺手接上，或者点右上角回农场");

  let bodyHtml = "";
  if (c.loading && !brief) {
    bodyHtml = `<div class="fm-cu-empty"><span class="fm-cadence"><i></i><i></i><i></i></span><p>正在回看你刚才做到哪一步…</p></div>`;
  } else if (c.error && !brief) {
    bodyHtml = `<div class="fm-cu-empty"><p>${esc(c.error)}</p><button type="button" class="fm-rs-btn" data-cu-act="refresh">再试一次</button></div>`;
  } else if (items.length === 0) {
    bodyHtml = `<div class="fm-cu-empty"><p>最近 48 小时没有检测到可接续的 Coding Agent 会话。</p></div>`;
  } else {
    bodyHtml = `<div class="fm-cu-stack">${items.map((it, idx) => {
      if (idx !== focusIdx) {
        return `<div class="fm-cu-digest" data-cu-focus="${idx}" role="button" tabindex="0">
          <div class="fm-cu-digest-top">
            ${catchupAgentLogoHtml(it.agent_id, it.agent_label)}
            <strong class="fm-cu-digest-ttl">${esc(it.title)}</strong>
            <span class="fm-cu-digest-meta">${esc(it.agent_label)}${it.project_name ? ` · ${esc(it.project_name)}` : ""} · ${esc(catchupAgoText(it.minutes_ago))}</span>
            <span class="fm-cu-state is-${esc(it.state)}">${esc(it.state_label)}</span>
            <button type="button" class="fm-cu-quick" data-cu-jump="${idx}">切过去</button>
          </div>
          <p class="fm-cu-digest-line">${esc(it.where_you_left_off)}</p>
        </div>`;
      }

      const files = (it.edited_files || []).slice(0, 5);
      const filesLine = files.length
        ? `<div class="fm-cu-files-inline"><span>涉及文件</span><code>${files.map(esc).join(" · ")}</code></div>`
        : "";
      const steps = (it.suggestions || []).slice(0, 3).map((a, ai) => `
        <button type="button" class="fm-cu-step" data-cu-run="${idx}:${ai}" data-tip="将复制给 ${esc(it.agent_label)}：「${esc(a.prompt)}」">
          <span class="fm-cu-kind">${esc(CATCHUP_KIND_LABEL[a.kind] || "建议")}</span>
          <span class="fm-cu-step-main">
            <strong>${esc(a.label)}</strong>
            ${a.why ? `<em>${esc(a.why)}</em>` : ""}
          </span>
          <span class="fm-cu-step-go">复制并切过去 →</span>
        </button>`).join("");

      return `<article class="fm-cu-focus">
        <div class="fm-cu-focus-hd">
          ${catchupAgentLogoHtml(it.agent_id, it.agent_label)}
          <div class="fm-cu-focus-meta">
            <h3>${esc(it.title)}</h3>
            <p>${esc(it.agent_label)}${it.project_name ? ` · ${esc(it.project_name)}` : ""} · ${esc(catchupAgoText(it.minutes_ago))}</p>
          </div>
          <span class="fm-cu-state is-${esc(it.state)}">${esc(it.state_label)}</span>
        </div>

        <p class="fm-cu-prose">${esc(it.where_you_left_off)}</p>
        ${filesLine}
        ${it.memory_hint ? `<div class="fm-cu-mem-line"><span>经验提醒</span><p>${esc(it.memory_hint)}</p></div>` : ""}

        ${steps ? `<div class="fm-cu-steps">${steps}</div>` : ""}

        <footer class="fm-cu-focus-foot">
          <button type="button" class="fm-cu-link" data-cu-trace="${esc(it.session_id)}">查看完整对话记录</button>
          <button type="button" class="fm-rs-btn is-ink" data-cu-jump="${idx}">直接切去 ${esc(it.agent_label)}</button>
        </footer>
      </article>`;
    }).join("")}</div>`;
  }

  const idleOpts = [
    [5, "5分"],
    [10, "10分"],
    [15, "15分"],
    [0, "关闭"]
  ]
    .map(([v, lbl]) => `<button type="button" class="fm-cu-foot-opt${state.returnIdleMin === v ? " is-on" : ""}" data-set-return-idle="${v}" aria-pressed="${state.returnIdleMin === v}">${lbl}</button>`)
    .join("");
  const sourceLabel = brief ? (brief.ai_powered ? `AI 整理 · ${brief.model}` : "本机快速整理") : "";

  overlay.innerHTML = `
    <div class="fm-cu-sheet" role="dialog" aria-label="回来接着干">
      <header class="fm-cu-head">
        <div class="fm-cu-head-l">
          <span class="fm-cu-pet">${petSvg}</span>
          <div class="fm-cu-head-txt">
            <div class="fm-cu-title-row"><h2>${esc(titleText)}</h2>${awayPill}</div>
            <p class="fm-cu-sub">${esc(subText)}</p>
          </div>
        </div>
        <div class="fm-cu-head-r">
          ${c.loading ? `<span class="fm-cadence" title="正在更新"><i></i><i></i><i></i></span>` : `<button type="button" class="fm-rs-btn" data-cu-act="refresh">刷新</button>`}
          <button type="button" class="fm-rs-btn" data-cu-act="close">回农场</button>
        </div>
      </header>
      <div class="fm-cu-body">${bodyHtml}</div>
      <footer class="fm-cu-sheet-foot">
        <span>${esc(sourceLabel)}</span>
        <div class="fm-cu-foot-idle">
          <span>离开自动弹出：</span>
          ${idleOpts}
        </div>
      </footer>
    </div>`;
}

let farmSizeObserver = null;
function observeFarmSize() {
  if (farmSizeObserver || typeof ResizeObserver === "undefined") return;
  let raf = 0;
  let last = "";
  farmSizeObserver = new ResizeObserver(() => {
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(() => {
      const root = byId("view-today");
      const size = `${root.clientWidth}x${root.clientHeight}`;
      if (!root.clientWidth || size === last || state.view !== "today" || !byId("fm")) return;
      last = size;
      renderFarm();
    });
  });
  farmSizeObserver.observe(byId("view-today"));
}

function farmTitleHtml() {
  const d = new Date();
  return `<div class="fm-ttl">${SPRITES.farmhouse}<span>我的农场</span><small class="tnum">${farmP2(d.getMonth() + 1)}-${farmP2(d.getDate())} 周${"日一二三四五六"[d.getDay()]}</small></div>`;
}

function renderFarmHead() {
  const f = state.farm;
  const counts = new Map();
  for (const s of farmInWindow()) counts.set(s.agent, (counts.get(s.agent) || 0) + 1);
  const rank = (a) => (FARM_AGENT_ORDER.includes(a) ? FARM_AGENT_ORDER.indexOf(a) : 99);
  const mix = [...counts.keys()]
    .sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))
    .map((a) => `<span class="fm-mx" data-tip="${esc(`${farmPlant(a).plant}＝${farmAgentName(a)} · ${counts.get(a)} 个会话`)}">${FARM_ART.plant(a, 4, "u")}<b class="tnum">${counts.get(a)}</b></span>`)
    .join("");
  const head = byId("fm-head");
  // The window stays in sight; how the fields are cut and what a plant's height shows sit in the 视图 panel. Picks
  // there re-render this head, so the panel lives in state.farm.menu and only its opening render animates.
  const fresh = f.menu && !head.querySelector(".fm-menu");
  head.innerHTML = `
    ${farmTitleHtml()}
    <div class="fm-mix">${mix}</div>
    ${f.error ? `<span class="ov-q bad" data-tip="${esc(f.error)}">没刷新上</span>` : ""}
    <div class="fm-ctl">
      ${farmSeg("win", [[1, "今天"], [7, "7 天"], [30, "30 天"]])}
      <button type="button" class="fm-view-btn" data-fm-menu="1" aria-expanded="${f.menu}" data-tip="地块按${f.mode === "folder" ? "文件夹" : "任务"}分，高矮按${f.sort === "k" ? " token" : FARM_METRICS[f.sort].label}">视图<svg viewBox="0 0 10 6" width="10" height="6" aria-hidden="true"><path d="M1.5 1.2L5 4.8L8.5 1.2" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
      ${f.menu ? `<div class="fm-menu${fresh ? " is-in" : ""}" role="group" aria-label="视图">
        <span class="fm-lab">地块按</span>${farmSeg("mode", [["task", "任务"], ["folder", "文件夹"]])}
        <span class="fm-lab">高矮按</span>${farmSeg("sort", [["t", "句数"], ["act", "时长"], ["k", "token"]])}
      </div>` : ""}
    </div>`;
}

// Opens or closes the 视图 panel. While it is open the farm's keys wait (see the keydown handler), so an arrow never
// walks into a field, and starts judging it, behind the panel.
function farmMenu(open) {
  state.farm.menu = open;
  if (byId("fm-head")) renderFarmHead();
}

function renderFarmField() {
  const f = state.farm;
  const list = farmPlots(farmInWindow(), f.data.tasks, f.mode, f.sort);
  f.list = list;
  if (f.view === "one" && !list.some((p) => p.key === f.focus)) f.focus = list[0] ? list[0].key : "";
  const k = list.findIndex((p) => p.key === f.focus);
  const one = f.view === "one" && k >= 0;
  byId("fm").classList.toggle("is-one", one && !!farmBoardTask(list[k])); // before the field measures its width
  byId("fm-stage").parentElement.classList.toggle("walk", one);
  byId("fm-vbar").innerHTML = farmSeg("view", [["all", "总览"], ["one", "逐块"]]) + (one
    ? `<button type="button" class="fm-step" data-fm-step="-1" aria-label="上一块">‹</button><span class="fm-sign"><span class="nm">${esc(list[k].name)}</span><span class="ct tnum">${list[k].sessions.length}</span></span><button type="button" class="fm-step" data-fm-step="1" aria-label="下一块">›</button><button type="button" class="fm-eye" data-fm-eye aria-pressed="false" data-tip="按空格也能走进去；AI 会帮你判这块地还没判的会话">第一视角</button><span class="fm-idx tnum">${k + 1} / ${list.length}</span>`
    : list.length
    ? `<span class="fm-hint">${list.length} 块地 · 点一块进去看</span>`
    : "");
  const stage = byId("fm-stage");
  if (!list.length) stage.innerHTML = `<div class="fm-empty">${f.win === 1 ? "今天" : `近 ${f.win} 天`}还没种下东西</div>`;
  else if (one) farmRenderOne(list[k]);
  else farmRenderOverview(list);
  f.anim = "";
  f.popId = "";
  clearTimeout(FW.spillTimer);
  const spill = byId("fm-spill");
  if (spill) spill.innerHTML = "";
  renderBreadcrumb();
}

// Overview: every field at once, one pixel scale for the whole farm; a bed is as big as its crops, the rest is grass.
function farmRenderOverview(list) {
  const f = state.farm;
  const st = byId("fm-stage");
  const L = farmPackBeds(list.map((p) => ({ n: p.sessions.length, pile: p.kind === "rest" })), st.clientWidth, st.clientHeight, f.compact);
  if (!L) {
    st.innerHTML = `<div class="fm-ov"><div class="fm-empty">${list.length} 块地这里放不下，点「逐块」一块一块看。</div></div>`;
    return;
  }
  st.innerHTML = `<div class="fm-ov ${f.anim === "fade" ? "fade" : ""}">${list
    .map((p, i) => {
      const b = L.beds[i];
      const n = p.sessions.length;
      const show = n > b.cap ? p.sessions.slice(0, b.cap - 1) : p.sessions;
      const plants = show
        .map((s, j) => {
          const top = b.pad + b.head + (Math.floor(j / b.cols) + 1) * b.p - 28 * b.u;
          return `<span class="fm-tl" data-fm-sid="${esc(s.id)}" data-tip="${esc(farmTip(s))}" style="left:${b.pad + (j % b.cols) * b.cw}px;top:${top}px;width:${b.cw}px;height:${28 * b.u}px">${FARM_ART.plant(s.agent, farmStageOf(s), s.outcome)}</span>`;
        })
        .join("");
      return `<button type="button" class="fm-plot ${p.kind === "rest" ? "rest" : ""}" data-fm-plot="${esc(p.key)}" aria-label="${esc(`${p.name} · ${n} 个会话`)}" style="left:${b.x.toFixed(1)}px;top:${(b.y + L.dy).toFixed(1)}px">
        <span class="fm-sign" style="max-width:${Math.floor(b.room)}px"><span class="nm">${esc(p.name)}</span><span class="ct tnum">${n}</span></span>
        <span class="fm-soil" style="width:${b.w}px;height:${b.h}px;--ft:${b.pad + b.head + b.u}px;--fz:${b.p - 3 * b.u}px;--fp:${b.p}px">${plants}${n > show.length ? `<span class="fm-ovmore">+${n - show.length}</span>` : ""}</span>
      </button>`;
    })
    .join("")}</div>`;
}

// ---- 逐块: one field you can walk in ----
// Drawn into a small canvas and blown up pixel for pixel (image-rendering: pixelated), so the ground, the bed and
// every cut-out share one pixel grid. The ground (sky, a ring of hills and trees, grass, the raised bed and its
// rows) is cast row by row onto the canvas's pixels; plants, your mascot and water drops stand on it as cut-outs,
// far ones first. Two cameras: 全景 (off the bed's front right while the mascot potters about watering) and
// 第一视角 (the mascot's eyes: you walk). The walk lives here, outside the DOM, so re-rendering the field (a
// verdict, a resize, a refresh) leaves the camera and the mascot where they were; one frame loop at most.
const { PW: FW_PW, PH: FW_PH, BED: FW_BED } = FARM_WALK;
const FW = {
  key: "", // the field this walk belongs to
  mode: "view", // "view" 全景 | "fp" 第一视角
  field: null, // logic.js farmWalkField
  ids: [], // session id per plant
  rest: false, // the pile of strays: paler soil
  pet: null, // { x, z, yaw, face, st: "idle" | "walk" | "water", t, path, k, side, drip, step }
  cam: null, // the camera now
  view: null, // the 全景 camera
  tw: null, // a camera move in progress: { from, t0, dur }
  held: new Set(), // keys down (e.code), 第一视角
  drops: [], // water in the air: { x, y, z, vx, vy, vz }
  spillAt: null, // the last plant 浇水 shook out: { id, t }
  spillTimer: 0,
  fx: new Map(), // plant -> when it was watered or judged: it bounces
  pour: -1e9, // 第一视角: when you last poured
  hover: -1, // the plant under the pointer
  aim: -1, // 第一视角: the plant in front of you
  drawn: [], // plants as last drawn, far to near: { k, x, y, w, h, spr }
  props: [], // tufts, flowers and stones on the grass: { x, z, art }
  cv: null,
  g: null,
  img: null,
  buf: null, // the canvas's pixels (ABGR words)
  colU: null, // the ring's column for each screen column
  px: 3, // CSS px per canvas pixel
  Wi: 0,
  Hi: 0,
  top: 0, // canvas rows under the view bar
  pano: null, // the ring of hills and trees round the farm: { w, h, F, buf }
  bg: "", // the camera the ground in `buf` was cast for
  raf: 0, // the one frame loop
  last: 0,
  dirty: true // redraw on the next frame even in 全景's slower beat
};

// Sprites: the rect-only pixel art above (FARM_ART, SPRITES, MASCOTS) painted once into canvases of their own size.
const fwSprites = new Map();
function fwSprite(svg) {
  let s = fwSprites.get(svg);
  if (s) return s;
  const vb = /viewBox="0 0 (\d+) (\d+)"/.exec(svg);
  const w = Number(vb[1]);
  const h = Number(vb[2]);
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const g = c.getContext("2d");
  for (const m of svg.matchAll(/<rect x="([\d.]+)" y="([\d.]+)" width="([\d.]+)" height="([\d.]+)" fill="(#[0-9A-Fa-f]{3,8})"(?: opacity="([\d.]+)")?\s*\/>/g)) {
    g.globalAlpha = m[6] ? Number(m[6]) : 1;
    g.fillStyle = m[5];
    g.fillRect(Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4]));
  }
  const px = g.getImageData(0, 0, w, h).data;
  let top = 0; // the first painted row: a young plant sits low in its 14×28 box
  while (top < h - 1 && !px.subarray(top * w * 4, (top + 1) * w * 4).some((v, i) => i % 4 === 3 && v > 0)) top++;
  s = { c, w, h, px, top, sil: null };
  fwSprites.set(svg, s);
  return s;
}
function fwSil(s) { // the sprite's shape in the highlight colour, for an outline
  if (!s.sil) {
    s.sil = document.createElement("canvas");
    s.sil.width = s.w;
    s.sil.height = s.h;
    const g = s.sil.getContext("2d");
    g.drawImage(s.c, 0, 0);
    g.globalCompositeOperation = "source-in";
    g.fillStyle = "#FFF59D";
    g.fillRect(0, 0, s.w, s.h);
  }
  return s.sil;
}
const FW_ART = (() => {
  const R = (x, y, w, h, c, o) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${c}"${o ? ` opacity="${o}"` : ""}/>`;
  const svg = (w, h, body) => `<svg viewBox="0 0 ${w} ${h}">${body}</svg>`;
  const [B, HI, DK, SP] = ["#7393AB", "#B4CCDC", "#4C687E", "#5F8098"];
  return {
    // a watering can, spout to the left
    can: svg(9, 8, R(4, 0, 3, 1, DK) + R(3, 1, 1, 1, DK) + R(7, 1, 1, 1, DK) + R(3, 2, 6, 5, B) + R(3, 2, 1, 4, HI) + R(8, 2, 1, 5, DK) + R(4, 7, 4, 1, DK) + R(0, 1, 1, 2, DK) + R(1, 3, 1, 1, SP) + R(2, 4, 1, 1, SP)),
    // waiting for your call (今天收成): a little white bubble above the plant
    ready: svg(5, 5, R(1, 0, 3, 1, "#4A2B13") + R(0, 1, 1, 3, "#4A2B13") + R(4, 1, 1, 3, "#4A2B13") + R(1, 4, 3, 1, "#4A2B13") + R(1, 1, 3, 3, "#FFFDF6")),
    tuft: svg(6, 4, R(1, 0, 1, 2, "#4E8A34") + R(4, 0, 1, 1, "#4E8A34") + R(3, 1, 2, 1, "#4E8A34") + R(0, 2, 6, 1, "#4E8A34") + R(1, 2, 1, 1, "#7DBE55") + R(0, 3, 6, 1, "#5A9A3B")),
    flowers: svg(7, 6, R(1, 3, 1, 3, "#4E8A34") + R(5, 3, 1, 3, "#4E8A34") + R(3, 4, 1, 2, "#4E8A34") + R(1, 0, 1, 1, "#FFFFFF") + R(0, 1, 3, 1, "#FFFFFF") + R(1, 2, 1, 1, "#FFFFFF") + R(1, 1, 1, 1, "#F7BE1E") + R(5, 0, 1, 1, "#F48FB1") + R(4, 1, 3, 1, "#F48FB1") + R(5, 2, 1, 1, "#F48FB1") + R(5, 1, 1, 1, "#FFF59D") + R(3, 3, 1, 1, "#FBD443")),
    stone: svg(6, 4, R(1, 0, 3, 1, "#B9B4AA") + R(0, 1, 6, 2, "#9C968B") + R(1, 1, 2, 1, "#D6D1C6") + R(0, 3, 6, 1, "#7C766C")),
    shadow: svg(12, 4, R(3, 0, 6, 1, "#1E3210", 0.32) + R(1, 1, 10, 2, "#1E3210", 0.32) + R(3, 3, 6, 1, "#1E3210", 0.32))
  };
})();

// Colours, each with three steps toward the haze for distance (dithered between them).
const FW_BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((v) => (v + 0.5) / 16);
const fwRgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const fwWord = ([r, g, b]) => (0xff000000 | (b << 16) | (g << 8) | r) >>> 0;
const FW_HAZE = fwRgb("#A8D39C");
const fwPal = (hex) => {
  const c = fwRgb(hex);
  return [0, 0.3, 0.58, 0.82].map((t) => fwWord(c.map((v, i) => Math.round(v + (FW_HAZE[i] - v) * t))));
};
const FW_C = Object.fromEntries(Object.entries({
  grass: "#6AA948", grassD: "#5A9A3B", grassL: "#84C25F",
  aisle: "#A5703F", aisleD: "#8E5D33", aisleL: "#B88250",
  ridge: "#8B5A2F", ridgeD: "#734823", ridgeL: "#9C6838",
  aisleR: "#B49B76", aisleRD: "#A0865F", ridgeR: "#9F855F", ridgeRD: "#8C734F",
  rim: "#D49D60", rimE: "#A8703A", rimS: "#BC864C",
  front: "#A8682E", frontS: "#8A5424", right: "#7B4920", rightS: "#673C19", left: "#94582A", back: "#6E4019", foot: "#4E2F12"
}).map(([k, v]) => [k, fwPal(v)]));
const FW_SKY = ["#71C0EB", "#89CCEF", "#A3D7F2", "#BCE2F5", "#D3ECF7"].map((h) => fwWord(fwRgb(h)));
const fwHash = (a, b) => {
  let h = Math.imul(a, 374761393) + Math.imul(b, 668265263);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return (h ^ (h >>> 16)) & 255;
};

// The ring of hills, trees and clouds round the farm, and the farmhouse off to the left; v = rows above the horizon.
function fwPano(F) {
  const w = Math.max(64, Math.round(2 * Math.PI * F));
  const h = 46;
  const buf = new Uint32Array(w * h);
  const put = (x, v, c) => {
    if (v >= 0 && v < h) buf[v * w + (((x % w) + w) % w)] = c;
  };
  let seed = 7;
  const rnd = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const [hill, hillL, tree, treeL, treeD, trunk, cloud, cloudS] = ["#8DBBA2", "#A4CAB2", "#3F7F3A", "#5C9F48", "#2F6A2E", "#5D4037", "#FFFFFF", "#DDEEF8"].map((c) => fwWord(fwRgb(c)));
  for (let x = 0; x < w; x++) {
    const a = (x / w) * 2 * Math.PI;
    const top = 8 + 4 * Math.sin(a * 3 + 1.3) + 2.5 * Math.sin(a * 7 + 0.4) + 1.5 * Math.sin(a * 13 + 2);
    for (let v = 0; v < top; v++) put(x, v, v >= top - 1.5 ? hillL : hill);
  }
  for (let i = 0; i < 4; i++) { // clouds
    const cx = Math.floor(rnd() * w);
    const cv = 30 + Math.floor(rnd() * 10);
    const n = 3 + Math.floor(rnd() * 3);
    for (let j = 0; j < n; j++) {
      const r = 2 + Math.floor(rnd() * 3);
      const ox = cx + j * 4 + Math.floor(rnd() * 3);
      for (let dv = -r; dv <= r; dv++) for (let dx = -r - 1; dx <= r + 1; dx++) if (dx * dx * 0.6 + dv * dv <= r * r) put(ox + dx, cv + dv, dv < -r / 2 ? cloudS : cloud);
    }
  }
  const house = fwSprite(SPRITES.farmhouse);
  const hx = Math.round(((((-0.78 / (2 * Math.PI)) % 1) + 1) % 1) * w);
  for (let i = 0; i < w / 4; i++) {
    const x = Math.floor(rnd() * w);
    if (Math.abs(x - hx - 12) < 18) continue;
    const r = 2 + Math.floor(rnd() * 4);
    const cy = r + Math.floor(rnd() * 3);
    for (let v = 0; v < cy - r + 1; v++) put(x, v, trunk);
    for (let v = cy - r; v <= cy + r; v++) {
      for (let dx = -r; dx <= r; dx++) {
        const e = dx * dx + (v - cy) * (v - cy);
        if (e <= r * r + r) put(x + dx, v, e > r * r - r && (dx > 0 || v < cy) ? treeD : dx < 0 && v > cy ? treeL : tree);
      }
    }
  }
  for (let y = 0; y < house.h; y++) {
    for (let x = 0; x < house.w; x++) {
      const o = (y * house.w + x) * 4;
      if (house.px[o + 3] > 128) put(hx + x, house.h - 1 - y, fwWord([house.px[o], house.px[o + 1], house.px[o + 2]]));
    }
  }
  return { w, h, F, buf };
}

// Tufts, flowers and stones on the grass round the bed, the same for a field every time.
function fwProps(field, key) {
  let seed = [...key].reduce((h, ch) => Math.imul(h ^ ch.charCodeAt(0), 16777619), 2166136261);
  const rnd = () => ((seed = Math.imul(seed ^ (seed >>> 15), 2246822507) + 0x9e3779b9) >>> 0) / 4294967296;
  const { x0, x1, z0, z1 } = field.bed;
  const out = [];
  const n = 18 + Math.round((x1 - x0 + z1 - z0) * 0.8);
  for (let i = 0; out.length < n && i < n * 6; i++) {
    const x = x0 - 7 + rnd() * (x1 - x0 + 14);
    const z = z0 - 7 + rnd() * (z1 - z0 + 14);
    if (x > x0 - 0.7 && x < x1 + 0.7 && z > z0 - 0.7 && z < z1 + 0.7) continue;
    const r = rnd();
    out.push({ x, z, art: r < 0.45 ? "tuft" : r < 0.8 ? "flowers" : "stone" });
  }
  return out;
}

const fwGround = (x, z) => {
  const b = FW.field.bed;
  return x >= b.x0 && x <= b.x1 && z >= b.z0 && z <= b.z1 ? FW_BED : 0;
};

// Sky, the ring, grass and the bed, cast onto FW.buf for the camera now.
function fwCast() {
  const c = FW.cam;
  const W = FW.Wi;
  const H = FW.Hi;
  const buf = FW.buf;
  const s = Math.sin(c.yaw);
  const k = Math.cos(c.yaw);
  const { x0, x1, z0, z1 } = FW.field.bed;
  const rows = FW.field.rows;
  const SZ = FW.field.sz;
  const RIM = 0.17;
  const [aisle, aisleD, aisleL, ridge, ridgeD, ridgeL] = FW.rest
    ? [FW_C.aisleR, FW_C.aisleRD, FW_C.aisleR, FW_C.ridgeR, FW_C.ridgeRD, FW_C.ridgeR]
    : [FW_C.aisle, FW_C.aisleD, FW_C.aisleL, FW_C.ridge, FW_C.ridgeD, FW_C.ridgeL];
  const P = FW.pano;
  const vs = P.F / c.F;
  for (let x = 0; x < W; x++) {
    const a = c.yaw + Math.atan((x + 0.5 - c.cx) / c.F);
    FW.colU[x] = ((Math.floor((a / (2 * Math.PI)) * P.w) % P.w) + P.w) % P.w;
  }
  for (let y = 0; y < H; y++) {
    const o = y * W;
    const dy = y + 0.5 - c.hY;
    const by = (y & 3) * 4;
    if (dy <= 0) {
      const t = Math.min(1, Math.max(0, (y + 0.5) / Math.max(1, c.hY)));
      const v = Math.floor(-dy * vs);
      for (let x = 0; x < W; x++) {
        const p = v < P.h ? P.buf[v * P.w + FW.colU[x]] : 0;
        buf[o + x] = p || FW_SKY[Math.min(4, Math.floor(t * 4 + FW_BAYER[by + (x & 3)]))];
      }
      continue;
    }
    const d1 = ((c.h - FW_BED) * c.F) / dy; // on the bed's top
    const d0 = (c.h * c.F) / dy; // on the grass
    const l = (0.5 - c.cx) / c.F;
    let ax = c.x + d1 * (s + l * k);
    let az = c.z + d1 * (k - l * s);
    let gx = c.x + d0 * (s + l * k);
    let gz = c.z + d0 * (k - l * s);
    const [sx1, sz1, sx0, sz0] = [(d1 / c.F) * k, -(d1 / c.F) * s, (d0 / c.F) * k, -(d0 / c.F) * s];
    const fog1 = Math.max(0, (d1 - 24) / 46);
    const fog0 = Math.max(0, (d0 - 24) / 46);
    const sp1 = Math.min(1, Math.max(0, (26 - d1) / 12)); // speckles thin out with distance (no seam)
    const sp0 = Math.min(1, Math.max(0, (26 - d0) / 14));
    for (let x = 0; x < W; x++, ax += sx1, az += sz1, gx += sx0, gz += sz0) {
      const th = FW_BAYER[by + (x & 3)];
      let pal;
      let fog = fog0;
      if (ax >= x0 && ax <= x1 && az >= z0 && az <= z1) { // the bed's top: the wooden rim, then soil in rows
        fog = fog1;
        const e = Math.min(ax - x0, x1 - ax, az - z0, z1 - az);
        if (e < RIM) {
          const along = e === az - z0 || e === z1 - az ? ax : az;
          pal = e < 0.05 ? FW_C.rimE : sp1 > 0.5 && ((along * 1.1) % 1 + 1) % 1 < 0.06 ? FW_C.rimS : FW_C.rim;
        } else {
          const i = Math.min(rows.length - 1, Math.max(0, Math.round((rows[0] - az) / SZ)));
          const ridgeHere = Math.abs(az - rows[i]) < 0.42;
          pal = ridgeHere ? ridge : aisle;
          if (sp1) {
            const hh = fwHash(Math.floor(ax * 8), Math.floor(az * 8));
            if (hh < 34 * sp1) pal = ridgeHere ? ridgeD : aisleD;
            else if (hh > 255 - 23 * sp1) pal = ridgeHere ? ridgeL : aisleL;
          }
        }
      } else if (gx >= x0 && gx <= x1 && gz >= z0 && gz <= z1) { // dips under the top outside, lands inside: a side
        let t = -1;
        let face = 0;
        if (ax < x0) { const u = (x0 - ax) / (gx - ax); if (u > t) { t = u; face = 1; } }
        if (ax > x1) { const u = (x1 - ax) / (gx - ax); if (u > t) { t = u; face = 2; } }
        if (az < z0) { const u = (z0 - az) / (gz - az); if (u > t) { t = u; face = 3; } }
        if (az > z1) { const u = (z1 - az) / (gz - az); if (u > t) { t = u; face = 4; } }
        const up = FW_BED * (1 - t);
        const seam = Math.abs(up - FW_BED * 0.5) < 0.02;
        pal = up < 0.04 ? FW_C.foot : face === 3 ? (seam ? FW_C.frontS : FW_C.front) : face === 2 ? (seam ? FW_C.rightS : FW_C.right) : face === 1 ? FW_C.left : FW_C.back;
      } else {
        pal = FW_C.grass;
        if (sp0) {
          const hh = fwHash(Math.floor(gx * 8), Math.floor(gz * 8));
          if (hh < 24 * sp0) pal = FW_C.grassD;
          else if (hh > 255 - 19 * sp0) pal = FW_C.grassL;
        }
      }
      buf[o + x] = pal[Math.min(3, Math.floor(Math.min(1, fog) * 3 + th))];
    }
  }
}

// 第一视角's eye height. Plants stand 1.75 on a 0.25 bed, so at the mascot's own 1.1 every plant towered over you
// and the one beside you filled the view; a grown-up's eye sees the crop heads at about the horizon.
const FW_EYE = 1.8;
// …and a plant fades out between these depths (gone at the first), so the one you walk up to or between never fills
// the view: at 2 its pot reaches the bottom edge. One that has faded out can't be faced (FW.aim) either.
const FW_NEAR = [1.2, 2.0];
function fwEyeCam() {
  const p = FW.pet;
  return { x: p.x, z: p.z, h: FW_EYE, yaw: p.yaw, F: FW.Wi * 0.62, cx: FW.Wi / 2, hY: FW.top + (FW.Hi - FW.top) * 0.42 };
}
function fwBox() {
  const b = FW.field.bed;
  return { x0: b.x0 - 7, x1: b.x1 + 7, z0: b.z0 - 7, z1: b.z1 + 7 };
}

// Walk the mascot's eyes in (第一视角) or back out to the field's 全景.
function fwGo(mode) {
  if (!FW.cv || FW.mode === mode) return;
  const p = FW.pet;
  FW.mode = mode;
  FW.tw = prefersReducedMotion() ? null : { from: { ...FW.cam }, t0: performance.now(), dur: 650 };
  FW.held.clear();
  p.st = "idle";
  p.path = [];
  p.t = 1.2;
  if (mode === "fp") { // in at the gate: centred a step and a half off the bed's front, looking down the rows
    const b = FW.field.bed; // (from where the mascot was, often right by a plant, that plant filled the view)
    p.x = (b.x0 + b.x1) / 2;
    p.z = b.z0 - 1.5;
    p.yaw = 0;
    farmUnselect();
  }
  fwSyncUi();
  fwKick();
}
function fwSyncUi() {
  const b = document.querySelector("[data-fm-eye]");
  if (b) {
    b.textContent = FW.mode === "fp" ? "看全景" : "第一视角";
    b.setAttribute("aria-pressed", String(FW.mode === "fp"));
  }
  const h = byId("fm-walkhint");
  if (h) h.hidden = FW.mode !== "fp";
  renderBreadcrumb();
}

function fwDrop(sx, sy, sz, tx, ty, tz, T) { // a drop from (s) landing on (t) after T seconds
  FW.drops.push({ x: sx, y: sy, z: sz, vx: (tx - sx) / T + (Math.random() - 0.5) * 0.35, vz: (tz - sz) / T + (Math.random() - 0.5) * 0.35, vy: (ty - sy + 3 * T * T) / T });
}
function fwPour() { // 第一视角: tip the can; water lands on the plant in front, or on the ground ahead
  const now = performance.now();
  FW.pour = now;
  if (FW.aim >= 0) {
    FW.fx.set(FW.aim, now + 420);
    farmSpill(FW.ids[FW.aim]);
  }
  fwKick();
}

// 浇水 shakes the plant: out fall the lines you said in it and the files its Agent wrote, as slips round it
// for a few seconds; a slip opens the conversation at that line or that write.
function farmSpill(id) {
  const now = performance.now();
  if (FW.spillAt && FW.spillAt.id === id && now - FW.spillAt.t < 3000) return; // one shake per burst of pouring
  FW.spillAt = { id, t: now };
  farmRecallLoad(id).then(() => setTimeout(() => farmSpillShow(id), 380)); // after the water lands
}

function farmSpillShow(id) {
  const box = byId("fm-spill");
  const r = state.farm.recall.get(id);
  const at = farmWalkRect(id);
  if (!box || !r || !r.strip || !at || state.farm.view !== "one") return;
  const items = farmSpillItems(r.strip, r.files);
  if (!items.length) return;
  const m = byId("fm").getBoundingClientRect();
  const st = byId("fm-stage").getBoundingClientRect();
  const cx = at.left - m.left + at.width / 2;
  const cy = at.top - m.top + at.height * 0.3;
  const L = st.left - m.left + 96; // a slip is at most 180 px wide, centred on its spot
  const R = st.right - m.left - 96;
  // Two rows under the plant: what you said, then the files its Agent wrote; each row slides to stay on the field.
  const spots = new Map();
  for (const kind of ["line", "file"]) {
    const row = items.filter((it) => it.kind === kind);
    const step = row.length > 1 ? Math.min(190, (R - L) / (row.length - 1)) : 0;
    let xs = row.map((_, i) => cx + (i - (row.length - 1) / 2) * step);
    const shift = xs.length ? Math.max(0, L - xs[0]) - Math.max(0, xs[xs.length - 1] - R) : 0;
    xs = xs.map((x) => x + shift);
    row.forEach((it, i) => spots.set(it, { x: xs[i], y: Math.min(st.bottom - m.top - 24, cy + (kind === "line" ? 34 : 78)) }));
  }
  box.innerHTML = items
    .map((it, i) => {
      const { x, y } = spots.get(it);
      const ev = it.eventId ? ` data-open-event="${esc(it.eventId)}"` : "";
      const tip = it.kind === "file" ? `Agent 写过：${it.tip}` : `你说的 · ${it.tip}`;
      const rot = ((i % 3) - 1) * 3;
      return `<button type="button" class="fm-slip ${it.kind}" style="left:${cx.toFixed(0)}px;top:${cy.toFixed(0)}px;--dx:${(x - cx).toFixed(0)}px;--dy:${(y - cy).toFixed(0)}px;--r:${rot}deg;--d:${i * 70}ms" data-open-session="${esc(id)}"${ev} data-tip="${esc(tip)}">${it.kind === "file" ? `<i class="pg" aria-hidden="true"></i>` : ""}<span>${esc(it.text)}</span></button>`;
    })
    .join("");
  clearTimeout(FW.spillTimer);
  FW.spillTimer = setTimeout(() => {
    box.innerHTML = "";
  }, 9000);
}

function fwUpdate(dt, now, calm) {
  const p = FW.pet;
  const plants = FW.field.plants;
  if (FW.mode === "fp") {
    const h = FW.held;
    const fwd = (h.has("KeyW") || h.has("ArrowUp") ? 1 : 0) - (h.has("KeyS") || h.has("ArrowDown") ? 1 : 0);
    const turn = (h.has("KeyD") || h.has("ArrowRight") ? 1 : 0) - (h.has("KeyA") || h.has("ArrowLeft") ? 1 : 0);
    p.yaw += turn * 2.1 * dt;
    const v = (fwd > 0 ? 2.6 : 1.5) * fwd * dt;
    // a plant straight ahead stops you where it is still whole (FW_NEAR[1]), so you face it and 空格 / 回车 act on it
    if (v && !(v > 0 && farmWalkAhead(p, p.yaw, plants, FW_NEAR[0], FW_NEAR[1] + v) >= 0)) {
      const q = farmWalkMove(p, Math.sin(p.yaw) * v, Math.cos(p.yaw) * v, plants, fwBox());
      p.x = q.x;
      p.z = q.z;
      p.step += dt;
    }
    if (now - FW.pour < 560 && Math.floor((now - FW.pour) / 45) !== Math.floor((now - FW.pour - dt * 1000) / 45)) {
      const [s, k] = [Math.sin(p.yaw), Math.cos(p.yaw)];
      const q = FW.aim >= 0 ? plants[FW.aim] : { x: p.x + s * 1.5, z: p.z + k * 1.5 };
      fwDrop(p.x + s * 0.45 + k * 0.22, FW_EYE - 0.32, p.z + k * 0.45 - s * 0.22, q.x, fwGround(q.x, q.z), q.z, 0.45); // from the can's spout, low right
    }
  } else if (!calm && plants.length && !FW.tw) { // the mascot potters: to a plant along the paths, waters it, rests
    if (p.st === "idle") {
      p.t -= dt;
      if (p.t <= 0) {
        let k = Math.floor(Math.random() * plants.length);
        if (k === p.k) k = (k + 1) % plants.length;
        p.k = k;
        p.side = Math.random() < 0.5 ? -1 : 1;
        p.path = farmWalkRoute(p, FW.field, k, p.side);
        p.st = "walk";
      }
    } else if (p.st === "walk") {
      const w = p.path[0];
      const dx = w.x - p.x;
      const dz = w.z - p.z;
      const d = Math.hypot(dx, dz);
      const step = 1.7 * dt;
      p.step += dt;
      if (d <= step) {
        p.x = w.x;
        p.z = w.z;
        p.path.shift();
        if (!p.path.length) {
          p.st = "water";
          p.t = 2;
          p.drip = 0;
        }
      } else {
        p.x += (dx / d) * step;
        p.z += (dz / d) * step;
      }
    } else {
      const q = plants[p.k];
      p.t -= dt;
      p.drip -= dt;
      if (p.drip <= 0 && p.t > 0.3) {
        p.drip = 0.08;
        const ux = q.x - p.x;
        const uz = q.z - p.z;
        const u = Math.hypot(ux, uz) || 1;
        fwDrop(p.x + (ux / u) * 0.5, fwGround(p.x, p.z) + 0.55, p.z + (uz / u) * 0.5, q.x, FW_BED, q.z, 0.5);
      }
      if (p.t <= 0) {
        FW.fx.set(p.k, now);
        p.st = "idle";
        p.t = 0.8 + Math.random() * 2.2;
      }
    }
  }
  for (const q of FW.drops) {
    q.x += q.vx * dt;
    q.z += q.vz * dt;
    q.y += q.vy * dt;
    q.vy -= 6 * dt;
  }
  FW.drops = FW.drops.filter((q) => q.y > fwGround(q.x, q.z));
  for (const [k, t] of FW.fx) if (now - t > 450) FW.fx.delete(k);
  // the camera: follow the eyes or hold the 全景; a move in progress eases between
  const to = FW.mode === "fp" ? fwEyeCam() : FW.view;
  if (FW.tw) {
    const a = Math.min(1, (now - FW.tw.t0) / FW.tw.dur);
    const e = a < 0.5 ? 2 * a * a : 1 - (-2 * a + 2) ** 2 / 2;
    const f = FW.tw.from;
    const dyaw = Math.atan2(Math.sin(to.yaw - f.yaw), Math.cos(to.yaw - f.yaw));
    FW.cam = { x: f.x + (to.x - f.x) * e, z: f.z + (to.z - f.z) * e, h: f.h + (to.h - f.h) * e, yaw: f.yaw + dyaw * e, F: f.F + (to.F - f.F) * e, cx: f.cx + (to.cx - f.cx) * e, hY: f.hY + (to.hY - f.hY) * e };
    if (a >= 1) FW.tw = null;
  } else FW.cam = to;
}

function fwDraw(now) {
  const c = FW.cam;
  const g = FW.g;
  const f = state.farm;
  const key = [c.x, c.z, c.h, c.yaw, c.hY, c.F].map((v) => v.toFixed(4)).join() + `${FW.Wi}x${FW.Hi}${FW.rest}`;
  if (key !== FW.bg) {
    fwCast();
    FW.bg = key;
  }
  g.putImageData(FW.img, 0, 0);
  const calm = prefersReducedMotion();
  const P = (x, y, z) => farmWalkProject(c, x, y, z);
  const fp = FW.mode === "fp" && !FW.tw;
  FW.aim = fp ? farmWalkAhead(c, c.yaw, FW.field.plants, FW_NEAR[0], 2.8) : -1; // 第一视角: the plant you face, within reach
  const list = [];
  FW.field.plants.forEach((q, k) => {
    const [sx, sy, d] = P(q.x, FW_BED, q.z);
    if (d > 0.35) list.push({ k, d, sx, sy });
  });
  const p = FW.pet;
  if (FW.mode !== "fp") { // on the way in you are already it (it went straight to the gate: drawing it would show the hop)
    const [sx, sy, d] = P(p.x, fwGround(p.x, p.z), p.z);
    if (d > 0.8) list.push({ k: -1, d, sx, sy });
  }
  for (const q of FW.drops) {
    const [sx, sy, d] = P(q.x, q.y, q.z);
    if (d > 0.3) list.push({ k: -2, d, sx, sy });
  }
  for (const q of FW.props) {
    const [sx, sy, d] = P(q.x, 0, q.z);
    if (d > 0.3) list.push({ k: -3, d, sx, sy, art: q.art });
  }
  list.sort((a, b) => b.d - a.d);
  const sh = fwSprite(FW_ART.shadow);
  const shadow = (e, r) => {
    const w = Math.max(2, Math.round((2 * r * c.F) / e.d));
    const h = Math.max(1, Math.round((2 * r * (c.h - FW_BED) * c.F) / (e.d * e.d)));
    g.drawImage(sh.c, Math.round(e.sx - w / 2), Math.round(e.sy - h / 2), w, h);
  };
  const blit = (spr, x, y, w, h, flip) => {
    if (!flip) g.drawImage(spr.c, x, y, w, h);
    else {
      g.save();
      g.translate(x + w, y);
      g.scale(-1, 1);
      g.drawImage(spr.c, 0, 0, w, h);
      g.restore();
    }
  };
  FW.drawn = [];
  const unit = (d) => c.F / d / 16; // canvas px per sprite pixel at depth d
  for (const e of list) {
    if (e.k === -2) {
      const n = Math.max(1, Math.min(3, Math.round(0.07 * unit(e.d) * 16)));
      g.fillStyle = "#4FB3E8";
      g.fillRect(Math.round(e.sx), Math.round(e.sy), n, n);
      if (n > 1) {
        g.fillStyle = "#C9EEFF";
        g.fillRect(Math.round(e.sx), Math.round(e.sy), 1, 1);
      }
      continue;
    }
    if (e.k === -3) {
      const spr = fwSprite(FW_ART[e.art]);
      const u = unit(e.d);
      const w = Math.max(1, Math.round(spr.w * u));
      const h = Math.max(1, Math.round(spr.h * u));
      g.drawImage(spr.c, Math.round(e.sx - w / 2), Math.round(e.sy - h), w, h);
      continue;
    }
    if (e.k === -1) { // the mascot; it hops as it walks and holds the can out toward the plant it waters
      const spr = fwSprite((MASCOTS[state.mascot] || MASCOTS.farmer).svg);
      const u = unit(e.d);
      const w = Math.max(1, Math.round(20 * u));
      shadow(e, 0.42);
      const hop = p.st === "walk" && !calm && Math.floor(p.step * 7) % 2 ? Math.max(1, Math.round(u)) : 0;
      const to = p.st === "walk" ? p.path[0] : p.st === "water" ? FW.field.plants[p.k] : null;
      if (to) {
        const tx = P(to.x, 0, to.z)[0];
        if (Math.abs(tx - e.sx) > 0.5) p.face = tx > e.sx ? 1 : -1;
      }
      const x = Math.round(e.sx - w / 2);
      const y = Math.round(e.sy - w) - hop;
      blit(spr, x, y, w, w, p.face < 0);
      if (p.st === "water") {
        const can = fwSprite(FW_ART.can);
        const cw = Math.max(2, Math.round(9 * u));
        const ch = Math.max(2, Math.round(8 * u));
        blit(can, p.face > 0 ? x + w - Math.round(cw * 0.3) : x - cw + Math.round(cw * 0.3), y + Math.round(w * 0.42), cw, ch, p.face > 0);
      }
      continue;
    }
    const s = f.data.byId.get(FW.ids[e.k]);
    if (!s) continue;
    const spr = fwSprite(FARM_ART.plant(s.agent, farmStageOf(s), s.outcome));
    const u = unit(e.d);
    let w = 14 * u;
    let h = 28 * u;
    const b = FW.fx.get(e.k);
    if (b !== undefined && now >= b && !calm) {
      const a = Math.sin(Math.PI * Math.min(1, (now - b) / 420));
      h *= 1 + 0.16 * a;
      w *= 1 - 0.05 * a;
    }
    const r = { k: e.k, x: Math.round(e.sx - w / 2), y: Math.round(e.sy - h), w: Math.max(1, Math.round(w)), h: Math.max(1, Math.round(h)), spr };
    if (r.x > FW.Wi || r.x + r.w < 0 || r.y > FW.Hi || r.y + r.h < 0) continue;
    // at eye level, and on the way in or out, so a plant you stood by fades in as you pull back rather than popping
    const fade = FW.mode === "fp" || FW.tw ? Math.min(1, (e.d - FW_NEAR[0]) / (FW_NEAR[1] - FW_NEAR[0])) : 1;
    if (fade <= 0) continue;
    g.globalAlpha = fade;
    shadow(e, 0.36);
    if (e.k === FW.hover || e.k === FW.aim || FW.ids[e.k] === f.sel) {
      const sil = fwSil(spr);
      for (const [ox, oy] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) g.drawImage(sil, r.x + ox, r.y + oy, r.w, r.h);
    }
    g.drawImage(spr.c, r.x, r.y, r.w, r.h);
    if (farmIsReady(s)) { // a marker, not a thing in the field: just over the plant's own top, never bigger than 2×
      const m = fwSprite(FW_ART.ready);
      const mw = Math.min(10, Math.max(3, Math.round(5 * u)));
      const bob = !calm && Math.floor(now / 380) % 2 ? 1 : 0;
      const top = r.y + Math.round((spr.top / spr.h) * r.h);
      g.drawImage(m.c, Math.round(e.sx - mw / 2), top - mw - Math.min(3, Math.max(1, Math.round(u))) - bob, mw, mw);
    }
    g.globalAlpha = 1;
    FW.drawn.push(r);
  }
  if (FW.mode === "fp") { // your own can, held low on the right; tipped forward while pouring
    const can = fwSprite(FW_ART.can);
    const n = Math.max(2, Math.round(FW.Hi / 64));
    const pouring = now - FW.pour < 650;
    const bob = p.step && !calm ? Math.round(Math.sin(p.step * 9) * 0.6 * n * 0.5) : 0;
    g.drawImage(can.c, FW.Wi - Math.round(FW.Wi * 0.08) - 9 * n - (pouring ? 2 * n : 0), FW.Hi - 6 * n - (pouring ? 2 * n : 0) + bob, 9 * n, 8 * n);
  }
}

function fwKick() {
  FW.dirty = true;
  if (!FW.raf) FW.raf = requestAnimationFrame(fwFrame);
}
function fwFrame(now) {
  FW.raf = 0;
  if (!FW.cv || !FW.cv.isConnected || state.view !== "today" || document.hidden) return;
  const calm = prefersReducedMotion();
  // 全景 ticks at ~30 fps; walking and camera moves at the display's rate
  if (FW.mode === "view" && !FW.tw && !FW.dirty && now - FW.last < 30) {
    FW.raf = requestAnimationFrame(fwFrame);
    return;
  }
  const dt = Math.min(0.05, Math.max(0, (now - (FW.last || now)) / 1000));
  FW.last = now;
  FW.dirty = false;
  fwUpdate(dt, now, calm);
  fwDraw(now);
  const busy = FW.tw || FW.drops.length || FW.fx.size || (FW.mode === "fp" ? FW.held.size > 0 || now - FW.pour < 700 : !calm);
  if (busy) FW.raf = requestAnimationFrame(fwFrame);
}

function fwPick(clientX, clientY) {
  if (!FW.cv || !FW.cv.isConnected) return -1;
  const r = FW.cv.getBoundingClientRect();
  const x = (clientX - r.left) / FW.px;
  const y = (clientY - r.top) / FW.px;
  for (let i = FW.drawn.length - 1; i >= 0; i--) {
    const e = FW.drawn[i];
    if (x < e.x || y < e.y || x >= e.x + e.w || y >= e.y + e.h) continue;
    const u = Math.floor(((x - e.x) / e.w) * e.spr.w);
    const v = Math.floor(((y - e.y) / e.h) * e.spr.h);
    if (e.spr.px[(v * e.spr.w + u) * 4 + 3] > 0) return e.k;
  }
  return -1;
}
function fwPointer(e) {
  const k = fwPick(e.clientX, e.clientY);
  const cv = e.currentTarget;
  const s = k >= 0 ? state.farm.data?.byId.get(FW.ids[k]) : null;
  if (s) cv.setAttribute("data-tip", farmTip(s)); // shown through textContent: raw text, not escaped
  else cv.removeAttribute("data-tip");
  cv.classList.toggle("on", !!s);
  if (k !== FW.hover) {
    FW.hover = k;
    fwKick();
  }
}
function fwPointerOut(e) {
  e.currentTarget.removeAttribute("data-tip");
  if (FW.hover !== -1) {
    FW.hover = -1;
    fwKick();
  }
}
// Where a plant of the field on screen is drawn, in client px (the card stands beside it), or null.
function farmWalkRect(id) {
  if (!FW.cv || !FW.cv.isConnected || !FW.cam) return null;
  const k = FW.ids.indexOf(id);
  if (k < 0) return null;
  const q = FW.field.plants[k];
  const [sx, sy, d] = farmWalkProject(FW.cam, q.x, FW_BED, q.z);
  if (d < 0.35) return null;
  const w = (FW_PW * FW.cam.F) / d;
  const h = (FW_PH * FW.cam.F) / d;
  if (sx + w / 2 < 0 || sx - w / 2 > FW.Wi || sy < 0 || sy - h > FW.Hi) return null;
  const c = FW.cv.getBoundingClientRect();
  const left = c.left + (sx - w / 2) * FW.px;
  const top = c.top + (sy - h) * FW.px;
  return { left, top, right: left + w * FW.px, bottom: top + h * FW.px, width: w * FW.px, height: h * FW.px };
}

// Keys on a field you're looking at (farmKey, after the harvest deck): space or ↑/W walks in (farmWalkIn); inside, W A S D or the arrows
// walk and turn, space waters, return opens the plant in front of you. True when used, repeats included.
const FW_MOVE = new Set(["KeyW", "KeyA", "KeyS", "KeyD", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]);
function farmWalkKey(e) {
  if (!FW.cv || !FW.cv.isConnected) return false;
  if (FW.mode === "view") {
    if (e.code !== "ArrowUp" && e.code !== "KeyW" && e.code !== "Space") return false;
    if (e.code === "Space" && e.target.closest?.("button, a")) return false; // a focused control keeps its keys
    farmWalkIn();
    return true;
  }
  if (FW_MOVE.has(e.code)) {
    if (!FW.held.has(e.code)) {
      FW.held.add(e.code);
      farmUnselect();
    }
    fwKick();
    return true;
  }
  if ((e.code === "Space" || e.code === "Enter") && e.target.closest?.("button, a")) return false; // a focused control keeps its keys
  if (e.code === "Space") {
    if (!e.repeat) fwPour();
    return true;
  }
  if (e.code === "Enter") {
    if (!e.repeat && FW.aim >= 0) farmOpenPlant(FW.ids[FW.aim]);
    return true;
  }
  return false;
}
document.addEventListener("keyup", (e) => {
  if (e.key === "Meta") FW.held.clear(); // macOS sends no keyup for a letter let go while ⌘ is down
  else if (FW.held.delete(e.code)) fwKick();
});
window.addEventListener("blur", () => FW.held.clear());
document.addEventListener("visibilitychange", () => {
  if (!document.hidden) fwKick();
});

function farmRenderOne(p) {
  const f = state.farm;
  const st = byId("fm-stage");
  const W = st.clientWidth;
  const H = st.clientHeight;
  const px = W >= 600 ? 3 : 2;
  const Wi = Math.ceil(W / px);
  const Hi = Math.ceil(H / px);
  const top = Math.ceil((byId("fm-vbar").getBoundingClientRect().bottom - st.getBoundingClientRect().top) / px);
  const key = `${f.mode}|${p.key}`;
  if (FW.key !== key) { // a new field: the mascot starts on the grass in front of the bed
    FW.key = key;
    FW.mode = "view";
    FW.tw = null;
    FW.drops = [];
    FW.fx.clear();
    FW.held.clear();
    FW.field = null;
    FW.pet = null;
  }
  if (!FW.field || FW.field.plants.length !== p.sessions.length) {
    FW.field = farmWalkField(p.sessions.length);
    FW.props = fwProps(FW.field, p.key);
    const b = FW.field.bed;
    if (!FW.pet || FW.mode === "view") FW.pet = { x: b.x0 + (b.x1 - b.x0) * 0.3, z: b.z0 - 0.7, yaw: 0, face: -1, st: "idle", t: 0.6, path: [], k: -1, side: 1, drip: 0, step: 0 };
  }
  FW.ids = p.sessions.map((s) => s.id);
  FW.rest = p.kind === "rest";
  st.innerHTML = `<div class="fm-field"><canvas id="fm-walk" width="${Wi}" height="${Hi}" style="width:${Wi * px}px;height:${Hi * px}px" role="img" aria-label="${esc(`${p.name} · ${p.sessions.length} 个会话`)}"></canvas>
    <div class="fm-walkhint" id="fm-walkhint" hidden><b>W</b> <b>↑</b> 往前 · <b>S</b> <b>↓</b> 往后 · <b>A</b> <b>D</b> <b>←</b> <b>→</b> 转身 · <b>空格</b> 浇水 · <b>回车</b> 看面前这棵 · <b>Esc</b> 出来</div></div>`;
  const cv = st.querySelector("canvas");
  FW.cv = cv;
  FW.g = cv.getContext("2d");
  FW.g.imageSmoothingEnabled = false;
  if (Wi !== FW.Wi || Hi !== FW.Hi || !FW.img) {
    FW.img = FW.g.createImageData(Wi, Hi);
    FW.buf = new Uint32Array(FW.img.data.buffer);
    FW.colU = new Int32Array(Wi);
  }
  FW.px = px;
  FW.Wi = Wi;
  FW.Hi = Hi;
  FW.top = top;
  FW.view = farmWalkView(FW.field, Wi, Hi, top);
  if (!FW.pano || FW.pano.F !== FW.view.F) FW.pano = fwPano(FW.view.F);
  if (!FW.tw) FW.cam = FW.mode === "fp" ? fwEyeCam() : FW.view;
  FW.bg = "";
  FW.hover = -1;
  if (f.popId) {
    const k = FW.ids.indexOf(f.popId);
    if (k >= 0) FW.fx.set(k, performance.now());
  }
  cv.addEventListener("pointermove", fwPointer);
  cv.addEventListener("pointerleave", fwPointerOut);
  const field = st.querySelector(".fm-field");
  if (f.anim === "zin" && f.zoomFrom) {
    field.style.transformOrigin = `${f.zoomFrom.x}px ${f.zoomFrom.y}px`;
    field.classList.add("zin");
  }
  f.zoomFrom = null;
  fwSyncUi();
  fwDraw(performance.now());
  fwKick();
}

function farmFocus(key, from) { // from: the bed the click came from, to zoom out of it
  const f = state.farm;
  farmUnselect();
  if (from) {
    const a = from.getBoundingClientRect();
    const b = byId("fm-stage").parentElement.getBoundingClientRect(); // in 逐块 the field fills the farm box
    f.zoomFrom = { x: a.left - b.left + a.width / 2, y: a.top - b.top + a.height / 2 };
  }
  f.view = "one";
  f.focus = key;
  f.anim = "zin";
  renderFarmField();
  renderFarmPanel();
}

function farmStep(dir) {
  const f = state.farm;
  const L = f.list;
  const k = L.findIndex((p) => p.key === f.focus);
  if (k < 0 || L.length < 2) return;
  farmUnselect();
  f.focus = L[(k + dir + L.length) % L.length].key;
  renderFarmField();
  renderFarmPanel();
}

// ---- Right panel: 今天收成, the month, this field (or the tallest plants), 需要你看一眼 ----
function renderFarmPanel() {
  const f = state.farm;
  const now = Date.now();
  const harvest = farmHarvestList(f.data.sessions, now);
  const left = harvest.filter((s) => s.source !== "human");
  const done = harvest.length - left.length;
  const streak = farmStreak(f.data.judgedAt, now);
  const t = farmTally(harvest);
  const cal = farmCalendar(f.data.sessions, f.data.judgedAt, now, f.compact);
  const focus = f.view === "one" ? f.list.find((p) => p.key === f.focus) : null;
  const allDone = harvest.length > 0 && !left.length;
  const go = left.length ? `收 ${Math.min(FARM_ROUND, left.length)} 棵` : allDone ? "收完了" : "昨天和今天没有要收的";
  const bt = farmBoardTask(focus);
  if (bt) { // 逐块 on a task: the task itself takes the panel; the harvest shrinks to one row
    const was = byId("fm-panel").querySelector(".fm-t-scroll"); // a verdict re-renders the same task: keep your place in 每天
    const keep = was && was.dataset.task === focus.taskId ? was.scrollTop : 0;
    byId("fm-panel").innerHTML = `
      <section class="fm-card fm-mini"><div class="fm-mini-l"><span class="tnum"><b>${allDone ? done : left.length}</b> ${allDone ? "棵都收了" : "棵等你收"}</span><small>${FARM_ART.flame(streak.today)}连续 ${streak.days} 天</small></div>
        <button type="button" class="btn btn-primary btn-sm" data-fm-harvest ${left.length ? "" : "disabled"}>${left.length ? go : allDone ? "收完了" : "没有要收的"}</button></section>
      ${farmTaskCard(focus, bt)}`;
    if (keep) byId("fm-panel").querySelector(".fm-t-scroll").scrollTop = keep;
    return;
  }
  byId("fm-panel").innerHTML = `
    <section class="fm-card">
      <h2>今天收成<span class="r">${FARM_ART.flame(streak.today)}连续 ${streak.days} 天</span></h2>
      <div class="fm-big tnum">${allDone ? done : left.length}<small>${allDone ? "棵都收了" : "棵等你收"}</small></div>
      <div class="fm-oc" data-tip="昨天和今天结束、你说了 3 句以上的会话">${["s", "r", "o", "f", "u"].filter((o) => o !== "o" || t.o).map((o) => farmChip("antigravity", o, t[o])).join("")}</div>
      <div class="fm-bar"><i style="width:${harvest.length ? (done / harvest.length) * 100 : 0}%"></i></div>
      <button type="button" class="btn btn-primary fm-wide" data-fm-harvest ${left.length ? "" : "disabled"}>${go}</button>
    </section>
    <section class="fm-card fm-month"><h2>${cal.month} 月<span class="r">绿：那天的会话 · 金：收过</span></h2>${farmCalendarHtml(cal)}</section>
    ${focus ? farmFieldCard(focus) : farmRankCard()}
    ${farmAttentionCard()}`;
  farmFitPanel();
}

function farmCalendarHtml(cal) {
  const mm = farmP2(cal.month);
  const cells = cal.cells
    .map(
      (c) =>
        `<span class="d ${c.future ? "fut" : `l${c.level}`} ${c.today ? "today" : ""}"${c.future ? "" : ` data-tip="${mm}-${farmP2(c.day)} · ${c.n} 个会话${c.harvested ? " · 收过" : ""}"`}>${c.day}${c.harvested ? FARM_ART.STAMP : ""}</span>`
    )
    .join("");
  return `<div class="fm-cal">${["一", "二", "三", "四", "五", "六", "日"].map((w) => `<span class="wd">${w}</span>`).join("")}${"<span></span>".repeat(cal.lead)}${cells}</div>`;
}

function farmFieldCard(p) {
  const f = state.farm;
  const t = farmTally(p.sessions);
  const rt = farmRate(t);
  const q = farmQuality(p.sessions);
  const a = farmMainAgent(p.sessions);
  const tk = p.kind === "task" ? p.task : null;
  const sum = (g) => p.sessions.reduce((x, s) => x + g(s), 0);
  const link =
    p.kind === "task"
      ? `<button type="button" class="fm-link" data-jump-task="${esc(p.taskId)}">看这个任务 →</button>`
      : p.kind === "folder"
      ? `<button type="button" class="fm-link" data-jump-folder="${esc(p.taskId)}">看这个文件夹 →</button>`
      : "";
  return `<section class="fm-card"><h2>这块地${q ? `<span class="r"><span class="ov-q ${q.key}" data-tip="每 10 句纠偏 + 打断 ${q.frictionPer10.toFixed(2)} 次（纠偏按关键词粗估）">${q.label}</span></span>` : ""}</h2>
    ${tk && tk.summary && !f.compact ? `<div class="fm-dl two">${writtenByAi(tk.provider) ? `<span class="tv-ai-tag">AI</span>` : ""}${esc(tk.summary)}</div>` : ""}
    ${rt
      ? `<div class="fm-rate"><b class="tnum">${rt.pct}%</b><span>成功率 · 已判 ${rt.judged}</span></div><div class="fm-oc">${["s", "r", "o", "f", "u"].filter((o) => o !== "o" || t.o).map((o) => farmChip(a, o, t[o])).join("")}</div>`
      : `<div class="fm-rate"><span>${t.o ? `${t.o} 棵还在做${t.u ? `，${t.u} 棵待判` : ""}` : `${t.u} 棵都还待判`}，成功率先不算</span></div>`}
    <div class="fm-facts tnum"><span>${sum((s) => s.msgs)} 句</span><span>${fmtSecs(sum((s) => s.act))}</span><span>${fmtTokens(sum((s) => s.tokens))} token</span>${link}</div>
  </section>`;
}

// 逐块 on a task field: the panel shows the task (GET /api/board) — where it stands, its rhythm, each day's record.
function farmBoardTask(p) {
  return p && p.kind === "task" ? state.board.data?.byId?.get(p.taskId) || null : null;
}

// Read top to bottom like a journal page: what the task is and where it stands, the last two weeks in one
// sentence, then each day newest first, every session once with how you opened it and how the Agent ended it.
function farmTaskCard(p, t) {
  const f = state.farm;
  const B = state.board.data;
  const s = t.settings || {};
  const rt = farmRate(farmTally(p.sessions));
  const tags = ["stage", "posture", "energy"]
    .map((k) => [k, boardOptLabel(k, s[k])])
    .filter(([, v]) => v)
    .map(([k, v]) => `<span data-tip="${BOARD_FIELD_LABEL[k]}：${esc(v)}">${esc(v)}</span>`)
    .join("");
  const idle = t.idle_days == null ? "" : t.idle_days === 0 ? "今天动过" : t.idle_days === 1 ? "昨天动过" : `${t.idle_days} 天没动了`;
  const week = t.you_week_min ? `这周你在场约 ${boardDuration(t.you_week_min)}` : "这周还没动";
  const rate = rt ? `${f.win === 1 ? "今天" : `近 ${f.win} 天`}成功率 <b class="tnum">${rt.pct}%</b>，已判 ${rt.judged} 棵。` : "";
  const plantOf = (x) => {
    const fs = f.data.byId.get(x.session_id);
    return fs ? FARM_ART.top(fs.agent, 3, fs.outcome) : "";
  };
  const days = boardDayEntries(t.days)
    .map((d) => {
      const q = taskQualityLabel(d.msgs, d.corr, d.intr);
      const nums = [`${d.msgs} 句`, d.corr ? `纠偏 ${d.corr}` : "", d.intr ? `打断 ${d.intr}` : ""].filter(Boolean).join(" · ");
      const ended = d.ended
        .slice(0, 2)
        .map(
          (x) => `<button type="button" class="fm-ses" data-fm-plant="${esc(x.session_id)}" data-tip="打开这个会话">
            <span class="pi">${plantOf(x)}</span><span class="g">${esc(x.goal || FARM_NO_GOAL)}</span><span class="c tnum">${x.msgs} 句</span>
            ${x.last_line ? `<span class="said"><i>它最后说</i>${esc(x.last_line)}</span>` : ""}
          </button>`
        )
        .join("");
      const carried = d.sessions.filter((x) => !d.ended.includes(x));
      const more = d.ended.length > 2 ? `<span>还有 ${d.ended.length - 2} 个会话</span>` : "";
      const cont = carried.length
        ? `<span class="cont">接着做${carried
            .map((x) => `<button type="button" data-fm-plant="${esc(x.session_id)}" data-tip="「${esc(trunc(x.goal || FARM_NO_GOAL, 28))}」后来才收尾">${plantOf(x)}</button>`)
            .join("")}</span>`
        : "";
      return `<li class="fm-day">
          <div class="fm-day-hd"><b class="tnum">${esc(d.date.slice(5))}</b><span>${boardDayWord(d.date, B.today)}</span><span class="n tnum">${nums}</span><span class="ov-q ${q ? q.key : "none"} is-xs">${q ? q.label : "句少不判"}</span></div>
          ${ended}${more || cont ? `<p class="fm-day-more">${more}${cont}</p>` : ""}
        </li>`;
    })
    .join("");
  const lessons = (t.lessons || []).map((l) => `<li>${esc(l.title)}</li>`).join("");
  return `<section class="fm-card fm-task" aria-label="这件事">
    <h2 class="fm-t-name">${esc(t.title)}</h2>
    ${tags ? `<p class="fm-t-tags">${tags}</p>` : ""}
    ${t.summary ? `<p class="fm-t-sum">${writtenByAi(t.provider) ? `<span class="tv-ai-tag">AI</span>` : ""}${esc(t.summary)}</p>` : ""}
    <h3 class="fm-t-h">近两周</h3>
    ${boardStripHtml(t, true)}
    <p class="fm-t-note"><span>${week}${idle ? `，${idle}` : ""}。</span>${rate ? `<span>${rate}</span>` : ""}</p>
    <h3 class="fm-t-h">每天</h3>
    <div class="fm-t-scroll" data-task="${esc(p.taskId)}">
      ${days ? `<ol class="fm-days">${days}</ol>` : `<p class="fm-none">近两周没动。</p>`}
      ${lessons ? `<h3 class="fm-t-h">交接本里的经验</h3><ul class="fm-lessons">${lessons}</ul>` : ""}
    </div>
    <button type="button" class="fm-link fm-task-go" data-jump-task="${esc(t.task_id)}">看这个任务 →</button>
  </section>`;
}

function farmRankCard() {
  const f = state.farm;
  const M = FARM_METRICS[f.sort];
  const n = f.compact ? 3 : 5;
  const top = farmInWindow()
    .sort((a, b) => M.get(b) - M.get(a))
    .slice(0, n);
  return `<section class="fm-card"><h2>最高的 ${n} 棵<span class="r">按${M.label}</span></h2>
    ${top.length
      ? `<ol class="fm-rank">${top
          .map((s) => `<li><button type="button" data-fm-rank="${esc(s.id)}"><span>${FARM_ART.plant(s.agent, farmStageOf(s), s.outcome)}</span><span class="q">「${esc(s.goal || FARM_NO_GOAL)}」</span><span class="v tnum">${M.fmt(s)}</span></button></li>`)
          .join("")}</ol>`
      : `<p class="fm-none">这段时间还没有会话</p>`}
  </section>`;
}

// 需要你看一眼 (picked and worded in core-store), squeezed to what fits; 体检 and the full list stay one click away.
function farmAttentionCard() {
  const items = todayAttentionItemsHtml();
  return `<section class="fm-card fm-att"><h2>需要你看一眼<span class="r"><button type="button" class="fm-link" data-open-attn-all="1" hidden></button><button type="button" class="fm-link" data-open-vitals="1">体检</button></span></h2>
    ${items.length ? `<ol class="tv-one-attn is-compact">${items.join("")}</ol>` : `<p class="fm-none">这周没有要特别看的。</p>`}
  </section>`;
}

// One screen: whole 需要你看一眼 items give way first, then that card, then the month.
function farmFitPanel() {
  const el = byId("fm-panel");
  const att = el.querySelector(".fm-att");
  if (!att || !el.clientHeight) return;
  const over = () => el.scrollHeight > el.clientHeight + 0.5;
  const items = [...att.querySelectorAll(".tv-one-att")];
  let shown = items.length;
  while (shown > 0 && over()) items[--shown].hidden = true;
  const more = att.querySelector("[data-open-attn-all]");
  more.hidden = shown === items.length;
  more.textContent = `还有 ${items.length - shown} 条`;
  if (over()) att.hidden = true;
  if (over()) el.querySelector(".fm-month").hidden = true;
}

// ---- A plant: clicking it opens its conversation, with the plant's call on top ----
// The user (12-12): a plant should open its trace at once, no 看原对话 step, and the AI should look at it then.
// The AI judge runs only for a plant nobody has called yet (each call spends a little of the chosen AI's quota).
function farmOpenPlant(id) {
  const f = state.farm;
  if (!f.data?.byId.has(id)) { // a session the farm doesn't grow (the task page's older days): just its conversation
    openSessionDrawer(id);
    return;
  }
  f.sel = id;
  fwKick();
  openSessionDrawer(id, null, { plant: true });
  farmJudgePlant(id);
}

function farmUnselect() {
  state.farm.sel = "";
  fwKick();
}

// The row above the conversation: who grew it and its call (and whose call), your three buttons, then the AI's
// reasons, or that it is reading now, or why it didn't.
function farmPlantStripHtml(s) {
  const f = state.farm;
  const o = s.outcome;
  const me = s.source === "human";
  const ai = s.source === "llm";
  const good = farmGoodVerdict(s);
  const src = farmSourceLabel(s);
  const pb = (cls, label, text, on) => `<button type="button" class="fm-pb ${cls}${me && on ? " on" : ""}" data-fm-judge="${label}" data-fm-sid="${esc(s.id)}">${text}</button>`;
  const quote = s.quote
    ? s.event
      ? `<button type="button" class="dp-q" data-drawer-jump="${esc(s.event)}" data-tip="它依据你说的这一句，点了跳到那里">「${esc(s.quote)}」</button>`
      : `<p class="dp-q">「${esc(s.quote)}」</p>`
    : "";
  const note = f.plantNotes.get(s.id);
  const below = ai && (s.reason || s.quote)
    ? `<div class="dp-ai"><span class="k"><span class="tv-ai-tag">AI</span>替你看过这个会话${s.score == null ? "" : ` · 完成度 <b class="tnum">${s.score}</b>`}</span>${s.reason ? `<p>${esc(s.reason)}</p>` : ""}${quote}</div>`
    : me // your call stands: whatever the AI is doing with it is not shown
      ? ""
      : f.judgingIds.has(s.id)
        ? `<p class="dp-line is-busy"><span class="tv-ai-tag">AI</span>正在看这个会话，判完写在这里</p>`
        : note
          ? `<p class="dp-line">${esc(note)}</p>`
          : "";
  return `<div class="dp-hd">
      <span class="pi">${FARM_ART.plant(s.agent, Math.max(2, farmStageOf(s)), o)}</span>
      <div class="who">
        <div class="l1"><b>${esc(farmAgentName(s.agent))}</b><span class="ov-q ${FARM_TONE[o]}">${ai && o === "u" ? "说不准" : FARM_OUT[o]}${src ? ` · ${src}` : ""}</span></div>
        <span class="sp">${farmPlant(s.agent).plant} · ${farmTime(s.endedAt)} · ${esc(farmPlotName(s))}</span>
      </div>
      <div class="acts">${pb("bad", "failed", "翻车", o === "f")}${pb("wait", "ongoing", "还在做", o === "o")}${pb("good", good, `成了 · ${FARM_OUT[FARM_KEY[good]]}`, o === "s" || o === "r")}</div>
    </div>
    ${farmFacts(s)}
    ${below}`;
}

function renderDrawerPlant() {
  const el = byId("drawer-plant");
  if (!el) return;
  const s = state.drawerPlant ? state.farm.data?.byId.get(state.drawerPlant) : null;
  el.hidden = !s;
  el.innerHTML = s ? farmPlantStripHtml(s) : "";
}

// The AI's calls onto the plants (a field's or one plant's); a plant you called while it was reading stays yours.
function farmApplyVerdicts(verdicts) {
  const f = state.farm;
  for (const v of verdicts || []) {
    const s = f.data?.byId.get(v.session_id);
    if (!s || s.source === "human") continue;
    Object.assign(s, { outcome: FARM_KEY[v.label] || "u", source: "llm", reason: v.reason || "", score: v.score ?? null, quote: v.quote || "", event: v.event_id || "" });
  }
  state.tasksStale = true;
}

// An opened plant through the same judge as walking into a field (POST /api/farm/judge). One call at a time: plants
// opened while it runs wait and go together in the next, so clicking through a field never starts a pile of AI runs.
async function farmJudgePlant(id) {
  const f = state.farm;
  const s = f.data?.byId.get(id);
  if (!s || s.source !== "rule" || f.judgingIds.has(id)) return; // called already (yours or the AI's), or on its way
  if (selectedProvider() === "offline_heuristic") {
    f.plantNotes.set(id, "在 设置 › AI 订阅 选一个 AI，打开植物时它就会帮你判");
    renderDrawerPlant();
    return;
  }
  f.plantNotes.delete(id);
  f.judgingIds.add(id);
  f.plantQueue.push(id);
  renderDrawerPlant();
  if (f.plantJudging) return; // the call running now takes it next
  f.plantJudging = true;
  while (f.plantQueue.length) {
    const ids = f.plantQueue.splice(0);
    const go = ids.filter((x) => f.data?.byId.get(x)?.source === "rule"); // you called it while it waited
    try {
      const res = go.length ? await apiPost("/api/farm/judge", { provider: selectedProvider(), session_ids: go }) : {};
      farmApplyVerdicts(res.verdicts);
      const got = new Set((res.verdicts || []).map((v) => v.session_id));
      const why = res.errors?.length ? `：${res.errors[0]}` : "";
      go.filter((x) => !got.has(x)).forEach((x) => f.plantNotes.set(x, `AI 没判成${why}`));
    } catch (e) {
      go.forEach((x) => f.plantNotes.set(x, `AI 没判成：${e.message}`));
    } finally {
      ids.forEach((x) => f.judgingIds.delete(x));
    }
    farmAfterJudge(state.drawerPlant);
  }
  f.plantJudging = false;
}

// Your call, written straight away (POST /api/session/verdict). It overrides the rule for good: there is no undo,
// picking the other button changes it. The plant changes first; a failed write puts it back and says so.
async function farmJudge(id, label) {
  const f = state.farm;
  const s = f.data?.byId.get(id);
  const o = FARM_KEY[label];
  if (!s || !o || (s.source === "human" && s.outcome === o)) return;
  const prev = { outcome: s.outcome, source: s.source };
  const at = Date.now();
  s.outcome = o;
  s.source = "human";
  f.popId = id;
  f.data.judgedAt.push(at);
  state.tasksStale = true;
  farmAfterJudge(id);
  try {
    await apiPost("/api/session/verdict", { session_id: id, label });
  } catch (e) {
    s.outcome = prev.outcome;
    s.source = prev.source;
    const i = f.data.judgedAt.indexOf(at);
    if (i >= 0) f.data.judgedAt.splice(i, 1);
    showToast("没记上：" + e.message);
    farmAfterJudge(id);
  }
}

function farmAfterJudge(id) {
  if (state.drawerPlant === id) renderDrawerPlant();
  if (state.view !== "today" || !byId("fm")) return;
  renderFarmField();
  renderFarmPanel();
}

// ---- Harvest: rounds of 3 plants; each card helps you recall the session before you call it ----
// A call goes in as yours (POST /api/session/verdict): the task review reads your calls first, as its good and bad cases.
function farmMainTaskIds() {
  return new Set((state.board.data?.tasks || []).filter((t) => t.settings?.energy === "main").map((t) => t.task_id));
}

function farmLeft() {
  return farmHarvestList(state.farm.data.sessions, Date.now()).filter((s) => s.source !== "human");
}

function farmOpenDeck() {
  const f = state.farm;
  farmUnselect();
  const ids = farmHarvestRound(f.data.sessions, Date.now(), { metric: f.sort, mainTaskIds: farmMainTaskIds(), skipped: f.skipped });
  if (f.deck) clearTimeout(f.deck.timer);
  if (!ids.length) {
    farmCloseDeck();
    return;
  }
  f.deck = { ids, k: 0, picks: [], writes: [], anim: "", timer: 0, settled: false };
  ids.forEach(farmRecallLoad);
  renderFarmDeck();
}

// What helps you recall a session: its rhythm, the lines where it turned and the files its Agent wrote
// (GET /api/session/strip), read once. Resolves when the read is done either way.
function farmRecallLoad(id) {
  const f = state.farm;
  const had = f.recall.get(id);
  if (had && !had.error) return had.ready;
  const ready = apiGet("/api/session/strip", { id })
    .then((res) => f.recall.set(id, { strip: res.strip, files: Array.isArray(res.files) ? res.files : [], ready }))
    .catch((e) => f.recall.set(id, { error: e.message, ready }))
    .finally(() => {
      const d = f.deck;
      if (d && !d.timer && d.ids[d.k] === id) renderFarmDeck();
    });
  f.recall.set(id, { loading: true, ready });
  return ready;
}

function farmCloseDeck() {
  const f = state.farm;
  if (f.deck) clearTimeout(f.deck.timer);
  f.deck = null;
  renderFarmDeck();
  renderFarmPanel();
}

function renderFarmDeck() {
  const f = state.farm;
  const d = f.deck;
  const m = byId("fm-modal");
  if (!m) return;
  if (!d) {
    m.hidden = true;
    m.innerHTML = "";
    return;
  }
  m.hidden = false;
  if (d.k >= d.ids.length) {
    m.innerHTML = farmRoundEndHtml(d);
    return;
  }
  const s = f.data.byId.get(d.ids[d.k]);
  if (!s) { // gone after a refresh
    farmDeckAdvance();
    return;
  }
  m.innerHTML = farmRecallCardHtml(s, d);
}

// The round's 3 slots: the one on the table, then each plant as you called it.
function farmPipsHtml(d) {
  return d.ids
    .map((id, i) => {
      const p = d.picks[i];
      const s = state.farm.data.byId.get(id);
      const cls = p ? (p.v === "skip" ? "skip" : "done") : i === d.k ? "now" : "";
      return `<i class="${cls}">${p && p.v !== "skip" && s ? FARM_ART.plant(s.agent, 2, FARM_KEY[p.label]) : ""}</i>`;
    })
    .join("");
}

// One card: which task, when and where, the lines you said (开场 / 纠偏 / 打断 / 插话 / 收口), what the Agent
// handed over last, the rule's or the AI's call and why; then your call.
function farmRecallCardHtml(s, d) {
  const f = state.farm;
  const pick = d.picks[d.k];
  const prev = pick ? pick.prev : { outcome: s.outcome, source: s.source };
  const task = s.taskId ? f.data.tasks.find((t) => t.task_id === s.taskId) : null;
  const r = f.recall.get(s.id) || { loading: true };
  const x = r.strip;
  const pins = x?.pins || [];
  const said = (lb, q) => `<li class="np"><span class="lb">${lb}</span><q>${esc(q)}</q></li>`;
  const lines = pins
    .map((q, i) => {
      const ai = !!q.event_id && q.event_id === s.event; // the line the AI judge rested on
      return `<li${ai ? ` class="ai"` : ""}><button type="button" data-open-session="${esc(s.id)}"${q.event_id ? ` data-open-event="${esc(q.event_id)}"` : ""} data-tip="${ai ? "AI 判的时候依据的是这一句 · 打开原对话" : "打开原对话的这一句"}"><span class="cx-pin">${i + 1}</span><span class="lb">${esc(q.label)}</span>${q.moment_kind === "interrupt" ? "" : `<q>${esc(q.quote)}</q>`}</button></li>`;
    })
    .join("");
  const opener = pins.some((q) => q.moment_kind === "first") ? "" : said("开头", s.goal || FARM_NO_GOAL);
  const recall = x
    ? `${renderSessionStripSvg(x)}<ol class="fm-rc-lines">${opener}${lines}</ol>`
    : `<ol class="fm-rc-lines">${said("开头", s.goal || FARM_NO_GOAL)}</ol><p class="fm-rc-wait">${r.error ? `别的几句没读出来：${esc(r.error)}` : "正在找这个会话里的关键几句…"}</p>`;
  const head = task
    ? `<div class="nm">${esc(task.title)}</div>${task.summary ? `<p class="sum">${writtenByAi(task.provider) ? `<span class="tv-ai-tag">AI</span>` : ""}${esc(task.summary)}</p>` : ""}`
    : `<div class="nm">${esc(s.folderName || "没归进任务")}</div><p class="sum">这个会话还没归进哪件事。顶上的「AI 整理」会把它归进去。</p>`;
  const facts = [`你说了 ${s.msgs} 句`, s.queued ? `插话 ${s.queued}` : "", s.corr ? `纠偏 ${s.corr}` : "", s.esc ? `打断 ${s.esc}` : "", `时长 ${fmtSecs(s.act)}`]
    .filter(Boolean)
    .join(" · ");
  const rule =
    prev.source === "llm"
      ? `AI 判：${prev.outcome === "u" ? "说不准" : FARM_OUT[prev.outcome]}${s.score == null ? "" : ` · 完成度 ${s.score}`}`
      : prev.outcome === "u" ? "规则没判出来" : `规则判：${FARM_OUT[prev.outcome]}`;
  const why = (prev.source === "llm" || prev.outcome !== "u") && s.reason ? `（${esc(s.reason)}）` : "";
  const good = farmGoodVerdict(s);
  return `<div class="fm-mc fm-rc" role="dialog" aria-label="收成：第 ${d.k + 1} 棵，共 ${d.ids.length} 棵">
    <div class="top"><span class="fm-pips" aria-hidden="true">${farmPipsHtml(d)}</span><span class="tnum">第 ${d.k + 1} 棵 / ${d.ids.length}</span><span class="fm-rc-left tnum">今天还有 ${farmLeft().length} 棵没收</span><button type="button" class="x" data-fm-close-deck aria-label="先不收了">×</button></div>
    <div class="fm-rc-body">
      <div class="fm-rc-task">${head}</div>
      <div class="fm-rc-who"><span class="pi ${d.anim ? "pop-anim" : ""}">${FARM_ART.plant(s.agent, Math.max(2, farmStageOf(s)), d.anim || s.outcome)}</span>
        <div class="who"><div class="l1"><b>${esc(farmAgentName(s.agent))}</b> · ${farmWhen(x ? x.start_ms : 0, x ? x.end_ms : s.endedAt)}</div>
          <div class="l2 tnum">${facts}${s.folderName ? ` · <span data-tip="${esc(x?.display_dir || s.folderName)}">${esc(s.folderName)}</span>` : ""}</div></div></div>
      <div class="k">这个会话里你说的几句</div>
      ${recall}
      ${s.last ? `<div class="k">Agent 最后说</div><div class="fm-rc-ai"><p>${esc(s.last)}</p></div>` : ""}
    </div>
    <div class="fm-rc-foot"><span>${rule}${why}</span><button type="button" class="fm-link" data-open-session="${esc(s.id)}">看原对话 →</button></div>
    <div class="choice"><button type="button" class="bad" data-fm-pick="bad">翻车<span class="kbd">←</span></button><button type="button" class="wait" data-fm-pick="wait">还在做<span class="kbd">↑</span></button><button type="button" class="skip" data-fm-pick="skip">跳过<span class="kbd">↓</span></button><button type="button" class="good" data-fm-pick="good">成了 · ${FARM_OUT[FARM_KEY[good]]}<span class="kbd">→</span></button></div>
  </div>`;
}

// The round is over once its writes have landed, so the end card counts what was really saved.
function farmRoundSettle(d) {
  Promise.allSettled(d.writes).then(() => {
    d.settled = true;
    if (state.farm.deck === d) renderFarmDeck();
  });
}

function farmRoundEndHtml(d) {
  const f = state.farm;
  if (!d.settled) return `<div class="fm-mc fm-re" role="dialog" aria-label="这一轮"><p class="fm-rc-wait">正在记下…</p></div>`;
  const now = Date.now();
  const streak = farmStreak(f.data.judgedAt, now);
  const harvest = farmHarvestList(f.data.sessions, now);
  const done = harvest.filter((s) => s.source === "human").length;
  const kept = d.picks.filter((p) => p.v !== "skip" && f.data.byId.get(p.id)?.source === "human");
  const lost = d.picks.filter((p) => p.v !== "skip").length - kept.length;
  const skips = d.picks.filter((p) => p.v === "skip").length;
  const good = kept.filter((p) => p.v === "good").length;
  const wait = kept.filter((p) => p.v === "wait").length;
  const differs = (p) => p.prev.outcome !== "u" && p.prev.outcome !== FARM_KEY[p.label];
  const differed = kept.filter((p) => differs(p) && p.prev.source !== "llm").length;
  const differedAi = kept.filter((p) => differs(p) && p.prev.source === "llm").length;
  const filled = kept.filter((p) => p.prev.outcome === "u").length;
  const tasks = [...new Set(kept.map((p) => f.data.byId.get(p.id)?.taskId).filter(Boolean))]
    .map((id) => f.data.tasks.find((t) => t.task_id === id))
    .filter(Boolean);
  const basket = d.ids
    .map((id, i) => {
      const s = f.data.byId.get(id);
      const p = d.picks[i];
      const mine = p && p.v !== "skip" && s?.source === "human";
      return s ? `<span class="${mine ? "" : "skip"}">${FARM_ART.plant(s.agent, Math.max(2, farmStageOf(s)), mine ? s.outcome : "u")}</span>` : "";
    })
    .join("");
  const left = harvest.length - done;
  const notes = [
    differed ? `有 ${differed} 棵你判的跟规则不一样，以你的为准。` : "",
    differedAi ? `有 ${differedAi} 棵你判的跟 AI 不一样，以你的为准。` : "",
    filled ? `有 ${filled} 棵之前没判出来，你补上了。` : ""
  ].join("");
  const loop = kept.length
    ? `<div class="fm-re-loop"><p>${notes}你判过的会当成例子：下次让 AI 复盘时，它先看你判的，翻车的当反面，成了的当正面。${tasks.length ? "" : "这几棵还没归进哪件事，先点顶上的「AI 整理」。"}</p>${
        tasks.length
          ? `<div class="fm-re-go">${tasks
              .slice(0, 3)
              .map((t) => `<button type="button" class="fm-link" data-jump-task="${esc(t.task_id)}" data-jump-tab="review">去复盘「${esc(trunc(t.title, 14))}」→</button>`)
              .join("")}</div>`
          : ""
      }</div>`
    : "";
  return `<div class="fm-mc fm-re" role="dialog" aria-label="这一轮收好了">
    <div class="fm-re-basket">${basket}</div>
    <div class="fm-re-h">${kept.length ? `这一轮收了 ${kept.length} 棵` : "这一轮都没收"}</div>
    <div class="sub tnum">成了 ${good}${wait ? ` · 还在做 ${wait}` : ""} · 翻车 ${kept.length - good - wait} · 跳过 ${skips}${lost ? ` · ${lost} 棵没记上，再收一次` : ""}</div>
    <div class="fm-re-day tnum">${FARM_ART.flame(streak.today, 18)}<span>连续 ${streak.days} 天</span><span class="r" data-tip="昨天和今天结束、你说了 3 句以上的会话">收了 ${done} / ${harvest.length} 棵</span></div>
    <div class="fm-bar"><i style="width:${harvest.length ? (done / harvest.length) * 100 : 0}%"></i></div>
    ${loop}
    <div class="mfoot">${left ? `<button type="button" class="btn btn-secondary" data-fm-next-round>再收 ${Math.min(FARM_ROUND, left)} 棵</button>` : ""}<button type="button" class="btn btn-primary" data-fm-close-deck>回农场</button></div>
  </div>`;
}

function farmDeckAdvance() {
  const d = state.farm.deck;
  if (!d) return;
  clearTimeout(d.timer);
  d.timer = 0;
  d.k += 1;
  d.anim = "";
  if (d.k >= d.ids.length) farmRoundSettle(d);
  renderFarmDeck();
}

function farmPick(v) {
  const f = state.farm;
  const d = f.deck;
  // Dropped while the last pick is still showing: a double click or a quick second key would judge a card unseen.
  if (!d || d.timer || d.k >= d.ids.length) return;
  const s = f.data.byId.get(d.ids[d.k]);
  if (!s) {
    farmDeckAdvance();
    return;
  }
  const prev = { outcome: s.outcome, source: s.source };
  if (v === "skip") {
    f.skipped.add(s.id);
    d.picks[d.k] = { id: s.id, v, prev };
    d.anim = "";
  } else {
    const label = v === "bad" ? "failed" : v === "wait" ? "ongoing" : farmGoodVerdict(s);
    d.picks[d.k] = { id: s.id, v, label, prev };
    d.anim = FARM_KEY[label];
    d.writes.push(farmJudge(s.id, label));
  }
  renderFarmDeck();
  d.timer = setTimeout(farmDeckAdvance, v === "skip" ? 100 : 420);
}

// Clicks inside the farm. True when the farm used the click; links to other pages (看原对话, 看复盘, 体检,
// 看这个任务) go on to the app's handler.
function farmClick(e) {
  const t = e.target;
  if (!t?.closest || !t.closest("#fm")) return false;
  const f = state.farm;
  if (t.id === "fm-cu-overlay") {
    state.catchup.mode = "strip";
    state.catchup.awayMinutes = 0;
    postDesktopBridge("clearReturnBadge", {});
    renderCatchupUI();
    return true;
  }
  const b = t.closest("button");
  const d = b ? b.dataset : {};
  if (d.cuOpenIdx !== undefined) {
    state.catchup.focusIdx = Number(d.cuOpenIdx) || 0;
    state.catchup.mode = "expanded";
    postDesktopBridge("clearReturnBadge", {});
    renderCatchupUI();
    return true;
  }
  if (d.cuAct) {
    const act = d.cuAct;
    if (act === "expand") {
      state.catchup.mode = "expanded";
      postDesktopBridge("clearReturnBadge", {});
      renderCatchupUI();
      if (!state.catchup.brief && !state.catchup.loading) loadCatchupBrief({ force: false });
    } else if (act === "close" || act === "strip") {
      state.catchup.mode = "strip";
      state.catchup.awayMinutes = 0;
      postDesktopBridge("clearReturnBadge", {});
      renderCatchupUI();
    } else if (act === "collapse") {
      state.catchup.mode = "collapsed";
      renderCatchupUI();
    } else if (act === "refresh") {
      loadCatchupBrief({ force: true });
    }
    return true;
  }
  if (d.cuRun) {
    const [itemIdx, actIdx] = d.cuRun.split(":").map(Number);
    const item = state.catchup.brief?.items?.[itemIdx];
    const action = item?.suggestions?.[actIdx];
    if (item && action) catchupJumpToItem(item, action.prompt);
    return true;
  }
  if (d.cuJump !== undefined) {
    const item = state.catchup.brief?.items?.[Number(d.cuJump)];
    if (item) catchupJumpToItem(item, "");
    return true;
  }
  if (d.cuTrace) {
    openSessionDrawer(d.cuTrace);
    return true;
  }
  if (d.setReturnIdle !== undefined) {
    setReturnIdleMinutes(Number(d.setReturnIdle));
    return true;
  }
  const digestRow = t.closest("[data-cu-focus]");
  if (digestRow) {
    state.catchup.focusIdx = Number(digestRow.dataset.cuFocus) || 0;
    renderCatchupUI();
    return true;
  }
  if (d.fmMenu) {
    farmMenu(!f.menu);
    return true;
  }
  if (d.fmK) {
    const key = d.fmK;
    const v = key === "win" ? Number(d.fmV) : d.fmV;
    if (key === "view" && v === "all") {
      farmGoUp("all");
      return true;
    }
    if (key === "view" && v !== f.view) f.anim = "zin";
    f[key] = v;
    renderFarm();
    return true;
  }
  if (d.fmStep) {
    farmStep(Number(d.fmStep));
    return true;
  }
  if (d.fmEye !== undefined) {
    if (FW.mode === "fp") fwGo("view");
    else farmWalkIn();
    b.blur(); // so space and return go to the walk, not back to this button
    return true;
  }
  if (t.id === "fm-walk") {
    const k = fwPick(e.clientX, e.clientY);
    if (k >= 0) {
      farmOpenPlant(FW.ids[k]);
      return true;
    }
  }
  if (d.fmPlot) { // a bed clicked: zoom into its field, then open the plant under the pointer once the zoom lands
    const tl = t.closest(".fm-tl[data-fm-sid]");
    farmFocus(d.fmPlot, b);
    if (tl) setTimeout(() => farmOpenPlant(tl.dataset.fmSid), prefersReducedMotion() ? 0 : 320);
    return true;
  }
  if (d.fmPlant || d.fmRank) {
    farmOpenPlant(d.fmPlant || d.fmRank);
    return true;
  }
  if (d.fmHarvest !== undefined) {
    if (!b.disabled) farmOpenDeck();
    return true;
  }
  if (d.fmPick) {
    farmPick(d.fmPick);
    return true;
  }
  if (d.fmCloseDeck !== undefined) {
    farmCloseDeck();
    return true;
  }
  if (d.fmNextRound !== undefined) {
    farmOpenDeck();
    return true;
  }
  if (d.jumpTask && f.deck) farmCloseDeck(); // off to the task page: the round stays as it was saved
  farmUnselect();
  return false;
}

// Keys on the farm, from the app's keydown handler once nothing sits on top. True when used.
function farmKey(e) {
  const f = state.farm;
  if (e.metaKey || e.ctrlKey || e.altKey || !byId("fm") || !f.data) return false;
  if (f.deck) {
    const pick = { ArrowLeft: "bad", ArrowRight: "good", ArrowUp: "wait", ArrowDown: "skip", " ": "skip" }[e.key];
    if (!pick) return false;
    if (!e.repeat) farmPick(pick); // a held key must not judge the cards behind this one
    return true;
  }
  if (f.view === "one" && farmWalkKey(e)) return true;
  if (f.view === "one" && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
    farmStep(e.key === "ArrowLeft" ? -1 : 1);
    return true;
  }
  return false;
}

function farmEscape() {
  const f = state.farm;
  if (!byId("fm")) return;
  if (state.catchup.mode === "expanded") {
    state.catchup.mode = "strip";
    state.catchup.awayMinutes = 0;
    postDesktopBridge("clearReturnBadge", {});
    renderCatchupUI();
    return;
  }
  if (f.deck) farmCloseDeck();
  else if (f.view === "one") farmGoUp(FW.mode === "fp" ? "one" : "all");
}

// Up the farm's levels: 第一视角 › the field (逐块) › 总览. Esc, the breadcrumb and the 总览 switch all come here.
function farmGoUp(to) { // to: "one" leaves 第一视角 for the field; "all" goes on to 总览
  const f = state.farm;
  if (!byId("fm")) return;
  if (f.deck) farmCloseDeck();
  farmUnselect();
  if (FW.mode === "fp") fwGo("view"); // else coming back to this field would drop you into the walk
  if (to === "all" && f.view === "one") {
    f.view = "all";
    f.anim = "fade";
    renderFarmField();
    renderFarmPanel();
  }
}

// Walking into a field (空格, ↑/W or 第一视角) also hands its plants nobody has called yet to the AI judge.
function farmWalkIn() {
  fwGo("fp");
  farmJudgeField();
}

// The AI judge (POST /api/farm/judge): a fast model reads each plant nobody has called yet (your key lines, the Agent's
// last words) and calls it 成了 / 还在做 / 翻车 / 说不准, with a 完成度 and the line of yours it rests on.
// Your own calls are never touched, here or on the server.
async function farmJudgeField() {
  const f = state.farm;
  const p = f.view === "one" ? f.list.find((x) => x.key === f.focus) : null;
  const ids = p ? farmJudgeIds(p.sessions).filter((id) => !f.judgingIds.has(id)) : []; // an opened plant may be on its way
  if (!ids.length || f.judging) return;
  const provider = selectedProvider();
  if (provider === "offline_heuristic") {
    farmJudgeNote("在 设置 › AI 订阅 选一个 AI，它就能帮你判这块地", 5000);
    return;
  }
  f.judging = true;
  ids.forEach((id) => f.judgingIds.add(id));
  const t0 = Date.now();
  farmJudgeNote(`AI 正在判「${p.name}」的 ${ids.length} 棵…`);
  try {
    const res = await apiPost("/api/farm/judge", { provider, session_ids: ids });
    farmApplyVerdicts(res.verdicts);
    const secs = Math.max(1, Math.round((Date.now() - t0) / 1000));
    const miss = res.errors?.length ? `，有 ${res.errors.length} 批没判成` : "";
    farmJudgeNote(`AI 判完「${p.name}」：${farmJudgeSummary(res.verdicts) || "没给出判断"}（${secs} 秒${miss}）`, 8000);
  } catch (e) {
    farmJudgeNote(`AI 没判成：${e.message}`, 8000);
  } finally {
    f.judging = false;
    ids.forEach((id) => f.judgingIds.delete(id));
  }
  farmAfterJudge(f.sel);
  // You walked into another field while this one was being judged: that one goes next.
  if (FW.mode === "fp" && f.view === "one" && f.focus !== p.key) farmJudgeField();
}

function farmJudgeNote(text, ms = 0) {
  const el = byId("fm-judge");
  if (!el) return;
  clearTimeout(state.farm.noteTimer);
  el.textContent = text;
  el.hidden = false;
  if (ms) state.farm.noteTimer = setTimeout(() => (el.hidden = true), ms);
}

// 「需要你看一眼」 rows from `presence.first3` (picked and worded in core-store; SPEC §2).
function todayAttentionItemsHtml() {
  const items = state.todayData?.presence?.first3;
  return (Array.isArray(items) ? items : []).slice(0, 3).map((it) => {
    const link = String(it.link || "");
    let cta = "";
    if (link.startsWith("#review/")) {
      const [bad = "", good = ""] = link.slice("#review/".length).split("/"); // raw session ids, never URL-encoded
      if (bad && good) {
        cta = `<button type="button" class="tv-note-cta" data-open-contrast-bad="${esc(bad)}" data-open-contrast-good="${esc(good)}">看复盘</button>`;
      }
    } else if (link === "#vitals") {
      cta = `<button type="button" class="tv-note-cta" data-open-vitals="1">看体检</button>`;
    }
    const sprite = it.kind === "review" ? SPRITES.pest : it.kind === "vital" ? SPRITES.crop : SPRITES.sprout;
    return `
      <li class="tv-one-att">
        <span class="tv-note-ico" aria-hidden="true">${sprite}</span>
        <div class="tv-one-att-body">
          <b>${esc(it.title)}</b>
          ${it.detail ? `<p class="tv-one-att-dt">${esc(it.detail).replace(/\d{2}-\d{2}/g, '<span class="nowrap">$&</span>')}</p>` : ""}
        </div>
        ${cta}
      </li>`;
  });
}

// The session drawer is reused for the home's second layer; its subtitle is monospace only for ids.
function resetDrawerState() {
  state.drawer = { session: null, trace: null, files: [], open: new Set(), stepOpen: new Set(), steps: new Map() };
  state.drawerToken++; // a conversation still loading doesn't land in this drawer
  state.drawerPlant = ""; // these drawers are not a plant's: no plant row on top
  renderDrawerPlant();
  setDrawerLogo("");
  byId("drawer-panel").classList.remove("is-trace");
  byId("drawer-sub").classList.remove("mono");
}

// Second layer: the per-Agent checkup (SPEC §2 体检抽屉), in Gemini's column layout.
function openTodayVitalsDrawer() {
  const td = state.todayData || {};
  const { active, lowSample } = partitionAgentCheckup(td.baseline_checkup?.agent_cards || []);
  resetDrawerState();
  byId("drawer-title").textContent = "工具协作体检";
  byId("drawer-sub").textContent = "每个 Agent 看 4 项，和你自己过去 4 周比";
  byId("drawer-body").innerHTML = active.length
    ? `
      <div class="tv-checkup-cols" style="--ag-cols:${Math.min(2, active.length)};">
        ${active.map((ag) => renderAgentCheckupCol(ag, td.presence?.facts)).join("")}
      </div>
      ${
        lowSample.length
          ? `<div class="tv-low-sample-strip"><span class="tv-low-lbl">样本少</span><span>${lowSample
              .map((ag) => `${esc(ag.label)}（本周 ${ag.sessions} 个会话、${ag.msgs} 句，不到 50 句先不判）`)
              .join("；")}</span></div>`
          : ""
      }
      <p class="tv-one-drawer-note">浅色区间是你过去 4 周的常态，圆点是本周。纠偏目前按关键词粗估，约一半是误中，所以只给数字，不和常态比，也不上色。</p>`
    : `<p class="muted">扫描到近 5 周的本机记录后，这里会按 Agent 和你自己的常态比。</p>`;
  openDrawerAnimated();
}

function openTodayAttentionDrawer() {
  resetDrawerState();
  byId("drawer-title").textContent = "需要你看一眼";
  byId("drawer-sub").textContent = "按固定规则挑出，最多 3 条";
  byId("drawer-body").innerHTML = `<ol class="tv-one-attn is-drawer">${todayAttentionItemsHtml().join("")}</ol>`;
  openDrawerAnimated();
}

function renderAgentCheckupCol(ag, facts) {
  const dot = AGENT_DOT_COLOR[ag.agent_id] || "var(--ink-muted)";
  const verdictAi = describeAiText(ag.verdict, facts);
  const allVitals = ag.vitals || [];
  const recorded = allVitals.filter((v) => v.value != null && v.flag !== "not_recorded");
  const unrecorded = allVitals.filter((v) => v.value == null || v.flag === "not_recorded");
  const vitalsHtml = recorded
    .map((v) => {
      const flagInfo = vitalFlagMeta(v.flag, v.worse_when);
      const fmtVal = (x) =>
        (v.decimals > 0 ? Number(x).toFixed(v.decimals) : String(Math.round(Number(x)))) + (v.unit || "");
      const hi = Math.max(v.value, v.band_max ?? v.value, 0.1) * 1.3;
      const pos = (x) => Math.min(97, Math.max(3, (x / hi) * 100));
      const dotCls = flagInfo.tone === "warn" ? "is-warn" : flagInfo.tone === "gold" ? "is-gold" : flagInfo.tone === "good" ? "is-good" : "";
      const tip = [`${v.label}：本周 ${fmtVal(v.value)}`, v.band_text].filter(Boolean).join("；");
      // No band (粗估 / 样本少 / 无参考): a dot on an empty rail means nothing, so the row is just the number.
      const trackEl =
        v.band_min != null && v.band_max != null
          ? `<div class="ov-track" data-tip="${esc(tip)}">
            <span class="ov-rail"></span>
            <span class="ov-bandr" style="left:${pos(v.band_min).toFixed(1)}%;width:${Math.max(3, pos(v.band_max) - pos(v.band_min)).toFixed(1)}%"></span>
            <span class="ov-dot ${dotCls}" style="left:${pos(v.value).toFixed(1)}%"></span>
          </div>`
          : "";
      return `
        <div class="ov-vital">
          <div class="ov-vl">${esc(v.label)}<small>${esc(v.subtitle)}</small></div>
          <div class="ov-vv tnum">${esc(fmtVal(v.value))}</div>
          ${trackEl}
          <div class="ov-vb">${esc(v.band_text || "")}</div>
          <div class="ov-flag is-${esc(flagInfo.tone)}">${esc(flagInfo.label)}</div>
        </div>`;
    })
    .join("");
  return `
    <div class="tv-agent-col">
      <header class="tv-agent-col-head">
        <div class="tv-agent-name">
          <i class="tv-agent-swatch" style="background:${dot}"></i>
          <h3>${esc(ag.label)}</h3>
        </div>
        <span class="tv-agent-count tnum">${ag.sessions} 个会话 · ${ag.msgs} 句${ag.queued_msgs ? `（插话 ${ag.queued_msgs}）` : ""}</span>
      </header>
      ${verdictAi.isReady ? `<p class="tv-ag-verdict"><span class="tv-ai-tag">AI</span>${esc(verdictAi.text)}</p>` : ""}
      <div class="tv-vitals-list">${vitalsHtml}</div>
      ${
        unrecorded.length
          ? `<div class="tv-unrecorded-note">${esc(ag.label)} 的日志不记录${esc(unrecorded.map((v) => v.label).join("、"))}，这里只列有实测依据的几项。</div>`
          : ""
      }
    </div>`;
}

// ============================================================================
// View 2: Tasks — Single-Truth 30d Report Card + Evidence Review -> Card -> Skill
// ============================================================================

async function submitHumanVerdict(sessionId, label) {
  try {
    await apiPost("/api/session/verdict", { session_id: sessionId, label });
    const vLbl = VERDICT_META[label]?.label || label;
    showToast(`已改判为「${vLbl}」（人工判定优先，正在刷新成绩单）`);
    if (state.selectedTaskId) {
      await Promise.all([
        openTaskDetail(state.selectedTaskId, { silent: true, keepTab: true }),
        loadTasksList()
      ]);
      renderTasksView();
      updateChromeCounters();
    }
  } catch (e) {
    showToast("改判失败：" + e.message);
  }
}

function triggerTaskCaseReview(force = false) {
  const detail = state.activeTaskDetail;
  if (!detail || state.taskReviewLoading) return;
  if (state.taskReviewEventSource) {
    try { state.taskReviewEventSource.close(); } catch { /* ignore */ }
  }
  const taskId = detail.summary.task_id;
  const prov = selectedProvider();
  state.taskReviewLoading = true;
  state.tasksRightTab = "review";
  state.taskReviewStream = {
    taskId,
    stageLabel: "正在抽取带原话证据的转折点…",
    elapsedMs: 0,
    humanText: "",
    aiBlock: "",
    skillMd: "",
    error: ""
  };
  renderBreadcrumb();
  renderTasksView();

  const qs = new URLSearchParams({
    id: taskId,
    provider: prov,
    window: String(state.tasksWindowDays || 0),
    force: force ? "1" : "0"
  }).toString();
  const es = new EventSource(`/api/task/review/stream?${qs}`);
  state.taskReviewEventSource = es;

  const finish = () => {
    state.taskReviewLoading = false;
    try { es.close(); } catch { /* ignore */ }
    state.taskReviewEventSource = null;
    renderTasksView();
  };

  es.addEventListener("stage", (ev) => {
    const d = JSON.parse(ev.data);
    if (!state.taskReviewStream) return;
    state.taskReviewStream.stageLabel = d.label || state.taskReviewStream.stageLabel;
    state.taskReviewStream.elapsedMs = d.elapsed_ms || 0;
    renderTasksView();
  });

  es.addEventListener("tick", (ev) => {
    const d = JSON.parse(ev.data);
    if (!state.taskReviewStream) return;
    state.taskReviewStream.elapsedMs = d.elapsed_ms || state.taskReviewStream.elapsedMs;
    const cEl = byId("rev-stream-clock");
    if (cEl) cEl.textContent = `${(state.taskReviewStream.elapsedMs / 1000).toFixed(1)}s`;
  });

  const appendField = (field, domId) => (ev) => {
    const d = JSON.parse(ev.data);
    if (!state.taskReviewStream) return;
    state.taskReviewStream[field] += d.text || "";
    const el = byId(domId);
    if (el) el.textContent = state.taskReviewStream[field];
  };

  es.addEventListener("human_delta", appendField("humanText", "rev-stream-human"));
  es.addEventListener("ai_block_delta", appendField("aiBlock", "rev-stream-aiblock"));
  es.addEventListener("skill_delta", appendField("skillMd", "rev-stream-skill"));

  es.addEventListener("done", (ev) => {
    const d = JSON.parse(ev.data);
    if (d.review) {
      state.taskReviewMap[taskId] = { ...d.review, from_cache: Boolean(d.cached) };
    }
    state.taskReviewStream = null;
    finish();
    showToast(d.cached ? "已加载上次复盘结果" : `复盘完成 (${((d.elapsed_ms || 0) / 1000).toFixed(1)}s)`);
  });

  es.addEventListener("error_msg", (ev) => {
    const d = JSON.parse(ev.data);
    if (state.taskReviewStream) state.taskReviewStream.error = d.error || "复盘失败";
    finish();
    showToast("复盘失败：" + (d.error || "请检查模型通道"));
  });

  es.onerror = () => {
    if (state.taskReviewLoading) {
      if (state.taskReviewStream && !state.taskReviewStream.error) {
        state.taskReviewStream.error = "流式连接中断，请重试。";
      }
      finish();
    }
  };
}

function stripListPrefix(text) {
  return String(text || "").replace(/^\s*(?:\d+[.、)）]|[-•*])\s*/, "").trim();
}

function parsePromptUpgrade(raw) {
  const text = String(raw || "").trim();
  if (!text) return null;
  const cleanPiece = (s) =>
    s
      .replace(/^\s*(?:别这么说|不要说|反例|旧写法|以前这么说|原话|改成这么说|改说|建议改成|推荐说法|正例|新写法|改为|不如说)\s*[：:]\s*/i, "")
      .replace(/^[「“"'`]+|[」”"'`]+$/g, "")
      .trim();
  const arrowMatch = text.match(/^(.*?)\s*(?:→|->|=>)\s*(.*)$/s);
  if (arrowMatch) {
    const before = cleanPiece(arrowMatch[1]);
    const after = cleanPiece(arrowMatch[2]);
    if (before && after) return { before, after };
  }
  return null;
}

function getActiveTaskReview() {
  const detail = state.activeTaskDetail;
  if (!detail) return null;
  return state.taskReviewMap[detail.summary.task_id] || detail.instant_review || null;
}

function getReviewCandidateCards(rev, detail) {
  if (!rev) return [];
  if (Array.isArray(rev.candidate_cards) && rev.candidate_cards.length) {
    return rev.candidate_cards;
  }
  if (rev.playbook_title) {
    const reps = (detail?.representative_sessions || []).slice(0, 2);
    const evs = reps.length
      ? reps.map((r) => ({ session_id: r.session_id, event_id: r.event_id || null, quote_excerpt: r.quote || "" }))
      : (detail?.subtasks || [])
          .filter((s) => s.verdict_label === "recovered" || s.verdict_label === "failed")
          .slice(0, 2)
          .map((s) => ({ session_id: s.session_id, event_id: s.turning_point_event_id || null, quote_excerpt: s.turning_quote || s.goal || "" }));
    return [
      {
        title: rev.playbook_title,
        when_to_use: rev.playbook_when,
        do_this: rev.playbook_do,
        avoid: rev.playbook_avoid,
        dont_use_when: rev.playbook_boundary,
        workstream: detail?.summary?.role_id || null,
        evidence: evs
      }
    ];
  }
  return [];
}

async function saveCandidateCardFromReview(cardIdx) {
  const detail = state.activeTaskDetail;
  const rev = getActiveTaskReview();
  const cards = getReviewCandidateCards(rev, detail);
  const c = cards[cardIdx];
  if (!c) return;
  const evidence = Array.isArray(c.evidence) && c.evidence.length
    ? c.evidence
    : (detail?.subtasks || []).slice(0, 2).map((s) => ({
        session_id: s.session_id,
        event_id: s.turning_point_event_id || null,
        quote_excerpt: s.turning_quote || s.goal || ""
      }));
  try {
    const res = await apiPost("/api/playbooks/save", {
      title: c.title,
      when_to_use: c.when_to_use,
      do_this: c.do_this,
      avoid: c.avoid,
      dont_use_when: c.dont_use_when,
      workstream: c.workstream || detail?.summary?.role_id || null,
      evidence
    });
    const key = `${detail?.summary?.task_id}:${cardIdx}`;
    state.savedCandHashes.add(key);
    await loadAllData();
    if (res.deduped || res.deduplicated) {
      showToast("记忆库里已有相同规则，已自动去重（未重复建卡）");
    } else {
      showToast("已收进「记忆」，确认后即可生效");
    }
  } catch (e) {
    showToast("存入失败：" + e.message);
  }
}

async function packageTaskSkill(force = false) {
  const detail = state.activeTaskDetail;
  if (!detail || state.skillPackLoading) return;
  const taskId = detail.summary.task_id;
  if (!force && state.skillPackMap[taskId]) return;
  state.skillPackLoading = true;
  renderTasksView();
  try {
    const res = await apiPost("/api/skills/package", {
      task_id: taskId,
      provider: selectedProvider()
    });
    state.skillPackMap[taskId] = res;
  } catch (e) {
    showToast("打包 Skill 失败：" + e.message);
  } finally {
    state.skillPackLoading = false;
    renderTasksView();
  }
}

function estimateTokensRough(text) {
  const s = String(text || "");
  if (!s) return 0;
  return Math.ceil(s.length / 3.2);
}

function getActiveSkillPack() {
  const detail = state.activeTaskDetail;
  if (!detail) return null;
  const packed = state.skillPackMap[detail.summary.task_id];
  if (packed) return packed;
  const rev = getActiveTaskReview();
  if (rev?.skill_markdown) {
    return {
      skill_name: rev.skill_name || "workflow-skill",
      skill_markdown: rev.skill_markdown,
      ai_context_block: rev.ai_context_block || "",
      token_estimate: estimateTokensRough(rev.skill_markdown),
      token_limit: 500,
      recommended_project_dir: detail.summary.folder_path || null
    };
  }
  return null;
}

async function installReviewSkill() {
  const detail = state.activeTaskDetail;
  const pack = getActiveSkillPack();
  if (!pack || state.installingSkill) return;

  const target = state.skillInstallTarget || "project_claude";
  const isGlobal = target.startsWith("global_");
  const agent = target.endsWith("both") ? "both" : target.endsWith("codex") ? "codex" : "claude-code";
  const projectDir = !isGlobal ? pack.recommended_project_dir || detail?.summary?.folder_path || null : null;

  state.installingSkill = true;
  renderTasksView();
  try {
    const res = await apiPost("/api/skills/install", {
      skill_name: pack.skill_name || "workflow-skill",
      skill_markdown: pack.skill_markdown || "",
      agent,
      scope: isGlobal ? "global" : "project",
      project_dir: projectDir
    });
    state.installedSkills.add(`${pack.skill_name}:${target}`);
    const outPath = (res.paths && res.paths.length > 1) ? res.paths.join(" & ") : res.path;
    showToast(`已安装 Skill：${outPath}`);
  } catch (e) {
    showToast("安装失败：" + e.message);
  } finally {
    state.installingSkill = false;
    renderTasksView();
  }
}

function copyActiveSkillPack() {
  const pack = getActiveSkillPack();
  if (!pack) return;
  if (state.reviewSkillFormat === "block" && pack.ai_context_block) {
    copyText(pack.ai_context_block, "已复制 <agent-playbook> 轻量规则块");
  } else if (pack.skill_markdown) {
    copyText(pack.skill_markdown, "已复制完整 SKILL.md");
  }
}

function downloadReviewSkillMd() {
  const pack = getActiveSkillPack();
  if (!pack) return;
  const blob = new Blob([pack.skill_markdown || ""], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `${pack.skill_name || "workflow"}-SKILL.md`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  showToast(`已下载 ${pack.skill_name || "workflow"}-SKILL.md`);
}

function renderTaskCaseReviewPane(detail) {
  const s = detail.summary;
  const rs = state.taskReviewStream && state.taskReviewStream.taskId === s.task_id ? state.taskReviewStream : null;
  if (rs) {
    const aiStreamTxt = state.reviewSkillFormat === "skill" ? rs.skillMd : rs.aiBlock || rs.skillMd || "";
    const humanBodyHtml = rs.humanText
      ? `<pre class="snippet-pre" id="rev-stream-human">${esc(rs.humanText)}</pre>`
      : `<div id="rev-stream-human">${renderStardewMiniLoading("正在提炼协作复盘要点…", "抽取真实纠偏原话与改进建议")}</div>`;
    const aiBodyHtml = aiStreamTxt
      ? `<pre class="ai-code-pre mono" id="${state.reviewSkillFormat === "skill" ? "rev-stream-skill" : "rev-stream-aiblock"}">${esc(aiStreamTxt)}</pre>`
      : `<div id="${state.reviewSkillFormat === "skill" ? "rev-stream-skill" : "rev-stream-aiblock"}">${renderStardewMiniLoading("正在整理可复用 Agent 经验卡…", "完成后一键收进记忆库")}</div>`;
    const revSteps = ["抽取关键转折点", "对比好坏轨迹", "提炼经验卡与建议"];
    const revIdx = rs.humanText ? (aiStreamTxt ? 2 : 1) : 0;
    return `
      <div class="review-pane-shell">
        <div style="padding:10px 14px 4px;">
          ${
            rs.error
              ? `<div class="sdv-load-card" style="border-color:rgba(184,66,27,0.35);padding:12px 16px;">
                   <div class="sdv-load-head">
                     <div class="sdv-load-title"><span class="tag tag-warn">复盘中断</span><span>${esc(rs.stageLabel)}</span></div>
                     <div style="display:flex;align-items:center;gap:8px;">
                       <button type="button" class="btn btn-primary btn-xs" id="btn-run-task-review">重试</button>
                       <button type="button" class="btn btn-secondary btn-xs" id="btn-dismiss-rev-err">返回</button>
                     </div>
                   </div>
                 </div>`
              : renderStardewLoadingScene({
                  stageLabel: rs.stageLabel,
                  elapsedMs: rs.elapsedMs,
                  steps: revSteps,
                  activeStepIdx: revIdx,
                  showCancel: false,
                  clockId: "rev-stream-clock"
                })
          }
        </div>
        <div class="review-dual-grid">
          <section class="review-col review-col-human">
            <div class="review-col-head"><h3>协作复盘</h3><span class="muted" style="font-size:11.5px;">下次怎么提要求更省心</span></div>
            <div class="review-col-body">${humanBodyHtml}</div>
          </section>
          <section class="review-col review-col-ai">
            <div class="review-col-head"><h3>Agent 经验</h3><span class="muted mono" style="font-size:11px;">经验卡与 Skill</span></div>
            <div class="review-ai-code-wrap">${aiBodyHtml}</div>
          </section>
        </div>
      </div>`;
  }

  const rev = getActiveTaskReview();
  if (!rev) {
    return `
      <div class="review-pane-shell is-scrollable">
        <div class="review-top-bar">
          <div class="review-top-left">
            <h2 class="review-task-title">${esc(s.task_name)}</h2>
            <span class="muted review-hint">还没复盘。复盘会对照会话原话，写出下次怎么说，并提炼经验卡草稿。</span>
          </div>
          <button type="button" class="btn btn-primary btn-sm" id="btn-run-task-review">开始复盘</button>
        </div>
        ${
          detail.contrast_pair
            ? `<div class="review-contrast">${renderContrastReviewHtml(detail.contrast_pair)}</div>`
            : `<p class="muted review-contrast">这件事里还没有能对照的一坎坷、一较顺两个会话。</p>`
        }
      </div>`;
  }

  const takeaways = (Array.isArray(rev.human_takeaways) && rev.human_takeaways.length
    ? rev.human_takeaways
    : [rev.good_summary, rev.bad_summary, rev.why_good_vs_bad].filter(Boolean)
  ).slice(0, 3);

  const parsedUpgrade = parsePromptUpgrade(rev.human_prompt_upgrade);
  const upgradeHtml = parsedUpgrade
    ? `
      <div class="prompt-upgrade-card">
        <div class="prompt-row prompt-before">
          <span class="prompt-label">别这么说</span>
          <p class="prompt-text">${esc(parsedUpgrade.before)}</p>
        </div>
        <div class="prompt-row prompt-after">
          <span class="prompt-label">改成这么说</span>
          <p class="prompt-text">${esc(parsedUpgrade.after)}</p>
        </div>
      </div>`
    : "";

  const goodPts = Array.isArray(rev.good_points) ? rev.good_points.map((p) => ({ kind: "good", ...p })) : [];
  const badPts = Array.isArray(rev.bad_points) ? rev.bad_points.map((p) => ({ kind: "bad", ...p })) : [];
  const findings = goodPts.length || badPts.length ? [...goodPts, ...badPts] : (Array.isArray(rev.evidence_findings) ? rev.evidence_findings : []);

  const findingsHtml = findings.length
    ? `<div class="evidence-findings">
         <div class="cell-label">关键对话拆解</div>
         ${findings
           .slice(0, 6)
           .map((f) => {
             const refs = (f.refs || f.evidence_refs || f.session_ids || []).slice(0, 3);
             return `
               <div class="finding-item">
                 <p class="finding-text">
                   <strong class="${f.kind === "bad" ? "warn-text" : "ok-text"}">${f.kind === "bad" ? "差在哪" : "好在哪"}：</strong>
                   ${esc(f.text || f.summary || "")}
                 </p>
                 ${
                   refs.length
                     ? `<div class="evidence-ref-row">
                          ${refs
                            .map((r) => {
                              const sid = typeof r === "string" ? r : r.session_id;
                              const sh = typeof r === "string" ? "" : r.short_id;
                              const q = typeof r === "string" ? "" : (r.quote || r.quote_excerpt || "");
                              const refTag = fmtShortRefId(sid, sh);
                              const lbl = `${refTag}${q ? ` 「${q.slice(0, 22)}」` : ""}`;
                              return `<button type="button" class="ev-ref-chip mono" data-open-session="${esc(sid)}">${esc(lbl)}</button>`;
                            })
                            .join("")}
                        </div>`
                     : ""
                 }
               </div>`;
           })
           .join("")}
       </div>`
    : `<details class="drawer-fold">
         <summary>展开正反案例摘要</summary>
         <div style="margin-top:8px;display:flex;flex-direction:column;gap:8px;font-size:12.5px;">
           <div><strong class="ok-text">做对了：</strong>${esc(rev.good_summary || "暂无")}</div>
           <div><strong class="warn-text">翻车点：</strong>${esc(rev.bad_summary || "暂无")}</div>
         </div>
       </details>`;

  const candCards = getReviewCandidateCards(rev, detail);
  const aiMode = state.reviewAiMode === "skill" ? "skill" : "cards";
  const hasProjectFolder = Boolean(s.folder_path);
  const effectiveTarget = !hasProjectFolder && state.skillInstallTarget.startsWith("project_")
    ? "global_claude"
    : state.skillInstallTarget;

  const rightBodyHtml =
    aiMode === "cards"
      ? `
        <div class="review-col-body">
          ${
            candCards.length
              ? candCards
                  .map((c, idx) => {
                    const saved = state.savedCandHashes.has(`${s.task_id}:${idx}`);
                    const evList = Array.isArray(c.evidence) ? c.evidence : (c.evidence_session_ids || []).map((id) => ({ session_id: id }));
                    return `
                      <article class="cand-card-preview">
                        <div class="cand-card-head">
                          <h4 class="cand-card-title">${esc(c.title)}</h4>
                          <button type="button" class="btn ${saved ? "btn-secondary" : "btn-primary"} btn-xs" data-save-cand-idx="${idx}" ${saved ? "disabled" : ""}>
                            ${saved ? "已收进 ✓" : "收进记忆"}
                          </button>
                        </div>
                        <div class="cand-kv"><span class="muted">适用：</span>${esc(c.when_to_use)}</div>
                        <div class="cand-kv"><strong class="ok-text">做法：</strong>${esc(c.do_this)}</div>
                        <div class="cand-kv"><strong class="warn-text">避坑：</strong>${esc(c.avoid)}</div>
                        <div class="cand-kv"><span class="muted">不适用场景：</span><span class="muted">${esc(c.dont_use_when)}</span></div>
                        ${
                          evList.length
                            ? `<div class="evidence-ref-row">
                                 <span class="muted" style="font-size:11px;">引用证据 (${evList.length})：</span>
                                 ${evList
                                   .slice(0, 3)
                                   .map((ev) => {
                                     const sid = typeof ev === "string" ? ev : ev.session_id;
                                     const sh = typeof ev === "string" ? "" : ev.short_id;
                                     return `<button type="button" class="ev-ref-chip mono" data-open-session="${esc(sid)}">${esc(fmtShortRefId(sid, sh))}</button>`;
                                   })
                                   .join("")}
                               </div>`
                            : ""
                        }
                      </article>`;
                  })
                  .join("")
              : `<div class="empty-box"><p class="muted">当前样本证据不足，暂未提炼出经验卡。点击右上角「开始复盘」分析关键转折点。</p></div>`
          }
        </div>
        <div class="review-ai-foot">
          <span class="muted" style="font-size:11.5px;">收进后在「记忆」里确认即可生效</span>
          <button type="button" class="btn btn-secondary btn-xs" style="margin-left:auto;" data-review-ai-mode="skill">导出 Skill</button>
        </div>`
      : (() => {
          if (state.skillPackLoading) {
            return `<div class="review-col-body" style="justify-content:center;align-items:center;"><div class="empty-box"><span class="stream-spinner"></span><p class="muted" style="margin:0;">正在生成轻量 SKILL.md（≤500 token）…</p></div></div>`;
          }
          const pack = getActiveSkillPack();
          if (!pack) {
            return `<div class="review-col-body" style="justify-content:center;align-items:center;">
              <div class="empty-box">
                <strong>导出轻量 Skill（≤500 token）</strong>
                <p class="muted" style="margin:0;">优先安装到项目目录，避免把项目专属规则污染到全局。</p>
                <button type="button" class="btn btn-primary btn-sm" id="btn-package-skill">生成 Skill</button>
              </div>
            </div>`;
          }
          const fmt = state.reviewSkillFormat === "skill" ? "skill" : "block";
          const hasBlock = Boolean(pack.ai_context_block && pack.ai_context_block.trim());
          const showFmt = fmt === "block" && hasBlock ? "block" : "skill";
          const codeTxt = showFmt === "block" ? pack.ai_context_block : pack.skill_markdown || "";
          const tokEst = pack.token_estimate ?? estimateTokensRough(codeTxt);
          const tokLim = pack.token_limit ?? 500;
          const isInstalled = state.installedSkills.has(`${pack.skill_name}:${effectiveTarget}`);
          return `
            <div class="review-ai-code-wrap">
              <div class="ai-subtabs">
                <div class="ai-format-tabs" role="tablist">
                  <button type="button" class="ai-tab-btn ${showFmt === "block" ? "active" : ""}" data-skill-fmt="block" ${!hasBlock ? "disabled" : ""}>规则块</button>
                  <button type="button" class="ai-tab-btn ${showFmt === "skill" ? "active" : ""}" data-skill-fmt="skill">SKILL.md</button>
                </div>
                <span class="mono muted" style="font-size:11px;">${tokEst} / ${tokLim} tok</span>
              </div>
              <pre class="ai-code-pre mono">${esc(codeTxt)}</pre>
            </div>
            <div class="review-ai-foot">
              <select class="select-field skill-target-select" id="skill-target-select" aria-label="Skill 安装目标">
                ${hasProjectFolder ? `<option value="project_claude" ${effectiveTarget === "project_claude" ? "selected" : ""}>项目 .claude/skills</option>` : ""}
                ${hasProjectFolder ? `<option value="project_codex" ${effectiveTarget === "project_codex" ? "selected" : ""}>项目 .agents/skills</option>` : ""}
                ${hasProjectFolder ? `<option value="project_both" ${effectiveTarget === "project_both" ? "selected" : ""}>项目双目录同时装</option>` : ""}
                <option value="global_claude" ${effectiveTarget === "global_claude" ? "selected" : ""}>全局 ~/.claude/skills</option>
                <option value="global_codex" ${effectiveTarget === "global_codex" ? "selected" : ""}>全局 ~/.agents/skills</option>
              </select>
              <button type="button" class="btn btn-primary btn-xs" id="btn-copy-ai-pack">复制</button>
              <button type="button" class="btn btn-secondary btn-xs" id="btn-install-skill" ${state.installingSkill ? "disabled" : ""}>
                ${state.installingSkill ? "安装中…" : isInstalled ? "已安装 ✓" : "安装 Skill"}
              </button>
              <button type="button" class="ghost-link-btn" style="margin-left:auto;" id="btn-dl-skill-md">.md</button>
            </div>`;
        })();

  return `
    <div class="review-pane-shell">
      <div class="review-top-bar">
        <div class="review-top-left">
          <h2 class="review-task-title">${esc(s.task_name)}</h2>
          <span class="tag mono">${esc(providerBadgeLabel(rev.provider))}${rev.from_cache ? " · 已缓存" : ""}</span>
          <span class="muted mono" style="font-size:11.5px;">已判 ${s.judged_count} · 成功率 ${s.success_rate_pct != null ? `${s.success_rate_pct}%` : "--"}</span>
          ${rev.stale ? `<span class="muted" style="font-size:11.5px;">这次复盘之后，又有会话判过了，可以重新复盘</span>` : ""}
        </div>
        <div style="display:flex;gap:6px;align-items:center;">
          ${rev.from_cache ? `<button type="button" class="btn btn-secondary btn-sm" id="btn-rerun-task-review">重新复盘</button>` : ""}
          <button type="button" class="btn btn-primary btn-sm" id="btn-run-task-review">开始复盘</button>
        </div>
      </div>

      <div class="review-dual-grid">
        <section class="review-col review-col-human" aria-label="协作复盘">
          <div class="review-col-head">
            <h3>协作复盘</h3>
            <span class="muted" style="font-size:12px;">下次怎么提要求更省心</span>
          </div>
          <div class="review-col-body">
            ${
              detail.contrast_pair
                ? `<details class="ov-more" style="margin:0 0 10px;">
                     <summary style="color:var(--accent);font-weight:600;">看两个会话的对照（坎坷 vs 较顺）</summary>
                     <div style="margin-top:10px;">${renderContrastReviewHtml(detail.contrast_pair, { showBack: false })}</div>
                   </details>`
                : ""
            }
            <ol class="takeaway-list">
              ${takeaways
                .map(
                  (item, i) => `
                  <li class="takeaway-item">
                    <span class="takeaway-num mono">${i + 1}</span>
                    <span class="takeaway-text">${esc(stripListPrefix(item))}</span>
                  </li>`
                )
                .join("")}
            </ol>
            ${upgradeHtml}
            ${findingsHtml}
          </div>
        </section>

        <section class="review-col review-col-ai" aria-label="Agent 经验与 Skill">
          <div class="review-col-head">
            <h3>Agent 经验</h3>
            <div class="ai-format-tabs" role="tablist">
              <button type="button" class="ai-tab-btn ${aiMode === "cards" ? "active" : ""}" data-review-ai-mode="cards">经验卡 (${candCards.length})</button>
              <button type="button" class="ai-tab-btn ${aiMode === "skill" ? "active" : ""}" data-review-ai-mode="skill">导出 Skill</button>
            </div>
          </div>
          ${rightBodyHtml}
        </section>
      </div>
    </div>
  `;
}

function cleanDisplayLine(text) {
  return String(text || "")
    .replace(/\[([^\]]+)\]\((?:file|https?):\/\/[^)]+\)/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

function pickTaskPlotSprite(t) {
  const ok = (t.smooth_count || 0) + (t.recovered_count || 0);
  const fail = t.failed_count || 0;
  if (t.success_rate_pct != null && t.success_rate_pct >= 85 && ok >= 2) return SPRITES.goldStar;
  if (fail > 0 && (t.success_rate_pct == null || t.success_rate_pct < 60)) return SPRITES.pest;
  if (ok > 0) return SPRITES.crop;
  return SPRITES.sprout;
}

function renderTaskHarvestBar(s, opts = {}) {
  const total = Math.max(1, (s.smooth_count || 0) + (s.recovered_count || 0) + (s.failed_count || 0) + (s.unknown_count || 0));
  const pSmooth = ((s.smooth_count || 0) / total) * 100;
  const pRec = ((s.recovered_count || 0) / total) * 100;
  const pFail = ((s.failed_count || 0) / total) * 100;
  const pUnk = Math.max(0, 100 - pSmooth - pRec - pFail);
  const cls = opts.mini ? "hm-hbar is-mini" : "hm-hbar";
  return `
    <div class="${cls}" role="img" aria-label="顺利 ${s.smooth_count}、先错后对 ${s.recovered_count}、翻车 ${s.failed_count}、待判 ${s.unknown_count}">
      ${pSmooth > 0 ? `<i class="seg-smooth" style="width:${pSmooth.toFixed(1)}%" data-tip="顺利 ${s.smooth_count} 次"></i>` : ""}
      ${pRec > 0 ? `<i class="seg-rec" style="width:${pRec.toFixed(1)}%" data-tip="先错后对 ${s.recovered_count} 次"></i>` : ""}
      ${pFail > 0 ? `<i class="seg-fail" style="width:${pFail.toFixed(1)}%" data-tip="翻车 ${s.failed_count} 次"></i>` : ""}
      ${pUnk > 0 ? `<i class="seg-unk" style="width:${pUnk.toFixed(1)}%" data-tip="待判 ${s.unknown_count} 次"></i>` : ""}
    </div>`;
}

function renderTaskDetailRightHtml() {
  const bt = state.tasksRightTab === "detail" && boardOn() ? boardTask() : null;
  if (bt && (state.taskDetailLoading || !state.activeTaskDetail)) {
    // The board sections don't wait for the 成绩单 (/api/task), and show without one.
    const tail = state.taskDetailLoading
      ? renderStardewMiniLoading("正在读这件事的会话…", "")
      : `<div class="empty-box"><p class="muted" style="margin:0;">这件事${state.tasksWindowDays > 0 ? `近 ${state.tasksWindowDays} 天` : ""}没有会话，下面没有成绩单。</p></div>`;
    return `<div class="hm-detail-scroll">${boardTitleHtml(bt)}${boardSectionsHtml(bt)}${tail}</div>`;
  }
  if (state.taskDetailLoading) {
    return `<div class="hm-detail-scroll">${renderStardewMiniLoading("正在巡视这块任务田地…", "读取近期协作轨迹、成果与可视化对照")}</div>`;
  }
  const detail = state.activeTaskDetail;
  if (!detail) {
    return `<div class="hm-detail-scroll"><div class="empty-box" style="margin:24px;"><strong>选择左侧任意任务田块</strong><p class="muted">一眼看清进展、AI 总结判断与轨迹节奏，不需要翻阅长段文字。</p></div></div>`;
  }
  if (state.tasksRightTab === "review") {
    return renderTaskCaseReviewPane(detail);
  }

  const s = detail.summary;
  const allSubs = detail.subtasks || [];
  const filtered = !state.subtaskVerdictFilter
    ? allSubs
    : allSubs.filter((x) => x.verdict_label === state.subtaskVerdictFilter);

  const windowLbl = state.tasksWindowDays > 0 ? `近 ${state.tasksWindowDays} 天` : "全部时间";
  const okCount = s.smooth_count + s.recovered_count;
  const totalSaid = Number(s.total_turns || 0) + Number(s.total_queued || 0);
  const qual = taskQualityLabel(totalSaid, s.total_corrections || 0, s.total_interrupts || 0);
  const qualBadgeHtml = qual
    ? `<span class="ov-q ${qual.key}" data-tip="每 10 句纠偏 + 打断 ${qual.frictionPer10.toFixed(2)}（粗估）">${qual.label}</span>`
    : s.success_rate_pct != null
    ? `<span class="ov-q ${s.success_rate_pct >= 80 ? "good" : s.success_rate_pct >= 50 ? "mid" : "bad"}">${s.success_rate_pct}% 成功</span>`
    : `<span class="ov-q none">样本少</span>`;

  const deltaText = s.trend_delta_pt != null && s.trend_delta_pt !== 0
    ? `${s.trend_delta_pt > 0 ? "+" : ""}${s.trend_delta_pt}pt`
    : "";
  const ciTooltip = s.wilson_low_pct != null && s.wilson_high_pct != null
    ? `95% 置信区间：${s.wilson_low_pct}%–${s.wilson_high_pct}%（样本 ${s.judged_count} 条）`
    : `基于 ${s.judged_count} 条已判会话`;

  // Miniature Harvest-Moon Crop Bed inside the Plot Hero Banner
  const soilSprites = [];
  for (let i = 0; i < Math.min(4, s.smooth_count || 0); i++) soilSprites.push(SPRITES.goldStar);
  for (let i = 0; i < Math.min(4, s.recovered_count || 0); i++) soilSprites.push(SPRITES.crop);
  for (let i = 0; i < Math.min(3, s.failed_count || 0); i++) soilSprites.push(SPRITES.pest);
  if (!soilSprites.length) {
    const n = Math.min(4, Math.max(1, s.interactive_count || 1));
    for (let i = 0; i < n; i++) soilSprites.push(SPRITES.sprout);
  }
  const agents = (s.agent_mix || []).map(([aid]) => aid);
  const folders = s.source_folders || [];
  const folderLabel = folders[0] || (s.folder_path ? s.folder_path.split("/").filter(Boolean).pop() : "");

  // Upfront AI Summary & Judgment Card (Zero tab hunting!)
  const rev = getActiveTaskReview();
  const revTakeaways = rev
    ? (Array.isArray(rev.human_takeaways) && rev.human_takeaways.length
        ? rev.human_takeaways
        : [rev.good_summary, rev.bad_summary, rev.why_good_vs_bad].filter(Boolean)
      ).slice(0, 3)
    : [];
  const revUpgrade = rev ? parsePromptUpgrade(rev.human_prompt_upgrade) : null;
  const latestOut = cleanDisplayLine(
    (s.latest_deliverable || "").trim() || (allSubs[0]?.deliverable || "").trim() || ""
  );
  const aiSummaryLine = cleanDisplayLine((s.task_summary || "").trim());

  let aiJudgmentBodyHtml = "";
  if (revTakeaways.length) {
    aiJudgmentBodyHtml = `
      <ul class="hm-ai-points">
        ${revTakeaways
          .map(
            (pt, idx) =>
              `<li><span class="hm-pt-num mono">${idx + 1}</span><span>${esc(stripListPrefix(pt))}</span></li>`
          )
          .join("")}
      </ul>
      ${
        revUpgrade
          ? `<div class="hm-upgrade-strip">
               <span class="hm-up-bad">少说：${esc(trunc(revUpgrade.before, 42))}</span>
               <span class="hm-up-arr" aria-hidden="true">→</span>
               <span class="hm-up-good">改说：${esc(trunc(revUpgrade.after, 52))}</span>
             </div>`
          : ""
      }`;
  } else {
    aiJudgmentBodyHtml = `
      <div class="hm-ai-cta-row">
        <span class="muted">◇ 还没有为这个任务做过深度复盘判断。点击右侧按钮，AI 会结合好/坏对话原话，直接给出怎么优化和可沉淀经验。</span>
        <button type="button" class="btn btn-primary btn-sm" id="btn-run-task-review">AI 总结与判断</button>
      </div>`;
  }

  // Visual Trajectory Contrast Preview right on the task overview (when contrast_pair exists!)
  const cp = detail.contrast_pair || null;
  const reps = (detail.representative_sessions || [])
    .filter((r) => isDistinctTurningQuote(r.quote, ""))
    .slice(0, 1);

  const visualContrastHtml = cp && cp.bad && cp.good
    ? `
      <div class="hm-contrast-card">
        <div class="hm-card-head">
          <div style="display:flex;align-items:center;gap:8px;">
            <span class="hm-card-title">轨迹节奏一目了然</span>
            <span class="ov-chip is-real">坎坷 vs 较顺</span>
          </div>
          <button type="button" class="ov-go" data-open-contrast-bad="${esc(cp.bad.session_id)}" data-open-contrast-good="${esc(cp.good.session_id)}">全屏对照 →</button>
        </div>
        <div class="hm-mini-strips">
          <div class="hm-mini-strip-box">
            <div class="hm-mini-strip-top">
              <span class="ov-q bad">坎坷</span>
              <span class="hm-mini-strip-title">${esc(trunc(cp.bad.title, 26))}</span>
              <span class="mono muted nowrap" style="font-size:12px;flex-shrink:0;">${cp.bad.human_msgs} 句 · 纠偏 ${cp.bad.corr_count}</span>
            </div>
            ${renderSessionStripSvg(cp.bad, { compact: true })}
          </div>
          <div class="hm-mini-strip-box">
            <div class="hm-mini-strip-top">
              <span class="ov-q good">较顺</span>
              <span class="hm-mini-strip-title">${esc(trunc(cp.good.title, 26))}</span>
              <span class="mono muted nowrap" style="font-size:12px;flex-shrink:0;">${cp.good.human_msgs} 句 · 纠偏 ${cp.good.corr_count}</span>
            </div>
            ${renderSessionStripSvg(cp.good, { compact: true })}
          </div>
        </div>
      </div>`
    : reps.length
    ? `
      <div class="hm-contrast-card hm-turning-callout">
        <div class="hm-card-head">
          <span class="hm-card-title">最值得留意的一次卡点</span>
          <button type="button" class="ov-go" data-open-session="${esc(reps[0].session_id)}">直达原 Trace →</button>
        </div>
        <p class="hm-turning-quote">「${esc(cleanDisplayLine(reps[0].quote || ""))}」</p>
      </div>`
    : "";

  const verdictFilters = [
    ["", `全部 ${s.interactive_count}`],
    ["smooth", `顺利 ${s.smooth_count}`],
    ["recovered", `先错后对 ${s.recovered_count}`],
    ["failed", `翻车 ${s.failed_count}`],
    ["unknown", `待判 ${s.unknown_count}`]
  ]
    .map(
      ([k, lbl]) =>
        `<button type="button" class="ov-win-btn ${state.subtaskVerdictFilter === k ? "active" : ""}" data-verdict-filter="${k}">${lbl}</button>`
    )
    .join("");

  const subCards = filtered.length
    ? filtered
        .map((sub) => {
          const isOpen = state.expandedSubtasks.has(sub.session_id);
          const vm = VERDICT_META[sub.verdict_label] || VERDICT_META.unknown;
          const sprite =
            sub.verdict_label === "smooth"
              ? SPRITES.goldStar
              : sub.verdict_label === "recovered"
              ? SPRITES.crop
              : sub.verdict_label === "failed"
              ? SPRITES.pest
              : SPRITES.sprout;
          const badgeTone =
            sub.verdict_label === "smooth"
              ? "good"
              : sub.verdict_label === "recovered"
              ? "mid"
              : sub.verdict_label === "failed"
              ? "bad"
              : "none";
          const srcLbl = verdictSourceLabel(sub.verdict_source);
          const isHuman = sub.verdict_source === "human" || sub.verdict_source === "local_human";
          const arts = (sub.artifacts_touched || []).slice(0, 4);
          const deliverableTxt = cleanDisplayLine((sub.deliverable || "").trim() || sub.verdict_reason || "点开右侧查看原 Trace");
          const showTurning = isDistinctTurningQuote(sub.turning_quote, sub.goal);
          const msgsN = (sub.turn_count || 0) + (sub.queued_count || 0);

          return `
            <article class="hm-sess-card ${isOpen ? "is-open" : ""}">
              <div class="hm-sess-row" data-toggle-subtask="${esc(sub.session_id)}">
                <span class="hm-sess-sprite" title="${vm.label}（${srcLbl}）">${sprite}</span>
                <div class="hm-sess-main">
                  <div class="hm-sess-title">${esc(cleanDisplayLine(sub.goal) || "未命名对话")}</div>
                </div>
                ${agentBadgeHtml(sub.agent_id)}
                <span class="ov-q ${badgeTone}">${vm.label}${isHuman ? "·人工" : ""}</span>
                <span class="hm-sess-rhythm mono">${msgsN} 句 · ${fmtSecs(sub.active_duration_secs)}</span>
                <button type="button" class="ov-go" data-open-session="${esc(sub.session_id)}">Trace →</button>
                <button type="button" class="ghost-link-btn" data-toggle-subtask="${esc(sub.session_id)}">${isOpen ? "收起" : "详情"}</button>
              </div>
              ${
                isOpen
                  ? `<div class="hm-sess-drawer">
                       <div class="hm-sess-cols">
                         <div>
                           <div class="cell-label">这次要做什么</div>
                           <p class="cell-text">${esc(cleanDisplayLine(sub.goal))}</p>
                         </div>
                         <div>
                           <div class="cell-label">最后做成了什么</div>
                           <p class="cell-text">${esc(deliverableTxt)}</p>
                           ${arts.length ? `<div class="subtask-arts mono muted">${arts.map(esc).join(" · ")}</div>` : ""}
                         </div>
                       </div>
                       ${showTurning ? `<div class="hm-sess-turning">卡点原话：「${esc(cleanDisplayLine(sub.turning_quote))}」</div>` : ""}
                       <div class="subtask-expanded-foot">
                         <div class="human-correction-bar" role="group" aria-label="人工修正系统判定">
                           <span class="muted" style="font-size:12px;">人工改判（原${srcLbl}）：</span>
                           <button type="button" class="corr-btn v-smooth ${sub.verdict_label === "smooth" && isHuman ? "is-active" : ""}" data-vote-session="${esc(sub.session_id)}" data-vote-label="smooth">判顺</button>
                           <button type="button" class="corr-btn v-recovered ${sub.verdict_label === "recovered" && isHuman ? "is-active" : ""}" data-vote-session="${esc(sub.session_id)}" data-vote-label="recovered">先错后对</button>
                           <button type="button" class="corr-btn v-failed ${sub.verdict_label === "failed" && isHuman ? "is-active" : ""}" data-vote-session="${esc(sub.session_id)}" data-vote-label="failed">翻车</button>
                         </div>
                         <div style="display:flex;gap:8px;align-items:center;">
                           <span class="muted mono" style="font-size:11.5px;">${fmtTokens(sub.display_tokens)} tok · ${tokenSourceLabel(sub.token_source)}</span>
                           <button type="button" class="btn btn-secondary btn-xs" data-recall-from="${esc(sub.goal)}">查同类记忆</button>
                           <button type="button" class="btn btn-primary btn-xs" data-open-session="${esc(sub.session_id)}">完整 Trace</button>
                         </div>
                       </div>
                     </div>`
                  : ""
              }
            </article>`;
        })
        .join("")
    : `<div class="empty-box" style="margin:12px 0;"><p class="muted">当前筛选下暂无交互会话。</p></div>`;

  return `
    <div class="hm-detail-scroll">
      <!-- 1. Harvest-Moon Plot Header Banner (Same Stardew visual language as Today!) -->
      <section class="hm-plot-banner">
        <div class="hm-plot-sky">
          <div class="hm-plot-head-left">
            <div class="hm-plot-badges">
              ${qualBadgeHtml}
              <span class="ov-chip is-real">${windowLbl}</span>
              ${agents.slice(0, 3).map(agentBadgeHtml).join("")}
              ${folderLabel ? `<span class="ov-chip mono" title="${esc(folders.join("\n"))}">${esc(folderLabel)}</span>` : ""}
              ${s.is_folderless ? `<span class="ov-chip">无项目目录</span>` : ""}
            </div>
            <h2 class="hm-plot-title">${esc(s.task_name)}</h2>
          </div>
          <div class="hm-plot-head-actions">
            <button type="button" class="btn btn-primary btn-sm" data-tasks-tab="review">${rev ? "查看复盘与 Skill" : "深度复盘沉淀"}</button>
          </div>
        </div>
        <div class="farm-fence" aria-hidden="true"></div>
        <div class="hm-plot-soil-strip">
          <div class="hm-soil-bed" title="田块长势：金星=顺利，作物=先错后对，红虫=翻车，嫩芽=待判">
            ${soilSprites.join("")}
          </div>
          <div class="hm-soil-counts mono">
            <span>${SPRITES.goldStar} 顺利 <strong>${s.smooth_count}</strong></span>
            <span>${SPRITES.crop} 救回 <strong>${s.recovered_count}</strong></span>
            <span>${SPRITES.pest} 翻车 <strong>${s.failed_count}</strong></span>
            <span class="muted">待判 ${s.unknown_count}</span>
          </div>
        </div>
      </section>

      ${bt ? boardSectionsHtml(bt) : ""}

      <!-- 2. Upfront AI Task Summary & Judgment Card -->
      <section class="hm-ai-card" aria-label="AI 任务总结与判断">
        <div class="hm-card-head">
          <div style="display:flex;align-items:center;gap:8px;">
            <span class="ov-pulse" aria-hidden="true"></span>
            <span class="hm-card-title">AI 任务情况与判断</span>
            <span class="ov-chip is-ai">${rev ? `◇ ${esc(providerBadgeLabel(rev.provider))}` : aiSummaryLine ? "◇ 任务卡摘要" : "◇ 等待诊断"}</span>
          </div>
          ${
            rev
              ? `<button type="button" class="ov-go" data-tasks-tab="review">收进记忆 / 导出 Skill →</button>`
              : ""
          }
        </div>
        ${aiSummaryLine ? `<p class="hm-ai-summary">${esc(aiSummaryLine)}</p>` : ""}
        ${latestOut ? `<div class="hm-latest-out"><span class="hm-out-tag">最近产出</span><span>${esc(trunc(latestOut, 96))}</span></div>` : ""}
        ${aiJudgmentBodyHtml}
      </section>

      <!-- 3. Visual Harvest Rhythm & 3 Clean Metric Tiles (Matches Today's KPI Ribbon!) -->
      <section class="hm-visual-section">
        <div class="hm-harvest-card">
          <div class="hm-card-head" style="margin-bottom:8px;">
            <span class="hm-card-title">田块收成分布</span>
            <span class="muted mono" style="font-size:12.5px;">共 ${s.interactive_count} 次真实交互 · 已判 ${s.judged_count} 次</span>
          </div>
          ${renderTaskHarvestBar(s)}
          <div class="hm-kpi-row">
            <div class="ov-tile" title="${esc(ciTooltip)}">
              <div class="ov-tile-v mono">${s.success_rate_pct != null ? `${s.success_rate_pct}` : "--"}<small>${s.success_rate_pct != null ? "%" : ""}</small>${deltaText ? `<span class="hm-kpi-delta ${s.trend_delta_pt > 0 ? "ok-text" : "warn-text"}">${deltaText}</span>` : ""}</div>
              <div class="ov-tile-l">已判成功率</div>
              <div class="ov-tile-s">${okCount} 顺/救 · ${s.failed_count} 翻</div>
            </div>
            <div class="ov-tile">
              <div class="ov-tile-v mono">${s.turns_median ? Number(s.turns_median).toFixed(0) : "--"}<small>轮</small></div>
              <div class="ov-tile-l">中位对话轮次</div>
              <div class="ov-tile-s">累计你说 ${totalSaid} 句${s.total_queued ? `（插话 ${s.total_queued}）` : ""}</div>
            </div>
            <div class="ov-tile">
              <div class="ov-tile-v mono">${esc(fmtSecs(s.active_secs_median))}</div>
              <div class="ov-tile-l">典型活跃用时</div>
              <div class="ov-tile-s">Token ${fmtTokens(s.tokens_total)}（中位 ${fmtTokens(s.tokens_median)}）</div>
            </div>
          </div>
        </div>
        ${visualContrastHtml}
      </section>

      <!-- 4. Scannable 1-Line Session Rhythm Cards (Expand on demand, zero wall of text!) -->
      <section class="hm-sessions-section">
        <div class="hm-sessions-head">
          <div style="display:flex;align-items:center;gap:8px;">
            <h3 class="hm-sec-title">每次协作记录</h3>
            <span class="muted" style="font-size:12.5px;">点「详情」展开产出与改判，点「Trace」直达原对话</span>
          </div>
          <div class="ov-win-seg" role="tablist" aria-label="按结果筛选会话">
            ${verdictFilters}
          </div>
        </div>
        <div class="hm-sess-list">${subCards}</div>
      </section>
    </div>
  `;
}

// ============================================================================
// 任务 board (AI mode): your three answers per task (做到哪了 / 什么状态 / 精力), its days, the 交接本,
// and the 待你点头 deck. Data: GET /api/board. Answers: POST /api/board/task. Rules: logic.js board*.
// ============================================================================

const BOARD_GROUP_LABEL = { main: "主菜", side: "顺手", fridge: "搁置", done: "已收官" };
const BOARD_FIELD_LABEL = { stage: "做到哪了", posture: "什么状态", energy: "精力" };
const BOARD_OPTIONS = { stage: BOARD_STAGES, posture: BOARD_POSTURES, energy: BOARD_ENERGIES };

function boardOn() {
  return state.effectiveTasksMode === "ai" && !!state.board.data?.tasks?.length;
}

function boardTask(id = state.selectedTaskId) {
  return state.board.data?.byId?.get(id) || null;
}

function defaultTaskId() {
  if (boardOn()) return boardGroups(state.board.data.tasks)[0].tasks[0].task_id;
  return state.tasks[0]?.task_id || "";
}

// The morning pick of today's 3 is due once a day until you confirm it (以后再说 leaves it due).
const BOARD_PICK_KEY = "trace-valley-pick-day";
function boardPickDue() {
  try {
    return localStorage.getItem(BOARD_PICK_KEY) !== state.board.data?.today;
  } catch {
    return true;
  }
}

function boardDeckItems() {
  return boardDeck(state.board.data?.tasks, boardPickDue());
}

function boardOptLabel(field, key) {
  const o = BOARD_OPTIONS[field].find((x) => x.key === key);
  return o ? o.short || o.label : "";
}

function boardOrganizedDay() {
  const ms = Number(state.board.data?.organized_at_ms || 0);
  if (!ms) return "";
  const d = new Date(ms);
  return `${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

// The gold dashed option: the rule's answer while yours is missing, or the rule's answer when it disagrees with yours.
function boardSugKey(t, field, ask, sug) {
  if (!t.settings?.[field]) return sug[field]?.key || "";
  return ask.conflicts.find((c) => c.field === field)?.key || "";
}

// Re-renders keep each list where it was, for the same task and tab; another task opens at the top.
function boardScrollKeep() {
  const same = state.board.scrollFor === `${state.selectedTaskId}|${state.tasksRightTab}`;
  return [".hm-plot-list", ".hm-detail-scroll"].map((sel, i) =>
    i === 1 && !same ? 0 : document.querySelector(`#view-tasks ${sel}`)?.scrollTop || 0
  );
}

function boardScrollRestore(keep) {
  state.board.scrollFor = `${state.selectedTaskId}|${state.tasksRightTab}`;
  [".hm-plot-list", ".hm-detail-scroll"].forEach((sel, i) => {
    const el = document.querySelector(`#view-tasks ${sel}`);
    if (el && keep[i]) el.scrollTop = keep[i];
  });
}

function boardStripHtml(t, big = false) {
  const today = state.board.data.today;
  const cells = boardStrip(t, today)
    .map((c) => {
      const h = c.msgs ? Math.max(3, Math.min(big ? 26 : 16, Math.round(Math.sqrt(c.msgs) * (big ? 3 : 2)))) : 2;
      const tip = `${c.date.slice(5)} ${boardDayWord(c.date, today)} · ${c.msgs ? `${c.msgs} 句 · ${c.label}` : "没动"}`;
      return `<i class="q-${c.q}" style="height:${h}px" data-tip="${esc(tip)}"></i>`;
    })
    .join("");
  return `<div class="tb-strip ${big ? "is-lg" : ""}" role="img" aria-label="近两周每天：高度是句数，颜色是较顺、一般、坎坷">${cells}</div>`;
}

function boardCardHtml(t) {
  const s = t.settings || {};
  const st = BOARD_STAGES.find((x) => x.key === s.stage);
  const po = BOARD_POSTURES.find((x) => x.key === s.posture);
  const done = s.stage === "done";
  const todayRow = (t.days || []).find((d) => d.date === state.board.data.today);
  return `
    <button type="button" class="hm-plot-card tb-card ${t.task_id === state.selectedTaskId ? "is-selected" : ""} ${done ? "is-done" : ""}" data-open-task="${esc(t.task_id)}">
      <div class="hm-plot-card-top">
        <span class="hm-plot-name">${esc(t.title)}</span>
        ${boardAsk(t).ask ? `<span class="tb-dot" data-tip="待你点头"></span>` : ""}
        <span class="tb-stage ${st ? "" : "is-unset"}">${st ? st.label : "进度未定"}</span>
      </div>
      ${boardStripHtml(t)}
      <div class="hm-plot-foot">
        <span>${todayRow ? `今天 ${boardDuration(todayRow.you_min)} · ` : ""}这周 ${boardDuration(t.you_week_min)}</span>
        <span class="tb-foot-r">${po ? esc(po.short) : ""}${!s.energy && !done ? `<span class="tb-sug" data-tip="精力还没定，先按规则放在这一栏">规则判</span>` : ""}</span>
      </div>
    </button>`;
}

function boardMasterHtml() {
  return boardGroups(state.board.data.tasks)
    .map(
      (g) => `
      <div class="tb-group-head"><span>${BOARD_GROUP_LABEL[g.key]}</span><span class="mono">${g.tasks.length}</span></div>
      ${g.tasks.map(boardCardHtml).join("")}`
    )
    .join("");
}

function boardBarHtml() {
  const B = state.board.data;
  const n = (boardGroups(B.tasks).find((g) => g.key === "main")?.tasks || []).length;
  const loose =
    B.loose_week_min >= 30
      ? `<span class="tb-bar-sub" data-tip="这些会话是上次 AI 整理之后才有的，或整理时没看到，还没归到哪件事里。这周的总时间算了它们，各件事的时间没算。点「AI 整理」重新归。">另有 ${boardDuration(B.loose_week_min)}不在这些事里</span>`
      : "";
  return `
    <div class="subbar-left tb-bar">
      ${state.board.error ? `<span class="tb-bar-sub tb-err" data-tip="下面是上次读到的">没刷新上：${esc(state.board.error)}</span><button type="button" class="ghost-link-btn" data-board-retry="1">重试</button>` : ""}
      <span class="tb-bar-big">这周你在场约 ${boardDuration(B.you_week_min)}</span>
      <span class="tb-bar-sub" data-tip="主菜只由你挑：每天挑最重要的 ${BOARD_MAIN_CAP} 件以内，其余的做没做完都不要紧">${n ? `主菜 ${n} 件${n > BOARD_MAIN_CAP ? `，超过 ${BOARD_MAIN_CAP} 件了` : ""}` : `还没挑最重要的 ${BOARD_MAIN_CAP} 件`}</span>
      ${loose}
    </div>`;
}

function boardDeckButtonHtml() {
  const n = boardDeckItems().length;
  return n
    ? `<button type="button" class="btn btn-primary btn-sm" data-board-deck="open">待你点头 ${n} · 约 ${Math.max(1, Math.round((n * 12) / 60))} 分钟</button>`
    : `<span class="tb-bar-sub">没有要你点头的事</span>`;
}

function boardSegHtml(t, field, value, sugKey, attr) {
  const btns = BOARD_OPTIONS[field]
    .map((o) => {
      const tip = o.desc || (o.cue ? `交接本会跟 Agent 说：${o.cue}` : "");
      return `<button type="button" class="ov-win-btn ${value === o.key ? "active" : ""} ${sugKey === o.key && value !== o.key ? "is-sug" : ""}" ${attr}="${field}" data-board-val="${o.key}" data-board-id="${esc(t.task_id)}"${tip ? ` data-tip="${esc(tip)}"` : ""}>${esc(o.short || o.label)}</button>`;
    })
    .join("");
  return `<div class="ov-win-seg tb-seg" role="group" aria-label="${BOARD_FIELD_LABEL[field]}">${btns}</div>`;
}

function boardTitleHtml(t) {
  return `
    <section class="hm-ai-card tb-title">
      <h2 class="tb-title-h">${esc(t.title)}</h2>
      ${t.summary ? `<p class="hm-ai-summary">${esc(t.summary)}</p>` : ""}
    </section>`;
}

function boardNowHtml(t) {
  const s = t.settings || {};
  const sug = boardSuggest(t);
  const ask = boardAsk(t, sug);
  const done = s.stage === "done";
  const row = (field) => {
    const sk = boardSugKey(t, field, ask, sug);
    const why = !s[field] ? sug[field]?.why : ask.conflicts.find((c) => c.field === field)?.why;
    return `<div class="tb-q"><span class="tb-q-l">${BOARD_FIELD_LABEL[field]}</span>${boardSegHtml(t, field, s[field], sk, "data-board-set")}${sk && why ? `<span class="tb-why">金框是规则的建议 · ${esc(why)}</span>` : ""}</div>`;
  };
  const fresh = !done && ask.sig && ask.sig !== (s.ack_sig || "");
  return `
    <section class="hm-ai-card tb-now" aria-label="这件事现在">
      <div class="hm-card-head">
        <span class="hm-card-title">这件事现在</span>
        <span class="tb-note">点一下就记下；再让 AI 整理，答案也跟着这件事</span>
      </div>
      ${row("stage")}
      ${done ? `<p class="tb-note">已收官：不进「待你点头」。点别的进度就拿回来。</p>` : `${row("posture")}${row("energy")}`}
      ${
        fresh
          ? `<div class="tb-ask"><span>规则跟你定的不一样：${ask.conflicts.map((c) => `${esc(c.why)}，要改成「${boardOptLabel(c.field, c.key)}」吗`).join("；")}</span><button type="button" class="btn btn-secondary btn-xs" data-board-ack="${esc(t.task_id)}">不改，就这样</button></div>`
          : ""
      }
    </section>`;
}

function boardDaysHtml(t) {
  const B = state.board.data;
  const days = (t.days || []).slice().reverse();
  const shown = days.slice(0, state.board.dayLimit);
  const rows = shown
    .map((d) => {
      const q = taskQualityLabel(d.msgs, d.corr, d.intr);
      const last = (d.sessions || []).find((x) => x.last_line)?.last_line || "";
      const nums = [
        `${d.msgs} 句`,
        d.queued ? `插话 ${d.queued}` : "",
        d.corr ? `纠偏 ${d.corr}` : "",
        d.intr ? `打断 ${d.intr}` : "",
        `你在场约 ${boardDuration(d.you_min)}`
      ]
        .filter(Boolean)
        .join(" · ");
      const sess = (d.sessions || [])
        .map(
          (x) =>
            `<button type="button" class="tb-sess" data-open-session="${esc(x.session_id)}" data-tip="看这个会话的原话">${agentBadgeHtml(x.agent_id)}<span class="tb-sess-goal">${esc(trunc(x.goal || "没有开头那句", 24))}</span><span class="mono">${x.msgs} 句</span></button>`
        )
        .join("");
      return `
        <div class="tb-day">
          <div class="tb-day-head">
            <span class="tb-day-when"><b class="mono">${esc(d.date.slice(5))}</b> ${boardDayWord(d.date, B.today)}</span>
            <span class="tb-day-nums mono">${nums}</span>
            <span class="ov-q ${q ? q.key : "none"} is-xs">${q ? q.label : "句少不判"}</span>
          </div>
          ${last ? `<div class="tb-day-last">Agent 最后说：「${esc(trunc(last, 96))}」</div>` : ""}
          <div class="tb-day-sess">${sess}</div>
        </div>`;
    })
    .join("");
  return `
    <section class="hm-sessions-section tb-days" aria-label="每天">
      <div class="hm-sessions-head">
        <h3 class="hm-sec-title">每天</h3>
        <span class="tb-note">近两周动了 ${days.length} 天 · 按每句话的时间算 · 点会话看原话</span>
      </div>
      ${boardStripHtml(t, true)}
      ${rows || `<p class="tb-note">近两周没动。</p>`}
      ${days.length > shown.length ? `<button type="button" class="ghost-link-btn tb-more" data-board-more-days="1">看更早的 ${days.length - shown.length} 天</button>` : ""}
    </section>`;
}

function boardHandoffHtml(t) {
  const pending = (t.review?.cards || []).filter((c) => !c.saved).length;
  return `
    <section class="hm-ai-card tb-handoff" aria-label="交接本">
      <div class="hm-card-head">
        <div class="tb-head-l"><span class="hm-card-title">交接本</span><span class="ov-chip">Agent 读不到，要你复制过去</span></div>
        <button type="button" class="btn btn-primary btn-sm" data-board-copy="${esc(t.task_id)}">复制给下一个 Agent</button>
      </div>
      <pre class="tb-note-text">${esc(boardHandoff(t, boardOrganizedDay()))}</pre>
      ${pending ? `<p class="tb-note">AI 复盘还提了 ${pending} 条经验，在「待你点头」里点「记进交接本」就会写到这里。</p>` : ""}
    </section>`;
}

function boardSectionsHtml(t) {
  return `${boardNowHtml(t)}${boardDaysHtml(t)}${boardHandoffHtml(t)}`;
}

// ---- 待你点头: one card at a time, like the farm's harvest ----

function boardOpenDeck() {
  const items = boardDeckItems();
  if (!items.length) return;
  state.board.deck = { items, k: 0, draft: null, pick: null, busy: false, picked: 0, aligned: 0, kept: 0, dropped: 0, skipped: 0 };
  boardPrepDraft();
  renderBoardDeck();
}

function boardCloseDeck() {
  const d = state.board.deck;
  if (!d) return;
  state.board.deck = null;
  renderBoardDeck();
  // Reload what the deck wrote (answers, memory cards) so the page, the badge and 记忆 show server truth.
  const reload = d.kept + d.dropped > 0 ? loadAllData({ silent: true }) : loadBoard();
  reload
    .then(() => {
      updateChromeCounters();
      if (state.view === "tasks") renderTasksView();
    })
    .catch((e) => showToast("刷新失败：" + e.message));
}

function boardPrepDraft() {
  const d = state.board.deck;
  const it = d.items[d.k];
  d.draft = null;
  if (it?.kind === "pick") {
    d.pick = new Set(boardPickList(state.board.data.tasks).filter((t) => t.settings?.energy === "main").map((t) => t.task_id));
    return;
  }
  const t = it?.kind === "align" && boardTask(it.id);
  if (!t) return;
  const s = t.settings || {};
  d.draft = { stage: s.stage || "", posture: s.posture || "" };
}

function boardDeckAdvance(counter) {
  const d = state.board.deck;
  if (!d) return;
  if (counter) d[counter] += 1;
  d.k += 1;
  d.busy = false;
  boardPrepDraft();
  renderBoardDeck();
}

function boardDeckMissing(draft) {
  return ["stage", ...(draft.stage === "done" ? [] : ["posture"])].filter((f) => !draft[f]);
}

function renderBoardDeck() {
  const m = byId("tb-modal");
  if (!m) return;
  const d = state.board.deck;
  if (!d) {
    m.hidden = true;
    m.innerHTML = "";
    return;
  }
  m.hidden = false;
  if (d.k >= d.items.length) {
    m.innerHTML = `<div class="fm-mc tb-mc" role="dialog" aria-label="都点完了">
      <div class="fm-big tnum">${(d.picked ? 1 : 0) + d.aligned + d.kept + d.dropped}<small>张点过了</small></div>
      <div class="sub">${d.picked ? `今天的主菜 ${d.picked} 件 · ` : ""}对齐 ${d.aligned} 件 · 记进交接本 ${d.kept} 条 · 不用 ${d.dropped} 条 · 以后再说 ${d.skipped}</div>
      <div class="sub2">主菜明天早上再挑；别的只在有变化时再问你。</div>
      <div class="mfoot"><button type="button" class="btn btn-primary" data-board-deck="close">回到任务</button></div></div>`;
    return;
  }
  const it = d.items[d.k];
  const t = it.kind === "pick" ? null : state.board.data.byId.get(it.id);
  const card = it.kind === "lesson" ? t?.review?.cards?.[it.idx] : null;
  if (it.kind !== "pick" && (!t || (it.kind === "lesson" && !card))) {
    boardDeckAdvance(""); // gone after a re-organize
    return;
  }
  const top = `<div class="top tnum"><span>${d.k + 1} / ${d.items.length}</span><div class="fm-bar"><i style="width:${(d.k / d.items.length) * 100}%"></i></div><button type="button" class="x" data-board-deck="close" aria-label="先不点了">×</button></div>`;
  if (it.kind === "pick") {
    const rows = boardPickList(state.board.data.tasks)
      .map((x) => {
        const on = d.pick.has(x.task_id);
        const idle = x.idle_days;
        const when = idle == null ? "两周没动" : idle === 0 ? "今天动过" : idle === 1 ? "昨天动过" : `${idle} 天没动`;
        const st = BOARD_STAGES.find((o) => o.key === x.settings?.stage);
        return `<button type="button" class="tb-pick ${on ? "is-on" : ""}" data-board-pick="${esc(x.task_id)}" aria-pressed="${on}"><i class="tb-box" aria-hidden="true"></i><span class="tb-pick-name">${esc(x.title)}</span><span class="tb-pick-meta">${st ? `${st.label} · ` : ""}这周 ${boardDuration(x.you_week_min)} · ${when}</span></button>`;
      })
      .join("");
    const n = d.pick.size;
    const over = n - BOARD_MAIN_CAP;
    m.innerHTML = `<div class="fm-mc tb-mc" role="dialog" aria-label="今天最重要的 ${BOARD_MAIN_CAP} 件">
      ${top}
      <div class="tb-dk-title">今天最重要的 ${BOARD_MAIN_CAP} 件</div>
      <div class="tb-dk-line">挑 ${BOARD_MAIN_CAP} 件以内当主菜，其余的做没做完都不要紧。按这周你在场的时间排。</div>
      <div class="tb-pick-list">${rows}</div>
      <div class="tb-dk-foot">${over > 0 ? `多了 ${over} 件，最多 ${BOARD_MAIN_CAP} 件` : n ? `挑了 ${n} 件` : "还没挑"}</div>
      <div class="choice tb-choice2"><button type="button" class="skip" data-board-deck="skip">以后再说</button><button type="button" class="good" data-board-deck="pick-ok" ${over > 0 || !n ? 'aria-disabled="true"' : ""}>就这几件</button></div>
    </div>`;
    return;
  }
  if (card) {
    const at = new Date(t.review.updated_at_ms);
    m.innerHTML = `<div class="fm-mc tb-mc" role="dialog" aria-label="一条经验">
      ${top}
      <div class="k">AI 复盘提的经验 · ${at.getMonth() + 1}-${at.getDate()} · ${esc(t.title)}</div>
      <div class="tb-dk-title">${esc(card.title)}</div>
      ${card.when_to_use ? `<div class="k">什么时候</div><div class="tb-dk-line">${esc(card.when_to_use)}</div>` : ""}
      <div class="k">这样做</div><div class="tb-dk-line">${esc(card.do_this)}</div>
      ${card.avoid ? `<div class="k">别这样</div><div class="tb-dk-line">${esc(card.avoid)}</div>` : ""}
      <div class="choice"><button type="button" class="bad" data-board-deck="drop">不用</button><button type="button" class="skip" data-board-deck="skip">以后再说</button><button type="button" class="good" data-board-deck="keep">记进交接本</button></div>
    </div>`;
    return;
  }
  const sug = boardSuggest(t);
  const ask = boardAsk(t, sug);
  const draft = d.draft;
  const last = t.days?.[t.days.length - 1];
  const lastQ = last && taskQualityLabel(last.msgs, last.corr, last.intr);
  const why = [sug.stage?.why, sug.posture?.why, ...ask.conflicts.map((c) => c.why)].filter(
    (w, i, a) => w && !w.startsWith("这周你在场") && a.indexOf(w) === i
  );
  const chips = [
    `这周你在场约 ${boardDuration(t.you_week_min)}`,
    last ? `${boardDayWord(last.date, state.board.data.today)}：${last.msgs} 句${lastQ ? ` · ${lastQ.label}` : ""}` : "最近两周没动",
    ...why
  ];
  const row = (f) =>
    `<div class="tb-q"><span class="tb-q-l">${BOARD_FIELD_LABEL[f]}</span>${boardSegHtml(t, f, draft[f], boardSugKey(t, f, ask, sug), "data-board-draft")}</div>`;
  const missing = boardDeckMissing(draft);
  m.innerHTML = `<div class="fm-mc tb-mc" role="dialog" aria-label="对齐一件事">
    ${top}
    <div class="tb-dk-title">${esc(t.title)}</div>
    <div class="chips">${chips.map((c) => `<span class="chip">${esc(c)}</span>`).join("")}</div>
    ${t.summary ? `<div class="tb-dk-line">${esc(t.summary)}</div>` : ""}
    <div class="tb-dk-qs">${row("stage")}${draft.stage === "done" ? "" : row("posture")}</div>
    <div class="tb-dk-foot">${missing.length ? `还差：${missing.map((f) => BOARD_FIELD_LABEL[f]).join("、")}` : "金框是规则的建议，点一下就换"}</div>
    <div class="choice tb-choice2"><button type="button" class="skip" data-board-deck="skip">以后再说</button><button type="button" class="good" data-board-deck="ok" ${missing.length ? 'aria-disabled="true"' : ""}>对，就这样</button></div>
  </div>`;
}

async function boardDeckOk() {
  const d = state.board.deck;
  const t = boardTask(d.items[d.k].id);
  const missing = boardDeckMissing(d.draft);
  if (missing.length) {
    showToast(`还差：${missing.map((f) => BOARD_FIELD_LABEL[f]).join("、")}。点好再按「对，就这样」`);
    return;
  }
  const body = { task_id: t.task_id, stage: d.draft.stage };
  if (d.draft.stage !== "done") body.posture = d.draft.posture;
  // Kept a disagreeing answer? Remember the disagreement so it isn't asked again until it changes.
  body.ack_sig = boardAsk({ ...t, settings: { ...t.settings, ...body } }).sig;
  d.busy = true;
  try {
    t.settings = await apiPost("/api/board/task", body);
    boardDeckAdvance("aligned");
  } catch (e) {
    d.busy = false;
    showToast("没记上：" + e.message);
  }
}

async function boardPickOk() {
  const d = state.board.deck;
  const B = state.board.data;
  const n = d.pick.size;
  if (!n || n > BOARD_MAIN_CAP) {
    showToast(n ? `最多 ${BOARD_MAIN_CAP} 件，先取消 ${n - BOARD_MAIN_CAP} 件` : "至少挑 1 件，或者先按「以后再说」");
    return;
  }
  d.busy = true;
  try {
    for (const w of boardPickWrites(B.tasks, [...d.pick])) boardTask(w.task_id).settings = await apiPost("/api/board/task", w);
  } catch (e) {
    d.busy = false;
    showToast("没记上：" + e.message);
    return;
  }
  try {
    localStorage.setItem(BOARD_PICK_KEY, B.today);
  } catch {
    /* asked again next time */
  }
  d.picked = n;
  // The 主菜 just picked may still need their two answers: those cards come right after this one.
  d.items = [...d.items.slice(0, d.k + 1), ...boardDeck(B.tasks, false)];
  boardDeckAdvance("");
}

// 记进交接本 = save the review's card to 记忆 and confirm it (you just nodded); 不用 = save and archive it,
// so the deck stops asking. Both go through the 记忆 endpoints, not a store of their own.
async function boardDeckLesson(keep) {
  const d = state.board.deck;
  const it = d.items[d.k];
  const t = boardTask(it.id);
  const c = t?.review?.cards?.[it.idx];
  if (!c) {
    boardDeckAdvance("");
    return;
  }
  const evidence = (c.evidence || []).length
    ? c.evidence
    : (t.days || [])
        .flatMap((x) => x.sessions || [])
        .slice(-2)
        .map((x) => ({ session_id: x.session_id, quote_excerpt: x.goal || "" }));
  d.busy = true;
  try {
    const saved = await apiPost("/api/playbooks/save", {
      title: c.title,
      when_to_use: c.when_to_use,
      do_this: c.do_this,
      avoid: c.avoid,
      dont_use_when: c.dont_use_when,
      workstream: c.workstream || null,
      evidence
    });
    // Already in 记忆 past candidate (saved there since the board loaded)? Leave its status alone.
    const card =
      saved.deduped && saved.card.status !== "candidate"
        ? saved.card
        : await apiPost("/api/playbooks/review", { card_id: saved.card.card_id, action: keep ? "confirm" : "archive" });
    c.saved = card.status;
    if (keep) {
      t.lessons = [
        ...(t.lessons || []),
        { card_id: card.card_id, title: card.body?.title || c.title, do_this: card.body?.do_this || c.do_this, avoid: card.body?.avoid || c.avoid, status: c.saved }
      ];
    }
    boardDeckAdvance(keep ? "kept" : "dropped");
  } catch (e) {
    d.busy = false;
    showToast("没记上：" + e.message);
  }
}

async function boardSet(id, field, val) {
  const t = boardTask(id);
  if (!t || t.settings?.[field] === val) return;
  const prev = t.settings;
  t.settings = { ...prev, [field]: val };
  const body = { task_id: id, [field]: val };
  // Answering 做到哪了 or 什么状态 by hand settles the rules' disagreement on that field, and only when it is
  // the only one: a disagreement elsewhere (or one a new 主菜 makes askable) still gets asked.
  const ask = boardAsk(t);
  if (field !== "energy" && ask.conflicts.every((c) => c.field === field)) body.ack_sig = ask.sig;
  renderTasksView();
  try {
    t.settings = await apiPost("/api/board/task", body);
    const mains = state.board.data.tasks.filter((x) => x.settings?.energy === "main" && x.settings?.stage !== "done").length;
    if (field === "energy" && val === "main" && mains > BOARD_MAIN_CAP) showToast(`主菜已经 ${mains} 件了，挑最重要的 ${BOARD_MAIN_CAP} 件就好`);
  } catch (e) {
    t.settings = prev;
    showToast("没记上：" + e.message);
  }
  updateChromeCounters();
  renderTasksView();
}

async function boardAck(id) {
  const t = boardTask(id);
  if (!t) return;
  try {
    t.settings = await apiPost("/api/board/task", { task_id: id, ack_sig: boardAsk(t).sig });
    updateChromeCounters();
    renderTasksView();
  } catch (e) {
    showToast("没记上：" + e.message);
  }
}

// The copy goes through the same local redaction as every other copy-out (/api/redact).
async function boardCopy(id) {
  const t = boardTask(id);
  if (!t) return;
  try {
    const r = await apiPost("/api/redact", { text: boardHandoff(t, boardOrganizedDay()) });
    const n = (r.hits || []).length;
    await copyText(r.redacted, n ? `已复制，隐去了 ${n} 处路径或密钥` : "已复制，贴给下一个 Agent 就行");
  } catch (e) {
    showToast("复制失败：" + e.message);
  }
}

// Clicks on the board and its deck; true when used.
function boardClick(target) {
  const ds = target.dataset;
  const d = state.board.deck;
  if (ds.boardDeck) {
    const act = ds.boardDeck;
    if (act === "open") boardOpenDeck();
    else if (act === "close") boardCloseDeck();
    else if (d && !d.busy) {
      if (act === "skip") boardDeckAdvance("skipped");
      else if (act === "ok") boardDeckOk();
      else if (act === "pick-ok") boardPickOk();
      else if (act === "keep" || act === "drop") boardDeckLesson(act === "keep");
    }
    return true;
  }
  if (ds.boardPick) {
    if (d?.pick && !d.busy) {
      if (d.pick.has(ds.boardPick)) d.pick.delete(ds.boardPick);
      else d.pick.add(ds.boardPick);
      renderBoardDeck();
    }
    return true;
  }
  if (ds.boardDraft) {
    if (d?.draft) {
      d.draft[ds.boardDraft] = ds.boardVal;
      renderBoardDeck();
    }
    return true;
  }
  if (ds.boardSet) {
    boardSet(ds.boardId, ds.boardSet, ds.boardVal);
    return true;
  }
  if (ds.boardAck) {
    boardAck(ds.boardAck);
    return true;
  }
  if (ds.boardCopy) {
    boardCopy(ds.boardCopy);
    return true;
  }
  if (ds.boardRetry) {
    loadBoard().then(() => {
      updateChromeCounters();
      renderTasksView();
    });
    return true;
  }
  if (ds.boardMoreDays) {
    state.board.dayLimit += 7;
    renderTasksView();
    return true;
  }
  return false;
}

function renderTasksView() {
  const root = byId("view-tasks");
  const roles = state.homeAtlas?.roles || [];
  const isAiMode = state.effectiveTasksMode === "ai";

  const roleChips = [
    `<button type="button" class="subbar-chip ${state.activeRoleFilter === "" ? "active" : ""}" data-role-filter="">全部领域</button>`,
    ...roles.map(
      (r) => `<button type="button" class="subbar-chip ${state.activeRoleFilter === r.role_id ? "active" : ""}" data-role-filter="${esc(r.role_id)}" title="${esc(r.role_title)}">${esc(r.role_title)}</button>`
    )
  ].join("");

  const folderTasks = state.tasks.filter((t) => !t.is_folderless);
  const folderlessTasks = state.tasks.filter((t) => t.is_folderless);

  const renderRow = (t) => {
    const isSel = t.task_id === state.selectedTaskId;
    const sprite = pickTaskPlotSprite(t);
    const totalSaid = Number(t.total_turns || 0) + Number(t.total_queued || 0);
    const qual = taskQualityLabel(totalSaid, t.total_corrections || 0, t.total_interrupts || 0);
    const ratePill = qual
      ? `<span class="ov-q ${qual.key} is-xs">${qual.label}</span>`
      : t.success_rate_pct != null
      ? `<span class="hm-plot-rate mono">${t.success_rate_pct}%</span>`
      : "";
    const srcFolders = (t.source_folders || []).slice(0, 1).join("");

    return `
      <button type="button" class="hm-plot-card ${isSel ? "is-selected" : ""}" data-open-task="${esc(t.task_id)}">
        <div class="hm-plot-card-top">
          <span class="hm-plot-ico">${sprite}</span>
          <span class="hm-plot-name">${esc(t.task_name)}</span>
          ${ratePill}
        </div>
        ${renderTaskHarvestBar(t, { mini: true })}
        <div class="hm-plot-foot mono">
          <span>${t.interactive_count} 次协作</span>
          ${srcFolders ? `<span class="task-row-folder">${esc(srcFolders)}</span>` : ""}
        </div>
      </button>`;
  };

  const isOrganizing = state.liveJob?.kind === "organize";
  const isDiscovering = state.liveJob?.kind === "roles";
  const onBoard = boardOn();
  const boardErr = isAiMode && !onBoard && state.board.error;

  const masterRows = isOrganizing && isAiMode
    ? renderOrganizeLoadingPanel(state.liveJob)
    : onBoard
    ? boardMasterHtml()
    : state.tasks.length
    ? isAiMode
      ? state.tasks.map(renderRow).join("")
      : `${folderTasks.map(renderRow).join("")}${
          folderlessTasks.length
            ? `<div class="task-folder-divider">无项目目录（按领域归组）</div>${folderlessTasks.map(renderRow).join("")}`
            : ""
        }`
    : `<div class="empty-box" style="margin:12px;">
         <strong>${isAiMode ? "还没有 AI 语义任务卡片" : "当前筛选下暂无目录任务"}</strong>
         <p class="muted" style="margin:0;">${isAiMode ? "点击「AI 整理」按真实工作目标自动归组。" : "切回全部领域，或按 ⌘R 重新扫描本机。"}</p>
         ${isAiMode ? `<button type="button" class="btn btn-primary btn-xs" id="btn-organize-tasks-empty" ${isOrganizing ? "disabled" : ""}>立即 AI 整理</button>` : ""}
       </div>`;

  const keep = boardScrollKeep();
  root.innerHTML = `
    <div class="desktop-view-col hm-tasks-shell">
      <div class="ov-topbar hm-tasks-bar">
        ${onBoard ? boardBarHtml() : boardErr ? `<div class="subbar-left tb-bar"><span class="tb-bar-sub tb-err">任务看板没读出来：${esc(state.board.error)}。下面先列旧的任务卡。</span><button type="button" class="ghost-link-btn" data-board-retry="1">重试</button></div>` : `<div class="subbar-left">
          <div class="ov-win-seg" role="group" aria-label="时间窗口">
            <button type="button" class="ov-win-btn ${state.tasksWindowDays === 30 ? "active" : ""}" data-window-days="30">近 30 天</button>
            <button type="button" class="ov-win-btn ${state.tasksWindowDays === 0 ? "active" : ""}" data-window-days="0">全部</button>
          </div>
          <div class="subbar-scroll">${roleChips}</div>
        </div>`}
        <div style="display:flex;gap:8px;align-items:center;flex-shrink:0;">
          ${onBoard ? boardDeckButtonHtml() : `<button type="button" class="ghost-link-btn" id="btn-tasks-discover-roles" ${isDiscovering ? "disabled" : ""}>${isDiscovering ? "梳理中…" : "梳理领域"}</button>`}
          <div class="ov-win-seg" role="group" aria-label="右侧视图切换">
            <button type="button" class="ov-win-btn ${state.tasksRightTab === "detail" ? "active" : ""}" data-tasks-tab="detail">任务看板</button>
            <button type="button" class="ov-win-btn ${state.tasksRightTab === "review" ? "active" : ""}" data-tasks-tab="review">复盘沉淀</button>
          </div>
        </div>
      </div>
      <div class="split-2col tasks-split hm-tasks-split">
        <aside class="split-master hm-master" aria-label="任务田块列表">
          <div class="pane-head task-master-head hm-master-head">
            <div class="ov-win-seg" role="group" aria-label="组织方式">
              <button type="button" class="ov-win-btn ${isAiMode ? "active" : ""}" data-tasks-mode="ai">AI 任务${state.aiCardsCount > 0 ? ` · ${state.aiCardsCount}` : ""}</button>
              <button type="button" class="ov-win-btn ${!isAiMode ? "active" : ""}" data-tasks-mode="folder">按目录</button>
            </div>
            <button type="button" class="ghost-link-btn" id="btn-tasks-organize" ${isOrganizing ? "disabled" : ""} title="用当前模型重新总结任务卡片">${isOrganizing ? "整理中…" : "AI 整理"}</button>
          </div>
          <div class="pane-scroll hm-plot-list">${masterRows}</div>
        </aside>
        <section class="split-detail hm-detail-pane" aria-label="任务牧场看板与复盘沉淀">
          ${renderTaskDetailRightHtml()}
        </section>
      </div>
      <div class="fm-modal tb-modal" id="tb-modal" hidden></div>
    </div>
  `;
  boardScrollRestore(keep);
  renderBoardDeck();
}

// ============================================================================
// View 3: Memory — Clean Personal Memory Library (No Complex Engineering Funnel)
// ============================================================================

function renderMemoryView() {
  const root = byId("view-memory");
  const mo = state.memoryOverview || {};
  const topCorrections = mo.top_corrections || [];
  const bestTask = mo.best_task_type || null;
  const riskTask = mo.riskiest_task_type || null;
  const agentStats = mo.agent_performance || [];

  const fmtArea = (a) => {
    if (!a) return "--";
    if (typeof a === "string") return esc(a);
    const rate = a.success_rate_pct ?? a.rate_pct;
    return `${esc(a.label || a.task_name || a.role_title || "")}${rate != null ? ` (${rate}%)` : ""}`;
  };

  const pendingCards = state.playbooks.filter((p) => p.card.status === "candidate");
  const activeCards = state.playbooks.filter((p) => p.card.status === "proven" || p.card.status === "confirmed");
  const archivedCards = state.playbooks.filter((p) => p.card.status === "archived" || p.card.status === "retired");

  // Keep filter valid cleanly
  const tab = ["active", "pending", "archived"].includes(state.memoryDeckFilter)
    ? state.memoryDeckFilter
    : "active";

  const visibleList =
    tab === "pending" ? pendingCards : tab === "archived" ? archivedCards : activeCards;

  const filterTabs = [
    ["active", `已生效 (${activeCards.length})`],
    ["pending", `待确认 (${pendingCards.length})`],
    ["archived", `已归档 (${archivedCards.length})`]
  ]
    .map(
      ([k, lbl]) =>
        `<button type="button" class="mem-tab-btn ${tab === k ? "active" : ""}" data-mem-filter="${k}">${lbl}</button>`
    )
    .join("");

  const pendingBannerHtml =
    tab === "active" && pendingCards.length > 0
      ? `<div class="mem-pending-banner">
           <span>复盘新提炼了 <strong>${pendingCards.length} 条</strong> 经验建议，确认后就会加入你的生效记忆。</span>
           <button type="button" class="btn btn-primary btn-xs" data-mem-filter="pending">去确认 (${pendingCards.length})</button>
         </div>`
      : "";

  const cardsGridHtml = visibleList.length
    ? `<div class="mem-card-grid">
         ${visibleList
           .map(({ card: c, evidence }, idx) => {
             const ev = (evidence || [])[0];
             const isPending = tab === "pending";
             const isArchived = tab === "archived";
             const queueAttr = isPending && idx === 0 ? `data-queue-card="${esc(c.card_id)}"` : "";
             const statusTag =
               c.status === "proven"
                 ? `<span class="tag tag-gold">高分常用</span>`
                 : isPending
                 ? `<span class="tag tag-warn">待确认</span>`
                 : isArchived
                 ? `<span class="tag tag-unknown">已归档</span>`
                 : `<span class="tag tag-good">生效中</span>`;

             return `
               <article class="mem-card ${isPending ? "is-pending-card" : ""}" ${queueAttr}>
                 <div class="mem-card-head">
                   <h3 class="mem-card-title">${esc(c.body.title)}</h3>
                   ${statusTag}
                 </div>
                 <div class="mem-card-rows">
                   <div class="mem-kv"><span class="mem-k">何时用</span><span>${esc(c.body.when_to_use)}</span></div>
                   <div class="mem-kv is-do"><span class="mem-k">怎么做</span><span>${esc(c.body.do_this)}</span></div>
                   <div class="mem-kv is-avoid"><span class="mem-k">别踩坑</span><span>${esc(c.body.avoid)}</span></div>
                   ${c.body.dont_use_when ? `<div class="mem-kv"><span class="mem-k">不适用</span><span class="muted">${esc(c.body.dont_use_when)}</span></div>` : ""}
                 </div>
                 <div class="mem-card-foot">
                   <div class="mem-card-meta">
                     ${ev ? `<button type="button" class="ghost-link-btn" data-open-session="${esc(ev.session_id)}">看原对话</button>` : `<span class="muted" style="font-size:11px;">本机经验</span>`}
                     <button type="button" class="ghost-link-btn" data-redact-card="${esc(c.card_id)}">脱敏预览</button>
                   </div>
                   <div class="mem-card-actions">
                     ${
                       isPending
                         ? `<button type="button" class="btn btn-secondary btn-xs" data-review-card="${esc(c.card_id)}" data-review-act="archive">不要了</button>
                            <button type="button" class="btn btn-primary btn-xs" data-review-card="${esc(c.card_id)}" data-review-act="confirm">留下来</button>`
                         : isArchived
                         ? `<button type="button" class="btn btn-secondary btn-xs" data-review-card="${esc(c.card_id)}" data-review-act="confirm">重新启用</button>`
                         : `<button type="button" class="ghost-link-btn warn-link" data-review-card="${esc(c.card_id)}" data-review-act="archive">移出</button>
                            <button type="button" class="btn btn-primary btn-xs" data-copy-card="${esc(c.card_id)}">复制给 AI</button>`
                     }
                   </div>
                 </div>
               </article>`;
           })
           .join("")}
       </div>`
    : `<div class="empty-box" style="margin:24px auto;max-width:440px;">
         <strong>${tab === "pending" ? "没有待确认的新建议" : tab === "archived" ? "还没有已归档的记忆" : "这里还没有存下的记忆"}</strong>
         <p class="muted" style="margin:0;">${tab === "active" ? "在「任务」里点「复盘沉淀」，把好用的经验收进这里，之后可以直接复制或一键同步给 Agent。" : "切回「已生效」即可管理你当前正在用的所有经验记忆。"}</p>
         ${tab === "active" ? `<button type="button" class="btn btn-primary btn-sm" data-goto="tasks">去任务页复盘</button>` : `<button type="button" class="btn btn-secondary btn-sm" data-mem-filter="active">看已生效记忆</button>`}
       </div>`;

  root.innerHTML = `
    <div class="desktop-view-col">
      <section class="mem-clean-header" aria-label="我的记忆工具栏">
        <div class="mem-clean-left">
          <div class="mem-clean-title-wrap">
            <h2>我的记忆</h2>
            <span class="muted" style="font-size:12px;">已沉淀的 AI 协作经验，随时复制或同步到你的 Agent 配置</span>
          </div>
          <div class="mem-clean-tabs">${filterTabs}</div>
        </div>
        <div class="mem-clean-actions">
          <button type="button" class="ghost-link-btn" id="btn-toggle-portrait" aria-expanded="${state.showFullPortrait}">
            ${state.showFullPortrait ? "收起协作画像" : "协作画像"}
          </button>
          <button type="button" class="btn btn-secondary btn-xs" data-action="export-wiki">导出 Markdown</button>
          <button type="button" class="btn btn-primary btn-xs" id="btn-open-deploy-portrait">同步给 Agent</button>
        </div>
      </section>

      ${
        state.showFullPortrait
          ? `<section class="mem-portrait-card" aria-label="AI 协作画像">
               <div class="portrait-col">
                 <strong>最常纠正的问题</strong>
                 <div style="display:flex;flex-direction:column;gap:4px;">
                   ${
                     topCorrections.length
                       ? topCorrections
                           .slice(0, 3)
                           .map((x) => `<button type="button" class="ghost-link-btn" style="text-align:left;padding:0;" ${x.session_id ? `data-open-session="${esc(x.session_id)}"` : ""}>${esc(x.label)} <span class="mono muted">(${x.count})</span></button>`)
                           .join("")
                       : `<span class="muted">样本积累中</span>`
                   }
                 </div>
               </div>
               <div class="portrait-col">
                 <strong>最顺手 vs 易翻车</strong>
                 <div>最顺：<span class="ok-text">${fmtArea(bestTask)}</span><br/>易翻车：<span class="warn-text">${fmtArea(riskTask)}</span></div>
               </div>
               <div class="portrait-col">
                 <strong>各 Agent 表现</strong>
                 <div class="mem-agent-pills mono">
                   ${
                     agentStats.length
                       ? agentStats
                           .map(
                             (a) =>
                               `<span class="mem-agent-pill">${esc(a.label || a.agent_id)} ${a.sample_sufficient ? `${a.success_rate_pct}% (n=${a.judged_count})` : "样本不足"}</span>`
                           )
                           .join("")
                       : `<span class="muted">扫描后自动汇总</span>`
                   }
                 </div>
               </div>
             </section>`
          : ""
      }

      ${pendingBannerHtml}

      <section class="mem-clean-stage" aria-label="记忆列表">
        ${cardsGridHtml}
      </section>
    </div>
  `;
}

// ============================================================================
// View 4: Community (Coming Soon — Work-Matched Trace Planets)
// ============================================================================

function renderPlanetEmblemSvg(planet, size = 38) {
  const idSafe = String(planet.id || "p").replace(/[^a-z0-9]/gi, "");
  return `
    <svg viewBox="0 0 40 40" width="${size}" height="${size}" aria-hidden="true">
      <defs>
        <radialGradient id="pl-g-${idSafe}" cx="35%" cy="30%" r="70%">
          <stop offset="0%" stop-color="#FFFDF6"/>
          <stop offset="32%" stop-color="${planet.ring}"/>
          <stop offset="100%" stop-color="${planet.accent}"/>
        </radialGradient>
      </defs>
      <circle cx="20" cy="20" r="11.5" fill="url(#pl-g-${idSafe})" stroke="${planet.accent}" stroke-width="1.2"/>
      <ellipse cx="20" cy="20.5" rx="17.2" ry="5.2" transform="rotate(-20 20 20.5)" fill="none" stroke="${planet.ring}" stroke-width="2.2" opacity="0.92"/>
      <ellipse cx="20" cy="20.5" rx="17.2" ry="5.2" transform="rotate(-20 20 20.5)" fill="none" stroke="${planet.accent}" stroke-width="0.9" opacity="0.5"/>
      <circle cx="15.5" cy="15.2" r="2.1" fill="#FFFDF6" opacity="0.65"/>
      <circle cx="32.5" cy="11" r="1.4" fill="${planet.ring}"/>
    </svg>`;
}

function computeMatchedPlanets() {
  const roles = state.homeAtlas?.roles || [];
  const tasks = state.todayData?.ai_task_cards?.length
    ? [...state.todayData.ai_task_cards, ...(state.tasks || [])]
    : (state.tasks || []);
  return computeMatchedPlanetsPure(roles, tasks, state.joinedPlanets);
}

function toggleJoinPlanet(planetId) {
  const planet = TRACE_PLANETS.find((p) => p.id === planetId);
  if (!planet) return;
  state.selectedPlanetId = planetId;
  if (state.joinedPlanets.has(planetId)) {
    state.joinedPlanets.delete(planetId);
    saveJoinedPlanets();
    showToast(`已取消「${planet.name}」的上线预约`);
  } else {
    state.joinedPlanets.add(planetId);
    saveJoinedPlanets();
    showToast(`已预约加入「${planet.name}」，社区上线后将自动同步入口`);
  }
  renderCommunityView();
  renderBreadcrumb();
}

function renderCommunityView() {
  const root = byId("view-community");
  if (!root) return;

  const planets = computeMatchedPlanets();
  const matchedCount = planets.filter((p) => p.matchLevel !== "explore").length;
  const joinedCount = planets.filter((p) => p.joined).length;

  let filtered = planets;
  if (state.communityFilter === "matched") {
    filtered = planets.filter((p) => p.matchLevel !== "explore");
  } else if (state.communityFilter === "joined") {
    filtered = planets.filter((p) => p.joined);
  }

  if (!state.selectedPlanetId || !planets.some((p) => p.id === state.selectedPlanetId)) {
    state.selectedPlanetId = (filtered[0] || planets[0])?.id || "";
  }
  const active = filtered.find((p) => p.id === state.selectedPlanetId)
    || planets.find((p) => p.id === state.selectedPlanetId)
    || filtered[0]
    || planets[0];

  const filterButtons = [
    ["all", `全部星球 (${planets.length})`],
    ["matched", `与我相关 (${matchedCount})`],
    ["joined", `已预约加入 (${joinedCount})`]
  ]
    .map(
      ([k, lbl]) =>
        `<button type="button" class="ov-win-btn ${state.communityFilter === k ? "active" : ""}" data-community-filter="${k}">${lbl}</button>`
    )
    .join("");

  const listHtml = filtered.length
    ? filtered
        .map((p) => {
          const isSel = active && active.id === p.id;
          const badgeHtml =
            p.matchLevel === "high"
              ? `<span class="tag tag-ok">高度匹配</span>`
              : p.matchLevel === "related"
              ? `<span class="tag tag-gold">与你相关</span>`
              : `<span class="tag">探索方向</span>`;
          return `
            <article class="planet-card ${isSel ? "is-selected" : ""}" data-select-planet="${esc(p.id)}">
              <div class="planet-card-top">
                <div class="planet-emblem" aria-hidden="true">${renderPlanetEmblemSvg(p, 38)}</div>
                <div class="planet-card-head">
                  <div class="planet-title-row">
                    <strong class="planet-name">${esc(p.name)}</strong>
                    ${badgeHtml}
                  </div>
                  <p class="planet-match-line">${esc(p.matchReason)}</p>
                </div>
                <button type="button" class="btn ${p.joined ? "btn-secondary" : "btn-primary"} btn-xs planet-join-btn" data-toggle-planet="${esc(p.id)}">
                  ${p.joined ? "已预约 ✓" : "加入星球"}
                </button>
              </div>
              <p class="planet-tagline">${esc(p.tagline)}</p>
              <div class="planet-topics">
                ${p.topics.map((tp) => `<span class="planet-topic-chip">${esc(tp)}</span>`).join("")}
              </div>
            </article>`;
        })
        .join("")
    : `<div class="empty-box" style="margin:16px;">
         <strong>${state.communityFilter === "joined" ? "还没有预约加入星球" : "当前筛选下暂无星球"}</strong>
         <p class="muted" style="margin:0;">切回「与我相关」或「全部星球」，点击任意星球的「加入星球」即可提前占位。</p>
       </div>`;

  const firstCardId = state.playbooks?.[0]?.card_id || "";
  const detailHtml = active
    ? `
      <div class="planet-detail-shell">
        <div class="planet-detail-head">
          <div class="planet-detail-id">
            <div class="planet-emblem planet-emblem-lg" aria-hidden="true">${renderPlanetEmblemSvg(active, 48)}</div>
            <div style="min-width:0;">
              <div class="planet-title-row">
                <h2 class="planet-detail-title">${esc(active.name)}</h2>
                <span class="tag tag-gold">待上线</span>
              </div>
              <p class="muted" style="margin:4px 0 0;font-size:13px;line-height:1.48;">${esc(active.host)} · ${esc(active.tagline)}</p>
            </div>
          </div>
          <button type="button" class="btn ${active.joined ? "btn-secondary" : "btn-primary"} btn-sm" data-toggle-planet="${esc(active.id)}">
            ${active.joined ? "已预约加入 ✓" : "预约加入星球"}
          </button>
        </div>

        <div class="planet-detail-scroll">
          <section class="planet-detail-box">
            <div class="planet-box-head">
              <h3>为什么匹配到你的本机工作</h3>
              <span class="muted" style="font-size:11.5px;">纯本地画像匹配，未上传任何轨迹</span>
            </div>
            <p class="planet-box-note">${esc(active.matchReason)}</p>
            ${
              active.matchedRoles.length || active.matchedTasks.length
                ? `<div class="planet-matched-chips">
                     ${active.matchedRoles.map((r) => `<span class="tag tag-ok">角色：${esc(r.name)} (${r.sessions} 次)</span>`).join("")}
                     ${active.matchedTasks.map((t) => `<button type="button" class="ev-ref-chip mono" data-jump-task="${esc(t.task_id)}" title="查看该项目成绩单">项目：${esc(t.task_name)} (${t.count})</button>`).join("")}
                   </div>`
                : `<p class="muted" style="margin:6px 0 0;font-size:12px;">当前本机最近 30 天记录暂未命中该方向，也可以先预约收藏以便上线后浏览。</p>`
            }
          </section>

          <section class="planet-detail-box">
            <div class="planet-box-head">
              <h3>星球内可互换的 Trace 经验（示例方向）</h3>
              <span class="tag">上线后开放互换</span>
            </div>
            <div class="planet-sample-list">
              ${active.samples
                .map(
                  (sp) => `
                  <div class="planet-sample-item">
                    <span class="tag ${sp.kind === "避坑清单" ? "tag-warn" : sp.kind === "顺手模板" ? "tag-ok" : "tag-gold"}">${esc(sp.kind)}</span>
                    <div style="min-width:0;">
                      <div class="planet-sample-title">${esc(sp.title)}</div>
                      <div class="planet-sample-note muted">${esc(sp.note)}</div>
                    </div>
                  </div>`
                )
                .join("")}
            </div>
          </section>

          <section class="planet-detail-box planet-privacy-box">
            <div class="planet-box-head">
              <h3>上线后怎么玩 · 本地隐私边界</h3>
              ${
                firstCardId
                  ? `<button type="button" class="ghost-link-btn" data-redact-card="${esc(firstCardId)}">试看本地脱敏预览</button>`
                  : `<button type="button" class="ghost-link-btn" data-goto="memory">去「记忆」看经验卡</button>`
              }
            </div>
            <div class="planet-roadmap-grid">
              <div class="planet-roadmap-item">
                <strong>1. 同行高胜率 Trace 对照</strong>
                <span class="muted">看同一类工作里，圈主和高手是怎么收口、怎么避坑的。</span>
              </div>
              <div class="planet-roadmap-item">
                <strong>2. 一键收进本地「记忆」</strong>
                <span class="muted">好用的星球经验卡可直接收进本机记忆，按需装成项目 Skill。</span>
              </div>
              <div class="planet-roadmap-item">
                <strong>3. 严格先脱敏再互换</strong>
                <span class="muted">所有原始日志只留本机，分享经验前必须逐条核对脱敏结果。</span>
              </div>
            </div>
          </section>
        </div>

        <div class="planet-detail-foot">
          <span class="muted" style="font-size:11.5px;">社区服务正在建设中，当前预约仅保存在本机，上线后将保留你已选星球。</span>
          <span class="tag">待上线</span>
        </div>
      </div>`
    : `<div class="empty-box" style="margin:16px;"><p class="muted">选择左侧任意 Trace 星球查看匹配说明。</p></div>`;

  root.innerHTML = `
    <div class="desktop-view-col">
      <section class="community-banner" aria-label="社区待上线说明">
        <div class="community-banner-left">
          <div class="community-banner-title-row">
            <h2>Trace 星球社区</h2>
            <span class="tag tag-gold">待上线 · 本地匹配预览</span>
          </div>
          <p class="community-banner-sub">Let your agent learn from the best agent online. 按你的本机工作画像提前匹配对口星球，上线后一键互换脱敏经验。</p>
        </div>
        <div class="community-banner-filters">
          <div class="ov-win-seg" role="group" aria-label="星球筛选">${filterButtons}</div>
        </div>
      </section>

      <div class="split-2col community-split">
        <aside class="split-master community-master" aria-label="Trace 星球列表">
          <div class="pane-head">
            <strong class="pane-title">推荐星球（按你的工作相关度排序）</strong>
            <span class="muted mono" style="font-size:12px;">已预约 ${joinedCount}</span>
          </div>
          <div class="pane-scroll planet-list-scroll">${listHtml}</div>
        </aside>
        <section class="split-detail" aria-label="星球详情预览">
          ${detailHtml}
        </section>
      </div>
    </div>
  `;
}

// ============================================================================
// ⌘K / / Quick Recall Modal (Not-When Veto Aware)
// ============================================================================

function openRecallModal(initialQuery) {
  if (typeof initialQuery === "string") state.recallQuery = initialQuery;
  openModalEl(byId("recall-modal"));
  renderRecallModal();
  setTimeout(() => byId("recall-input")?.focus(), 20);
}

function closeRecallModal() {
  closeModalEl(byId("recall-modal"));
}

function renderRecallModal() {
  const body = byId("recall-modal-body");
  if (!body) return;
  const res = state.recallResult;

  const quickExamples = ["接口 503 超时", "市值单位换算异常", "部署环境变量覆盖", "先演一遍原型再谈平台"];
  const capsuleHtml = res?.copy_snippet
    ? `<div class="capsule-pane">
         <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
           <strong style="font-size:12.5px;">开工参考锦囊（已脱敏 ${res.copy_snippet_redaction_count || 0} 处）</strong>
           <button type="button" class="btn btn-primary btn-xs" id="btn-copy-snippet">一键复制</button>
         </div>
         <pre class="capsule-pre">${esc(res.copy_snippet)}</pre>
       </div>`
    : `<div class="recall-hints-box">
         <div class="recall-hints-label">常见检索示例（点一下直接试查）</div>
         <div class="recall-hint-chips">
           ${quickExamples.map((q) => `<button type="button" class="recall-hint-chip" data-recall-example="${esc(q)}">${esc(q)}</button>`).join("")}
         </div>
       </div>`;

  const rightHtml = res
    ? `
      <div style="display:flex;justify-content:space-between;align-items:center;font-size:11.5px;" class="muted mono">
        <span>耗时 <strong class="ok-text">${Number(res.elapsed_ms || 0).toFixed(1)} ms</strong> · 卡片 ${(res.playbooks || []).length} / 轨迹 ${(res.sessions || []).length}</span>
        ${res.vetoed_count ? `<span class="warn-text">已过滤不适用 ${res.vetoed_count} 张</span>` : ""}
      </div>
      ${(res.playbooks || [])
        .map(
          (h) => `
          <article class="recall-hit-card">
            <div class="recall-hit-top">
              <h3 class="recall-hit-title">${esc(h.card.body.title)}</h3>
              <span class="tag ${h.gate?.not_when_vetoed ? "tag-warn" : h.gate?.passed ? "tag-good" : "tag-unknown"} mono">
                ${h.gate?.not_when_vetoed ? "不适用" : h.gate?.passed ? "命中" : "弱相关"} · ${h.score}
              </span>
            </div>
            <p class="recall-hit-do">${esc(h.card.body.do_this)}</p>
            <p class="recall-hit-avoid"><strong class="warn-text">避坑：</strong>${esc(h.card.body.avoid)}</p>
            <div class="recall-hit-foot mono muted">
              <span>${h.gate?.not_when_vetoed ? `排除条件：${esc((h.gate.not_when_matched || []).join("、"))}` : `命中：${esc((h.gate?.matched_terms || []).slice(0, 5).join("、"))}`}</span>
            </div>
          </article>`
        )
        .join("")}
      ${(res.sessions || [])
        .map((h) => {
          const s = h.session;
          const vm = VERDICT_META[normalizeVerdict(s.verdict_label || s.outcome)] || VERDICT_META.unknown;
          return `
            <article class="recall-hit-card">
              <div class="recall-hit-top">
                <h3 class="recall-hit-title">${esc(s.clean_goal || "未命名会话")}</h3>
                <span class="tag ${vm.cls}">${vm.icon}${vm.label}</span>
              </div>
              ${(h.matched_errors || []).length ? `<div class="turning-box" style="font-size:12px;">${esc(h.matched_errors[0])}</div>` : ""}
              <div class="recall-hit-foot">
                <span class="muted mono">${esc(s.agent_id)} · 相关度 ${h.score} · ${fmtTime(s.ended_at_ms)}</span>
                <button type="button" class="btn btn-secondary btn-xs" data-open-session="${esc(s.session_id)}">看原轨迹</button>
              </div>
            </article>`;
        })
        .join("")}
      ${!(res.playbooks || []).length && !(res.sessions || []).length ? `<div class="empty-box"><p class="muted">没有命中相关记忆或轨迹，换几个关键词试试。</p></div>` : ""}`
    : `<div class="recall-empty-state">
         <strong>按 ⌘/Ctrl + Enter 立即在本机检索</strong>
         <p>贴入任务目标或报错片段，本机毫秒检索记忆卡与历史相似会话，自动过滤不适用的经验，命中后可一键复制脱敏短提示。</p>
       </div>`;

  body.innerHTML = `
    <div class="recall-left-col">
      <textarea id="recall-input" class="recall-textarea" placeholder="例如：本地接口 503 超时 / 部署环境变量覆盖 / 列表统计口径不一致…">${esc(state.recallQuery)}</textarea>
      <div class="recall-controls">
        <label style="font-size:12px;display:flex;align-items:center;gap:6px;cursor:pointer;">
          <input type="checkbox" id="chk-recall-strict" ${state.recallStrict ? "checked" : ""} />
          严格报错门控
        </label>
        <div style="display:flex;gap:6px;">
          <button type="button" class="btn btn-secondary btn-xs" id="btn-recall-shadow">影子试跑</button>
          <button type="button" class="btn btn-primary btn-xs" id="btn-recall-run">毫秒检索</button>
        </div>
      </div>
      ${capsuleHtml}
    </div>
    <div class="recall-right-col">${rightHtml}</div>
  `;
}

async function runRecall(logMode = "none") {
  const input = byId("recall-input");
  const q = (input ? input.value : state.recallQuery).trim();
  state.recallQuery = q;
  if (!q) {
    showToast("先输入任务目标或报错片段");
    return;
  }
  try {
    state.recallResult = await apiPost("/api/recall", {
      query: q,
      strict: state.recallStrict,
      collections: ["local"],
      log_mode: logMode
    });
    renderRecallModal();
    if (logMode === "shadow") {
      showToast(`已记录 1 次影子试跑 (${Number(state.recallResult.elapsed_ms || 0).toFixed(1)} ms)`);
    }
  } catch (e) {
    showToast(e.message);
  }
}

// ============================================================================
// Deploy Managed Block & Shadow Hook Diff Preview Modal
// ============================================================================

function renderDiffHtml(diffText) {
  const lines = String(diffText || "").split("\n");
  return `<div class="diff-viewer">${lines
    .map((ln) => {
      const cls = ln.startsWith("+") && !ln.startsWith("+++")
        ? "is-add"
        : ln.startsWith("-") && !ln.startsWith("---")
        ? "is-del"
        : ln.startsWith("@@") || ln.startsWith("---") || ln.startsWith("+++")
        ? "is-hunk"
        : "";
      return `<div class="diff-line ${cls}">${esc(ln || " ")}</div>`;
    })
    .join("")}</div>`;
}

async function openDeployModal(target = "claude_md") {
  state.deployModal.target = target;
  state.deployModal.scope = target === "claude_hook" ? "global" : "project";
  state.deployModal.mode = "shadow";
  if (!state.deployModal.projectDir) {
    const firstFolder = state.tasks.find((t) => t.folder_path)?.folder_path || "";
    state.deployModal.projectDir = state.activeTaskDetail?.summary?.folder_path || firstFolder;
  }
  if (!state.deployModal.projectDir && target !== "claude_hook") {
    state.deployModal.scope = "global";
  }
  openModalEl(byId("deploy-modal"));
  await fetchDeployPreview();
}

function buildDeployBody() {
  const dm = state.deployModal;
  return {
    target: dm.target,
    scope: dm.scope,
    project_dir: dm.scope === "project" ? dm.projectDir || null : null,
    mode: dm.target === "claude_hook" ? dm.mode : undefined,
    profile_markdown: state.memoryOverview?.profile?.markdown || undefined
  };
}

async function fetchDeployPreview() {
  state.deployModal.loading = true;
  state.deployModal.error = "";
  renderDeployModal();
  try {
    state.deployModal.preview = await apiPost("/api/deploy/preview", buildDeployBody());
  } catch (e) {
    state.deployModal.error = e.message;
    state.deployModal.preview = null;
  } finally {
    state.deployModal.loading = false;
    renderDeployModal();
  }
}

async function applyDeployConfig() {
  try {
    const res = await apiPost("/api/deploy/apply", buildDeployBody());
    showToast(`已安全写入：${res.path || "目标配置"}（随时可一键撤销）`);
    await loadAllData();
    await fetchDeployPreview();
  } catch (e) {
    showToast("部署失败：" + e.message);
  }
}

async function revertDeployConfig() {
  try {
    const res = await apiPost("/api/deploy/revert", buildDeployBody());
    showToast(`已撤销托管写入：${res.path || "目标配置"}`);
    await loadAllData();
    await fetchDeployPreview();
  } catch (e) {
    showToast("撤销失败：" + e.message);
  }
}

function renderDeployModal() {
  const body = byId("deploy-body");
  const foot = byId("deploy-foot");
  if (!body || !foot) return;

  const dm = state.deployModal;
  const projects = state.tasks.filter((t) => t.folder_path).slice(0, 12);
  const isHook = dm.target === "claude_hook";

  const previewHtml = dm.loading
    ? `<div class="empty-box"><p class="muted">正在生成变更预览…</p></div>`
    : dm.error
    ? `<div class="turning-box" style="display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;">
         <span>${esc(dm.error)}</span>
         ${!isHook && dm.scope === "project" ? `<button type="button" class="btn btn-secondary btn-xs" id="btn-deploy-fallback-global">改为用户全局预览</button>` : ""}
       </div>`
    : dm.preview
    ? `
      <div style="display:flex;justify-content:space-between;align-items:center;gap:10px;flex-wrap:wrap;font-size:12px;">
        <span class="mono">目标文件：<strong>${esc(dm.preview.path || "--")}</strong></span>
        <div style="display:flex;gap:6px;align-items:center;">
          ${dm.preview.has_managed ? `<span class="tag tag-good">已存在托管块</span>` : ""}
          ${dm.preview.token_estimate != null ? `<span class="tag mono">${dm.preview.token_estimate} / 300 tok</span>` : ""}
        </div>
      </div>
      ${renderDiffHtml(dm.preview.diff || dm.preview.after_preview || "无变更")}
      <div class="muted" style="font-size:12px;line-height:1.5;">
        ${isHook ? "Claude Code UserPromptSubmit Hook：优先开启影子模式（只记录「本该命中」，不强行注入），确认准确率后再切正式生效。" : "只更新 <code class=\"mono\">&lt;!-- trace:managed:start --&gt;</code> 到 <code class=\"mono\">&lt;!-- trace:managed:end --&gt;</code> 托管块，绝不碰你手写的内容。"}
      </div>`
    : "";

  body.innerHTML = `
    <div class="deploy-tabs-row">
      <div class="ai-format-tabs">
        <button type="button" class="ai-tab-btn ${dm.target === "claude_md" ? "active" : ""}" data-deploy-target="claude_md">CLAUDE.md</button>
        <button type="button" class="ai-tab-btn ${dm.target === "agents_md" ? "active" : ""}" data-deploy-target="agents_md">AGENTS.md</button>
        <button type="button" class="ai-tab-btn ${dm.target === "claude_hook" ? "active" : ""}" data-deploy-target="claude_hook">Claude 影子 Hook</button>
      </div>
      <div style="display:flex;gap:6px;align-items:center;flex-wrap:wrap;">
        ${
          isHook
            ? `<select class="select-field" style="min-height:28px;padding:2px 24px 2px 8px;font-size:11.5px;" id="deploy-hook-mode-sel">
                 <option value="shadow" ${dm.mode === "shadow" ? "selected" : ""}>影子模式（推荐先开）</option>
                 <option value="on" ${dm.mode === "on" ? "selected" : ""}>正式注入模式</option>
               </select>`
            : `<select class="select-field" style="min-height:28px;padding:2px 24px 2px 8px;font-size:11.5px;" id="deploy-scope-sel">
                 ${projects.length ? `<option value="project" ${dm.scope === "project" ? "selected" : ""}>写入项目目录</option>` : ""}
                 <option value="global" ${dm.scope === "global" ? "selected" : ""}>写入用户全局</option>
               </select>
               ${
                 dm.scope === "project" && projects.length
                   ? `<select class="select-field" style="min-height:28px;padding:2px 24px 2px 8px;font-size:11.5px;max-width:200px;" id="deploy-project-sel">
                        ${projects.map((p) => `<option value="${esc(p.folder_path)}" ${dm.projectDir === p.folder_path ? "selected" : ""}>${esc(p.task_name)}</option>`).join("")}
                      </select>`
                   : ""
               }`
        }
      </div>
    </div>
    ${previewHtml}
  `;

  foot.innerHTML = `
    <button type="button" class="btn btn-warn btn-sm" id="btn-deploy-revert">一键撤销</button>
    <div style="display:flex;gap:8px;">
      <button type="button" class="btn btn-secondary btn-sm" id="deploy-close-foot">先不写</button>
      <button type="button" class="btn btn-primary btn-sm" id="btn-deploy-apply" ${dm.loading || dm.error ? "disabled" : ""}>确认安全写入</button>
    </div>
  `;
}

// ============================================================================
// 4-Step Cinematic First-Run Onboarding (Section 7 + Pixel Sunrise Stage)
// ============================================================================

async function openOnboarding(step = 1) {
  state.obStep = step;
  if (!state.obProjectId && state.tasks.length) {
    state.obProjectId = (state.tasks.find((t) => !t.is_folderless) || state.tasks[0]).task_id;
  }
  openModalEl(byId("onboarding-modal"));
  renderOnboarding();

  if (step === 3 && state.obProjectId && !state.obProjectDetail) {
    const raw = await apiGetOptional("/api/task", { id: state.obProjectId, window: 30 });
    if (raw) {
      state.obProjectDetail = {
        ...raw,
        summary: normalizeTaskSummary(raw.report || raw.summary),
        subtasks: (raw.subtasks || raw.sessions || []).map(normalizeSubtask)
      };
      renderOnboarding();
    }
  } else if (step === 4 && !state.obShadowPreview) {
    const proj = state.tasks.find((t) => t.task_id === state.obProjectId);
    state.obShadowPreview = await apiPost("/api/deploy/preview", {
      target: "claude_md",
      scope: proj?.folder_path ? "project" : "global",
      project_dir: proj?.folder_path || null,
      profile_markdown: state.memoryOverview?.profile?.markdown || undefined
    }).catch(() => null);
    renderOnboarding();
  }
}

window.openOnboarding = openOnboarding;

function closeOnboarding() {
  closeModalEl(byId("onboarding-modal"));
  try {
    localStorage.setItem(OB_SEEN_KEY, "1");
  } catch {
    /* ignore */
  }
}

function renderOnboarding() {
  const ov = state.overview || {};
  const nf = state.todayData?.noise_funnel || null;
  const totalSessions = nf?.total_sessions ?? ov.total_sessions ?? 0;
  const noiseSessions = nf?.noise_sessions ?? ov.noise_sessions ?? 0;
  const automatedSessions = nf?.automated_or_subagent ?? 0;
  const interactiveSessions = nf?.interactive_sessions ?? Math.max(0, totalSessions - noiseSessions - automatedSessions);
  const agents = detectedAgents();

  const hero = byId("ob-hero");
  if (hero) {
    hero.innerHTML = `
      ${OB_SUNRISE_SVG}
      <div class="ob-hero-overlay">
        <div class="ob-hero-top">
          <div class="ob-brand-tag mono">
            <span class="ob-brand-dot" aria-hidden="true"></span>
            <span>Trace Valley · 本地 AI 复盘与记忆</span>
          </div>
          <button type="button" class="ob-skip-btn" id="ob-close">跳过直接进工作台</button>
        </div>
        <div>
          <h2 class="ob-hero-slogan" id="ob-title">Let your agent learn from the best agent online.</h2>
          <p class="ob-hero-sub">纯本机零上传，不强制改写任何 Agent 配置；3 分钟挑出你的第一张可验证记忆卡。</p>
        </div>
      </div>
    `;
  }

  byId("ob-steps-bar").innerHTML = [
    [1, "01", "识别 Agent & 桌宠"],
    [2, "02", "30 秒项目体检"],
    [3, "03", "看先错后对采纳卡"],
    [4, "04", "安全预览再写入"]
  ]
    .map(
      ([n, code, lbl]) => `
        <button type="button" role="tab" aria-selected="${state.obStep === n}" class="ob-step-tab ${state.obStep === n ? "active" : ""} ${state.obStep > n ? "is-done" : ""}" data-ob-step="${n}">
          <span class="ob-step-num mono">${state.obStep > n ? "✓" : code}</span>
          <span>${lbl}</span>
        </button>`
    )
    .join("");

  const body = byId("ob-body");
  const foot = byId("ob-foot");

  if (state.obStep === 1) {
    const mascotCards = Object.values(MASCOTS)
      .map(
        (m, idx) => `
        <button type="button" class="ob-mascot-card ob-stagger ${state.mascot === m.id ? "is-selected" : ""}" style="--stagger:${idx}" data-pick-mascot="${m.id}">
          <div class="ob-mascot-stage">
            <span class="ob-mascot-sprite">${m.svg}</span>
            <span class="ob-mascot-pedestal" aria-hidden="true"></span>
          </div>
          <strong class="ob-mascot-name">${esc(m.name)}</strong>
          <span class="ob-mascot-sub muted">${esc(m.sub)}</span>
        </button>`
      )
      .join("");

    const sourcesHtml = agents.length
      ? agents
          .map(
            ([a, n], idx) => `
            <div class="ob-source-pill ob-stagger" style="--stagger:${idx + 2}">
              <span class="ob-source-dot" aria-hidden="true"></span>
              <strong>${esc(a)}</strong>
              <span class="mono muted">${n} 条</span>
            </div>`
          )
          .join("")
      : `<div class="ob-source-pill"><span class="muted">尚未扫描到本机对话，点击左下角「立即扫描」</span></div>`;

    body.innerHTML = `
      <div class="ob-section">
        <div class="ob-section-head">
          <h3>选择你的桌面吉祥物</h3>
          <span class="muted" style="font-size:12px;">平时安静待命，有待审卡片时才点亮角标</span>
        </div>
        <div class="ob-mascot-grid">${mascotCards}</div>
      </div>
      <div class="ob-section">
        <div class="ob-section-head">
          <h3>已识别本机 Agent 日志</h3>
          <span class="muted mono" style="font-size:11.5px;">共 ${totalSessions} 会话 · ${fmtBytes(ov.db_size_bytes || 0)}</span>
        </div>
        <div class="ob-source-grid">${sourcesHtml}</div>
      </div>
    `;
    foot.innerHTML = `
      <button type="button" class="btn btn-secondary btn-sm" data-action="sync">立即扫描本机</button>
      <button type="button" class="btn btn-primary" data-ob-step="2">下一步：挑一个项目体检</button>
    `;
  } else if (state.obStep === 2) {
    const nonNoise = Math.max(0, totalSessions - noiseSessions);
    const nonNoisePct = totalSessions > 0 ? Math.max(16, Math.round((nonNoise / totalSessions) * 100)) : 50;
    const interPct = totalSessions > 0 ? Math.max(12, Math.round((interactiveSessions / totalSessions) * 100)) : 30;
    const candidates = state.tasks.filter((t) => !t.is_folderless).slice(0, 4);
    const list = candidates.length ? candidates : state.tasks.slice(0, 4);

    body.innerHTML = `
      <div class="ob-section">
        <div class="ob-section-head">
          <h3>已剔除自动与空会话，只保留真实交互</h3>
          <span class="muted mono" style="font-size:11.5px;">全量本机口径</span>
        </div>
        <div class="ob-funnel">
          <div>
            <div class="ob-funnel-lbl"><strong>本机原始会话</strong><span class="mono">${totalSessions} 条</span></div>
            <div class="ob-funnel-track"><div class="ob-funnel-bar is-raw" style="--target-w:100%"></div></div>
          </div>
          <div>
            <div class="ob-funnel-lbl"><strong>剔除空会话与子代理日志</strong><span class="mono">${nonNoise} 条 <small class="muted">(滤除噪声 ${noiseSessions} / 自动 ${automatedSessions})</small></span></div>
            <div class="ob-funnel-track"><div class="ob-funnel-bar is-clean" style="--target-w:${nonNoisePct}%"></div></div>
          </div>
          <div>
            <div class="ob-funnel-lbl"><strong>计入成绩单的真实交互</strong><span class="mono ok-text">${interactiveSessions} 条</span></div>
            <div class="ob-funnel-track"><div class="ob-funnel-bar is-gold" style="--target-w:${interPct}%"></div></div>
          </div>
        </div>
      </div>
      <div class="ob-section">
        <div class="ob-section-head">
          <h3>挑一个项目做 30 秒体检</h3>
          <span class="muted" style="font-size:12px;">下一步看它最典型的一次「先错后对」</span>
        </div>
        <div class="ob-project-grid">
          ${
            list.length
              ? list
                  .map(
                    (t) => `
                    <button type="button" class="ob-project-card ${state.obProjectId === t.task_id ? "is-selected" : ""}" data-ob-project="${esc(t.task_id)}">
                      <div style="display:flex;justify-content:space-between;align-items:center;gap:6px;">
                        <strong style="font-size:13px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(t.task_name)}</strong>
                        <span class="tag tag-gold mono">先错后对 ${t.recovered_count}</span>
                      </div>
                      <div class="muted mono" style="font-size:11px;">交互 ${t.interactive_count} · 顺利 ${t.smooth_count} · 翻车 ${t.failed_count}</div>
                    </button>`
                  )
                  .join("")
              : `<div class="empty-box" style="grid-column:1/-1;"><span class="muted">暂无活跃项目，可先进入工作台扫描。</span></div>`
          }
        </div>
      </div>
    `;
    foot.innerHTML = `
      <button type="button" class="btn btn-secondary btn-sm" data-ob-step="1">上一步</button>
      <button type="button" class="btn btn-primary" data-ob-step="3">下一步：看一次「先错后对」</button>
    `;
  } else if (state.obStep === 3) {
    const det = state.obProjectDetail;
    const recSub = (det?.subtasks || []).find((s) => s.verdict_label === "recovered") ||
      (det?.subtasks || []).find((s) => s.verdict_label === "failed") ||
      (det?.subtasks || [])[0];
    const pendingCard = state.playbooks.find((p) => p.card.status === "candidate")?.card || null;
    const rev = det?.cached_review || det?.instant_review || null;
    const cardTitle = pendingCard?.body?.title || rev?.playbook_title || "先锁清改动边界，改完立刻跑真实验证";
    const cardDo = pendingCard?.body?.do_this || rev?.playbook_do || "动手前先限定只改目标文件，改完执行真实构建或单测再回报完成。";
    const cardAvoid = pendingCard?.body?.avoid || rev?.playbook_avoid || "不要跳过复现直接大改，也不要没跑验证就宣称修好了。";
    const quote = recSub?.turning_quote || recSub?.goal || "本机真实纠偏对话记录";

    body.innerHTML = `
      <div class="ob-turning-preview ob-stagger" style="--stagger:0">
        <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;">
          <span class="tag tag-gold">${SPRITES.vRecovered}先错后对 · 真实转折点</span>
          ${recSub ? `<button type="button" class="ghost-link-btn" data-open-session="${esc(recSub.session_id)}">查看原对话</button>` : ""}
        </div>
        <div class="turning-box">用户纠偏原话：「${esc(quote.slice(0, 110))}」</div>
        <div style="display:flex;flex-direction:column;gap:6px;">
          <strong style="font-size:14px;">提炼出的第一张记忆卡：${esc(cardTitle)}</strong>
          <div style="font-size:12.5px;"><strong class="ok-text">教 AI 这么做：</strong>${esc(cardDo)}</div>
          <div style="font-size:12.5px;"><strong class="warn-text">别再踩的坑：</strong>${esc(cardAvoid)}</div>
        </div>
        <div style="display:flex;justify-content:flex-end;">
          <button type="button" class="btn ${state.obAdoptedFirst ? "btn-secondary" : "btn-primary"} btn-sm" id="btn-ob-adopt-first" data-ob-card-id="${esc(pendingCard?.card_id || "")}" ${state.obAdoptedFirst ? "disabled" : ""}>
            ${state.obAdoptedFirst ? "已采纳给 AI ✓" : "说得对，采纳给 AI"}
          </button>
        </div>
      </div>
    `;
    foot.innerHTML = `
      <button type="button" class="btn btn-secondary btn-sm" data-ob-step="2">上一步</button>
      <button type="button" class="btn btn-primary" data-ob-step="4">下一步：选择部署方式</button>
    `;
  } else {
    const preview = state.obShadowPreview;
    const sampleDiff = preview?.diff || [
      "--- CLAUDE.md (只增写托管块，绝不覆盖手写规则)",
      "+++ CLAUDE.md",
      "@@ managed block @@",
      "+<!-- trace:managed:start -->",
      "+- 动手前先锁清改动文件边界，不扩散无关重构",
      "+- 宣称修好前必须执行真实构建或单测验证",
      "+<!-- trace:managed:end -->"
    ].join("\n");

    body.innerHTML = `
      <div class="ob-section">
        <div class="ob-section-head">
          <h3>先开影子模式预览，绝不偷偷改配置</h3>
          <label style="font-size:12px;display:inline-flex;align-items:center;gap:6px;cursor:pointer;">
            <input type="checkbox" id="chk-ob-shadow" ${state.obShadowEnabled ? "checked" : ""} />
            默认影子模式（先观察，不强改）
          </label>
        </div>
        ${renderDiffHtml(sampleDiff)}
      </div>
      <div class="ob-promise-banner">
        部署确认后，下次在这个项目开工，AI 会先看到这张卡。
      </div>
    `;
    foot.innerHTML = `
      <button type="button" class="btn btn-secondary btn-sm" data-ob-step="3">上一步</button>
      <div style="display:flex;gap:8px;align-items:center;">
        <button type="button" class="btn btn-secondary btn-sm" id="btn-ob-open-deploy">去配置真实部署</button>
        <button type="button" class="btn btn-primary" id="btn-ob-finish">进入 Trace Valley →</button>
      </div>
    `;
  }
}

// ============================================================================
// The session drawer (GET /api/session/trace): how it went, then a row per line you said with what the Agent did
// until your next one, every row on one time axis: the trace as a waterfall. A row opens to its steps, a step to
// its records.
// ============================================================================

const TRACE_EVENT_WORD = { user: "你说", assistant: "它说", tool_call: "调用", tool_result: "结果", error: "出错", system: "系统" };
const TRACE_RECORDS_MAX = 400; // ponytail: a step's records past this are left to 导出 JSON

function fmtClock(ms) {
  if (!ms) return "";
  try {
    return new Intl.DateTimeFormat("zh-CN", { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }).format(new Date(ms));
  } catch {
    return "";
  }
}

function fmtHm(ms) {
  if (!(ms > 0)) return "";
  const d = new Date(ms);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function setDrawerLogo(agentId) {
  const el = byId("drawer-logo");
  if (!el) return;
  const known = Boolean(AGENT_NAME[agentId]); // an Agent without a logo is named in the line under the title
  el.innerHTML = known ? agentBadgeHtml(agentId) : "";
  el.hidden = !known;
}

const traceDot = (kind) => `<i class="tr-dot tk-${esc(kind)}" aria-hidden="true"></i>`;
const traceKindWord = (kind) => TRACE_KIND_LABEL[kind] || TRACE_KIND_LABEL.other;
const traceKindsHtml = (kinds) => kinds.map((k) => `<span>${traceDot(k.kind)}${traceKindWord(k.kind)} ${Number(k.n)}</span>`).join("");

// An event's raw log line, opened under it on demand (loadRawEventPayload): the full text of what was said, and
// everything the summaries leave out.
const traceRawHtml = (eventId, label = "原始记录") =>
  `<button type="button" class="ghost-link-btn" data-read-raw="${esc(eventId)}" data-raw-slot-id="raw-slot-drawer-${esc(eventId)}">${label}</button><div class="tr-raw" id="raw-slot-drawer-${esc(eventId)}"></div>`;

// A bar on a track, coloured by what its steps were, in proportion.
function traceBarHtml(kinds, span) {
  const segs = kinds.length ? kinds.map((k) => `<i class="tk-${esc(k.kind)}" style="flex:${Number(k.n)}"></i>`).join("") : `<i class="tk-none"></i>`;
  return `<span class="tr-bar" style="left:${span.left.toFixed(2)}%;width:${span.width.toFixed(2)}%">${segs}</span>`;
}

// A row's work in words, under its bar: 「忙了 12 分 · 读文件 38 · 跑命令 17 · 出错 2」. 忙了 is counted on the server
// like the plant's 时长, so the rows never add up to more than it.
function traceDidHtml(t, last) {
  let html = traceKindsHtml(t.kinds);
  if (t.errors) html += `<span class="tr-bad">出错 ${Number(t.errors)}</span>`;
  if (t.interrupted) html += `<span class="tr-esc">打断（Esc）</span>`;
  if (!html) html = `<span>${t.reply ? "只回了话，没动手" : last ? "这句之后没有记录" : "它还没接话，你又说了下一句"}</span>`;
  return `<div class="tr-did tnum">${t.active_secs >= 1 ? `<span class="tr-busy">忙了 ${fmtSecs(t.active_secs)}</span>` : ""}${html}</div>`;
}

// The top: what it did, its last words and the files it wrote, so you know what this was before reading any row.
function traceSummaryHtml(s, tr, files) {
  const farmRow = state.drawerPlant ? null : state.farm.data?.byId.get(s.session_id); // a plant's own row above says these
  const end = tr.ending;
  const row = (label, html) => `<div class="tr-sum-row"><span class="tr-lbl">${label}</span>${html}</div>`;
  const fileChips = files
    .map((f) => `<button type="button" class="tr-file mono" data-tr-focus="${esc(f.event_id)}" data-tip="${esc(f.path)} · 看它在哪写的">${esc(f.path.split("/").filter(Boolean).pop() || f.path)}</button>`)
    .join("");
  return `
    <section class="tr-sum">
      <div class="tr-sum-top">
        ${farmRow ? farmFacts(farmRow) : ""}
        <span class="tr-acts">
          <button type="button" class="ghost-link-btn" data-recall-from="${esc(s.clean_goal || "")}">查同类记忆</button>
          <button type="button" class="ghost-link-btn" id="btn-drawer-copy-id">复制 ID</button>
          <button type="button" class="ghost-link-btn" id="btn-drawer-export">导出 JSON</button>
        </span>
      </div>
      ${tr.kinds.length ? row("它做了什么", `<div class="tr-kinds tnum">${traceKindsHtml(tr.kinds)}</div>`) : end ? row("它做了什么", `<span class="muted">没动手，只回了话</span>`) : ""}
      ${end ? row("它最后说", `<div><p class="tr-end">${esc(end.text)}</p><button type="button" class="ghost-link-btn tr-end-go" data-tr-jump="${Number(end.row)}">看它在哪说的</button></div>`) : ""}
      ${files.length ? row("它写过的文件", `<div class="tr-files">${fileChips}</div>`) : ""}
    </section>`;
}

function traceTurnHtml(t, row, idx) {
  const open = state.drawer.open.has(idx);
  const a = t.ask;
  const tag = a && TRACE_ASK_TAG[a.kind] ? `<span class="tr-tag is-${esc(a.kind)}">${TRACE_ASK_TAG[a.kind]}</span>` : "";
  const said = a ? esc(a.text || "（这句没有文字）") : `<span class="muted">这段没有你说的话，是它自己做的</span>`;
  // Each line you said keeps one element with its event id: a jump lands on it, marks can hang on it.
  const lineId = a ? ` id="tr-ev-${Number(a.row)}" data-ev="${esc(a.event_id)}"` : "";
  return `
    <li class="tr-turn${open ? " is-open" : ""}" id="tr-turn-${idx}">
      <button type="button" class="tr-line" data-tr-turn="${idx}" aria-expanded="${open}"${lineId}>
        <span class="tr-time tnum">${fmtHm(a?.ts_ms || t.start_ms)}</span>
        <span class="tr-said">${tag}${said}</span>
      </button>
      <div class="tr-track" aria-hidden="true">${traceBarHtml(t.kinds, row)}</div>
      ${t.reply ? `<p class="tr-reply"><b>它回</b>${esc(t.reply.text)}</p>` : `<span></span>`}
      ${traceDidHtml(t, idx === state.drawer.trace.turns.length - 1)}
      ${open ? traceItemsHtml(t, idx) : ""}
    </li>`;
}

// An opened row: its steps and the Agent's words in order, each step on the row's own span.
function traceItemsHtml(t, idx) {
  const d = state.drawer;
  const items = t.items.map((it, i) => {
    if (it.kind === "say") return `<li class="tr-say" id="tr-ev-${Number(it.first_row)}"><b>它说</b>${esc(it.text)} ${traceRawHtml(it.event_id)}</li>`;
    const key = `${idx}:${i}`;
    const open = d.stepOpen.has(key);
    const hint = it.text || it.tools.filter(Boolean).join(" · ");
    return `
      <li class="tr-step${open ? " is-open" : ""}">
        <button type="button" class="tr-step-hd" data-tr-step="${key}" aria-expanded="${open}">
          <span class="tr-k">${traceDot(it.kind)}${traceKindWord(it.kind)}${it.n > 1 ? ` ×${Number(it.n)}` : ""}</span>
          ${hint ? `<span class="tr-hint mono">${esc(hint)}</span>` : ""}
          ${it.errors ? `<span class="tr-bad">出错 ${Number(it.errors)}</span>` : ""}
        </button>
        <div class="tr-track" aria-hidden="true">${traceBarHtml([{ kind: it.kind, n: 1 }], traceItemSpan(t, it))}</div>
        ${open ? traceRecordsHtml(key) : ""}
      </li>`;
  });
  if (t.more) {
    const key = `${idx}:more`;
    const open = d.stepOpen.has(key);
    items.push(`
      <li class="tr-step tr-more">
        <button type="button" class="ghost-link-btn" data-tr-step="${key}" aria-expanded="${open}">后面还有 ${Number(t.more)} 项没列出，看接下来的记录</button>
        ${open ? traceRecordsHtml(key) : ""}
      </li>`);
  }
  if (!items.length) items.push(`<li class="tr-say muted">这句之后它没有动手。</li>`);
  if (t.ask) items.unshift(`<li class="tr-say">${traceRawHtml(t.ask.event_id, "你这句的原始记录")}</li>`);
  return `<ol class="tr-items">${items.join("")}</ol>`;
}

// A step's own records (GET /api/session by row offset), each with its raw log line on demand.
function traceRecordsHtml(key) {
  const got = state.drawer.steps.get(key);
  if (!got || got.loading) return `<p class="tr-evs muted">正在读这一步的记录…</p>`;
  if (got.error) return `<p class="tr-evs tr-bad">没读出来：${esc(got.error)}</p>`;
  const rows = got.events.map((ev, j) => {
    const bad = ev.is_error || ev.kind === "error";
    const slot = `raw-slot-drawer-${ev.event_id}`;
    return `
      <li class="tr-ev${bad ? " is-bad" : ""}" id="tr-ev-${got.first + j}">
        <span class="tr-time tnum">${fmtClock(ev.ts_ms)}</span>
        <span class="tr-ev-k">${bad ? "出错" : TRACE_EVENT_WORD[ev.kind] || "记录"}</span>
        <span class="tr-ev-sum mono">${esc(ev.short_summary || ev.tool_name || "")}</span>
        <button type="button" class="ghost-link-btn" data-read-raw="${esc(ev.event_id)}" data-raw-slot-id="${esc(slot)}">原始记录</button>
        <div class="tr-raw" id="${esc(slot)}"></div>
      </li>`;
  });
  if (got.cut) rows.push(`<li class="tr-ev-cut muted">还有 ${got.cut} 条没列出，导出 JSON 能看到全部。</li>`);
  return `<ol class="tr-evs">${rows.join("")}</ol>`;
}

// The whole session at a glance, on the rows' own time axis: each slice coloured by what most of its tool calls
// were and taller where it was busier, a tick on top where you said something, a mark under it where something
// failed. A slice opens nothing; it scrolls to the row that was running then. Mouse only: the rows below say the same
// to a keyboard or screen reader, without 120 stops on the way.
function traceOverviewHtml(tr, s) {
  const cols = traceOverviewCols(tr.overview);
  if (!cols.length) return "";
  const html = cols
    .map((c, i) => {
      const tip = [c.n ? `${traceKindWord(c.kind)}为主 · ${c.n} 次调用` : "没有调用", c.said ? `你说了 ${c.said} 句${c.corrections ? `（纠偏 ${c.corrections}）` : ""}` : "", c.errors ? `出错 ${c.errors}` : ""]
        .filter(Boolean)
        .join(" · ");
      return `<button type="button" class="tro-col" tabindex="-1" data-tr-bin="${i}" data-tip="${esc(tip)}">${c.said ? `<i class="tro-said${c.corrections ? " is-corr" : ""}"></i>` : ""}${c.h ? `<i class="tro-bar tk-${esc(c.kind)}" style="height:${Math.round(c.h * 100)}%"></i>` : ""}${c.errors ? `<i class="tro-err"></i>` : ""}</button>`;
    })
    .join("");
  const first = tr.turns[0]?.start_ms || s.started_at_ms;
  const last = tr.turns[tr.turns.length - 1]?.end_ms || s.ended_at_ms;
  return `
    <div class="tro">
      <div class="tro-cols" aria-hidden="true">${html}</div>
      <div class="tro-ends tnum"><span>${esc(fmtTime(first))}</span><span>空档最多算 ${Number(tr.idle_cap_min)} 分钟</span><span>${esc(fmtTime(last))}</span></div>
    </div>`;
}

function renderDrawerContent() {
  const { session: s, trace: tr, files } = state.drawer;
  if (!s || !tr) return;
  const rows = traceRows(tr);
  const list = tr.turns
    .map((t, i) => `${rows[i].sep ? `<li class="tr-sep">${esc(rows[i].sep)}</li>` : ""}${traceTurnHtml(t, rows[i], i)}`)
    .join("");
  byId("drawer-body").innerHTML = `
    ${traceSummaryHtml(s, tr, files)}
    <section class="tr">
      <header class="tr-head">
        <div>
          <h3>过程</h3>
          <p class="tr-how">每行是你说的一句话，右边的条是它接着干活的那一段。上面这条是整次会话，点哪里就到哪一行；点一行看它每一步。</p>
        </div>
        ${traceOverviewHtml(tr, s)}
      </header>
      ${list ? `<ol class="tr-list">${list}</ol>` : `<div class="empty-box"><p class="muted">这次会话没有能读的记录。</p></div>`}
    </section>`;
}

// Scrolls an element of the drawer into view and marks it for a moment.
function drawerFlash(el) {
  el.scrollIntoView({ behavior: "smooth", block: "center" });
  el.classList.remove("ev-flash");
  void el.offsetWidth;
  el.classList.add("ev-flash");
}

// A slice of the overview strip → the row running then.
function drawerGoToBin(i) {
  const tr = state.drawer.trace;
  if (!tr?.overview.length) return;
  const t = traceTurnAt(tr, ((i + 0.5) / tr.overview.length) * tr.active_ms);
  const el = byId(`tr-turn-${t}`);
  if (el) drawerFlash(el);
}

// One row again after it opened, closed or got its records; the other rows (and any raw record open there) stay.
function renderDrawerTurn(idx) {
  const tr = state.drawer.trace;
  const el = byId(`tr-turn-${idx}`);
  if (!tr || !el) return;
  el.outerHTML = traceTurnHtml(tr.turns[idx], traceRows(tr)[idx], idx);
}

function toggleDrawerTurn(idx) {
  const open = state.drawer.open;
  if (!open.delete(idx)) open.add(idx);
  renderDrawerTurn(idx);
}

async function toggleDrawerStep(key) {
  const d = state.drawer;
  const idx = Number(key.split(":")[0]);
  if (d.stepOpen.delete(key)) {
    renderDrawerTurn(idx);
    return;
  }
  d.stepOpen.add(key);
  renderDrawerTurn(idx);
  await loadDrawerRecords(key);
}

// The records under one step (`t:i`), or a row's past its listed items (`t:more`), read once.
async function loadDrawerRecords(key) {
  const d = state.drawer;
  const s = d.session;
  const [ts, is] = key.split(":");
  const turn = d.trace?.turns[Number(ts)];
  if (!turn || d.steps.get(key)?.events) return;
  let first;
  let n;
  if (is === "more") {
    first = traceMoreFrom(turn);
    n = turn.first_row + turn.rows - first;
  } else {
    const it = turn.items[Number(is)];
    if (!it) return;
    first = it.first_row;
    n = it.rows;
  }
  d.steps.set(key, { loading: true });
  try {
    const data = await apiGet("/api/session", { id: s.session_id, offset: first, limit: Math.max(1, Math.min(n, TRACE_RECORDS_MAX)) });
    if (state.drawer.session !== s) return;
    d.steps.set(key, { events: data.events || [], first, cut: Math.max(0, n - TRACE_RECORDS_MAX) });
  } catch (e) {
    if (state.drawer.session !== s) return;
    d.steps.set(key, { error: e.message });
  }
  renderDrawerTurn(Number(ts));
}

// Opens the row (and the step, or the row's unlisted tail) holding an event row, scrolls it into view and marks it
// for a moment.
async function drawerReveal(row) {
  const d = state.drawer;
  const s = d.session;
  const { t, i, more } = traceLocate(d.trace, row);
  if (t < 0) return false;
  d.open.add(t);
  const it = d.trace.turns[t].items[i];
  const key = more ? `${t}:more` : it && it.kind !== "say" ? `${t}:${i}` : "";
  if (key) {
    d.stepOpen.add(key);
    renderDrawerTurn(t);
    await loadDrawerRecords(key);
    if (state.drawer.session !== s) return false;
  } else {
    renderDrawerTurn(t);
  }
  const el = byId(`tr-ev-${row}`) || byId(`tr-turn-${t}`);
  if (!el) return false;
  drawerFlash(el);
  return true;
}

// To one event of the open conversation: a line the trace holds directly, anything else (a tool call, the
// record that wrote a file) through the server's lookup.
async function drawerJumpToEvent(eventId) {
  const d = state.drawer;
  const s = d.session;
  if (!s || !d.trace || !eventId) return;
  let row = traceRowOf(d.trace, eventId);
  if (row == null) {
    try {
      row = (await apiGet("/api/session/trace", { id: s.session_id, focus: eventId })).trace?.focus_row ?? null;
    } catch {
      row = null;
    }
    if (state.drawer.session !== s) return;
  }
  if (row == null || !(await drawerReveal(row))) showToast("这次会话里没找到这条记录");
}

// The whole conversation as a file: the trace and every record, read when you ask for it.
async function exportTraceJson() {
  const { session, trace } = state.drawer;
  if (!session) return;
  try {
    const data = await apiGet("/api/session", { id: session.session_id, limit: 50000, offset: 0 });
    const events = data.events || [];
    const payload = { exported_at: new Date().toISOString(), source: "trace-valley", session, trace, events };
    const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    const shortId = (session.session_id || "trace").slice(0, 24).replace(/[^a-zA-Z0-9_-]/g, "");
    a.href = url;
    a.download = `trace-${shortId}.json`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    showToast(`已导出 trace-${shortId}.json（${events.length} 条记录）`);
  } catch (e) {
    showToast("导出没成功：" + e.message);
  }
}

// opts.plant: opened from a farm plant, so the plant's row (its call, your buttons, the AI's reasons) sits on top.
async function openSessionDrawer(sessionId, highlightEventId = null, opts = {}) {
  const body = byId("drawer-body");
  state.drawerPlant = opts.plant ? sessionId : "";
  renderDrawerPlant();
  const token = ++state.drawerToken; // a later open wins
  state.drawer = { session: null, trace: null, files: [], open: new Set(), stepOpen: new Set(), steps: new Map() };
  byId("drawer-panel").classList.add("is-trace");
  byId("drawer-title").textContent = "正在读这次会话…";
  byId("drawer-sub").classList.remove("mono");
  byId("drawer-sub").textContent = "";
  setDrawerLogo("");
  body.innerHTML = renderStardewMiniLoading("正在读这次会话…", "把你说的每句话和它接着做的事排出来");
  openDrawerAnimated();

  try {
    const data = await apiGet("/api/session/trace", highlightEventId ? { id: sessionId, focus: highlightEventId } : { id: sessionId });
    if (token !== state.drawerToken) return;
    const s = data.session;
    const tr = data.trace;
    state.drawer = { session: s, trace: tr, files: data.files || [], open: new Set(), stepOpen: new Set(), steps: new Map() };
    byId("drawer-title").textContent = s.clean_goal || FARM_NO_GOAL;
    byId("drawer-sub").textContent = [AGENT_NAME[s.agent_id] || s.agent_id || "Agent", tr.dir, s.ended_at_ms > 0 ? farmWhen(s.started_at_ms, s.ended_at_ms) : ""].filter(Boolean).join(" · ");
    setDrawerLogo(s.agent_id);
    renderDrawerContent();
    if (tr.focus_row == null || !(await drawerReveal(tr.focus_row))) body.scrollTop = 0;
  } catch (e) {
    if (token !== state.drawerToken) return;
    body.innerHTML = `<div class="empty-box"><p class="muted">${esc(e.message)}</p></div>`;
  }
}

async function loadRawEventPayload(eventId, btn) {
  const slotId = btn.dataset.rawSlotId || `raw-slot-drawer-${eventId}`;
  const slot = byId(slotId);
  if (!slot) return;
  if (slot.dataset.loaded === "1") {
    slot.hidden = !slot.hidden;
    return;
  }
  btn.disabled = true;
  try {
    const data = await apiGet("/api/event/raw", { id: eventId });
    let pretty = data.raw || "";
    try {
      pretty = JSON.stringify(JSON.parse(pretty), null, 2);
    } catch {
      /* keep raw */
    }
    slot.innerHTML = `<pre class="raw-pre">${esc(pretty)}</pre>`;
    slot.dataset.loaded = "1";
  } catch (e) {
    slot.innerHTML = `<p class="muted" style="font-size:12px;">读取原盘失败：${esc(e.message)}</p>`;
  } finally {
    btn.disabled = false;
  }
}

// ============================================================================
// Actions: Sync, Playbook Review, Redaction Preview
// ============================================================================

async function triggerSync() {
  if (state.busy) return;
  state.busy = true;
  renderSettings();
  const t0 = performance.now();
  showLiveStreamBar("正在扫描本机 Agent 轨迹…", "解析真实 usage Token 与活跃时长", 0);
  const timer = setInterval(() => {
    showLiveStreamBar("正在扫描本机 Agent 轨迹…", "", performance.now() - t0);
  }, 250);
  try {
    const report = await apiPost("/api/ingest", {});
    state.lastIngestReport = report;
    await loadAllData();
    if (!byId("onboarding-modal").hidden) renderOnboarding();
    showToast(`扫描完成 (${report.elapsed_ms.toFixed(0)} ms)：解析 ${report.files_parsed}，写入 ${report.sessions_upserted} 会话`);
  } catch (e) {
    showToast(e.message);
  } finally {
    clearInterval(timer);
    hideLiveStreamBar();
    state.busy = false;
    renderSettings();
  }
}

async function handleReview(cardId, action) {
  try {
    await apiPost("/api/playbooks/review", { card_id: cardId, action });
    if (action === "confirm" || action === "prove") bumpDailyReviewCount();
    await loadAllData();
    const msg =
      action === "confirm"
        ? "已采纳，卡片进入记忆库"
        : action === "prove"
        ? "已标记为亲测好用"
        : "已移出并归档";
    showToast(msg);
  } catch (e) {
    showToast(e.message);
  }
}

async function openRedactPreview(cardId) {
  const entry = state.playbooks.find((p) => p.card.card_id === cardId);
  if (!entry) return;
  const c = entry.card;
  const snippet = `【${c.body.title}】\n- 适用：${c.body.when_to_use}\n- 做法：${c.body.do_this}\n- 避坑：${c.body.avoid}\n- 别乱用：${c.body.dont_use_when}`;
  try {
    const diff = await apiPost("/api/redact", { text: snippet });
    state.redactCopyText = diff.redacted;
    byId("redact-body").innerHTML = `
      <div style="display:flex;justify-content:space-between;align-items:center;font-size:12.5px;">
        <span>本地脱敏检查完成：替换 <strong class="mono">${diff.hits.length}</strong> 处敏感片段</span>
        <span class="tag tag-good">${diff.hits.length === 0 ? "已干净" : "已打码"}</span>
      </div>
      ${diff.hits
        .map(
          (h) => `
          <div class="redact-hit-row mono">
            <span class="tag">${esc(h.rule)}</span>
            <span class="redact-del">${esc(h.matched)}</span>
            <span>-></span>
            <span class="redact-add">${esc(h.replacement)}</span>
          </div>`
        )
        .join("")}
      <pre class="snippet-pre">${esc(diff.redacted)}</pre>
    `;
    openModalEl(byId("redact-modal"));
  } catch (e) {
    showToast(e.message);
  }
}

// ============================================================================
// Event Delegation & Keyboard Shortcuts
// ============================================================================

document.addEventListener("click", (e) => {
  // An open 视图 panel closes on a click anywhere outside it; the click still goes on to what it hit.
  if (state.farm.menu && !e.target.closest?.(".fm-menu, [data-fm-menu]")) farmMenu(false);
  if (state.view === "today" && farmClick(e)) return;
  const target = e.target.closest("button");
  if (!target) {
    const openSess = e.target.closest("[data-open-session]");
    if (openSess) {
      openSessionDrawer(openSess.dataset.openSession, openSess.dataset.openEvent || null);
      return;
    }
    const subRow = e.target.closest("[data-toggle-subtask]");
    if (subRow) {
      const sid = subRow.dataset.toggleSubtask;
      if (state.expandedSubtasks.has(sid)) state.expandedSubtasks.delete(sid);
      else state.expandedSubtasks.add(sid);
      renderTasksView();
      return;
    }
    const pbRow = e.target.closest("[data-toggle-pb]");
    if (pbRow) {
      const cid = pbRow.dataset.togglePb;
      if (state.expandedPlaybooks.has(cid)) state.expandedPlaybooks.delete(cid);
      else state.expandedPlaybooks.add(cid);
      renderMemoryView();
      return;
    }
    const planetCard = e.target.closest("[data-select-planet]");
    if (planetCard) {
      state.selectedPlanetId = planetCard.dataset.selectPlanet;
      renderBreadcrumb();
      renderCommunityView();
      return;
    }
    return;
  }

  // The plant's row on top of its conversation: your call, or a jump to the line the AI rested on.
  if (target.closest("#drawer-plant")) {
    if (target.dataset.fmJudge) farmJudge(target.dataset.fmSid, target.dataset.fmJudge);
    else if (target.dataset.drawerJump && state.drawer.session?.session_id === state.drawerPlant) drawerJumpToEvent(target.dataset.drawerJump); // once it has loaded
    return;
  }

  if (state.view === "tasks" && boardClick(target)) return;

  // Human verdict one-click override (must precede toggle-subtask!)
  if (target.dataset.voteSession && target.dataset.voteLabel) {
    submitHumanVerdict(target.dataset.voteSession, target.dataset.voteLabel);
    return;
  }
  if (target.dataset.openSession) {
    openSessionDrawer(target.dataset.openSession, target.dataset.openEvent || null);
    return;
  }
  if (target.dataset.toggleSubtask) {
    const sid = target.dataset.toggleSubtask;
    if (state.expandedSubtasks.has(sid)) state.expandedSubtasks.delete(sid);
    else state.expandedSubtasks.add(sid);
    renderTasksView();
    return;
  }
  if (target.dataset.togglePb) {
    const cid = target.dataset.togglePb;
    if (state.expandedPlaybooks.has(cid)) state.expandedPlaybooks.delete(cid);
    else state.expandedPlaybooks.add(cid);
    renderMemoryView();
    return;
  }
  if (target.dataset.view) {
    byId("rail").classList.remove("open");
    // The section you're in, clicked again: back to its top, as its first crumb does.
    if (target.dataset.view !== state.view) switchView(target.dataset.view);
    else crumbGo({ today: state.todayContrastOpen ? "today-root" : "farm-all", tasks: "tasks-root", memory: "memory", community: "community" }[state.view]);
    return;
  }
  if (target.dataset.goto) {
    switchView(target.dataset.goto);
    return;
  }
  if (target.dataset.crumb) {
    crumbGo(target.dataset.crumb);
    return;
  }
  if (target.dataset.openVitals) {
    openTodayVitalsDrawer();
    return;
  }
  if (target.dataset.openAttnAll) {
    openTodayAttentionDrawer();
    return;
  }
  if (target.dataset.openContrastBad && target.dataset.openContrastGood) {
    if (drawerMotion.isOpen) closeDrawerAnimated();
    if (state.view !== "today") switchView("today");
    openTodayContrastPair(target.dataset.openContrastBad, target.dataset.openContrastGood);
    return;
  }
  if (target.dataset.openTodayContrast) {
    openTodayContrastPair();
    return;
  }
  if (target.dataset.closeTodayContrast) {
    state.todayContrastOpen = false;
    state.todayContrastPair = null;
    renderBreadcrumb();
    renderTodayView();
    return;
  }
  if (target.dataset.communityFilter !== undefined) {
    state.communityFilter = target.dataset.communityFilter;
    renderCommunityView();
    return;
  }
  if (target.dataset.togglePlanet) {
    e.stopPropagation();
    toggleJoinPlanet(target.dataset.togglePlanet);
    return;
  }
  if (target.dataset.selectPlanet) {
    state.selectedPlanetId = target.dataset.selectPlanet;
    renderBreadcrumb();
    renderCommunityView();
    return;
  }
  if (target.dataset.jumpTask) {
    const tid = target.dataset.jumpTask;
    const tab = target.dataset.jumpTab || "detail"; // 去复盘 opens the review tab
    state.tasksRightTab = tab;
    const wantMode = tid.startsWith("ai-card:") ? "ai" : "folder";
    const modeChanged = state.effectiveTasksMode !== wantMode;
    // A domain filter that hides this task would leave the list showing one task and the detail another.
    const hidden = !state.tasks.some((t) => t.task_id === tid);
    if (hidden) state.activeRoleFilter = "";
    state.tasksMode = wantMode;
    switchView("tasks");
    state.tasksRightTab = tab;
    if (modeChanged || hidden) {
      loadTasksList().then(() => {
        openTaskDetail(tid, { keepTab: true });
        updateChromeCounters();
      });
    } else {
      openTaskDetail(tid, { keepTab: true });
    }
    return;
  }
  if (target.dataset.openTask) {
    openTaskDetail(target.dataset.openTask, { keepTab: true });
    return;
  }
  if (target.dataset.tasksTab) {
    state.tasksRightTab = target.dataset.tasksTab;
    renderBreadcrumb();
    renderTasksView();
    return;
  }
  if (target.dataset.tasksMode) {
    state.tasksMode = target.dataset.tasksMode;
    state.selectedTaskId = "";
    state.activeTaskDetail = null;
    loadTasksList().then(() => {
      updateChromeCounters();
      renderTasksView();
    });
    return;
  }
  if (target.dataset.jumpFolder) {
    const tid = target.dataset.jumpFolder;
    state.tasksMode = "folder";
    state.activeRoleFilter = "";
    state.tasksRightTab = "detail";
    switchView("tasks");
    loadTasksList().then(() => {
      openTaskDetail(tid);
      updateChromeCounters();
    });
    return;
  }
  if (target.dataset.gotoFolderTasks) {
    state.tasksMode = "folder";
    state.activeRoleFilter = "";
    switchView("tasks");
    loadTasksList().then(() => {
      updateChromeCounters();
      renderTasksView();
    });
    return;
  }
  if (target.dataset.windowDays !== undefined) {
    state.tasksWindowDays = Number(target.dataset.windowDays);
    loadTasksList().then(() => {
      updateChromeCounters();
      renderTasksView();
    });
    return;
  }
  if (target.dataset.roleFilter !== undefined) {
    state.activeRoleFilter = target.dataset.roleFilter;
    state.selectedTaskId = "";
    state.activeTaskDetail = null;
    loadTasksList().then(() => {
      updateChromeCounters();
      renderTasksView();
    });
    return;
  }
  if (target.dataset.verdictFilter !== undefined) {
    state.subtaskVerdictFilter = target.dataset.verdictFilter;
    renderTasksView();
    return;
  }
  if (target.dataset.reviewAiMode) {
    state.reviewAiMode = target.dataset.reviewAiMode;
    renderTasksView();
    if (state.reviewAiMode === "skill") {
      packageTaskSkill(false);
    }
    return;
  }
  if (target.id === "btn-package-skill") {
    packageTaskSkill(true);
    return;
  }
  if (target.dataset.skillFmt) {
    state.reviewSkillFormat = target.dataset.skillFmt;
    renderTasksView();
    return;
  }
  if (target.dataset.saveCandIdx !== undefined) {
    saveCandidateCardFromReview(Number(target.dataset.saveCandIdx));
    return;
  }
  if (target.dataset.memFilter) {
    state.memoryDeckFilter = target.dataset.memFilter;
    renderBreadcrumb();
    renderMemoryView();
    return;
  }
  if (target.dataset.deployTarget) {
    state.deployModal.target = target.dataset.deployTarget;
    state.deployModal.scope = target.dataset.deployTarget === "claude_hook" ? "global" : (state.deployModal.projectDir ? "project" : "global");
    fetchDeployPreview();
    return;
  }
  if (target.dataset.reviewCard && target.dataset.reviewAct) {
    handleReview(target.dataset.reviewCard, target.dataset.reviewAct);
    return;
  }
  if (target.dataset.redactCard) {
    openRedactPreview(target.dataset.redactCard);
    return;
  }
  if (target.dataset.copyCard) {
    const entry = state.playbooks.find((p) => p.card.card_id === target.dataset.copyCard);
    if (entry) {
      const c = entry.card;
      const text = `【${c.body.title}】\n- 适用：${c.body.when_to_use}\n- 做法：${c.body.do_this}\n- 避坑：${c.body.avoid}\n- 别乱用：${c.body.dont_use_when}`;
      copyText(text, "已复制记忆卡短提示");
    }
    return;
  }
  if (target.dataset.recallExample) {
    state.recallQuery = target.dataset.recallExample;
    const inp = byId("recall-input");
    if (inp) inp.value = state.recallQuery;
    runRecall("none");
    return;
  }
  if (target.dataset.recallFrom !== undefined) {
    closeDrawerAnimated();
    openRecallModal(target.dataset.recallFrom);
    runRecall("none");
    return;
  }
  // The session drawer's trace: open a row, open a step, go to a row, go to any record by its id.
  if (target.dataset.trTurn !== undefined) {
    toggleDrawerTurn(Number(target.dataset.trTurn));
    return;
  }
  if (target.dataset.trStep) {
    toggleDrawerStep(target.dataset.trStep);
    return;
  }
  if (target.dataset.trBin !== undefined) {
    drawerGoToBin(Number(target.dataset.trBin));
    return;
  }
  if (target.dataset.trJump !== undefined) {
    drawerReveal(Number(target.dataset.trJump));
    return;
  }
  if (target.dataset.trFocus) {
    drawerJumpToEvent(target.dataset.trFocus);
    return;
  }
  if (target.dataset.readRaw) {
    loadRawEventPayload(target.dataset.readRaw, target);
    return;
  }
  if (target.dataset.pickMascot) {
    setMascot(target.dataset.pickMascot, true);
    showToast(`桌面吉祥物已切换为「${MASCOTS[state.mascot].name}」`);
    return;
  }
  if (target.dataset.setReturnIdle !== undefined) {
    setReturnIdleMinutes(Number(target.dataset.setReturnIdle));
    return;
  }
  // 设置 and the AI 整理 window
  if (target.dataset.setPane) {
    openSettings(target.dataset.setPane);
    return;
  }
  if (target.dataset.aiTest) {
    testAiProvider(target.dataset.aiTest);
    return;
  }
  if (target.dataset.aiRedetect) {
    redetectProviders();
    return;
  }
  if (target.dataset.org) {
    organizeModalAction(target.dataset.org);
    return;
  }
  if (target.dataset.obStep) {
    closeSettings(); // 关于 › 再看一遍引导 opens it from 设置
    openOnboarding(Number(target.dataset.obStep));
    return;
  }
  if (target.dataset.obProject) {
    state.obProjectId = target.dataset.obProject;
    state.obProjectDetail = null;
    state.obShadowPreview = null;
    renderOnboarding();
    return;
  }
  if (target.dataset.action === "sync") {
    triggerSync();
    return;
  }
  if (target.dataset.action === "export-wiki") {
    apiPost("/api/wiki/export", {})
      .then((rep) => showToast(`已导出 ${rep.files_written} 个本地可读 Markdown 文件`))
      .catch((err) => showToast(err.message));
    return;
  }

  switch (target.id) {
    case "btn-open-recall":
      openRecallModal();
      break;
    case "recall-close":
      closeRecallModal();
      break;
    case "btn-recall-run":
      runRecall("none");
      break;
    case "btn-recall-shadow":
      runRecall("shadow");
      break;
    case "btn-copy-snippet":
      if (state.recallResult?.copy_snippet) {
        copyText(state.recallResult.copy_snippet, "已复制开工参考锦囊");
        apiPost("/api/recall", {
          query: state.recallQuery,
          strict: state.recallStrict,
          collections: ["local"],
          log_mode: "manual"
        }).catch(() => {});
      }
      break;
    case "btn-open-settings":
      openSettings("ai");
      break;
    case "btn-pick-mascot":
      openSettings("mascot");
      break;
    case "settings-close":
      closeSettings();
      break;
    case "ob-close":
    case "btn-ob-finish":
      closeOnboarding();
      break;
    case "btn-ob-adopt-first": {
      const cid = target.dataset.obCardId;
      state.obAdoptedFirst = true;
      if (cid) {
        handleReview(cid, "confirm").then(() => renderOnboarding());
      } else {
        renderOnboarding();
        showToast("已确认采纳首张记忆卡");
      }
      break;
    }
    case "btn-ob-open-deploy":
      closeOnboarding();
      openDeployModal("claude_md");
      break;
    case "btn-open-deploy-portrait":
      openDeployModal("claude_md");
      break;
    case "btn-organize-tasks":
    case "btn-organize-tasks-empty":
    case "btn-tasks-organize":
    case "btn-ai-organize":
      openOrganizeModal(); // every AI 整理 opens the same window: which AI, what it does, then its progress
      break;
    case "btn-discover-roles":
    case "btn-discover-roles-inline":
    case "btn-tasks-discover-roles":
      triggerDiscoverRolesStream();
      break;
    case "btn-cancel-live-job":
      cancelLiveJob();
      break;
    case "deploy-close":
    case "deploy-close-foot":
      closeModalEl(byId("deploy-modal"));
      break;
    case "btn-deploy-apply":
      applyDeployConfig();
      break;
    case "btn-deploy-revert":
      revertDeployConfig();
      break;
    case "btn-deploy-fallback-global":
      state.deployModal.scope = "global";
      fetchDeployPreview();
      break;
    case "btn-toggle-portrait":
      state.showFullPortrait = !state.showFullPortrait;
      renderMemoryView();
      break;
    case "btn-run-task-review":
      triggerTaskCaseReview(false);
      break;
    case "btn-rerun-task-review":
      triggerTaskCaseReview(true);
      break;
    case "btn-dismiss-rev-err":
      state.taskReviewStream = null;
      renderTasksView();
      break;
    case "btn-copy-ai-pack":
      copyActiveSkillPack();
      break;
    case "btn-install-skill":
      installReviewSkill();
      break;
    case "btn-dl-skill-md":
      downloadReviewSkillMd();
      break;
    case "btn-drawer-copy-id":
      if (state.drawer.session?.session_id) copyText(state.drawer.session.session_id, "已复制完整 Trace ID");
      break;
    case "btn-drawer-export":
      exportTraceJson();
      break;
    case "drawer-close":
      closeDrawerAnimated();
      break;
    case "redact-close":
      closeModalEl(byId("redact-modal"));
      break;
    case "redact-copy":
      copyText(state.redactCopyText, "已复制脱敏后的短提示");
      closeModalEl(byId("redact-modal"));
      break;
    case "btn-win-close":
      if (!postDesktopBridge("hideToMascot")) {
        document.querySelector(".app-shell").hidden = true;
        const dock = byId("web-mascot-dock");
        byId("web-mascot-sprite").innerHTML = (MASCOTS[state.mascot] || MASCOTS.farmer).svg;
        dock.hidden = false;
      }
      break;
    case "btn-win-min":
      postDesktopBridge("minimize");
      break;
    case "btn-win-zoom":
      postDesktopBridge("zoom");
      break;
    case "toast-close":
      byId("toast").hidden = true;
      break;
    case "btn-mobile-menu": {
      const rail = byId("rail");
      const open = rail.classList.toggle("open");
      target.setAttribute("aria-expanded", String(open));
      break;
    }
    case "web-mascot-dock":
      byId("web-mascot-dock").hidden = true;
      document.querySelector(".app-shell").hidden = false;
      break;
  }
});

document.addEventListener("change", (e) => {
  if (e.target.dataset?.aiPick) {
    saveAiProvider(e.target.value);
  } else if (e.target.id === "chk-recall-strict") {
    state.recallStrict = e.target.checked;
  } else if (e.target.id === "chk-ob-shadow") {
    state.obShadowEnabled = e.target.checked;
  } else if (e.target.id === "skill-target-select") {
    state.skillInstallTarget = e.target.value;
    renderTasksView();
  } else if (e.target.id === "deploy-scope-sel") {
    state.deployModal.scope = e.target.value;
    fetchDeployPreview();
  } else if (e.target.id === "deploy-hook-mode-sel") {
    state.deployModal.mode = e.target.value;
    fetchDeployPreview();
  } else if (e.target.id === "deploy-project-sel") {
    state.deployModal.projectDir = e.target.value;
    fetchDeployPreview();
  }
});

// Frameless macOS window drag across topbar and sidebar header chrome
document.addEventListener("mousedown", (e) => {
  if (e.button !== 0) return;
  if (e.target.closest("button, select, input, textarea, a")) return;
  if (e.target.closest(".topbar, [data-window-drag]")) {
    postDesktopBridge("drag");
  }
});

// Overlay-feel scrollbar reveal only during active scrolling (zero persistent tracks at rest)
const scrollRevealTimers = new WeakMap();
document.addEventListener(
  "scroll",
  (e) => {
    const t = e.target;
    if (!(t instanceof HTMLElement)) return;
    t.classList.add("is-scrolling");
    const prev = scrollRevealTimers.get(t);
    if (prev) clearTimeout(prev);
    scrollRevealTimers.set(
      t,
      setTimeout(() => {
        t.classList.remove("is-scrolling");
        scrollRevealTimers.delete(t);
      }, 780)
    );
  },
  { capture: true, passive: true }
);

// Scroll-edge depth on floating translucent topbar (only when content scrolls under)
byId("stage")?.addEventListener(
  "scroll",
  (e) => {
    const t = e.target;
    if (!t || typeof t.scrollTop !== "number") return;
    document.querySelector(".topbar")?.classList.toggle("is-scrolled", t.scrollTop > 4);
  },
  true
);

// Click dimmed modal scrim to dismiss symmetrically
["recall-modal", "deploy-modal", "redact-modal", "onboarding-modal", "settings-modal", "organize-modal"].forEach((id) => {
  byId(id)?.addEventListener("click", (e) => {
    if (e.target !== byId(id)) return;
    if (id === "onboarding-modal") closeOnboarding();
    else if (id === "recall-modal") closeRecallModal();
    else if (id === "organize-modal") closeOrganizeModal();
    else closeModalEl(byId(id));
  });
});

// 1:1 Direct Manipulation Drag-to-Dismiss on Trace Inspector Drawer (Apple WWDC §2–§9)
["drawer-grab-edge", "drawer-drag-head"].forEach((handleId) => {
  const handle = byId(handleId);
  if (!handle) return;

  handle.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    if (e.target.closest("button, a, input, select")) return;
    if (byId("drawer")?.hidden) return;
    // Interrupt any in-flight spring cleanly from live presentation value
    if (drawerMotion.rafId) {
      cancelAnimationFrame(drawerMotion.rafId);
      drawerMotion.rafId = 0;
    }
    drawerMotion.dragging = true;
    drawerMotion.pointerId = e.pointerId;
    drawerMotion.startClientX = e.clientX;
    drawerMotion.startX = drawerMotion.x;
    drawerMotion.samples = [{ x: e.clientX, t: performance.now() }];
    handle.setPointerCapture(e.pointerId);
  });

  handle.addEventListener("pointermove", (e) => {
    if (!drawerMotion.dragging || e.pointerId !== drawerMotion.pointerId) return;
    const dx = e.clientX - drawerMotion.startClientX;
    const rawX = drawerMotion.startX + dx;
    const w = drawerWidthPx();
    // Rubber-band past left boundary (0) instead of hard-stopping
    drawerMotion.x = rawX < 0 ? rubberband(rawX, w * 0.45, 0.42) : rawX;
    const now = performance.now();
    drawerMotion.samples.push({ x: e.clientX, t: now });
    if (drawerMotion.samples.length > 6) drawerMotion.samples.shift();
    applyDrawerPresentation(drawerMotion.x);
  });

  const endDrag = (e) => {
    if (!drawerMotion.dragging || e.pointerId !== drawerMotion.pointerId) return;
    drawerMotion.dragging = false;
    drawerMotion.pointerId = null;
    try { handle.releasePointerCapture(e.pointerId); } catch { /* ignore */ }

    let vx = 0;
    const s = drawerMotion.samples;
    if (s.length >= 2) {
      const dt = (s[s.length - 1].t - s[0].t) / 1000;
      if (dt > 0.004 && dt < 0.28) {
        vx = (s[s.length - 1].x - s[0].x) / dt;
      }
    }
    const w = drawerWidthPx();
    const projectedX = drawerMotion.x + projectMomentum(vx, 0.996);
    if (projectedX > w * 0.28 || vx > 680) {
      closeDrawerAnimated(Math.max(vx, 0));
    } else {
      // Momentum-driven snap-back with subtle spring feel
      runDrawerSpring(0, { velocity: vx, damping: Math.abs(vx) > 260 ? 0.86 : 1.0, response: 0.32 });
    }
  };

  handle.addEventListener("pointerup", endDrag);
  handle.addEventListener("pointercancel", endDrag);
});

byId("drawer-scrim").addEventListener("click", () => {
  closeDrawerAnimated();
});

document.addEventListener("keydown", (e) => {
  const tag = (e.target?.tagName || "").toLowerCase();
  const typing = tag === "input" || tag === "textarea" || tag === "select";

  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    if (byId("recall-modal").hidden) openRecallModal();
    else closeRecallModal();
    return;
  }

  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey) {
    const k = e.key.toLowerCase();
    if (k === "1") { e.preventDefault(); switchView("today"); return; }
    if (k === "2") { e.preventDefault(); switchView("tasks"); return; }
    if (k === "3") { e.preventDefault(); switchView("memory"); return; }
    if (k === "4") { e.preventDefault(); switchView("community"); return; }
    if (k === "r" && !typing) { e.preventDefault(); triggerSync(); return; }
    if (k === ",") { e.preventDefault(); openSettings(); return; }
  }

  if (e.key === "Escape") {
    if (!byId("settings-modal").hidden) closeSettings();
    else if (!byId("organize-modal").hidden) closeOrganizeModal();
    else if (state.view === "today" && state.farm.menu) farmMenu(false);
    else if (state.view === "tasks" && state.board.deck && byId("drawer").hidden) boardCloseDeck();
    else if (!byId("redact-modal").hidden) closeModalEl(byId("redact-modal"));
    else if (!byId("drawer").hidden) closeDrawerAnimated();
    else if (!byId("deploy-modal").hidden) closeModalEl(byId("deploy-modal"));
    else if (!byId("recall-modal").hidden) closeRecallModal();
    else if (!byId("onboarding-modal").hidden) closeOnboarding();
    else if (tag !== "input" && tag !== "textarea") navUp();
    return;
  }

  if (typing) {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && e.target.id === "recall-input") {
      e.preventDefault();
      runRecall("none");
    }
    return;
  }

  // 设置 and the AI 整理 window take no page keys: an arrow would walk the farm, or a letter review memory, behind them.
  if (!byId("settings-modal").hidden || !byId("organize-modal").hidden) return;

  if (e.key === "/") {
    e.preventDefault();
    openRecallModal();
    return;
  }

  // With the 视图 panel open the farm's keys wait (a focused switch in it still takes 空格 / 回车 the usual way).
  if (state.view === "today" && state.farm.menu) return;

  // The farm: ←/→ step through fields, space walks in; with the harvest deck open, ← 翻车 / ↑ 还在做 / → 成了 / ↓ or space 跳过 (written straight away).
  if (
    state.view === "today" &&
    byId("drawer").hidden &&
    byId("onboarding-modal").hidden &&
    byId("recall-modal").hidden &&
    byId("deploy-modal").hidden &&
    byId("redact-modal").hidden &&
    farmKey(e)
  ) {
    e.preventDefault();
    return;
  }

  // 1-keystroke Y/P/N candidate review inside Memory view
  if (
    state.view === "memory" &&
    byId("drawer").hidden &&
    byId("onboarding-modal").hidden &&
    byId("recall-modal").hidden &&
    byId("deploy-modal").hidden
  ) {
    const spotlight = document.querySelector("[data-queue-card]");
    if (!spotlight) return;
    const cardId = spotlight.dataset.queueCard;
    const k = e.key.toLowerCase();
    if (k === "y") {
      e.preventDefault();
      handleReview(cardId, "confirm");
    } else if (k === "n") {
      e.preventDefault();
      handleReview(cardId, "archive");
    } else if (k === "p") {
      e.preventDefault();
      handleReview(cardId, "prove");
    }
  }
});

// ============================================================================
// Interactive Floating Tooltip for Daily Presence Bars, Baseline Tracks & Trajectory Strips
const ovTipEl = byId("ov-tip");
function positionOvTip(el, x, y, yBelow = y) { // over (x, y); under yBelow when there is no room over it
  if (!ovTipEl) return;
  ovTipEl.textContent = el.getAttribute("data-tip") || "";
  ovTipEl.classList.add("on");
  ovTipEl.style.left = "0px"; // measured where nothing squeezes it, or a tip near the right edge wraps early
  const r = ovTipEl.getBoundingClientRect();
  ovTipEl.style.left = `${Math.min(window.innerWidth - r.width - 10, Math.max(10, x + 12))}px`;
  const over = y - r.height - 12;
  ovTipEl.style.top = `${over >= 10 ? over : Math.min(window.innerHeight - r.height - 10, yBelow + 20)}px`; // the top bar's tips go under it
}
document.addEventListener("pointermove", (e) => {
  const el = e.target?.closest?.("[data-tip]");
  if (el) positionOvTip(el, e.clientX, e.clientY);
  else ovTipEl?.classList.remove("on");
});
document.addEventListener("focusin", (e) => {
  const el = e.target?.closest?.("[data-tip]");
  if (el) {
    const r = el.getBoundingClientRect();
    positionOvTip(el, r.left, r.top, r.bottom);
  }
});
document.addEventListener("focusout", () => ovTipEl?.classList.remove("on"));
// A click usually opens something on top (a drawer, a page), so the tip would float over it until the pointer moves.
document.addEventListener("click", () => ovTipEl?.classList.remove("on"));

// Boot
// ============================================================================

async function boot() {
  postDesktopBridge("setMascot", { mascot: state.mascot });
  try {
    await loadAllData();
    loadCatchupBrief({ awayMinutes: 0, force: false }).catch(() => {});
    const seenOb = (() => {
      try {
        return localStorage.getItem(OB_SEEN_KEY) === "1";
      } catch {
        return false;
      }
    })();
    if (!seenOb && (state.overview?.total_sessions === 0 || state.overview?.total_playbooks === 0)) {
      openOnboarding(1);
    }
    // Live overview auto-refresh every 30 minutes
    setInterval(() => {
      if (!state.busy && !state.organizingTasks && !state.discoveringRoles && !state.farm.deck && !state.board.deck) {
        loadAllData({ silent: true }).catch(() => {});
      }
    }, 30 * 60 * 1000);
  } catch (e) {
    showToast("连接本地服务失败：" + e.message);
  } finally {
    // The launch cover goes either way: the window is frameless, so while it is up there is no close or zoom.
    // Removed by timer, not transitionend, which never fires when reduced motion cuts the fade to nothing.
    const cover = byId("boot-splash");
    cover?.classList.add("is-done");
    setTimeout(() => cover?.remove(), 300);
  }
}

boot();
