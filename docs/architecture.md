# Architecture and build

Stillshift uses Rust, Win32 and Microsoft's generated `windows` bindings. Release builds use size optimization, LTO, one codegen unit, aborting panics and a static CRT.

## Resident and events

The resident owns a hidden top-level window, tray icon, single-instance mutex, settings, folder collections and shuffle bags. A message-only window would miss display and Explorer broadcasts. Callbacks record atomic flags for the main loop, including during native modal loops. Tray clicks during a menu or dialog are discarded so it does not reopen.

`MsgWaitForMultipleObjectsEx(INFINITE)` waits on directory notifications, helper processes and messages. One coarse timer schedules wallpapers; debounce timers follow actual events. There is no recurring folder scan or fullscreen check. Watches cover each image folder and directory names in its nearest existing ancestor, catching folder deletion and recovery. Collections are also checked before rotating. At most 60 directory notification handles are used, up to two per folder starting with default; other folders are checked at rotation.

Scheduled fullscreen pause checks `SHQueryUserNotificationState` and visible windows on every monitor. Physical frame coordinates from `DwmGetWindowAttribute` avoid mixed-DPI comparisons. Minimized, cloaked, desktop, taskbar, framed maximized, tool, non-activating and click-through windows are excluded. Borderless windows covering a monitor count as fullscreen. Inspection failure defers the rotation. Manual Next bypasses pause.

Only a deferred rotation installs WinEvent hooks. Foreground, geometry, minimize, hide and destroy events trigger a debounced recheck; geometry hooks follow the foreground process/thread. Hooks are removed after rotation or disabling fullscreen pause. Display changes and wake debounce reassignment and restart the interval. `TaskbarCreated` restores the tray icon after Explorer restarts; later status changes retry if the Shell was unavailable.

## Images and monitors

COM interfaces, WIC decoders and scanline buffers live only for an operation. Interfaces are dropped before COM is uninitialized and unused libraries released. No decoder, bitmap, texture or COM interface remains at idle. Windows renders through `IDesktopWallpaper`.

Monitor paths are enumerated for each operation. `GetMonitorRECT` must return exactly `S_OK`; its raw vtable preserves `S_FALSE` for detached monitors. Only explicit monitor rules persist device paths. Folder filesystem identity merges equivalent paths into one shuffle bag. Resolution rules distinguish orientation.

The platform-independent library parses settings, reconciles metadata, filters extensions and selects images. SplitMix64 seeds a Fisher–Yates shuffle for wallpaper selection, without security guarantees. Images do not repeat within a cycle or duplicate across monitors. Valid, unapplied images from failed plans return to the bag.

All selected images are validated before the first wallpaper write. Windows writes monitors sequentially and can leave a partially applied desktop after failure. If Windows refuses an image while its monitor remains attached, a replacement is tried. After monitor count + 3 refusals, or another failure, the rotation stops and reports the first error. Refused files stay rejected only after a successful rotation; corrupt files stay rejected until metadata changes. Read failures such as sharing violations last only until the next cycle.

## Settings and resources

The settings editor and native folder picker are temporary children of the same executable. There is one process at idle, with one extra for each open helper. The resident waits on their handles and remains responsive. Exit closes both helpers. The app creates no worker threads; Windows may retain COM thread-pool threads.

Bounded, request-tagged messages carry helper results. The resident checks the editor PID/token and initial snapshot, validates changes, updates startup and saves atomically. Only edited values replace current state. A folder or rule change rotates; fit changes update current wallpapers; interval changes re-arm the timer. Cancel does not write.

The editor uses Win32 controls, Segoe UI, Common Controls v6 and per-monitor-v2 DPI. Geometry and fonts scale on `WM_DPICHANGED`; oversized layouts shrink to fit the work area. Controls, fonts and dialogs remain outside the resident. Common Controls loads only in the editor.

The Windows SDK compiles the manifest and icons without a Rust build dependency. The main SVG supplies nine icon sizes; tray SVGs supply 16/20/24/32 pixels. Taskbar theme messages choose light/dark variants and DPI selects the size. Icon handles are released after the Shell copies them. Run `python scripts/build-icons.py` after changing SVGs; it uses the Python standard library.

## Installer and checks

The per-user Inno Setup installer shares the portable Programs path and Run value. A bounded `WM_CLOSE` handshake waits for the mutex to disappear; timeout aborts replacement. Upgrades retain preferences and, without explicit `/TASKS`, the current startup choice. Silent upgrades restart a previously running resident. Uninstall closes the app after confirmation and offers to delete only its settings files.

Build with stable Rust for `x86_64-pc-windows-msvc`, Visual Studio Build Tools with Desktop development with C++, and the Windows SDK:

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked --target x86_64-pc-windows-msvc
cargo build --locked --release --target x86_64-pc-windows-msvc
./scripts/Build-Installer.ps1
```

The executable is `target\x86_64-pc-windows-msvc\release\stillshift.exe`. Installer tooling pins Inno Setup 6.4.3 by version and SHA-256. Windows CI checks formatting, Clippy, tests, the release build, CLI diagnostics, manual-install takeover, running upgrades, startup choices and uninstall. Lifecycle tests require an empty disposable Windows GitHub Actions runner. Platform-independent Rust tests can also be run locally on Linux. Comment checks are covered by the [comment policy](comment-policy.md). Release tags run the checks before packaging executables and checksums.

## API references

- [IDesktopWallpaper](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-idesktopwallpaper)
- [GetMonitorRECT and detached monitors](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getmonitorrect)
- [Directory notifications](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstchangenotificationw)
- [Message waits](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex)
- [Hotkey registration](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey)
