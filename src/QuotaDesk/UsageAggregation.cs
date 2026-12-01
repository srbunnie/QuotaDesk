namespace AIUsageMonitor;

/// <summary>Aggregates normalized local usage records without combining values from different currencies.</summary>
internal sealed class UsageAggregation(UsageStore store)
{
    public async Task<UsageSummary> GetSummaryAsync(UsageQuery query, CancellationToken cancellationToken = default)
    {
        var records = await store.QueryUsageAsync(query, cancellationToken).ConfigureAwait(false);
        var buckets = new Dictionary<(DateTimeOffset Start, string Currency), Totals>();
        var providers = new Dictionary<(string Provider, string Connection, string Currency), Totals>();
        var models = new Dictionary<(string Provider, string Connection, string? Model, string Currency), Totals>();
        var totalsByCurrency = new Dictionary<string, Totals>(StringComparer.OrdinalIgnoreCase);
        var all = new Totals();

        foreach (var record in records)
        {
            var currency = record.Currency ?? "";
            var start = BucketStart(record.At, query.Resolution);
            Add(buckets, (start, currency), record);
            Add(providers, (record.ProviderId, record.ConnectionId, currency), record);
            Add(models, (record.ProviderId, record.ConnectionId, record.ModelId, currency), record);
            Add(totalsByCurrency, currency, record);
            all.Add(record);
        }

        var costTotals = totalsByCurrency.Where(pair => pair.Key.Length > 0)
            .OrderBy(pair => pair.Key, StringComparer.OrdinalIgnoreCase)
            .Select(pair => (pair.Key, pair.Value.ActualValue, pair.Value.EstimatedValue,
                pair.Value.SubscriptionValue, pair.Value.CreditValue)).ToArray();
        return new UsageSummary(
            buckets.OrderBy(pair => pair.Key.Start).ThenBy(pair => pair.Key.Currency, StringComparer.OrdinalIgnoreCase)
                .Select(pair => pair.Value.ToBucket(pair.Key.Start, pair.Key.Currency)).ToArray(),
            providers.OrderBy(pair => pair.Key.Provider).ThenBy(pair => pair.Key.Connection)
                .ThenBy(pair => pair.Key.Currency, StringComparer.OrdinalIgnoreCase)
                .Select(pair => pair.Value.ToBreakdown(pair.Key.Provider, pair.Key.Connection, null, pair.Key.Currency)).ToArray(),
            models.OrderBy(pair => pair.Key.Provider).ThenBy(pair => pair.Key.Connection)
                .ThenBy(pair => pair.Key.Model).ThenBy(pair => pair.Key.Currency, StringComparer.OrdinalIgnoreCase)
                .Select(pair => pair.Value.ToBreakdown(pair.Key.Provider, pair.Key.Connection, pair.Key.Model, pair.Key.Currency)).ToArray(),
            all.InputTokens, all.OutputTokens, all.CacheReadTokens, all.CacheWriteTokens,
            SingleCurrency(costTotals, x => x.ActualCost), SingleCurrency(costTotals, x => x.EstimatedCost),
            SingleCurrency(costTotals, x => x.SubscriptionFees), SingleCurrency(costTotals, x => x.CreditSpend),
            costTotals, all.UnpricedRecords);
    }

    private static decimal? SingleCurrency(
        IReadOnlyList<(string Currency, decimal? ActualCost, decimal? EstimatedCost, decimal? SubscriptionFees, decimal? CreditSpend)> values,
        Func<(string Currency, decimal? ActualCost, decimal? EstimatedCost, decimal? SubscriptionFees, decimal? CreditSpend), decimal?> select) =>
        values.Count == 1 ? select(values[0]) : null;

    private static void Add<TKey>(Dictionary<TKey, Totals> groups, TKey key, UsageRecord record) where TKey : notnull
    {
        if (!groups.TryGetValue(key, out var totals)) groups[key] = totals = new Totals();
        totals.Add(record);
    }

    private static DateTimeOffset BucketStart(DateTimeOffset at, UsageResolution resolution)
    {
        var utc = at.UtcDateTime;
        return resolution == UsageResolution.Hour
            ? new DateTimeOffset(utc.Year, utc.Month, utc.Day, utc.Hour, 0, 0, TimeSpan.Zero)
            : new DateTimeOffset(utc.Year, utc.Month, utc.Day, 0, 0, 0, TimeSpan.Zero);
    }

    private sealed class Totals
    {
        public long InputTokens { get; private set; }
        public long OutputTokens { get; private set; }
        public long CacheReadTokens { get; private set; }
        public long CacheWriteTokens { get; private set; }
        public decimal ActualCost { get; private set; }
        public decimal EstimatedCost { get; private set; }
        public decimal SubscriptionFees { get; private set; }
        public decimal CreditSpend { get; private set; }
        public bool HasActualCost { get; private set; }
        public bool HasEstimatedCost { get; private set; }
        public bool HasSubscriptionFees { get; private set; }
        public bool HasCreditSpend { get; private set; }
        public long UnpricedRecords { get; private set; }
        public decimal? ActualValue => HasActualCost ? ActualCost : null;
        public decimal? EstimatedValue => HasEstimatedCost ? EstimatedCost : null;
        public decimal? SubscriptionValue => HasSubscriptionFees ? SubscriptionFees : null;
        public decimal? CreditValue => HasCreditSpend ? CreditSpend : null;

        public void Add(UsageRecord record)
        {
            InputTokens += record.InputTokens ?? 0;
            OutputTokens += record.OutputTokens ?? 0;
            CacheReadTokens += record.CacheReadTokens ?? 0;
            CacheWriteTokens += record.CacheWriteTokens ?? 0;
            switch (record.CostKind)
            {
                case UsageCostKind.ProviderReported when record.Amount is { } actual:
                    ActualCost += actual; HasActualCost = true; break;
                case UsageCostKind.CalculatedEstimate or UsageCostKind.SubscriptionEquivalent when record.Amount is { } estimate:
                    EstimatedCost += estimate; HasEstimatedCost = true; break;
                case UsageCostKind.SubscriptionFee when record.Amount is { } fee:
                    SubscriptionFees += fee; HasSubscriptionFees = true; break;
                case UsageCostKind.CreditSpend when record.Amount is { } credit:
                    CreditSpend += credit; HasCreditSpend = true; break;
                default:
                    if (record.Amount is null || record.CostKind == UsageCostKind.Unknown) UnpricedRecords++;
                    break;
            }
        }

        public UsageBucket ToBucket(DateTimeOffset start, string currency) => new(start,
            InputTokens, OutputTokens, CacheReadTokens, CacheWriteTokens, Value(HasActualCost, ActualCost),
            Value(HasEstimatedCost, EstimatedCost), Value(HasSubscriptionFees, SubscriptionFees),
            Value(HasCreditSpend, CreditSpend), EmptyToNull(currency), UnpricedRecords);

        public UsageBreakdown ToBreakdown(string provider, string connection, string? model, string currency) => new(
            provider, connection, model, InputTokens, OutputTokens, CacheReadTokens, CacheWriteTokens,
            Value(HasActualCost, ActualCost), Value(HasEstimatedCost, EstimatedCost),
            Value(HasSubscriptionFees, SubscriptionFees), Value(HasCreditSpend, CreditSpend),
            EmptyToNull(currency), UnpricedRecords);

        private static decimal? Value(bool exists, decimal value) => exists ? value : null;
        private static string? EmptyToNull(string value) => value.Length == 0 ? null : value;
    }
}
