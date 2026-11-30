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
  result.pace = delta > 3 ? { text: `${Math.round(delta)} pts acima do ritmo`, tone: delta > 15 ? "bad" : "warn" }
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
