import { createLoftAnimation } from "./loft-animation.js";
import { filterVisibleWindows, formatResetCredits, quotaForecast, quotaWindowKind, windowDurationSeconds } from "./dock-model.js";
import { dropsFor, hash, isLively, lightning, mix, rgb, skyState } from "./sky-model.js";
import { buildMonitorModel, buildQuotaRows, createAnswerOrder, formatTemperature, historySamplePage, isSettingsPageVisible, isUsableOffice, menuNavigationIndex, parseCoordinates, quotaReadingState, recordValidReading, transitionPanelState } from "./monitor-model.js";
import {
  computeCardBodyRect,
  computeCardTypography,
  computeTuringLayout,
  normalizeTuringPageSeconds,
  normalizeTuringPerPage,
  normalizeTuringTextScale,
  resolveTuringProviders,
  sliceTuringPage,
  turingPageCount,
} from "./turing-model.js";
import { readingAge, trayTooltip, wholePercent } from "./tray-model.js";
import {
  accountReading,
  accountRowState,
  buildOnboardingItems,
  editorFieldState,
  friendlyBillingLabel,
  normalizeLocalToolsDetection,
  onboardingNextAction,
  onboardingPrimaryLabel,
  sanitizeUserError,
} from "./onboarding-model.js";
import { buildAgentAccessView, codexLinkPrompt, formatAgentMcpConfig } from "./agent-access-model.js";

const $ = (selector) => document.querySelector(selector);
// Before the first await: events and a restored form may need it while the page still loads.
const settingsDialog = $("#settings-dialog");
let activeSettingsTab = "conexoes";
const uiDemoMode = await window.__TAURI__.core.invoke("ui_demo_mode").catch(() => false);
if (uiDemoMode) $("#demo-label").hidden = false;
let traySettingsRequested = false, settingsHandlerReady = false;
let panelVisible = !document.hidden, panelChanges = 0, providerUiReady = false, refreshRequestedWhileLoading = false;
let agentAccess = null, agentAccessFailed = false, agentAccessBusy = false;
let agentAccessRead = 0, agentAccessReading = false, agentAccessAgain = false;
const agentReadingUntil = { all: 0, codex: 0 };
let notifyPending = true, notifyRenewals = true, soundOnAttention = false;
let attentionAudioContext = null;
let refreshIntervalSeconds = 15, providerPollTimers = [], nextPollDeadline = 0, refreshRingTimer = null;
let loftAnimationReady = false, loftAnimation = null;
let sceneMode = "loft", backgroundMode = "dynamic", animatePersonas = true, animateMonitors = true;
let weatherEnabled = false, weatherCity = null, weatherSnapshot = null, weatherTimer = null, monitorFrame = 0, weatherUnit = "c";
let weatherGeneration = 0, weatherBusy = false;
// The weather clock: only while the panel is visible and it is raining, drizzling, snowing or storming.
let weatherTick = 0, weatherAnimation = null;
// The Windows setting also stops the drawn scene, which CSS does not reach.
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
reducedMotion.addEventListener("change", () => { if (panelVisible) startLoftAnimation(); render(); });
let pendingSessions = [];
// Per-tool card choices from the "⋯" menu (saved in the profile): detail level and hidden quota windows.
let cardDensity = {}, hiddenWindows = {};
let showFiveHour = true, showWeekly = true, creditDisplayMode = "both";
const dismissedPendingKeys = new Set();
void window.__TAURI__.event.listen("quotadesk:open-settings", () => {
  if (settingsHandlerReady) void openSettings();
  else traySettingsRequested = true;
}).catch(() => {});
function setPanelVisible(visible) {
  panelVisible = visible;
  panelChanges += 1;
  syncRefreshRingTimer();
  if (!visible) {
    stopLoftAnimation();
    ensureWeatherAnimation();
    return;
  }
  startLoftAnimation();
  if (providerUiReady) refreshAllProviders();
  else refreshRequestedWhileLoading = true;
  refreshAgentAccess();
}
void window.__TAURI__.event.listen("quotadesk:panel-hidden", () => setPanelVisible(false)).catch(() => {});
void window.__TAURI__.event.listen("quotadesk:panel-shown", () => setPanelVisible(true)).catch(() => {});
// The app keeps reading while the panel is hidden; without this the tray icon would freeze.
void window.__TAURI__.event.listen("quotadesk:background-reading", (event) => {
  applyBackgroundReading(event.payload);
  refreshAgentAccess();
}).catch(() => {});
// The app reloads this page when it stops answering, so answer before the slow images load. In return
// it says whether the panel is open: WebView2 reports a window that started hidden as visible.
async function answerPanelCheck() {
  const before = panelChanges;
  const visible = await window.__TAURI__.core.invoke("panel_alive").catch(() => null);
  if (typeof visible === "boolean" && visible !== panelVisible && before === panelChanges) setPanelVisible(visible);
}
void window.__TAURI__.event.listen("quotadesk:panel-check", () => void answerPanelCheck()).catch(() => {});
void answerPanelCheck();
window.addEventListener("focus", startLoftAnimation);
const canvas = $("#loft"), ctx = canvas.getContext("2d", { alpha: false });
const turingCanvas = $("#turing-frame"), turingCtx = turingCanvas.getContext("2d");
const landscapeCanvas = document.createElement("canvas");
landscapeCanvas.width = 480; landscapeCanvas.height = 320;
const landscapeCtx = landscapeCanvas.getContext("2d");
const order = ["codex", "claude", "magnific", "antigravity", "figma", "openrouter"];
let providerOrder = [...order], visibleProviders = [...order];
const labels = { codex: "ChatGPT Codex", claude: "Claude Code", antigravity: "Antigravity", magnific: "Magnific", figma: "Figma Agent", openrouter: "OpenRouter" };
// A missing or damaged scene file must not take the readings down with it: only the cards are shown then.
const office = await Promise.all([
  fetch("assets/office/manifest.json").then((r) => r.json()),
  loadImage("assets/office/voxel-loft.png"),
]).catch(() => null);
const manifest = isUsableOffice(office?.[0]) ? office[0] : { height: 224, floorY: 206, providers: order.map((_, index) => ({ room: [index * 363, 363] })) };
const plate = isUsableOffice(office?.[0]) ? office[1] : null, sprites = new Map(), logos = new Map();
const RETRO_POSES = ["type-a", "type-b", "blink", "look", "wait", "coffee", "sip", "sleep", "stretch", "nosig-a", "nosig-b", "chair"];
const loadInto = (images, key, src) => loadImage(src).then((image) => images.set(key, image)).catch(() => {});
await Promise.all(order.flatMap((id) => [
  loadInto(logos, id, `assets/logos/${id}.png`),
  ...RETRO_POSES.map((pose) => loadInto(sprites, `${id}:${pose}`, `assets/providers/${id}/poses/${pose}.png`)),
]));
// The "Retrô" look (WinForms ClassicOffice): optional, the Loft still draws when the plate is missing.
const retroPlate = await loadImage("assets/office/voxel-office.png").catch(() => null);
let page = 0, frame = 0, turingPage = 0, turingFrame = 0, turingEnabled = false, turingSimulatorOpen = false, turingFrameInFlight = false, turingPushQueued = false, turingRetryAfter = 0, lastTuringFrameKey = null;
function turingActive() { return turingEnabled || turingSimulatorOpen; }
void window.__TAURI__.event.listen("quotadesk:turing-sim-opened", () => {
  if (!turingSimulatorOpen) {
    turingSimulatorOpen = true;
    scheduleTuringPaging();
  }
  lastTuringFrameKey = null;
  void pushTuringFrame();
}).catch(() => {});
void window.__TAURI__.event.listen("quotadesk:turing-sim-ready", () => {
  if (!turingSimulatorOpen) {
    turingSimulatorOpen = true;
    scheduleTuringPaging();
  }
  lastTuringFrameKey = null;
  void pushTuringFrame();
}).catch(() => {});
void window.__TAURI__.event.listen("quotadesk:turing-sim-closed", () => {
  turingSimulatorOpen = false;
  scheduleTuringPaging();
}).catch(() => {});
void window.__TAURI__.event.listen("quotadesk:turing-sim-step", (event) => {
  const pages = turingPagesCount();
  const delta = Number(event.payload) || 0;
  if (pages > 1) {
    turingPage = (turingPage + delta + pages) % pages;
    lastTuringFrameKey = null;
    void pushTuringFrame();
  }
}).catch(() => {});
loftAnimation = createLoftAnimation({
  isReady: () => loftAnimationReady,
  isVisible: () => panelVisible,
  hasFocus: () => true,
  onFrame: () => {
    if (animatePersonas) frame++;
    if (animateMonitors) monitorFrame++;
    if (isLively(currentSky().kind)) weatherTick++;
    render();
  },
  schedule: (callback, intervalMs) => window.setInterval(callback, intervalMs),
  cancel: (timer) => window.clearInterval(timer),
  intervalMs: 125,
});
let positionLocked = false, turingLandscape = false;
let turingShowPersonas = true, turingProvidersPerPage = 3, turingShowHeader = true, turingTextScale = "normal", turingPageSeconds = 8, turingVisibleProviders = [];
let turingPageTimer = null, turingAnimationTimer = null;
let showHeader = true, uiScale = 1, borderGlow = "normal", textFont = "roboto", titleFont = "exo2";
const TEXT_FONTS = { roboto: '"Roboto", "Segoe UI", sans-serif', jetbrains: '"JetBrains Mono", Consolas, monospace', system: '"Segoe UI", system-ui, sans-serif' };
const TITLE_FONTS = { exo2: '"Exo 2", sans-serif', roboto: '"Roboto", "Segoe UI", sans-serif', jetbrains: '"JetBrains Mono", Consolas, monospace' };
let providerStates = new Map();
let categoryMembers = {};
let antigravityGroup = null, lastManualGroupStep = 0;
let lastPersistedAntigravityGroup, preferencesLoaded = false;
function loadImage(src) { return new Promise((resolve, reject) => { const image = new Image(); image.onload = () => resolve(image); image.onerror = reject; image.src = src; }); }
function updatePanelClock() {
  const now = new Date();
  const weekday = new Intl.DateTimeFormat("pt-BR", { weekday: "short" }).format(now).replace(".", "").toUpperCase();
  const date = new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "2-digit" }).format(now);
  $("#panel-date").textContent = weekday + ", " + date;
  $("#panel-time").textContent = new Intl.DateTimeFormat("pt-BR", { hour: "2-digit", minute: "2-digit", hour12: false }).format(now);
}
updatePanelClock();
setInterval(updatePanelClock, 15000);
// ClassicOffice.cs, in plate pixels: the two windows (sky behind the glass) and the three desks in card order.
const RETRO = {
  width: 1494, height: 381,
  windows: [[389, 27, 238, 188], [1010, 26, 216, 189]],
  mugs: [[345, 250], [891, 252], [1381, 255]],
  stations: [
    { screen: [256, 171, 93, 71], anchor: [74, 366], head: [150, 122] },
    { screen: [799, 172, 111, 71], anchor: [610, 366], head: [665, 132] },
    { screen: [1259, 173, 121, 70], anchor: [1094, 368], head: [1140, 133] },
  ],
};
// Where each persona's chair wheel sits inside its pose canvas (ProviderModuleCatalog anchorX).
const RETRO_ANCHOR_X = { codex: 42, claude: 46, antigravity: 32, magnific: 27, figma: 65, openrouter: 24 };
const LOFT_CANVAS_HEIGHT = canvas.height;
const AMBIENT_PROVIDERS = new Set(["magnific", "figma", "openrouter"]);

function quotaPauseKind(id) {
  const quota = shownQuota(id);
  const now = Date.now() / 1000;
  for (const w of quota?.windows ?? []) {
    if (Number.isFinite(w.resets_at) && w.resets_at <= now) continue;
    if ((Number(w.used_percent) || 0) < 100) continue;
    const kind = quotaWindowKind(w.label, w);
    if (kind === "weekly") return "weekly";
    if (kind === "five_hour") return "five_hour";
  }
  return null;
}

/** SharedOfficeScene.PoseFor: fluid 125 ms pose loop with blinking, glancing, sipping, stretching, sleeping and quota breaks. */
function personaPose(id, state, slot, activeFrame = frame) {
  const pause = quotaPauseKind(id);
  if (!animatePersonas) return pause === "weekly" ? "chair" : pause === "five_hour" ? "coffee" : ({ working: "type-a", waiting: "wait", idle: "coffee" }[state] ?? "nosig-a");
  const tick = activeFrame + slot * 17;
  if (pause === "weekly") return "chair";
  if (pause === "five_hour") return tick % 120 < 90 ? (tick % 37 < 7 ? "sip" : "coffee") : "stretch";
  const ambient = AMBIENT_PROVIDERS.has(id) && (state === "idle" || state === "working");
  if (ambient) {
    const t = tick % 200;
    return t < 6 ? "blink" : t < 90 ? "look" : t < 96 ? "blink" : t < 150 ? (tick % 29 < 6 ? "sip" : "coffee") : t < 162 ? "stretch" : "look";
  }
  if (state === "working") return tick % 170 < 8 ? "look" : tick % 31 < 3 ? "blink" : Math.floor(tick / 4) % 2 === 0 ? "type-a" : "type-b";
  if (state === "waiting") return tick % 79 < 5 ? "blink" : "wait";
  if (state === "idle") return tick % 220 < 160 ? (tick % 37 < 7 ? "sip" : "coffee") : tick % 220 < 173 ? "stretch" : "sleep";
  return Math.floor(tick / 11) % 2 === 0 ? "nosig-a" : "nosig-b";
}

function drawSleepZzz(target, x, y, tick, size = 2.6) {
  const count = Math.floor(tick / 6) % 4;
  const glyph = ["####", "..#.", ".#..", "####"];
  for (let i = 0; i < count; i++) {
    const cell = size + i * size * 0.35;
    const ox = x + i * size * 4.5;
    const oy = y - i * size * 5.5;
    for (let row = 0; row < 4; row++) {
      for (let col = 0; col < 4; col++) {
        if (glyph[row][col] !== "#") continue;
        target.fillStyle = "rgba(10,12,24,0.6)";
        target.fillRect(ox + col * cell + cell * 0.35, oy + row * cell + cell * 0.35, cell, cell);
        target.fillStyle = "#e2ecff";
        target.fillRect(ox + col * cell, oy + row * cell, cell, cell);
      }
    }
  }
}

function drawThinkingBubble(target, x, y, tick, accent, scale = 1) {
  const s = scale;
  target.fillStyle = "#0c0d16";
  target.fillRect(x + 2 * s, y, 32 * s, 18 * s);
  target.fillRect(x, y + 2 * s, 36 * s, 14 * s);
  target.fillStyle = "#f2f4fa";
  target.fillRect(x + 2 * s, y + 2 * s, 32 * s, 14 * s);
  target.fillStyle = "#0c0d16";
  target.fillRect(x + s, y + 19 * s, 6 * s, 5 * s);
  target.fillStyle = "#f2f4fa";
  target.fillRect(x + 2.5 * s, y + 20.5 * s, 3 * s, 2 * s);
  const activeDot = Math.floor(tick / 3) % 3;
  for (let dot = 0; dot < 3; dot++) {
    target.fillStyle = dot === activeDot ? accent : "#787e92";
    target.fillRect(x + (6.5 + dot * 8.5) * s, y + 7 * s, 5 * s, 5 * s);
  }
}

function drawNoSignalOverlay(target, x, y, tick) {
  target.fillStyle = "#0c0d16";
  target.fillRect(x + 3, y, 58, 44);
  target.fillRect(x, y + 3, 64, 38);
  target.fillStyle = "#f2f4fa";
  target.fillRect(x + 3, y + 3, 58, 38);
  target.fillStyle = "#0c0d16";
  target.fillRect(x + 52, y + 46, 9, 8);
  target.fillStyle = "#f2f4fa";
  target.fillRect(x + 54, y + 44, 5, 8);
  const icon = [".#######.", "#.......#", "..#####..", ".#.....#.", "...###...", "....#...."];
  target.fillStyle = Math.floor(tick / 5) % 2 === 0 ? "#969cb0" : "#c4c8d6";
  for (let row = 0; row < icon.length; row++) {
    for (let col = 0; col < icon[row].length; col++) {
      if (icon[row][col] === "#") target.fillRect(x + 14 + col * 4, y + 10 + row * 4, 4, 4);
    }
  }
  if (Math.floor(tick / 5) % 2 === 0) {
    target.fillStyle = "#e83c46";
    for (let step = 0; step < 7; step++) target.fillRect(x + 16 + step * 5, y + 32 - step * 4, 6, 5);
  }
}

function drawMugSteam(target, mx, my, tick) {
  for (let puff = 0; puff < 3; puff++) {
    const phase = (tick + puff * 5) % 15;
    const alpha = Math.max(0, 0.47 * (1 - phase / 15));
    target.fillStyle = `rgba(236,240,250,${alpha.toFixed(2)})`;
    target.fillRect(mx - 2 + Math.sin((phase + puff * 3) / 2.5) * 3, my - 6 - phase * 1.6, 4, 4);
  }
}

function drawServerLeds(target, tick, busy) {
  const rate = busy ? 2 : 7;
  for (let row = 0; row < 5; row++) {
    if (hash(Math.floor(tick / rate) * 13 + row * 5) % 4 === 0) {
      target.fillStyle = "#0e1422";
      target.fillRect(486, 185 + row * 24, 10, 9);
    }
  }
}

function renderRetro(selected) {
  if (canvas.width !== RETRO.width) canvas.width = RETRO.width;
  if (canvas.height !== RETRO.height) canvas.height = RETRO.height;
  ctx.fillStyle = "#080a12"; ctx.fillRect(0, 0, RETRO.width, RETRO.height);
  for (const [x, y, w, h] of RETRO.windows) {
    ctx.save(); ctx.translate(x, y); ctx.beginPath(); ctx.rect(0, 0, w, h); ctx.clip();
    drawSceneSky(ctx, w, h, weatherTick);
    ctx.restore();
  }
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(retroPlate, 0, 0, RETRO.width, RETRO.height);
  const anyWorking = selected.some((id) => (providerStates.get(id) ?? "unknown") === "working");
  drawServerLeds(ctx, frame, anyWorking);
  drawSleepZzz(ctx, 598, 286, frame + 9, 3);
  RETRO.mugs.forEach(([mx, my], i) => drawMugSteam(ctx, mx, my, frame + i * 5));
  selected.forEach((id, slot) => {
    const station = RETRO.stations[slot];
    const state = providerStates.get(id) ?? "unknown";
    const [sx, sy, sw, sh] = station.screen;
    paintMonitorScreen(ctx, sx, sy, sw, sh, id, state, monitorFrame + slot * 5, providerFreshness.get(id) ?? "live");
    const pose = personaPose(id, state, slot);
    const sprite = sprites.get(`${id}:${pose}`) || sprites.get(`${id}:type-a`);
    if (sprite) ctx.drawImage(sprite, station.anchor[0] - (RETRO_ANCHOR_X[id] ?? 32), station.anchor[1] - sprite.height);
    if (pose === "sleep") drawSleepZzz(ctx, station.head[0] + 48, station.head[1] + 6, frame + slot * 7, 4);
    else if (pose === "wait") drawThinkingBubble(ctx, station.head[0] + 46, station.head[1] - 22, frame + slot * 2, providerAccent[id] ?? "#55b9ff", 1.5);
    else if (pose.startsWith("nosig")) drawNoSignalOverlay(ctx, station.head[0] - 78, station.head[1] - 14, frame + slot * 3);
  });
  flashScene(ctx, RETRO.width, RETRO.height);
}

function render() {
 const model = buildMonitorModel(order.map((id) => ({
   id,
   label: labels[id],
   ...(id === "magnific" ? { category: "criativos", categoryLabel: "Criativos" } : {}),
 })), {
   provider_order: providerOrder,
   visible_providers: visibleProviders,
   category_members: categoryMembers,
   page: page + 1,
   sliding: true,
 }, 3);
 page = model.page - 1;
 const visibleOrder = model.visibleProviders.map((provider) => provider.selectedMember.id);
 const pageCount = model.pageCount;
 const selected = model.selected.map((provider) => provider.selectedMember.id);
 $("#providers").dataset.count = String(selected.length);
 for (const [id, item] of providerCards) item.card.hidden = !selected.includes(id);
 model.selected.forEach((slot) => {
   const member = slot.selectedMember;
   const item = providerCards.get(member.id);
   if (!item) return;
   item.card.hidden = false;
   item.card.dataset.provider = member.id;
   item.card.dataset.density = cardDensity[member.id] ?? "full";
   item.card.dataset.category = slot.category ?? "";
   item.card.style.setProperty("--provider-accent", providerAccent[member.id] ?? providerAccent.fallback);
   item.icon.src = `assets/logos/${member.id}.png`;
   item.icon.alt = "";
   item.name.textContent = slot.category ? slot.label : member.label;
   item.name.title = item.name.textContent;
   item.pill.textContent = slot.category ? member.label.toUpperCase() : statusPill(providerStates.get(member.id));
   item.pill.title = item.pill.textContent;
   item.card.title = item.detail.title;
   item.cycle.hidden = !slot.category || slot.members.length < 2;
   if (!item.cycle.hidden) item.cycleLabel.textContent = `${slot.members.findIndex((entry) => entry.id === member.id) + 1}/${slot.members.length}`;
 });
 const retro = Boolean(sceneMode === "retro" && retroPlate && selected.length === 3);
 if (document.body.classList.contains("is-retro") !== retro) {
   document.body.classList.toggle("is-retro", retro);
   // Cards switch between the Loft rows and the retro body with the scene.
   for (const item of providerCards.values()) if (item.lastQuota) renderQuota(item, item.lastQuota);
 }
 if (retro) renderRetro(selected);
 const roomWidth = manifest.providers[1].room[1];
 if (!retro && canvas.height !== LOFT_CANVAS_HEIGHT) canvas.height = LOFT_CANVAS_HEIGHT;
 if (!retro && canvas.width !== roomWidth * selected.length) canvas.width = roomWidth * selected.length;
 if (!retro) ctx.clearRect(0, 0, canvas.width, canvas.height);
 if (!retro) drawSceneSky(ctx, canvas.width, canvas.height, weatherTick);
 ctx.imageSmoothingEnabled = false;
 if (!retro) selected.forEach((id, slot) => {
   const room = manifest.providers.find((entry) => entry.id === id);
   if (!room) return;
   const sourceX = room.room[0], destX = slot * roomWidth;
   ctx.drawImage(plate, sourceX * 2, 0, roomWidth * 2, manifest.height * 2, destX, 0, roomWidth, manifest.height);
   const index = order.indexOf(id);
   const state = providerStates.get(id) ?? "unknown";
   if (room.screen) paintMonitorScreen(ctx, destX + room.screen[0] - sourceX, room.screen[1], room.screen[2], room.screen[3], id, state, monitorFrame + index * 5, providerFreshness.get(id) ?? "live");
   const pose = personaPose(id, state, index);
   const sprite = sprites.get(id + ":" + pose) || sprites.get(id + ":type-a");
   if (sprite) {
     const w = sprite.width * room.spriteScale, h = sprite.height * room.spriteScale;
     const x = destX + room.seat - sourceX;
     ctx.drawImage(sprite, x - w / 2, manifest.floorY - h, w, h);
   }
   if (room.head) {
     const hx = destX + room.head[0] - sourceX, hy = room.head[1];
     if (pose === "sleep") drawSleepZzz(ctx, hx + 24, hy + 10, frame + index * 7, 2.6);
     else if (pose === "wait") drawThinkingBubble(ctx, hx + 26, hy - 8, frame + index * 2, providerAccent[id] ?? "#55b9ff", 1);
   }
 });
 if (!retro) flashScene(ctx, canvas.width, canvas.height);
 ensureWeatherAnimation();
 const first = selected.length ? page + 1 : 0;
 const last = Math.min(visibleOrder.length, page + selected.length);
 $("#room-range").textContent = "Salas " + first + "–" + last + " de " + visibleOrder.length;
 const hasNav = pageCount > 1;
 $("#previous").hidden = !hasNav;
 $("#next").hidden = !hasNav;
 $("#previous").disabled = page === 0;
 $("#next").disabled = page >= pageCount - 1;
 syncTrayIcon();
}
/** Current sky from the clock, the saved place's sun times and the live weather (WinForms SkyService.Compute). */
function currentSky() {
  const now = new Date(), minutes = now.getHours() * 60 + now.getMinutes();
  const toMinutes = (value) => { const match = value?.match(/T(\d{2}):(\d{2})/); return match ? Number(match[1]) * 60 + Number(match[2]) : null; };
  const live = weatherEnabled || uiDemoMode ? weatherSnapshot : null;
  return skyState({
    minutes,
    sunrise: toMinutes(live?.sunrise) ?? 360,
    sunset: toMinutes(live?.sunset) ?? 1080,
    code: live ? live.weather_code : null,
    cloudCover: live ? live.cloud_cover : null,
    alwaysNight: backgroundMode === "night",
  });
}

const CLOUD_SHAPE = ["...####....", ".########..", "###########", ".#########."];

/**
 * The sky behind the windows, after WinForms SharedOfficeScene.PaintSky: gradient, stars, sun or moon, voxel
 * clouds by real cloud cover, and the live weather (drizzle, rain, storm with lightning, snow, fog).
 * `tick` drives the motion; the weather clock advances it several times a second while it rains or snows.
 */
function drawSceneSky(target, width, height, tick) {
  const sky = currentSky();
  // Canvas pixels per on-screen pixel: the retro plate is drawn at 1494 px and shown at about 850, so
  // streaks and flakes are sized for the screen, not the canvas, or they vanish when scaled down.
  const k = Math.max(1, target.canvas.width / (target.canvas.clientWidth || target.canvas.width));
  const gradient = target.createLinearGradient(0, 0, 0, height);
  gradient.addColorStop(0, rgb(sky.top)); gradient.addColorStop(1, rgb(sky.bottom));
  target.fillStyle = gradient; target.fillRect(0, 0, width, height);
  const clear = 1 - Math.min(1, Math.max(0, sky.cloud / 100));
  if (sky.night > .35) {
    const alpha = Math.min(1, (sky.night - .35) / .5) * (.2 + .8 * clear);
    for (let i = 0; i < Math.max(12, width / 7); i++) {
      const twinkle = (i + Math.floor(tick / 9)) % 5 === 0 ? .35 : 1;
      target.fillStyle = `rgba(235,240,255,${(alpha * twinkle).toFixed(3)})`;
      const size = (i % 4 === 0 ? 2 : 1) * k;
      target.fillRect(hash(i * 7 + 3) % width, hash(i * 13 + 1) % Math.max(1, Math.floor(height * .6)), size, size);
    }
  }
  if (sky.night > .5) {
    // Square voxel moon, as in WinForms; dimmed behind clouds.
    const alpha = Math.min(1, (sky.night - .3) / .4) * (.35 + .65 * clear), size = Math.max(6, height * .07);
    target.fillStyle = `rgba(254,252,214,${alpha.toFixed(3)})`; target.fillRect(width * .78, height * .16, size, size);
  } else if (sky.sunT > -.03 && sky.sunT < 1.03) {
    const t = Math.min(.999, Math.max(0, sky.sunT)), size = Math.max(7, height * .08);
    const cx = width * (.08 + t * .84), cy = height * .62 - Math.sin(Math.PI * t) * height * .45;
    const strength = sky.cloud > 85 ? .35 : 1, warm = t < .08 || t > .92;
    target.fillStyle = warm ? `rgba(255,170,90,${strength})` : `rgba(255,236,150,${strength})`;
    target.fillRect(cx - size / 2, cy - size / 2, size, size);
  }
  // Voxel clouds: count and colour follow the real cover; wet weather turns them grey.
  const wet = ["drizzle", "rain", "storm"].includes(sky.kind);
  const base = wet || sky.kind === "cloudy" ? mix([150, 156, 170], [40, 44, 58], sky.night) : mix([242, 245, 252], [62, 68, 92], sky.night);
  const cloudColor = mix(base, sky.bottom, .18);
  const count = sky.kind === "clear" && sky.cloud < 8 ? 0 : sky.cloud < 15 ? 3 : sky.cloud < 40 ? 7 : sky.cloud < 70 ? 11 : 16;
  if (sky.cloud >= 80) for (let band = 0; band < 3; band++) { target.fillStyle = rgb(cloudColor, (200 - band * 55) / 255); target.fillRect(0, band * 4, width, 4); }
  const cell = Math.max(2, height / 75), span = width + 80;
  target.fillStyle = rgb(cloudColor, .92);
  for (let i = 0; i < Math.ceil(count * width / 900); i++) {
    const x = ((hash(i * 29 + 3) % span) + tick * (.18 + (i % 4) * .05) * (span / 900)) % span - 40;
    const y = 3 + hash(i * 7 + 3) % Math.max(1, Math.floor(height * .3));
    CLOUD_SHAPE.forEach((row, r) => [...row].forEach((dot, c) => { if (dot === "#") target.fillRect(x + c * cell, y + r * cell, cell, cell); }));
  }
  // Falling weather, in screen-space streaks so it reads at any canvas size.
  const drops = Math.round(dropsFor(sky.kind) * Math.max(1, width / k / 110));
  if (drops) {
    target.strokeStyle = `rgba(190,212,245,${sky.kind === "drizzle" ? .5 : .72})`;
    target.lineWidth = 1.2 * k;
    const fall = 7 * k;
    for (let i = 0; i < drops; i++) {
      const y = (hash(i * 7) % height + tick * fall) % height;
      const x = ((hash(i * 13 + 5) % width) - y / 3 + width) % width;
      target.beginPath(); target.moveTo(x, y); target.lineTo(x - fall * .27, y + fall); target.stroke();
    }
  }
  if (sky.kind === "snow") {
    target.fillStyle = "rgba(245,248,255,.9)";
    for (let i = 0; i < Math.round(16 * Math.max(1, width / k / 110)); i++) {
      const y = (hash(i * 5) % height + tick * k) % height;
      const x = ((hash(i * 11) % width) + Math.sin((tick + i * 9) / 6) * 3 * k + width) % width;
      target.fillRect(x, y, 2 * k, 2 * k);
    }
  }
  if (sky.kind === "fog") { target.fillStyle = rgb(mix([190, 196, 206], [60, 64, 80], sky.night), .43); target.fillRect(0, 0, width, height); }
  if (sky.kind === "storm" && lightning(tick)) {
    target.fillStyle = "rgba(235,240,255,.5)"; target.fillRect(0, 0, width, height);
    let bx = 10 + hash(tick) % Math.max(1, width - 20);
    target.fillStyle = "#fff";
    for (let step = 0; step < 10; step++) { bx += (hash(tick + step) % 3 - 1) * 2.5 * k; target.fillRect(bx, step * height / 14, 2 * k, height / 14); }
  }
}

function ensureWeatherAnimation() {
  const drivenByLoft = sceneMode !== "cards" && (animatePersonas || animateMonitors) && loftAnimationReady;
  const wanted = !reducedMotion.matches && (panelVisible && sceneMode !== "cards" && isLively(currentSky().kind) && !drivenByLoft);
  if (wanted && weatherAnimation === null) weatherAnimation = setInterval(() => { weatherTick++; render(); }, 125);
  else if (!wanted && weatherAnimation !== null) { clearInterval(weatherAnimation); weatherAnimation = null; }
}

/** A storm's lightning lights the whole room for a moment, not just the glass. */
function flashScene(target, width, height) {
  if (currentSky().kind === "storm" && lightning(weatherTick)) {
    target.fillStyle = "rgba(220,228,255,.11)"; target.fillRect(0, 0, width, height);
  }
}
const SCREEN_TEXT_ACCENT = {
  codex: "#9cdcfe",
  claude: "#ffd0a8",
  antigravity: "#a8c7fa",
  magnific: "#f2a7ff",
  figma: "#ffb3a7",
  openrouter: "#d2b4ff",
  fallback: "#a8c7fa",
};

const MONITOR_GLYPHS = {
  S: [" ####", "#    ", "#    ", " ### ", "    #", "    #", "#### "],
  E: ["#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#####"],
  M: ["#   #", "## ##", "# # #", "# # #", "#   #", "#   #", "#   #"],
  I: [" ### ", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", " ### "],
  N: ["#   #", "##  #", "# # #", "#  ##", "#   #", "#   #", "#   #"],
  A: [" ### ", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
  L: ["#    ", "#    ", "#    ", "#    ", "#    ", "#    ", "#####"],
};

function bounceRange(t, max) {
  if (max <= 0) return 0;
  const period = 2 * max;
  const mod = ((t % period) + period) % period;
  return Math.abs(mod - max);
}

function drawMonitorWord(target, word, cx, y, color, scale = 1) {
  const letters = [...word];
  const letterW = 5 * scale;
  const totalW = letters.length * letterW + Math.max(0, letters.length - 1) * scale;
  let ox = Math.round(cx - totalW / 2);
  target.fillStyle = color;
  for (const ch of letters) {
    const rows = MONITOR_GLYPHS[ch];
    if (rows) {
      for (let r = 0; r < rows.length; r++) {
        for (let c = 0; c < rows[r].length; c++) {
          if (rows[r][c] === "#") target.fillRect(ox + c * scale, y + r * scale, scale, scale);
        }
      }
    }
    ox += letterW + scale;
  }
}

function paintMonitorScreen(target, x, y, width, height, id, state, tick, freshness = "live", slotIndex = null) {
  const slot = slotIndex ?? Math.max(0, order.indexOf(id));
  const pixelScale = width >= 90 ? width / 68 : 1;
  const w = Math.max(24, Math.round(width / pixelScale));
  const h = Math.max(16, Math.round(height / pixelScale));
  target.save();
  target.beginPath();
  target.rect(x, y, width, height);
  target.clip();
  target.translate(x, y);
  target.scale(width / w, height / h);

  const accent = providerAccent[id] || providerAccent.fallback;
  const screenText = SCREEN_TEXT_ACCENT[id] || SCREEN_TEXT_ACCENT.fallback;
  const pause = quotaPauseKind(id);
  const ambient = AMBIENT_PROVIDERS.has(id) && freshness !== "offline" && (state === "idle" || state === "working");
  const fill = (color, px, py, pw, ph) => {
    if (pw <= 0 || ph <= 0) return;
    target.fillStyle = color;
    target.fillRect(Math.round(px), Math.round(py), Math.round(pw), Math.round(ph));
  };

  if (freshness === "offline" || (state === "unknown" && !ambient && !pause)) {
    // TV static with blinking "SEM / SINAL" plaque (SharedOfficeScene.PaintStatic).
    fill("#10121a", 0, 0, w, h);
    const specks = Math.max(18, Math.floor((w * h) / 18));
    for (let speck = 0; speck < specks; speck++) {
      const hv = hash(speck * 17 + Math.floor(tick / 2) * 131 + slot);
      const alpha = ((40 + (hv % 90)) / 255).toFixed(2);
      fill(`rgba(200,206,220,${alpha})`, Math.floor(hv / 7) % w, Math.floor(hv / 131) % h, 2, 1);
    }
    const ink = Math.floor(tick / 5) % 2 === 0 ? "#f0f2f8" : "#aab0c4";
    fill("rgba(16,18,26,.82)", 2, Math.floor(h / 2) - 11, w - 4, 21);
    drawMonitorWord(target, "SEM", w / 2, Math.floor(h / 2) - 9, ink, 1);
    drawMonitorWord(target, "SINAL", w / 2, Math.floor(h / 2), ink, 1);
    target.restore();
    return;
  }

  if (pause === "weekly" || ambient || state === "idle" || pause === "five_hour") {
    // SharedOfficeScene.PaintScreensaver (dimmed when weekly quota paused).
    fill("#06080e", 0, 0, w, h);
    if (pause === "weekly") target.globalAlpha = 0.35;
    if (id === "claude") {
      const cx = Math.floor(w / 2), cy = Math.floor(h / 2);
      const r = 6 + Math.floor(Math.sin(tick / 4) * 2.5);
      for (let a = 0; a < 8; a++) {
        const ang = (a * Math.PI) / 4 + tick / 30;
        for (let s = 2; s <= r; s++) {
          fill(accent, Math.round(cx + Math.cos(ang) * s) - 1, Math.round(cy + Math.sin(ang) * s) - 1, 2, 2);
        }
      }
      fill(accent, cx - 2, cy - 2, 4, 4);
    } else if (id === "antigravity") {
      const hues = ["#4285f4", "#ea4335", "#fbbc05", "#34a853"];
      const color = hues[Math.floor(tick / 6) % 4];
      const cx = Math.floor(w / 2), cy = Math.floor(h / 2);
      const r = 9 + Math.floor(Math.sin(tick / 3) * 2);
      for (let s = 0; s <= r; s++) {
        const t = Math.max(1, Math.floor((r - s) / 3));
        fill(color, cx - t, cy - s, t * 2, 1);
        fill(color, cx - t, cy + s, t * 2, 1);
        fill(color, cx - s, cy - t, 1, t * 2);
        fill(color, cx + s, cy - t, 1, t * 2);
      }
      for (let i = 0; i < 3; i++) {
        const ang = tick / 5 + i * 2.1;
        fill("rgba(255,255,255,.86)", cx + Math.cos(ang) * 17, cy + Math.sin(ang) * 11, 2, 2);
      }
    } else if (id === "figma") {
      const fills = ["#f24e1e", "#a259ff", "#1abcfe", "#0acf83"];
      fill("#1e2028", 0, 0, w, 4);
      for (let i = 0; i < 3; i++) {
        const fx = 6 + Math.floor((i * (w - 12)) / 3);
        const fw = Math.floor((w - 12) / 3) - 4;
        fill("#343846", fx, 9, fw, h - 16);
        fill(fills[i], fx + 2, 11, fw - 4, 5);
        fill("rgba(200,206,220,.55)", fx + 2, 19, fw - 8, 2);
        fill("rgba(200,206,220,.55)", fx + 2, 23, fw - 12, 2);
      }
      const t = ((tick % 60) / 60) * Math.PI * 2;
      const px = Math.floor(w / 2 + Math.cos(t) * (w / 2 - 12));
      const py = Math.floor(h / 2 + Math.sin(t * 2) * (h / 4));
      for (let row = 0; row < 5; row++) fill("#ffffff", px, py + row, Math.max(1, 5 - row), 1);
      fill(fills[3], px + 4, py + 5, 8, 3);
    } else if (id === "openrouter") {
      const hx = Math.floor(w / 2), hy = Math.floor(h / 2);
      const nodes = [[8, 8], [w - 9, 8], [8, h - 9], [w - 9, h - 9]];
      target.strokeStyle = accent;
      target.lineWidth = 1;
      target.save();
      target.globalAlpha *= 0.38;
      for (const [nx, ny] of nodes) {
        target.beginPath();
        target.moveTo(hx, hy);
        target.lineTo(nx, ny);
        target.stroke();
      }
      target.restore();
      for (const [nx, ny] of nodes) fill("rgba(220,214,255,.78)", nx - 2, ny - 2, 4, 4);
      fill(accent, hx - 3, hy - 3, 6, 6);
      const node = nodes[Math.floor(tick / 12) % 4];
      const frac = (tick % 12) / 12;
      fill("#ffffff", hx + (node[0] - hx) * frac - 1, hy + (node[1] - hy) * frac - 1, 3, 3);
    } else {
      // Classic bouncing block with a fading trail (Codex, Magnific, fallback).
      const prevX = bounceRange(tick - 2, w - 10) + 1;
      const prevY = bounceRange(Math.floor(((tick - 2) * 7) / 10), h - 7) + 1;
      const bx = bounceRange(tick, w - 10) + 1;
      const by = bounceRange(Math.floor((tick * 7) / 10), h - 7) + 1;
      target.save();
      target.globalAlpha *= 0.28;
      fill(accent, prevX, prevY, 8, 5);
      target.restore();
      fill(accent, bx, by, 8, 5);
    }
    target.restore();
    return;
  }

  if (state === "working") {
    // SharedOfficeScene.PaintCode: scrolling syntax-highlighted lines.
    fill("#0a0c14", 0, 0, w, h);
    fill("#1a1e2c", 0, 0, w, 4);
    fill(accent, 3, 1, 10, 2);
    const rows = Math.max(1, Math.floor((h - 7) / 4));
    for (let row = 0; row < rows; row++) {
      const hv = hash((row + Math.floor(tick / 3)) * 31 + slot * 7);
      const indent = (hv % 4) * 3;
      let length = 4 + (Math.floor(hv / 3) % Math.max(4, Math.floor(w / 2)));
      if (row === rows - 1) length = Math.max(2, Math.floor((length * ((tick % 4) + 1)) / 4));
      const colorMode = Math.floor(hv / 7) % 3;
      const color = colorMode === 0 ? accent : colorMode === 1 ? screenText : "#ced6ec";
      fill("#3c4660", 2, 6 + row * 4, 2, 2);
      fill(color, 6 + indent, 6 + row * 4, Math.min(length, w - 8 - indent), 2);
      const extra = Math.floor(hv / 11) % Math.max(3, Math.floor(w / 4));
      if (row !== rows - 1 && extra > 2 && 8 + indent + length + extra < w - 2) {
        fill("#5c7098", 8 + indent + length, 6 + row * 4, extra, 2);
      }
    }
    target.restore();
    return;
  }

  // Waiting state: prompt ">" with blinking cursor (SharedOfficeScene.PaintPrompt).
  fill("#0a0c14", 0, 0, w, h);
  fill("#465474", 3, 3, Math.floor(w / 2), 2);
  fill("#36405c", 3, 7, Math.floor(w / 3), 2);
  fill("#36405c", 3, 11, Math.floor(w / 4), 2);
  const py = h - 10;
  for (let step = 0; step < 3; step++) {
    fill(screenText, 3 + step, py + step, 2, 1);
    fill(screenText, 3 + step, py + 4 - step, 2, 1);
  }
  if (Math.floor(tick / 4) % 2 === 0) fill(accent, 10, py, 4, 5);
  target.restore();
}
const providerAccent = { codex: "#249eff", claude: "#ff6b16", magnific: "#d345f5", antigravity: "#8772ff", figma: "#55b9ff", openrouter: "#55b9ff", fallback: "#55b9ff" };
function statusPill(state) {
  return ({ working: "TRABALHANDO", waiting: "AGUARDANDO", idle: "OCIOSO", unknown: "SEM SINAL" })[state] ?? "SEM SINAL";
}
function cycleCategory(category, step) {
  const model = buildMonitorModel(order.map((id) => ({ id, label: labels[id], ...(id === "magnific" ? { category: "criativos", categoryLabel: "Criativos" } : {}) })), {
    provider_order: providerOrder, visible_providers: visibleProviders, category_members: categoryMembers, page: page + 1, sliding: true,
  }, 3);
  const next = model.cycleCategoryMember(`category:${category}`, step);
  if (!next) return;
  categoryMembers = { ...categoryMembers, [category]: next.id };
  render();
  if (next.id === "codex") void refreshProviderQuota(next.id, "codex_quota");
  else if (next.id === "claude") void refreshProviderQuota(next.id, "claude_quota");
  else if (next.id === "magnific" || next.id === "openrouter") void refreshMcpQuota(next.id);
  else if (next.id === "figma") void refreshFigmaHealth();
}
function startLoftAnimation() {
  if (sceneMode !== "cards" && !reducedMotion.matches && (animatePersonas || animateMonitors)) loftAnimation?.start();
  else loftAnimation?.stop();
}

function stopLoftAnimation() {
  loftAnimation?.stop();
}

const providerFreshness = new Map();
const validQuotaReadings = new Map();

function formatFreshnessTimestamp(epoch) {
  if (!epoch) return "sem leitura";
  return new Date(epoch * 1000).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

function resolveQuotaFreshness(quota) {
  const reading = quotaReadingState(quota);
  return reading === "pending" ? "offline" : reading;
}

function updateConnectionReading(element, id, quota) {
  const state = quotaReadingState(quota);
  const label = {
    live: "Leitura válida",
    stale: "Leitura desatualizada",
    pending: "Aguardando leitura",
    offline: `Leitura indisponível${quota?.error ? ` · ${sanitizeUserError(quota.error)}` : ""}`,
  };
  // With more than one account on the card, the last valid time may be of another one.
  const at = Number(quota?.checked_at) || (["claude", "openrouter"].includes(id) ? 0 : validQuotaReadings.get(id)) || 0;
  const age = state === "stale" && at ? readingAge(at, Math.floor(Date.now() / 1000)) : "";
  element.textContent = label[state]
    + (age ? ` (${age})` : "")
    + (at ? ` · última válida às ${formatFreshnessTimestamp(at)}` : "");
  element.classList.toggle("is-warning", state === "stale" || state === "offline");
  element.title = quota?.error ? actionableQuotaError(id, quota.error) : element.textContent;
}

/** The rows of Contas say what the card says: a new reading redraws state, text and action. */
function syncAccountRows(providerId) {
  for (const row of document.querySelectorAll(`#provider-link-settings-list [data-provider-id="${providerId}"]`)) row.paint?.();
}

function applyCardFreshness(card, quota) {
  const providerId = card.card.dataset.provider;
  const freshness = resolveQuotaFreshness(quota);
  card.card.dataset.freshness = freshness;
  if (providerId) providerFreshness.set(providerId, freshness);
  recordValidReading(validQuotaReadings, providerId, quota);
  const lastValid = Math.max(0, ...validQuotaReadings.values());
  $("#last-valid-refresh").textContent = lastValid ? formatFreshnessTimestamp(lastValid) : "—";
  syncAccountRows(providerId);
  syncWelcomeResult(providerId);
  const lines = [];
  if (card.card.dataset.sourceLabel) lines.push(`Fonte: ${card.card.dataset.sourceLabel}`);
  lines.push(`Última leitura válida: ${formatFreshnessTimestamp(validQuotaReadings.get(providerId))}`);
  if (quota?.last_attempt_at) lines.push(`Última tentativa: ${formatFreshnessTimestamp(quota.last_attempt_at)}`);
  if (quota?.source_updated_at && quota.source_updated_at !== quota.checked_at) {
    lines.push(`Atualizado na origem: ${formatFreshnessTimestamp(quota.source_updated_at)}`);
  }
  if (quota?.error) lines.push(`Aviso: ${quota.error}`);
  if (quota?.notice) lines.push(`Aviso: ${quota.notice}`);
  card.card.title = lines.join("\n");
}

function updateRefreshRing() {
  const button = $("#refresh-providers");
  if (!button) return;
  button.classList.toggle("is-paused", !panelVisible);
  if (!panelVisible || !nextPollDeadline || uiDemoMode) {
    button.style.setProperty("--refresh-offset", "100");
    return;
  }
  const totalMs = Math.max(1000, refreshIntervalSeconds * 1000);
  const remainingMs = Math.max(0, nextPollDeadline - Date.now());
  const progress = 1 - Math.min(1, remainingMs / totalMs);
  button.style.setProperty("--refresh-offset", String((100 - progress * 100).toFixed(1)));
}

function syncRefreshRingTimer() {
  if (panelVisible && !uiDemoMode && refreshRingTimer === null) {
    refreshRingTimer = window.setInterval(updateRefreshRing, 500);
  } else if ((!panelVisible || uiDemoMode) && refreshRingTimer !== null) {
    window.clearInterval(refreshRingTimer);
    refreshRingTimer = null;
  }
  updateRefreshRing();
}

syncRefreshRingTimer();

function scheduleProviderPolling(seconds) {
  for (const timer of providerPollTimers) clearInterval(timer);
  refreshIntervalSeconds = seconds;
  if (uiDemoMode) { providerPollTimers = []; nextPollDeadline = 0; updateRefreshRing(); return; }
  const interval = seconds * 1000;
  const needsQuota = (provider) =>
    (panelVisible && visibleProviders.includes(provider))
    || (turingActive() && visibleTuringProviders().includes(provider));
  nextPollDeadline = Date.now() + interval;
  updateRefreshRing();
  providerPollTimers = [
    setInterval(() => {
      nextPollDeadline = Date.now() + interval;
      updateRefreshRing();
      if (panelVisible || turingActive()) { void refreshStatuses(); void refreshPendingSessions(); markProviderPollStarted(); }
    }, interval),
    setInterval(() => {
      if (needsQuota("codex")) void refreshProviderQuota("codex", "codex_quota");
      if (needsQuota("claude")) void refreshProviderQuota("claude", "claude_quota");
    }, interval),
    setInterval(() => {
      if (needsQuota("antigravity")) void refreshAntigravity();
    }, interval),
    setInterval(() => {
      if (needsQuota("openrouter")) void refreshMcpQuota("openrouter");
    }, Math.max(60000, interval)),
  ];
}
$("#previous").addEventListener("click",()=>{page=Math.max(0,page-1);render();}); $("#next").addEventListener("click",()=>{page++;render();});
const providerCards = new Map();
for (const id of order) {
  const card = document.createElement("div");
  card.className = "provider";
  card.dataset.provider = id;
  card.dataset.state = "unknown";
  const head = document.createElement("div"); head.className = "provider-head";
  const icon = document.createElement("img"); icon.className = "provider-icon"; icon.src = `assets/logos/${id}.png`; icon.alt = "";
  const identity = document.createElement("div"); identity.className = "provider-identity";
  const name = document.createElement("strong");
  name.textContent = labels[id];
  const detail = document.createElement("small");
  detail.textContent = "Consultando estado local…";
  const pillRow = document.createElement("div"); pillRow.className = "provider-pill-row";
  const pill = document.createElement("span"); pill.className = "provider-pill"; pill.textContent = "SEM SINAL";
  const resetBadge = document.createElement("span"); resetBadge.className = "provider-reset-badge"; resetBadge.hidden = true;
  const cycle = document.createElement("div"); cycle.className = "category-cycle"; cycle.hidden = true;
  const cyclePrevious = document.createElement("button"); cyclePrevious.type = "button"; cyclePrevious.innerHTML = '<img src="icons/lucide/chevron-left.svg" alt="">'; cyclePrevious.setAttribute("aria-label", "Provider criativo anterior");
  const cycleLabel = document.createElement("span"); cycleLabel.className = "category-cycle-label";
  const cycleNext = document.createElement("button"); cycleNext.type = "button"; cycleNext.innerHTML = '<img src="icons/lucide/chevron-right.svg" alt="">'; cycleNext.setAttribute("aria-label", "Próximo provider criativo");
  cyclePrevious.addEventListener("click", () => cycleCategory("criativos", -1));
  cycleNext.addEventListener("click", () => cycleCategory("criativos", 1));
  cycle.append(cyclePrevious, cycleLabel, cycleNext);
  pillRow.append(pill, resetBadge, cycle);
  identity.append(name, pillRow);
  const menu = document.createElement("button"); menu.type = "button"; menu.className = "provider-menu"; menu.innerHTML = '<img src="icons/lucide/ellipsis.svg" alt="">';
  menu.setAttribute("aria-label", `Opções de ${labels[id]}`);
  menu.setAttribute("aria-haspopup", "menu"); menu.setAttribute("aria-expanded", "false");
  menu.addEventListener("click", (event) => { event.stopPropagation(); openCardMenu(providerCards.get(id)?.card.dataset.provider || id, menu); });
  menu.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    openCardMenu(providerCards.get(id)?.card.dataset.provider || id, menu);
    if (event.key === "ArrowUp") [...cardMenu.querySelectorAll("button:not(:disabled)")].at(-1)?.focus();
  });
  head.append(icon, identity, menu);
  const divider = document.createElement("div"); divider.className = "provider-divider";
  const limits = document.createElement("div");
  limits.className = "provider-limits";
  limits.hidden = true;
  const groupPicker = document.createElement("div");
  groupPicker.className = "provider-group-picker";
  groupPicker.hidden = true;
  const previousGroup = document.createElement("button");
  previousGroup.type = "button"; previousGroup.innerHTML = '<img src="icons/lucide/chevron-left.svg" alt="">'; previousGroup.setAttribute("aria-label", "Grupo de modelos anterior");
  const groupLabel = document.createElement("small"); groupLabel.className = "provider-group-label";
  const nextGroup = document.createElement("button");
  nextGroup.type = "button"; nextGroup.innerHTML = '<img src="icons/lucide/chevron-right.svg" alt="">'; nextGroup.setAttribute("aria-label", "Próximo grupo de modelos");
  previousGroup.addEventListener("click", () => stepAntigravityGroup(-1));
  nextGroup.addEventListener("click", () => stepAntigravityGroup(1));
  groupPicker.append(previousGroup, groupLabel, nextGroup);
  card.append(head, divider, limits, detail, groupPicker);
  $("#providers").append(card);
  providerCards.set(id, { card, detail, icon, name, pill, resetBadge, cycle, cycleLabel, menu, limits, groupPicker, groupLabel });
}
const stateLabels = { working: "Trabalhando", waiting: "Aguardando", idle: "Ocioso", unknown: "Sem sinal" };
async function refreshStatuses(force = false) {
  if (uiDemoMode) return;
  try {
    const snapshot = await window.__TAURI__.core.invoke("provider_statuses", { force });
    providerStates = new Map(snapshot.providers.map((provider) => [provider.id, provider.state]));
    for (const provider of snapshot.providers) {
      const card = providerCards.get(provider.id);
      if (!card) continue;
      card.card.dataset.state = provider.state;
      card.detail.textContent = `${stateLabels[provider.state] ?? "Sem sinal"} · ${provider.detail}`;
      card.detail.title = `${provider.source}${provider.updated_at ? ` · atualizado em ${new Date(Number(provider.updated_at) * 1000).toLocaleTimeString()}` : ""}`;
    }
    render();
  } catch {
    for (const { card, detail } of providerCards.values()) {
      if (card.dataset.state === "unknown") detail.textContent = "Estado local indisponível";
    }
  }
}

function pendingSessionKey(session) {
  return `${session.project}\u0000${session.kind}\u0000${session.since_ms}`;
}

function pendingAge(sinceMs) {
  const seconds = Math.max(0, Math.floor((Date.now() - sinceMs) / 1000));
  if (seconds < 60) return "agora";
  if (seconds < 3600) return `há ${Math.floor(seconds / 60)} min`;
  return `há ${Math.floor(seconds / 3600)} h`;
}

function renderPendingSessions() {
  const list = $("#pending-list"), button = $("#pending-open"), dismissAll = $("#dismiss-all-pending");
  const currentKeys = new Set(pendingSessions.map(pendingSessionKey));
  for (const key of dismissedPendingKeys) if (!currentKeys.has(key)) dismissedPendingKeys.delete(key);
  const visible = pendingSessions.filter((session) => !dismissedPendingKeys.has(pendingSessionKey(session)));
  const count = $("#pending-count");
  count.textContent = String(visible.length);
  count.hidden = visible.length === 0;
  button.title = visible.length ? `${visible.length} sessão(ões) aguardando você` : "Avisos pendentes";
  button.classList.toggle("has-pending", visible.length > 0);
  button.setAttribute("aria-label", `${visible.length} sessão(ões) aguardando você`);
  dismissAll.disabled = visible.length === 0;
  list.replaceChildren();
  if (!visible.length) {
    const empty = document.createElement("p");
    empty.className = "pending-empty";
    empty.textContent = pendingSessions.length ? "Todos os avisos foram dispensados." : "Nenhuma sessão aguardando você.";
    list.append(empty);
    return;
  }
  for (const session of visible) {
    const entry = document.createElement("div"); entry.className = "pending-entry";
    const main = document.createElement("div"); main.className = "pending-entry-main";
    const title = document.createElement("strong"); title.textContent = `Claude Code · ${session.project}`;
    const detail = document.createElement("small"); detail.textContent = `${session.kind} · ${pendingAge(session.since_ms)}`;
    const dismiss = document.createElement("button"); dismiss.type = "button"; dismiss.textContent = "Dispensar";
    dismiss.addEventListener("click", () => { dismissedPendingKeys.add(pendingSessionKey(session)); renderPendingSessions(); });
    main.append(title, detail); entry.append(main, dismiss); list.append(entry);
  }
}

async function refreshPendingSessions() {
  if (uiDemoMode) return;
  try {
    pendingSessions = await window.__TAURI__.core.invoke("claude_pending_sessions");
    renderPendingSessions();
  } catch { /* Keep the last in-memory view if the local listener is unavailable. */ }
}

$("#pending-open").addEventListener("click", () => {
  renderPendingSessions();
  $("#pending-dialog").showModal();
});
void window.__TAURI__.event.listen("quotadesk:attention-sound", () => { void playAttentionSound(); }).catch(() => {});

async function enableAttentionSound() {
  const AudioContextClass = window.AudioContext || window.webkitAudioContext;
  if (!AudioContextClass) return false;
  try {
    attentionAudioContext ??= new AudioContextClass();
    await attentionAudioContext.resume();
    return attentionAudioContext.state === "running";
  } catch { return false; }
}

async function playAttentionSound() {
  const context = attentionAudioContext;
  if (!context || context.state === "closed") return;
  try {
    await context.resume();
    const oscillator = context.createOscillator(), gain = context.createGain();
    oscillator.type = "sine";
    oscillator.frequency.value = 660;
    gain.gain.setValueAtTime(0.0001, context.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.12, context.currentTime + 0.02);
    gain.gain.exponentialRampToValueAtTime(0.0001, context.currentTime + 0.18);
    oscillator.connect(gain).connect(context.destination);
    oscillator.start();
    oscillator.stop(context.currentTime + 0.19);
  } catch {}
}
$("#close-pending").addEventListener("click", () => $("#pending-dialog").close());
$("#dismiss-all-pending").addEventListener("click", () => {
  for (const session of pendingSessions) dismissedPendingKeys.add(pendingSessionKey(session));
  renderPendingSessions();
});

// A reading asked before an account was changed, turned off or removed describes what is gone.
const accountChanges = new Map();
const accountEpoch = (providerId) => accountChanges.get(providerId) ?? 0;
const accountChanged = (providerId) => accountChanges.set(providerId, accountEpoch(providerId) + 1);

const answerOrder = createAnswerOrder();
/** Call before asking; the result says what to do with the answer when it arrives. */
function askReading(providerId) {
  const epoch = accountEpoch(providerId);
  const verdict = answerOrder.ask(providerId);
  return (quota) => epoch === accountEpoch(providerId) ? verdict(quota?.sequence) : "old";
}

/** Asks the app for a reading and shows the answer, unless something newer was shown meanwhile. */
async function readProvider(providerId, command, args, { show, fail, quotaOf = (answer) => answer }) {
  const verdict = askReading(providerId);
  try {
    const answer = await window.__TAURI__.core.invoke(command, args);
    const next = verdict(quotaOf(answer));
    if (next === "confirm") {
      const again = "force" in args ? { ...args, force: false } : args;
      return readProvider(providerId, command, again, { show, fail, quotaOf });
    }
    if (next !== "show") return;
    show(answer);
    return quotaOf(answer);
  } catch {
    if (verdict() === "show") fail();
  }
}

/**
 * `card.lastQuota` is the only copy of a reading: the tray, the groups of Antigravity, the rows
 * of Contas and the assistant are drawn from it. This is the only place that drops it when an
 * account changes.
 */
function forgetReading(providerId, message, remaining = { windows: [], error: message }) {
  accountChanged(providerId);
  validQuotaReadings.delete(providerId);
  const card = providerCards.get(providerId);
  if (!card) return;
  if (["antigravity", "openrouter"].includes(providerId)) {
    providerStates.set(providerId, "unknown");
    card.card.dataset.state = "unknown";
    card.detail.textContent = message;
  }
  renderQuota(card, remaining);
}

/** Saves a change of account and discards the readings asked before it. */
async function changeAccount(providerId, command, args) {
  const result = await window.__TAURI__.core.invoke(command, args);
  const before = connections.find((item) => item.id === (args.connection?.id ?? args.id));
  const optionId = args.connection?.optionId ?? before?.optionId;
  if (optionId === "api") {
    // The cost may be of the previous key or workspace. The plan limits are of another account.
    const plan = providerCards.get(providerId)?.lastQuota?.subscription;
    const message = "Conta de API alterada. Aguardando nova leitura";
    forgetReading(providerId, message, plan?.windows?.length
      ? { ...plan, subscription: plan, error: plan.error ?? message }
      : { windows: [], ...(plan && { subscription: plan }), error: message });
  } else if (command === "save_provider_connection" && (!before || before.enabled === args.connection.enabled)) {
    // A new name alone keeps the reading, and so does one more account.
    accountChanged(providerId);
  } else {
    forgetReading(providerId, {
      remove_provider_connection: "Conta removida",
      set_claude_t3_source: "Fonte alterada. Aguardando a leitura",
    }[command] ?? ((args.enabled ?? args.connection?.enabled) ? "Conta ativada. Aguardando a leitura" : "Conta desativada"));
  }
  refreshAgentAccess();
  return result;
}

function showQuotaReadFailure(card, message) {
  const cached = card.lastQuota;
  const failed = (quota) => ({ ...quota, windows: quota?.windows ?? [], stale: Boolean(quota?.windows?.length), error: message });
  renderQuota(card, {
    ...failed(cached),
    ...(cached?.subscription && { subscription: failed(cached.subscription) }),
    ...(cached?.accounts && {
      accounts: Object.fromEntries(Object.entries(cached.accounts).map(([id, quota]) => [id, failed(quota)])),
    }),
    last_attempt_at: Math.floor(Date.now() / 1000),
  });
}

async function refreshProviderQuota(id, command, force = false) {
  if (uiDemoMode) return;
  const card = providerCards.get(id);
  if (!card) return;
  return readProvider(id, command, { force }, {
    show: (quota) => renderQuota(card, quota),
    fail: () => showQuotaReadFailure(card, "Limites locais indisponíveis"),
  });
}

async function refreshFigmaHealth() {
  if (uiDemoMode) return;
  const card = providerCards.get("figma");
  if (!card) return;
  try {
    const health = await window.__TAURI__.core.invoke("refresh_figma_health");
    card.detail.textContent = `${health.label} · ${health.detail}`;
    card.card.dataset.state = health.service_state === "operational" ? "idle" : "unknown";
    card.card.title = `Status público do Figma · ${health.checked_at ? new Date(health.checked_at * 1000).toLocaleString() : "sem consulta"}`;
    card.limits.hidden = false;
    card.limits.textContent = health.quota_notice;
  } catch {
    card.detail.textContent = "Status público do Figma indisponível";
    card.limits.hidden = false;
    card.limits.textContent = "Créditos individuais não disponíveis pela API pública";
  }
}

function prioritizeQuotaWindows(windows) {
  const rank = (window) => {
    const kind = quotaWindowKind(window?.label, window);
    if (kind === "five_hour") return 0;
    if (kind === "weekly") return 1;
    if (kind === "credits") return 2;
    if (kind === "api_cost") return 3;
    if (/mensal|month/i.test(window?.label ?? "")) return 4;
    return 5;
  };
  return [...windows].sort((a, b) => rank(a) - rank(b)).slice(0, 3);
}

function filterQuotaWindowsForProvider(id, windows) {
  return filterVisibleWindows(windows, id, {
    show_five_hour: showFiveHour,
    show_weekly: showWeekly,
    credit_display_mode: creditDisplayMode,
    hidden_windows: hiddenWindows,
  });
}


// ---------------------------------------------------------------- card "⋯" menu (WinForms ShowCardMenu)

const cardMenu = $("#card-menu");
const TIME_WINDOW_TOOLS = new Set(["codex", "claude", "antigravity", "kimi", "opencode"]);
const CREDIT_COST_TOOLS = new Set(["openrouter", "magnific"]);
const DENSITIES = [["icon", "Só ícone"], ["state", "Ícone + estado"], ["full", "Dados completos"]];

function closeCardMenu(restoreFocus = false) {
  const opener = document.querySelector(".provider-menu[aria-expanded='true']");
  cardMenu.hidden = true;
  cardMenu.replaceChildren();
  document.querySelectorAll(".provider-menu[aria-expanded='true']").forEach((button) => button.setAttribute("aria-expanded", "false"));
  if (restoreFocus && opener?.isConnected) opener.focus();
}

/** `force: false` shows what the app has just read, without asking the provider again. */
function refreshOneProvider(id, { force = true } = {}) {
  if (id === "codex") return refreshProviderQuota("codex", "codex_quota", force);
  if (id === "claude") return refreshProviderQuota("claude", "claude_quota", force);
  if (id === "antigravity") return refreshAntigravity(force);
  if (id === "figma") return refreshFigmaHealth();
  if (id === "magnific" || id === "openrouter") return refreshMcpQuota(id);
  return Promise.resolve();
}

async function saveCardPreferences(id, density, hidden) {
  try {
    const prefs = await window.__TAURI__.core.invoke("set_card_preferences", { provider: id, density, hiddenWindows: hidden });
    cardDensity = prefs.card_density ?? {}; hiddenWindows = prefs.hidden_windows ?? {};
    lastTuringFrameKey = null;
    render();
    const card = providerCards.get(id);
    if (card?.lastQuota) renderQuota(card, card.lastQuota);
    if (turingActive()) void pushTuringFrame();
  } catch (error) { $("#settings-status").textContent = sanitizeUserError(error, "Não foi possível salvar a preferência do cartão."); }
}

function menuItem(label, action, { checked = null, disabled = false, hint = "" } = {}) {
  const item = document.createElement("button");
  item.type = "button";
  item.tabIndex = -1;
  item.setAttribute("role", checked === null ? "menuitem" : "menuitemcheckbox");
  if (checked !== null) item.setAttribute("aria-checked", String(checked));
  item.className = `card-menu-item${checked ? " is-checked" : ""}`;
  item.textContent = label;
  item.disabled = disabled;
  if (hint) item.title = hint;
  item.addEventListener("click", () => { closeCardMenu(true); void action(); });
  return item;
}

function menuGroup(title) {
  const heading = document.createElement("div"); heading.className = "card-menu-group"; heading.textContent = title;
  return heading;
}

function openCardMenu(id, button) {
  if (!cardMenu.hidden && cardMenu.dataset.provider === id) { closeCardMenu(); return; }
  closeCardMenu();
  const card = providerCards.get(id);
  const quota = shownQuota(id);
  const hasReading = Boolean(quota?.windows?.length) && !quota?.error;
  const items = [menuItem("Atualizar consumo", () => refreshOneProvider(id))];
  if (id !== "figma") items.push(menuItem("Histórico de uso…", () => openHistoryDialog(id, button)));
  // Claude Code says when each limit renews; only the samples of the desktop app come without it.
  const plan = id === "claude" ? quota?.subscription?.windows ?? [] : [];
  if (plan.length && plan.every((window) => !window.resets_at)) {
    items.push(menuItem("Como ter a cota exata…", () => window.__TAURI__.core.invoke("open_guide", { topic: "connect-claude" }),
      { hint: "Esta leitura vem do app Claude, que só registra a cota de tempos em tempos e enquanto está aberto. Com o Claude Code instalado, ela é exata." }));
  }
  if (id === "openrouter") items.push(menuItem(hasReading ? "Trocar conta…" : `Conectar ${labels[id]}…`, () => void openSettings("conexoes")));
  if (!hasReading) items.push(menuItem(`Como conectar: ${labels[id]}…`, () => window.__TAURI__.core.invoke("open_guide", { topic: `connect-${id}` })));
  if (id === "claude") {
    const count = pendingSessions.length;
    items.push(menuItem(count ? `Ver pendências (${count})` : "Nenhuma pendência", () => $("#pending-open").click(), { disabled: !count }));
  }
  if (id === "antigravity" && quotaGroups(card?.lastQuota).length > 1) items.push(menuItem("Próximo grupo / modelo", () => stepAntigravityGroup(1)));
  if (card?.card.dataset.category === "criativos") items.push(menuItem("Próxima ferramenta de Criativos", () => cycleCategory("criativos", 1)));

  const density = cardDensity[id] ?? "full";
  const hidden = hiddenWindows[id] ?? [];
  items.push(menuGroup("Nível visual"));
  for (const [value, label] of DENSITIES) items.push(menuItem(label, () => saveCardPreferences(id, value, hidden), { checked: density === value }));
  const windowChoices = [];
  if (TIME_WINDOW_TOOLS.has(id)) {
    windowChoices.push(["five_hour", "5 horas", showFiveHour]);
    windowChoices.push(["weekly", "Semanal", showWeekly]);
    if (id === "claude") windowChoices.push(["api_cost", "Custo API", creditDisplayMode !== "credits"]);
  } else if (CREDIT_COST_TOOLS.has(id)) {
    windowChoices.push(["credits", "Créditos disponíveis", creditDisplayMode !== "api_cost"]);
    windowChoices.push(["api_cost", "Custo API", creditDisplayMode !== "credits"]);
  }
  if (windowChoices.length) {
    items.push(menuGroup("Janelas visíveis"));
    for (const [kind, label, globalOn] of windowChoices) {
      const shown = globalOn && !hidden.includes(kind);
      items.push(menuItem(label, () => saveCardPreferences(id, density, shown ? [...hidden, kind] : hidden.filter((other) => other !== kind)),
        { checked: shown, disabled: !globalOn, hint: !globalOn ? "Desativado nas Configurações › Cartões" : "" }));
    }
  }
  if (visibleProviders.length > 1) items.push(menuItem("Ocultar esta ferramenta", () => saveProviderPreferences(providerOrder, visibleProviders.filter((other) => other !== id))));
  cardMenu.replaceChildren(...items);
  cardMenu.dataset.provider = id;
  cardMenu.hidden = false;
  button.setAttribute("aria-expanded", "true");
  // Below the button, kept inside the window.
  const anchor = button.getBoundingClientRect(), box = cardMenu.getBoundingClientRect();
  const left = Math.min(Math.max(8, anchor.right - box.width), window.innerWidth - box.width - 8);
  const top = anchor.bottom + 6 + box.height > window.innerHeight - 8 ? Math.max(8, anchor.top - box.height - 6) : anchor.bottom + 6;
  Object.assign(cardMenu.style, { left: `${left}px`, top: `${top}px` });
  cardMenu.querySelector("button:not(:disabled)")?.focus();
}

document.addEventListener("pointerdown", (event) => {
  if (!cardMenu.hidden && !cardMenu.contains(event.target) && !event.target.closest(".provider-menu")) closeCardMenu();
});
cardMenu.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    closeCardMenu(true);
    return;
  }
  if (event.key === "Tab") {
    // Restore the anchor before the browser proceeds to the adjacent control.
    closeCardMenu(true);
    return;
  }
  const items = [...cardMenu.querySelectorAll("button:not(:disabled)")];
  const index = menuNavigationIndex(event.key, items.indexOf(document.activeElement), items.length);
  if (index < 0) return;
  event.preventDefault();
  items[index].focus();
});

// ---------------------------------------------------------------- "Retrô" cards (WinForms PaintClassicBody)

// The window each retro card shows when it has both; picked automatically until the user clicks the dots.
const classicView = {};
const PACE_COLOR = (delta) => delta > 10 ? "rgb(255,72,110)" : delta > 3 ? "rgb(255,190,70)" : "rgb(60,255,170)";
const PACE_LABEL = (delta) => delta > 3 ? `ACIMA +${Math.round(delta)}` : delta < -3 ? `FOLGA ${Math.round(-delta)}` : "NO RITMO";

/** Share of the window already elapsed (0–100), or null when the window's length or reset is unknown. */
function pacePercent(window) {
  const duration = windowDurationSeconds(window?.label), reset = window?.resets_at;
  if (!duration || !Number.isFinite(reset)) return null;
  const elapsed = (1 - (reset - Date.now() / 1000) / duration) * 100;
  return elapsed >= 2 && elapsed <= 100 ? elapsed : null;
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function paceFlag(window, stale) {
  const pace = stale ? null : pacePercent(window);
  if (pace === null) return null;
  const used = Number(window.used_percent) || 0;
  const flag = element("i", "classic-flag");
  flag.style.left = `${Math.min(99, Math.max(1, pace)).toFixed(1)}%`;
  flag.style.background = PACE_COLOR(used - pace);
  return { flag, delta: used - pace };
}

function renderClassicBody(card, quota, windows) {
  const id = card.card.dataset.provider;
  const accent = providerAccent[id] ?? providerAccent.fallback;
  const stale = Boolean(quota?.stale);
  const five = windows.find((window) => quotaWindowKind(window.label, window) === "five_hour");
  const week = windows.find((window) => quotaWindowKind(window.label, window) === "weekly");
  const both = Boolean(five && week);
  const left = (window) => 100 - (Number(window?.used_percent) || 0);
  const isExpired = (window) => Number.isFinite(window?.resets_at) && window.resets_at <= Date.now() / 1000;
  // A window that has already renewed says nothing about the balance, so it is not the tightest.
  const tightest = isExpired(five) !== isExpired(week)
    ? (isExpired(five) ? "weekly" : "five_hour")
    : left(week) < left(five) ? "weekly" : "five_hour";
  const kind = both ? (classicView[id] ?? tightest) : five ? "five_hour" : week ? "weekly" : quotaWindowKind(windows[0]?.label, windows[0]);
  const main = kind === "weekly" ? week : kind === "five_hour" ? five : windows[0];
  const mainKind = quotaWindowKind(main?.label, main);
  const isMeteredApiCost = mainKind === "api_cost" && main?.group === "Anthropic API";
  const balance = main?.amount != null;
  const body = element("div", "classic-body");

  const top = element("div", "classic-top");
  top.append(element("span", "classic-label", kind === "weekly" ? "USO SEMANAL" : kind === "five_hour" ? "USO 5 HORAS" : mainKind === "api_cost" ? "CUSTO API" : balance ? "SALDO" : "USO POR MODELO"));
  if (both) {
    // Two dots: this card can switch between the 5-hour and weekly windows.
    const dots = element("button", "classic-dots");
    dots.type = "button";
    dots.setAttribute("aria-label", `Alternar entre 5 horas e semanal (agora: ${kind === "weekly" ? "semanal" : "5 horas"})`);
    for (const option of ["five_hour", "weekly"]) {
      const dot = element("i", option === kind ? "is-active" : "");
      if (option === kind) dot.style.background = accent;
      dots.append(dot);
    }
    dots.addEventListener("click", (event) => {
      event.stopPropagation();
      classicView[id] = kind === "weekly" ? "five_hour" : "weekly";
      renderQuota(card, quota);
    });
    top.append(dots);
  }
  body.append(top);

  const used = 100 - wholePercent(left(main));
  const expired = isExpired(main);
  const exhausted = Boolean(main && !expired && mainKind !== "api_cost" && used >= 100);
  const figure = element("div", "classic-figure");
  const number = element("strong", "classic-number", !main ? "--" : expired ? "Renovada" : isMeteredApiCost ? (main.amount?.replace(/\s+gastos$/, "") ?? "--") : `${used}%`);
  if (isMeteredApiCost || expired) number.style.fontSize = "24px";
  number.style.color = !main || expired ? "#9aa7be" : stale ? "#ffbd60" : exhausted || used >= 90 ? "#ff7a8a" : "#f6f8fc";
  const side = element("span", "classic-side");
  if (main && !expired) {
    if (isMeteredApiCost) side.append(element("b", "", "30 dias"), element("small", "", "Anthropic API"));
    else if (mainKind === "api_cost") side.append(element("b", "", main.amount ?? `${used}%`), element("small", "", "consumido"));
    else if (exhausted) side.append(element("b", "", "0%"), element("small", "", stale ? "na última leitura" : "esgotada"));
    else side.append(element("b", "", main.amount ?? `${100 - used}%`), element("small", "", main.amount ? "disponível" : "restante"));
  } else side.append(element("small", "", quota?.error ? "sem dados" : expired ? "aguardando leitura" : "sem dados"));
  figure.append(number, side);
  body.append(figure);

  const bar = element("div", "classic-bar");
  if (main && !expired && used > 0) {
    const fill = element("span");
    fill.style.width = `${Math.max(6, used)}%`;
    fill.style.setProperty("--fill", stale ? "rgb(104,110,150)" : used >= 90 ? "rgb(255,72,110)" : accent);
    bar.append(fill);
  }
  const mainPace = main && !expired ? paceFlag(main, stale) : null;
  if (mainPace) bar.append(mainPace.flag);
  body.append(bar);

  const status = element("div", "classic-status");
  const checkedAt = Number(quota?.checked_at) || validQuotaReadings.get(id) || 0;
  const read = checkedAt ? new Date(checkedAt * 1000).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" }) : null;
  const staleAge = stale && checkedAt ? readingAge(checkedAt, Math.floor(Date.now() / 1000)) : "";
  const freshness = element("span", stale ? "is-stale" : "", stale ? `⚠ DESATUALIZADO ${staleAge || read || ""}`.trim() : read ? `LEITURA ${read}` : "SEM DADOS");
  if (read) freshness.title = stale ? `Última leitura válida às ${read} (${staleAge || "antiga"}) · pressione F5 para atualizar` : `Leitura às ${read}`;
  if (id === "antigravity" && main && !stale) { freshness.textContent = (main.group ?? main.label ?? "").slice(0, 35); freshness.title = main.group ?? main.label ?? ""; }
  const notice = main && !stale && quota?.error;
  if (notice) { freshness.className = "is-stale"; freshness.textContent = `⚠ ${notice}`; freshness.title = notice; }
  status.append(freshness);
  if (mainPace && !notice) { const pace = element("b", "", PACE_LABEL(mainPace.delta)); pace.style.color = PACE_COLOR(mainPace.delta); status.append(pace); }
  body.append(status);
  if (quota?.notice) body.append(quotaNotice(quota.notice));

  // The other window as a thin bar, so both stay visible at once.
  const other = both ? (kind === "weekly" ? five : week) : windows.find((item) => item !== main) ?? null;
  if (other) {
    const otherKind = quotaWindowKind(other.label, other);
    const row = element("div", "classic-other");
    const thin = element("div", "classic-thin");
    const fill = element("span");
    const otherExpired = isExpired(other);
    const otherUsed = otherExpired ? 0 : 100 - wholePercent(left(other));
    fill.style.width = `${otherUsed}%`;
    fill.style.background = stale ? "rgb(104,110,150)" : otherUsed >= 90 ? "rgb(255,72,110)" : `color-mix(in srgb, ${accent} 70%, white)`;
    thin.append(fill);
    const otherPace = otherExpired ? null : paceFlag(other, stale);
    if (otherPace) thin.append(otherPace.flag);
    const tag = otherKind === "five_hour" ? "5H" : otherKind === "weekly" ? "SEM" : otherKind === "api_cost" ? "API" : "SALDO";
    const text = otherExpired ? `${tag} renovada` : otherKind === "api_cost" && other.amount ? `${tag} ${other.amount}` : `${tag} ${otherUsed}%${otherPace && Math.abs(otherPace.delta) > 3 ? ` ${otherPace.delta > 0 ? "+" : "-"}${Math.round(Math.abs(otherPace.delta))}` : ""}`;
    const label = element("b", "", text);
    if (otherPace) label.style.color = PACE_COLOR(otherPace.delta);
    row.append(thin, label);
    body.append(row);
  }

  const box = element("div", "classic-reset");
  const clock = element("i", "classic-clock"); clock.style.borderColor = accent; clock.style.setProperty("--hand", accent);
  const copy = element("div", "classic-reset-copy");
  copy.append(element("small", "", mainKind === "api_cost" || mainKind === "credits" ? "COBRANÇA" : expired ? "JANELA" : "RENOVA EM"));
  const when = Number.isFinite(main?.resets_at) && !expired ? new Date(main.resets_at * 1000) : null;
  copy.append(element("strong", "", quota?.error && !main ? "sem dados" : when ? formatResetDuration(main.resets_at) : expired ? "Já renovada" : mainKind === "api_cost" ? "Por uso" : mainKind === "credits" ? "Pré-pago" : "--"));
  const date = element("div", "classic-reset-date");
  if (when) {
    date.append(element("span", "", when.toLocaleDateString("pt-BR", { weekday: "short", day: "2-digit", month: "2-digit" }).replace(".", "").replace(/^\w/, (c) => c.toUpperCase())),
      element("span", "", when.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })));
  }
  box.append(clock, copy, date);
  body.append(box);
  card.limits.append(body);
}

const BRAND_ACCENT = {
  codex: "#1e92ff",
  claude: "#ff6c1c",
  antigravity: "#4285f4",
  magnific: "#be4cff",
  figma: "#f25740",
  openrouter: "#9655ff",
};
const BRAND_STATE_COLOR = {
  working: "#3cffaa",
  waiting: "#ffbe46",
  idle: "#9655ff",
  unknown: "#686e96",
};
let lastTrayPayloadKey = "", lastTrayRequest = 0, lastBrandMarkKey = "";

function tightestRemainingPercent(id, quota) {
  const raw = quota?.windows ?? [];
  if (!raw.length) return null;
  const now = Date.now() / 1000;
  const windows = filterQuotaWindowsForProvider(id, raw);
  let tightest = null;
  for (const w of windows) {
    if (id !== "antigravity" && quotaWindowKind(w.label, w) === "api_cost") continue;
    if (Number.isFinite(w.resets_at) && w.resets_at <= now) continue;
    const used = Number(w.used_percent);
    if (!Number.isFinite(used)) continue;
    const remaining = Math.max(0, Math.min(100, 100 - used));
    tightest = tightest === null ? remaining : Math.min(tightest, remaining);
  }
  return tightest;
}

function buildTrayGauges() {
  const visible = providerOrder.filter((id) => visibleProviders.includes(id));
  const ids = visible.length ? visible : ["codex", "claude"];
  const gauges = [];
  const entries = [];
  for (const id of ids) {
    const density = cardDensity[id] ?? "full";
    const state = providerStates.get(id) ?? "unknown";
    const quota = shownQuota(id);
    const remaining = density === "full" ? tightestRemainingPercent(id, quota) : null;
    const stale = remaining !== null && Boolean(quota?.stale);
    gauges.push({
      accent: BRAND_ACCENT[id] ?? providerAccent[id] ?? "#55b9ff",
      remaining,
      state,
      density,
      stale,
    });
    if (density !== "icon") {
      const shortName = (labels[id] ?? id).replace(/ Code$/, "").replace("ChatGPT ", "");
      entries.push({
        name: shortName,
        density,
        remaining,
        stale,
        age: readingAge(quota?.checked_at, Date.now() / 1000),
        activity: (stateLabels[state] ?? "Sem sinal").toLowerCase(),
      });
    }
  }
  return { gauges, tooltip: trayTooltip(entries) };
}

function updateBrandMark(gauges) {
  const mark = $(".brand-mark");
  if (!mark) return;
  // With a single monitor enabled the header keeps only the logo mark; the wordmark is hidden by CSS.
  const single = gauges.length === 1;
  document.body.classList.toggle("single-monitor", single);
  const brand = mark.closest(".brand");
  if (brand) brand.title = single ? "QuotaDesk" : "";
  const key = gauges.map((g) => `${g.accent}:${g.remaining == null ? "" : Math.round(g.remaining)}:${g.state}:${g.density}:${g.stale}`).join("|");
  if (key === lastBrandMarkKey) return;
  lastBrandMarkKey = key;
  const bars = gauges.map((g) => {
    const bar = document.createElement("i");
    bar.style.setProperty("--bar-accent", g.accent);
    if (g.density === "state") {
      bar.classList.add("is-state");
      const marker = document.createElement("span");
      marker.style.setProperty("--state-color", BRAND_STATE_COLOR[g.state] ?? BRAND_STATE_COLOR.unknown);
      bar.append(marker);
    } else if (g.density !== "icon" && g.remaining !== null) {
      const fill = document.createElement("span");
      const pct = Math.max(0, Math.min(100, g.remaining));
      fill.style.setProperty("--bar-fill", pct > 0 ? `${Math.max(5, Math.round(pct))}%` : "0%");
      fill.style.setProperty("--bar-color", g.stale ? "#686e96" : pct <= 10 ? "#ff486e" : g.accent);
      bar.append(fill);
    }
    return bar;
  });
  mark.replaceChildren(...bars);
}

function syncTrayIcon() {
  const { gauges, tooltip } = buildTrayGauges();
  updateBrandMark(gauges);
  const key = `${gauges.map((g) => `${g.accent}:${g.remaining == null ? "" : Math.round(g.remaining)}:${g.state}:${g.density}:${g.stale}`).join(";")}|${tooltip}`;
  if (key === lastTrayPayloadKey) return;
  lastTrayPayloadKey = key;
  const request = ++lastTrayRequest;
  void window.__TAURI__?.core?.invoke?.("set_tray_gauges", { gauges, tooltip })
    .catch(() => { if (request === lastTrayRequest) lastTrayPayloadKey = ""; });
}

function actionableQuotaError(providerId, rawError) {
  const reason = String(rawError ?? "").trim();
  if (providerId === "magnific" || /pausad/i.test(reason)) {
    return `${reason || "Integração pausada"} · Gerencie em Configurações › Contas`;
  }
  if (/F5|Configurações|Verificar|Reconecte|Atualizar/i.test(reason)) return reason;
  if (providerId === "openrouter" && /login/i.test(reason)) return `${reason} · Reconecte em Configurações › Contas`;
  return `${reason || "Sem leitura local"} · Pressione F5 ou abra Configurações › Contas`;
}

function formatStaleAgeText(quota, providerId, nowSeconds = Math.floor(Date.now() / 1000)) {
  const checkedAt = Number(quota?.checked_at) || validQuotaReadings.get(providerId) || 0;
  const age = checkedAt ? readingAge(checkedAt, nowSeconds) : "";
  const clock = checkedAt ? formatFreshnessTimestamp(checkedAt) : "";
  const short = age ? `Desatualizada ${age}` : "Desatualizada · idade desconhecida";
  const tooltip = clock
    ? `Última leitura válida às ${clock} (${age}). Pressione F5 para atualizar.`
    : "Leitura antiga sem horário registrado. Pressione F5 para atualizar.";
  return { short, tooltip };
}

function renderQuota(card, reading) {
  card.limits.replaceChildren();
  card.lastQuota = reading;
  const id = card.card.dataset.provider;
  const quota = shownQuota(id);
  if (id === "antigravity") renderGroupPicker(card, reading);
  const resetInfo = formatResetCredits(quota?.resets);
  if (card.resetBadge) {
    if (resetInfo && resetInfo.available > 0) {
      card.resetBadge.hidden = false;
      card.resetBadge.classList.remove("is-empty");
      card.resetBadge.textContent = resetInfo.badge;
      card.resetBadge.title = resetInfo.tooltip;
    } else if (resetInfo) {
      card.resetBadge.hidden = false;
      card.resetBadge.classList.add("is-empty");
      card.resetBadge.textContent = resetInfo.badge;
      card.resetBadge.title = resetInfo.tooltip;
    } else {
      card.resetBadge.hidden = true;
      card.resetBadge.textContent = "";
      card.resetBadge.title = "";
    }
  }
  const rawWindows = quota?.windows ?? [];
  const ownWindows = filterQuotaWindowsForProvider(id, rawWindows);
  const sortedWindows = ownWindows.length ? prioritizeQuotaWindows(ownWindows) : [];
  if (document.body.classList.contains("is-retro") && ownWindows.length) {
    // The retro look brings back the original card: one big window per card instead of stacked rows.
    card.limits.hidden = false;
    renderClassicBody(card, quota, ownWindows);
    applyCardFreshness(card, quota);
    syncTrayIcon();
    return;
  }
  const normalizedQuota = quota ? { ...quota, windows: sortedWindows } : quota;
  const presentedRows = buildQuotaRows(normalizedQuota, id);
  if (sortedWindows.length) {
    card.limits.hidden = false;
    for (const [index, source] of sortedWindows.entries()) {
      const window = presentedRows[index];
      const wKind = quotaWindowKind(source.label, source);
      const isMeteredApiCost = wKind === "api_cost" && source.group === "Anthropic API";
      const used = window.usedPercent;
      const isExpired = window.status === "expired";
      const isStale = window.status === "stale";
      const left = window.remainingPercent === null ? null : wholePercent(window.remainingPercent);
      const isExhausted = wKind !== "api_cost" && !isExpired && left === 0;
      const rowState = isExpired ? "expired" : isExhausted ? "exhausted" : window.status === "stale" ? "stale" : window.status === "partial" ? "partial" : "live";
      const row = document.createElement("div");
      row.className = `quota-row${window.status === "stale" ? " is-stale" : ""}${isExpired ? " is-expired" : ""}${window.status === "partial" ? " is-partial" : ""}${isExhausted ? " is-exhausted" : ""}${isMeteredApiCost ? " is-cost" : ""}`;
      row.dataset.quotaState = rowState;
      const heading = isMeteredApiCost
        ? createQuotaHeading(source.label || "Custo API", source.amount?.replace(/\s+gastos$/, "") ?? "--", "")
        : isExpired
          ? createQuotaHeading(source.label || "Uso", "Renovada", "")
          : createQuotaHeading(
            source.label || "Uso",
            used === null ? "--" : `${100 - left}%`,
            isExhausted ? (isStale ? "esgotada (antigo)" : "esgotada") : isStale ? "antigo" : "usado"
          );
      const track = document.createElement("div"); track.className = "quota-track";
      if (!isMeteredApiCost && !isExpired && used !== null) {
        track.setAttribute("role", "meter");
        track.setAttribute("aria-valuenow", String(used));
        track.setAttribute("aria-valuemin", "0");
        track.setAttribute("aria-valuemax", "100");
        track.setAttribute("aria-label", `${window.label}: ${isExhausted ? "esgotada (0% restante)" : `${100 - left}% usado`}${isStale ? ", leitura antiga" : ""}`);
      } else track.setAttribute("aria-hidden", "true");
      const fill = document.createElement("span"); fill.style.width = isMeteredApiCost || isExpired || used === null ? "0%" : used + "%"; track.append(fill);
      // Even-pace marker (WinForms): where usage would be if spent evenly across the window.
      const duration = windowDurationSeconds(source.label);
      if (duration && window.resetAt && window.status === "available") {
        const elapsed = 1 - (window.resetAt - Date.now() / 1000) / duration;
        if (elapsed > 0 && elapsed < 1) {
          const mark = document.createElement("i"); mark.className = "pace-mark"; mark.style.left = `${(elapsed * 100).toFixed(1)}%`;
          mark.title = `Ritmo uniforme: ${Math.round(elapsed * 100)}% da janela já passou`;
          track.append(mark);
        }
      }
      const footer = document.createElement("div"); footer.className = "quota-footer";
      const baseRemaining = isMeteredApiCost
        ? "Anthropic · 30 dias"
        : isExpired
          ? "aguardando leitura (F5)"
          : isExhausted
            ? (window.amount ?? (isStale ? "0% na última leitura" : "Esgotada · 0% restante"))
            : (window.amount ?? (window.remainingPercent === null ? window.resetHint : `${left}% restante`));
      const baseReset = isExpired
        ? ""
        : window.resetAt
          ? `renova em ${formatResetDuration(window.resetAt)}`
          : (wKind === "api_cost" ? "por uso" : wKind === "credits" ? "saldo" : "");
      const remaining = document.createElement("span"); remaining.textContent = baseRemaining;
      remaining.title = isExpired && used !== null ? `Ciclo anterior: ${used.toFixed(0)}% usado · pressione F5 para atualizar` : baseRemaining;
      const reset = document.createElement("span"); reset.textContent = baseReset;
      if (baseReset) reset.title = baseReset;
      footer.append(remaining, reset); row.append(heading, track, footer); card.limits.append(row);
      if (window.status !== "missing" && window.detailText) {
        row.setAttribute("role", "button"); row.tabIndex = 0;
        // A button hides the roles inside it, so its own name carries the reading.
        const nameRow = (...details) => row.setAttribute("aria-label",
          `${[heading.textContent, ...details].filter(Boolean).join(", ")}. Alternar detalhe de renovação e ritmo`);
        nameRow(baseRemaining, baseReset);
        row.setAttribute("aria-pressed", "false");
        const toggleDetail = () => {
          const showing = row.dataset.detailOpen !== "true";
          row.dataset.detailOpen = String(showing);
          row.classList.toggle("is-detail-open", showing);
          remaining.textContent = showing ? window.detailText : baseRemaining;
          remaining.title = remaining.textContent;
          reset.textContent = showing ? "" : baseReset;
          row.setAttribute("aria-pressed", String(showing));
          nameRow(remaining.textContent, reset.textContent);
        };
        row.addEventListener("click", toggleDetail);
        row.addEventListener("keydown", (event) => {
          if (event.key === "Enter" || event.key === " ") { event.preventDefault(); toggleDetail(); }
        });
      }
    }
    if (["magnific", "openrouter"].includes(id) && sortedWindows.length < 2) appendCreditPacePlaceholder(card.limits, quota.demo_pace);
    // Out of date or with a warning, the line goes to it; the resets stay on the card's badge.
    if (resetInfo && !quota.stale && !quota.error) {
      const resetRow = document.createElement("div");
      resetRow.className = `quota-resets${resetInfo.available > 0 ? "" : " is-empty"}`;
      resetRow.title = resetInfo.tooltip;
      const left = document.createElement("span");
      left.textContent = resetInfo.available > 0 ? `↻ ${resetInfo.countLabel}` : resetInfo.countLabel;
      const right = document.createElement("span");
      right.textContent = resetInfo.expiryShort;
      resetRow.append(left, right);
      card.limits.append(resetRow);
    }
    card.limits.prepend(...quotaWarnings(id, quota));
  } else if (rawWindows.length) {
    card.limits.hidden = false;
    const row = document.createElement("div"); row.className = "quota-row is-unknown"; row.dataset.quotaState = "hidden";
    const heading = createQuotaHeading("Janelas", "ocultas", "");
    const track = document.createElement("div"); track.className = "quota-track"; track.setAttribute("aria-hidden", "true");
    const footer = document.createElement("div"); footer.className = "quota-footer";
    const info = document.createElement("span"); info.textContent = "Ajuste em Configurações ou no menu ⋯"; info.title = info.textContent;
    footer.append(info); row.append(heading, track, footer);
    card.limits.append(...quotaWarnings(id, quota), row);
  } else if (quota.error) {
    card.limits.hidden = false;
    if (quota.notice) card.limits.append(quotaNotice(quota.notice));
    const guidance = actionableQuotaError(id, quota.error);
    for (const [index, window] of presentedRows.entries()) {
      const row = document.createElement("div"); row.className = "quota-row is-unknown"; row.dataset.quotaState = "missing";
      const heading = createQuotaHeading(window.label, "--", "sem dados");
      const track = document.createElement("div"); track.className = "quota-track"; track.setAttribute("aria-hidden", "true");
      const fill = document.createElement("span"); fill.style.width = "0%"; track.append(fill);
      const footer = document.createElement("div"); footer.className = "quota-footer";
      const remaining = document.createElement("span");
      remaining.textContent = index === 0 ? guidance : "Sem leitura · pressione F5 para tentar";
      remaining.title = guidance;
      const reset = document.createElement("span"); reset.textContent = "";
      footer.append(remaining, reset); row.append(heading, track, footer); card.limits.append(row);
    }
    if (["magnific", "openrouter"].includes(id)) appendCreditPacePlaceholder(card.limits);
  } else {
    card.limits.hidden = false;
    const placeholders = ["codex", "claude", "kimi", "opencode"].includes(id)
      ? [showFiveHour ? "5 HORAS" : null, showWeekly ? "SEMANAL" : null].filter(Boolean)
      : [id === "magnific" || id === "openrouter" ? (creditDisplayMode === "api_cost" ? "CUSTO API" : "CRÉDITOS") : "LIMITES"];
    for (const label of placeholders) {
      const row = document.createElement("div"); row.className = "quota-row is-unknown"; row.dataset.quotaState = "missing";
      const heading = createQuotaHeading(label, "--", "sem dados");
      const track = document.createElement("div"); track.className = "quota-track"; track.setAttribute("aria-hidden", "true");
      const fill = document.createElement("span"); fill.style.width = "0%"; track.append(fill);
      const footer = document.createElement("div"); footer.className = "quota-footer";
      const remaining = document.createElement("span");
      remaining.textContent = "Sem dados · conecte em Configurações › Contas";
      remaining.title = remaining.textContent;
      const reset = document.createElement("span"); reset.textContent = "";
      footer.append(remaining, reset); row.append(heading, track, footer); card.limits.append(row);
    }
    if (["magnific", "openrouter"].includes(id)) appendCreditPacePlaceholder(card.limits);
  }
  if (id === "antigravity" && !rawWindows.length && !uiDemoMode) card.limits.append(antigravityRetryButton());
  applyCardFreshness(card, quota);
  syncTrayIcon();
}
/** What is wrong with a reading that has windows, even when the filters hide all of them. */
function quotaWarnings(id, quota) {
  const warnings = quota.notice ? [quotaNotice(quota.notice)] : [];
  if (quota.stale) {
    const age = formatStaleAgeText(quota, id);
    const line = quotaNotice(age.short);
    line.title = age.tooltip;
    warnings.push(line);
  } else if (quota.error) warnings.push(quotaNotice(quota.error));
  return warnings;
}
/** Said whatever the age or the outcome of the reading. */
function quotaNotice(text) {
  const notice = document.createElement("small");
  notice.className = "quota-stale";
  notice.textContent = `⚠ ${text}`;
  notice.title = text;
  return notice;
}
function createQuotaHeading(label, value, captionText = "usado") {
  const heading = document.createElement("div"); heading.className = "quota-heading";
  const title = document.createElement("strong"); title.textContent = label; title.title = label;
  const used = document.createElement("span"); used.className = "quota-used";
  if (captionText) {
    const caption = document.createElement("small"); caption.textContent = captionText;
    used.append(caption);
  }
  const amount = document.createElement("strong"); amount.textContent = value;
  used.append(amount); heading.append(title, used);
  return heading;
}
function formatResetDuration(resetAt) {
  const minutes = Math.max(0, Math.round((resetAt * 1000 - Date.now()) / 60000));
  const days = Math.floor(minutes / 1440), hours = Math.floor((minutes % 1440) / 60), remainder = minutes % 60;
  if (days) return `${days}d ${hours}h`;
  if (hours) return `${hours}h ${remainder}min`;
  return `${remainder}min`;
}
function appendCreditPacePlaceholder(container, pace = null) {
  const row = document.createElement("div"); row.className = `quota-row quota-pace${pace ? "" : " is-unknown"}`;
  row.append(createQuotaHeading("RITMO", pace?.value ?? "--/dia"));
  const track = document.createElement("div"); track.className = "quota-track"; track.setAttribute("aria-hidden", "true");
  const fill = document.createElement("span"); fill.style.width = `${pace?.percent ?? 0}%`; track.append(fill);
  const footer = document.createElement("div"); footer.className = "quota-footer"; footer.textContent = pace?.detail ?? "Histórico de ritmo indisponível";
  row.append(track, footer); container.append(row);
}
function applyDemoData() {
  const now = Math.floor(Date.now() / 1000);
  weatherSnapshot = { city: "São Paulo, SP", weather_code: 3, cloud_cover: 78, temperature_c: 22, sunrise: "2026-11-26T05:12", sunset: "2026-11-26T18:18", observed_at: "simulado" };
  const hours = (value) => value * 3600, days = (value) => value * 86400;
  const quota = (rows, extra = {}) => ({
    windows: rows.map(([label, used, reset, amount]) => ({ label, used_percent: used, resets_at: reset ? now + reset : null, ...(amount ? { amount } : {}) })),
    ...extra,
  });
  const data = {
    codex: quota([["5 HORAS", 7, hours(3) + 24 * 60], ["SEMANAL", 16, days(6) + hours(11)]]),
    claude: quota([["5 HORAS", 2, hours(4) + 38 * 60], ["SEMANAL", 87, days(3) + hours(22)]]),
    magnific: quota([["CRÉDITOS", 48, 0, "23.400 disponíveis de 45.000"]], {
      demo_pace: { value: "~1.665/dia", percent: 50, detail: "acaba em ~13d 16h (10/12)" },
    }),
    antigravity: quota([["GEMINI · SEMANAL", 30, days(6) + hours(23)]]),
    figma: quota([["SERVIÇO", 0, 0, "Operacional (simulado)"]]),
    openrouter: quota([["CRÉDITOS", 42, days(23), "Saldo de demonstração"]]),
  };
  providerStates = new Map([["codex", "idle"], ["claude", "idle"], ["magnific", "idle"], ["antigravity", "working"], ["figma", "idle"], ["openrouter", "idle"]]);
  render();
  for (const [id, item] of providerCards) {
    item.detail.textContent = "Dados demonstrativos · sem consulta ao provider";
    item.detail.title = "Amostra sintética local";
    item.card.title = "Demonstração: valores fictícios";
    renderQuota(item, data[id]);
  }
}
async function refreshMcpQuota(providerId) {
  if (uiDemoMode) return;
  if (providerId === "magnific") {
    const paused = providerCards.get(providerId);
    if (paused) showQuotaReadFailure(paused, "Integração Magnific pausada");
    return;
  }
  const card = providerCards.get(providerId);
  if (!card) return;
  return readProvider(providerId, "mcp_quota", { providerId }, {
    show: (quota) => {
      renderQuota(card, quota);
      if (quota.windows?.length) {
        card.card.dataset.state = "idle";
        card.detail.textContent = quota.stale ? "Saldo desatualizado · mostrando a última leitura" : "Conta conectada · leitura somente de créditos";
      } else if (quota.error) {
        card.card.dataset.state = "unknown";
        card.detail.textContent = quota.error;
      }
    },
    fail: () => {
      card.card.dataset.state = "unknown";
      card.detail.textContent = "Não foi possível ler os créditos";
      showQuotaReadFailure(card, "Não foi possível ler os créditos");
    },
  });
}

async function refreshAntigravity(force = false) {
  if (uiDemoMode) return;
  const card = providerCards.get("antigravity");
  if (!card) return;
  return readProvider("antigravity", "antigravity_quota", { force }, {
    quotaOf: (snapshot) => snapshot.quota,
    show: (snapshot) => applyAntigravitySnapshot(card, snapshot),
    fail: () => {
      providerStates.set("antigravity", "unknown");
      card.card.dataset.state = "unknown";
      card.detail.textContent = "Estado local do Antigravity indisponível";
      showQuotaReadFailure(card, "Limites locais indisponíveis");
    },
  });
}

function groupForWindow(window) {
  if (window.group) return window.group;
  return window.label.includes(" · ") ? window.label.split(" · ", 1)[0] : window.label;
}

const quotaGroups = (quota) => [...new Set((quota?.windows ?? []).map(groupForWindow))];

/** The part of the reading that is on the card: one group at a time on Antigravity. */
function shownQuota(id) {
  const quota = providerCards.get(id)?.lastQuota;
  const groups = id === "antigravity" ? quotaGroups(quota) : [];
  if (!groups.length) return quota;
  const selected = groups.includes(antigravityGroup) ? antigravityGroup : groups[0];
  return { ...quota, windows: quota.windows.filter((window) => groupForWindow(window) === selected) };
}

function selectAntigravityGroup(group) {
  antigravityGroup = group;
  if (!preferencesLoaded || antigravityGroup === lastPersistedAntigravityGroup) return;
  lastPersistedAntigravityGroup = antigravityGroup;
  void window.__TAURI__.core.invoke("set_antigravity_group", { group: antigravityGroup }).catch(() => {});
}

function applyAntigravitySnapshot(card, snapshot) {
  providerStates.set("antigravity", snapshot.activity_state);
  card.card.dataset.state = snapshot.activity_state;
  card.detail.textContent = snapshot.activity_detail;
  const windows = snapshot.quota.windows ?? [];
  const groups = quotaGroups(snapshot.quota);
  let group = antigravityGroup;
  if (Date.now() - lastManualGroupStep >= 30 * 60 * 1000) {
    // The card follows the group in use, until someone picks one.
    const previous = new Map((card.lastQuota?.windows ?? []).map((window) => [window.label, window.used_percent]));
    const increased = windows
      .filter((window) => previous.has(window.label) && window.used_percent > previous.get(window.label) + 0.05)
      .sort((left, right) => right.used_percent - left.used_percent)[0];
    if (increased) group = groupForWindow(increased);
  }
  if (groups.length) selectAntigravityGroup(groups.includes(group) ? group : groups[0]);
  renderQuota(card, snapshot.quota);
}

function renderGroupPicker(card, quota) {
  const groups = quotaGroups(quota);
  card.groupPicker.hidden = groups.length < 2;
  const selected = groups.includes(antigravityGroup) ? antigravityGroup : groups[0] ?? "";
  card.groupLabel.textContent = groups.length ? `${selected} (${groups.indexOf(selected) + 1}/${groups.length})` : "";
  card.groupLabel.title = selected;
}

function antigravityRetryButton() {
  const retry = document.createElement("button");
  retry.type = "button";
  retry.className = "welcome-mini-btn";
  retry.textContent = "Tentar novamente";
  retry.addEventListener("click", async () => {
    retry.disabled = true;
    retry.textContent = "Consultando…";
    await refreshAntigravity(true);
  });
  return retry;
}

function stepAntigravityGroup(step) {
  const card = providerCards.get("antigravity");
  const groups = quotaGroups(card?.lastQuota);
  if (groups.length < 2) return;
  const index = Math.max(0, groups.indexOf(antigravityGroup));
  lastManualGroupStep = Date.now();
  selectAntigravityGroup(groups[(index + step + groups.length) % groups.length]);
  renderQuota(card, card.lastQuota);
}

function orderedPanelTuringCandidates() {
  return buildMonitorModel(order.map((id) => ({ id, label: labels[id] })), {
    provider_order: providerOrder,
    visible_providers: visibleProviders,
  }, 3).visibleProviders.map((provider) => provider.selectedMember.id);
}

function visibleTuringProviders() {
  return resolveTuringProviders(orderedPanelTuringCandidates(), turingVisibleProviders);
}

function turingPagesCount() {
  return turingPageCount(visibleTuringProviders().length, turingProvidersPerPage);
}

function turingWeatherKind(snapshot) {
  if (!snapshot) return "sun";
  const code = snapshot.weather_code;
  if (code >= 95) return "storm";
  if ((code >= 51 && code <= 67) || (code >= 80 && code <= 82)) return "rain";
  if (code >= 1 && code <= 48) return "cloud";
  return "sun";
}

function drawTuringWeatherIcon(ctx, kind, x, y, size) {
  ctx.save();
  ctx.translate(x, y);
  const s = size / 16;
  ctx.scale(s, s);
  if (kind === "sun") {
    ctx.fillStyle = "#ffbe3b";
    ctx.beginPath();
    ctx.arc(8, 8, 3.6, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#ffbe3b";
    ctx.lineWidth = 1.4;
    for (let i = 0; i < 8; i++) {
      const a = (i * Math.PI) / 4;
      ctx.beginPath();
      ctx.moveTo(8 + Math.cos(a) * 5.2, 8 + Math.sin(a) * 5.2);
      ctx.lineTo(8 + Math.cos(a) * 7.2, 8 + Math.sin(a) * 7.2);
      ctx.stroke();
    }
  } else {
    ctx.fillStyle = "#cbd5e1";
    ctx.beginPath();
    ctx.arc(6.2, 7.5, 3.3, 0, Math.PI * 2);
    ctx.arc(10.2, 7.0, 3.8, 0, Math.PI * 2);
    ctx.arc(12.6, 8.3, 2.3, 0, Math.PI * 2);
    ctx.fillRect(4.2, 7.8, 9.6, 3.1);
    ctx.fill();
    if (kind === "rain" || kind === "storm") {
      ctx.strokeStyle = "#55b9ff";
      ctx.lineWidth = 1.4;
      ctx.lineCap = "round";
      for (const rx of kind === "storm" ? [4.5, 11.5] : [5, 8, 11]) {
        ctx.beginPath();
        ctx.moveTo(rx, 12.0);
        ctx.lineTo(rx - 0.9, 14.8);
        ctx.stroke();
      }
    }
    if (kind === "storm") {
      ctx.fillStyle = "#ffd43b";
      ctx.beginPath();
      ctx.moveTo(8.8, 10.6);
      ctx.lineTo(6.6, 13.4);
      ctx.lineTo(8.3, 13.4);
      ctx.lineTo(7.3, 15.8);
      ctx.lineTo(10.4, 12.6);
      ctx.lineTo(8.6, 12.6);
      ctx.closePath();
      ctx.fill();
    }
  }
  ctx.restore();
}

function drawTuringFreshnessLed(ctx, x, y, freshness) {
  ctx.save();
  ctx.fillStyle = "#080a10";
  ctx.fillRect(x, y, 6, 6);
  ctx.fillStyle = freshness === "live" ? "#22c55e" : freshness === "stale" ? "#ffbd60" : "#ef4444";
  ctx.fillRect(x + 1, y + 1, 4, 4);
  ctx.restore();
}

function overallTuringHealth(ids) {
  const states = ids.map((id) => providerFreshness.get(id) ?? "live");
  if (states.some((s) => s === "offline")) return "offline";
  if (states.some((s) => s === "stale")) return "stale";
  return "live";
}

function roundedRectPath(target, x, y, w, h, r) {
  const radius = Math.min(r, w / 2, h / 2);
  target.beginPath();
  target.moveTo(x + radius, y);
  target.arcTo(x + w, y, x + w, y + h, radius);
  target.arcTo(x + w, y + h, x, y + h, radius);
  target.arcTo(x, y + h, x, y, radius);
  target.arcTo(x, y, x + w, y, radius);
  target.closePath();
}

function turingShortName(id) {
  return (labels[id] ?? id).replace("ChatGPT ", "").replace("Google ", "").replace(" Code", "").replace(" Agent", "");
}

function turingConsumptionColor(used, stale, valid = true) {
  if (!valid) return "#686e96";
  const base = used >= 100 ? [240, 36, 56] : used >= 90 ? [255, 72, 110] : used >= 70 ? [255, 190, 70] : [46, 230, 196];
  return stale ? rgb(mix(base, [104, 110, 150], 0.55)) : rgb(base);
}

function turingRowsForProvider(id) {
  const quota = shownQuota(id);
  const filtered = filterQuotaWindowsForProvider(id, quota?.windows ?? []);
  const rows = [];
  const five = filtered.find((w) => quotaWindowKind(w.label, w) === "five_hour");
  const week = filtered.find((w) => quotaWindowKind(w.label, w) === "weekly");
  const credits = filtered.find((w) => quotaWindowKind(w.label, w) === "credits");
  const apiCost = filtered.find((w) => quotaWindowKind(w.label, w) === "api_cost");
  if (five) rows.push({ tag: "5H", longTag: "5 HORAS", kind: "five_hour", window: five });
  if (week) rows.push({ tag: "SEM", longTag: "SEMANAL", kind: "weekly", window: week });
  if (credits) rows.push({ tag: "SALDO", longTag: "CRÉDITOS", kind: "credits", window: credits });
  if (apiCost) rows.push({ tag: "API", longTag: "CUSTO API", kind: "api_cost", window: apiCost });
  if (!rows.length && filtered[0]) {
    const first = filtered[0];
    const name = (first.group ?? first.label ?? "COTA").toUpperCase();
    rows.push({ tag: name.slice(0, 5), longTag: name.slice(0, 9), kind: "other", window: first });
  }
  return { quota, rows: rows.slice(0, 2) };
}

function drawTuringHeader(target, width, headerH, ids, compactHeader = false) {
  const pad = 6;
  // Brand tile (dual blue/orange bar inside crisp frame, like TrayIconRenderer.Logo)
  const logoSize = compactHeader ? 20 : 24;
  const lx = pad + 2, ly = Math.round((headerH - logoSize) / 2);
  target.fillStyle = "#111725";
  target.strokeStyle = "#e8eef8";
  target.lineWidth = 1.6;
  roundedRectPath(target, lx, ly, logoSize, logoSize, 4);
  target.fill();
  target.stroke();
  const barW = Math.floor((logoSize - 8) / 2);
  target.fillStyle = "#249eff";
  target.fillRect(lx + 3, ly + 3, barW, logoSize - 6);
  target.fillStyle = "#ff6b16";
  target.fillRect(lx + logoSize - 3 - barW, ly + 3, barW, logoSize - 6);

  // Wordmark: QUOTA DESK
  const textX = lx + logoSize + 7;
  target.font = `bold ${compactHeader ? 13 : 15}px "Exo 2", "Segoe UI", sans-serif`;
  target.textAlign = "left";
  target.textBaseline = "middle";
  target.fillStyle = "#f0f2f8";
  target.fillText("QUOTA", textX, headerH / 2 + 1);
  const quotaW = target.measureText("QUOTA").width;
  target.fillStyle = "#ff6c1c";
  target.fillText("DESK", textX + quotaW + 3, headerH / 2 + 1);

  // Right side: freshness LED + clock + weather icon + temperature (restored layout + time/temp improvements)
  const timeText = new Intl.DateTimeFormat("pt-BR", { hour: "2-digit", minute: "2-digit", hour12: false }).format(new Date());
  const tempText = weatherEnabled || uiDemoMode ? formatTemperature(weatherSnapshot?.temperature_c, weatherUnit) : "";
  const overallHealth = overallTuringHealth(ids);

  target.save();
  target.font = `bold ${compactHeader ? 11 : 12}px "JetBrains Mono", Consolas, monospace`;
  target.textAlign = "right";
  target.textBaseline = "middle";
  let cursorX = width - pad - 2;
  if (tempText) {
    target.fillStyle = "#eaf0fa";
    target.fillText(tempText, cursorX, headerH / 2 + 1);
    cursorX -= target.measureText(tempText).width + 4;
    const iconSize = compactHeader ? 13 : 14;
    drawTuringWeatherIcon(target, turingWeatherKind(weatherSnapshot), cursorX - iconSize, (headerH - iconSize) / 2, iconSize);
    cursorX -= iconSize + 7;
  }
  target.fillStyle = "#ff8a36";
  target.fillText(timeText, cursorX, headerH / 2 + 1);
  cursorX -= target.measureText(timeText).width + 9;
  drawTuringFreshnessLed(target, cursorX - 3, Math.round(headerH / 2 - 3), overallHealth);
  target.restore();

  target.fillStyle = "#262e44";
  target.fillRect(pad, headerH - 1, width - pad * 2, 1.5);
}

function drawTuringLoftStrip(target, rect, visibleIds, radius = 6) {
  const rooms = visibleIds.map((id) => manifest.providers.find((entry) => entry.id === id)).filter(Boolean);
  if (!rooms.length) return;
  const roomW = manifest.providers[1].room[1];
  const worldW = roomW * rooms.length;
  target.save();
  roundedRectPath(target, rect.x, rect.y, rect.w, rect.h, radius);
  target.clip();
  target.fillStyle = "#080a12";
  target.fillRect(rect.x, rect.y, rect.w, rect.h);

  // Preserve aspect ratio or crop smoothly when solo column is tall
  const srcAspect = worldW / manifest.height;
  const dstAspect = rect.w / rect.h;
  let scale, offsetX = 0, offsetY = 0;
  if (dstAspect < srcAspect * 0.85) {
    scale = rect.h / manifest.height;
    offsetX = (rect.w - worldW * scale) / 2;
  } else {
    scale = rect.w / worldW;
    offsetY = Math.round((rect.h - manifest.height * scale) * 0.6);
  }

  target.save();
  target.translate(rect.x + offsetX, rect.y + offsetY);
  target.scale(scale, scale);
  drawSceneSky(target, worldW, manifest.height, weatherTick);
  target.imageSmoothingEnabled = false;
  rooms.forEach((room, slot) => {
    const destX = slot * roomW;
    const sourceX = room.room[0];
    target.drawImage(plate, sourceX * 2, 0, roomW * 2, manifest.height * 2, destX, 0, roomW, manifest.height);
    const id = room.id;
    const state = providerStates.get(id) ?? "unknown";
    const freshness = providerFreshness.get(id) ?? "live";
    if (room.screen) {
      const [sx, sy, sw, sh] = room.screen;
      paintMonitorScreen(target, destX + sx - sourceX, sy, sw, sh, id, state, monitorFrame + slot * 5, freshness);
    }
    const pose = personaPose(id, state, slot, turingFrame);
    const sprite = sprites.get(`${id}:${pose}`) || sprites.get(`${id}:type-a`);
    if (sprite) {
      const w = sprite.width * room.spriteScale, h = sprite.height * room.spriteScale;
      const sx = destX + room.seat - sourceX;
      target.drawImage(sprite, sx - w / 2, manifest.floorY - h, w, h);
    }
    if (room.head) {
      const hx = destX + room.head[0] - sourceX, hy = room.head[1];
      if (pose === "sleep") drawSleepZzz(target, hx + 24, hy + 10, turingFrame + slot * 7, 2.6);
      else if (pose === "wait") drawThinkingBubble(target, hx + 26, hy - 8, turingFrame + slot * 2, providerAccent[id] ?? "#55b9ff", 1);
    }
    drawTuringFreshnessLed(target, destX + 8, 8, freshness);
  });
  flashScene(target, worldW, manifest.height);
  target.restore();
  target.restore();

  target.strokeStyle = "#262e44";
  target.lineWidth = 1.5;
  roundedRectPath(target, rect.x, rect.y, rect.w, rect.h, radius);
  target.stroke();
}

function drawTuringLogo(target, id, x, y, size) {
  target.save();
  roundedRectPath(target, x, y, size, size, 5);
  target.fillStyle = "#f8f8f8";
  target.fill();
  target.clip();
  const img = logos.get(id);
  if (img) target.drawImage(img, x + 2, y + 2, size - 4, size - 4);
  target.restore();
}

function drawTuringFooter(target, width, height, footerH, pageIndex, totalVisible, shownCount) {
  if (!footerH || totalVisible <= turingProvidersPerPage) return;
  const pages = turingPageCount(totalVisible, turingProvidersPerPage);
  const fy = height - footerH + 5;
  target.save();
  target.font = '700 10.5px "JetBrains Mono", Consolas, monospace';
  target.fillStyle = "#c8d3e8";
  target.textAlign = "left";
  target.textBaseline = "middle";
  const start = pageIndex * turingProvidersPerPage + 1;
  const end = Math.min(totalVisible, start + Math.max(1, shownCount) - 1);
  target.fillText(start === end ? `${start}/${totalVisible}` : `${start}-${end}/${totalVisible}`, 8, fy + 3);

  const spacing = 12, dotR = 3.2;
  const dx = (width - (pages - 1) * spacing) / 2;
  for (let p = 0; p < pages; p++) {
    target.fillStyle = p === pageIndex ? "#f4f8ff" : "#5e6a88";
    target.beginPath();
    target.arc(dx + p * spacing, fy + 3, dotR, 0, Math.PI * 2);
    target.fill();
  }

  if (turingPageSeconds > 0 && turingShowPersonas && (animatePersonas || animateMonitors)) {
    const barW = 54, barX = width - 8 - barW;
    target.fillStyle = "#1e2436";
    target.fillRect(barX, fy + 1, barW, 3);
    const stepFrames = Math.max(8, turingPageSeconds * 8);
    const progress = ((turingFrame % stepFrames) + 1) / stepFrames;
    target.fillStyle = "#9fb0d4";
    target.fillRect(barX, fy + 1, Math.round(barW * progress), 3);
  }
  target.restore();
}

function drawTuringQuotaRow(target, area, row, stale, typography, now) {
  const w = row.window;
  const wKind = quotaWindowKind(w.label, w);
  const isMeteredApi = wKind === "api_cost" && w.group === "Anthropic API";
  const expired = Number.isFinite(w.resets_at) && w.resets_at <= now;
  const used = Math.round(Math.max(0, Math.min(100, Number(w.used_percent) || 0)));
  const color = turingConsumptionColor(used, stale, !expired);

  target.save();
  const topBandH = Math.max(typography.labelFontPx + 2, typography.percentFontPx);
  const barGap = 3;
  const subGap = Math.max(3, Math.round(typography.subFontPx * 0.35));
  const totalH = topBandH + barGap + typography.barH + subGap + typography.subFontPx;
  const topPad = Math.max(2, Math.round((area.h - totalH) / 2));
  const topY = area.y + topPad;

  const labelText = area.w >= 130 ? row.longTag : row.tag;
  target.font = `700 ${typography.labelFontPx}px "JetBrains Mono", Consolas, monospace`;
  target.fillStyle = "#bfd0ea";
  target.textAlign = "left";
  target.textBaseline = "middle";
  const pctStr = expired ? "--" : isMeteredApi ? (w.amount?.replace(/\s+gastos$/, "") ?? "--") : `${used}%`;
  const pctFontPx = isMeteredApi ? Math.max(13, Math.round(typography.percentFontPx * 0.72)) : typography.percentFontPx;
  target.font = `700 ${pctFontPx}px "Exo 2", sans-serif`;
  const pctW = target.measureText(pctStr).width;

  target.font = `700 ${typography.labelFontPx}px "JetBrains Mono", Consolas, monospace`;
  target.fillText(labelText, area.x, topY + topBandH * 0.56, Math.max(30, area.w - pctW - 8));

  target.font = `700 ${pctFontPx}px "Exo 2", sans-serif`;
  target.fillStyle = stale ? "#b8c3dc" : used >= 90 ? "#ff5277" : "#f8fafc";
  target.textAlign = "right";
  target.textBaseline = "middle";
  target.fillText(pctStr, area.x + area.w, topY + topBandH * 0.5);

  const barY = topY + topBandH + barGap;
  const barH = typography.barH;
  target.fillStyle = "#192338";
  roundedRectPath(target, area.x, barY, area.w, barH, barH / 2);
  target.fill();
  if (!isMeteredApi && !expired && used > 0) {
    target.fillStyle = color;
    roundedRectPath(target, area.x, barY, Math.max(barH, (area.w * used) / 100), barH, barH / 2);
    target.fill();
  }
  const pace = !stale && !expired ? pacePercent(w) : null;
  if (pace !== null) {
    const mx = area.x + (area.w * pace) / 100;
    target.fillStyle = "#05080e";
    target.fillRect(mx - 2, barY - 2, 4, barH + 4);
    target.fillStyle = PACE_COLOR(used - pace);
    target.fillRect(mx - 1, barY - 1, 2, barH + 2);
  }

  const subY = Math.min(area.y + area.h - typography.subFontPx - 2, barY + barH + subGap);
  target.font = `600 ${typography.subFontPx}px "JetBrains Mono", Consolas, monospace`;
  target.textBaseline = "top";
  const leftText = isMeteredApi
    ? "Anthropic 30d"
    : w.amount
      ? w.amount
      : expired
        ? "aguardando"
        : `${Math.max(0, 100 - used)}% rest.`;
  const resetText = Number.isFinite(w.resets_at) && !expired
    ? (area.w >= 175 ? `renova ${formatResetDuration(w.resets_at)}` : formatResetDuration(w.resets_at))
    : pace !== null && area.w >= 190
      ? PACE_LABEL(used - pace)
      : "";

  if (resetText) {
    target.textAlign = "right";
    target.fillStyle = Number.isFinite(w.resets_at) && !expired ? "#b8c7e2" : PACE_COLOR(used - pace);
    const rightW = Math.min(area.w * 0.48, target.measureText(resetText).width);
    target.fillText(resetText, area.x + area.w, subY, rightW);
    target.textAlign = "left";
    target.fillStyle = stale || expired ? "#ffbe46" : "#dce6f8";
    target.fillText(leftText, area.x, subY, Math.max(32, area.w - rightW - 8));
  } else {
    target.textAlign = "left";
    target.fillStyle = stale || expired ? "#ffbe46" : "#dce6f8";
    target.fillText(leftText, area.x, subY, area.w);
  }
  target.restore();
}

function drawTuringCard(target, id, r, typography, now) {
  const accent = providerAccent[id] ?? "#55b9ff";
  const state = providerStates.get(id) ?? "unknown";
  const freshness = providerFreshness.get(id) ?? "live";
  const stale = freshness === "stale";
  const { quota, rows } = turingRowsForProvider(id);
  const density = cardDensity[id] ?? "full";

  target.save();
  roundedRectPath(target, r.x + 1, r.y + 1, r.w - 2, r.h - 2, 7);
  target.fillStyle = "#070d18";
  target.fill();
  target.strokeStyle = stale ? "#c99432" : accent;
  target.lineWidth = 2;
  target.stroke();

  if (density === "icon") {
    const s = Math.min(64, Math.min(r.w, r.h) - 20);
    drawTuringLogo(target, id, r.x + (r.w - s) / 2, r.y + (r.h - s) / 2, s);
    target.restore();
    return;
  }

  // Stale + idle/waiting is only a guess: draw the state in muted grey; the "ANTIGO" tag still flags the old reading.
  const mutedState = stale && (state === "idle" || state === "waiting");
  const dotColor = mutedState ? "#64748b" : stale ? "#ffbe46" : state === "working" ? "#3cffaa" : state === "waiting" ? "#ffbe46" : state === "idle" ? accent : "#7a86a8";
  const resetInfo = formatResetCredits(quota?.resets, now);
  const resetTag = resetInfo && resetInfo.available > 0
    ? (r.w >= 270 ? `↻ ${resetInfo.available} RESET${resetInfo.available > 1 ? "S" : ""}` : `↻ ${resetInfo.available}`)
    : "";
  const stateStr = statusPill(state) + (stale ? " · ANTIGO" : "");
  const logoSize = typography.logoSize;
  const logoY = r.y + Math.max(6, Math.round((typography.cardHeaderH - logoSize) / 2));
  drawTuringLogo(target, id, r.x + 8, logoY, logoSize);

  const textX = r.x + 8 + logoSize + 7;
  if (typography.inlineStatus) {
    const headerMidY = r.y + typography.cardHeaderH / 2;
    target.font = `700 ${typography.statusFontPx}px "JetBrains Mono", Consolas, monospace`;
    target.textAlign = "right";
    target.textBaseline = "middle";
    let rightEdge = r.x + r.w - 10;
    if (resetTag) {
      target.fillStyle = "#3cffaa";
      const rw = target.measureText(resetTag).width;
      target.fillText(resetTag, rightEdge, headerMidY);
      rightEdge -= rw + 10;
    }
    const statusW = target.measureText(stateStr).width;
    target.fillStyle = mutedState ? "#7f8ca3" : stale ? "#ffd078" : "#dce6f8";
    target.fillText(stateStr, rightEdge, headerMidY);
    target.fillStyle = dotColor;
    target.beginPath();
    target.arc(rightEdge - statusW - 7, headerMidY, 3.5, 0, Math.PI * 2);
    target.fill();

    target.font = `700 ${typography.nameFontPx}px "Exo 2", sans-serif`;
    target.fillStyle = "#f8fafc";
    target.textAlign = "left";
    target.fillText(turingShortName(id), textX, headerMidY, Math.max(40, rightEdge - statusW - 16 - textX));
  } else {
    target.font = `700 ${typography.nameFontPx}px "Exo 2", sans-serif`;
    target.fillStyle = "#f8fafc";
    target.textAlign = "left";
    target.textBaseline = "top";
    target.fillText(turingShortName(id), textX, r.y + 6, Math.max(40, r.x + r.w - 6 - textX));

    const statusY = r.y + 6 + typography.nameFontPx + 3;
    target.fillStyle = dotColor;
    target.beginPath();
    target.arc(textX + 3.5, statusY + typography.statusFontPx / 2, 3, 0, Math.PI * 2);
    target.fill();
    target.font = `700 ${typography.statusFontPx}px "JetBrains Mono", Consolas, monospace`;
    let availRight = r.x + r.w - 6;
    if (resetTag) {
      target.textAlign = "right";
      target.fillStyle = "#3cffaa";
      const rw = target.measureText(resetTag).width;
      target.fillText(resetTag, availRight, statusY);
      availRight -= rw + 6;
    }
    target.textAlign = "left";
    target.fillStyle = mutedState ? "#7f8ca3" : stale ? "#ffd078" : "#dce6f8";
    target.fillText(stateStr, textX + 10, statusY, Math.max(30, availRight - (textX + 10)));
  }

  if (density === "state") {
    target.restore();
    return;
  }

  const dividerY = r.y + typography.cardHeaderH;
  target.fillStyle = "#222f4a";
  target.fillRect(r.x + 8, dividerY, r.w - 16, 1.5);

  const body = computeCardBodyRect(r, typography.cardHeaderH);
  if (!rows.length) {
    target.font = `600 ${Math.max(11, typography.subFontPx + 1)}px "JetBrains Mono", Consolas, monospace`;
    target.textAlign = "left";
    target.textBaseline = "middle";
    target.fillStyle = quota?.windows?.length ? "#cbd5e1" : "#ffd078";
    const msg = quota?.windows?.length
      ? "Janelas ocultas"
      : id === "figma"
        ? "Status no Figma"
        : (quota?.error ?? "Sem leitura de cota");
    target.fillText(msg, body.x, body.y + body.h / 2, body.w);
    target.restore();
    return;
  }

  const singleRow = rows.length === 1;
  const rowTypography = singleRow ? computeCardTypography(r, turingTextScale, 1) : typography;
  const wide = !singleRow && rowTypography.wideSideBySide;
  const rowH = singleRow || wide ? body.h : body.h / 2;
  const colW = wide ? (body.w - 14) / 2 : body.w;
  rows.forEach((row, i) => {
    const area = wide
      ? { x: body.x + i * (colW + 14), y: body.y, w: colW, h: rowH }
      : { x: body.x, y: body.y + i * rowH, w: body.w, h: rowH };
    if (i > 0) {
      target.save();
      target.strokeStyle = "#24314c";
      target.setLineDash([3, 3]);
      target.beginPath();
      if (wide) { target.moveTo(area.x - 7, area.y + 4); target.lineTo(area.x - 7, area.y + area.h - 4); }
      else { target.moveTo(area.x, area.y - 1); target.lineTo(area.x + area.w, area.y - 1); }
      target.stroke();
      target.restore();
    }
    drawTuringQuotaRow(target, area, row, stale, rowTypography, now);
  });
  target.restore();
}

function renderTuringSurface(target, width, height, landscape, view, turingProviders) {
  const pageIds = sliceTuringPage(turingProviders, view, turingProvidersPerPage);
  const layout = computeTuringLayout({
    landscape,
    width,
    height,
    pageCount: pageIds.length,
    totalProviders: turingProviders.length,
    perPage: turingProvidersPerPage,
    showPersonas: turingShowPersonas,
    showHeader: turingShowHeader,
    textScale: turingTextScale,
    roomAspectWidth: manifest.providers[1].room[1],
    sceneHeight: manifest.height,
  });

  target.setTransform(1, 0, 0, 1, 0, 0);
  target.fillStyle = "#050a10";
  target.fillRect(0, 0, width, height);
  if (layout.headerH > 0) {
    drawTuringHeader(target, width, layout.headerH, pageIds, landscape);
  }
  if (layout.sceneRect && pageIds.length) {
    drawTuringLoftStrip(target, layout.sceneRect, pageIds, 6);
  }

  const now = Date.now() / 1000;
  if (!pageIds.length) {
    target.font = '600 13px "JetBrains Mono", Consolas, monospace';
    target.fillStyle = "#94a3b8";
    target.fillText("Sem provedores visíveis", layout.pad + 8, (layout.headerH || 12) + 28);
  } else {
    pageIds.forEach((id, i) => {
      drawTuringCard(target, id, layout.cardRects[i], layout.typography[i], now);
    });
  }
  drawTuringFooter(target, width, height, layout.footerH, view, turingProviders.length, pageIds.length);
}

function drawTuringFrame(view) {
  const turingProviders = visibleTuringProviders();
  if (turingLandscape) {
    renderTuringSurface(landscapeCtx, 480, 320, true, view, turingProviders);
    turingCtx.setTransform(1, 0, 0, 1, 0, 0);
    turingCtx.clearRect(0, 0, 320, 480);
    turingCtx.translate(320, 0);
    turingCtx.rotate(Math.PI / 2);
    turingCtx.drawImage(landscapeCanvas, 0, 0);
    turingCtx.setTransform(1, 0, 0, 1, 0, 0);
  } else {
    renderTuringSurface(turingCtx, 320, 480, false, view, turingProviders);
  }
}

async function pushTuringFrame(view = turingPage) {
  if (!turingActive()) return;
  if (turingFrameInFlight) { turingPushQueued = true; return; }
  const shouldSendUsb = turingEnabled && Date.now() >= turingRetryAfter;
  if (!shouldSendUsb && !turingSimulatorOpen) return;
  const turingProviders = visibleTuringProviders();
  const safePage = Math.max(0, Math.min(view, turingPagesCount() - 1));
  const ids = sliceTuringPage(turingProviders, safePage, turingProvidersPerPage);
  const states = ids.map((id) => providerStates.get(id) ?? "unknown");
  const freshnessStates = ids.map((id) => providerFreshness.get(id) ?? "live");
  const animationStep = turingShowPersonas && (animatePersonas || animateMonitors) ? Math.floor(turingFrame / 7) : 0;
  const now = new Date();
  const minuteKey = turingShowHeader ? `${now.getHours()}:${now.getMinutes()}` : "nohdr";
  const weatherKey = turingShowHeader && (weatherEnabled || uiDemoMode)
    ? [weatherSnapshot?.weather_code ?? null, formatTemperature(weatherSnapshot?.temperature_c, weatherUnit)]
    : null;
  const quotaKey = ids.map((id) => {
    const { quota, rows } = turingRowsForProvider(id);
    return [cardDensity[id] ?? "full", quota?.resets?.available ?? null, rows.map((r) => [r.tag, Math.round(Number(r.window.used_percent) || 0), r.window.amount ?? null, r.window.resets_at ?? null])];
  });
  const frameKey = JSON.stringify([
    safePage,
    turingLandscape,
    turingShowPersonas,
    turingProvidersPerPage,
    turingShowHeader,
    turingTextScale,
    turingPageSeconds,
    ids,
    states,
    freshnessStates,
    animationStep,
    minuteKey,
    weatherKey,
    showFiveHour,
    showWeekly,
    creditDisplayMode,
    quotaKey,
  ]);
  if (frameKey === lastTuringFrameKey) return;
  turingFrameInFlight = true;
  try {
    drawTuringFrame(safePage);
    if (turingSimulatorOpen) {
      const simDataUrl = turingLandscape ? landscapeCanvas.toDataURL("image/png") : turingCanvas.toDataURL("image/png");
      await window.__TAURI__.core.invoke("turing_simulator_frame", {
        dataUrl: simDataUrl,
        width: turingLandscape ? 480 : 320,
        height: turingLandscape ? 320 : 480,
        page: safePage + 1,
        totalPages: turingPagesCount(),
      }).catch(() => {});
    }
    if (shouldSendUsb) {
      try {
        const image = turingCanvas.toDataURL("image/png").split(",", 2)[1];
        await window.__TAURI__.core.invoke("turing_send_frame", { framePngBase64: image });
        $("#turing-toggle").title = "Tela Turing conectada · monitor auxiliar";
      } catch (error) {
        lastTuringFrameKey = null;
        turingRetryAfter = Date.now() + 5000;
        $("#turing-toggle").title = String(error);
        return;
      }
    }
    lastTuringFrameKey = frameKey;
  } finally {
    turingFrameInFlight = false;
    if (turingPushQueued) {
      turingPushQueued = false;
      void pushTuringFrame();
    }
  }
}

async function refreshTuringStatus() {
  try {
    const status = await window.__TAURI__.core.invoke("turing_screen_status");
    const button = $("#turing-toggle");
    button.textContent = turingEnabled ? "Ligado" : "Desligado";
    button.setAttribute("aria-pressed", String(turingEnabled));
    const statusLabel = $("#turing-status");
    if (statusLabel) statusLabel.textContent = status.connected ? `Conectada em ${status.port_name}`
      : status.port_name ? `Encontrada em ${status.port_name} · desligada`
        : status.supported ? "Nenhuma tela USB encontrada" : "Saída indisponível neste sistema";
    button.title = status.connected ? `Conectada em ${status.port_name} · somente escritórios voxel`
      : status.port_name ? `Tela Turing encontrada em ${status.port_name}`
        : status.supported ? "Tela Turing não encontrada" : "Saída Turing indisponível neste sistema";
  } catch {}
}

$("#turing-rescan").addEventListener("click", async () => {
  const button = $("#turing-rescan"), statusLabel = $("#turing-status");
  button.disabled = true;
  lastTuringFrameKey = null;
  turingRetryAfter = 0;
  statusLabel.textContent = "Procurando a tela USB…";
  try {
    const status = await window.__TAURI__.core.invoke("turing_rescan");
    statusLabel.textContent = status.connected ? `Conectada em ${status.port_name}`
      : status.port_name ? `Encontrada em ${status.port_name} · desligada`
        : status.supported ? "Nenhuma tela USB encontrada" : "Saída indisponível neste sistema";
    if (turingEnabled) {
      await pushTuringFrame();
      await refreshTuringStatus();
    }
  } catch (error) {
    statusLabel.textContent = `Falha ao procurar: ${sanitizeUserError(error, "verifique o cabo USB e tente de novo.")}`;
  } finally { button.disabled = false; }
});
$("#turing-sim-open")?.addEventListener("click", async () => {
  try {
    await window.__TAURI__.core.invoke("open_turing_simulator");
    if (!turingSimulatorOpen) {
      turingSimulatorOpen = true;
      scheduleTuringPaging();
    }
    lastTuringFrameKey = null;
    await pushTuringFrame();
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível abrir a prévia: ${sanitizeUserError(error, "tente novamente.")}`;
  }
});

$("#turing-toggle").addEventListener("click", async () => {
  try {
    turingEnabled = await window.__TAURI__.core.invoke("set_turing_enabled", { enabled: !turingEnabled });
    scheduleTuringPaging();
    if (turingEnabled) { turingRetryAfter = 0; lastTuringFrameKey = null; }
    $("#turing-toggle").setAttribute("aria-pressed", String(turingEnabled));
    await refreshTuringStatus();
    if (turingEnabled) await pushTuringFrame();
  } catch (error) { $("#turing-toggle").title = sanitizeUserError(error, "Não foi possível alterar a tela USB."); }
});

let connectionCatalog = [], connections = [], editingConnection = null;
const connectionDialog = $("#connections-dialog");
const connectionStatus = $("#connections-status");
const accountsStatus = $("#accounts-status");
const accountMenu = $("#account-menu");
const updatableProviders = new Set(["codex", "claude", "antigravity", "opencode"]);
/** What the button of an account says while something is being done with it. */
const busyConnections = new Map();
let claudeT3SourceEnabled = false;
const connectionProvider = $("#connection-provider");
const connectionOption = $("#connection-option");
let confirmingRemoveId = null, nameEditedManually = false, returnToSettingsAfterEditor = false;
// A browser login can outlive the form that started it; it may only close that same form.
let editorSession = 0;
const supportsClaudeStatusLine = () => /Win|Mac/i.test(navigator.userAgentData?.platform ?? navigator.platform ?? "");
// Only the Windows package brings the reader that agents call.
const supportsAgentAccess = /Win/i.test(navigator.userAgentData?.platform ?? navigator.platform ?? "");
$("#agent-access").hidden = !supportsAgentAccess;

function setAccountsStatus(message, { warning = false } = {}) {
  if (!accountsStatus) return;
  accountsStatus.textContent = message || "";
  accountsStatus.classList.toggle("is-warning", Boolean(warning && message));
}

async function loadConnections() {
  const [catalog, list, t3Source] = await Promise.all([
    window.__TAURI__.core.invoke("connection_catalog"),
    window.__TAURI__.core.invoke("provider_connections"),
    window.__TAURI__.core.invoke("claude_t3_source_enabled").catch(() => false),
  ]);
  connectionCatalog = Array.isArray(catalog) ? catalog : [];
  connections = Array.isArray(list) ? list : [];
  claudeT3SourceEnabled = Boolean(t3Source);
  renderProviderConnectionSettings();
}

// The balance on screen belongs to the previous account from the moment the login changes.
function discardPreviousLogin() {
  setAccountsStatus("Troca de conta do OpenRouter em andamento…");
  forgetReading("openrouter", "Troca de conta em andamento. Acompanhe em Configurações › Contas");
}
void window.__TAURI__.event.listen("quotadesk:login-changing", discardPreviousLogin).catch(() => {});

function closeAccountMenu(restoreFocus = false) {
  if (!accountMenu) return;
  const opener = document.querySelector(".account-more-btn[aria-expanded='true']");
  accountMenu.hidden = true;
  accountMenu.replaceChildren();
  document.querySelectorAll(".account-more-btn[aria-expanded='true']").forEach((btn) => btn.setAttribute("aria-expanded", "false"));
  if (restoreFocus && opener?.isConnected) opener.focus();
}

function accountMenuItem(label, action, { checked = null, danger = false } = {}) {
  const item = document.createElement("button");
  item.type = "button";
  item.tabIndex = -1;
  item.setAttribute("role", checked === null ? "menuitem" : "menuitemcheckbox");
  if (checked !== null) item.setAttribute("aria-checked", String(checked));
  item.className = `card-menu-item${checked ? " is-checked" : ""}${danger ? " is-danger" : ""}`;
  item.textContent = label;
  item.addEventListener("click", () => { closeAccountMenu(false); void action(); });
  return item;
}

function openAccountMenu(connection, button) {
  if (!accountMenu) return;
  if (!accountMenu.hidden && accountMenu.dataset.connectionId === connection.id) {
    closeAccountMenu(true);
    return;
  }
  closeAccountMenu(false);
  const items = [];
  items.push(accountMenuItem("Editar conta", () => openAccountEditor(connection, { returnToSettings: true })));
  if (connection.providerId === "claude" && connection.optionId === "subscription") {
    items.push(accountMenuItem("Usar cota do T3 Code", async () => {
      const enabled = !claudeT3SourceEnabled;
      try {
        await changeAccount("claude", "set_claude_t3_source", { enabled });
        claudeT3SourceEnabled = enabled;
        renderProviderConnectionSettings();
        setAccountsStatus(enabled
          ? "Lendo as cotas que o perfil padrão do T3 Code salva neste computador."
          : "Voltamos a usar as fontes locais do Claude neste computador.");
        await refreshOneProvider("claude");
      } catch (error) {
        setAccountsStatus(sanitizeUserError(error, "Não foi possível alterar a fonte do Claude."), { warning: true });
      }
    }, { checked: claudeT3SourceEnabled }));
    if (supportsClaudeStatusLine()) {
      items.push(accountMenuItem("Configurar linha de status", async () => {
        try {
          const msg = await window.__TAURI__.core.invoke("configure_claude_status_line");
          setAccountsStatus(sanitizeUserError(msg, "Linha de status do Claude configurada."));
        } catch (error) {
          setAccountsStatus(sanitizeUserError(error, "Não foi possível configurar a linha de status do Claude."), { warning: true });
        }
      }));
    }
  }
  if (updatableProviders.has(connection.providerId) && connection.optionId === "subscription") {
    items.push(accountMenuItem("Atualizar instalação", () => void openProviderUpdateGuide(connection.providerId, accountsStatus)));
  }
  if (connection.providerId === "openrouter" && connection.optionId === "credits" && connection.hasSecret) {
    items.push(accountMenuItem("Trocar conta", () => void connectOpenRouterAccount(connection)));
  }
  items.push(accountMenuItem(connection.enabled ? "Desativar conta" : "Ativar conta", () => void toggleAccountEnabled(connection, !connection.enabled)));
  items.push(accountMenuItem("Remover conta", () => {
    confirmingRemoveId = connection.id;
    renderProviderConnectionSettings();
    const row = document.querySelector(`[data-connection-id="${connection.id}"]`);
    row?.querySelector(".is-confirming")?.focus();
  }, { danger: true }));

  accountMenu.replaceChildren(...items);
  accountMenu.dataset.connectionId = connection.id;
  accountMenu.hidden = false;
  button.setAttribute("aria-expanded", "true");
  const anchor = button.getBoundingClientRect();
  const box = accountMenu.getBoundingClientRect();
  const left = Math.min(Math.max(8, anchor.right - box.width), window.innerWidth - box.width - 8);
  const top = anchor.bottom + 6 + box.height > window.innerHeight - 8
    ? Math.max(8, anchor.top - box.height - 6)
    : anchor.bottom + 6;
  Object.assign(accountMenu.style, { left: `${left}px`, top: `${top}px` });
  accountMenu.querySelector("button:not(:disabled)")?.focus();
}

document.addEventListener("pointerdown", (event) => {
  if (accountMenu && !accountMenu.hidden && !accountMenu.contains(event.target) && !event.target.closest(".account-more-btn")) {
    closeAccountMenu(false);
  }
});
accountMenu?.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    closeAccountMenu(true);
    return;
  }
  if (event.key === "Tab") {
    closeAccountMenu(true);
    return;
  }
  const items = [...accountMenu.querySelectorAll("button:not(:disabled)")];
  const index = menuNavigationIndex(event.key, items.indexOf(document.activeElement), items.length);
  if (index < 0) return;
  event.preventDefault();
  items[index].focus();
});

async function toggleAccountEnabled(connection, nextEnabled) {
  try {
    await changeAccount(connection.providerId, "set_provider_connection_enabled", { id: connection.id, enabled: nextEnabled });
    await loadConnections();
    setAccountsStatus(nextEnabled ? `${connection.displayName} ativada.` : `${connection.displayName} desativada.`);
    void refreshAllProviders(false);
  } catch (error) {
    setAccountsStatus(sanitizeUserError(error, "Não foi possível atualizar a conta."), { warning: true });
  }
}

async function removeAccountConfirmed(connection) {
  confirmingRemoveId = null;
  try {
    await changeAccount(connection.providerId, "remove_provider_connection", { id: connection.id });
    await loadConnections();
    setAccountsStatus("Conta removida deste computador.");
    void refreshAllProviders(false);
  } catch (error) {
    setAccountsStatus(sanitizeUserError(error, "Não foi possível remover a conta."), { warning: true });
  }
}

/**
 * Keeps the button of an account busy, and gives the focus back to it only if nobody took it.
 * The same work never runs twice; another one, as a login during a slow reading, takes over.
 */
async function whileBusy(connection, label, work) {
  if (busyConnections.get(connection.id)?.label === label) return;
  const mine = { label };
  const primaryButton = () => document.querySelector(`[data-connection-id="${connection.id}"] .account-primary-btn`);
  const hadFocus = document.activeElement === primaryButton();
  busyConnections.set(connection.id, mine);
  syncAccountRows(connection.providerId);
  try {
    await work();
  } finally {
    if (busyConnections.get(connection.id) === mine) busyConnections.delete(connection.id);
    syncAccountRows(connection.providerId);
    refreshAgentAccess();
    if (hadFocus && settingsDialog.open && document.activeElement === document.body) primaryButton()?.focus();
  }
}

/** The amounts stay out of the message: it would outlive them. They are on the card. */
const loginOutcome = (result) => result?.windows?.length
  ? { connected: true, message: "Conta conectada. Credencial protegida neste computador." }
  : { connected: false, message: sanitizeUserError(result?.error, "Login concluído, mas o saldo não foi retornado. Tente verificar novamente.") };

const connectOpenRouterAccount = (connection) => whileBusy(connection, "Aguardando login…", async () => {
  const provider = connectionCatalog.find((item) => item.id === connection.providerId);
  setAccountsStatus(`Aguardando login do ${provider?.label ?? "OpenRouter"} no navegador…`);
  let outcome;
  try {
    outcome = loginOutcome(await window.__TAURI__.core.invoke("connect_provider", { id: connection.id }));
  } catch (error) {
    outcome = { connected: false, message: sanitizeUserError(error, "Não foi possível concluir o login no navegador.") };
  }
  setAccountsStatus(outcome.message, { warning: !outcome.connected });
  // Shows whichever account is in effect: the login may have failed before or after the change.
  await refreshMcpQuota(connection.providerId);
  await loadConnections().catch(() => {});
});

async function verifyConnectionById(connection) {
  const epoch = accountEpoch(connection.providerId);
  const result = await window.__TAURI__.core.invoke("verify_provider_connection", { id: connection.id });
  return epoch === accountEpoch(connection.providerId) ? result
    : { connected: false, message: "A conta mudou durante a verificação. Verifique de novo." };
}

// "Verificar agora": the app reads the account, and the card and the row show that same reading.
const verifyAndRefreshAccount = (connection) => whileBusy(connection, "Verificando…", async () => {
  const epoch = accountEpoch(connection.providerId);
  setAccountsStatus(`Consultando ${connection.displayName}…`);
  let message, warning = true;
  try {
    const result = await verifyConnectionById(connection);
    warning = !result?.connected;
    message = result?.connected ? `${connection.displayName}: leitura concluída.`
      : result?.stale ? `${connection.displayName}: só há uma leitura antiga por enquanto.`
      : sanitizeUserError(result?.message, "Não foi possível ler esta conta.");
  } catch (error) {
    message = sanitizeUserError(error, "Não foi possível consultar agora. Tente novamente.");
  }
  if (epoch !== accountEpoch(connection.providerId)) return;
  setAccountsStatus(message, { warning });
  await refreshOneProvider(connection.providerId, { force: false });
});

async function openProviderUpdateGuide(provider, status = accountsStatus) {
  try {
    await window.__TAURI__.core.invoke("open_provider_update_guide", { provider });
    if (status) status.textContent = "Abrimos o guia oficial para atualizar a ferramenta.";
  } catch (error) {
    if (status) status.textContent = sanitizeUserError(error, "Não foi possível abrir o guia de atualização.");
  }
}

function updateOptionFields() {
  const provider = connectionCatalog.find((item) => item.id === connectionProvider.value);
  const option = provider?.options?.find((item) => item.id === connectionOption.value);
  const state = editorFieldState({
    providerId: provider?.id,
    providerLabel: provider?.label,
    option,
    editing: editingConnection,
  });
  $("#workspace-field").hidden = !state.showWorkspace;
  $("#secret-field").hidden = !state.showSecret;
  // What was typed for another method must not go along unseen.
  if (!state.showWorkspace) $("#connection-workspace").value = "";
  if (!state.showSecret) $("#connection-secret").value = "";
  $("#connection-option-desc").textContent = state.description;
  if (!editingConnection && !nameEditedManually) {
    $("#connection-name").value = option?.label ?? provider?.label ?? "";
  }
  $("#save-connection").textContent = state.primaryLabel;
  $("#secret-hint").textContent = state.hint;
  $("#editor-provider-guide").textContent = state.guideLabel;
}
function updateOptionChoices(providerId, selectedId) {
  const provider = connectionCatalog.find((item) => item.id === providerId);
  connectionOption.replaceChildren();
  for (const option of provider?.options ?? []) {
    const item = document.createElement("option");
    item.value = option.id;
    item.textContent = `${option.label} · ${friendlyBillingLabel(option.billingMode)}`;
    connectionOption.append(item);
  }
  if (selectedId) connectionOption.value = selectedId;
  updateOptionFields();
}
async function openAccountEditor(existing = null, { providerId = null, optionId = null, returnToSettings = false } = {}) {
  closeAccountMenu(false);
  editorSession += 1;
  $("#save-connection").disabled = false;
  returnToSettingsAfterEditor = Boolean(returnToSettings);
  if (settingsDialog?.open) settingsDialog.close();
  if (!connectionDialog.open) connectionDialog.showModal();
  connectionStatus.textContent = "";
  try {
    if (!connectionCatalog.length) await loadConnections();
  } catch (error) {
    connectionStatus.textContent = sanitizeUserError(error, "Não foi possível carregar as opções de conta.");
    return;
  }
  editingConnection = existing;
  nameEditedManually = Boolean(existing);
  confirmingRemoveId = null;
  $("#connection-editor-title").textContent = existing ? "Editar conta" : "Adicionar conta";
  connectionProvider.replaceChildren();
  for (const provider of connectionCatalog) {
    const item = document.createElement("option");
    item.value = provider.id;
    item.textContent = panelProviderLabel(provider);
    connectionProvider.append(item);
  }
  connectionProvider.disabled = Boolean(existing);
  connectionProvider.value = existing?.providerId ?? providerId ?? connectionCatalog[0]?.id ?? "";
  updateOptionChoices(connectionProvider.value, existing?.optionId ?? optionId);
  connectionOption.disabled = Boolean(existing);
  if (existing) $("#connection-name").value = existing.displayName;
  $("#connection-account").value = existing?.accountLabel ?? "";
  $("#connection-workspace").value = existing?.workspaceId ?? "";
  $("#connection-secret").value = "";
  if (existing) $("#connection-name").focus();
  else connectionProvider.focus();
}
function closeAccountEditor(reopenSettings = returnToSettingsAfterEditor) {
  const shouldReturn = Boolean(reopenSettings);
  editorSession += 1;
  returnToSettingsAfterEditor = false;
  editingConnection = null;
  nameEditedManually = false;
  $("#connection-secret").value = "";
  if (connectionDialog.open) connectionDialog.close();
  keepEditorDraft(false);
  if (shouldReturn) void openSettings("conexoes");
}
$("#connection-name").addEventListener("input", () => { nameEditedManually = true; });
$("#editor-provider-guide").addEventListener("click", async () => {
  const topic = `connect-${connectionProvider.value || "add-provider"}`;
  try { await window.__TAURI__.core.invoke("open_guide", { topic }); }
  catch (error) { connectionStatus.textContent = sanitizeUserError(error, "Não foi possível abrir o guia."); }
});
connectionProvider.addEventListener("change", () => updateOptionChoices(connectionProvider.value));
connectionOption.addEventListener("change", updateOptionFields);
$("#cancel-connection").addEventListener("click", () => closeAccountEditor());
$("#close-connections").addEventListener("click", () => closeAccountEditor());
connectionDialog.addEventListener("cancel", (event) => {
  event.preventDefault();
  closeAccountEditor();
});
connectionDialog.addEventListener("close", () => {
  // The event comes some time after the closing: another form may be open by then.
  if (connectionDialog.open) return;
  keepEditorDraft(false);
  editingConnection = null;
  nameEditedManually = false;
  $("#connection-secret").value = "";
});

// The app reloads this page when it stops answering. What was being typed comes back, except the key.
const EDITOR_DRAFT_KEY = "quotadesk.editor.draft";
function keepEditorDraft(open = connectionDialog.open) {
  try {
    if (!open) { sessionStorage.removeItem(EDITOR_DRAFT_KEY); return; }
    sessionStorage.setItem(EDITOR_DRAFT_KEY, JSON.stringify({
      id: editingConnection?.id ?? null,
      providerId: connectionProvider.value,
      optionId: connectionOption.value,
      name: nameEditedManually ? $("#connection-name").value : null,
      account: $("#connection-account").value,
      workspace: $("#connection-workspace").value,
    }));
  } catch {}
}
connectionDialog.addEventListener("input", () => keepEditorDraft());
connectionDialog.addEventListener("change", () => keepEditorDraft());
function readEditorDraft() {
  try { return JSON.parse(sessionStorage.getItem(EDITOR_DRAFT_KEY)); } catch { return null; }
}
async function restoreEditorDraft(draft) {
  const existing = draft.id ? connections.find((connection) => connection.id === draft.id) : null;
  if (draft.id && !existing) { keepEditorDraft(false); return; }
  await openAccountEditor(existing, { providerId: draft.providerId, optionId: draft.optionId, returnToSettings: true });
  if (draft.name) { $("#connection-name").value = draft.name; nameEditedManually = true; }
  $("#connection-account").value = draft.account ?? "";
  if (!$("#workspace-field").hidden) $("#connection-workspace").value = draft.workspace ?? "";
  connectionStatus.textContent = `O painel foi recarregado. Recuperamos o que você digitou${$("#secret-field").hidden ? "." : ", menos a chave."}`;
}
$("#add-connection-quick")?.addEventListener("click", () => void openAccountEditor(null, { returnToSettings: true }));

const WELCOME_DISMISSED_KEY = "quotadesk.welcome.dismissed";
const welcomeDialog = $("#welcome-dialog");
const welcomeTitle = $("#welcome-title");
const welcomeSubtitle = $("#welcome-subtitle");
const welcomeToolsList = $("#welcome-tools-list");
const welcomeVerifyList = $("#welcome-verify-list");
const welcomeSummaryList = $("#welcome-summary-list");
const welcomeStatus = $("#welcome-status");
const welcomeBackBtn = $("#welcome-back");
const welcomeSkipBtn = $("#welcome-skip");
const welcomeNextBtn = $("#welcome-next");

const welcomeState = {
  step: 1,
  reopenMode: false,
  items: [],
  detection: new Map(),
  selectedIds: new Set(),
  results: new Map(),
  runToken: 0,
  elapsedTimer: null,
};

function createWelcomeLogo(providerId) {
  const logo = document.createElement("img");
  logo.className = "welcome-provider-logo";
  logo.src = `assets/logos/${providerId}.png`;
  logo.alt = "";
  logo.addEventListener("error", () => { logo.hidden = true; });
  return logo;
}

async function activateProviderConnection(provider, option, button, statusTarget, rerender) {
  if (option.requiresCredential || option.billingMode === "credits") {
    await openAccountEditor(null, { providerId: provider.id, optionId: option.id, returnToSettings: settingsDialog?.open });
    return;
  }
  if (button) button.disabled = true;
  if (statusTarget) statusTarget.textContent = `Conectando ${provider.label}…`;
  try {
    const existing = connections.find((item) => item.providerId === provider.id && item.optionId === option.id);
    if (existing) {
      await changeAccount(provider.id, "set_provider_connection_enabled", { id: existing.id, enabled: true });
    } else {
      await changeAccount(provider.id, "save_provider_connection", {
        connection: {
          id: crypto.randomUUID().replaceAll("-", ""),
          providerId: provider.id,
          optionId: option.id,
          displayName: option.label,
          billingMode: option.billingMode,
          enabled: true,
          accountLabel: null,
          workspaceId: null,
          endpoint: null,
        },
        secret: null,
      });
    }
    await loadConnections();
    if (typeof rerender === "function") rerender();
    if (statusTarget) {
      statusTarget.textContent = `${provider.label} conectado.`;
    }
    void refreshAllProviders(false);
  } catch (error) {
    if (statusTarget) statusTarget.textContent = sanitizeUserError(error, `Não foi possível conectar ${provider.label}.`);
    if (button) button.disabled = false;
  }
}

function stopWelcomeElapsedTimer() {
  if (welcomeState.elapsedTimer !== null) {
    clearInterval(welcomeState.elapsedTimer);
    welcomeState.elapsedTimer = null;
  }
}

// A live region repeats itself to screen readers when the same text is written again.
function setWelcomeStatus(message) {
  if (welcomeStatus.textContent !== message) welcomeStatus.textContent = message;
}

function syncWelcomeStepChrome() {
  const step = welcomeState.step;
  for (const el of document.querySelectorAll("[data-welcome-step]")) {
    el.hidden = Number(el.dataset.welcomeStep) !== step;
  }
  for (const li of document.querySelectorAll("[data-welcome-indicator]")) {
    const num = Number(li.dataset.welcomeIndicator);
    li.classList.toggle("is-done", num < step);
    if (num === step) li.setAttribute("aria-current", "step");
    else li.removeAttribute("aria-current");
  }
  if (step === 1) {
    welcomeTitle.textContent = "Quais ferramentas você usa?";
    welcomeSubtitle.textContent = "Marque as ferramentas que quer acompanhar neste computador. Somente leitura de cota, sem enviar prompts.";
    welcomeBackBtn.hidden = true;
    welcomeSkipBtn.hidden = false;
    welcomeSkipBtn.textContent = "Configurar depois";
    const count = welcomeState.selectedIds.size;
    const detecting = !welcomeState.items.length;
    welcomeNextBtn.textContent = detecting ? "Conectar ferramentas" : onboardingPrimaryLabel(count);
    welcomeNextBtn.disabled = count === 0;
    setWelcomeStatus(detecting
      ? "Conferindo as ferramentas deste computador…"
      : count === 0 ? "Marque ao menos uma ferramenta para continuar, ou escolha Configurar depois." : "");
  } else if (step === 2) {
    welcomeTitle.textContent = "Lendo suas cotas";
    welcomeSubtitle.textContent = "Algumas leituras podem levar até 1 minuto. Uma falha não impede continuar.";
    welcomeBackBtn.hidden = false;
    welcomeSkipBtn.hidden = false;
    welcomeSkipBtn.textContent = "Configurar depois";
    welcomeNextBtn.disabled = false;
    welcomeNextBtn.textContent = "Continuar";
    updateWelcomeStep2SummaryStatus();
  } else {
    welcomeTitle.textContent = "Tudo pronto";
    welcomeSubtitle.textContent = "Veja o resumo das ferramentas que vão aparecer no seu painel.";
    welcomeBackBtn.hidden = false;
    welcomeSkipBtn.hidden = true;
    welcomeNextBtn.disabled = false;
    welcomeNextBtn.textContent = "Abrir o painel";
    setWelcomeStatus("Você pode ajustar as contas depois em Configurações › Contas.");
  }
}

function renderWelcomeStep1() {
  welcomeToolsList.replaceChildren();
  for (const item of welcomeState.items) {
    const row = document.createElement("div");
    row.className = "welcome-tool-row";
    row.dataset.welcomeTool = item.id;

    const label = document.createElement("label");
    label.className = "welcome-tool-check";

    const checkbox = document.createElement("input");
    checkbox.type = "checkbox";
    checkbox.checked = welcomeState.selectedIds.has(item.id);
    checkbox.dataset.toolCheckbox = item.id;
    checkbox.addEventListener("change", () => {
      if (checkbox.checked) welcomeState.selectedIds.add(item.id);
      else welcomeState.selectedIds.delete(item.id);
      syncWelcomeStepChrome();
    });

    const text = document.createElement("span");
    text.className = "welcome-tool-text";
    const name = document.createElement("strong");
    name.className = "welcome-tool-name";
    name.textContent = item.label;
    const status = document.createElement("span");
    status.className = `welcome-tool-status is-${item.statusTone}`;
    status.textContent = item.statusText;
    text.append(name, status);

    label.append(checkbox, createWelcomeLogo(item.id), text);
    row.append(label);

    if (item.showGuide) {
      const guide = document.createElement("button");
      guide.type = "button";
      guide.className = "welcome-guide-btn";
      guide.textContent = "Ver guia";
      guide.setAttribute("aria-label", `Ver guia de instalação do ${item.label}`);
      guide.addEventListener("click", async () => {
        try { await window.__TAURI__.core.invoke("open_guide", { topic: `connect-${item.id}` }); }
        catch (error) { welcomeStatus.textContent = sanitizeUserError(error, "Não foi possível abrir o guia."); }
      });
      row.append(guide);
    }

    welcomeToolsList.append(row);
  }
  syncWelcomeStepChrome();
}

// Going back and forward again must reuse a connection still being saved, not create another.
const onboardingSaves = new Map();
function ensureOnboardingConnection(item) {
  if (!onboardingSaves.has(item.id)) {
    onboardingSaves.set(item.id, saveOnboardingConnection(item).finally(() => onboardingSaves.delete(item.id)));
  }
  return onboardingSaves.get(item.id);
}

async function saveOnboardingConnection(item) {
  // Only the method offered here: an API account turned off by the owner stays off.
  const ofMethod = connections.filter((conn) => conn.providerId === item.id && conn.optionId === item.option.id);
  const existing = ofMethod.find((conn) => conn.enabled) ?? ofMethod[0];
  if (existing) {
    if (!existing.enabled) {
      await changeAccount(item.id, "set_provider_connection_enabled", { id: existing.id, enabled: true });
      await loadConnections();
    }
    return connections.find((conn) => conn.id === existing.id) ?? existing;
  }
  const id = crypto.randomUUID().replaceAll("-", "");
  await changeAccount(item.id, "save_provider_connection", {
    connection: {
      id,
      providerId: item.id,
      optionId: item.option.id,
      displayName: item.label,
      billingMode: item.option.billingMode || (item.kind === "browser" ? "credits" : "subscription"),
      enabled: true,
      accountLabel: null,
      workspaceId: null,
      endpoint: null,
    },
    secret: null,
  });
  await loadConnections();
  return connections.find((conn) => conn.id === id)
    ?? connections.find((conn) => conn.providerId === item.id && conn.optionId === item.option.id)
    ?? { id, providerId: item.id, optionId: item.option.id, displayName: item.label };
}

function updateWelcomeStep2SummaryStatus() {
  if (welcomeState.step !== 2) return;
  const selected = welcomeState.items.filter((item) => welcomeState.selectedIds.has(item.id));
  const states = selected.map((item) => welcomeResult(item));
  const checking = states.filter((s) => s?.status === "checking").length;
  const waitingBrowser = states.filter((s) => s?.status === "waiting_browser").length;
  const ok = states.filter((s) => ["ok", "old"].includes(s?.status)).length;
  const errors = states.filter((s) => s?.status === "error").length;
  const toolsRead = selected.length === 1
    ? (ok ? "Ferramenta conectada" : "Nenhuma leitura ainda") : `${ok} de ${selected.length} ferramentas conectadas`;

  if (checking > 0) {
    setWelcomeStatus("Verificação em andamento. Algumas leituras podem levar até 1 minuto — você pode aguardar ou continuar.");
  } else if (waitingBrowser > 0 && errors === 0) {
    setWelcomeStatus(ok > 0
      ? `${toolsRead}. Você pode entrar no OpenRouter agora ou continuar sem ele.`
      : "Entre no navegador para conectar o OpenRouter ou clique em Continuar para seguir sem ele.");
  } else if (errors > 0) {
    setWelcomeStatus(`${toolsRead}. Você pode tentar de novo ou continuar assim mesmo.`);
  } else {
    setWelcomeStatus(`${toolsRead}.`);
  }
}

function welcomeCheckingText(item, startedAt) {
  const secs = Math.max(0, Math.floor((Date.now() - startedAt) / 1000));
  return item.kind === "browser" && !item.alreadyConnected
    ? `Aguardando login no navegador${secs >= 5 ? ` (${secs} s)` : ""}… Você pode continuar sem esperar.`
    : `Lendo cota${secs >= 5 ? ` (${secs} s · pode levar até 1 min)` : "… Pode levar até 1 minuto."}`;
}

/** Shows the time passing without redrawing the rows, which would drop a click or the keyboard focus. */
function startWelcomeElapsedTimer() {
  stopWelcomeElapsedTimer();
  welcomeState.elapsedTimer = window.setInterval(() => {
    const checking = welcomeState.items.filter((item) => welcomeState.results.get(item.id)?.status === "checking");
    if (welcomeState.step !== 2 || !welcomeDialog.open || !checking.length) return stopWelcomeElapsedTimer();
    for (const item of checking) {
      const message = welcomeVerifyList.querySelector(`[data-verify-tool="${item.id}"] .welcome-verify-msg`);
      if (message) message.textContent = welcomeCheckingText(item, welcomeState.results.get(item.id).startedAt);
    }
  }, 1000);
}

/** "5 horas: 35% usado · Semanal: 20% usado", from the reading of an account. */
function readingSummary(quota) {
  const now = Date.now() / 1000;
  return quota.windows.slice(0, 8).map((window) => {
    const label = window.group && !window.label.startsWith(window.group) ? `${window.group} · ${window.label}` : window.label;
    const renewed = Number.isFinite(window.resets_at) && window.resets_at <= now;
    return `${label}: ${renewed ? "renovada" : window.amount ?? `${100 - wholePercent(100 - window.used_percent)}% usado`}`;
  }).join(" · ");
}

/**
 * What the assistant says of a tool now. It keeps only the progress; once a check is `done`, the
 * result is the reading on the card, with `failure` explaining why there is none.
 */
function welcomeResult(item) {
  const kept = welcomeState.results.get(item.id);
  if (kept?.status !== "done") return kept;
  const connection = connections.find((entry) => entry.id === kept.connectionId);
  const quota = connection?.enabled ? accountReading(connection, providerCards.get(item.id)?.lastQuota) : null;
  const state = quotaReadingState(quota);
  const setup = quota?.setup ?? null;
  if (state === "live") return { ...kept, status: "ok", message: readingSummary(quota), setup: null };
  if (state === "stale") return { ...kept, status: "old", message: `Leitura desatualizada · ${readingSummary(quota)}`, setup };
  const message = quota?.error
    ? sanitizeUserError(quota.error, kept.failure ?? "Sem leitura desta conta. Confira de novo.")
    : (kept.failure ?? "Sem leitura desta conta. Confira de novo.");
  return { ...kept, status: "error", message, setup };
}

/** A new reading on the card changes the result the assistant shows, and nothing else in it. */
function syncWelcomeResult(providerId) {
  if (!welcomeDialog.open || welcomeState.results.get(providerId)?.status !== "done") return;
  const item = welcomeState.items.find((tool) => tool.id === providerId);
  if (item) redrawWelcome(item);
}

/** Redraws one tool on whichever step shows it: a slow reading may end on the summary. */
function redrawWelcome(item) {
  const [list, draw] = welcomeState.step === 2 ? [welcomeVerifyList, welcomeVerifyRow]
    : welcomeState.step === 3 ? [welcomeSummaryList, welcomeSummaryRow] : [];
  const row = list?.querySelector(`[data-verify-tool="${item.id}"]`);
  if (!row) return;
  const next = draw(item);
  if (!next.isEqualNode(row)) {
    const hadFocus = row.contains(document.activeElement);
    row.replaceWith(next);
    if (hadFocus) (next.querySelector("button") ?? welcomeNextBtn).focus();
  }
  updateWelcomeStep2SummaryStatus();
}

function setWelcomeResult(item, result) {
  welcomeState.results.set(item.id, result);
  redrawWelcome(item);
}

function renderWelcomeStep2() {
  const selected = welcomeState.items.filter((item) => welcomeState.selectedIds.has(item.id));
  welcomeVerifyList.replaceChildren(...selected.map(welcomeVerifyRow));
  updateWelcomeStep2SummaryStatus();
}

function welcomeVerifyRow(item) {
  const res = welcomeResult(item) ?? { status: "idle", message: "Aguardando…" };
  const row = document.createElement("div");
  row.className = "welcome-verify-row";
  row.dataset.verifyTool = item.id;
  row.dataset.verifyState = res.status;

  const main = document.createElement("div");
  main.className = "welcome-verify-main";
  const copy = document.createElement("div");
  copy.className = "welcome-verify-copy";
  const head = document.createElement("div");
  head.className = "welcome-verify-head";
  const name = document.createElement("strong");
  name.className = "welcome-tool-name";
  name.textContent = item.label;

  const pill = document.createElement("span");
  pill.className = `connection-status-pill ${
    res.status === "ok" ? "is-ok" : ["error", "old"].includes(res.status) ? "is-warn" : ""
  }`;
  pill.textContent = res.status === "ok" ? "Leitura confirmada"
    : res.status === "old" ? "Conectada, leitura antiga"
    : res.status === "error" ? "Precisa de ajuste"
    : res.status === "waiting_browser" ? "Aguarda login"
    : "Lendo…";
  head.append(name, pill);

  const msg = document.createElement("span");
  msg.className = `welcome-verify-msg ${res.status === "ok" ? "is-ok" : ["error", "old"].includes(res.status) ? "is-warn" : ""}`;
  if (res.status === "checking") {
    msg.textContent = welcomeCheckingText(item, res.startedAt);
  } else {
    msg.textContent = res.message;
  }

  copy.append(head, msg);
  main.append(createWelcomeLogo(item.id), copy);

  const actionWrap = document.createElement("div");
  actionWrap.className = "welcome-verify-action";
  if (res.status === "checking") {
    const spinner = document.createElement("span");
    spinner.className = "welcome-spinner";
    spinner.setAttribute("aria-hidden", "true");
    actionWrap.append(spinner);
  } else if (["waiting_browser", "error", "old"].includes(res.status)) {
    const next = res.status === "waiting_browser"
      ? { kind: "browser_login", label: "Entrar no navegador" }
      : onboardingNextAction({
        id: item.id,
        kind: item.kind,
        detected: item.detected,
        setup: res.setup ?? null,
      });
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "welcome-row-action";
    btn.textContent = next.label;
    btn.addEventListener("click", () => void handleWelcomeRowAction(item, next.kind));
    actionWrap.append(btn);
  }

  row.append(main, actionWrap);
  return row;
}

async function runOnboardingCheckForTool(item, token) {
  setWelcomeResult(item, { status: "checking", startedAt: Date.now() });
  startWelcomeElapsedTimer();
  let connection = null, failure;
  try {
    connection = await ensureOnboardingConnection(item);
    const result = await verifyConnectionById(connection);
    if (!result?.connected && !result?.stale) failure = sanitizeUserError(result?.message, `Não foi possível ler a cota do ${item.label} agora.`);
  } catch (error) {
    failure = sanitizeUserError(error, `Não foi possível conferir o ${item.label} agora.`);
  }
  await refreshOneProvider(item.id, { force: false });
  if (token === welcomeState.runToken) setWelcomeResult(item, { status: "done", connectionId: connection?.id, failure });
}

async function runOnboardingBrowserLogin(item, token) {
  setWelcomeResult(item, { status: "checking", startedAt: Date.now() });
  startWelcomeElapsedTimer();
  let connection = null, outcome;
  try {
    connection = await ensureOnboardingConnection(item);
    outcome = loginOutcome(await window.__TAURI__.core.invoke("connect_provider", { id: connection.id }));
  } catch (error) {
    outcome = { connected: false, message: sanitizeUserError(error, "Não foi possível concluir o login no navegador.") };
  }
  setAccountsStatus(outcome.message, { warning: !outcome.connected });
  // The login may end after the assistant closed, and may fail before or after changing the account.
  await loadConnections().catch(() => {});
  await refreshMcpQuota(item.id);
  if (token === welcomeState.runToken) {
    setWelcomeResult(item, { status: "done", connectionId: connection?.id, failure: outcome.connected ? undefined : outcome.message });
  }
}

async function handleWelcomeRowAction(item, actionKind) {
  const token = welcomeState.runToken;
  if (actionKind === "browser_login") {
    await runOnboardingBrowserLogin(item, token);
    return;
  }
  if (actionKind === "update_install") {
    await openProviderUpdateGuide(item.id, welcomeStatus);
    return;
  }
  if (actionKind === "open_guide") {
    try { await window.__TAURI__.core.invoke("open_guide", { topic: `connect-${item.id}` }); }
    catch (error) { welcomeStatus.textContent = sanitizeUserError(error, "Não foi possível abrir o guia."); }
    return;
  }
  await runOnboardingCheckForTool(item, token);
}

function startWelcomeStep2() {
  welcomeState.step = 2;
  welcomeState.runToken += 1;
  const token = welcomeState.runToken;
  const selected = welcomeState.items.filter((item) => welcomeState.selectedIds.has(item.id));
  const needsLogin = (item) => item.kind === "browser" && !item.alreadyConnected;
  welcomeState.results.clear();
  for (const item of selected) {
    welcomeState.results.set(item.id, needsLogin(item)
      ? { status: "waiting_browser", message: "Clique em Entrar no navegador para autorizar o saldo, ou siga sem ele." }
      : { status: "checking", startedAt: Date.now() });
  }
  syncWelcomeStepChrome();
  renderWelcomeStep2();
  welcomeTitle.focus();
  // At the same time, so a slow or failing tool never holds back the others.
  for (const item of selected) {
    if (!needsLogin(item)) void runOnboardingCheckForTool(item, token);
  }
}

async function syncWelcomeStartupToggle() {
  const button = $("#welcome-startup-toggle");
  const note = $("#welcome-startup-note");
  if (!button || !note) return;
  try {
    const info = await window.__TAURI__.core.invoke("app_build_info").catch(() => null);
    await refreshStartupControl(button, note, Boolean(info?.startup_setting_available));
  } catch {
    await refreshStartupControl(button, note, false);
  }
}

function showWelcomeStep3() {
  stopWelcomeElapsedTimer();
  welcomeState.step = 3;
  renderWelcomeSummary();
  syncWelcomeStepChrome();
  void syncWelcomeStartupToggle();
  welcomeTitle.focus();
}

function renderWelcomeSummary() {
  const selected = welcomeState.items.filter((item) => welcomeState.selectedIds.has(item.id));
  welcomeSummaryList.replaceChildren(...selected.map(welcomeSummaryRow));
}

function welcomeSummaryRow(item) {
  const res = welcomeResult(item);
  const row = document.createElement("div");
  row.className = "welcome-summary-row";
  row.dataset.verifyTool = item.id;
  const main = document.createElement("div");
  main.className = "welcome-verify-main";
  const copy = document.createElement("div");
  copy.className = "welcome-verify-copy";
  const name = document.createElement("strong");
  name.className = "welcome-tool-name";
  name.textContent = item.label;
  const msg = document.createElement("span");
  msg.className = `welcome-verify-msg ${res?.status === "ok" ? "is-ok" : ""}`;
  msg.textContent = ["ok", "old"].includes(res?.status)
    ? res.message
    : res?.status === "checking"
      ? "Leitura continua em segundo plano."
      : "Falta concluir em Configurações › Contas.";
  copy.append(name, msg);
  main.append(createWelcomeLogo(item.id), copy);

  const pill = document.createElement("span");
  pill.className = `connection-status-pill ${res?.status === "ok" ? "is-ok" : ""}`;
  pill.textContent = ["ok", "old"].includes(res?.status) ? "Conectada" : "No painel";
  row.append(main, pill);
  return row;
}

function refreshWelcomeItems() {
  welcomeState.items = buildOnboardingItems({ catalog: connectionCatalog, connections, detection: welcomeState.detection });
}

async function openWelcomeDialog({ reopen = false } = {}) {
  stopWelcomeElapsedTimer();
  welcomeState.step = 1;
  welcomeState.reopenMode = Boolean(reopen);
  welcomeState.results.clear();
  welcomeState.items = [];
  welcomeState.selectedIds.clear();
  welcomeState.runToken += 1;
  const token = welcomeState.runToken;
  if (!welcomeDialog.open) welcomeDialog.showModal();
  welcomeToolsList.replaceChildren();
  syncWelcomeStepChrome();
  try {
    const [, rawDetected] = await Promise.all([
      loadConnections().catch(() => {}),
      window.__TAURI__.core.invoke("local_tools").catch(() => null),
    ]);
    if (token !== welcomeState.runToken) return;
    welcomeState.detection = normalizeLocalToolsDetection(rawDetected);
    refreshWelcomeItems();
    welcomeState.selectedIds = new Set(
      welcomeState.items.filter((item) => item.defaultChecked).map((item) => item.id)
    );
    renderWelcomeStep1();
    const firstCheck = welcomeToolsList.querySelector('input[type="checkbox"]');
    if (firstCheck) firstCheck.focus();
    else welcomeTitle.focus();
  } catch (error) {
    welcomeStatus.textContent = sanitizeUserError(error, "Não foi possível carregar as ferramentas agora.");
    welcomeTitle.focus();
  }
}

function skipWelcomeDialog() {
  stopWelcomeElapsedTimer();
  welcomeState.runToken += 1;
  try { localStorage.setItem(WELCOME_DISMISSED_KEY, "1"); } catch {}
  if (welcomeDialog.open) welcomeDialog.close();
}

async function finishWelcomeDialog() {
  const token = welcomeState.runToken;
  welcomeNextBtn.disabled = true;
  // Tools the assistant does not offer (Figma, Magnific) stay as they were when it is run again.
  const kept = welcomeState.reopenMode
    ? visibleProviders.filter((id) => !welcomeState.items.some((item) => item.id === id)) : [];
  const chosen = [...welcomeState.selectedIds, ...kept].filter((id) => order.includes(id));
  if (chosen.length) {
    const saved = await saveProviderPreferences(providerOrder, chosen);
    if (token !== welcomeState.runToken) return;
    if (!saved) {
      welcomeNextBtn.disabled = false;
      welcomeStatus.textContent = "Não foi possível salvar as ferramentas do painel. Clique em Abrir o painel para tentar de novo.";
      return;
    }
  }
  stopWelcomeElapsedTimer();
  welcomeState.runToken += 1;
  try { localStorage.setItem(WELCOME_DISMISSED_KEY, "1"); } catch {}
  if (welcomeDialog.open) welcomeDialog.close();
  void refreshAllProviders(false);
}

$("#close-welcome").addEventListener("click", skipWelcomeDialog);
welcomeSkipBtn.addEventListener("click", skipWelcomeDialog);
welcomeDialog.addEventListener("cancel", (event) => {
  event.preventDefault();
  skipWelcomeDialog();
});
welcomeBackBtn.addEventListener("click", () => {
  stopWelcomeElapsedTimer();
  if (welcomeState.step === 3) {
    welcomeState.step = 2;
    syncWelcomeStepChrome();
    renderWelcomeStep2();
    startWelcomeElapsedTimer();
    welcomeTitle.focus();
  } else if (welcomeState.step === 2) {
    welcomeState.runToken += 1;
    welcomeState.step = 1;
    refreshWelcomeItems();
    renderWelcomeStep1();
    welcomeTitle.focus();
  }
});
welcomeNextBtn.addEventListener("click", () => {
  if (welcomeState.step === 1) {
    if (welcomeState.selectedIds.size > 0) startWelcomeStep2();
  } else if (welcomeState.step === 2) {
    showWelcomeStep3();
  } else {
    void finishWelcomeDialog();
  }
});

$("#welcome-startup-toggle")?.addEventListener("click", async () => {
  await toggleStartupControl($("#welcome-startup-toggle"), $("#welcome-startup-note"));
});

const editorDraft = readEditorDraft();
if (!uiDemoMode && (editorDraft || !localStorage.getItem(WELCOME_DISMISSED_KEY))) {
  void loadConnections().then(() => {
    if (editorDraft) void restoreEditorDraft(editorDraft);
    else if (!connections.length) void openWelcomeDialog();
  }).catch(() => {});
}
$("#save-connection").addEventListener("click", async () => {
  const provider = connectionCatalog.find((item) => item.id === connectionProvider.value);
  const option = provider?.options?.find((item) => item.id === connectionOption.value);
  if (!provider || !option) return;
  const saveButton = $("#save-connection");
  // Another form may be opened while this one is being saved.
  const session = editorSession;
  const isOpen = () => session === editorSession;
  const fields = editorFieldState({ providerId: provider.id, providerLabel: provider.label, option, editing: editingConnection });
  const wasEditing = Boolean(editingConnection);
  const id = editingConnection?.id ?? crypto.randomUUID().replaceAll("-", "");
  const connection = {
    id, providerId: provider.id, optionId: option.id,
    displayName: $("#connection-name").value.trim() || option.label || provider.label,
    billingMode: option.billingMode,
    enabled: editingConnection?.enabled ?? true,
    accountLabel: $("#connection-account").value.trim() || null,
    workspaceId: (fields.showWorkspace && $("#connection-workspace").value.trim()) || null,
    endpoint: editingConnection?.endpoint ?? null
  };
  const secretInput = $("#connection-secret");
  let secret = (fields.showSecret && secretInput.value) || null;
  secretInput.value = "";
  saveButton.disabled = true;
  try {
    await changeAccount(provider.id, "save_provider_connection", { connection, secret });
  } catch (error) {
    const reason = sanitizeUserError(error, "Não foi possível salvar a conta.");
    if (isOpen()) {
      connectionStatus.textContent = secret
        ? `${reason} A chave foi limpa do formulário; informe novamente para tentar salvar.` : reason;
      saveButton.disabled = false;
    } else {
      setAccountsStatus(`${connection.displayName}: ${reason}`, { warning: true });
    }
    return;
  } finally {
    secret = null;
  }
  const finish = (message, options) => {
    if (isOpen()) closeAccountEditor();
    setAccountsStatus(message, options);
  };
  try {
    if (!wasEditing && option.billingMode === "credits") {
      if (isOpen()) connectionStatus.textContent = `Abrindo a página do ${provider.label} no navegador para confirmar o acesso…`;
      const result = await window.__TAURI__.core.invoke("connect_provider", { id });
      const outcome = loginOutcome(result);
      await refreshMcpQuota(provider.id);
      await loadConnections();
      finish(outcome.message, { warning: !outcome.connected });
    } else {
      await loadConnections();
      finish("Conta salva neste computador.");
      void refreshOneProvider(provider.id);
    }
  } catch (error) {
    await loadConnections().catch(() => {});
    const msg = sanitizeUserError(error, "Conta salva, mas não foi possível concluir a leitura agora.");
    finish(`Conta salva, mas houve falha ao concluir: ${msg}`, { warning: true });
    void refreshOneProvider(provider.id);
  } finally {
    if (isOpen() || !connectionDialog.open) saveButton.disabled = false;
  }
});

loftAnimationReady = true;
render();
if (uiDemoMode) applyDemoData();
else { await refreshStatuses(); await refreshPendingSessions(); }
if (!uiDemoMode) setInterval(() => { if (panelVisible && visibleProviders.includes("figma")) void refreshFigmaHealth(); }, 15 * 60 * 1000);
function scheduleTuringPaging(seconds = turingPageSeconds) {
  if (turingPageTimer) {
    window.clearInterval(turingPageTimer);
    turingPageTimer = null;
  }
  syncTuringAnimationTimer();
  if (!turingActive()) return;
  const intervalMs = seconds > 0 ? seconds * 1000 : 15000;
  turingPageTimer = window.setInterval(async () => {
    if (!turingActive()) return;
    if (turingEnabled) await refreshTuringStatus();
    if (seconds > 0) {
      const pageCount = turingPagesCount();
      if (pageCount > 1) turingPage = (turingPage + 1) % pageCount;
      else turingPage = 0;
    } else {
      turingPage = 0;
    }
    await pushTuringFrame();
  }, intervalMs);
}
function syncTuringAnimationTimer() {
  const wantsAnimation = turingActive() && turingShowPersonas && (animatePersonas || animateMonitors);
  if (wantsAnimation && turingAnimationTimer === null) {
    turingAnimationTimer = window.setInterval(() => {
      turingFrame++;
      void pushTuringFrame();
    }, 125);
  } else if (!wantsAnimation && turingAnimationTimer !== null) {
    window.clearInterval(turingAnimationTimer);
    turingAnimationTimer = null;
  }
}
scheduleTuringPaging(turingPageSeconds);
try { const p=await window.__TAURI__.core.invoke("local_profile"); $("#profile").textContent=`Perfil ${p.profile} · banco local isolado`; } catch { $("#profile").textContent="Perfil local isolado"; }

let pinned = false;
const pinToggle = $("#pin-toggle");
function updatePinButton() {
  pinToggle.classList.toggle("is-pinned", pinned);
  pinToggle.setAttribute("aria-pressed", String(pinned));
  pinToggle.title = pinned ? "Desafixar da frente das janelas" : "Sempre no topo";
  pinToggle.setAttribute("aria-label", pinToggle.title);
  const settingsSwitch = $("#pin-settings-toggle");
  settingsSwitch.setAttribute("aria-pressed", String(pinned));
  settingsSwitch.textContent = pinned ? "Ligado" : "Desligado";
}
$("#pin-settings-toggle").addEventListener("click", () => pinToggle.click());
pinToggle.addEventListener("click", async () => {
  try {
    const next = transitionPanelState({ pinned }, "toggle-pin");
    pinned = await window.__TAURI__.core.invoke("set_always_on_top", { enabled: next.pinned });
    updatePinButton();
  } catch (error) {
    pinToggle.title = `Não foi possível alterar: ${error}`;
  }
});
document.addEventListener("keydown", (event) => {
  if (event.key === "F5") {
    event.preventDefault();
    void requestManualRefresh();
  }
  if (event.key === "F11") {
    event.preventDefault();
    $("#compact-toggle")?.click();
  }
  if (event.key === "Escape" && !event.defaultPrevented && !$("dialog[open]")) {
    window.__TAURI__.core.invoke("hide_panel");
  }
});
try {
  const prefs = await window.__TAURI__.core.invoke("window_preferences");
  pinned = Boolean(prefs.always_on_top);
  positionLocked = Boolean(prefs.position_locked);
  sceneMode = ["cards", "retro"].includes(prefs.scene_mode) ? prefs.scene_mode : "loft";
  backgroundMode = prefs.background_mode === "night" ? "night" : "dynamic";
  animatePersonas = prefs.animate_personas !== false;
  animateMonitors = prefs.animate_monitors !== false;
  weatherEnabled = false;
  weatherCity = prefs.weather_city ?? null;
  weatherUnit = prefs.weather_unit === "f" ? "f" : "c";
  cardDensity = prefs.card_density ?? {}; hiddenWindows = prefs.hidden_windows ?? {};
  showFiveHour = prefs.show_five_hour !== false;
  showWeekly = prefs.show_weekly !== false;
  creditDisplayMode = ["credits", "api_cost", "both"].includes(prefs.credit_display_mode) ? prefs.credit_display_mode : "both";
  $("#weather-unit").value = weatherUnit;
  showWeatherPlace();
  syncAppearanceControls();
  for (const item of providerCards.values()) {
    if (item.lastQuota) renderQuota(item, item.lastQuota);
  }
  lastTuringFrameKey = "";
  turingEnabled = !uiDemoMode && Boolean(prefs.turing_enabled);
  turingLandscape = Boolean(prefs.turing_landscape);
  turingShowPersonas = prefs.turing_show_personas !== false;
  turingProvidersPerPage = normalizeTuringPerPage(prefs.turing_providers_per_page);
  turingShowHeader = prefs.turing_show_header !== false;
  turingTextScale = normalizeTuringTextScale(prefs.turing_text_scale);
  turingPageSeconds = normalizeTuringPageSeconds(prefs.turing_page_seconds);
  turingVisibleProviders = Array.isArray(prefs.turing_visible_providers) ? prefs.turing_visible_providers : [];
  scheduleTuringPaging(turingPageSeconds);
  notifyPending = prefs.notify_pending !== false;
  soundOnAttention = prefs.sound_on_attention === true;
  notifyRenewals = prefs.notify_renewals !== false;
  refreshIntervalSeconds = [15, 30, 60].includes(Number(prefs.refresh_interval_seconds)) ? Number(prefs.refresh_interval_seconds) : 15;
  $("#refresh-interval").value = String(refreshIntervalSeconds);
  scheduleProviderPolling(refreshIntervalSeconds);
  antigravityGroup = prefs.antigravity_group ?? null;
  providerOrder = Array.isArray(prefs.provider_order) && prefs.provider_order.length === order.length ? prefs.provider_order : [...order];
  visibleProviders = Array.isArray(prefs.visible_providers) ? prefs.visible_providers : [...order];
  applyProviderPreferences();
  lastPersistedAntigravityGroup = antigravityGroup;
  preferencesLoaded = true;
  updatePinButton();
  updatePositionLock();
  updatePendingNotificationsButton();
  updateAttentionSoundButton();
  updateRenewalNotificationsButton();
  updateTuringLandscapeButton();
  syncTuringCustomizationControls();
  showHeader = prefs.show_header !== false;
  uiScale = Number(prefs.ui_scale) || 1;
  borderGlow = prefs.border_glow ?? "normal";
  textFont = prefs.text_font ?? "roboto";
  titleFont = prefs.title_font ?? "exo2";
  applyLookPreferences();
  if (!uiDemoMode) await refreshTuringStatus();
  if (turingEnabled) await pushTuringFrame();
} catch { updatePinButton(); }
startLoftAnimation();
if (weatherEnabled) applyWeatherState(true);
providerUiReady = true;
refreshRequestedWhileLoading = false;
void refreshAllProviders();
let compact = false;
const compactToggle = $("#compact-toggle");
function updateCompactButton() {
  document.body.classList.toggle("is-compact", compact);
  compactToggle.classList.toggle("is-compact", compact);
  compactToggle.setAttribute("aria-pressed", String(compact));
  compactToggle.title = compact ? "Expandir janela" : "Compactar janela";
  compactToggle.setAttribute("aria-label", compactToggle.title);
  compactToggle.querySelector(".compact-symbol").src = compact ? "icons/lucide/maximize.svg" : "icons/lucide/chevron-up.svg";
  $("#panel-resolution").value = compact ? "compact" : "desktop";
}
$("#panel-resolution").addEventListener("change", (event) => {
  if ((event.target.value === "compact") !== compact) compactToggle.click();
});
compactToggle.addEventListener("click", async () => {
  try {
    const next = transitionPanelState({ compact }, "toggle-compact");
    compact = await window.__TAURI__.core.invoke("set_compact", { enabled: next.compact });
    updateCompactButton();
  } catch (error) {
    compactToggle.title = `Não foi possível redimensionar: ${error}`;
  }
});
$("#minimize-window")?.addEventListener("click", () => window.__TAURI__.core.invoke("minimize_panel"));
$("#minimize-header").addEventListener("click", () => window.__TAURI__.core.invoke("minimize_panel"));
try {
  const prefs = await window.__TAURI__.core.invoke("window_preferences");
  compact = Boolean(prefs.compact);
  updateCompactButton();
} catch { updateCompactButton(); }

function applyProviderPreferences() {
  for (const id of providerOrder) {
    const card = providerCards.get(id)?.card;
    if (!card) continue;
    card.hidden = !visibleProviders.includes(id);
    $("#providers").append(card);
  }
  const pageCount = turingPagesCount();
  turingPage = Math.min(turingPage, pageCount - 1);
  lastTuringFrameKey = null;
  renderTuringProviderChips();
  render();
  if (turingActive()) void pushTuringFrame();
}

const providerSettingsList = $("#provider-settings-list");
let dockEnabled = false, dockPinned = false;
function syncAppearanceControls() {
  document.body.classList.toggle("is-cards-only", sceneMode === "cards" || (sceneMode === "retro" ? !retroPlate : !plate));
  $("#scene-mode").value = sceneMode;
  $("#background-mode").value = backgroundMode;
  for (const [id, enabled] of [
    ["animate-personas-toggle", animatePersonas],
    ["animate-monitors-toggle", animateMonitors],
  ]) {
    const button = $("#" + id); button.textContent = enabled ? "Ligada" : "Desligada"; button.setAttribute("aria-pressed", String(enabled));
  }
  for (const [id, enabled] of [
    ["show-five-hour-toggle", showFiveHour],
    ["show-weekly-toggle", showWeekly],
  ]) {
    const button = $("#" + id);
    if (button) { button.textContent = enabled ? "Ligado" : "Desligado"; button.setAttribute("aria-pressed", String(enabled)); }
  }
  const creditModeSelect = $("#credit-display-mode");
  if (creditModeSelect) creditModeSelect.value = creditDisplayMode;
  const weatherToggle = $("#weather-enabled-toggle"); weatherToggle.textContent = uiDemoMode ? "Simulado" : weatherEnabled ? "Ligado" : "Desligado"; weatherToggle.setAttribute("aria-pressed", String(weatherEnabled));
  $("#weather-enabled-toggle").disabled = uiDemoMode || weatherBusy;
  $("#weather-city-save").disabled = uiDemoMode || weatherBusy;
  if (uiDemoMode) $("#weather-status").textContent = weatherSnapshot ? describeWeather(weatherSnapshot) + " · demonstração, sem consulta à rede." : "Clima simulado; não consulta a rede.";
}

async function saveQuotaDisplayPreferences(change) {
  const status = $("#settings-status");
  const next = {
    showFiveHour: change.showFiveHour ?? showFiveHour,
    showWeekly: change.showWeekly ?? showWeekly,
    creditDisplayMode: change.creditDisplayMode ?? creditDisplayMode,
  };
  try {
    const prefs = await window.__TAURI__.core.invoke("set_quota_display_preferences", next);
    showFiveHour = prefs.show_five_hour !== false;
    showWeekly = prefs.show_weekly !== false;
    creditDisplayMode = ["credits", "api_cost", "both"].includes(prefs.credit_display_mode) ? prefs.credit_display_mode : "both";
    syncAppearanceControls();
    for (const item of providerCards.values()) {
      if (item.lastQuota) renderQuota(item, item.lastQuota);
    }
    lastTuringFrameKey = "";
    render();
    if (turingActive()) void pushTuringFrame();
    status.textContent = "Exibição de cotas e custos salva.";
  } catch (error) {
    syncAppearanceControls();
    status.textContent = `Não foi possível salvar a exibição de cotas: ${sanitizeUserError(error, "tente novamente.")}`;
  }
}

async function saveAppearancePreferences() {
  const status = $("#settings-status");
  try {
    const prefs = await window.__TAURI__.core.invoke("set_visual_preferences", {
      sceneMode, backgroundMode, animatePersonas, animateMonitors,
    });
    sceneMode = prefs.scene_mode; backgroundMode = prefs.background_mode;
    animatePersonas = prefs.animate_personas; animateMonitors = prefs.animate_monitors;
    syncTuringAnimationTimer();
    syncAppearanceControls(); startLoftAnimation(); render();
    status.textContent = "Aparência e animações salvas neste perfil local.";
  } catch (error) { status.textContent = `Não foi possível salvar a aparência: ${sanitizeUserError(error, "tente novamente.")}`; }
}

$("#scene-mode").addEventListener("change", () => { sceneMode = $("#scene-mode").value; void saveAppearancePreferences(); });
$("#background-mode").addEventListener("change", () => { backgroundMode = $("#background-mode").value; void saveAppearancePreferences(); });
$("#animate-personas-toggle").addEventListener("click", () => { animatePersonas = !animatePersonas; void saveAppearancePreferences(); });
$("#animate-monitors-toggle").addEventListener("click", () => { animateMonitors = !animateMonitors; void saveAppearancePreferences(); });
$("#show-five-hour-toggle")?.addEventListener("click", () => void saveQuotaDisplayPreferences({ showFiveHour: !showFiveHour }));
$("#show-weekly-toggle")?.addEventListener("click", () => void saveQuotaDisplayPreferences({ showWeekly: !showWeekly }));
$("#credit-display-mode")?.addEventListener("change", (event) => void saveQuotaDisplayPreferences({ creditDisplayMode: event.target.value }));

function describeWeather(snapshot) {
  const code = snapshot.weather_code;
  const condition = code === 0 ? "céu limpo" : code <= 2 ? "parcialmente nublado" : code === 3 ? "nublado" : code === 45 || code === 48 ? "neblina" : code <= 57 ? "garoa" : code <= 67 || (code >= 80 && code <= 82) ? "chuva" : code <= 77 ? "neve" : code >= 95 ? "tempestade" : "nublado";
  return condition + (snapshot.temperature_c == null ? "" : " · " + formatTemperature(snapshot.temperature_c, weatherUnit)) + (snapshot.source ? ` · via ${snapshot.source}` : "");
}

// Every change of switch or place bumps the generation, so a slow reading started before it
// (retries and the fallback can take seconds) is discarded instead of repainting stale weather.
async function refreshSceneWeather() {
  if (uiDemoMode || !weatherEnabled) return;
  const generation = weatherGeneration;
  try {
    const snapshot = await window.__TAURI__.core.invoke("refresh_weather");
    if (generation !== weatherGeneration || !weatherEnabled) return;
    weatherSnapshot = snapshot;
    if (weatherSnapshot) $("#weather-status").textContent = `Agora: ${describeWeather(weatherSnapshot)}`;
    lastTuringFrameKey = null; render(); if (turingActive()) void pushTuringFrame();
  } catch (error) {
    if (generation === weatherGeneration && weatherEnabled) $("#weather-status").textContent = String(error);
  }
}

/** The single place that applies the saved weather state to the switch, the timer and the scene. */
function applyWeatherState(enabled) {
  weatherGeneration += 1;
  weatherEnabled = Boolean(enabled);
  clearInterval(weatherTimer); weatherTimer = null;
  weatherSnapshot = null;
  syncAppearanceControls();
  lastTuringFrameKey = null; render(); if (turingActive()) void pushTuringFrame();
  if (weatherEnabled) {
    $("#weather-status").textContent = "Atualizando o clima…";
    weatherTimer = setInterval(() => void refreshSceneWeather(), 30 * 60 * 1000);
    void refreshSceneWeather();
  } else {
    $("#weather-status").textContent = "Desligado. O céu segue a hora local.";
  }
}

/** Runs one weather change at a time and locks its controls meanwhile, so clicks cannot interleave. */
async function runWeatherChange(change) {
  if (weatherBusy) return;
  weatherBusy = true;
  setWeatherControlsBusy(true);
  try { await change(); }
  catch (error) { $("#weather-status").textContent = String(error); }
  finally { weatherBusy = false; setWeatherControlsBusy(false); }
}

function setWeatherControlsBusy(busy) {
  for (const control of [$("#weather-enabled-toggle"), $("#weather-city-save"), $("#weather-unit"), ...document.querySelectorAll(".weather-result")])
    control.disabled = busy || uiDemoMode;
}

function showWeatherPlace() {
  $("#weather-place").textContent = weatherCity ?? "Nenhum local escolhido";
}

function showWeatherResults(places) {
  const list = $("#weather-results");
  list.replaceChildren();
  for (const place of places) {
    const option = document.createElement("button");
    option.type = "button"; option.className = "weather-result"; option.setAttribute("role", "option");
    const name = document.createElement("span"); name.textContent = place.city;
    const coords = document.createElement("small"); coords.textContent = `${place.latitude.toFixed(2)}, ${place.longitude.toFixed(2)}`;
    option.append(name, coords);
    option.addEventListener("click", () => void chooseWeatherPlace(place));
    list.append(option);
  }
  list.hidden = places.length === 0;
}

function chooseWeatherPlace(place) {
  return runWeatherChange(async () => {
    const prefs = await window.__TAURI__.core.invoke("set_weather_location", { city: place.city, latitude: place.latitude, longitude: place.longitude });
    // Picking a place switches the weather on; the switch above turns it off again.
    weatherCity = prefs.weather_city;
    showWeatherResults([]); $("#weather-city").value = ""; showWeatherPlace();
    applyWeatherState(prefs.weather_enabled);
  });
}

$("#weather-search-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const text = $("#weather-city").value.trim();
  if (!text) { $("#weather-status").textContent = "Digite uma cidade ou as coordenadas."; return; }
  const coordinates = parseCoordinates(text);
  if (coordinates) {
    // Typed coordinates never go through the name search.
    showWeatherResults([{ city: `Coordenadas ${coordinates.latitude.toFixed(2)}, ${coordinates.longitude.toFixed(2)}`, ...coordinates }]);
    $("#weather-status").textContent = "Confirme o local abaixo.";
    return;
  }
  await runWeatherChange(async () => {
    $("#weather-status").textContent = "Buscando no Open-Meteo…";
    try {
      const language = (navigator.language || "pt").slice(0, 2).toLowerCase();
      const places = await window.__TAURI__.core.invoke("search_weather_places", { query: text, language });
      showWeatherResults(places);
      $("#weather-status").textContent = places.length === 1 ? "Confirme o local abaixo." : `${places.length} lugares encontrados. Escolha o seu.`;
    } catch (error) { showWeatherResults([]); throw error; }
  });
});

$("#weather-unit").addEventListener("change", (event) => void runWeatherChange(async () => {
  try {
    weatherUnit = await window.__TAURI__.core.invoke("set_weather_unit", { unit: event.target.value });
  } catch (error) { event.target.value = weatherUnit; throw error; }
  if (weatherSnapshot) $("#weather-status").textContent = `Agora: ${describeWeather(weatherSnapshot)}`;
  lastTuringFrameKey = null; render(); if (turingActive()) void pushTuringFrame();
}));

$("#weather-enabled-toggle").addEventListener("click", () => void runWeatherChange(async () => {
  const saved = await window.__TAURI__.core.invoke("set_weather_enabled", { enabled: !weatherEnabled });
  applyWeatherState(saved);
}));

function createDragGripSvg() {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 12 16");
  svg.setAttribute("width", "12");
  svg.setAttribute("height", "16");
  svg.setAttribute("aria-hidden", "true");
  for (const cy of [3, 8, 13]) {
    for (const cx of [3.5, 8.5]) {
      const dot = document.createElementNS("http://www.w3.org/2000/svg", "circle");
      dot.setAttribute("cx", String(cx));
      dot.setAttribute("cy", String(cy));
      dot.setAttribute("r", "1.2");
      dot.setAttribute("fill", "currentColor");
      svg.append(dot);
    }
  }
  return svg;
}

function panelProviderLabel(provider) {
  return order.includes(provider.id) ? provider.label : `${provider.label} (experimental, sem cartão)`;
}

function renderProviderConnectionSettings() {
  const list = $("#provider-link-settings-list");
  if (!list) return;
  closeAccountMenu(false);
  list.replaceChildren();

  const connectedProviderIds = new Set();

  if (connections.length) {
    const rank = (connection) => { const at = providerOrder.indexOf(connection.providerId); return at < 0 ? order.length : at; };
    for (const connection of [...connections].sort((a, b) => rank(a) - rank(b))) {
      connectedProviderIds.add(connection.providerId);
      const provider = connectionCatalog.find((item) => item.id === connection.providerId);
      const option = provider?.options?.find((item) => item.id === connection.optionId);
      const currentReading = () => accountReading(connection, providerCards.get(connection.providerId)?.lastQuota);
      const currentState = () => {
        const reading = currentReading();
        return accountRowState({ connection, option, readingState: quotaReadingState(reading), setup: reading?.setup ?? null });
      };
      const state = currentState();

      const row = element("div", `account-row${connection.enabled && !state.paused ? "" : " is-disabled"}`);
      row.dataset.connectionId = connection.id;
      row.dataset.providerId = connection.providerId;

      const main = element("div", "account-main");
      const info = element("div", "account-info");
      const titleLine = element("div", "account-title-line");
      const name = element("strong", "account-name", connection.displayName);
      const badge = element("span", "connection-billing-badge", friendlyBillingLabel(connection.billingMode));
      const pill = element("span", "connection-status-pill");
      titleLine.append(name, badge, pill);
      info.append(titleLine);

      const metaParts = [
        provider?.label && provider.label !== connection.displayName ? provider.label : null,
        connection.accountLabel || null,
        connection.hasSecret && connection.optionId === "api" ? "chave salva no Windows" : null,
      ].filter(Boolean);
      if (metaParts.length) {
        info.append(element("small", "account-meta", metaParts.join(" · ")));
      }

      const reading = element("small", "account-reading");
      const missing = !state.paused && connection.enabled && !connection.hasSecret && {
        credits: state.stateSummary,
        api: "Informe a chave em Editar para consultar o consumo",
      }[connection.optionId];
      const fixedText = state.paused || !connection.enabled ? state.stateSummary : missing;
      if (!fixedText && connection.optionId !== "api" && !document.getElementById(`connection-reading-${connection.providerId}`)) {
        reading.id = `connection-reading-${connection.providerId}`;
      }
      info.append(reading);
      main.append(createWelcomeLogo(connection.providerId), info);

      const actions = element("div", "account-actions");
      let primaryBtn = null;
      if (confirmingRemoveId === connection.id) {
        const confirmBtn = element("button", "account-primary-btn is-confirming", "Confirmar remoção");
        confirmBtn.type = "button";
        confirmBtn.addEventListener("click", () => void removeAccountConfirmed(connection));
        const cancelBtn = element("button", "account-more-btn", "Cancelar");
        cancelBtn.type = "button";
        cancelBtn.addEventListener("click", () => {
          confirmingRemoveId = null;
          renderProviderConnectionSettings();
        });
        actions.append(confirmBtn, cancelBtn);
      } else if (state.paused) {
        const removeBtn = element("button", "account-primary-btn is-danger", "Remover");
        removeBtn.type = "button";
        removeBtn.addEventListener("click", () => {
          confirmingRemoveId = connection.id;
          renderProviderConnectionSettings();
          document.querySelector(`[data-connection-id="${connection.id}"] .is-confirming`)?.focus();
        });
        actions.append(removeBtn);
      } else {
        primaryBtn = element("button", "account-primary-btn");
        primaryBtn.type = "button";
        primaryBtn.addEventListener("click", () => {
          const { kind } = currentState().primaryAction;
          if (kind === "enable") void toggleAccountEnabled(connection, true);
          else if (kind === "connect" || kind === "reconnect") void connectOpenRouterAccount(connection);
          else if (kind === "update_install") void openProviderUpdateGuide(connection.providerId, accountsStatus);
          else void verifyAndRefreshAccount(connection);
        });
        actions.append(primaryBtn);

        if (state.hasMoreMenu) {
          const moreBtn = element("button", "account-more-btn", "Mais opções");
          moreBtn.type = "button";
          moreBtn.setAttribute("aria-haspopup", "menu");
          moreBtn.setAttribute("aria-expanded", "false");
          moreBtn.setAttribute("aria-label", `Mais opções de ${connection.displayName}`);
          moreBtn.addEventListener("click", (event) => {
            event.stopPropagation();
            openAccountMenu(connection, moreBtn);
          });
          moreBtn.addEventListener("keydown", (event) => {
            if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
            event.preventDefault();
            openAccountMenu(connection, moreBtn);
            if (event.key === "ArrowUp") [...accountMenu.querySelectorAll("button:not(:disabled)")].at(-1)?.focus();
          });
          actions.append(moreBtn);
        }
      }

      row.append(main, actions);
      // Always from the reading of now, in the same elements: focus and open menus stay.
      row.paint = () => {
        const { pillText, pillTone, primaryAction } = currentState();
        pill.textContent = pillText;
        pill.className = `connection-status-pill${pillTone ? ` ${pillTone}` : ""}`;
        if (fixedText) {
          reading.textContent = fixedText;
          reading.title = fixedText;
          reading.classList.toggle("is-warning", Boolean(missing));
        } else updateConnectionReading(reading, connection.providerId, currentReading());
        if (!primaryBtn) return;
        const busy = busyConnections.get(connection.id);
        primaryBtn.textContent = busy?.label ?? primaryAction.label;
        primaryBtn.dataset.accountPrimary = primaryAction.kind;
        primaryBtn.disabled = Boolean(busy);
      };
      row.paint();
      list.append(row);
    }
  } else {
    list.append(element("div", "account-empty", "Nenhuma conta cadastrada ainda. Conecte uma ferramenta abaixo ou clique em + Adicionar conta."));
  }

  const unconnected = connectionCatalog.filter((provider) => !connectedProviderIds.has(provider.id));
  if (unconnected.length) {
    list.append(element("p", "accounts-subhead", "Outras ferramentas disponíveis"));
    for (const provider of unconnected) {
      const option = provider.options?.[0];
      if (!option) continue;
      const row = element("div", "account-row");
      row.dataset.availableProvider = provider.id;
      const main = element("div", "account-main");
      const info = element("div", "account-info");
      info.append(
        element("strong", "account-name", panelProviderLabel(provider)),
        element("small", "account-reading", option.billingMode === "credits" ? "Pede login no navegador" : "Sem conta conectada"),
      );
      main.append(createWelcomeLogo(provider.id), info);

      const actions = element("div", "account-actions");
      const connectBtn = element("button", "account-primary-btn", "Conectar");
      connectBtn.type = "button";
      connectBtn.addEventListener("click", () => void activateProviderConnection(provider, option, connectBtn, accountsStatus, renderProviderSettings));
      actions.append(connectBtn);
      row.append(main, actions);
      list.append(row);
    }
  }
}

function renderProviderSettings() {
  renderProviderConnectionSettings();
  providerSettingsList.replaceChildren();
  const rows = [];
  providerOrder.forEach((id, index) => {
    const row = document.createElement("div");
    row.className = "provider-setting-row";
    row.dataset.providerId = id;

    const identity = document.createElement("div");
    identity.className = "provider-setting-identity";
    const handle = document.createElement("span");
    handle.className = "provider-drag-handle";
    handle.setAttribute("role", "button");
    handle.tabIndex = 0;
    handle.title = `Arraste ou use ↑ / ↓ para reordenar ${labels[id] ?? id}`;
    handle.setAttribute("aria-label", `Reordenar ${labels[id] ?? id}`);
    handle.append(createDragGripSvg());

    identity.append(handle, createWelcomeLogo(id), element("strong", "setting-label", labels[id] ?? id));

    handle.addEventListener("keydown", async (event) => {
      if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
      event.preventDefault();
      const step = event.key === "ArrowUp" ? -1 : 1;
      const targetIndex = index + step;
      if (targetIndex < 0 || targetIndex >= providerOrder.length) return;
      const next = [...providerOrder];
      [next[index], next[targetIndex]] = [next[targetIndex], next[index]];
      await saveProviderPreferences(next, visibleProviders);
      providerSettingsList.querySelectorAll(".provider-drag-handle")[targetIndex]?.focus();
    });

    handle.addEventListener("pointerdown", (startEvent) => {
      if (startEvent.button !== 0 || providerOrder.length < 2) return;
      startEvent.preventDefault();
      handle.setPointerCapture(startEvent.pointerId);
      const startY = startEvent.clientY;
      let targetIndex = index;
      let dropSide = "after";
      row.classList.add("is-dragging");

      const clearIndicators = () => {
        for (const candidate of rows) candidate.classList.remove("is-drop-before", "is-drop-after");
      };
      const onMove = (moveEvent) => {
        row.style.transform = `translateY(${moveEvent.clientY - startY}px)`;
        clearIndicators();
        targetIndex = index;
        for (let i = 0; i < rows.length; i += 1) {
          if (i === index) continue;
          const rect = rows[i].getBoundingClientRect();
          if (moveEvent.clientY >= rect.top && moveEvent.clientY <= rect.bottom) {
            const before = moveEvent.clientY < rect.top + rect.height / 2;
            rows[i].classList.add(before ? "is-drop-before" : "is-drop-after");
            targetIndex = before ? i : i + 1;
            dropSide = before ? "before" : "after";
            break;
          }
        }
        const firstRect = rows[0]?.getBoundingClientRect();
        const lastRect = rows[rows.length - 1]?.getBoundingClientRect();
        if (firstRect && moveEvent.clientY < firstRect.top) {
          rows[0].classList.add("is-drop-before");
          targetIndex = 0;
          dropSide = "before";
        } else if (lastRect && moveEvent.clientY > lastRect.bottom) {
          rows[rows.length - 1].classList.add("is-drop-after");
          targetIndex = rows.length;
          dropSide = "after";
        }
      };
      const finish = (commit) => {
        handle.removeEventListener("pointermove", onMove);
        handle.removeEventListener("pointerup", onUp);
        handle.removeEventListener("pointercancel", onCancel);
        row.classList.remove("is-dragging");
        row.style.transform = "";
        clearIndicators();
        if (!commit) return;
        const insertionIndex = targetIndex > index ? targetIndex - 1 : targetIndex;
        if (insertionIndex === index) return;
        const next = [...providerOrder];
        const [moved] = next.splice(index, 1);
        next.splice(insertionIndex, 0, moved);
        void saveProviderPreferences(next, visibleProviders);
      };
      const onUp = () => finish(true);
      const onCancel = () => finish(false);
      handle.addEventListener("pointermove", onMove);
      handle.addEventListener("pointerup", onUp);
      handle.addEventListener("pointercancel", onCancel);
      void dropSide;
    });

    const visible = visibleProviders.includes(id);
    const toggle = document.createElement("button");
    toggle.type = "button"; toggle.className = "switch";
    toggle.textContent = visible ? "Ligado" : "Desligado";
    toggle.setAttribute("aria-pressed", String(visible));
    toggle.setAttribute("aria-label", `Mostrar ${labels[id]} no painel`);
    toggle.addEventListener("click", async () => {
      const next = visible ? visibleProviders.filter((value) => value !== id) : [...visibleProviders, id];
      await saveProviderPreferences(providerOrder, next);
      providerSettingsList.querySelector(`[data-provider-id="${id}"] .switch`)?.focus();
    });
    row.append(identity, toggle);
    rows.push(row);
    providerSettingsList.append(row);
  });
}

async function saveProviderPreferences(nextOrder, nextVisible) {
  const status = $("#settings-status");
  try {
    const saved = await window.__TAURI__.core.invoke("set_provider_preferences", { order: nextOrder, visibleProviders: nextVisible });
    if (Array.isArray(saved?.provider_order)) providerOrder = saved.provider_order;
    if (Array.isArray(saved?.visible_providers)) visibleProviders = saved.visible_providers;
    applyProviderPreferences();
    renderProviderSettings();
    void refreshAllProviders();
    status.textContent = "Ferramentas do painel salvas.";
    return true;
  } catch (error) {
    status.textContent = `Não foi possível salvar: ${sanitizeUserError(error, "tente novamente.")}`;
    renderProviderSettings();
    return false;
  }
}

function renderDockSettings() {
  const enabled = $("#dock-enabled-toggle"), pinned = $("#dock-pinned-toggle");
  enabled.textContent = dockEnabled ? "Ligado" : "Desligado";
  enabled.setAttribute("aria-pressed", String(dockEnabled));
  pinned.textContent = dockPinned ? "Ligado" : "Desligado";
  pinned.setAttribute("aria-pressed", String(dockPinned));
  for (const id of ["dock-monitor", "dock-edge", "dock-style", "dock-pinned-toggle"])
    $("#" + id).disabled = !dockEnabled;
}

async function refreshDockSettings() {
  const [prefs, monitorsRaw] = await Promise.all([
    window.__TAURI__.core.invoke("window_preferences").catch(() => ({})),
    window.__TAURI__.core.invoke("edge_dock_monitors").catch(() => []),
  ]);
  const monitors = Array.isArray(monitorsRaw) ? monitorsRaw : [];
  dockEnabled = Boolean(prefs?.dock_enabled);
  dockPinned = Boolean(prefs?.dock_pinned);
  const monitorSelect = $("#dock-monitor"), prior = prefs?.dock_monitor;
  monitorSelect.replaceChildren();
  for (const monitor of monitors) {
    if (!monitor || typeof monitor !== "object") continue;
    const option = document.createElement("option");
    option.value = monitor.id; option.textContent = monitor.label;
    monitorSelect.append(option);
  }
  monitorSelect.value = prior && monitors.some((monitor) => monitor?.id === prior) ? prior : (monitors[0]?.id ?? "");
  $("#dock-edge").value = prefs?.dock_edge ?? "right";
  $("#dock-style").value = prefs?.dock_style ?? "notch";
  renderDockSettings();
}

async function saveDockSettings(overrides = {}) {
  const status = $("#settings-status");
  const next = {
    enabled: overrides.enabled ?? dockEnabled,
    pinned: overrides.pinned ?? dockPinned,
    edge: $("#dock-edge").value,
    monitor: $("#dock-monitor").value || null,
    style: $("#dock-style").value
  };
  try {
    const prefs = await window.__TAURI__.core.invoke("set_edge_dock_settings", next);
    dockEnabled = Boolean(prefs.dock_enabled);
    dockPinned = Boolean(prefs.dock_pinned);
    renderDockSettings();
    status.textContent = dockEnabled ? "Barra lateral ativa neste computador." : "Barra lateral desligada.";
  } catch (error) {
    status.textContent = `Não foi possível atualizar a barra lateral: ${sanitizeUserError(error, "tente novamente.")}`;
    await refreshDockSettings().catch(() => {});
  }
}

function isAccountsTabVisible() {
  return panelVisible && settingsDialog.open && activeSettingsTab === "conexoes";
}

function syncAgentAccessButtons() {
  // Not `disabled`, which would drop the keyboard focus.
  const waiting = String(agentAccessBusy || !agentAccess);
  for (const button of document.querySelectorAll("#agent-access-toggle, .agent-route-action")) button.setAttribute("aria-disabled", waiting);
}

function agentRouteRow(id) {
  const row = element("li", "agent-access-route");
  row.dataset.agentRoute = id;
  const detail = element("div", "agent-route-detail");
  const link = element("button", "setting-button is-secondary agent-route-action");
  link.type = "button";
  link.addEventListener("click", () => void linkCodexForAgents());
  detail.append(element("span", "agent-route-value"), link);
  row.append(element("span", "agent-route-name"), detail);
  return row;
}

/** Shows what agents can read. Rows are updated in place, so the focus and an open account menu survive. */
function renderAgentAccess() {
  const view = buildAgentAccessView(agentAccess, {
    readingUntilAll: agentReadingUntil.all,
    readingUntilCodex: agentReadingUntil.codex,
  });
  const toggle = $("#agent-access-toggle"), list = $("#agent-access-routes");
  const focused = document.activeElement?.closest("#agent-access-error, #agent-access-details") ? document.activeElement : null;
  const setText = (node, text) => { if (node.textContent !== text) node.textContent = text; };

  setText(toggle, view.enabled ? "Ligado" : "Desligado");
  toggle.setAttribute("aria-pressed", String(view.enabled));
  $("#agent-access-error").hidden = !agentAccessFailed;
  $("#agent-access-details").hidden = !view.enabled;
  $("#agent-access-blocked").hidden = !view.blocked;
  $("#agent-access-routes-wrap").hidden = !view.routes.length;
  setText($("#agent-access-connect-desc"), view.connectDescription);
  $("#agent-access-copy").disabled = !agentAccess?.cliPath;

  const rows = new Map([...list.children].map((row) => [row.dataset.agentRoute, row]));
  view.routes.forEach((route, index) => {
    const row = rows.get(route.id) ?? agentRouteRow(route.id);
    rows.delete(route.id);
    setText(row.querySelector(".agent-route-name"), route.name);
    setText(row.querySelector(".agent-route-value"), route.value);
    const link = row.querySelector(".agent-route-action");
    link.hidden = !route.linkLabel;
    setText(link, route.linkLabel ?? "");
    if (list.children[index] !== row) list.insertBefore(row, list.children[index] ?? null);
  });
  for (const row of rows.values()) row.remove();

  syncAgentAccessButtons();
  if (focused && !focused.getClientRects().length) toggle.focus();
}

/** One call at a time; `fresh` starts another and drops the answer still on its way. */
async function readAgentAccess({ fresh = false } = {}) {
  if (agentAccessReading && !fresh) {
    agentAccessAgain = true;
    return null;
  }
  const read = ++agentAccessRead;
  agentAccessReading = true;
  agentAccessAgain = false;
  const access = await window.__TAURI__.core.invoke("agent_access").catch(() => null);
  if (read !== agentAccessRead) return null;
  agentAccessReading = false;
  agentAccessFailed = !access;
  agentAccess = access ?? agentAccess;
  renderAgentAccess();
  if (agentAccessAgain) refreshAgentAccess();
  return access;
}

function refreshAgentAccess() {
  if (settingsHandlerReady && supportsAgentAccess && !uiDemoMode && isAccountsTabVisible()) void readAgentAccess();
}

/** Runs a change and shows the state the app reports after it, which may not be the one asked for. */
async function changeAgentAccess(command, args, { reading, failure }) {
  if (agentAccessBusy || !agentAccess) return null;
  agentAccessBusy = true;
  // An answer asked for before the change must not be shown after it.
  agentAccessRead += 1;
  agentAccessReading = true;
  syncAgentAccessButtons();
  let error = null;
  try { await window.__TAURI__.core.invoke(command, args); }
  catch (reason) { error = sanitizeUserError(reason, failure); }
  if (!error) {
    agentReadingUntil[reading] = Date.now() + 30_000;
    setTimeout(renderAgentAccess, 30_100);
  }
  const access = await readAgentAccess({ fresh: true });
  agentAccessBusy = false;
  syncAgentAccessButtons();
  if (error || !access) setAccountsStatus(error ?? "Não foi possível conferir o acesso dos agentes.", { warning: true });
  return error ? null : access;
}

async function linkCodexForAgents() {
  const access = await changeAgentAccess("link_codex_account", {}, { reading: "codex", failure: "Não foi possível vincular a conta do Codex." });
  if (!access) return;
  const linked = !codexLinkPrompt(access.codex);
  setAccountsStatus(linked ? "Conta do Codex vinculada." : "A conta em uso no Codex continua diferente da vinculada.", { warning: !linked });
}

$("#agent-access-toggle").addEventListener("click", async () => {
  const enabled = !agentAccess?.enabled;
  const failure = enabled ? "Não foi possível permitir a consulta dos agentes." : "Não foi possível desligar a consulta dos agentes.";
  const access = await changeAgentAccess("set_agent_access", { enabled }, { reading: "all", failure });
  if (access) setAccountsStatus(access.enabled ? "Consulta de cotas para agentes ligada." : "Consulta de cotas para agentes desligada.");
});
$("#agent-access-retry").addEventListener("click", () => void readAgentAccess());
$("#agent-access-copy").addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(formatAgentMcpConfig(agentAccess.cliPath));
    setAccountsStatus("Configuração copiada.");
  } catch { setAccountsStatus("Não foi possível copiar a configuração.", { warning: true }); }
});
$("#agent-access-guide").addEventListener("click", async () => {
  try { await window.__TAURI__.core.invoke("open_guide", { topic: "agent-quotas" }); }
  catch (error) { setAccountsStatus(sanitizeUserError(error, "Não foi possível abrir o guia."), { warning: true }); }
});

async function openSettings(initialTab = null) {
  if (initialTab) activeSettingsTab = initialTab;
  activateSettingsTab(activeSettingsTab);
  $("#settings-status").textContent = "";
  if (!settingsDialog.open) settingsDialog.showModal();
  const activeTabButton = document.querySelector(`[data-settings-tab="${activeSettingsTab}"]`);
  if (activeTabButton) activeTabButton.focus();
  else $("#settings-title")?.focus();
  renderProviderSettings();
  if (!uiDemoMode) void loadConnections().then(renderProviderSettings).catch(() => {});
  refreshAgentAccess();
  try {
    const info = await window.__TAURI__.core.invoke("app_build_info");
    $("#build-version").textContent = info?.version || "indisponível";
    $("#build-target").textContent = info?.target ? `· ${info.target}` : "";
    $("#build-source").textContent = `Canal: ${info?.channel || "não identificado"} · commit: ${info?.commit || "indisponível"}`;
    const epoch = Number(info?.build_epoch);
    $("#build-time").textContent = Number.isFinite(epoch)
      ? ` · compilada em ${new Intl.DateTimeFormat("pt-BR", { dateStyle: "short", timeStyle: "medium", timeZone: "UTC" }).format(new Date(epoch * 1000))} UTC`
      : "";
    await refreshStartupSetting(Boolean(info?.startup_setting_available));
  } catch { $("#build-version").textContent = "indisponível"; }
  await refreshDockSettings().catch((error) => {
    $("#settings-status").textContent = sanitizeUserError(error, "Não foi possível carregar os monitores agora.");
  });
  await refreshTuringStatus();
}
// The dock's own right-click menu and drag change these settings too; keep the Window tab in step.
void window.__TAURI__.event.listen("quotadesk:dock-changed", () => {
  if (settingsDialog.open) void refreshDockSettings().catch(() => {});
}).catch(() => {});
const narrowSettings = window.matchMedia("(max-width: 560px)");
const syncSettingsTabsOrientation = () => $(".settings-tabs").setAttribute("aria-orientation", narrowSettings.matches ? "horizontal" : "vertical");
narrowSettings.addEventListener("change", syncSettingsTabsOrientation);
syncSettingsTabsOrientation();
function activateSettingsTab(tab) {
  closeAccountMenu(false);
  activeSettingsTab = isSettingsPageVisible(tab, tab) ? tab : "conexoes";
  for (const button of document.querySelectorAll("[data-settings-tab]")) {
    const selected = button.dataset.settingsTab === activeSettingsTab;
    button.setAttribute("aria-selected", String(selected));
    button.tabIndex = selected ? 0 : -1;
  }
  for (const page of document.querySelectorAll("[data-settings-page]"))
    page.hidden = !isSettingsPageVisible(page.dataset.settingsPage, activeSettingsTab);
  refreshAgentAccess();
}
for (const button of document.querySelectorAll("[data-settings-tab]")) {
  button.addEventListener("click", () => activateSettingsTab(button.dataset.settingsTab));
  button.addEventListener("keydown", (event) => {
    if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
    event.preventDefault();
    const tabs = [...document.querySelectorAll("[data-settings-tab]")];
    const index = tabs.indexOf(button);
    const forward = event.key === "ArrowRight" || event.key === "ArrowDown";
    const nextIndex = event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1
      : (index + (forward ? 1 : -1) + tabs.length) % tabs.length;
    tabs[nextIndex].focus();
    activateSettingsTab(tabs[nextIndex].dataset.settingsTab);
  });
}
activateSettingsTab(activeSettingsTab);
$("#settings-open").addEventListener("click", () => void openSettings());
$("#reopen-welcome")?.addEventListener("click", () => {
  if (settingsDialog.open) settingsDialog.close();
  void openWelcomeDialog({ reopen: true });
});
$("#copy-diagnostics")?.addEventListener("click", async (event) => {
  const button = event.currentTarget;
  const status = $("#diagnostics-status");
  const fallback = $("#diagnostics-fallback");
  const textarea = $("#diagnostics-text");
  button.disabled = true;
  if (fallback) fallback.hidden = true;
  if (status) status.textContent = "Gerando diagnóstico…";
  try {
    const raw = await window.__TAURI__.core.invoke("app_diagnostics");
    const text = typeof raw === "string" ? raw : "";
    if (!text.trim()) throw new Error("empty");
    try {
      if (!navigator.clipboard?.writeText) throw new Error("clipboard unavailable");
      await navigator.clipboard.writeText(text);
      if (status) status.textContent = "Diagnóstico copiado. Nada foi enviado.";
    } catch {
      if (textarea) textarea.value = text;
      if (fallback) fallback.hidden = false;
      if (status) status.textContent = "Não foi possível copiar automaticamente. Copie o texto abaixo.";
      textarea?.focus();
      textarea?.select();
    }
  } catch (error) {
    if (status) status.textContent = sanitizeUserError(error, "Não foi possível gerar o diagnóstico agora. Tente novamente.");
  } finally {
    button.disabled = false;
  }
});
$("#check-app-update").addEventListener("click", async (event) => {
  const button = event.currentTarget;
  const status = $("#app-update-status");
  const releases = $("#open-app-releases");
  const releasesRow = $("#open-app-releases-row");
  button.disabled = true;
  releases.hidden = true;
  if (releasesRow) releasesRow.hidden = true;
  status.textContent = "Consultando a última versão publicada…";
  try {
    const result = await window.__TAURI__.core.invoke("check_app_update");
    status.textContent = result.available
      ? `A versão ${result.latest_version} está disponível.`
      : `Você já está na versão mais recente (${result.latest_version}).`;
    releases.hidden = !result.available;
    if (releasesRow) releasesRow.hidden = !result.available;
  } catch (error) {
    status.textContent = sanitizeUserError(error, "Não foi possível consultar atualizações agora.");
    releases.hidden = false;
    if (releasesRow) releasesRow.hidden = false;
  } finally { button.disabled = false; }
});
$("#open-app-releases").addEventListener("click", async () => {
  try { await window.__TAURI__.core.invoke("open_app_releases"); }
  catch (error) { $("#app-update-status").textContent = sanitizeUserError(error, "Não foi possível abrir a página de versões."); }
});
settingsHandlerReady = true;
if (traySettingsRequested) void openSettings();
$("#close-settings").addEventListener("click", () => settingsDialog.close());
settingsDialog.addEventListener("close", () => {
  closeAccountMenu(false);
  confirmingRemoveId = null;
});
settingsDialog.addEventListener("click", (event) => { if (event.target === settingsDialog) settingsDialog.close(); });
$("#dock-enabled-toggle").addEventListener("click", () => void saveDockSettings({ enabled: !dockEnabled }));
$("#dock-pinned-toggle").addEventListener("click", () => void saveDockSettings({ pinned: !dockPinned }));
for (const id of ["dock-monitor", "dock-edge", "dock-style"])
  $("#" + id).addEventListener("change", () => void saveDockSettings());
function updateTuringLandscapeButton() {
  const button = $("#turing-landscape-toggle");
  button.textContent = turingLandscape ? "Ligado" : "Desligado";
  button.setAttribute("aria-pressed", String(turingLandscape));
}
function renderTuringProviderChips() {
  const container = $("#turing-provider-chips");
  if (!container) return;
  container.replaceChildren();
  const candidates = orderedPanelTuringCandidates();
  const active = new Set(resolveTuringProviders(candidates, turingVisibleProviders));
  for (const id of candidates) {
    const chip = document.createElement("button");
    chip.type = "button";
    const isOn = active.has(id);
    chip.className = `turing-chip${isOn ? " is-active" : ""}`;
    chip.setAttribute("aria-pressed", String(isOn));
    chip.textContent = turingShortName(id);
    chip.addEventListener("click", () => {
      const nextActive = new Set(active);
      if (nextActive.has(id)) {
        if (nextActive.size <= 1) {
          $("#settings-status").textContent = "Mantenha ao menos um provedor visível no Turing.";
          return;
        }
        nextActive.delete(id);
      } else {
        nextActive.add(id);
      }
      const selected = candidates.filter((candidate) => nextActive.has(candidate));
      const stored = selected.length === candidates.length ? [] : selected;
      void saveTuringPreferences({ visibleProviders: stored });
    });
    container.append(chip);
  }
}
function syncTuringCustomizationControls() {
  const personas = $("#turing-personas-toggle");
  if (personas) {
    personas.textContent = turingShowPersonas ? "Ligado" : "Desligado";
    personas.setAttribute("aria-pressed", String(turingShowPersonas));
  }
  const header = $("#turing-header-toggle");
  if (header) {
    header.textContent = turingShowHeader ? "Ligado" : "Desligado";
    header.setAttribute("aria-pressed", String(turingShowHeader));
  }
  const perPage = $("#turing-per-page");
  if (perPage) perPage.value = String(turingProvidersPerPage);
  const textScale = $("#turing-text-scale");
  if (textScale) textScale.value = turingTextScale;
  const pageSeconds = $("#turing-page-seconds");
  if (pageSeconds) pageSeconds.value = String(turingPageSeconds);
  renderTuringProviderChips();
}
async function saveTuringPreferences(patch = {}) {
  const payload = {
    showPersonas: patch.showPersonas ?? turingShowPersonas,
    providersPerPage: patch.providersPerPage ?? turingProvidersPerPage,
    showHeader: patch.showHeader ?? turingShowHeader,
    textScale: patch.textScale ?? turingTextScale,
    pageSeconds: patch.pageSeconds ?? turingPageSeconds,
    visibleProviders: patch.visibleProviders ?? turingVisibleProviders,
  };
  try {
    const saved = await window.__TAURI__.core.invoke("set_turing_preferences", { turing: payload });
    turingShowPersonas = saved.turing_show_personas !== false;
    syncTuringAnimationTimer();
    turingProvidersPerPage = normalizeTuringPerPage(saved.turing_providers_per_page);
    turingShowHeader = saved.turing_show_header !== false;
    turingTextScale = normalizeTuringTextScale(saved.turing_text_scale);
    turingPageSeconds = normalizeTuringPageSeconds(saved.turing_page_seconds);
    turingVisibleProviders = Array.isArray(saved.turing_visible_providers) ? saved.turing_visible_providers : [];
    turingPage = 0;
    lastTuringFrameKey = null;
    syncTuringCustomizationControls();
    scheduleTuringPaging(turingPageSeconds);
    if (turingActive()) await pushTuringFrame();
  } catch (error) {
    syncTuringCustomizationControls();
    $("#settings-status").textContent = `Não foi possível salvar a tela USB: ${sanitizeUserError(error, "tente novamente.")}`;
  }
}
$("#turing-landscape-toggle").addEventListener("click", async () => {
  try {
    turingLandscape = await window.__TAURI__.core.invoke("set_turing_landscape", { landscape: !turingLandscape });
    updateTuringLandscapeButton();
    lastTuringFrameKey = null;
    if (turingActive()) await pushTuringFrame();
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar a posição da tela: ${sanitizeUserError(error, "tente novamente.")}`;
  }
});
$("#turing-personas-toggle")?.addEventListener("click", () => void saveTuringPreferences({ showPersonas: !turingShowPersonas }));
$("#turing-header-toggle")?.addEventListener("click", () => void saveTuringPreferences({ showHeader: !turingShowHeader }));
$("#turing-per-page")?.addEventListener("change", (event) => void saveTuringPreferences({ providersPerPage: Number(event.target.value) }));
$("#turing-text-scale")?.addEventListener("change", (event) => void saveTuringPreferences({ textScale: event.target.value }));
$("#turing-page-seconds")?.addEventListener("change", (event) => void saveTuringPreferences({ pageSeconds: Number(event.target.value) }));
$("#add-provider-guide")?.addEventListener("click", async () => {
  try { await window.__TAURI__.core.invoke("open_guide", { topic: "add-provider" }); }
  catch (error) { connectionStatus.textContent = sanitizeUserError(error, "Não foi possível abrir o guia."); }
});
$("#refresh-now")?.addEventListener("click", () => void requestManualRefresh());

function applyLookPreferences() {
  document.body.classList.toggle("header-hidden", !showHeader);
  document.body.dataset.glow = borderGlow;
  document.documentElement.style.setProperty("--font-text", TEXT_FONTS[textFont] ?? TEXT_FONTS.roboto);
  document.documentElement.style.setProperty("--font-title", TITLE_FONTS[titleFont] ?? TITLE_FONTS.exo2);
  const header = $("#show-header-toggle");
  header.textContent = showHeader ? "Ligado" : "Desligado";
  header.setAttribute("aria-pressed", String(showHeader));
  $("#ui-scale").value = String(uiScale);
  $("#border-glow").value = borderGlow;
  $("#text-font").value = textFont;
  $("#title-font").value = titleFont;
}
async function saveLookPreferences(change) {
  const next = { showHeader, uiScale, borderGlow, textFont, titleFont, ...change };
  try {
    const prefs = await window.__TAURI__.core.invoke("set_look_preferences", { look: next });
    showHeader = prefs.show_header; uiScale = Number(prefs.ui_scale) || 1; borderGlow = prefs.border_glow;
    textFont = prefs.text_font; titleFont = prefs.title_font;
    $("#settings-status").textContent = "Aparência salva.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar a aparência: ${sanitizeUserError(error, "tente novamente.")}`;
  }
  applyLookPreferences();
}
$("#show-header-toggle").addEventListener("click", () => void saveLookPreferences({ showHeader: !showHeader }));
$("#ui-scale").addEventListener("change", (event) => void saveLookPreferences({ uiScale: Number(event.target.value) }));
$("#border-glow").addEventListener("change", (event) => void saveLookPreferences({ borderGlow: event.target.value }));
$("#text-font").addEventListener("change", (event) => void saveLookPreferences({ textFont: event.target.value }));
$("#title-font").addEventListener("change", (event) => void saveLookPreferences({ titleFont: event.target.value }));
renderProviderSettings();

function updatePositionLock() {
  const titlebar = $(".titlebar"), brand = $(".brand"), button = $("#position-lock-toggle");
  for (const element of [titlebar, brand]) {
    if (positionLocked) element.removeAttribute("data-tauri-drag-region");
    else element.setAttribute("data-tauri-drag-region", "");
  }
  document.body.classList.toggle("position-locked", positionLocked);
  const headerButton = $("#position-lock-header");
  headerButton.classList.toggle("is-active", positionLocked);
  headerButton.setAttribute("aria-pressed", String(positionLocked));
  headerButton.title = positionLocked ? "Desafixar posição" : "Fixar posição";
  headerButton.querySelector("img").src = "icons/lucide/pin.svg";
  if (button) {
    button.textContent = positionLocked ? "Ligado" : "Desligado";
    button.setAttribute("aria-pressed", String(positionLocked));
  }
}

function updatePendingNotificationsButton() {
  const button = $("#pending-notifications-toggle");
  if (!button) return;
  button.textContent = notifyPending ? "Ligado" : "Desligado";
  button.setAttribute("aria-pressed", String(notifyPending));
}

function updateRenewalNotificationsButton() {
  const button = $("#renewal-notifications-toggle");
  if (!button) return;
  button.textContent = notifyRenewals ? "Ligado" : "Desligado";
  button.setAttribute("aria-pressed", String(notifyRenewals));
}

function updateAttentionSoundButton() {
  const button = $("#attention-sound-toggle");
  if (button) {
    button.textContent = soundOnAttention ? "Ligado" : "Desligado";
    button.setAttribute("aria-pressed", String(soundOnAttention));
  }
  const headerButton = $("#sound-header-toggle");
  headerButton.classList.toggle("is-active", soundOnAttention);
  headerButton.setAttribute("aria-pressed", String(soundOnAttention));
  headerButton.title = soundOnAttention ? "Desativar som ao pedir atenção" : "Ativar som ao pedir atenção";
  headerButton.querySelector("img").src = `icons/lucide/${soundOnAttention ? "volume-2" : "volume-x"}.svg`;
}

$("#sound-header-toggle").addEventListener("click", () => $("#attention-sound-toggle").click());
$("#position-lock-header").addEventListener("click", () => $("#position-lock-toggle").click());
const exitDialog = $("#exit-dialog");
const exitStartupCheckbox = $("#exit-startup-checkbox");
const exitStartupNote = $("#exit-startup-note");
const exitConfirmButton = $("#exit-confirm");
let exitStartupAvailable = false;

async function openExitDialog() {
  exitConfirmButton.disabled = false;
  exitStartupCheckbox.disabled = true;
  exitStartupCheckbox.checked = false;
  exitStartupNote.textContent = "Verificando preferência de inicialização…";
  exitDialog.showModal();
  try {
    const info = await window.__TAURI__.core.invoke("app_build_info");
    exitStartupAvailable = Boolean(info?.startup_setting_available);
    if (!exitStartupAvailable) {
      exitStartupNote.textContent = "Opção de inicialização automática disponível apenas no pacote Windows Release.";
      return;
    }
    const enabled = await window.__TAURI__.core.invoke("startup_is_enabled");
    exitStartupCheckbox.checked = Boolean(enabled);
    exitStartupCheckbox.disabled = false;
    exitStartupNote.textContent = "Preferência aplicada ao usuário atual do Windows.";
  } catch (error) {
    exitStartupAvailable = false;
    exitStartupNote.textContent = `Não foi possível ler a inicialização: ${sanitizeUserError(error, "tente novamente.")}`;
  }
}

$("#exit-app").addEventListener("click", () => void openExitDialog());
$("#close-exit").addEventListener("click", () => exitDialog.close());
$("#exit-cancel").addEventListener("click", () => exitDialog.close());
exitConfirmButton.addEventListener("click", async () => {
  exitConfirmButton.disabled = true;
  if (exitStartupAvailable) {
    try {
      await window.__TAURI__.core.invoke("startup_set_enabled", { enabled: exitStartupCheckbox.checked });
    } catch (error) {
      exitStartupNote.textContent = `Falha ao salvar inicialização: ${sanitizeUserError(error, "tente novamente.")}`;
      exitConfirmButton.disabled = false;
      return;
    }
  }
  await window.__TAURI__.core.invoke("exit_application");
});
// macOS ignores startDragging here: the request reaches tao after the mouse-down was handled, so
// NSApp has no current event to drag with. Follow the pointer and move the window ourselves instead.
const isMacPlatform = /Mac/i.test(navigator.userAgentData?.platform ?? navigator.platform ?? "");
let manualDrag = null;
async function startManualDrag(event) {
  const current = window.__TAURI__?.window?.getCurrentWindow?.();
  const PhysicalPosition = window.__TAURI__?.dpi?.PhysicalPosition;
  if (!current || !PhysicalPosition) return;
  const drag = { startX: event.screenX, startY: event.screenY, lastX: event.screenX, lastY: event.screenY, origin: null, scale: 1, frame: 0 };
  manualDrag = drag;
  try {
    const [origin, scale] = await Promise.all([current.outerPosition(), current.scaleFactor()]);
    drag.origin = origin;
    drag.scale = scale;
  } catch {
    if (manualDrag === drag) manualDrag = null;
    return;
  }
  const move = () => {
    drag.frame = 0;
    if (manualDrag !== drag || !drag.origin) return;
    const x = Math.round(drag.origin.x + (drag.lastX - drag.startX) * drag.scale);
    const y = Math.round(drag.origin.y + (drag.lastY - drag.startY) * drag.scale);
    void current.setPosition(new PhysicalPosition(x, y)).catch(() => {});
  };
  drag.schedule = () => { if (!drag.frame) drag.frame = requestAnimationFrame(move); };
  drag.schedule();
}
window.addEventListener("mousemove", (event) => {
  if (!manualDrag) return;
  if ((event.buttons & 1) === 0) { manualDrag = null; return; }
  manualDrag.lastX = event.screenX;
  manualDrag.lastY = event.screenY;
  manualDrag.schedule?.();
});
window.addEventListener("mouseup", () => { manualDrag = null; });
window.addEventListener("blur", () => { manualDrag = null; });
document.querySelector(".titlebar")?.addEventListener("mousedown", (event) => {
  if (event.button !== 0 || positionLocked) return;
  if (event.target.closest("button, a, input, select")) return;
  if (isMacPlatform) {
    event.preventDefault();
    void startManualDrag(event);
    return;
  }
  void window.__TAURI__?.window?.getCurrentWindow?.().startDragging?.();
});

$("#pending-notifications-toggle").addEventListener("click", async () => {
  const button = $("#pending-notifications-toggle");
  button.disabled = true;
  try {
    notifyPending = await window.__TAURI__.core.invoke("set_pending_notifications", { enabled: !notifyPending });
    updatePendingNotificationsButton();
    $("#settings-status").textContent = "Preferência de avisos salva neste perfil local.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar os avisos: ${sanitizeUserError(error, "tente novamente.")}`;
  } finally { button.disabled = false; }
});

$("#attention-sound-toggle").addEventListener("click", async () => {
  const button = $("#attention-sound-toggle");
  button.disabled = true;
  try {
    const enabled = !soundOnAttention;
    if (enabled && !(await enableAttentionSound())) throw new Error("Áudio indisponível nesta versão.");
    soundOnAttention = await window.__TAURI__.core.invoke("set_attention_sound", { enabled });
    updateAttentionSoundButton();
    if (soundOnAttention) await playAttentionSound();
    $("#settings-status").textContent = "Preferência de som salva neste perfil local.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar o som: ${sanitizeUserError(error, "tente novamente.")}`;
  } finally { button.disabled = false; }
});

$("#renewal-notifications-toggle").addEventListener("click", async () => {
  const button = $("#renewal-notifications-toggle");
  button.disabled = true;
  try {
    notifyRenewals = await window.__TAURI__.core.invoke("set_renewal_notifications", { enabled: !notifyRenewals });
    updateRenewalNotificationsButton();
    $("#settings-status").textContent = "Preferência de avisos salva neste perfil local.";
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível salvar os avisos: ${sanitizeUserError(error, "tente novamente.")}`;
  } finally { button.disabled = false; }
});

$("#refresh-interval").addEventListener("change", async (event) => {
  const select = event.target;
  const previous = refreshIntervalSeconds;
  select.disabled = true;
  try {
    refreshIntervalSeconds = await window.__TAURI__.core.invoke("set_refresh_interval", { seconds: Number(select.value) });
    select.value = String(refreshIntervalSeconds);
    scheduleProviderPolling(refreshIntervalSeconds);
    $("#settings-status").textContent = "Intervalo salvo neste perfil local.";
  } catch (error) {
    select.value = String(previous);
    $("#settings-status").textContent = `Não foi possível salvar o intervalo: ${sanitizeUserError(error, "tente novamente.")}`;
  } finally { select.disabled = false; }
});

$("#position-lock-toggle").addEventListener("click", async () => {
  const button = $("#position-lock-toggle");
  button.disabled = true;
  try {
    const next = transitionPanelState({ positionLocked }, "toggle-position-lock");
    positionLocked = await window.__TAURI__.core.invoke("set_position_locked", { locked: next.positionLocked });
    updatePositionLock();
  } catch (error) {
    $("#settings-status").textContent = `Não foi possível alterar o bloqueio da posição: ${sanitizeUserError(error, "tente novamente.")}`;
  } finally { button.disabled = false; }
});

const HISTORY_GAP_SECONDS = 2 * 3600;
const HISTORY_COLORS = ["#24e5c9","#249eff","#ff6b16","#a78bfa","#f59e0b","#ef4444","#22c55e","#e879f9"];
let historyProvider = null;
let historyHours = 168;
let historyRequest = 0;
let historyPoints = [], historyPage = 0;
let historyOpener = null;

function openHistoryDialog(providerId, opener = null) {
  historyProvider = providerId;
  historyOpener = opener;
  const name = labels[providerId] || providerId;
  $("#history-title").textContent = `Histórico de uso · ${name}`;
  $("#history-provider-label").textContent = name;
  $("#history-status").textContent = "Carregando…";
  const codexBox = $("#history-codex-tokens");
  codexBox.hidden = providerId !== "codex";
  codexBox.replaceChildren();
  for (const btn of document.querySelectorAll(".history-range")) {
    const active = Number(btn.dataset.hours) === historyHours;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", String(active));
  }
  $("#history-dialog").showModal();
  void loadHistoryChart();
}

async function loadHistoryChart() {
  if (!historyProvider) return;
  const providerId = historyProvider;
  const request = ++historyRequest;
  const stale = () => historyProvider !== providerId || request !== historyRequest;
  $("#history-status").textContent = "Carregando…";
  $("#history-samples").hidden = true;
  try {
    const points = await window.__TAURI__.core.invoke("usage_history", { providerId, rangeHours: historyHours });
    if (stale()) return;
    historyPoints = points || [];
    historyPage = 0;
    drawHistoryChart(historyPoints);
    renderHistorySamples();
    const n = (points || []).length;
    $("#history-status").textContent = n ? `${n} amostras · dados locais · sem telemetria` : "Sem dados ainda · dados locais · sem telemetria";
  } catch (err) {
    if (stale()) return;
    $("#history-status").textContent = `Erro ao carregar histórico: ${err}`;
    historyPoints = [];
    historyPage = 0;
    drawHistoryChart([]);
    renderHistorySamples();
  }
  if (providerId === "codex") void loadCodexTokenUsage(providerId, request);
}

function renderHistorySamples() {
  const result = historySamplePage(historyPoints, historyPage);
  historyPage = result.page;
  const table = $("#history-samples");
  table.hidden = !result.points.length;
  const rows = $("#history-sample-rows");
  rows.replaceChildren();
  if (table.hidden) return;
  const dateTime = new Intl.DateTimeFormat("pt-BR", { dateStyle: "short", timeStyle: "medium" });
  const percent = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 2 });
  for (const sample of result.points) {
    const row = document.createElement("tr");
    const when = Number.isFinite(sample.ts) ? dateTime.format(sample.ts * 1000) : "—";
    const windowLabel = [sample.windowGroup, sample.windowLabel].filter(Boolean).join(" · ");
    const used = Number.isFinite(sample.usedPercent) ? `${percent.format(sample.usedPercent)}%` : "—";
    for (const value of [when, windowLabel, used, sample.amount || "—"]) {
      const cell = document.createElement("td");
      cell.textContent = value;
      row.append(cell);
    }
    rows.append(row);
  }
  $("#history-samples-page").textContent = `Página ${historyPage + 1} de ${result.pageCount}`;
  $("#history-samples-prev").disabled = historyPage === 0;
  $("#history-samples-next").disabled = historyPage === result.pageCount - 1;
}

for (const [id, step] of [["history-samples-prev", -1], ["history-samples-next", 1]]) {
  document.getElementById(id).addEventListener("click", () => {
    historyPage += step;
    renderHistorySamples();
    if (document.getElementById(id).disabled) $("#history-samples-page").focus();
  });
}

function fmtTokens(n) {
  const v = Number(n || 0);
  if (v >= 1000000) return (v/1000000).toLocaleString('pt-BR', {maximumFractionDigits:2}) + 'M';
  if (v >= 1000) return (v/1000).toLocaleString('pt-BR', {maximumFractionDigits:1}) + 'k';
  return v.toLocaleString('pt-BR');
}
function fmtTs(ts) {
  if (!ts) return '—';
  const d = new Date(Number(ts) * 1000);
  return d.toLocaleString('pt-BR', { day:'2-digit', month:'2-digit', hour:'2-digit', minute:'2-digit' });
}

// Builds a table with DOM nodes only: model names and providers come from another
// program's local database and must never be parsed as HTML.
function buildTable(headers, rows, emptyText) {
  const table = document.createElement("table");
  table.className = "history-token-table";
  const head = table.createTHead().insertRow();
  for (const [text, numeric] of headers) {
    const th = document.createElement("th");
    th.scope = "col";
    th.textContent = text;
    if (numeric) th.className = "num";
    head.append(th);
  }
  const body = table.createTBody();
  for (const cells of rows) {
    const tr = body.insertRow();
    cells.forEach((text, index) => {
      const td = tr.insertCell();
      td.textContent = text;
      if (headers[index][1]) td.className = "num";
    });
  }
  if (!rows.length) {
    const td = body.insertRow().insertCell();
    td.colSpan = headers.length;
    td.textContent = emptyText;
  }
  return table;
}

async function loadCodexTokenUsage(providerId, request) {
  const box = $("#history-codex-tokens");
  if (providerId !== "codex" || historyProvider !== "codex") { box.hidden = true; return; }
  box.hidden = false;
  box.replaceChildren();
  const title = document.createElement("h3");
  title.textContent = "Consumo de tokens (Codex local · só metadados)";
  const meta = document.createElement("div");
  meta.className = "token-meta";
  meta.textContent = "Lendo os contadores do banco local do Codex (somente leitura; sem títulos, prompts ou caminhos)…";
  box.append(title, meta);
  try {
    const report = await window.__TAURI__.core.invoke("codex_token_usage", { rangeHours: historyHours });
    if (historyProvider !== "codex" || request !== historyRequest) return;
    box.replaceChildren(title);
    const meta2 = document.createElement("div");
    meta2.className = "token-meta";
    const src = report.source_db ? ` · fonte: ${report.source_db}` : "";
    meta2.textContent = `Tokens acumulados das threads atualizadas no período: ${fmtTokens(report.total_tokens)}${src} · o contador do Codex é por thread, não por período · sem telemetria`;
    box.append(meta2);

    const grid = document.createElement("div");
    grid.className = "history-token-grid";

    const left = document.createElement("div");
    const h1 = document.createElement("h3"); h1.textContent = "Por modelo";
    left.append(h1, buildTable(
      [["Modelo"], ["Provider"], ["Tokens", true], ["Threads", true]],
      (report.by_model || []).map((m) => [
        m.model || "modelo não informado",
        m.model_provider || "—",
        fmtTokens(m.tokens_used),
        Number(m.thread_count || 0).toLocaleString("pt-BR"),
      ]),
      "Sem dados no período.",
    ));

    const right = document.createElement("div");
    const h2 = document.createElement("h3"); h2.textContent = "Threads com maior consumo";
    right.append(h2, buildTable(
      [["Modelo"], ["Tokens", true], ["Atualizado"]],
      (report.top_threads || []).map((th) => [
        th.model || "modelo não informado",
        fmtTokens(th.tokens_used),
        fmtTs(th.updated_at),
      ]),
      "Sem threads com tokens no período.",
    ));

    grid.append(left, right);
    box.append(grid);
  } catch (err) {
    if (historyProvider !== "codex" || request !== historyRequest) return;
    meta.textContent = `Não foi possível ler tokens locais do Codex: ${err}`;
  }
}

function parseAmountValue(amount, label) {
  if (!amount) return null;
  const s = String(amount);
  const norm = (v) => {
    // pt-BR: 1.234,56 or 12,50 ; en: 1234.56
    v = String(v).trim();
    if (/,\d{1,2}$/.test(v)) return parseFloat(v.replace(/\./g, '').replace(',', '.'));
    return parseFloat(v.replace(/,/g, ''));
  };
  let m = s.match(/US\$\s*([\d.,]+)\s*de\s*US\$\s*([\d.,]+)/i);
  if (m) {
    const remaining = norm(m[1]);
    const total = norm(m[2]);
    if (!Number.isFinite(remaining) || !Number.isFinite(total)) return null;
    const isBalance = /saldo|balance|cr[eé]dit/i.test(label || '');
    return { value: isBalance ? remaining : Math.max(0, total - remaining), unit: 'USD', kind: isBalance ? 'balance' : 'used' };
  }
  m = s.match(/US\$\s*([\d.,]+)\s*(gastos|spent|used)/i);
  if (m) {
    const v = norm(m[1]); if (!Number.isFinite(v)) return null;
    return { value: v, unit: 'USD', kind: 'spent' };
  }
  m = s.match(/([\d.,]+)\s*de\s*([\d.,]+)\s*cr[eé]ditos?/i);
  if (m) {
    const remaining = norm(m[1]); const total = norm(m[2]);
    if (!Number.isFinite(remaining) || !Number.isFinite(total)) return null;
    const isBalance = /saldo|balance|cr[eé]dit/i.test(label || '');
    return { value: isBalance ? remaining : Math.max(0, total - remaining), unit: 'créditos', kind: isBalance ? 'balance' : 'used' };
  }
  m = s.match(/([\d.,]+)\s*cr[eé]ditos?\s*(usados|used)/i);
  if (m) {
    const v = norm(m[1]); if (!Number.isFinite(v)) return null;
    return { value: v, unit: 'créditos', kind: 'spent' };
  }
  return null;
}

function drawHistoryChart(points) {
  const canvas = $("#history-chart");
  const empty = $("#history-empty");
  const legend = $("#history-legend");
  const ctx = canvas.getContext("2d");
  const dpr = window.devicePixelRatio || 1;
  const cssW = canvas.clientWidth || 760;
  const cssH = 280;
  canvas.width = Math.floor(cssW * dpr);
  canvas.height = Math.floor(cssH * dpr);
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, cssW, cssH);

  legend.replaceChildren();
  canvas.setAttribute("aria-label", "Gráfico de histórico de uso, sem dados");
  if (!points.length) { empty.hidden = false; return; }
  empty.hidden = true;

  const groups = new Map();
  for (const p of points) {
    const key = `${p.windowGroup || ""}::${p.windowLabel}`;
    if (!groups.has(key)) groups.set(key, { label: p.windowGroup ? `${p.windowGroup} · ${p.windowLabel}` : p.windowLabel, points: [], mode: null });
    groups.get(key).points.push(p);
  }

  // Decide mode per group: absolute (USD/credits) when amount is parseable, else percent.
  for (const [, g] of groups) {
    let absCount = 0;
    for (const p of g.points) {
      const parsed = parseAmountValue(p.amount, g.label);
      p._abs = parsed;
      if (parsed) absCount++;
    }
    g.mode = absCount >= Math.max(1, g.points.length * 0.5) ? 'abs' : 'pct';
    // keep unit for abs groups
    const firstAbs = g.points.find(p => p._abs);
    g.unit = firstAbs?._abs?.unit || '';
  }

  const hasAbs = [...groups.values()].some(g => g.mode === 'abs');
  const hasPct = [...groups.values()].some(g => g.mode === 'pct');
  const pad = { l: hasAbs ? 56 : 44, r: hasPct && hasAbs ? 44 : 16, t: 14, b: 28 };
  const W = cssW - pad.l - pad.r;
  const H = cssH - pad.t - pad.b;
  const minT = Math.min(...points.map(p => p.ts));
  const maxT = Math.max(...points.map(p => p.ts));
  const spanT = Math.max(1, maxT - minT);
  const xFor = (ts) => pad.l + ((ts - minT) / spanT) * W;

  const absValues = [];
  for (const [, g] of groups) if (g.mode === 'abs') for (const p of g.points) if (p._abs) absValues.push(p._abs.value);
  let absMax = absValues.length ? Math.max(...absValues) : 1;
  if (absMax <= 0) absMax = 1;
  // nice ceiling
  const niceMax = (v) => {
    const pow = Math.pow(10, Math.floor(Math.log10(v)));
    const n = v / pow;
    const nice = n <= 1 ? 1 : n <= 2 ? 2 : n <= 5 ? 5 : 10;
    return nice * pow;
  };
  absMax = niceMax(absMax * 1.1);

  const yForPct = (pct) => pad.t + H - (Math.max(0, Math.min(100, pct)) / 100) * H;
  const yForAbs = (v) => pad.t + H - (Math.max(0, Math.min(absMax, v)) / absMax) * H;

  // grid (use percent grid if mixed/pct, else absolute grid)
  ctx.strokeStyle = "#1d2738";
  ctx.lineWidth = 1;
  if (hasPct || !hasAbs) {
    for (let pct = 0; pct <= 100; pct += 25) {
      const y = yForPct(pct);
      ctx.beginPath(); ctx.moveTo(pad.l, y); ctx.lineTo(pad.l + W, y); ctx.stroke();
      ctx.fillStyle = "#9aa7be";
      ctx.font = "11px JetBrains Mono, monospace";
      ctx.textAlign = hasAbs ? "right" : "right";
      if (!(hasAbs && hasPct)) { ctx.fillText(`${pct}%`, pad.l - 6, y + 3); }
      else { ctx.fillText(`${pct}%`, pad.l + W + 6, y + 3); ctx.textAlign = "left"; }
    }
  }
  if (hasAbs) {
    const absTicks = 4;
    for (let i = 0; i <= absTicks; i++) {
      const v = (absMax * i / absTicks);
      const y = yForAbs(v);
      if (!hasPct) {
        ctx.strokeStyle = "#1d2738";
        ctx.beginPath(); ctx.moveTo(pad.l, y); ctx.lineTo(pad.l + W, y); ctx.stroke();
      }
      ctx.fillStyle = "#9aa7be";
      ctx.font = "11px JetBrains Mono, monospace";
      ctx.textAlign = "right";
      const unit = [...groups.values()].find(g=>g.mode==='abs')?.unit || '';
      const label = unit === 'USD' ? `US$ ${v.toLocaleString('pt-BR',{minimumFractionDigits:2, maximumFractionDigits:2})}` : `${v.toLocaleString('pt-BR',{maximumFractionDigits:0})}`;
      ctx.fillText(label, pad.l - 6, y + 3);
    }
  }
  if (hasAbs && hasPct) {
    // right axis label hint
    ctx.fillStyle = "#9aa7be"; ctx.font = "11px JetBrains Mono, monospace"; ctx.textAlign = "left";
    ctx.fillText('%', pad.l + W + 6, pad.t - 2);
  }

  // x labels
  ctx.fillStyle = "#9aa7be";
  ctx.font = "11px JetBrains Mono, monospace";
  ctx.textAlign = "center";
  const tickCount = 5;
  for (let i = 0; i <= tickCount; i++) {
    const ts = minT + (spanT * i / tickCount);
    const x = xFor(ts);
    const d = new Date(ts * 1000);
    const label = spanT > 2 * 24 * 3600
      ? d.toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit" })
      : d.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
    ctx.fillText(label, x, pad.t + H + 18);
  }

  let colorIdx = 0;
  for (const [, g] of groups) {
    const color = HISTORY_COLORS[colorIdx % HISTORY_COLORS.length];
    colorIdx++;
    const pts = g.points.slice().sort((a, b) => a.ts - b.ts);
    if (!pts.length) continue;
    ctx.strokeStyle = color;
    ctx.lineWidth = 2;
    ctx.beginPath();
    let started = false;
    let previousTs = null;
    const lonely = [];
    for (const p of pts) {
      const x = xFor(p.ts);
      const y = g.mode === 'abs' ? (p._abs ? yForAbs(p._abs.value) : null) : yForPct(p.usedPercent);
      if (y == null) { started = false; previousTs = null; continue; }
      // No line across periods with no samples (app closed): a straight segment would invent values.
      if (started && p.ts - previousTs > HISTORY_GAP_SECONDS) started = false;
      if (!started) { ctx.moveTo(x, y); started = true; lonely.push([x, y]); } else { ctx.lineTo(x, y); lonely.pop(); }
      previousTs = p.ts;
    }
    ctx.stroke();
    ctx.fillStyle = color;
    for (const [x, y] of lonely) { ctx.beginPath(); ctx.arc(x, y, 2, 0, Math.PI * 2); ctx.fill(); }
    // last point dot
    const last = [...pts].reverse().find(p => g.mode === 'abs' ? p._abs : true) || pts[pts.length - 1];
    const lastY = g.mode === 'abs' ? (last._abs ? yForAbs(last._abs.value) : null) : yForPct(last.usedPercent);
    if (lastY != null) {
      ctx.fillStyle = color;
      ctx.beginPath(); ctx.arc(xFor(last.ts), lastY, 3, 0, Math.PI * 2); ctx.fill();
    }

    const item = document.createElement("span");
    item.className = "history-legend-item";
    const sw = document.createElement("span");
    sw.className = "history-legend-swatch";
    sw.style.background = color;
    const txt = document.createElement("span");
    let valLabel;
    if (g.mode === 'abs' && last._abs) {
      const u = last._abs.unit === 'USD' ? 'US$' : last._abs.unit;
      const v = last._abs.value.toLocaleString('pt-BR', {minimumFractionDigits: last._abs.unit === 'USD' ? 2 : 0, maximumFractionDigits: 2});
      valLabel = `${u} ${v}`;
    } else {
      const amt = last.amount ? ` · ${last.amount}` : '';
      valLabel = `${Math.round(last.usedPercent)}%${amt}`;
    }
    txt.textContent = `${g.label} (${valLabel})`;
    item.append(sw, txt);
    legend.append(item);
  }
  // The canvas is opaque to screen readers: summarize the same values the legend shows.
  canvas.setAttribute("aria-label", `Gráfico de histórico de uso: ${[...legend.children].map((item) => item.textContent).join("; ")}`);
}

const historyDialog = $("#history-dialog");
$("#close-history").addEventListener("click", () => historyDialog.close());
historyDialog.addEventListener("click", (event) => { if (event.target === historyDialog) historyDialog.close(); });
// Esc and the close button both end here: drop pending loads and give focus back to the card menu.
historyDialog.addEventListener("close", () => {
  historyProvider = null;
  historyRequest++;
  const opener = historyOpener;
  historyOpener = null;
  if (opener?.isConnected) opener.focus();
});
for (const btn of document.querySelectorAll(".history-range")) {
  btn.addEventListener("click", () => {
    historyHours = Number(btn.dataset.hours) || 168;
    for (const b of document.querySelectorAll(".history-range")) {
      b.classList.toggle("active", b === btn);
      b.setAttribute("aria-pressed", String(b === btn));
    }
    void loadHistoryChart();
  });
}

async function refreshStartupControl(button, note, available) {
  if (!button || !note) return;
  if (!available) {
    button.disabled = true;
    button.textContent = "Indisponível";
    note.textContent = "Disponível na versão instalada para Windows.";
    return;
  }
  try {
    const enabled = await window.__TAURI__.core.invoke("startup_is_enabled");
    button.disabled = false;
    button.textContent = enabled ? "Ligado" : "Desligado";
    button.setAttribute("aria-pressed", String(Boolean(enabled)));
    note.textContent = "Abre o QuotaDesk quando você entra no Windows";
  } catch (error) {
    button.disabled = true;
    button.textContent = "Indisponível";
    note.textContent = `Não foi possível ler a configuração: ${sanitizeUserError(error, "tente novamente.")}`;
  }
}

async function toggleStartupControl(button, note) {
  if (!button || !note) return;
  button.disabled = true;
  try {
    const enabled = await window.__TAURI__.core.invoke("startup_is_enabled");
    await window.__TAURI__.core.invoke("startup_set_enabled", { enabled: !enabled });
    await refreshStartupControl(button, note, true);
    if (button.id === "welcome-startup-toggle") {
      await refreshStartupControl($("#startup-toggle"), $("#startup-note"), true);
    }
  } catch (error) {
    note.textContent = `Não foi possível alterar: ${sanitizeUserError(error, "tente novamente.")}`;
    button.disabled = false;
  }
}

async function refreshStartupSetting(available) {
  await refreshStartupControl($("#startup-toggle"), $("#startup-note"), available);
}

async function refreshAllProviders(force = false) {
  if (uiDemoMode) { applyDemoData(); return; }
  const requests = [
    refreshStatuses(force && visibleProviders.includes("claude")),
    refreshPendingSessions(),
  ];
  if (visibleProviders.includes("codex")) requests.push(refreshProviderQuota("codex", "codex_quota", force));
  if (visibleProviders.includes("claude")) requests.push(refreshProviderQuota("claude", "claude_quota", force));
  if (visibleProviders.includes("antigravity") || turingActive()) requests.push(refreshAntigravity(force));
  if (visibleProviders.includes("figma")) requests.push(refreshFigmaHealth());
  if (visibleProviders.includes("magnific")) requests.push(refreshMcpQuota("magnific"));
  if (visibleProviders.includes("openrouter")) requests.push(refreshMcpQuota("openrouter"));
  if (turingActive()) requests.push(pushTuringFrame());
  markProviderPollStarted();
  await Promise.allSettled(requests);
}

/** Repaints from the app's caches after a reading made with the panel hidden. */
function applyBackgroundReading(providers) {
  if (panelVisible || !providerUiReady) return;
  void refreshStatuses();
  for (const id of Array.isArray(providers) ? providers : []) {
    if (id === "antigravity") void refreshAntigravity();
    else if (id === "openrouter") void refreshMcpQuota(id);
    else void refreshProviderQuota(id, `${id}_quota`);
  }
}

function markProviderPollStarted() {
  const label = $("#last-refresh");
  if (label) label.textContent = new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

async function requestManualRefresh() {
  const button = $("#refresh-providers");
  if (button.disabled) return;
  button.disabled = true;
  button.classList.add("is-refreshing");
  button.setAttribute("aria-busy", "true");
  try {
    await refreshAllProviders(true);
  } finally {
    button.classList.remove("is-refreshing");
    button.removeAttribute("aria-busy");
    button.disabled = false;
    nextPollDeadline = Date.now() + refreshIntervalSeconds * 1000;
    updateRefreshRing();
  }
}

$("#refresh-providers").addEventListener("click", () => void requestManualRefresh());

$("#startup-toggle").addEventListener("click", async () => {
  await toggleStartupControl($("#startup-toggle"), $("#startup-note"));
});

let lastModalOpen = null;
function syncModalOpenState() {
  const open = [...document.querySelectorAll("dialog")].some((dialog) => dialog.open);
  if (open === lastModalOpen) return;
  lastModalOpen = open;
  void window.__TAURI__.core.invoke("set_panel_modal_open", { open }).catch(() => {});
}
const modalObserver = new MutationObserver(syncModalOpenState);
for (const dialog of document.querySelectorAll("dialog")) {
  modalObserver.observe(dialog, { attributes: true, attributeFilter: ["open"] });
  dialog.addEventListener("close", syncModalOpenState);
}
syncModalOpenState();
