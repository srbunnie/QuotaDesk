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
