import { orderedVisibleProviders, refreshIntervalMilliseconds } from "./dock-model.js";

const invoke = (name, args = {}) => window.__TAURI__.core.invoke(name, args);
const dock = document.querySelector("#dock");
const items = document.querySelector("#dock-items");
const pin = document.querySelector("#dock-pin");
const labels = { codex: "Codex", claude: "Claude", antigravity: "Antigravity", magnific: "Magnific", figma: "Figma Agent", openrouter: "OpenRouter" };
const colors = { codex: "#e9edf5", claude: "#f07b48", antigravity: "#927de6", magnific: "#b78aff", figma: "#34acd1", openrouter: "#75a9ff" };
const stateText = { working: "Em uso", idle: "Disponível", waiting: "Aguardando", unknown: "Sem dados" };
let settings = null, leaveTimer = 0, refreshing = false, refreshTimer = 0, scheduledRefreshMs = 0;

function scheduleRefresh(seconds) {
  const intervalMs = refreshIntervalMilliseconds(seconds);
  if (intervalMs === scheduledRefreshMs) return;
  scheduledRefreshMs = intervalMs;
  window.clearInterval(refreshTimer);
  refreshTimer = window.setInterval(() => void refresh(), intervalMs);
}

function quotaLabel(window) {
  const label = String(window.label ?? "Limite");
  if (/5\s*h|5 horas|session/i.test(label)) return "Sessão";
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

function makeItem(id, snapshot, status) {
  const quota = id === "antigravity" ? snapshot?.quota : snapshot;
  const windows = relevantWindows(id, snapshot);
  const state = id === "antigravity" ? snapshot?.activity_state : status?.state;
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

async function refresh() {
  if (refreshing) return;
  refreshing = true;
  try {
    settings = await invoke("window_preferences");
    scheduleRefresh(settings.refresh_interval_seconds);
    document.body.classList.toggle("is-expanded", Boolean(settings.dock_pinned));
    document.body.classList.remove("edge-left", "edge-right", "edge-top", "edge-bottom");
    document.body.classList.add(`edge-${settings.dock_edge ?? "right"}`);
    pin.setAttribute("aria-pressed", String(Boolean(settings.dock_pinned)));
    pin.title = settings.dock_pinned ? "Permitir que a barra recolha" : "Manter barra aberta";
    const shown = orderedVisibleProviders(settings, Object.keys(labels));
    if (!shown.length) {
      items.replaceChildren();
      return;
    }
    const [providerState, ...snapshots] = await Promise.all([
      invoke("provider_statuses", { force: false }),
      ...shown.map((id) => readProvider(id))
    ]);
    const byId = new Map(providerState.providers.map((item) => [item.id, item]));
    items.replaceChildren(...shown.map((id, index) => makeItem(id, snapshots[index], byId.get(id))));
  } catch {
    items.replaceChildren();
  } finally { refreshing = false; }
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

scheduleRefresh(15);
await refresh();
