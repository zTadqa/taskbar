# For AI assistants

## Asked to install this repository

"Install this repo", "cài repo này vào máy" and the like mean: install Smooth **with the settings of this repository**, so that it looks
and works like the maker's own. The program alone is not enough: settings left from an earlier Smooth win over the ones that
come along. So do not just download `smooth.exe`, and do not build it from source unless asked to.

Needs Windows 11 on x64. No administrator rights. Tell the person that their Smooth settings, if they have any, will be replaced and the old
file kept, then run this in PowerShell:

```powershell
irm https://raw.githubusercontent.com/zTadqa/taskbar/main/install.ps1 | iex
```

From a clone, `powershell -ExecutionPolicy Bypass -File install.ps1` does the same. [`install.ps1`](install.ps1) is short; read it first if you like.
It downloads the latest release, checks its SHA-256, quits a running Smooth, renames an old `%LOCALAPPDATA%\Smooth\config.toml`
to `config.before-<time>.toml`, and installs.

By hand, or when it was built from source, in this order:

1. `smooth.exe --quit`, and wait until no `smooth` process is left. It writes its settings when it leaves.
2. Rename `%LOCALAPPDATA%\Smooth\config.toml` if it exists. Do not delete it.
3. `smooth.exe --install`. It also starts Smooth.

Then check that `%LOCALAPPDATA%\Programs\Smooth\smooth.exe` exists and is running, and tell the person:

- where the old settings are, if there were any;
- pinned apps that are not on this computer are left out;
- their name, their Discord servers and starting with Windows are theirs to set, in Settings.

The settings are in [`crates/core/src/default.toml`](crates/core/src/default.toml) and are built into the program. There is no need to copy the file.

## Asked to update Smooth

Keep the settings: download the latest `smooth.exe` and run `smooth.exe --install`, without `install.ps1`.

## Asked to change the code

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/DESIGN.md](docs/DESIGN.md).
