param(
    [Parameter(Mandatory = $true)][string]$Name,
    [Parameter(Mandatory = $true)][string]$FilePath,
    [string[]]$ArgumentList = @(),
    [string]$WorkingDirectory = (Get-Location).Path,
    [int]$WarmupSeconds = 20,
    [int]$SampleSeconds = 60,
    [int]$SampleEverySeconds = 5,
    [string]$OutputPath = (Join-Path $PSScriptRoot 'results.csv')
)

$ErrorActionPreference = 'Stop'
$logicalProcessors = [Environment]::ProcessorCount
$startOptions = @{ FilePath = $FilePath; WorkingDirectory = $WorkingDirectory; PassThru = $true }
if ($ArgumentList.Count -gt 0) { $startOptions.ArgumentList = $ArgumentList }
$savedElectronRunAsNode = $env:ELECTRON_RUN_AS_NODE
if ($Name -eq 'Electron') { Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue }
try { $started = Start-Process @startOptions }
finally { if ($Name -eq 'Electron' -and $null -ne $savedElectronRunAsNode) { $env:ELECTRON_RUN_AS_NODE = $savedElectronRunAsNode } }
$rootPid = $started.Id

function Get-ProcessTreeIds([int]$RootId) {
    $all = Get-CimInstance Win32_Process
    $ids = [System.Collections.Generic.HashSet[int]]::new()
    [void]$ids.Add($RootId)
    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($item in $all) {
            $parent = [int]$item.ParentProcessId
            if ($ids.Contains($parent) -and -not $ids.Contains([int]$item.ProcessId)) {
                [void]$ids.Add([int]$item.ProcessId)
                $changed = $true
            }
        }
    }
    return @($ids)
}

try {
    Start-Sleep -Seconds $WarmupSeconds
    $samples = [System.Collections.Generic.List[object]]::new()
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $initialCpu = 0.0
    $lastCpu = 0.0
    $lastSampleAt = 0.0
    while ($watch.Elapsed.TotalSeconds -lt $SampleSeconds) {
        $ids = Get-ProcessTreeIds $rootPid
        $processes = @(Get-Process -Id $ids -ErrorAction SilentlyContinue)
        if ($processes.Count -eq 0) { throw "Benchmark process tree exited early: $Name" }
        $cpu = [double](($processes | Measure-Object -Property CPU -Sum).Sum)
        $privateBytes = [double](($processes | Measure-Object -Property PrivateMemorySize64 -Sum).Sum)
        $workingSet = [double](($processes | Measure-Object -Property WorkingSet64 -Sum).Sum)
        if ($samples.Count -eq 0) { $initialCpu = $cpu }
        $lastCpu = $cpu
        $lastSampleAt = $watch.Elapsed.TotalSeconds
        $samples.Add([pscustomobject]@{
            Seconds = $lastSampleAt
            CpuSeconds = $cpu
            PrivateMiB = $privateBytes / 1MB
            WorkingSetMiB = $workingSet / 1MB
            ProcessCount = $processes.Count
        })
        Start-Sleep -Seconds $SampleEverySeconds
    }
    $watch.Stop()

    $cpuDelta = [Math]::Max(0, $lastCpu - $initialCpu)
    $elapsed = [Math]::Max(1, $lastSampleAt - $samples[0].Seconds)
    $result = [pscustomobject]@{
        Timestamp = (Get-Date).ToString('s')
        Name = $Name
        Mode = if ($ArgumentList -contains '--turing-sim') { 'turing-8hz-simulation' } else { 'idle-dashboard' }
        WarmupSeconds = $WarmupSeconds
        SampleSeconds = [Math]::Round($elapsed, 1)
        AvgCpuMachinePercent = [Math]::Round(($cpuDelta / $elapsed / $logicalProcessors) * 100, 2)
        AvgCpuOneCorePercent = [Math]::Round(($cpuDelta / $elapsed) * 100, 2)
        AvgPrivateMiB = [Math]::Round(($samples | Measure-Object -Property PrivateMiB -Average).Average, 1)
        PeakPrivateMiB = [Math]::Round(($samples | Measure-Object -Property PrivateMiB -Maximum).Maximum, 1)
        AvgWorkingSetMiB = [Math]::Round(($samples | Measure-Object -Property WorkingSetMiB -Average).Average, 1)
        PeakWorkingSetMiB = [Math]::Round(($samples | Measure-Object -Property WorkingSetMiB -Maximum).Maximum, 1)
        ProcessCount = ($samples | Measure-Object -Property ProcessCount -Maximum).Maximum
    }

    $result | Format-List | Out-String | Write-Output
    if (Test-Path $OutputPath) { $result | Export-Csv -Path $OutputPath -NoTypeInformation -Append }
    else { $result | Export-Csv -Path $OutputPath -NoTypeInformation }
}
finally {
    $treeIds = @(Get-ProcessTreeIds $rootPid)
    foreach ($id in $treeIds | Where-Object { $_ -ne $rootPid }) {
        Stop-Process -Id $id -Force -ErrorAction SilentlyContinue
    }
    Stop-Process -Id $rootPid -Force -ErrorAction SilentlyContinue
}
