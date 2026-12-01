const PROVIDER_IDS = ["codex", "claude", "antigravity", "magnific", "figma", "openrouter"];
const REFRESH_INTERVALS_SECONDS = new Set([15, 30, 60]);

export function orderedVisibleProviders(settings, providerIds = PROVIDER_IDS) {
  const order = Array.isArray(settings?.provider_order) && settings.provider_order.length
    ? settings.provider_order
    : providerIds;
  const visible = Array.isArray(settings?.visible_providers)
    ? new Set(settings.visible_providers)
    : new Set(providerIds);
  const known = new Set(providerIds);
  return order.filter((id) => known.has(id) && visible.has(id));
}

export function quotaWindowKind(label, window = null) {
  const text = String(label ?? "");
  if (/5\s*h|5 horas|session|sess[aã]o/i.test(text)) return "five_hour";
  if (/week|seman|weekly/i.test(text)) return "weekly";
  if (/custo\s*api|consumo\s*api|api\s*cost/i.test(text)) return "api_cost";
  if (/cr[eé]dit|saldo|balance/i.test(text) || window?.amount != null) return "credits";
  return "other";
}

export function filterVisibleWindows(windows, id, settings) {
  const source = Array.isArray(windows) ? [...windows] : [];
  let list = source;
  if (id === "antigravity" && settings?.antigravity_group) {
    const selected = list.filter((item) => item.group === settings.antigravity_group || String(item.label ?? "").startsWith(`${settings.antigravity_group} ·`));
    if (selected.length) list = selected;
  }
  const hidden = new Set(Array.isArray(settings?.hidden_windows?.[id]) ? settings.hidden_windows[id] : []);
  const showFiveHour = settings?.show_five_hour !== false;
  const showWeekly = settings?.show_weekly !== false;
  const creditMode = settings?.credit_display_mode ?? "both";
  return list.filter((item) => {
    const kind = quotaWindowKind(item?.label, item);
    if (kind === "five_hour" && (!showFiveHour || hidden.has("five_hour"))) return false;
    if (kind === "weekly" && (!showWeekly || hidden.has("weekly"))) return false;
    if (kind === "api_cost" && (creditMode === "credits" || hidden.has("api_cost"))) return false;
    if (kind === "credits" && (creditMode === "api_cost" || hidden.has("credits"))) return false;
    if (kind === "other" && hidden.has("other")) return false;
    return true;
  });
}

export function refreshIntervalMilliseconds(value) {
  const seconds = Number(value);
  return REFRESH_INTERVALS_SECONDS.has(seconds) ? seconds * 1000 : 15_000;
}

const HOUR = 3600, DAY = 86400;

/** Length of a quota window from its label, or null when the label does not say (credits, custom windows). */
export function windowDurationSeconds(label) {
  const text = String(label ?? "");
  if (/5\s*h|5\s*hor|session|sess[aã]o/i.test(text)) return 5 * HOUR;
  if (/seman|week/i.test(text)) return 7 * DAY;
  if (/24\s*h|24\s*hor|di[aá]ri|daily/i.test(text)) return DAY;
  return null;
}

export function formatSpan(seconds) {
  const total = Math.max(0, Math.round(seconds));
  const days = Math.floor(total / DAY), hours = Math.floor((total % DAY) / HOUR), minutes = Math.floor((total % HOUR) / 60);
  if (days > 0) return `${days}d ${hours}h`;
  if (hours > 0) return `${hours}h ${String(minutes).padStart(2, "0")}min`;
  return `${Math.max(1, minutes)}min`;
}

/**
 * What the hover bubble says about one window: time to renewal, pace against an even spend and where the
 * current rate leads. Tones: "good", "warn", "bad", "muted". Nothing is invented when data is missing.
 */
export function quotaForecast(window, nowSeconds = Date.now() / 1000, stale = false) {
  const used = Number(window?.used_percent);
  const usedKnown = Number.isFinite(used);
  const resetAt = Number.isFinite(window?.resets_at) ? window.resets_at : null;
  const duration = windowDurationSeconds(window?.label);
  const left = resetAt === null ? null : resetAt - nowSeconds;
  const renewal = left === null ? (window?.amount ? "" : "Renovação indisponível")
    : left <= 0 ? "Renovação pendente" : `Renova em ${formatSpan(left)}`;
  const result = { renewal, pace: null, forecast: null };
  if (stale) { result.forecast = { text: "Leitura antiga, sem previsão", tone: "muted" }; return result; }
  if (!usedKnown || left === null || left <= 0) return result;
  if (used >= 100) { result.forecast = { text: `Esgotada · volta em ${formatSpan(left)}`, tone: "bad" }; return result; }
  if (!duration) return result;
  const elapsed = duration - left;
  if (elapsed < duration * 0.02) { result.forecast = { text: "Previsão após mais uso", tone: "muted" }; return result; }
  const delta = used - (elapsed / duration) * 100;
  result.pace = delta > 3 ? { text: `${Math.round(delta)} pts acima do ritmo`, tone: delta > 10 ? "bad" : "warn" }
    : delta < -3 ? { text: `${Math.round(-delta)} pts de folga`, tone: "good" }
      : { text: "no ritmo", tone: "good" };
  if (used < 1) { result.forecast = { text: "Previsão após mais uso", tone: "muted" }; return result; }
  const emptyAt = nowSeconds + elapsed * (100 - used) / used;
  if (emptyAt < resetAt) {
    const when = new Date(emptyAt * 1000);
    const time = when.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
    // Another day reads as "sex 02:39", like the WinForms notch.
    const clock = when.toDateString() === new Date(nowSeconds * 1000).toDateString() ? time
      : `${when.toLocaleDateString("pt-BR", { weekday: "short" }).replace(".", "")} ${time}`;
    result.forecast = { text: `Esgota em ~${formatSpan(emptyAt - nowSeconds)} (${clock})`, tone: "bad" };
  } else {
    const leftover = Math.max(0, Math.min(100, 100 - used * duration / elapsed));
    result.forecast = { text: `Dura até renovar · sobram ~${Math.round(leftover)}%`, tone: "good" };
  }
  return result;
}

export function formatResetCredits(resets, nowSeconds = Date.now() / 1000) {
  if (!resets || !Number.isFinite(Number(resets.available))) return null;
  const available = Math.max(0, Math.floor(Number(resets.available)));
  const futureExpiries = Array.isArray(resets.expirations)
    ? resets.expirations
      .map(Number)
      .filter((ts) => Number.isFinite(ts) && ts > nowSeconds)
      .sort((a, b) => a - b)
    : [];
  const nextExpiry = futureExpiries.length ? futureExpiries[0] : null;
  const expiryShort = nextExpiry === null ? "" : `expira em ${formatSpan(nextExpiry - nowSeconds)}`;
  const countLabel = available === 0
    ? "0 resets disponíveis"
    : available === 1
      ? "1 reset disponível"
      : `${available} resets disponíveis`;
  const tooltipLines = [`${countLabel} nesta conta`];
  for (const ts of futureExpiries) {
    const dt = new Date(ts * 1000);
    tooltipLines.push(
      `Expira em ${formatSpan(ts - nowSeconds)} (${dt.toLocaleDateString("pt-BR")} ${dt.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })})`
    );
  }
  return {
    available,
    badge: `↻ ${available}`,
    countLabel,
    expiryShort,
    nextExpiry,
    tooltip: tooltipLines.join("\n"),
  };
}
