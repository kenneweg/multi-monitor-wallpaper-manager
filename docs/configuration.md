# Configuration and diagnostics

Open **Settings...** from the tray or start Stillshift again to edit preferences without a restart. Only the resident process validates and writes settings; the temporary editor sends bounded, request-tagged messages and displays any save error.

Settings live in `%LOCALAPPDATA%\Stillshift\settings.conf`. No wallpaper images or rendered copies are stored by Stillshift. Windows itself maintains wallpaper caches. Settings are written only when preferences change, via a temporary file and atomic replacement. Stop Stillshift before editing them manually.

```ini
folder=C:\Wallpapers
minutes=60
fullscreen_pause=false
paused=false
fit=fill
resolution.3840x2160=C:\Wallpapers\4K
resolution.1440x2560=C:\Wallpapers\Portrait
```

`minutes` accepts 1–10080. The tray offers 15, 30, 60 and 120 minutes; use Settings, the file or CLI for other values. Booleans must be `true` or `false`. Duplicate keys, unknown keys and malformed values fail visibly without overwriting the file. Folder names must be Unicode, absolute local paths, without newlines or NUL. Network drives and reparse points are rejected to keep the app offline; a stored folder that becomes one is treated as unavailable. UTF-8 files with or without a byte-order mark are accepted. Collection order and each folder's shuffle bag are in memory and restart when the app restarts. Old settings files without fit or folder rules remain valid and use Fill.

`fit` accepts `fill`, `fit`, `stretch` or `center` and applies globally. `resolution.WIDTHxHEIGHT` specifies a folder for that exact physical orientation. `monitor.HEX` keys encode the UTF-8 bytes of a stable Windows monitor device path as hexadecimal, keeping separators out of the settings syntax; create these rules through Settings rather than typing an identifier. Disconnected monitor rules stay in the file. Precedence is monitor, then resolution, then default. If the selected override is missing or has no decodable image, the default folder is used instead (even if a lower-priority resolution rule exists). The tray reports this fallback. The app merges equivalent folder paths by filesystem identity and rejects reparse points, including cloud placeholders.

Startup uses only the current user's `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value named `Stillshift`, with a quoted executable path. The installer uses the same value as a manual installation. Moving a portable executable requires toggling startup off and on from its new location. There is no scheduled task or service.

```powershell
# Decode the collection and propose a monitor assignment; does not change
# wallpaper, settings, startup, or another running manager.
.\stillshift.exe --dry-run --folder 'C:\Wallpapers' --report "$env:TEMP\stillshift-dry-run.txt"

# Read the current Windows wallpaper, crop position and slideshow status.
.\stillshift.exe --inspect --report "$env:TEMP\stillshift-state.txt"

# Configure and start (only one manager instance allowed).
.\stillshift.exe --folder 'C:\Wallpapers' --interval-minutes 60 --startup on

# Validate executable icon resources, version and per-monitor-v2 awareness silently.
.\stillshift.exe --self-check --report "$env:TEMP\stillshift-self-check.txt"

# Exit the running instance.
.\stillshift.exe --exit
```

GUI executables return immediately in an interactive PowerShell prompt. For scripted diagnostics use `Start-Process -Wait -PassThru` and check `ExitCode`. Without `--report`, diagnostic output is shown in a native message box. With `--report`, errors are written to that file with a nonzero exit status and no modal dialog. Reports can contain personal filenames and should be kept private.

If Ctrl+Win+R is unavailable, a tray notification explains the conflict. Exit the other application and select Next wallpapers to retry registration. The Next command remains available without the hotkey.
