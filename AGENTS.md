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
It downloads the latest release, checks its SHA-256 and runs `smooth.exe --setup`. The first time that renames an old
`%LOCALAPPDATA%\Smooth\config.toml` to `config.before-<number>.toml`, installs, and makes Smooth start with Windows. Later it only updates the program.

Built from source: run `smooth.exe --setup` with the result. Opening `Smooth-Setup.exe` from the release does the same.

If it says that Smooth already runs from another folder, stop and ask the person. Do not quit or replace that copy on your own.

Then check that `%LOCALAPPDATA%\Programs\Smooth\smooth.exe` exists and is running, and tell the person:

- where the old settings are, if there were any;
- pinned apps that are not on this computer are left out;
- their name and their Discord servers are theirs to set, in Settings.

The settings are in [`crates/core/src/default.toml`](crates/core/src/default.toml) and are built into the program. There is no need to copy the file.

## Asked to update Smooth

*Settings → About* looks for a new version, and a click brings it. Running the same command again also works. Both keep the settings.

## Asked to remove Smooth

*Settings → About → Remove*, or `smooth.exe --uninstall`. It deletes settings, notes and lists as well and cannot be undone, so it asks. Leave
that answer to the person.

## Asked to change the code

Read [CONTRIBUTING.md](CONTRIBUTING.md), [docs/DESIGN.md](docs/DESIGN.md) and [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
Before shipping changes, compare the candidate against a trusted release with `pwsh -File tools/perf.ps1 -Before <baseline.exe> -After <candidate.exe>`.
Keep the raw logs outside Git. Report failures, skipped checks and real-screen limits. Never change the baseline or thresholds to pass a run.
