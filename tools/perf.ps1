# Run with pwsh -File tools/perf.ps1. Only pass trusted Smooth builds.
[CmdletBinding()]
param(
    [string]$Before = "$env:LOCALAPPDATA\Programs\Smooth\smooth.exe",
    [string]$After = "$PSScriptRoot\..\target\release\smooth.exe",
    [ValidateSet(1,3,5)] [int]$Pairs = 3,
    [switch]$SelfTest
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$noPaint = 'point at the next place','press and let go','point along the apps','an icon hops'
$watch = @('open Start','type in Start','scroll Start','open Quick settings','open Home','open Settings',
    'a key goes down after a rest','after a rest: Start','after a rest: Quick settings',
    'after a rest: Alt+Tab','after a rest: Win+Tab','Alt+Tab','Win+Tab',
    'next window in the switcher','close the switcher') + $noPaint

function Read-Bench([string[]]$Lines) {
    $rows = @{}
    foreach ($line in $Lines) {
        if ($line -match '^private working set after trim (\d+\.\d+) MiB$') {
            $rows.Add('MiB',[double]$Matches[1])
        } elseif ($line -match '^(.+?)\s+((?:\d+(?:\.\d+)?\s+){11}\d+)\s*$' -and $watch -contains $Matches[1]) {
            $name = $Matches[1]
            $v = $Matches[2] -split '\s+'
            if ([int]$v[4] -le 0) { throw "Empty sample: $name" }
            $rows.Add($name, [pscustomobject]@{ First=[double]$v[0]; Median=[double]$v[1]; Worst=[double]$v[2]
                Later=[double]$v[3]; Count=[int]$v[4]; Paints=[int]$v[11] })
        }
    }
    foreach ($name in ($watch + 'MiB')) {
        if (!$rows.ContainsKey($name)) { throw "Incomplete benchmark: $name" }
    }
    if ($rows.MiB -le 0) { throw 'Invalid memory measurement' }
    return $rows
}

function Get-Middle($Values) {
    $sorted = @($Values | Sort-Object)
    return $sorted[[int][math]::Floor($sorted.Count / 2)]
}

function Compare-Bench($Old, $New) {
    foreach ($name in ($watch + 'MiB')) {
        if ($name -eq 'MiB') {
            $fields = @('MiB')
        } else {
            $fields = 'First','Median','Worst','Later','Paints'
            $counts = @(($Old + $New) | ForEach-Object { $_[$name].Count } | Sort-Object -Unique)
            if ($counts.Count -ne 1) { throw "Workload changed: $name" }
        }
        foreach ($field in $fields) {
            $values = { if ($field -eq 'MiB') { $_.MiB } else { $_[$name].$field } }
            $a = Get-Middle ($Old | ForEach-Object $values)
            $b = Get-Middle ($New | ForEach-Object $values)
            $limit = switch ($field) {
                'MiB'    { $a + [math]::Max(8.0, 0.15 * $a) }
                'Median' { $a + [math]::Max(2.0, 0.3 * $a) }
                'Paints' { if ($noPaint -contains $name) { 0 } else { $a + [math]::Max(4.0, 0.2 * $a) } }
                default  { $a + [math]::Max(6.0, 0.5 * $a) }
            }
            [pscustomobject]@{ Action=$name; Metric=$field; Before=$a; After=$b; Limit=[math]::Round($limit,2); Failed=($b -gt $limit) }
        }
    }
}

# Sample the high-water mark reported by Windows, not the instantaneous working set.
# A process can exit between Refresh and the read. Keep the last successful value.
function Wait-BenchPeak([System.Diagnostics.Process]$Process) {
    $elapsed = [System.Diagnostics.Stopwatch]::StartNew()
    $peak = 0L
    while (!$Process.WaitForExit(150)) {
        if ($elapsed.ElapsedMilliseconds -ge 240000) {
            if (!$Process.HasExited) { $Process.Kill() }
            throw "Benchmark timed out: $($Process.Id)"
        }
        try {
            $Process.Refresh()
            $peak = [Math]::Max($peak, $Process.PeakWorkingSet64)
        } catch {
            if (!$Process.HasExited) { throw }
        }
    }
    $Process.WaitForExit()
    if ($peak -gt 0) { [math]::Round($peak / 1MB, 2) }
}

if ($SelfTest) {
    $sample = @($watch | ForEach-Object { "$_   4.0 3.0 5.0 0.2 4 0 0 0.1 1.0 0.1 0.4 0" }) + 'private working set after trim 60.0 MiB'
    $good = Read-Bench $sample
    $bad = Read-Bench $sample
    $bad['open Start'].Median = 9.0
    $bad['an icon hops'].Paints = 1
    $bad.MiB = 76.0
    $standard = @($good,$good,$good)
    $one = @(Compare-Bench $standard @($bad,$good,$good) | Where-Object Failed)
    $two = @(Compare-Bench $standard @($good,$bad,$bad) | Where-Object Failed)
    if ($one.Count -ne 0 -or $two.Count -ne 3) { throw 'Regression detection failed' }
    $rejected = $false
    try { $null = Read-Bench $sample[1..($sample.Length-1)] } catch { $rejected = $true }
    if (!$rejected) { throw 'Missing row accepted' }
    $child = Start-Process -FilePath (Get-Process -Id $PID).Path -ArgumentList '-NoProfile','-Command','Start-Sleep -Milliseconds 450' -WindowStyle Hidden -PassThru
    $samplePeak = Wait-BenchPeak $child
    if ($child.ExitCode -ne 0 -or !($samplePeak -gt 0)) { throw 'Peak working set was not measured' }
    'PASS: noisy run, timing, redraws, memory, peak working set and missing data'
    return
}

$exe = @{ before=(Resolve-Path -LiteralPath $Before).Path; after=(Resolve-Path -LiteralPath $After).Path }
$dir = Join-Path "$PSScriptRoot\..\out" ("perf-" + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
$null = New-Item -ItemType Directory -Path $dir
Write-Host "Logs: $dir"
$hash = @{}
foreach ($side in 'before','after') {
    $hash[$side] = (Get-FileHash -LiteralPath $exe[$side]).Hash
    $version = (& $exe[$side] --version | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $version -notmatch '^Smooth \d+\.\d+\.\d+$') { throw "Invalid version: $side" }
    "$side $version $($hash[$side])" | Tee-Object -FilePath "$dir/builds.txt" -Append
}
if ($hash.before -eq $hash.after) { throw 'Same build on both sides. Select an independent baseline.' }
$runs = @{ before=@(); after=@() }
$homeWas = $env:SMOOTH_HOME
$testWas = $env:SMOOTH_TEST
try {
    $env:SMOOTH_TEST = '1'
    for ($i=1; $i -le $Pairs; $i++) {
        $order = if ($i % 2) { 'before','after' } else { 'after','before' }
        foreach ($side in $order) {
            Write-Host "$i/$Pairs $side"
            $env:SMOOTH_HOME = "$dir\home-$side-$i"
            $log = "$dir\$side-$i.txt"
            $p = Start-Process -FilePath $exe[$side] -ArgumentList '--render','bench' -WindowStyle Hidden -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err"
            $peak = Wait-BenchPeak $p
            if ($p.ExitCode -ne 0) { throw "Benchmark failed: $log.err" }
            if ($null -eq $peak) { Write-Warning "No peak available for $side run $i" }
            [pscustomobject]@{ Build=$side; Run=$i; PeakWorkingSetMiB=$peak } |
                Export-Csv -LiteralPath "$dir/peak.csv" -Append
            $runs[$side] += Read-Bench (Get-Content -LiteralPath $log)
        }
    }
} finally {
    $env:SMOOTH_HOME = $homeWas
    $env:SMOOTH_TEST = $testWas
}
foreach ($side in 'before','after') {
    if ((Get-FileHash -LiteralPath $exe[$side]).Hash -ne $hash[$side]) { throw "Build changed during test: $side" }
}
$report = @(Compare-Bench $runs.before $runs.after)
$report | Export-Csv "$dir\comparison.csv" -NoTypeInformation
$report | Where-Object { $_.Failed -or $_.Metric -in 'Median','MiB' } | Format-Table -AutoSize
if ($report.Failed -contains $true) { throw "Regression detected. Inspect $dir\comparison.csv before proceeding." }
if ($Pairs -eq 1) { 'SMOKE ONLY: one pair cannot establish a trend' } else { 'PASS: hidden benchmark within limits' }
