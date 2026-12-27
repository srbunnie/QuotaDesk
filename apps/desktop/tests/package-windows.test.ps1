$ErrorActionPreference = 'Stop'

$tempRoot = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\')
$fixture = Join-Path $tempRoot ('qd-package-test-' + [Guid]::NewGuid().ToString('N'))
if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($fixture)) -ne $tempRoot) {
    throw 'Fixture fora do diretorio temporario.'
}
$oldTarget = $env:CARGO_TARGET_DIR
$oldEmit = $env:QDESK_FIXTURE_EMIT_BUNDLES
$scripts = Join-Path $fixture 'apps\desktop\scripts'
$configDir = Join-Path $fixture 'apps\desktop\src-tauri'
$dist = Join-Path $fixture 'dist'
New-Item -ItemType Directory -Path $scripts, $configDir, $dist | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\scripts\package-windows.ps1') -Destination $scripts
Set-Content -LiteralPath (Join-Path $configDir 'tauri.conf.json') -Value '{"version":"0.5.1"}'

function node { $global:LASTEXITCODE = 0 }
function npm {
    if ($args[0] -ne 'run' -or $args[1] -ne 'build:windows' -or
        $args[-2] -ne '--bundles' -or $args[-1] -ne 'nsis,msi') {
        throw 'O build deve solicitar explicitamente os dois tipos de instalador.'
    }
    $global:LASTEXITCODE = 0
    if ($env:QDESK_FIXTURE_EMIT_BUNDLES -eq '1') {
        Set-Content -LiteralPath (Join-Path $nsis 'QuotaDesk_0.5.1_x64-setup.exe') -Value 'nsis atual'
        Set-Content -LiteralPath (Join-Path $msi 'QuotaDesk_0.5.1_x64_en-US.msi') -Value 'msi atual'
    }
}

try {
    $env:CARGO_TARGET_DIR = Join-Path $fixture 'target'
    $release = Join-Path $env:CARGO_TARGET_DIR 'release'
    $nsis = Join-Path $release 'bundle\nsis'
    $msi = Join-Path $release 'bundle\msi'
    New-Item -ItemType Directory -Path $nsis, $msi | Out-Null
    Set-Content -LiteralPath (Join-Path $release 'QuotaDesk.exe') -Value 'executavel atual'
    Set-Content -LiteralPath (Join-Path $nsis 'QuotaDesk_0.5.0_x64-setup.exe') -Value 'nsis antigo'
    Set-Content -LiteralPath (Join-Path $msi 'QuotaDesk_0.5.0_x64_en-US.msi') -Value 'msi antigo'
    $stale = Join-Path $nsis 'QuotaDesk_0.5.1_x64-setup.exe'
    Set-Content -LiteralPath $stale -Value 'mesma versao, build anterior'
    (Get-Item -LiteralPath $stale).LastWriteTimeUtc = [DateTime]::UtcNow.AddDays(-1)
    Set-Content -LiteralPath (Join-Path $dist 'sobras.zip') -Value 'preserve'

    $entry = Join-Path $scripts 'package-windows.ps1'
    $env:QDESK_FIXTURE_EMIT_BUNDLES = '0'
    $failedAsExpected = $false
    try { & $entry -SkipTests }
    catch {
        if ($_.Exception.Message -notlike 'Esperado um instalador novo*') { throw }
        $failedAsExpected = $true
    }
    if (-not $failedAsExpected -or @(Get-ChildItem -LiteralPath $dist -File).Count -ne 1) {
        throw 'O empacotador deve recusar instaladores antigos antes de alterar dist.'
    }

    $env:QDESK_FIXTURE_EMIT_BUNDLES = '1'
    & $entry -SkipTests
    $checksums = @(Get-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt'))
    if ($checksums.Count -ne 5 -or ($checksums -match 'sobras\.zip')) {
        throw 'O manifesto deve conter somente os cinco artefatos da compilacao.'
    }
    if ((Get-Content -LiteralPath (Join-Path $dist 'QuotaDesk-0.5.1-win-x64-setup.exe')) -ne 'nsis atual' -or
        (Get-Content -LiteralPath (Join-Path $dist 'QuotaDesk-0.5.1-win-x64.msi')) -ne 'msi atual') {
        throw 'Os arquivos em dist devem vir da compilacao atual.'
    }
    Write-Host 'PASS: pacotes da compilacao atual e manifesto sem sobras.'
}
finally {
    $env:CARGO_TARGET_DIR = $oldTarget
    $env:QDESK_FIXTURE_EMIT_BUNDLES = $oldEmit
    Remove-Item -LiteralPath $fixture -Recurse -Force
}
