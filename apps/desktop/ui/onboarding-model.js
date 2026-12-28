// Pure state and copy helpers for the 3-step onboarding flow, unified Accounts settings, and account editor.

export const ONBOARDING_TOOLS = [
  { id: "claude", label: "Claude", kind: "local", defaultOptionId: "subscription" },
  { id: "codex", label: "Codex", kind: "local", defaultOptionId: "subscription" },
  { id: "antigravity", label: "Antigravity", kind: "local", defaultOptionId: "subscription" },
  { id: "openrouter", label: "OpenRouter", kind: "browser", defaultOptionId: "credits" },
];

const TECHNICAL_ERROR_RE = /\b(TypeError|ReferenceError|SyntaxError|RangeError|URIError|EvalError|undefined|null|NaN)\b|is not iterable|is not a function|cannot read propert|failed to fetch|load failed|networkerror|unknown command|command .* not found|\[object [^\]]+\]/i;

/** Replaces raw JS/runtime/English technical errors with an actionable Brazilian Portuguese fallback. */
export function sanitizeUserError(error, fallback = "Não foi possível concluir agora. Tente novamente em instantes.") {
  const raw = typeof error === "string"
    ? error
    : (error && typeof error === "object" && typeof error.message === "string" ? error.message : String(error ?? ""));
  const cleaned = raw.replace(/^Error:\s*/i, "").trim();
  if (!cleaned || TECHNICAL_ERROR_RE.test(cleaned)) return fallback;
  return cleaned;
}

/** Normalizes the `local_tools` IPC response; any failure or empty array yields unknown (null) for all local tools. */
export function normalizeLocalToolsDetection(raw) {
  const result = new Map();
  for (const tool of ONBOARDING_TOOLS) {
    if (tool.kind === "local") result.set(tool.id, null);
  }
  if (!Array.isArray(raw) || raw.length === 0) return result;
  for (const entry of raw) {
    if (!entry || typeof entry !== "object") continue;
    if (result.has(entry.id) && typeof entry.found === "boolean") {
      result.set(entry.id, entry.found);
    }
  }
  return result;
}

/** Builds the Step 1 tool list with initial check state, plain-language detection copy, and guide visibility. */
export function buildOnboardingItems({ catalog = [], connections = [], detection = new Map() } = {}) {
  return ONBOARDING_TOOLS.map((tool) => {
    const catalogEntry = catalog.find((item) => item.id === tool.id) ?? null;
    const option = catalogEntry?.options?.find((opt) => opt.id === tool.defaultOptionId)
      ?? catalogEntry?.options?.[0]
      ?? { id: tool.defaultOptionId, label: tool.label, billingMode: tool.kind === "browser" ? "credits" : "subscription", requiresCredential: false };
    // Another method of the same tool (Claude by API key) is not the one offered here.
    const existing = connections.find((conn) => conn?.enabled && conn.providerId === tool.id && conn.optionId === option.id) ?? null;
    const alreadyConnected = Boolean(existing && (tool.kind !== "browser" || existing.hasSecret));
    const detected = tool.kind === "local" ? (detection.has(tool.id) ? detection.get(tool.id) : null) : null;

    let statusText;
    let statusTone = "neutral";
    let defaultChecked = false;
    let showGuide = false;

    if (alreadyConnected) {
      statusText = "Já conectada";
      statusTone = "connected";
      defaultChecked = true;
    } else if (tool.kind === "browser") {
      statusText = "Pede login no navegador";
      statusTone = "neutral";
      defaultChecked = false;
    } else if (detected === true) {
      statusText = "Encontrado neste computador";
      statusTone = "found";
      defaultChecked = true;
    } else if (detected === false) {
      statusText = "Não encontrado neste computador";
      statusTone = "missing";
      defaultChecked = false;
      showGuide = true;
    } else {
      statusText = "Não foi possível conferir";
      statusTone = "unknown";
      defaultChecked = false;
    }

    return {
      id: tool.id,
      label: tool.label,
      kind: tool.kind,
      option,
      existingConnection: existing,
      alreadyConnected,
      detected,
      statusText,
      statusTone,
      defaultChecked,
      showGuide,
    };
  });
}

/** Label for the Step 1 primary action button, reflecting the exact selected tool count. */
export function onboardingPrimaryLabel(selectedCount) {
  if (!selectedCount || selectedCount < 1) return "Selecione ao menos uma";
  return selectedCount === 1 ? "Conectar 1 ferramenta" : `Conectar ${selectedCount} ferramentas`;
}

/** Chooses the single most useful recovery action for a tool in Step 2 when reading did not succeed. */
export function onboardingNextAction({ id, kind, detected, setup = null }) {
  if (kind === "browser") {
    return { kind: "browser_login", label: "Entrar no navegador" };
  }
  if (id === "claude" && (setup === "install" || setup === "update")) {
    return { kind: "update_install", label: "Atualizar instalação" };
  }
  if (detected === false) {
    return { kind: "open_guide", label: "Ver guia" };
  }
  return { kind: "retry", label: "Tentar de novo" };
}

/** Plain-language descriptions for connection methods, removing OAuth/MCP/provider jargon. */
export function friendlyOptionDescription(providerId, option) {
  if (!option) return "";
  if (providerId === "openrouter" || option.billingMode === "credits") {
    return "Abre a página do OpenRouter no navegador para autorizar apenas a leitura do seu saldo.";
  }
  if (providerId === "claude" && option.id === "api") {
    return "Consulta o consumo da API com uma chave Admin da Anthropic salva no Windows.";
  }
  if (providerId === "claude") {
    return "Lê sua cota localmente neste computador usando o Claude instalado.";
  }
  if (providerId === "codex") {
    return "Lê sua cota localmente neste computador usando o Codex instalado.";
  }
  if (providerId === "antigravity") {
    return "Lê seus limites localmente neste computador usando o Antigravity instalado.";
  }
  const raw = String(option.description ?? option.data ?? "").trim();
  if (!raw) return "";
  return raw
    .replace(/\bOAuth\b/gi, "login no navegador")
    .replace(/\bpelo MCP oficial\b/gi, "pelo site oficial")
    .replace(/\bMCP\b/gi, "serviço oficial")
    .replace(/\bproviders?\b/gi, "ferramenta");
}

/** Computes visible fields, labels, hints, and button copy for the account editor based on the chosen method. */
export function editorFieldState({ providerId, providerLabel, option, editing = null }) {
  const isAnthropicApi = providerId === "claude" && option?.id === "api";
  const requiresCredential = Boolean(option?.requiresCredential);
  const isBrowserCredits = option?.billingMode === "credits";
  const isEditing = Boolean(editing);

  const primaryLabel = isEditing
    ? "Salvar alterações"
    : isBrowserCredits
      ? `Entrar com ${providerLabel || "OpenRouter"} no navegador`
      : "Salvar conta";

  const hint = requiresCredential
    ? (editing?.hasSecret
      ? "Deixe vazio para manter a chave já protegida neste computador."
      : "A chave fica protegida pelo Windows e é usada só para consultar o consumo.")
    : isBrowserCredits
      ? "Ao continuar, abriremos a página oficial no seu navegador para autorizar a leitura do saldo."
      : "Lê a cota localmente neste computador, sem pedir senha nem chave.";

  return {
    showWorkspace: isAnthropicApi,
    showSecret: requiresCredential,
    description: friendlyOptionDescription(providerId, option),
    hint,
    primaryLabel,
    guideLabel: requiresCredential ? "Como obter a chave" : "Ver guia",
    billingLabel: friendlyBillingLabel(option?.billingMode),
  };
}

export function friendlyBillingLabel(mode) {
  return ({ subscription: "Assinatura", token_metered: "Chave de API", credits: "Créditos" })[mode] ?? "Conta";
}

/** The part of a card's reading that belongs to one account; null when the card does not say. */
export function accountReading({ id, providerId, optionId }, quota) {
  if (!quota) return null;
  if (optionId === "api" || providerId === "openrouter") return quota.accounts?.[id] ?? null;
  if (providerId !== "claude") return quota;
  return quota.subscription ?? { windows: [], error: quota.error, ...(quota.setup ? { setup: quota.setup } : {}) };
}

/** Computes the single primary action and plain-language state for an account row in Configurações › Contas. */
export function accountRowState({ connection, option, readingState = "pending", setup = null }) {
  const paused = !option;
  if (paused) {
    return {
      paused: true,
      pillText: "Pausada",
      pillTone: "is-off",
      stateSummary: "Conexão pausada",
      primaryAction: { kind: "remove", label: "Remover" },
      hasMoreMenu: false,
    };
  }
  if (!connection.enabled) {
    return {
      paused: false,
      pillText: "Desativada",
      pillTone: "is-off",
      stateSummary: "Desativada · não consulta a cota",
      primaryAction: { kind: "enable", label: "Ativar" },
      hasMoreMenu: true,
    };
  }
  const needsBrowserLogin = connection.optionId === "credits" && !connection.hasSecret;
  if (needsBrowserLogin) {
    return {
      paused: false,
      pillText: "Aguardando login",
      pillTone: "is-warn",
      stateSummary: "Entre no navegador para ler seu saldo",
      primaryAction: { kind: "connect", label: "Conectar" },
      hasMoreMenu: true,
    };
  }
  // The stored login is no longer accepted: only a new one brings the balance back.
  if (setup === "signIn") {
    return {
      paused: false,
      pillText: "Login vencido",
      pillTone: "is-warn",
      stateSummary: "Entre de novo no navegador para ler seu saldo",
      primaryAction: { kind: "reconnect", label: "Reconectar" },
      hasMoreMenu: true,
    };
  }
  const needsClaudeUpdate = connection.providerId === "claude"
    && connection.optionId === "subscription"
    && (setup === "install" || setup === "update");
  if (readingState === "live") {
    return {
      paused: false,
      pillText: "Conectada",
      pillTone: "is-ok",
      stateSummary: "Lendo normalmente",
      primaryAction: { kind: "verify", label: "Verificar agora" },
      hasMoreMenu: true,
    };
  }
  if (readingState === "stale") {
    return {
      paused: false,
      pillText: "Desatualizada",
      pillTone: "is-warn",
      stateSummary: "Mostrando a última leitura válida",
      primaryAction: needsClaudeUpdate
        ? { kind: "update_install", label: "Atualizar instalação" }
        : { kind: "verify", label: "Verificar agora" },
      hasMoreMenu: true,
    };
  }
  if (readingState === "offline") {
    return {
      paused: false,
      pillText: "Sem leitura",
      pillTone: "is-warn",
      stateSummary: "Não respondeu na última tentativa",
      primaryAction: needsClaudeUpdate
        ? { kind: "update_install", label: "Atualizar instalação" }
        : { kind: "verify", label: "Verificar agora" },
      hasMoreMenu: true,
    };
  }
  return {
    paused: false,
    pillText: "Ativa",
    pillTone: "",
    stateSummary: "Aguardando primeira leitura",
    primaryAction: needsClaudeUpdate
      ? { kind: "update_install", label: "Atualizar instalação" }
      : { kind: "verify", label: "Verificar agora" },
    hasMoreMenu: true,
  };
}
