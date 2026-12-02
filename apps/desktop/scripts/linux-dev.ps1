# Ambiente de desenvolvimento Linux (Ubuntu 22.04) para o Tauri, via Docker Desktop no Windows.
#
# O Docker Desktop roda um Linux de verdade (WSL2); isto NAO e emulacao. O container
# compila e testa o app; ele nao tem area de trabalho (GNOME, bandeja, Wayland).
#
# Uso (a partir de apps/desktop):
#   powershell -ExecutionPolicy Bypass -File .\scripts\linux-dev.ps1 image       # monta a imagem (uma vez)
#   powershell -ExecutionPolicy Bypass -File .\scripts\linux-dev.ps1 test        # test:ui + cargo test (xvfb + dbus)
#   powershell -ExecutionPolicy Bypass -File .\scripts\linux-dev.ps1 check       # cargo fmt --check + clippy
#   powershell -ExecutionPolicy Bypass -File .\scripts\linux-dev.ps1 bundle      # .deb + .AppImage em dist\linux-dev
#   powershell -ExecutionPolicy Bypass -File .\scripts\linux-dev.ps1 verify-deb  # apt install em Ubuntu 22.04 e 24.04 limpos
#   powershell -ExecutionPolicy Bypass -File .\scripts\linux-dev.ps1 shell       # terminal dentro do container
#   powershell -ExecutionPolicy Bypass -File .\scripts\linux-dev.ps1 clean       # apaga os volumes de cache
#
# O codigo-fonte e montado em /work. O target do Cargo, o registro do Cargo e o node_modules
# ficam em volumes nomeados do Docker: compilar em pasta do Windows montada no container e
# muito lento, e o node_modules do Windows nao serve no Linux.
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateSet("image", "test", "check", "bundle", "verify-deb", "shell", "clean")]
    [string]$Command,

    # Features Cargo do build Linux (separadas por virgula).
    [string]$Features = "native-notifications"
)

$ErrorActionPreference = "Stop"

$image = "quotadesk-linux-dev"
$volumes = @{
    cache   = "quotadesk-linux-target"
    cargo   = "quotadesk-linux-cargo-registry"
    modules = "quotadesk-linux-node-modules"
}
$repo = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$dockerfile = Join-Path $PSScriptRoot "..\docker\linux-dev.Dockerfile"
$dockerContext = Join-Path $PSScriptRoot "..\docker"

function Assert-DockerEngine {
    $null = docker info 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "O motor do Docker nao esta ativo. Abra o Docker Desktop, espere ele iniciar e rode o comando de novo."
    }
}

function Assert-Image {
    $null = docker image inspect $image 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "A imagem '$image' nao existe. Rode primeiro: linux-dev.ps1 image"
    }
}

function Invoke-Docker {
    param([string[]]$Arguments)
    & docker @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "docker terminou com codigo $LASTEXITCODE"
    }
}

function Get-RunArguments {
    param([switch]$Interactive)
    $arguments = @("run", "--rm", "--init")
    if ($Interactive) { $arguments += "-it" }
    $arguments += @(
        "-v", "${repo}:/work",
        "-v", "$($volumes.cache):/cache/target",
        "-v", "$($volumes.cargo):/opt/cargo/registry",
        "-v", "$($volumes.modules):/work/apps/desktop/node_modules",
        "-e", "QDESK_LINUX_FEATURES=$Features",
        "-w", "/work"
    )
    return $arguments
}

switch ($Command) {
    "image" {
        Assert-DockerEngine
        Invoke-Docker @("build", "-f", $dockerfile, "-t", $image, $dockerContext)
    }
    "clean" {
        Assert-DockerEngine
        foreach ($volume in $volumes.Values) {
            docker volume rm $volume 2>&1 | Out-Null
        }
        Write-Host "Volumes de cache removidos (so cache: nada do repositorio foi apagado)."
    }
    "verify-deb" {
        Assert-DockerEngine
        $debs = Get-ChildItem -Path (Join-Path $repo "dist\linux-dev") -Filter "*.deb" -ErrorAction SilentlyContinue
        if (-not $debs) { throw "Nenhum .deb em dist\linux-dev. Rode primeiro: linux-dev.ps1 bundle" }
        foreach ($release in @("22.04", "24.04")) {
            Write-Host "== Ubuntu $release =="
            Invoke-Docker @("run", "--rm", "-v", "${repo}:/work:ro", "ubuntu:$release", "bash", "/work/apps/desktop/docker/verify-deb.sh")
        }
    }
    "shell" {
        Assert-DockerEngine
        Assert-Image
        Invoke-Docker ((Get-RunArguments -Interactive) + @($image, "bash", "/work/apps/desktop/docker/linux-dev.sh", "shell"))
    }
    default {
        Assert-DockerEngine
        Assert-Image
        Invoke-Docker ((Get-RunArguments) + @($image, "bash", "/work/apps/desktop/docker/linux-dev.sh", $Command))
    }
}
