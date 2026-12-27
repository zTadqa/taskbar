# Installs the latest Smooth of this repository for the current user, with the settings that come along.
# Settings from before are kept beside the new ones as config.before-<number>.toml. Run again, it only updates the program.
#   irm https://raw.githubusercontent.com/zTadqa/taskbar/main/install.ps1 | iex
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $release = Invoke-RestMethod 'https://api.github.com/repos/zTadqa/taskbar/releases/latest' -UseBasicParsing
    $file = $release.assets | Where-Object name -eq 'smooth.exe'
    $folder = Join-Path $env:TEMP "smooth-$($release.tag_name)-$PID"
    New-Item -ItemType Directory -Force $folder | Out-Null
    $exe = Join-Path $folder 'smooth.exe'
    Invoke-WebRequest $file.browser_download_url -OutFile $exe -UseBasicParsing
    if ("sha256:$((Get-FileHash $exe -Algorithm SHA256).Hash)" -ne $file.digest) { throw 'The download is damaged. Nothing was changed.' }

    # Quits a running Smooth, keeps settings from before aside the first time, installs and starts. Not -Wait: that would
    # also wait for the Smooth it starts.
    $setup = Start-Process $exe '--setup' -PassThru
    $null = $setup.Handle
    $setup.WaitForExit()
    Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
    if ($setup.ExitCode -ne 0) { throw 'Smooth was not installed.' }
    "Smooth $($release.tag_name) is installed."
    Get-ChildItem (Join-Path $env:LOCALAPPDATA 'Smooth') -Filter 'config.before-*.toml' -ErrorAction SilentlyContinue |
        ForEach-Object { "Settings from before: $($_.FullName)" }
}
