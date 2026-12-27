# Tidy this PC

Settings → Tidy this PC uses the existing Settings rows. Only game mode acts automatically.

- **Starts with Windows** lists HKCU Run and the user’s Startup folder.
  Switches change StartupApproved, leaving commands and shortcuts in place.
  Machine entries, recognised security software and unfamiliar approval states open Windows Settings.
  Smooth’s own switch stays in General.
- **Busy in the background** samples only while this page is visible.
  It shows up to five apps using at least 5% CPU or 512 MiB of resident memory.
  End asks first and checks the foreground, PID and creation time again.
- **While a game runs** defaults to on, independently of whether the bar steps aside.
  At full-screen game transitions a worker applies or removes EcoQoS once.
  It skips the game’s folder, ancestors and descendants, anti-cheat, sound sessions,
  voice, capture, launchers, overlays and processes with explicit power policies.
  Switch-off, exit, the existing crash guard and the next start use game.json for recovery.
- **Leftover files** measures the user’s local TEMP when the page opens.
  Clear asks first, rechecks creation, access and write times against three full days,
  and reports only files actually removed. It skips links, junctions, busy and read-only files.
- **Put everything back** restores matching startup changes from startup.json and turns off
  game power saving. Later changes in Task Manager take precedence. Deleted files stay deleted.

## Safety limits and checks

End and EcoQoS are limited to recognised desktop apps in the same account and session.
Unknown apps, Windows processes, Smooth, security software, elevated and protected processes
are excluded. Cleanup requires TEMP to match the local application data folder’s Temp directory.
There are no new services, scheduled tasks, downloads, administrator prompts or idle polls.

Tests used isolated folders, simulated approval and recovery records, and one disposable child
for Windows power policy changes. The running bar, live startup registry and real TEMP were left alone.
Live Task Manager sync, a real game, forced shell termination and third-party protection suites
were not tested. Symlink creation in the folder test depends on Windows permissions.
The dark 1.25× sample is in target/may.png.
