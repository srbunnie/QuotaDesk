$ErrorActionPreference = 'Stop'
# QuotaDesk (Tauri) statusLine for Claude Code. Claude Code pipes a JSON on stdin after each reply; this keeps
# only the account's rate limits (5-hour and 7-day: used percentage and reset time) in the Tauri profile folder.
# Nothing is sent anywhere and no credential is read. Prints a short line for Claude Code's status bar.
function Read-QuotaWindow($window) {
    if ($null -eq $window) { return }
    $used = $window.used_percentage
    if (($used -isnot [double] -and $used -isnot [decimal] -and
        $used -isnot [int] -and $used -isnot [long]) -or
        [double]::IsNaN($used) -or $used -lt 0 -or $used -gt 100) { return }
    $reset = $window.resets_at
    if ($reset -is [int] -or $reset -is [long]) {
        if ($reset -le [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()) { return }
    } else { $reset = $null }
    [pscustomobject]@{ used_percentage = $used; resets_at = $reset }
}

try {
    $inputJson = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $fiveHour = Read-QuotaWindow $inputJson.rate_limits.five_hour
    $sevenDay = Read-QuotaWindow $inputJson.rate_limits.seven_day
    # Some callbacks include only spend limits or already-expired windows. Keep the last real sample.
    if ($null -ne $fiveHour -or $null -ne $sevenDay) {
        $dataDir = if ($env:QUOTADESK_TAURI_DATA_DIR) { $env:QUOTADESK_TAURI_DATA_DIR } else { $PSScriptRoot }
        [System.IO.Directory]::CreateDirectory($dataDir) | Out-Null
        $destination = Join-Path $dataDir 'claude-limits.json'
        $temporary = Join-Path $dataDir ("claude-limits.{0}.tmp" -f [guid]::NewGuid().ToString('N'))
        $payload = [pscustomobject]@{
            captured_at = [DateTimeOffset]::UtcNow.ToString('o')
            rate_limits = [pscustomobject]@{
                five_hour = $fiveHour
                seven_day = $sevenDay
            }
        }
        try {
            [System.IO.File]::WriteAllText($temporary, ($payload | ConvertTo-Json -Depth 6 -Compress), [System.Text.UTF8Encoding]::new($false))
            if ([System.IO.File]::Exists($destination)) {
                $backup = Join-Path $dataDir ("claude-limits.{0}.bak" -f [guid]::NewGuid().ToString('N'))
                try { [System.IO.File]::Replace($temporary, $destination, $backup) }
                finally { if (Test-Path -LiteralPath $backup) { Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue } }
            } else {
                [System.IO.File]::Move($temporary, $destination)
            }
        } finally {
            # A failed swap (file busy) must not leave temporary files piling up in the profile folder.
            if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Force -ErrorAction SilentlyContinue }
        }
    }
    if ($null -ne $fiveHour) {
        $remaining = [math]::Round(100 - [double]$fiveHour.used_percentage)
        "Claude 5h: $remaining% restante"
    } elseif ($null -ne $sevenDay) {
        $remaining = [math]::Round(100 - [double]$sevenDay.used_percentage)
        "Claude 7d: $remaining% restante"
    } else {
        'Claude | QuotaDesk'
    }
} catch {
    'Claude | QuotaDesk'
}
