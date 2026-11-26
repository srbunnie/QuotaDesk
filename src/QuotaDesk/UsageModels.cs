namespace AIUsageMonitor;

internal enum BillingMode { Subscription, TokenMetered, Credits, Other }

internal enum UsageSourceKind { LocalQuota, LocalHistory, OfficialAnalyticsApi, OfficialMcp, Manual }

internal enum UsageCostKind { ProviderReported, CalculatedEstimate, SubscriptionFee, SubscriptionEquivalent, CreditSpend, Unknown }

/// <summary>What a provider connection can report. Capabilities describe data, not what the UI wishes it had.</summary>
internal sealed record UsageCapabilities(bool ReadsLimits, bool ReadsTokenUsage, bool ReadsActualCost,
    bool CanEstimateCost);

/// <summary>A connection method offered for a provider, such as a local subscription reader or an API analytics key.</summary>
internal sealed record UsageConnectionOption(string Id, string DisplayName, BillingMode BillingMode,
    UsageSourceKind SourceKind, UsageCapabilities Capabilities, bool RequiresCredential, string? Help = null);

/// <summary>Provider identity and its supported connection methods.</summary>
internal sealed record UsageProviderDefinition(string Id, string DisplayName, string LogoId,
    IReadOnlyList<UsageConnectionOption> Connections);

/// <summary>Non-secret settings for one provider/account/billing connection.</summary>
internal sealed record UsageConnection(string Id, string ProviderId, string OptionId, string DisplayName,
    BillingMode BillingMode, bool Enabled, DateTimeOffset CreatedAt, string? AccountLabel = null,
    string? WorkspaceId = null, string? Endpoint = null);

internal sealed record UsageConnectionStatus(bool Connected, DateTimeOffset CheckedAt, string? Message = null,
    bool Stale = false);

/// <summary>Usage counters only. Never includes prompts, responses, files, or raw provider payloads.</summary>
internal sealed record UsageRecord(string SourceKey, string ConnectionId, string ProviderId, DateTimeOffset At, string? ModelId,
    long? InputTokens = null, long? OutputTokens = null, long? CacheReadTokens = null, long? CacheWriteTokens = null,
    decimal? Amount = null, string? Currency = null, UsageCostKind CostKind = UsageCostKind.Unknown);

internal sealed record UsageLimitSnapshot(string ConnectionId, string ProviderId, string AccountLabel,
    IReadOnlyList<LimitWindow> Windows, DateTimeOffset? CheckedAt, bool Stale = false, string? UnavailableReason = null);

internal sealed record UsageQuery(DateTimeOffset From, DateTimeOffset To, UsageResolution Resolution,
    string? ProviderId = null, string? ConnectionId = null);

internal enum UsageResolution { Hour, Day }

internal sealed record UsageBucket(DateTimeOffset Start, long InputTokens, long OutputTokens,
    long CacheReadTokens, long CacheWriteTokens, decimal? ActualCost, decimal? EstimatedCost,
    decimal? SubscriptionFees, decimal? CreditSpend, string? Currency, long UnpricedRecords);

internal sealed record UsageBreakdown(string ProviderId, string ConnectionId, string? ModelId,
    long InputTokens, long OutputTokens, long CacheReadTokens, long CacheWriteTokens,
    decimal? ActualCost, decimal? EstimatedCost, decimal? SubscriptionFees, decimal? CreditSpend,
    string? Currency, long UnpricedRecords);

internal sealed record UsageSummary(IReadOnlyList<UsageBucket> Buckets,
    IReadOnlyList<UsageBreakdown> Providers, IReadOnlyList<UsageBreakdown> Models,
    long InputTokens, long OutputTokens, long CacheReadTokens, long CacheWriteTokens,
    decimal? ActualCost, decimal? EstimatedCost, decimal? SubscriptionFees, decimal? CreditSpend,
    IReadOnlyList<(string Currency, decimal? ActualCost, decimal? EstimatedCost, decimal? SubscriptionFees, decimal? CreditSpend)> CostTotals,
    long UnpricedRecords);
