# Stillshift - Multi-Monitor Wallpaper Manager for Windows 11

Stillshift puts a different wallpaper on each monitor and changes them together on a schedule. A lightweight, open-source random wallpaper changer for local images, it replaces DisplayFusion's wallpaper features with a small native Rust application. It is independent of, and not affiliated with, DisplayFusion.

- Native system tray menu; no web UI, runtime, service, telemetry, or application network requests.
- Random slideshow every 60 minutes by default, with a shuffle bag and distinct images per monitor.
- Windows handles aspect-preserving crop to fill, monitor geometry, and rendering.
- **Ctrl + Win + R** changes all wallpapers. A registration conflict produces a tray notification.
- Folder changes, monitor changes, wake, and Explorer restarts are handled by Windows events.
- Optional fullscreen pause and launch at login. No fullscreen or folder polling.
- Single Windows x64 executable; no administrator privileges needed.

## Benchmarks

| Metric | Stillshift | DisplayFusion | Difference |
|---|---:|---:|---|
| Idle private memory (median) | 3.90 MB | ≈203.88 MB | 52.2× lower |
| Idle working set (median) | 21.18 MB | ≈198.22 MB | 9.4× lower |
| Idle CPU | 0.0026% of one core | ≈1.2% of one core | ≈1.20 percentage points lower |
| Executable size | 0.389 MB | ≈13.44 MB (main executable) | 34.5× smaller |
| Processes running | 1 (+ 1 retained DF service) | 4 | 2 fewer total |

Measured on Windows 11 Pro x64 on 2026-12-22 UTC with the same folder, two monitors and an hourly schedule: Stillshift for 20 minutes after picker use and rotation, DisplayFusion Pro 9.8 for 21.1 minutes at a different time.
DisplayFusion does much more than wallpapers, and its memory and CPU figures combine all four processes; Stillshift's figures exclude the retained DisplayFusion service (37.31 MB private).
Desktop activity was uncontrolled; see [method, exact figures and sampler scripts](docs/benchmarks.md), including the retained-service cost and the missed 100× memory target.

## Install

Download `stillshift.exe` and `SHA256SUMS.txt` from [Releases](https://github.com/kenneweg/multi-monitor-wallpaper-manager/releases) when a version is available. Verify with `Get-FileHash .\stillshift.exe -Algorithm SHA256`. The binary is unsigned; Windows may display SmartScreen reputation warnings.

Put the executable in a permanent local folder and launch it. Choose a wallpaper folder in the native folder picker. Use the tray icon to choose an interval, pause, advance, enable fullscreen pause, enable startup, or exit. Windows may initially place the icon in the tray overflow area.

At least one usable image per attached monitor is needed. If the folder has fewer, Stillshift leaves the existing desktop alone and explains the problem in its tray status. Keep only one wallpaper manager active. See [safe migration and rollback](docs/migration.md).

## Behavior and limits

The folder is non-recursive. JPEG (`.jpg`, `.jpeg`, `.jpe`, `.jfif`), PNG, BMP, GIF (first frame), TIFF (first frame), WebP, HEIC/HEIF and AVIF are candidates; Windows WIC must decode the image and Windows Shell must accept it. WebP, HEIC and AVIF depend on codecs installed in Windows; files without a working codec are skipped. Animated wallpapers, internet downloads, and network folders are outside the scope. For predictable offline behavior, use a local drive without junctions, symbolic links, or cloud placeholders. Images larger than 32768 pixels on either axis are rejected.

A corrupt or vanished image, or one Windows refuses to apply, is skipped and another image is used. An image that is only temporarily unreadable, such as one locked by another program, is eligible again in the next shuffle cycle. A rotation stops after Windows refuses three more images than there are monitors. If a rotation fails, the tray status shows the error and the images refused during it remain eligible. Rejected files become eligible again when their size or modification time changes. Additions join the shuffle; removals leave it. A missing folder preserves the desktop and is watched through its nearest existing parent. Notifications update the collection; the next scheduled change uses it. Monitor changes and wake trigger a debounced reassignment. Pausing defers changes; resume applies a pending reassignment.

All attached monitors receive one rotation request. Windows exposes sequential per-monitor calls, **not an atomic multi-monitor transition**. There can be visible skew. See [benchmarks](docs/benchmarks.md) for measurements and limitations. Mixed resolutions, rotations, DPI and arrangements are delegated to the Shell rather than recreated in custom rendering code.

Fullscreen pause checks Windows notification state and visible fullscreen windows on **every monitor**, including an unfocused game. Inspection happens only when a scheduled rotation is due or already deferred. A deferred rotation resumes after foreground, geometry, hide, minimize or close events; there is no periodic fullscreen scan. Borderless windows covering a monitor count as fullscreen applications; ordinary maximized windows and tool, non-activating or click-through overlays do not. This is a conservative heuristic, rather than a game-specific detector. Manual Next and the hotkey act immediately, even while the schedule is paused or a fullscreen application is visible.

## Build and test

Install stable Rust for `x86_64-pc-windows-msvc` and Visual Studio Build Tools with Desktop development with C++ and the Windows SDK. In PowerShell:

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
```

The executable is `target\x86_64-pc-windows-msvc\release\stillshift.exe`. The MSVC CRT is linked statically. Platform-independent tests also run on Linux. CI checks formatting, lint, behavior tests and optimized Windows builds. A maintainer pushing a `v*` tag triggers the tested Windows x64 release and SHA-256 checksum workflow.

See [configuration and diagnostics](docs/configuration.md), [architecture](docs/architecture.md), [measured benchmarks](docs/benchmarks.md), and [migration](docs/migration.md). Licensed under [MIT](LICENSE).
