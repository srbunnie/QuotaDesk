// Text and gauges of the notification-area icon. Pure, so it runs under node --test.

/** NOTIFYICONDATAW.szTip holds 128 UTF-16 units, the last one being the terminator. */
export const TRAY_TOOLTIP_LIMIT = 127;

/** Age of a reading in the shortest useful form, or "" when its time is unknown. */
export function readingAge(checkedAt, nowSeconds) {
  if (!Number.isFinite(checkedAt)) return "";
  const minutes = Math.max(0, Math.floor((nowSeconds - checkedAt) / 60));
  if (minutes < 1) return "há menos de 1 min";
  if (minutes < 60) return `há ${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 48 ? `há ${hours} h` : `há ${Math.floor(hours / 24)} d`;
}

/** Whole percent for display: only an exhausted balance shows 0, and only a full one 100. */
export function wholePercent(remaining) {
  if (remaining <= 0) return 0;
  return remaining >= 100 ? 100 : Math.min(99, Math.max(1, Math.round(remaining)));
}

/**
 * One line per provider. The balance always comes before the activity, so when the text
 * does not fit Windows' limit the activity goes first and whole lines go last.
 */
export function trayTooltip(entries, limit = TRAY_TOOLTIP_LIMIT) {
  if (!entries.length) return "QuotaDesk";
  const line = (entry, detailed) => {
    if (entry.density === "state") return `${entry.name}: ${entry.activity}`;
    if (entry.remaining === null) return `${entry.name}: sem dados`;
    const balance = `${entry.name}: ${wholePercent(entry.remaining)}%`;
    if (entry.stale) return `${balance} (${entry.age || "antigo"})`;
    return detailed ? `${balance} restante · ${entry.activity}` : balance;
  };
  for (const detailed of [true, false]) {
    const text = entries.map((entry) => line(entry, detailed)).join("\n");
    if (text.length <= limit) return text;
  }
  const kept = [];
  for (const entry of entries) {
    const text = [...kept, line(entry, false)].join("\n");
    if (text.length + 2 > limit) break;
    kept.push(line(entry, false));
  }
  return [...kept, "…"].join("\n");
}
