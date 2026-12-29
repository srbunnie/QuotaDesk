# Compila um instalador minimo com os ganchos reais e troca um leitor de cotas em uso.
# Usa o NSIS que o Tauri baixa ao empacotar. Nao passa pela instalacao nem pelos dados do usuario.
$ErrorActionPreference = 'Stop'

$makensis = Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'
if (-not (Test-Path -LiteralPath $makensis)) {
    Write-Host 'SKIP: gere um pacote antes, para o Tauri baixar o NSIS.'
    return
}
$tempRoot = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\')
$fixture = Join-Path $tempRoot ('qd-nsis-test-' + [Guid]::NewGuid().ToString('N'))
if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($fixture)) -ne $tempRoot) {
    throw 'Fixture fora do diretorio temporario.'
}
$installed = Join-Path $fixture 'instalado'
$reader = Join-Path $installed 'quotadesk-cli.exe'
$hooks = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\src-tauri\windows\nsis-hooks.nsh'))
$registry = 'Software\QuotaDesk Teste dos Ganchos'
New-Item -ItemType Directory -Path $fixture | Out-Null

function New-Installer($Name, $ReaderSource) {
    $script = Join-Path $fixture "$Name.nsi"
    $output = Join-Path $fixture "$Name.exe"
    Set-Content -LiteralPath $script -Encoding ASCII -Value @"
Unicode true
RequestExecutionLevel user
SilentInstall silent
SilentUnInstall silent
Name "Teste dos ganchos"
OutFile "$output"
!include LogicLib.nsh
!define PRODUCTNAME "QuotaDesk Teste dos Ganchos"
!define UNINSTKEY "$registry"
!define VERSION "2.0.0"
Var UpdateMode
Var ReinstallPageCheck
; O modelo do Tauri define esta macro; aqui basta saber quem ela fecharia.
!macro CheckIfAppIsRunning executablePath productName
  FileOpen `$1 "`$INSTDIR\fechado.txt" w
  FileWrite `$1 "`${executablePath}"
  FileClose `$1
!macroend
!include "$hooks"
!insertmacro NSIS_HOOK_PREFINISHPAGE
Section Install
  SetOutPath `$INSTDIR
  ; Sem janela, quem chama a funcao de abertura e o teste.
  Call `${MUI_CUSTOMFUNCTION_GUIINIT}
  FileOpen `$1 "`$INSTDIR\opcao.txt" w
  FileWrite `$1 "`$ReinstallPageCheck"
  FileClose `$1
  !insertmacro NSIS_HOOK_PREINSTALL
  File "/oname=quotadesk-cli.exe" "$ReaderSource"
  WriteUninstaller "`$INSTDIR\uninstall.exe"
SectionEnd
Section Uninstall
  !insertmacro NSIS_HOOK_PREUNINSTALL
SectionEnd
"@
    & $makensis /V1 $script | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Os ganchos do instalador nao compilaram.' }
    $output
}
function Invoke-Installer($Path) {
    $run = Start-Process -FilePath $Path -ArgumentList "/D=$installed" -Wait -PassThru
    if ($run.ExitCode -ne 0) { throw "O instalador de teste saiu com $($run.ExitCode)." }
}
function Get-Leftovers { @(Get-ChildItem -LiteralPath $installed -Filter 'quotadesk-cli.old-*.exe') }

$open = $null
try {
    $new = Join-Path $fixture 'novo.txt'
    Set-Content -LiteralPath $new -Value 'leitor novo'
    $first = New-Installer 'anterior' (Join-Path $env:SystemRoot 'System32\PING.EXE')
    $next = New-Installer 'atual' $new

    New-Item -Path "HKCU:\$registry" -Force | Out-Null
    foreach ($case in @(@('1.9.0', '2'), @('2.0.0', ''))) {
        Set-ItemProperty -Path "HKCU:\$registry" -Name DisplayVersion -Value $case[0]
        Invoke-Installer $next
        if ([IO.File]::ReadAllText((Join-Path $installed 'opcao.txt')) -ne $case[1]) {
            throw "Com a versao $($case[0]) instalada, a opcao sugerida esta errada."
        }
    }

    Invoke-Installer $first
    if ((Get-Leftovers).Count -ne 0) { throw 'A primeira instalacao nao deve deixar sobras.' }
    $open = Start-Process -FilePath $reader -ArgumentList '-n 600 127.0.0.1' -WindowStyle Hidden -PassThru

    # A segunda volta encontra o leitor antigo ainda em uso.
    foreach ($round in 1, 2) {
        Invoke-Installer $next
        if ($open.HasExited) { throw 'A atualizacao nao deve derrubar a sessao aberta.' }
        if ((Get-Content -LiteralPath $reader) -ne 'leitor novo') { throw 'O leitor em uso deve ser trocado.' }
        if ((Get-Leftovers).Count -ne 1) { throw 'So o arquivo ainda em uso pode sobrar.' }
    }

    Stop-Process -Id $open.Id -Force
    $open.WaitForExit()
    Invoke-Installer $next
    if ((Get-Leftovers).Count -ne 0) { throw 'A instalacao seguinte deve apagar a sobra.' }

    Copy-Item -LiteralPath $new -Destination (Join-Path $installed 'quotadesk-cli.old-1.exe')
    $removal = Start-Process -FilePath (Join-Path $installed 'uninstall.exe') -ArgumentList "_?=$installed" -Wait -PassThru
    if ($removal.ExitCode -ne 0 -or (Get-Leftovers).Count -ne 0 -or
        (Get-Content -LiteralPath (Join-Path $installed 'fechado.txt')) -ne $reader) {
        throw 'A desinstalacao deve fechar o leitor instalado e apagar as sobras.'
    }
    Write-Host 'PASS: a atualizacao sugere manter o que ja existe e troca um leitor em uso sem derrubar a sessao aberta.'
}
finally {
    if ($open -and -not $open.HasExited) { Stop-Process -Id $open.Id -Force; $open.WaitForExit() }
    Remove-Item -Path "HKCU:\$registry" -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $fixture -Recurse -Force
}
