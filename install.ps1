# Installs the latest Smooth of this repository for the current user, with the settings that come along.
# Settings that were there before are kept beside the new ones as config.before-<time>.toml.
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

    # A running Smooth writes its settings when it leaves, so it has to go first.
    if (Get-Process smooth -ErrorAction SilentlyContinue) {
        Start-Process $exe '--quit'
        for ($i = 0; $i -lt 60 -and (Get-Process smooth -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 250 }
        if (Get-Process smooth -ErrorAction SilentlyContinue) { throw 'Smooth is still running. Quit it and try again.' }
    }

    # Without this file Smooth starts with the settings built into it.
    $config = Join-Path $env:LOCALAPPDATA 'Smooth\config.toml'
    $kept = $null
    if (Test-Path -LiteralPath $config) {
        $kept = "config.before-$(Get-Date -Format yyyyMMdd-HHmmss).toml"
        Rename-Item -LiteralPath $config $kept
    }

    # Not -Wait: that would also wait for the Smooth it starts.
    $setup = Start-Process $exe '--install' -PassThru
    $setup.WaitForExit()
    if (-not (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'Programs\Smooth\smooth.exe'))) { throw 'Smooth was not installed.' }

    "Smooth $($release.tag_name) is installed, with the settings from the repository."
    if ($kept) { "Your settings from before: $(Join-Path $env:LOCALAPPDATA "Smooth\$kept")" }
}
