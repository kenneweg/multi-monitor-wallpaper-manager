# Install, leave and return

## Install Stillshift

Download the installer or portable executable and `SHA256SUMS.txt` from [Releases](https://github.com/kenneweg/multi-monitor-wallpaper-manager/releases). Downloads are unsigned; Windows SmartScreen may warn. Verify the repository and compare the SHA-256 using `Get-FileHash` before running.

The per-user installer needs no administrator rights. It installs in `%LOCALAPPDATA%\Programs\Stillshift`, adds a Start menu shortcut and an entry in Windows Settings → Apps, and offers Start with Windows, enabled by default. It can take over a portable copy in that location, retaining preferences and using the same startup entry. Upgrades close the running copy before replacing files. They preserve the startup choice unless explicitly changed. Interactive setup offers to launch; silent upgrades restart a previously running copy.

For portable use, put `stillshift.exe` in a permanent local folder and run it. Enable Start with Windows in Settings if desired. If you move the executable, toggle startup off and on from its new location. Windows may place the tray icon in the hidden-icons area.

## Switch from another manager

1. Back up the existing manager's settings and startup configuration privately. For DisplayFusion, export `HKCU\Software\Binary Fortress Software\DisplayFusion` and record its startup values, service state and wallpaper/slideshow state. Preserve generated wallpaper files that could be overwritten. Check that backups are readable.
2. Use Stillshift's [dry-run diagnostics](configuration.md) to check the intended folder without changing wallpapers. Confirm enough images decode for every monitor. Reports contain personal filenames; keep them private.
3. Close fullscreen applications. Exit the previous manager normally and reversibly disable its user startup entry. Leave it installed. A service may need administrator rights; leave it unchanged if you lack access and record that limitation.
4. Start Stillshift, choose the local folder, interval and fit, and enable startup if wanted. Keep only one wallpaper manager active.
5. Inspect each monitor visually and with `--inspect`. Check tray controls, hotkey, pause/resume and a second launch opening Settings. Test missing or corrupt images with copies. Do not change monitor modes, scaling, GPU or game settings to test wallpapers.

## Return to the previous manager

1. Disable Stillshift's Start with Windows option, then exit through the tray or `stillshift.exe --exit`. Alternatively, run once with `--startup off` and then exit.
2. Restore the previous manager's backed-up startup entries, including its StartupApproved value if changed. Restore its settings only if necessary. Do not overwrite the entire Run registry key; other apps may have changed.
3. Launch the previous manager and confirm its profile, interval, monitor assignments and hotkey. If a service was disabled, restore its recorded configuration with the required administrator assistance.
4. Restore generated wallpaper images and crop/slideshow state if overwritten. Check every monitor before deleting Stillshift or its preferences.

Registry exports may contain licence keys and other private values. Never upload them.

## Uninstall Stillshift

Use Windows Settings → Apps → Installed apps → Stillshift → Uninstall, or its installed uninstaller. It closes Stillshift and removes program files, the Start menu shortcut and startup entry. Keeping preferences is the default; silent uninstall always keeps them. Wallpaper images are never removed, and Windows keeps the last applied wallpapers.

For a portable copy, disable startup, exit Stillshift and delete the executable. Optionally remove preferences from `%LOCALAPPDATA%\Stillshift`.
