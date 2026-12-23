# Configuration and diagnostics

Open **Settings...** from the tray or start Stillshift again to edit preferences without a restart. Save errors appear in the editor.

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

`minutes` accepts 1–10080. The tray offers 15, 30, 60 and 120 minutes; use Settings, the file or CLI for other values. Booleans must be `true` or `false`. Duplicate keys, unknown keys and malformed values fail visibly without overwriting the file. Folder names must be Unicode, absolute local paths, without newlines or NUL. Network drives and reparse points are rejected to keep the app offline; a stored folder that becomes one is treated as unavailable. UTF-8 files with or without a byte-order mark are accepted. Collection order and each folder's shuffle bag are in memory and restart when the app restarts. Settings files without fit or folder rules use Fill.

`fit` accepts `fill`, `fit`, `stretch` or `center` and applies globally. `resolution.WIDTHxHEIGHT` specifies a folder for that exact physical orientation. `monitor.HEX` keys encode the UTF-8 bytes of a stable Windows monitor device path as hexadecimal, keeping separators out of the settings syntax; create these rules through Settings rather than typing an identifier. Disconnected monitor rules stay in the file. Precedence is monitor, then resolution, then default. If the selected override is missing or has no decodable image, the default folder is used instead (even if a lower-priority resolution rule exists). The tray reports this fallback. The app merges equivalent folder paths by filesystem identity and rejects reparse points, including cloud placeholders.

Startup uses only the current user's `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value named `Stillshift`, with a quoted executable path. The installer uses the same value as a manual installation. Moving a portable executable requires toggling startup off and on from its new location. There is no scheduled task or service.

Dry-run decodes the default and override folders and proposes monitor assignments without changing wallpapers, preferences or startup. Inspect reads current Windows wallpapers, crop positions and slideshow status. Configure/start changes settings and starts the resident. Exit closes it.

```powershell
.\stillshift.exe --dry-run --folder 'C:\Wallpapers' --report "$env:TEMP\stillshift-dry-run.txt"
.\stillshift.exe --inspect --report "$env:TEMP\stillshift-state.txt"
.\stillshift.exe --folder 'C:\Wallpapers' --interval-minutes 60 --startup on
.\stillshift.exe --exit
```

GUI executables return immediately in an interactive PowerShell prompt. For scripted diagnostics use `Start-Process -Wait -PassThru` and check `ExitCode`. Without `--report`, diagnostic output is shown in a native message box. With `--report`, errors are written to that file with a nonzero exit status and no modal dialog. Reports can contain personal filenames and should be kept private.

If Ctrl+Win+R is unavailable, a tray notification explains the conflict. Exit the other application and select Next wallpapers to retry registration. The Next command remains available without the hotkey.

## Settings window

A default folder is required. New or changed folders must exist; unchanged folders may be temporarily absent. Apply saves immediately, OK saves and closes, and Cancel discards edits since the last Apply. Folder or rule changes rotate wallpapers; fit changes apply to the current images. Turning off fullscreen pause releases a waiting rotation. Other edits do not request a rotation. The shortcut status shows whether Ctrl+Win+R registered.

For an override, choose Monitor or Resolution, select the target, browse for a folder and choose Add / update rule. Apply and OK also add a completed pending rule; incomplete rules stop the save with a message. Changing rule type clears the target and folder. Select an existing rule to edit or remove it. Disconnected monitor rules remain editable. Labels show friendly display names and current resolutions.

Each distinct folder shuffles independently. Monitors sharing a folder receive different images and need enough usable images for all of them. Folder changes update the collection through directory events; the next scheduled change uses it. A missing folder preserves the desktop and is watched through its nearest existing parent. Monitor changes and wake request a debounced reassignment. Pause defers reassignment until resumed.

## Image support and limits

Folders are non-recursive. Candidates are JPEG (`.jpg`, `.jpeg`, `.jpe`, `.jfif`), PNG, BMP, GIF, TIFF, WebP, HEIC/HEIF and AVIF. Windows WIC must decode the image and Windows Shell must accept it. GIF and TIFF use the first frame. WebP, HEIC and AVIF depend on installed codecs; unsupported files are skipped. Images larger than 32768 pixels on either axis are rejected. Use local drives without junctions, symbolic links or cloud placeholders.

Corrupt or vanished images and images Windows refuses are skipped. Temporarily unreadable images, such as locked files, are eligible in the next shuffle cycle. Rejected images become eligible when size or modification time changes. If a rotation fails, the tray reports the error and releases images refused during it for a later retry. A rotation stops after Windows refuses three more images than there are monitors. Unapplied monitors retain their existing wallpapers.

Fullscreen pause uses Windows notification state and visible fullscreen windows on every monitor. Borderless monitor-covering windows count; ordinary maximized windows and tool, non-activating or click-through overlays do not. Inspection occurs only when a scheduled rotation is due or deferred, with event-driven resumption. Manual Next and Ctrl+Win+R work while paused or fullscreen. This heuristic is not a game-specific detector.

Windows applies wallpapers sequentially per monitor, so there can be visible skew. No online image sources, animated wallpapers, spanning, effects, profiles, triggers or auto-update are provided. There is no application networking, telemetry, service or administrator requirement.

Native settings were checked at 150% DPI. Live checks at 100%, 175% and 200% DPI, the light taskbar theme, physical monitor hotplug and real sleep/wake were not performed. See [measurement limits](benchmarks.md).
