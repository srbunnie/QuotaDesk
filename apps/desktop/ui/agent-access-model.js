// What "Configurações › Contas › Cotas para agentes" shows, from what the app lets agents read.

/** Known routes, in the order they are shown. */
const ROUTES = [
  ["codex", "Codex"],
  ["claude", "Claude"],
  ["antigravity/gemini", "Antigravity · Gemini"],
  ["antigravity/claude-gpt", "Antigravity · Claude e GPT"],
  ["openrouter", "OpenRouter"],
];
const WINDOW_LABELS = { "5h": "5 h ", "7d": "semana ", balance: "" };
const MEASURED = ["fresh", "stale"];
const dollars = new Intl.NumberFormat("pt-BR", { style: "currency", currency: "USD" });

/** "antigravity:trabalho/gemini" is a provider, the nickname of the account and a group of models. */
export function describeAgentRoute(id) {
  const [, provider, alias, group] = /^([^:]*):?([^/]*)(.*)$/.exec(id);
  const known = ROUTES.findIndex(([key]) => key === provider + group);
  const name = known < 0 ? [provider, group.slice(1)].filter(Boolean).join(" · ") : ROUTES[known][1];
  return {
    provider,
    order: known < 0 ? ROUTES.length : known,
    name: alias && alias !== "local" ? `${name} (${alias})` : name,
  };
}

/** The number an agent may use now, or null. Rounded down: never promise more than there is. */
function currentValue({ state, unit, remaining, expires_at }, now) {
  // The page may still have what it read before the number expired.
  const current = state === "fresh" && Date.parse(expires_at) > now.getTime();
  if (!current || !Number.isFinite(remaining) || remaining < 0) return null;
  if (unit === "usd") return dollars.format(remaining);
  return unit === "percent" && remaining <= 100 ? `${Math.floor(remaining)}%` : null;
}

function lastReading(limits, now) {
  const seen = Math.max(...limits.map((limit) => (MEASURED.includes(limit.state) && Date.parse(limit.observed_at)) || 0));
  if (!seen) return "Sem leitura";
  const date = new Date(seen);
  const day = date.toDateString() === now.toDateString()
    ? ""
    : `em ${date.toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit" })} `;
  return `Última leitura ${day}às ${date.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}`;
}

/** What agents see of one route. Without a current number it says why, and never shows the old one. */
export function formatAgentRouteValue(route, { now = new Date(), reading = false } = {}) {
  const limits = Array.isArray(route?.limits) ? route.limits.filter(Boolean) : [];
  const values = limits.map((limit) => currentValue(limit, now));
  if (values.some(Boolean)) {
    return limits
      .map((limit, index) => (WINDOW_LABELS[limit.window] ?? `${limit.window} `) + (values[index] ?? "sem leitura"))
      .join(" · ");
  }
  const has = (...states) => limits.some((limit) => states.includes(limit.state));
  if (has("ambiguous")) return "Mais de uma conta ligada";
  if (has("disabled")) return "Não conectada";
  if (has(...MEASURED)) return lastReading(limits, now);
  return reading && has("unavailable", "unknown") ? "Lendo…" : "Sem leitura";
}

/** What takes the place of the Codex numbers while the account in use is not the linked one. */
export function codexLinkPrompt(codex) {
  if (codex === "different") return { value: "A conta em uso não é a vinculada", linkLabel: "Vincular esta conta" };
  if (codex === "missing") return { value: "Conta ainda não vinculada", linkLabel: "Vincular" };
  if (codex === "noSubscription") return { value: "Entre no Codex com sua conta do ChatGPT", linkLabel: null };
  return null;
}

export function formatAgentMcpConfig(cliPath) {
  return JSON.stringify({ mcpServers: { quotadesk: { command: cliPath, args: ["mcp", "--stdio"] } } }, null, 2);
}

export function buildAgentAccessView(access, { now = new Date(), readingUntilAll = 0, readingUntilCodex = 0 } = {}) {
  const enabled = access?.enabled === true;
  const projection = enabled ? access.projection : null;
  const blocked = enabled && projection?.collector !== "active";
  const routes = Array.isArray(projection?.routes) ? projection.routes : [];
  return {
    enabled,
    blocked,
    connectDescription: access?.cliPath
      ? "Copie a configuração MCP e cole numa conversa, pedindo ao agente para adicioná-la. O guia mostra como fazer à mão."
      : "O leitor de cotas não está ao lado do aplicativo. Instale o QuotaDesk de novo.",
    routes: routes
      .filter((route) => typeof route?.id === "string")
      .map((route) => ({ route, ...describeAgentRoute(route.id) }))
      .sort((a, b) => a.order - b.order)
      .map(({ route, provider, name }) => {
        const codex = provider === "codex";
        const reading = !blocked && (now < readingUntilAll || (codex && now < readingUntilCodex));
        return {
          id: route.id,
          name,
          value: formatAgentRouteValue(route, { now, reading }),
          linkLabel: null,
          ...(codex ? codexLinkPrompt(access.codex) : null),
        };
      }),
  };
}
