using System.Security.Cryptography;
using System.Text;

namespace AIUsageMonitor;

/// <summary>Protects one provider secret per connection with DPAPI for the current Windows user.</summary>
internal sealed class UsageCredentialStore
{
    private const string EntropyPrefix = "QuotaDesk.Usage.Connection.v1:";
    private readonly string _directory;
    private readonly object _gate = new();

    public UsageCredentialStore(string? directory = null) => _directory = directory ?? AppPaths.DataDirectory;

    public string? Get(string connectionId)
    {
        var path = CredentialPath(connectionId);
        lock (_gate)
        {
            if (!File.Exists(path)) return null;
            byte[]? encrypted = null;
            byte[]? plain = null;
            try
            {
                encrypted = File.ReadAllBytes(path);
                plain = ProtectedData.Unprotect(encrypted, Entropy(connectionId), DataProtectionScope.CurrentUser);
                return Encoding.UTF8.GetString(plain);
            }
            catch (CryptographicException)
            {
                return null;
            }
            finally
            {
                if (encrypted is not null) CryptographicOperations.ZeroMemory(encrypted);
                if (plain is not null) CryptographicOperations.ZeroMemory(plain);
            }
        }
    }

    public void Save(string connectionId, string secret)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(secret);
        var path = CredentialPath(connectionId);
        var plain = Encoding.UTF8.GetBytes(secret);
        byte[]? encrypted = null;
        var temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            encrypted = ProtectedData.Protect(plain, Entropy(connectionId), DataProtectionScope.CurrentUser);
            lock (_gate)
            {
                Directory.CreateDirectory(_directory);
                File.WriteAllBytes(temporary, encrypted);
                File.Move(temporary, path, overwrite: true);
            }
        }
        finally
        {
            CryptographicOperations.ZeroMemory(plain);
            if (encrypted is not null) CryptographicOperations.ZeroMemory(encrypted);
            try { if (File.Exists(temporary)) File.Delete(temporary); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
    }

    public void Delete(string connectionId)
    {
        var path = CredentialPath(connectionId);
        lock (_gate)
        {
            try { File.Delete(path); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
    }

    private string CredentialPath(string connectionId)
    {
        if (!Guid.TryParseExact(connectionId, "N", out _)) throw new ArgumentException("Invalid connection ID.", nameof(connectionId));
        return _directory == AppPaths.DataDirectory
            ? AppPaths.UsageCredentialPath(connectionId)
            : Path.Combine(_directory, $"usage-credential-{connectionId}.dat");
    }

    private static byte[] Entropy(string connectionId) => Encoding.UTF8.GetBytes(EntropyPrefix + connectionId);
}
