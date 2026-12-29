$ErrorActionPreference = 'Stop'

$tempRoot = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\')
$fixture = Join-Path $tempRoot ('qd-package-test-' + [Guid]::NewGuid().ToString('N'))
if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($fixture)) -ne $tempRoot) {
    throw 'Fixture fora do diretorio temporario.'
}
$oldTarget = $env:CARGO_TARGET_DIR
$oldEmit = $env:QDESK_FIXTURE_EMIT_BUNDLES
$oldCommit = $env:GIT_COMMIT
$oldChannel = $env:QDESK_CHANNEL
$oldIdentifier = $env:QUOTADESK_IDENTIFIER
Remove-Item Env:GIT_COMMIT, Env:QDESK_CHANNEL -ErrorAction SilentlyContinue
$env:QUOTADESK_IDENTIFIER = 'perfil.isolado.de.teste'
$scripts = Join-Path $fixture 'apps\desktop\scripts'
$configDir = Join-Path $fixture 'apps\desktop\src-tauri'
$readerDir = Join-Path $fixture 'apps\desktop\quota-reader'
$sidecar = Join-Path $configDir 'binaries\quotadesk-cli-x86_64-pc-windows-msvc.exe'
$dist = Join-Path $fixture 'dist'
New-Item -ItemType Directory -Path $scripts, $configDir, $readerDir, $dist | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\scripts\package-windows.ps1') -Destination $scripts
Set-Content -LiteralPath (Join-Path $configDir 'tauri.conf.json') -Value '{"version":"0.5.1","identifier":"perfil.do.aplicativo"}'
Set-Content -LiteralPath (Join-Path $readerDir 'Cargo.toml') -Value "[package]`nversion = `"0.5.0`"`n[dependencies]`nserde = { version = `"1`" }"

function node { $global:LASTEXITCODE = 0 }
function git {
    $global:LASTEXITCODE = 0
    if ($args -contains 'rev-parse') { '0123456789abcdef0123456789abcdef01234567' }
    elseif ($args -contains 'status') { ' M arquivo' }
}
function cargo {
    if (($args[0..3] -join ' ') -ne 'build --release --locked --manifest-path' -or $args[4] -notlike '*\quota-reader\Cargo.toml') {
        throw 'O leitor de cotas deve ser compilado em release, com as versoes travadas.'
    }
    if ($env:QUOTADESK_IDENTIFIER -ne 'perfil.do.aplicativo') {
        throw 'O leitor deve procurar o perfil do aplicativo empacotado.'
    }
    $global:LASTEXITCODE = 0
    Set-Content -LiteralPath (Join-Path $release 'quotadesk-cli.exe') -Value 'leitor atual'
}
function npm {
    if ($args[0] -ne 'run' -or $args[1] -ne 'build:windows' -or
        ($args[-4..-1] -join ' ') -ne '--bundles nsis,msi --config src-tauri/tauri.package.conf.json') {
        throw 'O build deve solicitar os dois tipos de instalador e a configuracao com o leitor de cotas.'
    }
    if ((Get-Content -LiteralPath $sidecar) -ne 'leitor atual') {
        throw 'O leitor de cotas deve estar pronto antes do aplicativo.'
    }
    if ($env:GIT_COMMIT -notlike '0123456*' -or $env:QDESK_CHANNEL -ne 'local-modificada') {
        throw 'O build deve receber o commit e avisar que a arvore tem mudancas.'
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
    $refused = $false
    try { & $entry -SkipTests } catch { $refused = $_.Exception.Message -like '*0.5.0*0.5.1*' }
    if (-not $refused -or (Test-Path -LiteralPath $sidecar)) {
        throw 'O empacotador deve recusar um leitor de cotas de outra versao.'
    }
    Set-Content -LiteralPath (Join-Path $readerDir 'Cargo.toml') -Value "[package]`nversion = `"0.5.1`""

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
    if ($checksums.Count -ne 6 -or ($checksums -match 'sobras\.zip')) {
        throw 'O manifesto deve conter somente os seis artefatos da compilacao.'
    }
    $portable = Join-Path $fixture 'portatil'
    Expand-Archive -LiteralPath (Join-Path $dist 'QuotaDesk-win-x64.zip') -DestinationPath $portable
    if ((Get-Content -LiteralPath (Join-Path $portable 'quotadesk-cli.exe')) -ne 'leitor atual' -or
        (Get-Content -LiteralPath (Join-Path $portable 'QuotaDesk.exe')) -ne 'executavel atual') {
        throw 'O pacote portatil deve levar o aplicativo e o leitor de cotas lado a lado.'
    }
    if ((Get-Content -LiteralPath (Join-Path $dist 'QuotaDesk-0.5.1-win-x64-setup.exe')) -ne 'nsis atual' -or
        (Get-Content -LiteralPath (Join-Path $dist 'QuotaDesk-0.5.1-win-x64.msi')) -ne 'msi atual') {
        throw 'Os arquivos em dist devem vir da compilacao atual.'
    }
    $info = Get-Content -LiteralPath (Join-Path $dist 'BUILD-INFO.txt') -Raw
    if ($info -notlike '*canal: local-modificada*commit: 0123456789abcdef*') {
        throw 'BUILD-INFO.txt deve identificar a compilacao.'
    }
    if ($env:GIT_COMMIT -or $env:QDESK_CHANNEL -or $env:QUOTADESK_IDENTIFIER -ne 'perfil.isolado.de.teste') {
        throw 'O empacotador deve restaurar as variaveis de ambiente.'
    }
    Write-Host 'PASS: pacotes da compilacao atual e manifesto sem sobras.'
}
finally {
    $env:CARGO_TARGET_DIR = $oldTarget
    $env:GIT_COMMIT = $oldCommit
    $env:QDESK_CHANNEL = $oldChannel
    $env:QUOTADESK_IDENTIFIER = $oldIdentifier
    $env:QDESK_FIXTURE_EMIT_BUNDLES = $oldEmit
    Remove-Item -LiteralPath $fixture -Recurse -Force
}
