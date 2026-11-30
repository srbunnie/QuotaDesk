import { orderedVisibleProviders, quotaForecast, refreshIntervalMilliseconds } from "./dock-model.js";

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
let settings = null, leaveTimer = 0, refreshing = false, refreshTimer = 0, scheduledRefreshMs = 0;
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
  let source = id === "antigravity" ? snapshot?.quota : snapshot;
  let windows = [...(source?.windows ?? [])];
  if (id === "antigravity" && settings?.antigravity_group) {
    const selected = windows.filter((item) => item.group === settings.antigravity_group || item.label.startsWith(`${settings.antigravity_group} ·`));
    if (selected.length) windows = selected;
  }
  const isSession = (item) => /5\s*h|5 horas|session/i.test(item.label ?? "");
  const isWeekly = (item) => /week|seman|weekly/i.test(item.label ?? "");
  const windowsByPriority = windows.filter(isSession).slice(0, 1).concat(windows.filter(isWeekly).slice(0, 1));
  if (windowsByPriority.length) return windowsByPriority;
  return windows.slice(0, 1);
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
  row.title = [labels[id], status?.detail ?? quota?.error ?? "", ...windows.map((item) => `${quotaLabel(item)}: ${Math.round(item.used_percent)}% usado${item.amount ? ` · ${item.amount}` : ""}`)].filter(Boolean).join("\n");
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
  const detail = document.createElement("div"); detail.className = "dock-detail";
  detail.textContent = windows.length ? (quota?.stale ? "Última leitura desatualizada" : "Cota local") : (status?.detail ?? quota?.error ?? snapshot?.detail ?? "Sem cota disponível");
  copy.append(detail); row.append(mark, copy);
  const open = () => { void invoke("edge_dock_open_panel").catch(() => {}); };
  row.addEventListener("click", open);
  row.addEventListener("keydown", (event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); open(); } });
  return row;
}

async function setExpanded(expanded) {
  try { await invoke("edge_dock_set_expanded", { expanded }); } catch { /* the dock may be closing */ }
}

dock.addEventListener("pointerenter", () => {
  window.clearTimeout(leaveTimer);
  document.body.classList.add("is-expanded");
  void setExpanded(true);
});
dock.addEventListener("pointerleave", () => {
  window.clearTimeout(leaveTimer);
  leaveTimer = window.setTimeout(() => {
    if (settings?.dock_pinned) return;
    document.body.classList.remove("is-expanded");
    void setExpanded(false);
  }, 300);
});
pin.addEventListener("click", async (event) => {
  event.stopPropagation();
  try {
    settings.dock_pinned = await invoke("edge_dock_set_pinned", { pinned: !settings.dock_pinned });
    document.body.classList.toggle("is-expanded", settings.dock_pinned);
    pin.setAttribute("aria-pressed", String(settings.dock_pinned));
  } catch { /* settings can be changed from the main window concurrently */ }
});

// ---------------------------------------------------------------- minimal ("notch") style

// Logical pixels, after Codenotch's measurements (MIT): a 70 px body moulded into the edge by 38.7 px
// S flares, 20 px inner corners, 44 px rings. A horizontal notch is deeper so the label fits under the ring.
// Keep in step with `notch_size` in lib.rs, which sizes the window before the page draws.
const FLARE = 38.7, CORNER = 20, PAD = 18, SLIM = 10, CARD_W = 246, TAIL_GAP = 10.5, TAIL_LEN = 28.2, TAIL_W = 32.7, GUTTER = 6;
// Colours of the WinForms monitor (Theme.cs / DockForm.QuotaColor): each tool in its own accent, the
// week the same accent lifted 40% towards white, and the usage colours once a quota needs attention.
const ACCENTS = { codex: "rgb(30,146,255)", claude: "rgb(255,108,28)", antigravity: "rgb(66,133,244)", magnific: "rgb(190,76,255)", figma: "rgb(242,87,64)", openrouter: "rgb(150,85,255)" };
const CONSUMPTION = { exhausted: "rgb(240,36,56)", red: "rgb(255,72,110)", amber: "rgb(255,190,70)" };
const STALE = "rgb(152,160,196)";
const notchShape = document.querySelector("#notch-shape");
const shapeFill = notchShape.querySelector(".fill");
const shapeStroke = notchShape.querySelector(".stroke");
const notchState = { wide: false, hover: -1, layoutKey: "", railKey: "", menuOpen: false };
const drag = { down: false, active: false, startX: 0, startY: 0, pending: false };

const edge = () => settings?.dock_edge ?? "right";
const isVertical = () => ["left", "right"].includes(edge());
const pinned = () => Boolean(settings?.dock_pinned);
/** Along-the-edge size of one cell, the gap between cells and the body depth, per orientation. */
const metrics = () => isVertical() ? { cell: 70, gap: 14, thick: 70 } : { cell: 56, gap: 10, thick: 94 };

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
    cx: 28, cy: 28, r: radius, fill: "none", stroke: color, "stroke-width": width, "stroke-linecap": "round",
    "stroke-dasharray": `${(circumference * used / 100).toFixed(2)} ${circumference.toFixed(2)}`,
    transform: "rotate(-90 28 28)", ...extra,
  });
}

/** Headline window as a 5 px arc over a 5 px track; the week as a thin inner ring. 56-unit viewBox. */
function ring(tool) {
  const box = document.createElement("div"); box.className = `notch-ring${tool.stale ? " is-stale" : ""}`;
  const svg = svgElement("svg", { viewBox: "0 0 56 56", "aria-hidden": "true" });
  svg.append(svgElement("circle", { cx: 28, cy: 28, r: 25, fill: "none", stroke: "var(--track)", "stroke-width": 5 }));
  const [headline, week] = tool.windows;
  const percent = (window) => Math.max(0, Math.min(100, Number(window?.used_percent) || 0));
  if (headline && percent(headline) > 0) svg.append(arc(25, percent(headline), usageTone(tool.id, headline, 0, tool.stale), 5));
  else if (!headline && tool.service) svg.append(svgElement("circle", { cx: 28, cy: 28, r: 25, fill: "none", stroke: tool.service.color, "stroke-opacity": .7, "stroke-width": 5 }));
  if (week) {
    svg.append(svgElement("circle", { cx: 28, cy: 28, r: 16, fill: "none", stroke: "var(--track)", "stroke-width": 2.4 }));
    if (percent(week) > 0) svg.append(arc(16, percent(week), usageTone(tool.id, week, 1, tool.stale), 2.4));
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
  const cell = document.createElement("div"); cell.className = "notch-bars";
  for (let i = 0; i < Math.max(1, tool.windows.length); i++) {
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
  // Rebuild only when the picture changes, so hovering never replays the opening animation.
  const key = JSON.stringify([notchState.wide, edge(), tools.map((tool) => [tool.id, tool.stale, tool.service?.text, tool.windows.map((w) => Math.round(Number(w.used_percent) || 0))])]);
  if (key !== notchState.railKey) {
    notchState.railKey = key;
    rail.replaceChildren(...tools.map((tool, index) => {
      if (!notchState.wide) {
        const bars = slimBars(tool);
        bars.style[isVertical() ? "height" : "width"] = `${cell}px`;
        return bars;
      }
      const element = document.createElement("div");
      element.className = "notch-cell";
      element.style.setProperty("--i", String(index));
      element.style[isVertical() ? "height" : "width"] = `${cell}px`;
      element.setAttribute("role", "listitem");
      element.setAttribute("aria-label", `${labels[tool.id]}: ${tool.windows.length ? `${Math.round(tool.windows[0].used_percent)}% usado` : "sem cota"}`);
      element.append(ring(tool), percentText(tool));
      return element;
    }));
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
    const block = document.createElement("div"); block.className = "bubble-window";
    const top = document.createElement("div"); top.className = "bubble-row";
    const label = document.createElement("strong"); label.textContent = quotaLabel(window);
    const renewal = document.createElement("span"); renewal.textContent = info.renewal;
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
    if (info.forecast) {
      const forecast = document.createElement("div"); forecast.className = `bubble-forecast tone-${info.forecast.tone}`;
      forecast.textContent = info.forecast.text; block.append(forecast);
    }
    blocks.push(block);
  });
  bubble.replaceChildren(...blocks);
  bubble.hidden = false;
  return bubble.offsetHeight;
}

/** Window-relative layout: body, flares and card, mirroring Codenotch's right-edge frame onto every edge. */
function geometry(cardHeight) {
  const vertical = isVertical();
  const { cell, gap, thick: openThick } = metrics();
  const thick = notchState.wide ? openThick : SLIM;
  const flare = notchState.wide ? FLARE : 0;
  const count = Math.max(1, tools.length);
  const length = PAD * 2 + cell * count + gap * (count - 1);
  const hasCard = cardHeight > 0;
  const cardAlong = vertical ? cardHeight : CARD_W;
  const cardCross = vertical ? CARD_W : cardHeight;
  const along = Math.max(length + flare * 2, hasCard ? cardAlong + GUTTER * 2 : 0);
  const cross = thick + (hasCard ? TAIL_GAP + TAIL_LEN + cardCross : 0);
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

/** Codenotch's contour: from the screen edge a quarter-circle flare, then the body with rounded inner corners. */
function drawShape(layout) {
  const { thick: W, length: H, flare: F, vertical, start, cross } = layout;
  const R = Math.min(notchState.wide ? CORNER : SLIM / 2, W / 2, H / 2);
  const open = `M${W} 0 A${F} ${F} 0 0 1 ${W - F} ${F} H${R} Q0 ${F} 0 ${F + R} V${F + H - R} Q0 ${F + H} ${R} ${F + H} H${W - F} A${F} ${F} 0 0 1 ${W} ${H + 2 * F}`;
  const transform = { right: "matrix(1 0 0 1 0 0)", left: `matrix(-1 0 0 1 ${W} 0)`, top: `matrix(0 -1 1 0 0 ${W})`, bottom: "matrix(0 1 1 0 0 0)" }[edge()];
  const width = vertical ? W : H + 2 * F, height = vertical ? H + 2 * F : W;
  notchShape.setAttribute("viewBox", `0 0 ${width} ${height}`);
  const x = { right: cross - W, left: 0, bottom: start - F, top: start - F }[edge()];
  const y = { right: start - F, left: start - F, bottom: cross - W, top: 0 }[edge()];
  place(notchShape, { x, y, w: width, h: height });
  for (const path of [shapeFill, shapeStroke]) path.setAttribute("transform", transform);
  shapeFill.setAttribute("d", `${open} Z`);
  shapeStroke.setAttribute("d", open);
}

/** Codenotch's curved wedge: shoulders tangent to the card, tip stopping 10.5 px short of the body. */
const TAIL_PATHS = {
  right: "M0 0C0 8.18 16.36 12.43 28.2 16.36C16.36 20.29 0 24.54 0 32.72Z",
  left: "M28.2 0C28.2 8.18 11.84 12.43 0 16.36C11.84 20.29 28.2 24.54 28.2 32.72Z",
  bottom: "M0 0C8.18 0 12.43 16.36 16.36 28.2C20.29 16.36 24.54 0 32.72 0Z",
  top: "M0 28.2C8.18 28.2 12.43 11.84 16.36 0C20.29 11.84 24.54 28.2 32.72 28.2Z",
};

function applyGeometry(layout, cardHeight) {
  const { thick, cross, start, body, cell, gap, vertical, along } = layout;
  drawShape(layout);
  // The cells sit inside the body, PAD clear of each end along the edge.
  place(rail, vertical ? { x: body.x, y: body.y + PAD, w: body.w, h: body.h - PAD * 2 }
    : { x: body.x + PAD, y: body.y, w: body.w - PAD * 2, h: body.h });
  if (!(cardHeight > 0)) return;
  // The tail points at the hovered ring's centre (on a side edge the ring leads its cell).
  const center = start + PAD + (cell + gap) * notchState.hover + (vertical ? 22 : cell / 2);
  let x, y;
  if (vertical) {
    y = Math.min(Math.max(center - cardHeight / 2, GUTTER), along - cardHeight - GUTTER);
    x = edge() === "right" ? cross - thick - TAIL_GAP - TAIL_LEN - CARD_W : thick + TAIL_GAP + TAIL_LEN;
  } else {
    x = Math.min(Math.max(center - CARD_W / 2, GUTTER), along - CARD_W - GUTTER);
    y = edge() === "bottom" ? cross - thick - TAIL_GAP - TAIL_LEN - cardHeight : thick + TAIL_GAP + TAIL_LEN;
  }
  Object.assign(bubble.style, { left: `${x}px`, top: `${y}px` });
  tail.hidden = false;
  tail.style.clipPath = `path("${TAIL_PATHS[edge()]}")`;
  const tailRect = {
    right: { x: cross - thick - TAIL_GAP - TAIL_LEN, y: center - TAIL_W / 2, w: TAIL_LEN, h: TAIL_W },
    left: { x: thick + TAIL_GAP, y: center - TAIL_W / 2, w: TAIL_LEN, h: TAIL_W },
    bottom: { x: center - TAIL_W / 2, y: cross - thick - TAIL_GAP - TAIL_LEN, w: TAIL_W, h: TAIL_LEN },
    top: { x: center - TAIL_W / 2, y: thick + TAIL_GAP, w: TAIL_W, h: TAIL_LEN },
  }[edge()];
  place(tail, tailRect);
}

let layoutRequest = Promise.resolve();
async function renderNotch() {
  document.body.classList.toggle("is-open", notchState.wide);
  document.body.classList.toggle("vertical", isVertical());
  renderRail();
  const cardHeight = renderBubble();
  const layout = geometry(cardHeight);
  const key = `${edge()}:${Math.round(layout.cross)}x${Math.round(layout.along)}`;
  // Resize first, then lay out, so nothing is drawn outside the window for a frame.
  if (key !== notchState.layoutKey) {
    notchState.layoutKey = key;
    layoutRequest = layoutRequest.then(() => invoke("edge_dock_set_layout", { cross: layout.cross, along: layout.along })).catch(() => {});
    await layoutRequest;
  }
  applyGeometry(layout, cardHeight);
}

let openingTimer = 0;
function setNotch(wide, hover) {
  if (wide === notchState.wide && hover === notchState.hover) return;
  if (wide && !notchState.wide) {
    // Cells fade in one after another only as the notch unfolds, never on a hover change.
    document.body.classList.add("is-opening");
    window.clearTimeout(openingTimer);
    openingTimer = window.setTimeout(() => document.body.classList.remove("is-opening"), 600);
  }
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
  window.clearTimeout(leaveTimer);
  if (onNotch(event.target)) { setNotch(true, notchState.wide ? cellIndexAt(event.clientX, event.clientY) : -1); return; }
  if (event.target.closest?.(".notch-bubble, .notch-tail")) return;
  // Transparent margin around the card: close the card, and fold away unless pinned.
  setNotch(pinned(), -1);
}

notch.addEventListener("pointermove", evaluatePointer);
notch.addEventListener("pointerleave", () => {
  if (drag.active || notchState.menuOpen) return;
  window.clearTimeout(leaveTimer);
  leaveTimer = window.setTimeout(() => setNotch(pinned(), -1), 250);
});

notch.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || !onNotch(event.target)) return;
  drag.down = true; drag.active = false; drag.startX = event.screenX; drag.startY = event.screenY;
  notch.setPointerCapture(event.pointerId);
});
notch.addEventListener("pointermove", (event) => {
  if (!drag.down) return;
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
  if (!drag.active) { void invoke("edge_dock_open_panel").catch(() => {}); return; }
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
