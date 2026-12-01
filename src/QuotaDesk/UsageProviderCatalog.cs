namespace AIUsageMonitor;

/// <summary>Supported read-only usage sources. Entries are connection methods, not model execution providers.</summary>
internal static class UsageProviderCatalog
{
    private static readonly UsageCapabilities LimitsOnly = new(true, false, false, false);
    private static readonly UsageCapabilities AnthropicAnalytics = new(false, true, true, false);

    public static IReadOnlyList<UsageProviderDefinition> All { get; } =
    [
        new("claude", "Claude / Anthropic", "claude",
        [
            new("subscription", "Claude subscription", BillingMode.Subscription, UsageSourceKind.LocalQuota,
                LimitsOnly, false, "Lê os limites locais já expostos pelo Claude Code ou pelo app Claude."),
            new("api", "Anthropic API", BillingMode.TokenMetered, UsageSourceKind.OfficialAnalyticsApi,
                AnthropicAnalytics, true, "Usa uma chave de administração/analytics da organização; não chama modelos.")
        ]),
        new("codex", "Codex", "codex",
        [new("subscription", "ChatGPT subscription", BillingMode.Subscription, UsageSourceKind.LocalQuota,
            LimitsOnly, false)]),
        new("antigravity", "Google Antigravity", "antigravity",
        [new("subscription", "Google account", BillingMode.Subscription, UsageSourceKind.LocalQuota,
            LimitsOnly, false)]),
        new("openrouter", "OpenRouter", "openrouter",
        [new("credits", "Credits", BillingMode.Credits, UsageSourceKind.OfficialMcp,
            LimitsOnly, false)]),
        new("magnific", "Magnific", "magnific",
        [new("credits", "Credits", BillingMode.Credits, UsageSourceKind.OfficialMcp,
            LimitsOnly, false)])
    ];

    private static readonly Dictionary<string, UsageProviderDefinition> ById = All.ToDictionary(
        provider => provider.Id, StringComparer.OrdinalIgnoreCase);

    public static UsageProviderDefinition? Find(string providerId) => ById.GetValueOrDefault(providerId);

    public static UsageConnectionOption? FindConnection(string providerId, string optionId) =>
        Find(providerId)?.Connections.FirstOrDefault(option => option.Id.Equals(optionId, StringComparison.OrdinalIgnoreCase));
}
