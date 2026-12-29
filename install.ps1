# Instala a versão mais recente do QuotaDesk publicada no GitHub, sem compilar e sem administrador.
# Uso (PowerShell):  irm https://raw.githubusercontent.com/srbunnie/QuotaDesk/main/install.ps1 | iex
$ErrorActionPreference = 'Stop'
& {
    $url = 'https://github.com/srbunnie/QuotaDesk/releases/latest/download/QuotaDesk-win-x64.zip'
    $app = Join-Path $env:LOCALAPPDATA 'Programs\QuotaDesk'
    $id = [guid]::NewGuid().ToString('N')
    $zip = Join-Path $env:TEMP "QuotaDesk-$id.zip"
    $new = "$app-novo-$id"
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Write-Host 'Baixando o QuotaDesk...' -ForegroundColor Cyan
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $zip
        # Um pacote com defeito para aqui, com a versão instalada ainda no lugar.
        Expand-Archive -LiteralPath $zip -DestinationPath $new
        if (-not (Test-Path -LiteralPath (Join-Path $new 'QuotaDesk.exe'))) { throw 'O pacote baixado não contém QuotaDesk.exe.' }
        # Fecha só a cópia instalada nesta pasta antes de substituir os arquivos.
        Get-Process QuotaDesk -ErrorAction SilentlyContinue | Where-Object {
            $_.Path -and $_.Path.StartsWith($app + '\', [StringComparison]::OrdinalIgnoreCase)
        } | Stop-Process -Force
        Start-Sleep -Milliseconds 800
        # Um agente pode estar com o leitor de cotas aberto. O Windows não apaga um executável em uso,
        # mas deixa movê-lo: a sessão aberta continua e a próxima já usa o arquivo novo.
        $reader = Join-Path $app 'quotadesk-cli.exe'
        if (Test-Path -LiteralPath $reader) {
            Move-Item -LiteralPath $reader -Destination "$app-leitor-$id.old"
        }
        if (Test-Path -LiteralPath $app) { Remove-Item -LiteralPath $app -Recurse -Force }
        Move-Item -LiteralPath $new -Destination $app
        Remove-Item -Path ($app + '-leitor-*.old') -Force -ErrorAction SilentlyContinue
    }
    finally { Remove-Item -LiteralPath $zip, $new -Recurse -Force -ErrorAction SilentlyContinue }

    $exe = Join-Path $app 'QuotaDesk.exe'
    $shell = New-Object -ComObject WScript.Shell
    foreach ($folder in @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))) {
        $link = $shell.CreateShortcut((Join-Path $folder 'QuotaDesk.lnk'))
        $link.TargetPath = $exe
        $link.Arguments = '--open'
        $link.WorkingDirectory = $app
        $link.IconLocation = "$exe,0"
        $link.Description = 'QuotaDesk - cotas das ferramentas de IA'
        $link.Save()
    }
    Start-Process -FilePath $exe -ArgumentList '--open'
    Write-Host "QuotaDesk instalado em $app e aberto. Atalhos criados no Menu Iniciar e na Área de Trabalho." -ForegroundColor Green
}
