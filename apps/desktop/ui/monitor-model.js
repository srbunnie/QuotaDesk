const DEFAULT_WINDOWS = {
  codex: ["5 horas", "Semanal"],
  claude: ["5 horas", "Semanal"],
  magnific: ["Créditos"],
  openrouter: ["Créditos"],
  antigravity: ["Limites"],
  figma: ["Limites"],
};

function normalizedOrder(providers, savedOrder) {
  const ids = new Set(providers.map((provider) => provider.id));
  const seen = new Set();
  const result = [];
  for (const id of [...(Array.isArray(savedOrder) ? savedOrder : []), ...providers.map((provider) => provider.id)]) {
    if (ids.has(id) && !seen.has(id)) { seen.add(id); result.push(id); }
  }
  return result;
}

export function buildMonitorModel(providers, preferences = {}, pageSize = 3) {
  const safePageSize = Number.isInteger(pageSize) && pageSize > 0 ? pageSize : 3;
  const orderedIds = normalizedOrder(providers, preferences.provider_order);
  const byId = new Map(providers.map((provider) => [provider.id, provider]));
  const requested = new Set(Array.isArray(preferences.visible_providers) ? preferences.visible_providers : orderedIds);
  let visible = orderedIds.filter((id) => requested.has(id));
  if (!visible.length && providers.length) visible = orderedIds;

  const groups = new Map();
  const cards = [];
  for (const id of visible) {
    const provider = byId.get(id);
    if (!provider.category) {
      cards.push({ ...provider, id, memberIds: [id], selectedMember: provider });
      continue;
    }
    const key = provider.category;
    let category = groups.get(key);
    if (!category) {
      category = {
        id: `category:${key}`,
        category: key,
        label: provider.categoryLabel ?? key.replace(/(^|[-_\s])\w/g, (part) => part.toUpperCase()).replace(/[-_]/g, " "),
        memberIds: [],
        members: [],
      };
      groups.set(key, category);
      cards.push(category);
    }
    category.memberIds.push(id);
    category.members.push(provider);
  }

  const selectedMembers = new Map();
  for (const card of cards) {
    if (!card.category) continue;
    const saved = preferences.category_members?.[card.category];
    const selected = card.members.find((member) => member.id === saved) ?? card.members[0];
    card.selectedMember = selected;
    selectedMembers.set(card.id, selected);
  }

  const sliding = Boolean(preferences.sliding);
  const pageCount = sliding
    ? Math.max(1, cards.length - safePageSize + 1)
    : Math.max(1, Math.ceil(cards.length / safePageSize));
  const page = Math.max(1, Math.min(pageCount, Number.isFinite(preferences.page) ? Math.trunc(preferences.page) : 1));
  const startIndex = sliding ? page - 1 : (page - 1) * safePageSize;
  const selected = cards.slice(startIndex, startIndex + safePageSize);
  return {
    providers: cards,
    visibleProviders: cards,
    page,
    pageCount,
    selected,
    orderedProviderIds: visible,
    cycleCategoryMember(categoryId, step) {
      const card = cards.find((candidate) => candidate.id === categoryId && candidate.category);
      if (!card || card.members.length < 2) return card?.selectedMember ?? null;
      const index = card.members.findIndex((member) => member.id === selectedMembers.get(categoryId)?.id);
      const next = card.members[(index + step % card.members.length + card.members.length) % card.members.length];
      selectedMembers.set(categoryId, next);
      card.selectedMember = next;
      return next;
    },
  };
}

export function buildQuotaRows(snapshot = {}, providerId, nowSeconds = Date.now() / 1000) {
  const windows = Array.isArray(snapshot.windows) ? snapshot.windows : [];
  if (!windows.length) {
    const labels = DEFAULT_WINDOWS[providerId] ?? ["Limites"];
    return labels.map((label) => ({
      label,
      kind: providerId === "magnific" || providerId === "openrouter" ? "credit" : "quota",
      status: "missing",
      usedPercent: null,
      remainingPercent: null,
      amount: null,
      resetAt: null,
      resetHint: snapshot.error ?? "Conecte uma conta para consultar",
      message: snapshot.error ?? null,
      detailText: snapshot.error ?? "Conecte uma conta para consultar",
    }));
  }

  return windows.map((window) => {
    const rawPercent = window.used_percent;
    const usedPercent = typeof rawPercent === "number" && Number.isFinite(rawPercent)
      ? Math.max(0, Math.min(100, rawPercent)) : null;
    const resetAt = typeof window.resets_at === "number" && Number.isFinite(window.resets_at)
      ? window.resets_at : null;
    const expired = resetAt !== null && resetAt <= nowSeconds;
    const status = expired ? "expired" : snapshot.stale ? "stale" : snapshot.error ? "partial" : "available";
    return {
      label: window.label || "Uso",
      group: window.group ?? null,
      kind: window.amount != null || providerId === "magnific" || providerId === "openrouter" ? "credit" : "quota",
      status,
      usedPercent,
      remainingPercent: usedPercent === null ? null : 100 - usedPercent,
      amount: window.amount ?? null,
      resetAt,
      resetHint: resetAt === null ? "Renovação indisponível" : null,
      message: snapshot.error ?? null,
      detailText: quotaDetailText({ label: window.label || "Uso", status, usedPercent, resetAt }, nowSeconds),
    };
  });
}

export function quotaDetailText(row, nowSeconds = Date.now() / 1000) {
  if (row.status === "missing") return row.message ?? "Conecte uma conta para consultar";
  if (row.status === "expired") return "Renovação pendente · aguardando uma nova leitura";
  if (row.resetAt == null) return "Renovação indisponível";
  const secondsLeft = row.resetAt - nowSeconds;
  if (secondsLeft <= 0) return "Renovação pendente · aguardando uma nova leitura";
  if (row.status === "stale") return `Renova em ${formatDuration(secondsLeft)} · leitura antiga, sem previsão`;
  const duration = /5\s*h|5\s*hor/i.test(row.label) ? 5 * 3600
    : /seman|weekly/i.test(row.label) ? 7 * 86400
      : /24\s*h|24\s*hor/i.test(row.label) ? 24 * 3600 : null;
  if (!duration) return `Renova em ${formatDuration(secondsLeft)}`;
  const elapsed = duration - secondsLeft;
  if (elapsed < duration * 0.02) return "Ritmo indisponível · janela recém-iniciada";
  if (row.usedPercent == null) return "Ritmo indisponível · percentual não informado";
  if (row.usedPercent < 1) return "Sem uso nesta janela";
  const depletedAt = nowSeconds + elapsed * (100 - row.usedPercent) / row.usedPercent;
  if (depletedAt < row.resetAt) return `Neste ritmo, a cota acaba por volta de ${new Date(depletedAt * 1000).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}`;
  const remainingAtReset = Math.max(0, Math.min(100, 100 - row.usedPercent * duration / elapsed));
  return `Neste ritmo, sobram ~${Math.round(remainingAtReset)}% na renovação`;
}

function formatDuration(seconds) {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (hours >= 24) return `${Math.floor(hours / 24)}d ${hours % 24}h`;
  if (hours > 0) return `${hours}h ${String(minutes).padStart(2, "0")}min`;
  return `${Math.max(1, minutes)}min`;
}

export function transitionPanelState(state, action) {
  switch (action) {
    case "toggle-compact": return { ...state, compact: !state.compact };
    case "toggle-pin": return { ...state, pinned: !state.pinned };
    case "toggle-position-lock": return { ...state, positionLocked: !state.positionLocked };
    case "hide": return { ...state, visible: false };
    case "show": return { ...state, visible: true };
    default: return { ...state };
  }
}

export function isSettingsPageVisible(page, activeTab) {
  return ["geral", "conexoes", "cartoes", "tela-usb", "aparencia", "avisos", "sobre"].includes(page) && page === activeTab;
}

export function quotaReadingState(quota) {
  if (!quota) return "pending";
  if (quota.stale && quota.windows?.length) return "stale";
  // An error next to current windows is a warning about something else, shown on the card.
  if (quota.windows?.length) return "live";
  return "offline";
}

/**
 * Answers may arrive in another order than they left the app. The app numbers them; without a
 * number (a failure to ask), the moment of the question decides. Nothing says whether an answer
 * asked before a failure is from before it too, so it only counts after asking again.
 * Returns "show", "old" or "confirm".
 */
export function createAnswerOrder() {
  let asked = 0;
  const last = new Map();
  return {
    ask(id) {
      const turn = ++asked;
      return (sequence) => {
        const shown = last.get(id) ?? { turn: 0, sequence: 0, failed: 0 };
        const numbered = Number.isFinite(sequence);
        if (numbered ? sequence < shown.sequence : turn < shown.turn) return "old";
        if (numbered && turn < shown.failed) return "confirm";
        last.set(id, {
          turn: Math.max(turn, shown.turn),
          sequence: numbered ? sequence : shown.sequence,
          failed: numbered ? shown.failed : turn,
        });
        return "show";
      };
    },
  };
}

export function recordValidReading(readings, id, quota) {
  const at = Number(quota?.checked_at);
  if (!id || (quota?.error && quota.stale) || !quota?.windows?.length || !Number.isFinite(at) || at <= 0) return;
  readings.set(id, Math.max(readings.get(id) ?? 0, at));
}

/** Reads "lat, lon" typed by the user (dot or comma decimals); returns null when it is a place name. */
export function parseCoordinates(text) {
  const match = String(text ?? "").trim().match(/^(-?\d{1,2}(?:[.,]\d+)?)\s*[;,\s]\s*(-?\d{1,3}(?:[.,]\d+)?)$/);
  if (!match) return null;
  const latitude = Number(match[1].replace(",", "."));
  const longitude = Number(match[2].replace(",", "."));
  if (!Number.isFinite(latitude) || !Number.isFinite(longitude)) return null;
  if (latitude < -90 || latitude > 90 || longitude < -180 || longitude > 180) return null;
  return { latitude, longitude };
}

export function formatTemperature(celsius, unit = "c") {
  if (celsius == null || !Number.isFinite(Number(celsius))) return unit === "f" ? "--°F" : "--°C";
  return unit === "f" ? `${Math.round(Number(celsius) * 9 / 5 + 32)}°F` : `${Math.round(Number(celsius))}°C`;
}

export function menuNavigationIndex(key, current, count) {
  if (count < 1) return -1;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  if (key === "ArrowDown") return (current + 1) % count;
  if (key === "ArrowUp") return current <= 0 ? count - 1 : current - 1;
  return -1;
}

export function historySamplePage(points, requestedPage) {
  const pageSize = 100;
  const pageCount = Math.max(1, Math.ceil(points.length / pageSize));
  const page = Math.max(0, Math.min(pageCount - 1, requestedPage));
  const end = points.length - page * pageSize;
  return { page, pageCount, points: points.slice(Math.max(0, end - pageSize), end).reverse() };
}

/** Whether the scene file has what every room needs. Valid JSON may still be damaged. */
export function isUsableOffice(manifest) {
  const positive = (value) => typeof value === "number" && Number.isFinite(value) && value > 0;
  const rooms = manifest?.providers;
  return positive(manifest?.height) && positive(manifest?.floorY)
    && Array.isArray(rooms) && rooms.length > 1
    && rooms.every((entry) => Array.isArray(entry?.room) && Number.isFinite(entry.room[0]) && positive(entry.room[1])
      && (entry.screen == null || (Array.isArray(entry.screen) && entry.screen.length >= 4 && entry.screen.every(Number.isFinite))));
}
