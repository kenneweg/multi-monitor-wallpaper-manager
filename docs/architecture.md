# Architecture

Stillshift uses Rust and Win32 with one dependency, Microsoft's generated `windows` bindings (plus their transitive binding support crates). There is no image library, async runtime, web stack or managed runtime. Release builds use size optimization, LTO, one codegen unit, aborting panics and a static CRT.

The resident process owns a hidden **top-level** window, tray icon, single-instance mutex, configuration, collection and in-memory shuffle bag. A message-only window would miss display and Explorer broadcast messages. The window procedure and event callback only record events as atomic flags, which the main loop drains. Events that arrive while a native menu or dialog runs its own message loop are therefore handled when it closes. No stateful application logic runs inside the window procedure or event callback, avoiding reentrant mutable state during native menus and dialogs.

`MsgWaitForMultipleObjectsEx(INFINITE)` blocks on directory notification handles and UI messages. One coarse Windows timer is armed for the wallpaper interval; additional timers exist only for debounce after real events. There is no recurring folder scan or fullscreen check. Directory notifications watch the image folder's files, and only directory names in its parent, or the nearest existing ancestor when missing. They reconcile metadata without rotating for unrelated parent-folder activity. The collection is also checked before a rotation to catch races or missed events.

Fullscreen pause first checks `SHQueryUserNotificationState` when a scheduled rotation is due or deferred; manual requests skip the check. Notification suitability can accept notifications while an unfocused fullscreen game remains visible; an allocation-free `EnumWindows` pass therefore also checks all visible, non-minimized, uncloaked windows against their monitor's physical bounds. Desktop and taskbar windows, framed maximized windows, and tool, non-activating or click-through windows are excluded. `DwmGetWindowAttribute` supplies physical frame coordinates so mixed DPI does not compare logical and physical rectangles.

Only a deferred fullscreen rotation installs WinEvent hooks. Foreground, minimize, hide and destroy events recheck the pending operation; geometry notifications are scoped to the foreground window's process/thread and retargeted when focus changes. Debounce coalesces bursts. Successful rotation or disabling the option removes the hooks. Normal idle operation has no fullscreen hooks, periodic scans, or fullscreen timer. `WM_DISPLAYCHANGE` and resume broadcasts debounce monitor re-enumeration and restart the interval. `TaskbarCreated` re-adds the tray icon after Explorer restarts. If the shell is not ready at login, the icon is added then or at the next status change.

COM interfaces and WIC decoders have operation-local lifetimes in the resident process. COM is initialized for an operation and uninitialized after interfaces and buffers have been dropped; unused COM libraries are released afterwards. The app keeps no decoder, bitmap, texture or COM interface at idle. Selected images are fully validated using bounded scanline storage before asking `IDesktopWallpaper` to crop and render. The native folder picker uses the same short-lived scope. Stillshift creates no helper processes, application worker threads or temporary plan files; Windows may retain its own COM thread-pool threads.

Monitor identifiers are re-enumerated for each operation. `GetMonitorDevicePathCount` can include detached monitors; an exact `S_OK` from `GetMonitorRECT` filters them. The raw vtable call preserves `S_FALSE`, which the generated convenience wrapper otherwise erases. Device IDs are never persisted. All selected images are validated before the first wallpaper write. Per-monitor writes are sequential; there is no Windows transaction. If Windows refuses an image while its monitor is still attached, that file is rejected and the assignment is retried with another image. Any other API error partway through a batch can leave a partially applied desktop, which the tray status reports; Next retries.

The platform-independent library owns strict settings parsing, extension filtering, metadata reconciliation, quarantine, and shuffle selection. A SplitMix64-seeded Fisher–Yates bag avoids repetition within a cycle and duplicate selections across cycle boundaries. It is for wallpaper randomness, not security. Valid images in a failed plan return to the bag. If fewer usable images exist than monitors, no assignment is made. The application never changes monitor modes, DPI, GPU settings or game configuration.

## Sources and design research

The implementation is original. Existing lightweight wallpaper tools were reviewed for API boundaries; no source was copied.

- [Microsoft IDesktopWallpaper](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-idesktopwallpaper)
- [SetWallpaper: a monitor ID or all monitors, with one image](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-setwallpaper)
- [GetMonitorRECT: S_FALSE for detached monitors](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-idesktopwallpaper-getmonitorrect)
- [FindFirstChangeNotification](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-findfirstchangenotificationw)
- [MsgWaitForMultipleObjectsEx](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex)
- [RegisterHotKey and conflicts](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey)
- [Message-only windows and broadcasts](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-features#message-only-windows)
- [windows-wallpaper, an established Rust Windows wallpaper utility](https://github.com/sindresorhus/windows-wallpaper)
