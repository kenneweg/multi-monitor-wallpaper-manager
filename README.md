# Stillshift 1.0.0 - Multi-Monitor Wallpaper Manager for Windows 11

Stillshift puts a different wallpaper on each monitor and changes them together on a schedule. A lightweight, open-source random wallpaper changer for local images, it replaces DisplayFusion's wallpaper features with a small native Rust application. It is independent of, and not affiliated with, DisplayFusion.

- Native settings window and quick tray menu; no web UI, runtime, service, telemetry, or application network requests.
- Default folder with optional monitor and resolution overrides; independent shuffles for each folder.
- Original app icon and a matching tray icon that follows the taskbar theme and DPI.
- Per-user installer, Start menu entry and optional launch at sign-in; portable executable also available.
- Random slideshow every 60 minutes by default, with a shuffle bag and distinct images per monitor.
- Choose Fill, Fit, Stretch or Center; Windows handles monitor geometry and rendering.
- **Ctrl + Win + R** changes all wallpapers. A registration conflict produces a tray notification.
- Folder changes, monitor changes, wake, and Explorer restarts are handled by Windows events.
- Optional fullscreen pause and launch at login. No fullscreen or folder polling.
- Single Windows x64 executable; no administrator privileges needed.

## Benchmarks

Stillshift 1.0.0 was sampled for 20 minutes after a rotation and opening/closing Settings and the native folder picker, following a 60-second settle. Private memory ranged from **3.73–3.85 MB**, below the 5,000,000-byte target in this capture. The downloadable GitHub build is about 509 KB. Memory and CPU were measured on a 505,344-byte local build of the same source.

| Metric | Stillshift 1.0.0 | DisplayFusion | Difference |
|---|---:|---:|---|
| Idle private memory (median) | 3.73 MB | ≈203.88 MB | 54.7× lower |
| Idle working set (median) | 19.14 MB | ≈198.22 MB | 10.4× lower |
| Idle CPU | below measurement resolution (no CPU time recorded in 20 minutes) | ≈1.2% of one core | too low to quantify |
| Executable size | 0.51 MB | ≈13.44 MB (main executable) | 26.4× smaller |
| Processes running | 1 | 4 | 3 fewer |

Windows 11 x64, 2026-12-22 UTC, two monitors, the same local collection and an hourly schedule. Ordinary desktop use was permitted and activity was uncontrolled. No build or test ran during Stillshift's capture; DisplayFusion's baseline was measured earlier, at a different time, and included ordinary desktop and development activity. DisplayFusion Pro 9.8 does much more than wallpapers. Its figures combine four original processes; Stillshift's app-only figures exclude the retained DisplayFusion service. See [exact counters, method and limitations](docs/benchmarks.md).

## Install

Download `stillshift-1.0.0-setup.exe` and `SHA256SUMS.txt` from [Releases](https://github.com/kenneweg/multi-monitor-wallpaper-manager/releases). Run the installer for your account; it needs no administrator rights. It installs in `%LOCALAPPDATA%\Programs\Stillshift`, adds a Start menu shortcut and an entry in Windows Settings → Apps, and offers **Start with Windows**, enabled by default. Launch Stillshift at the end and choose your default wallpaper folder.

Both downloads are **unsigned**. Windows SmartScreen may warn because the application has no signing certificate or established reputation. Check that the download came from this repository and compare its SHA-256 with `SHA256SUMS.txt`, for example `Get-FileHash .\stillshift-1.0.0-setup.exe -Algorithm SHA256`.

For a portable install, download `stillshift.exe`, verify its checksum, put it in a permanent local folder and run it. Enable **Start with Windows** in Settings if desired. The app remains one executable. The installer can take over an existing manual install in the same Programs location: it closes the running app, retains settings and uses the same startup entry. Later installer upgrades close the old process before replacing files and keep your current startup choice. Interactive setup offers to launch again; silent upgrades restart a previously running copy.

Windows may initially put the tray icon in the hidden-icons area. Open **Settings...** from the tray, the Start menu or by launching Stillshift again. Quick tray actions for Next, folder choice, interval, pause, fullscreen pause and startup remain available. Keep only one wallpaper manager active; see [migration and rollback](docs/migration.md).

## Settings and folder rules

Choose the default folder, interval (1–10080 minutes), global picture fit, fullscreen pause and startup in the native settings window. A default folder is required. A new or changed folder must exist, otherwise nothing is saved; an unchanged one may be temporarily absent. **Apply** saves immediately; **OK** applies and closes; **Cancel** discards changes since the last Apply. Wallpapers change only when the default folder or a rule changed, or when turning off fullscreen pause releases a waiting rotation; a new picture fit applies to the current wallpapers. The shortcut status shows whether Ctrl+Win+R registered successfully. Settings and folder pickers run in a temporary child of the same executable, leaving one process at idle.

![Stillshift settings with neutral sample folders](docs/settings.png)

To add an override, choose **Monitor** or **Resolution**, select a monitor or enter a resolution such as `3840x2160`, browse for its folder, and choose **Add / update rule**. Then choose Apply or OK, which also add a rule you filled in but did not add yet; an incomplete rule stops the save with a message. Changing the rule type clears the target and folder. Select an existing rule to change or remove it. Monitor labels show the display name and current resolution; disconnected monitor rules remain available for editing and removal.

For each monitor, Stillshift tries its monitor rule first, then its resolution rule, then the default folder. A missing or unusable override falls directly back to the default folder, and the tray status reports the fallback. Portrait `1440x2560` and landscape `2560x1440` are different rules. Folders are non-recursive. Each distinct folder has its own shuffle; monitors using the same folder always get different images. A shared folder needs enough usable images for all monitors using it; otherwise the rotation reports a problem and leaves unapplied monitors alone.

Picture fit is global across monitors, as provided by Windows. Folder changes take effect without restarting Stillshift. Additions, removals and folder recovery are detected through directory events, without polling.

## Uninstall

Use **Windows Settings → Apps → Installed apps → Stillshift → Uninstall**, or the uninstaller in its installation folder. Uninstall closes Stillshift and removes its files, Start menu shortcut and startup entry. It asks whether to remove preferences; keeping them is the default. Wallpaper images are never removed. Silent uninstall retains preferences. Windows keeps the last applied wallpapers.

For a portable copy, exit Stillshift, disable its startup entry, then delete the executable. Preferences can optionally be removed from `%LOCALAPPDATA%\Stillshift`.

## Behavior and limits

Live checks at 100%, 175% and 200% DPI, the light taskbar theme, physical monitor hotplug and real sleep/wake were not performed.

The folder is non-recursive. JPEG (`.jpg`, `.jpeg`, `.jpe`, `.jfif`), PNG, BMP, GIF (first frame), TIFF (first frame), WebP, HEIC/HEIF and AVIF are candidates; Windows WIC must decode the image and Windows Shell must accept it. WebP, HEIC and AVIF depend on codecs installed in Windows; files without a working codec are skipped. Animated wallpapers, internet downloads, and network folders are outside the scope. For predictable offline behavior, use a local drive without junctions, symbolic links, or cloud placeholders. Images larger than 32768 pixels on either axis are rejected.

A corrupt or vanished image, or one Windows refuses to apply, is skipped and another image is used. An image that is only temporarily unreadable, such as one locked by another program, is eligible again in the next shuffle cycle. A rotation stops after Windows refuses three more images than there are monitors. If a rotation fails, the tray status shows the error, including the Windows error for a refused image, and the images refused during it remain eligible. Rejected files become eligible again when their size or modification time changes. Additions join the shuffle; removals leave it. A missing folder preserves the desktop and is watched through its nearest existing parent. Notifications update the collection; the next scheduled change uses it. Monitor changes and wake trigger a debounced reassignment. Pausing defers changes; resume applies a pending reassignment.

All attached monitors receive one rotation request. Windows exposes sequential per-monitor calls, **not an atomic multi-monitor transition**. There can be visible skew. See [benchmarks](docs/benchmarks.md) for measurements and limitations. Mixed resolutions, rotations, DPI and arrangements are delegated to the Shell rather than recreated in custom rendering code.

Fullscreen pause checks Windows notification state and visible fullscreen windows on **every monitor**, including an unfocused game. Inspection happens only when a scheduled rotation is due or already deferred. A deferred rotation resumes after foreground, geometry, hide, minimize or close events; there is no periodic fullscreen scan. Borderless windows covering a monitor count as fullscreen applications; ordinary maximized windows and tool, non-activating or click-through overlays do not. This is a conservative heuristic, rather than a game-specific detector. Manual Next and the hotkey act immediately, even while the schedule is paused or a fullscreen application is visible.

Not included: online image sources, spanning one picture across monitors, image effects, profiles, triggers, auto-update, code signing, or winget submission.

## Build and test

Install stable Rust for `x86_64-pc-windows-msvc` and Visual Studio Build Tools with Desktop development with C++ and the Windows SDK. In PowerShell:

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

The executable is `target\x86_64-pc-windows-msvc\release\stillshift.exe`. The MSVC CRT is linked statically. Platform-independent tests also run on Linux. CI checks formatting, lint, behavior tests and optimized Windows builds. The installer build uses [Inno Setup 6.4.3](https://github.com/jrsoftware/issrc/releases/tag/is-6_4_3), pinned by version and SHA-256. Run `./scripts/Build-Installer.ps1` to compile it. CI additionally exercises silent manual-install takeover, running upgrades, startup, Start menu/Apps integration and uninstall on a clean Windows runner. These lifecycle tests refuse to run outside GitHub Actions. A maintainer pushing a `v*` tag triggers the tested installer, portable executable and SHA-256 checksum workflow.

See [configuration and diagnostics](docs/configuration.md), [architecture](docs/architecture.md), [measured benchmarks](docs/benchmarks.md), and [migration](docs/migration.md). Licensed under [MIT](LICENSE).
