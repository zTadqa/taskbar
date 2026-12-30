# Read-only check after installing a reviewed Windows release. No restart or automatic rollback.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Expected,
    [string]$Installed = "$env:LOCALAPPDATA\Programs\Smooth\smooth.exe"
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$exe = (Resolve-Path -LiteralPath $Installed).Path
if ((Resolve-Path -LiteralPath $Expected).Path -eq $exe) { throw 'Supply an independent reviewed artifact.' }
$sha = (Get-FileHash -LiteralPath $Expected).Hash

function Get-SmoothMain([switch]$Starting) {
    if ((Get-FileHash -LiteralPath $exe).Hash -ne $sha) { throw 'Unexpected installed build or rollback' }
    $all = @(Get-CimInstance Win32_Process -Filter "Name = 'smooth.exe'" | Where-Object { $_.ExecutablePath -eq $exe })
    $main = @($all | Where-Object { $_.CommandLine -match '^\s*("[^"]+"|\S+)(?:\s+--logon)?\s*$' })
    if ($main.Count -ne 1) { throw "Expected one main process, found $($main.Count)" }
    $id = $main[0].ProcessId
    $process = Get-Process -Id $id
    # Sign-in can paint before the watchdog launcher has finished.
    $deadline = $process.StartTime.AddSeconds(30)
    while (!($all | Where-Object { $_.CommandLine -match "\s--watch\s+$id\s*$" })) {
        if (!$Starting -or $main[0].CommandLine -notmatch '\s--logon\s*$' -or (Get-Date) -ge $deadline) {
            throw 'Missing taskbar recovery guard'
        }
        Start-Sleep -Milliseconds 250
        if ($process.HasExited) { throw 'Smooth stopped while starting the taskbar guard' }
        $all = @(Get-CimInstance Win32_Process -Filter "Name = 'smooth.exe'" | Where-Object { $_.ExecutablePath -eq $exe })
    }
    $process
}

$first = Get-SmoothMain -Starting
$version = (& $exe --version | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $version -notmatch '^Smooth \d+\.\d+\.\d+$') { throw 'Unexpected version response' }
$cpu = $first.TotalProcessorTime.TotalMilliseconds
$start = $first.StartTime
Write-Host "$version verified. Checking process continuity for 45 seconds..."
Start-Sleep -Seconds 45
$last = Get-SmoothMain
if ($first.Id -ne $last.Id -or $start -ne $last.StartTime) { throw 'Smooth restarted during verification' }
$dir = Join-Path $PSScriptRoot '..\out'
$null = New-Item -ItemType Directory -Path $dir -Force
$log = Join-Path $dir ("post-update-" + (Get-Date -Format 'yyyyMMdd-HHmmss-fff') + '.json')
[pscustomobject]@{
    Version = $version
    SHA256 = $sha
    ProcessAgeSeconds = [math]::Round(((Get-Date) - $start).TotalSeconds,1)
    CpuDeltaMs = [math]::Round($last.TotalProcessorTime.TotalMilliseconds - $cpu,1)
    WorkingSetMiB = [math]::Round($last.WorkingSet64 / 1MB,1)
    Handles = $last.HandleCount
    Threads = $last.Threads.Count
    OldFile = Test-Path -LiteralPath ([IO.Path]::ChangeExtension($exe,'old.exe'))
    NewFile = Test-Path -LiteralPath ([IO.Path]::ChangeExtension($exe,'new.exe'))
} | ConvertTo-Json | Tee-Object -FilePath $log
Write-Host "PASS: installed build, main process and guard. Log: $log"
