namespace AIUsageMonitor;

/// <summary>Read-only usage/limit integration for one connection instance; separate from activity-card sources.</summary>
internal interface IUsageSource : IDisposable
{
    UsageConnection Connection { get; }
    UsageCapabilities Capabilities { get; }
    Task<UsageConnectionStatus> VerifyAsync(CancellationToken cancellationToken);
    Task<IReadOnlyList<UsageRecord>> ReadUsageAsync(DateTimeOffset from, DateTimeOffset to,
        CancellationToken cancellationToken);
    Task<UsageLimitSnapshot> ReadLimitsAsync(CancellationToken cancellationToken);
}
