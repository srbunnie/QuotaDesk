import { filterVisibleWindows, formatResetCredits, orderedVisibleProviders, quotaForecast, quotaWindowKind, refreshIntervalMilliseconds } from "./dock-model.js";

const invoke = (name, args = {}) => window.__TAURI__.core.invoke(name, args);
const dock = document.querySelector("#dock");
const items = document.querySelector("#dock-items");
const pin = document.querySelector("#dock-pin");
const notch = document.querySelector("#notch");
const rail = document.querySelector("#notch-rail");
const bubble = document.querySelector("#notch-bubble");
const tail = document.querySelector("#notch-tail");
const labels = { codex: "ChatGPT Codex", claude: "Claude Code", antigravity: "Antigravity", magnific: "Magnific", figma: "Figma Agent", openrouter: "OpenRouter" };
// Same accents as the main panel cards, so a tool keeps its colour everywhere.
const colors = { codex: "#249eff", claude: "#ff6b16", antigravity: "#8772ff", magnific: "#d345f5", figma: "#55b9ff", openrouter: "#55b9ff" };
const stateText = { working: "Em uso", idle: "Disponível", waiting: "Aguardando", unknown: "Sem dados" };
let settings = null, refreshing = false, refreshTimer = 0, scheduledRefreshMs = 0;
let tools = [];

function scheduleRefresh(seconds) {
  const intervalMs = refreshIntervalMilliseconds(seconds);
  if (intervalMs === scheduledRefreshMs) return;
  scheduledRefreshMs = intervalMs;
  window.clearInterval(refreshTimer);
  refreshTimer = window.setInterval(() => void refresh(), intervalMs);
}

function quotaLabel(window) {
  const label = String(window.label ?? "Limite");
  if (/5\s*h|5 horas|session/i.test(label)) return "5 horas";
  if (/week|seman|weekly/i.test(label)) return "Semanal";
  return label;
}

function relevantWindows(id, snapshot) {
  const source = id === "antigravity" ? snapshot?.quota : snapshot;
  const windows = filterVisibleWindows(source?.windows ?? [], id, settings);
  const priority = { five_hour: 0, weekly: 1, credits: 2, api_cost: 3, other: 4 };
  return [...windows]
    .sort((left, right) => (priority[quotaWindowKind(left.label, left)] ?? 4) - (priority[quotaWindowKind(right.label, right)] ?? 4))
    .slice(0, 2);
}

async function readProvider(id) {
  try {
    if (id === "codex") return await invoke("codex_quota", { force: false });
    if (id === "claude") return await invoke("claude_quota", { force: false });
    if (id === "antigravity") return await invoke("antigravity_quota", { force: false });
    if (id === "magnific" || id === "openrouter") return await invoke("mcp_quota", { providerId: id });
    if (id === "figma") return await invoke("refresh_figma_health");
  } catch (error) {
    return { windows: [], error: String(error), activity_state: "unknown" };
  }
  return { windows: [], error: "Fonte não disponível", activity_state: "unknown" };
}

// ---------------------------------------------------------------- classic (expanded) style

function makeItem(tool) {
  const { id, quota, windows, state, status, snapshot } = tool;
  const row = document.createElement("div");
  row.className = `dock-item state-${state ?? "unknown"}`;
  row.style.setProperty("--accent", colors[id] ?? "#8693a8");
  row.setAttribute("role", "button");
  row.tabIndex = 0;
  const resetInfo = formatResetCredits(quota?.resets);
  row.title = [labels[id], status?.detail ?? quota?.error ?? "", ...windows.map((item) => `${quotaLabel(item)}: ${Math.round(item.used_percent)}% usado${item.amount ? ` · ${item.amount}` : ""}`), resetInfo ? `${resetInfo.countLabel}${resetInfo.expiryShort ? ` · ${resetInfo.expiryShort}` : ""}` : ""].filter(Boolean).join("\n");
  const mark = document.createElement("span"); mark.className = "dock-mark";
  const copy = document.createElement("div"); copy.className = "dock-copy";
  const title = document.createElement("div"); title.className = "dock-title";
  const provider = document.createElement("span"); provider.textContent = labels[id] ?? id;
  const stateBadge = document.createElement("span"); stateBadge.className = "dock-value";
  stateBadge.textContent = windows.length ? `${Math.round(windows[0].used_percent)}%` : (stateText[state] ?? "—");
  title.append(provider, stateBadge); copy.append(title);
  for (const window of windows) {
    const used = Math.max(0, Math.min(100, Number(window.used_percent) || 0));
    const line = document.createElement("div"); line.className = "dock-limit";
    const label = document.createElement("div"); label.className = "dock-title dock-limit-title";
    const name = document.createElement("span"); name.textContent = quotaLabel(window);
    const value = document.createElement("span"); value.className = "dock-value";
    value.textContent = `${Math.round(used)}% usado${window.amount ? ` · ${window.amount}` : ""}`;
    label.append(name, value);
    const track = document.createElement("div"); track.className = "dock-track";
    const fill = document.createElement("div"); fill.className = "dock-fill"; fill.style.setProperty("--used", `${used}%`);
    track.append(fill); line.append(label, track); copy.append(line);
  }
  if (resetInfo) {
    const resetsEl = document.createElement("div");
    resetsEl.className = `dock-resets${resetInfo.available > 0 ? "" : " is-empty"}`;
    resetsEl.textContent = `${resetInfo.available > 0 ? `↻ ${resetInfo.countLabel}` : resetInfo.countLabel}${resetInfo.expiryShort ? ` · ${resetInfo.expiryShort}` : ""}`;
    copy.append(resetsEl);
  }
  const detail = document.createElement("div"); detail.className = "dock-detail";
  detail.textContent = windows.length ? (quota?.stale ? "Última leitura desatualizada" : "Cota local") : (status?.detail ?? quota?.error ?? snapshot?.detail ?? "Sem cota disponível");
  copy.append(detail); row.append(mark, copy);
  const open = () => { if (classicDrag.moved) return; void invoke("edge_dock_open_panel").catch(() => {}); };
  row.addEventListener("click", open);
  row.addEventListener("keydown", (event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); open(); } });
  return row;
}

const classicDrag = { down: false, active: false, moved: false, startX: 0, startY: 0, pending: false };
dock.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || event.target.closest("#dock-pin")) return;
  classicDrag.down = true; classicDrag.active = false; classicDrag.moved = false;
  classicDrag.startX = event.screenX; classicDrag.startY = event.screenY;
  dock.setPointerCapture(event.pointerId);
});
dock.addEventListener("pointermove", (event) => {
  if (!classicDrag.down) return;
  if (!classicDrag.active && Math.hypot(event.screenX - classicDrag.startX, event.screenY - classicDrag.startY) > 6) {
    classicDrag.active = true; classicDrag.moved = true;
    document.body.classList.add("is-dragging");
    void invoke("edge_dock_drag_start").catch(() => {});
  }
  if (classicDrag.active && !classicDrag.pending) {
    classicDrag.pending = true;
    window.requestAnimationFrame(() => { classicDrag.pending = false; void invoke("edge_dock_drag_move").catch(() => {}); });
  }
});
dock.addEventListener("pointerup", async (event) => {
  if (!classicDrag.down) return;
  classicDrag.down = false;
  dock.releasePointerCapture?.(event.pointerId);
  if (!classicDrag.active) return;
  classicDrag.active = false;
  document.body.classList.remove("is-dragging");
  try { settings = await invoke("edge_dock_drag_end"); } catch { /* keep previous placement */ }
  window.setTimeout(() => { classicDrag.moved = false; }, 50);
  void refresh();
});

async function setExpanded(expanded) {
  try { await invoke("edge_dock_set_expanded", { expanded }); } catch { /* the dock may be closing */ }
}

dock.addEventListener("pointerenter", () => {
  document.body.classList.add("is-expanded");
  void setExpanded(true);
});
dock.addEventListener("pointerleave", () => {
  if (settings?.dock_pinned) return;
  document.body.classList.remove("is-expanded");
  void setExpanded(false);
});
pin.addEventListener("click", async (event) => {
  event.stopPropagation();
  try {
    settings.dock_pinned = await invoke("edge_dock_set_pinned", { pinned: !settings.dock_pinned });
    document.body.classList.toggle("is-expanded", settings.dock_pinned);
    pin.setAttribute("aria-pressed", String(settings.dock_pinned));
  } catch { /* settings can be changed from the main window concurrently */ }
});

// ---------------------------------------------------------------- minimal ("notch") style, matching WinForms NotchForm.cs

const EAR = 14, CORNER = 24, PAD = 12, SLIM = 10, THICK = 72, CELL = 78, CARD_W = 300, TAIL = 10, TAIL_HALF = 9, GUTTER = 6;
// Colours of the WinForms monitor (Theme.cs / DockForm.QuotaColor): each tool in its own accent, the
// week the same accent lifted 40% towards white, and the usage colours once a quota needs attention.
const ACCENTS = { codex: "rgb(30,146,255)", claude: "rgb(255,108,28)", antigravity: "rgb(66,133,244)", magnific: "rgb(190,76,255)", figma: "rgb(242,87,64)", openrouter: "rgb(150,85,255)" };
const CONSUMPTION = { exhausted: "rgb(240,36,56)", red: "rgb(255,72,110)", amber: "rgb(255,190,70)" };
const STALE = "rgb(152,160,196)";
const notchShape = document.querySelector("#notch-shape");
const shapeFill = notchShape.querySelector(".fill");
const shapeStroke = notchShape.querySelector(".stroke");
const notchState = { wide: false, hover: -1, depletionFirst: false, layoutKey: "", railKey: "", menuOpen: false };
const drag = { down: false, active: false, startX: 0, startY: 0, pending: false };

const edge = () => settings?.dock_edge ?? "right";
const isVertical = () => ["left", "right"].includes(edge());
const pinned = () => Boolean(settings?.dock_pinned);
/** Uniform NotchForm.cs cell geometry (72x78 per cell on vertical edges, 78x72 on horizontal edges). */
const metrics = () => ({ cell: CELL, gap: 0, thick: THICK });

/** WinForms QuotaColor: grey when stale, amber from 70%, red from 90%, otherwise the tool's accent (lighter for the week). */
function usageTone(id, window, index, stale) {
  if (stale) return STALE;
  const used = Math.round(Number(window?.used_percent) || 0);
  if (used >= 100) return CONSUMPTION.exhausted;
  if (used >= 90) return CONSUMPTION.red;
  if (used >= 70) return CONSUMPTION.amber;
  const accent = ACCENTS[id] ?? "rgb(85,185,255)";
  return index === 1 ? `color-mix(in srgb, ${accent} 60%, white)` : accent;
}

function svgElement(name, attributes) {
  const element = document.createElementNS("http://www.w3.org/2000/svg", name);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  return element;
}

/** The tool's own colour logo on a small white tile, as the WinForms monitor draws it. */
function glyph(id) {
  const tile = document.createElement("span"); tile.className = "notch-glyph";
  const image = document.createElement("img"); image.src = `assets/logos/${id}.png`; image.alt = "";
  image.addEventListener("error", () => { tile.style.visibility = "hidden"; });
  tile.append(image);
  return tile;
}

function arc(radius, used, color, width, extra = {}) {
  const circumference = 2 * Math.PI * radius;
  return svgElement("circle", {
    cx: 21, cy: 21, r: radius, fill: "none", stroke: color, "stroke-width": width, "stroke-linecap": "round",
    "stroke-dasharray": `${(circumference * used / 100).toFixed(2)} ${circumference.toFixed(2)}`,
    transform: "rotate(-90 21 21)", ...extra,
  });
}

/** Headline window as a 3.8 px arc over a 42 px ring; the week as an inner 3 px ring. */
function ring(tool) {
  const box = document.createElement("div"); box.className = `notch-ring${tool.stale ? " is-stale" : ""}`;
  const svg = svgElement("svg", { viewBox: "0 0 42 42", "aria-hidden": "true" });
  svg.append(svgElement("circle", { cx: 21, cy: 21, r: 18.5, fill: "none", stroke: "var(--track)", "stroke-width": 3.8 }));
  const [headline, week] = tool.windows;
  const percent = (window) => Math.max(0, Math.min(100, Number(window?.used_percent) || 0));
  if (headline && percent(headline) > 0) svg.append(arc(18.5, percent(headline), usageTone(tool.id, headline, 0, tool.stale), 3.8));
  else if (!headline && tool.service) svg.append(svgElement("circle", { cx: 21, cy: 21, r: 18.5, fill: "none", stroke: tool.service.color, "stroke-opacity": .7, "stroke-width": 3.8 }));
  if (week) {
    svg.append(svgElement("circle", { cx: 21, cy: 21, r: 12.5, fill: "none", stroke: "var(--track-inner)", "stroke-width": 3 }));
    if (percent(week) > 0) svg.append(arc(12.5, percent(week), usageTone(tool.id, week, 1, tool.stale), 3));
  }
  box.append(svg, glyph(tool.id));
  return box;
}

function percentText(tool) {
  const label = document.createElement("span"); label.className = "notch-percent";
  if (tool.windows.length) {
    label.textContent = `${Math.round(Number(tool.windows[0].used_percent) || 0)}%`;
    if (tool.stale) label.classList.add("is-stale");
  } else if (tool.service) {
    label.textContent = tool.service.text; label.style.color = tool.service.color;
  } else {
    label.textContent = "--"; label.classList.add("is-muted");
  }
  return label;
}

function slimBars(tool) {
  const count = Math.max(1, tool.windows.length);
  const cell = document.createElement("div");
  cell.className = `notch-bars${count === 1 ? " is-single" : ""}`;
  for (let i = 0; i < count; i++) {
    const window = tool.windows[i];
    const bar = document.createElement("span"); bar.className = "notch-bar";
    const fill = document.createElement("i");
    fill.style.setProperty("--used", `${Math.max(0, Math.min(100, Number(window?.used_percent) || 0))}%`);
    fill.style.setProperty("--fill", usageTone(tool.id, window, i, tool.stale));
    bar.append(fill); cell.append(bar);
  }
  return cell;
}

function renderRail() {
  const { cell, gap } = metrics();
  rail.style.gap = `${gap}px`;
  // Key excludes notchState.wide so slim bars and open ring cells stay mounted without DOM/SVG rebuild on hover.
  const key = JSON.stringify([edge(), tools.map((tool) => [tool.id, tool.stale, tool.service?.text, tool.windows.map((w) => Math.round(Number(w.used_percent) || 0))])]);
  if (key !== notchState.railKey) {
    notchState.railKey = key;
    const slimGroup = document.createElement("div");
    slimGroup.className = "notch-rail-slim";
    slimGroup.style.gap = `${gap}px`;
    const cellsGroup = document.createElement("div");
    cellsGroup.className = "notch-rail-cells";
    cellsGroup.style.gap = `${gap}px`;
    const axis = isVertical() ? "height" : "width";
    for (const tool of tools) {
      const bars = slimBars(tool);
      bars.style[axis] = `${cell}px`;
      slimGroup.append(bars);

      const element = document.createElement("div");
      element.className = "notch-cell";
      element.style[axis] = `${cell}px`;
      element.style.setProperty("--accent", ACCENTS[tool.id] ?? "rgb(85,185,255)");
      element.setAttribute("role", "listitem");
      element.setAttribute("aria-label", `${labels[tool.id]}: ${tool.windows.length ? `${Math.round(tool.windows[0].used_percent)}% usado` : "sem cota"}`);
      element.append(ring(tool), percentText(tool));
      cellsGroup.append(element);
    }
    rail.replaceChildren(slimGroup, cellsGroup);
  }
  rail.querySelectorAll(".notch-cell").forEach((element, index) => element.classList.toggle("is-hover", index === notchState.hover));
}

function renderBubble() {
  const tool = tools[notchState.hover];
  if (!notchState.wide || !tool || drag.active) { bubble.hidden = true; tail.hidden = true; bubble.replaceChildren(); return 0; }
  const head = document.createElement("div"); head.className = "bubble-head";
  const name = document.createElement("strong"); name.textContent = labels[tool.id] ?? tool.id;
  head.append(glyph(tool.id), name);
  if (tool.stale) { const stale = document.createElement("small"); stale.textContent = "desatualizado"; head.append(stale); }
  const blocks = [head];
  if (!tool.windows.length) {
    const empty = document.createElement("div"); empty.className = "bubble-empty";
    empty.textContent = tool.service ? `Serviço: ${tool.service.label}` : (tool.quota?.error ?? "Cotas indisponíveis");
    blocks.push(empty);
  }
  const now = Date.now() / 1000;
  tool.windows.forEach((window, index) => {
    const used = Math.max(0, Math.min(100, Math.round(Number(window.used_percent) || 0)));
    const info = quotaForecast(window, now, tool.stale);
    const kind = quotaWindowKind(window.label, window);
    const isCredit = kind === "credits" || kind === "api_cost" || window.amount != null;
    const swap = notchState.depletionFirst && !isCredit && Boolean(info.forecast?.text);
    const topRight = swap ? info.forecast.text : info.renewal;
    const bottomText = swap ? info.renewal : info.forecast?.text;
    const bottomTone = swap ? "muted" : info.forecast?.tone;
    const block = document.createElement("div"); block.className = "bubble-window";
    const top = document.createElement("div"); top.className = "bubble-row";
    const label = document.createElement("strong"); label.textContent = quotaLabel(window);
    const renewal = document.createElement("span"); renewal.textContent = topRight;
    top.append(label, renewal);
    const track = document.createElement("div"); track.className = "bubble-track";
    const fill = document.createElement("i");
    fill.style.setProperty("--used", `${used}%`); fill.style.setProperty("--fill", usageTone(tool.id, window, index, tool.stale));
    track.append(fill);
    const middle = document.createElement("div"); middle.className = "bubble-row";
    const usage = document.createElement("span"); usage.textContent = `${used}% usado${window.amount ? ` · ${window.amount}` : ""}`;
    middle.append(usage);
    if (info.pace) { const pace = document.createElement("span"); pace.className = `pace-${info.pace.tone}`; pace.textContent = info.pace.text; middle.append(pace); }
    block.append(top, track, middle);
    if (bottomText) {
      const forecast = document.createElement("div"); forecast.className = `bubble-forecast tone-${bottomTone ?? "muted"}`;
      forecast.textContent = bottomText; block.append(forecast);
    }
    blocks.push(block);
  });
  const bubbleResetInfo = formatResetCredits(tool.quota?.resets, now);
  if (bubbleResetInfo) {
    const resetRow = document.createElement("div");
    resetRow.className = `bubble-resets${bubbleResetInfo.available > 0 ? "" : " is-empty"}`;
    const left = document.createElement("span");
    left.textContent = bubbleResetInfo.available > 0 ? `↻ ${bubbleResetInfo.countLabel}` : bubbleResetInfo.countLabel;
    const right = document.createElement("span");
    right.textContent = bubbleResetInfo.expiryShort;
    resetRow.append(left, right);
    resetRow.title = bubbleResetInfo.tooltip;
    blocks.push(resetRow);
  }
  bubble.replaceChildren(...blocks);
  bubble.hidden = false;
  return bubble.offsetHeight;
}

/** Window-relative layout matching WinForms NotchForm.ComputeGeometry. */
function geometry(cardHeight) {
  const vertical = isVertical();
  const { cell, gap, thick: openThick } = metrics();
  const thick = notchState.wide ? openThick : SLIM;
  const flare = notchState.wide ? EAR : 0;
  const count = Math.max(1, tools.length);
  const length = PAD * 2 + cell * count + gap * (count - 1);
  const hasCard = cardHeight > 0;
  const cardAlong = vertical ? cardHeight : CARD_W;
  const cardCross = vertical ? CARD_W : cardHeight;
  const along = Math.max(length + flare * 2, hasCard ? cardAlong + GUTTER * 2 : 0);
  const cross = thick + (hasCard ? TAIL + cardCross : 0);
  const start = (along - length) / 2;
  const body = {
    right: { x: cross - thick, y: start, w: thick, h: length },
    left: { x: 0, y: start, w: thick, h: length },
    bottom: { x: start, y: cross - thick, w: length, h: thick },
    top: { x: start, y: 0, w: length, h: thick },
  }[edge()];
  return { vertical, thick, flare, length, along, cross, start, body, cell, gap };
}

function place(element, rect) {
  Object.assign(element.style, { left: `${rect.x}px`, top: `${rect.y}px`, width: `${rect.w}px`, height: `${rect.h}px` });
}

/** NotchForm.RailPath: rounded inner corners (r<=24) and small concave ears (14 px) at the screen edge. */
function drawShape(layout) {
  const { thick: W, length: H, flare: E, vertical, start, cross } = layout;
  const R = Math.min(notchState.wide ? CORNER : SLIM / 2, W / 2, H / 2);
  const ear = Math.min(E, W);
  const body = `M${W} ${E} H${R} A${R} ${R} 0 0 0 0 ${E + R} V${E + H - R} A${R} ${R} 0 0 0 ${R} ${E + H} H${W} Z`;
  const ears = ear > 0
    ? ` M${W} ${E - ear} V${E} H${W - ear} A${ear} ${ear} 0 0 0 ${W} ${E - ear} Z`
      + ` M${W} ${E + H + ear} V${E + H} H${W - ear} A${ear} ${ear} 0 0 1 ${W} ${E + H + ear} Z`
    : "";
  const transform = { right: "matrix(1 0 0 1 0 0)", left: `matrix(-1 0 0 1 ${W} 0)`, top: `matrix(0 -1 1 0 0 ${W})`, bottom: "matrix(0 1 1 0 0 0)" }[edge()];
  const width = vertical ? W : H + 2 * E, height = vertical ? H + 2 * E : W;
  notchShape.setAttribute("viewBox", `0 0 ${width} ${height}`);
  const x = { right: cross - W, left: 0, bottom: start - E, top: start - E }[edge()];
  const y = { right: start - E, left: start - E, bottom: cross - W, top: 0 }[edge()];
  place(notchShape, { x, y, w: width, h: height });
  shapeFill.setAttribute("transform", transform);
  shapeStroke.setAttribute("transform", transform);
  const outline = ear > 0
    ? `M${W} ${E - ear} A${ear} ${ear} 0 0 1 ${W - ear} ${E} H${R} A${R} ${R} 0 0 0 0 ${E + R} V${E + H - R} A${R} ${R} 0 0 0 ${R} ${E + H} H${W - ear} A${ear} ${ear} 0 0 1 ${W} ${E + H + ear}`
    : `M${W} 0 H${R} A${R} ${R} 0 0 0 0 ${R} V${H - R} A${R} ${R} 0 0 0 ${R} ${H} H${W}`;
  shapeFill.setAttribute("d", body + ears);
  shapeStroke.setAttribute("d", outline);
}

function applyGeometry(layout, cardHeight) {
  const { thick, cross, start, body, cell, gap, vertical, along } = layout;
  drawShape(layout);
  // The cells sit inside the body, PAD clear of each end along the edge.
  place(rail, vertical ? { x: body.x, y: body.y + PAD, w: body.w, h: body.h - PAD * 2 }
    : { x: body.x + PAD, y: body.y, w: body.w - PAD * 2, h: body.h });
  if (!(cardHeight > 0)) return;
  const center = start + PAD + (cell + gap) * notchState.hover + cell / 2;
  let x, y, tailRect, clip;
  if (vertical) {
    y = Math.min(Math.max(center - cardHeight / 2, GUTTER), along - cardHeight - GUTTER);
    const tip = Math.min(Math.max(center, y + 24), y + cardHeight - 24);
    if (edge() === "right") {
      x = cross - thick - TAIL - CARD_W;
      tailRect = { x: x + CARD_W - 1, y: tip - TAIL_HALF, w: TAIL + 1, h: TAIL_HALF * 2 };
      clip = `polygon(0 0, 100% 50%, 0 100%)`;
    } else {
      x = thick + TAIL;
      tailRect = { x: thick, y: tip - TAIL_HALF, w: TAIL + 1, h: TAIL_HALF * 2 };
      clip = `polygon(100% 0, 0 50%, 100% 100%)`;
    }
  } else {
    x = Math.min(Math.max(center - CARD_W / 2, GUTTER), along - CARD_W - GUTTER);
    const tip = Math.min(Math.max(center, x + 24), x + CARD_W - 24);
    if (edge() === "bottom") {
      y = cross - thick - TAIL - cardHeight;
      tailRect = { x: tip - TAIL_HALF, y: y + cardHeight - 1, w: TAIL_HALF * 2, h: TAIL + 1 };
      clip = `polygon(0 0, 50% 100%, 100% 0)`;
    } else {
      y = thick + TAIL;
      tailRect = { x: tip - TAIL_HALF, y: thick, w: TAIL_HALF * 2, h: TAIL + 1 };
      clip = `polygon(0 100%, 50% 0, 100% 100%)`;
    }
  }
  Object.assign(bubble.style, { left: `${x}px`, top: `${y}px` });
  tail.hidden = false;
  tail.style.clipPath = clip;
  place(tail, tailRect);
}

let layoutRequest = Promise.resolve();
async function renderNotch() {
  const opening = notchState.wide;
  document.body.classList.toggle("is-open", opening);
  document.body.classList.toggle("vertical", isVertical());
  renderRail();
  const cardHeight = renderBubble();
  const layout = geometry(cardHeight);
  const key = `${edge()}:${Math.round(layout.cross)}x${Math.round(layout.along)}`;
  if (!opening) {
    // Closing: shrink visuals immediately, then resize window without blocking hover responsiveness.
    applyGeometry(layout, cardHeight);
    if (key !== notchState.layoutKey) {
      notchState.layoutKey = key;
      layoutRequest = layoutRequest.then(() => invoke("edge_dock_set_layout", { cross: layout.cross, along: layout.along })).catch(() => {});
    }
    return;
  }
  // Opening/growing: resize first when bounds changed so nothing is clipped outside the window.
  if (key !== notchState.layoutKey) {
    notchState.layoutKey = key;
    layoutRequest = layoutRequest.then(() => invoke("edge_dock_set_layout", { cross: layout.cross, along: layout.along })).catch(() => {});
    await layoutRequest;
  }
  applyGeometry(layout, cardHeight);
}

function setNotch(wide, hover) {
  if (wide === notchState.wide && hover === notchState.hover) return;
  notchState.wide = wide; notchState.hover = hover;
  void renderNotch();
}

function cellIndexAt(clientX, clientY) {
  const { cell, gap } = metrics();
  const box = rail.getBoundingClientRect();
  const along = isVertical() ? clientY - box.top : clientX - box.left;
  return Math.max(0, Math.min(tools.length - 1, Math.floor((along + gap / 2) / (cell + gap))));
}

const onNotch = (target) => target.closest?.(".notch-rail, #notch-shape");

function evaluatePointer(event) {
  if (drag.active) return;
  if (onNotch(event.target)) {
    setNotch(true, cellIndexAt(event.clientX, event.clientY));
    return;
  }
  if (event.target.closest?.(".notch-bubble, .notch-tail")) return;
  // Transparent margin outside rail/bubble: fold away immediately unless pinned.
  setNotch(pinned(), -1);
}

notch.addEventListener("pointerenter", evaluatePointer);
notch.addEventListener("pointermove", evaluatePointer);
notch.addEventListener("pointerleave", () => {
  if (drag.active || notchState.menuOpen) return;
  setNotch(pinned(), -1);
});

notch.addEventListener("pointerdown", (event) => {
  if (event.button !== 0) return;
  if (!onNotch(event.target) && !event.target.closest?.(".notch-bubble")) return;
  drag.down = true; drag.active = false; drag.startX = event.screenX; drag.startY = event.screenY;
  drag.onBubble = Boolean(event.target.closest?.(".notch-bubble"));
  notch.setPointerCapture(event.pointerId);
});
notch.addEventListener("pointermove", (event) => {
  if (!drag.down || drag.onBubble) return;
  if (!drag.active && Math.hypot(event.screenX - drag.startX, event.screenY - drag.startY) > 6) {
    drag.active = true;
    document.body.classList.add("is-dragging");
    notchState.hover = -1; void renderNotch();
    void invoke("edge_dock_drag_start").catch(() => {});
  }
  if (drag.active && !drag.pending) {
    drag.pending = true;
    window.requestAnimationFrame(() => { drag.pending = false; void invoke("edge_dock_drag_move").catch(() => {}); });
  }
});
notch.addEventListener("pointerup", async (event) => {
  if (!drag.down) return;
  drag.down = false;
  notch.releasePointerCapture?.(event.pointerId);
  if (!drag.active) {
    if (drag.onBubble && event.target.closest?.(".notch-bubble")) {
      notchState.depletionFirst = !notchState.depletionFirst;
      void renderNotch();
    } else {
      void invoke("edge_dock_open_panel").catch(() => {});
    }
    return;
  }
  drag.active = false;
  document.body.classList.remove("is-dragging");
  try { settings = await invoke("edge_dock_drag_end"); } catch { /* keep the previous placement */ }
  notchState.layoutKey = ""; notchState.railKey = "";
  void renderNotch();
});

document.addEventListener("contextmenu", async (event) => {
  event.preventDefault();
  notchState.menuOpen = true;
  try { await invoke("edge_dock_context_menu"); } catch { /* menu unavailable */ }
  finally { notchState.menuOpen = false; }
  // The menu may have changed pin, style or placement; read them again even if no event arrives.
  window.setTimeout(() => void refresh(), 150);
});

// ---------------------------------------------------------------- data

function serviceBadge(snapshot) {
  if (!snapshot?.service_state) return null;
  const map = { operational: ["OK", "rgb(46,230,196)"], maintenance: ["MANUT", "rgb(255,190,70)"], unknown: ["--", "#6f7a8c"] };
  const [text, color] = map[snapshot.service_state] ?? ["FALHA", "#ff5c5c"];
  return { text, color, label: snapshot.label ?? text };
}

async function refresh() {
  if (refreshing) return;
  refreshing = true;
  try {
    settings = await invoke("window_preferences");
    scheduleRefresh(settings.refresh_interval_seconds);
    const notchStyle = (settings.dock_style ?? "notch") === "notch";
    document.body.classList.toggle("style-notch", notchStyle);
    document.body.classList.toggle("style-classic", !notchStyle);
    document.body.classList.remove("edge-left", "edge-right", "edge-top", "edge-bottom");
    document.body.classList.add(`edge-${settings.dock_edge ?? "right"}`);
    if (!notchStyle) {
      document.body.classList.toggle("is-expanded", Boolean(settings.dock_pinned));
      pin.setAttribute("aria-pressed", String(Boolean(settings.dock_pinned)));
      pin.title = settings.dock_pinned ? "Permitir que a barra recolha" : "Manter barra aberta";
    }
    const shown = orderedVisibleProviders(settings, Object.keys(labels));
    const [providerState, ...snapshots] = shown.length ? await Promise.all([
      invoke("provider_statuses", { force: false }),
      ...shown.map((id) => readProvider(id))
    ]) : [{ providers: [] }];
    const byId = new Map(providerState.providers.map((item) => [item.id, item]));
    tools = shown.map((id, index) => {
      const snapshot = snapshots[index];
      const quota = id === "antigravity" ? snapshot?.quota : snapshot;
      return {
        id, snapshot, quota, status: byId.get(id),
        windows: relevantWindows(id, snapshot),
        state: id === "antigravity" ? snapshot?.activity_state : byId.get(id)?.state,
        stale: Boolean(quota?.stale),
        service: id === "figma" ? serviceBadge(snapshot) : null,
      };
    });
    if (notchStyle) {
      if (pinned() && !notchState.wide) notchState.wide = true;
      notchState.layoutKey = ""; notchState.railKey = "";
      await renderNotch();
    } else {
      items.replaceChildren(...tools.map(makeItem));
    }
  } catch {
    items.replaceChildren();
  } finally { refreshing = false; }
}

void window.__TAURI__.event.listen("quotadesk:dock-refresh", () => {
  notchState.wide = false; notchState.hover = -1;
  void refresh();
}).catch(() => {});

scheduleRefresh(15);
await refresh();
