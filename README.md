# Stillshift

Stillshift is a free, open-source multi-monitor wallpaper manager for Windows 11. It gives each monitor a different local image and changes them on a schedule, as a small alternative to DisplayFusion's wallpaper features.

![Stillshift settings](docs/settings.png)

[![Windows CI](https://github.com/kenneweg/multi-monitor-wallpaper-manager/actions/workflows/ci.yml/badge.svg)](https://github.com/kenneweg/multi-monitor-wallpaper-manager/actions/workflows/ci.yml)

## Install

Download `stillshift-1.0.0-setup.exe` and `SHA256SUMS.txt` from [Releases](https://github.com/kenneweg/multi-monitor-wallpaper-manager/releases). Run the per-user installer, then choose your wallpaper folder. No administrator rights are needed. Start with Windows is enabled by default.

Downloads are unsigned, so Windows SmartScreen may warn. Check the repository URL and compare the download's SHA-256 with `SHA256SUMS.txt` using `Get-FileHash`. A portable `stillshift.exe` is also available. Keep one wallpaper manager active; see [migration and uninstall](docs/migration.md).

## What it does

- Changes wallpapers every 60 minutes by default, with an adjustable interval of 1–10080 minutes.
- Shuffles each folder independently and gives monitors sharing a folder different images.
- Offers Fill, Fit, Stretch and Center, with one global fit setting.
- Provides tray controls, native settings and **Ctrl + Win + R** for the next wallpapers.
- Can pause scheduled changes for fullscreen applications on any monitor. Manual Next still works.
- Responds to folder changes without restarting. Makes no application network requests.

## Benchmarks

| Metric | Stillshift 1.0.0 | DisplayFusion Pro 9.8 |
|---|---:|---:|
| Median private memory | 3.73 MB | ≈203.88 MB |
| Median working set | 19.14 MB | ≈198.22 MB |
| Idle CPU | below measurement resolution | ≈1.2% of one core |
| Main executable | 0.51 MB | ≈13.44 MB |
| Processes | 1 | 4 |

Measured at different times on the same Windows 11 PC with two monitors. DisplayFusion does much more than wallpapers. [Method and exact figures](docs/benchmarks.md).

## Folder rules

Choose a default folder, then optional monitor or resolution overrides in Settings. Precedence is monitor, resolution, default. An unavailable override falls directly back to default. Portrait and landscape resolutions are separate rules. Folders are non-recursive and need enough usable images for every monitor sharing them. [Settings and diagnostics](docs/configuration.md) covers details.

## Limits

Windows x64 only. Windows codecs determine image support; GIF and TIFF use the first frame. Images over 32768 pixels on either axis are rejected. Use local folders without links or cloud placeholders. No online sources, animated wallpapers, spanning, effects or auto-update. Windows applies monitors sequentially, so transitions can visibly differ in time. Physical hotplug and real sleep/wake were not tested.

## Build

With stable Rust, Visual Studio C++ Build Tools and the Windows SDK:

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc
```

[Build checks and architecture](docs/architecture.md).

Stillshift is not affiliated with DisplayFusion.

Licensed under [MIT](LICENSE).
