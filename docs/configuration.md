# Configuration and diagnostics

Settings live in `%LOCALAPPDATA%\Stillshift\settings.conf`. No wallpaper images or rendered copies are stored by Stillshift. Windows itself maintains wallpaper caches. Settings are written only when preferences change, via a temporary file and atomic replacement. Stop Stillshift before editing them manually.

```ini
folder=C:\Wallpapers
minutes=60
fullscreen_pause=false
paused=false
```

`minutes` accepts 1–10080. The tray offers 15, 30, 60 and 120 minutes; use the file or CLI for other values. Booleans must be `true` or `false`. Duplicate keys, unknown keys and malformed values fail visibly without overwriting the file. Folder names must be Unicode, absolute local paths, without newlines or NUL. Network drives and reparse points are rejected to keep the app offline. UTF-8 files with or without a byte-order mark are accepted. Collection order and the shuffle bag are in memory and restart when the app restarts.

Startup uses only the current user's `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value named `Stillshift`, with a quoted executable path. Moving the executable requires toggling startup off and on from its new location. There is no scheduled task or service.

```powershell
# Decode the collection and propose a monitor assignment; does not change
# wallpaper, settings, startup, or another running manager.
.\stillshift.exe --dry-run --folder 'C:\Wallpapers' --report "$env:TEMP\stillshift-dry-run.txt"

# Read fullscreen pause policy without changing wallpaper, focus or input.
.\stillshift.exe --check-fullscreen --report "$env:TEMP\stillshift-fullscreen.txt"

# Read the current Windows wallpaper, crop position and slideshow status.
.\stillshift.exe --inspect --report "$env:TEMP\stillshift-state.txt"

# Configure and start (only one manager instance allowed).
.\stillshift.exe --folder 'C:\Wallpapers' --interval-minutes 60 --startup on

# Control the running instance.
.\stillshift.exe --next
.\stillshift.exe --exit
```

GUI executables return immediately in an interactive PowerShell prompt. For scripted diagnostics use `Start-Process -Wait -PassThru` and check `ExitCode`. Without `--report`, diagnostic output is shown in a native message box. With `--report`, errors are written to that file with a nonzero exit status and no modal dialog. Reports can contain personal filenames and should be kept private. `--next` queues a request; successful command dispatch does not prove that Windows changed the wallpaper. Inspect the state afterwards.

`--simulate-events` queues the topology reconciliation path for development tests; it does not alter monitor settings. Physical disconnect/reconnect and sleep/wake testing are separate checks. 

If Ctrl+Win+R is unavailable, a native message explains the conflict. Exit the other application and select Next wallpapers to retry registration. The Next command remains available without the hotkey.
