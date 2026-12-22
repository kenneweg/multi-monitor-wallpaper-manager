//! Win32 boundary. All UI and handles belong to the message-loop thread.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{
    ffi::{OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::Mutex,
    sync::atomic::{AtomicU32, Ordering},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use stillshift::{Bounds, Collection, Config, covers_monitor, scan};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*, Imaging::*},
        Storage::FileSystem::*,
        System::{
            Com::*, DataExchange::COPYDATASTRUCT, LibraryLoader::*, ProcessStatus::*, Registry::*,
            Threading::*,
        },
        UI::{
            Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HRESULT, Interface, PCWSTR, PWSTR, w},
};

const CLASS: PCWSTR = w!("Stillshift.EventWindow.v1");
const TRAY: u32 = WM_APP + 1;
static TASKBAR_MESSAGE: AtomicU32 = AtomicU32::new(0);
const NEXT: u32 = WM_APP + 2;
const PICKER_DATA: usize = 0x53535031;
const MAX_PICKER_REPLY: usize = 131072;
static PICKER_REPLY: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// Window procedure and hook callbacks only record events here. Nested modal loops
/// dispatch to the same procedure, so the main loop still sees them afterwards.
static EVENTS: AtomicU32 = AtomicU32::new(0);
const NEXT_EVENT: u32 = 1;
const DISPLAY_EVENT: u32 = 1 << 1;
const TASKBAR_EVENT: u32 = 1 << 2;
const ROTATE_EVENT: u32 = 1 << 3;
const RECONCILE_EVENT: u32 = 1 << 4;
const WINDOW_EVENT: u32 = 1 << 5;
const FULLSCREEN_EVENT: u32 = 1 << 6;
const TRAY_EVENT: u32 = 1 << 7;
const ROTATE_TIMER: usize = 1;
const RECONCILE_TIMER: usize = 2;
const FULLSCREEN_TIMER: usize = 3;
fn record(event: u32) {
    EVENTS.fetch_or(event, Ordering::Relaxed);
}
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn local_folder(path: &Path) -> Result<(), String> {
    let s = path.as_os_str().encode_wide().collect::<Vec<_>>();
    if s.len() < 3
        || s[1] != b':' as u16
        || !matches!(s[2], 47 | 92)
        || !matches!(s[0], 65..=90 | 97..=122)
    {
        return Err(
            "Choose an absolute local drive folder; network folders are not supported".into(),
        );
    }
    let root = [s[0], b':' as u16, b'\\' as u16, 0];
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } == 4
    /* DRIVE_REMOTE */
    {
        return Err("Network drives are not supported".into());
    }
    // Reject reparse points so a local-looking path cannot silently access a network target.
    for ancestor in path.ancestors() {
        if let Ok(meta) = std::fs::symlink_metadata(ancestor) {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err("Use a local folder without junctions or symbolic links".into());
            }
        }
    }
    Ok(())
}
fn settings_path() -> Result<PathBuf, String> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?)
            .join("Stillshift")
            .join("settings.conf"),
    )
}
fn save(config: &Config) -> Result<(), String> {
    let path = settings_path()?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(err)?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, config.encode()?).map_err(err)?;
    unsafe {
        MoveFileExW(
            PCWSTR(wide(&temp).as_ptr()),
            PCWSTR(wide(&path).as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(err)
    }
}
fn load() -> Result<Config, String> {
    match std::fs::read_to_string(settings_path()?) {
        Ok(text) => Config::parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(err(e)),
    }
}
fn notify(text: &str) {
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(wide(text).as_ptr()),
            w!("Stillshift"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
    // Tray clicks made while the box was open must not open the menu afterwards.
    EVENTS.fetch_and(!TRAY_EVENT, Ordering::Relaxed);
}
pub fn fatal(text: &str) {
    // Explicit report mode must stay non-interactive, including startup errors.
    let mut args = std::env::args_os();
    while let Some(arg) = args.next() {
        if arg == "--picker-child" {
            return; // The resident reports helper failures; never leave an orphan error dialog.
        }
        if arg == "--report" {
            if let Some(path) = args.next() {
                let _ = std::fs::write(path, format!("error={text}\n"));
                return;
            }
        }
    }
    notify(text);
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Change(HANDLE);
impl Drop for Change {
    fn drop(&mut self) {
        unsafe {
            let _ = FindCloseChangeNotification(self.0);
        }
    }
}
struct Watch {
    handles: Vec<Change>,
}
impl Watch {
    fn new(folder: &Path) -> Self {
        let mut paths = Vec::new();
        // Watch the nearest existing ancestor too: deleting/renaming the folder itself
        // does not signal a notification on its own contents.
        if folder.is_dir() {
            paths.push((
                folder,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE,
            ));
        }
        if let Some(parent) = folder.ancestors().skip(1).find(|p| p.is_dir()) {
            paths.push((parent, FILE_NOTIFY_CHANGE_DIR_NAME));
        }
        let handles = paths
            .into_iter()
            .filter_map(|(path, filter)| unsafe {
                FindFirstChangeNotificationW(PCWSTR(wide(path).as_ptr()), false, filter)
                    .ok()
                    .map(Change)
            })
            .collect();
        Self { handles }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_COPYDATA if lp.0 != 0 => {
            let data = &*(lp.0 as *const COPYDATASTRUCT);
            if data.dwData == PICKER_DATA
                && data.cbData as usize <= MAX_PICKER_REPLY
                && data.cbData >= 9
                && !data.lpData.is_null()
            {
                // WM_COPYDATA memory belongs to the sender and expires on return.
                let bytes =
                    std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize);
                if let Ok(mut reply) = PICKER_REPLY.lock() {
                    *reply = Some(bytes.to_vec());
                    return LRESULT(1);
                }
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            record(DISPLAY_EVENT);
            LRESULT(0)
        }
        WM_POWERBROADCAST if wp.0 == 18 || wp.0 == 7 => {
            record(DISPLAY_EVENT);
            LRESULT(1)
        }
        WM_HOTKEY | NEXT => {
            record(NEXT_EVENT);
            LRESULT(0)
        }
        // The shell may send this instead of posting it, so it cannot rely on the message loop.
        TRAY => {
            if matches!(lp.0 as u32, WM_RBUTTONUP | WM_CONTEXTMENU | WM_LBUTTONUP) {
                record(TRAY_EVENT);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wp.0 {
                ROTATE_TIMER => record(ROTATE_EVENT),
                RECONCILE_TIMER => {
                    let _ = KillTimer(Some(hwnd), RECONCILE_TIMER);
                    record(RECONCILE_EVENT);
                }
                FULLSCREEN_TIMER => {
                    let _ = KillTimer(Some(hwnd), FULLSCREEN_TIMER);
                    record(FULLSCREEN_EVENT);
                }
                _ => (),
            }
            LRESULT(0)
        }
        m if m != 0 && m == TASKBAR_MESSAGE.load(Ordering::Relaxed) => {
            record(TASKBAR_EVENT);
            LRESULT(0)
        }
        WM_CLOSE => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wp, lp),
    }
}
unsafe extern "system" fn winevent(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object == 0 && (event != EVENT_OBJECT_LOCATIONCHANGE || hwnd == GetForegroundWindow()) {
        record(WINDOW_EVENT);
    }
}
#[derive(Default)]
struct Hooks {
    foreground: Option<HWINEVENTHOOK>,
    location: Option<HWINEVENTHOOK>,
    lifecycle: Vec<HWINEVENTHOOK>,
    thread: u32,
}
impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            for h in [self.foreground, self.location]
                .into_iter()
                .flatten()
                .chain(self.lifecycle.iter().copied())
            {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}
impl Hooks {
    fn retarget(&mut self) -> Result<(), String> {
        unsafe {
            if self.foreground.is_none() {
                return Ok(());
            }
            let mut process = 0;
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut process));
            if thread == self.thread {
                return Ok(());
            }
            if let Some(old) = self.location.take() {
                let _ = UnhookWinEvent(old);
            }
            self.thread = 0;
            if thread != 0 {
                let h = SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    None,
                    Some(winevent),
                    process,
                    thread,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if h.is_invalid() {
                    return Err("Cannot subscribe to foreground window geometry".into());
                }
                self.location = Some(h);
            }
            self.thread = thread;
            Ok(())
        }
    }
}
fn hooks(enabled: bool) -> Result<Hooks, String> {
    let mut result = Hooks::default();
    if enabled {
        unsafe {
            let h = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(winevent),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if h.is_invalid() {
                return Err("Cannot subscribe to foreground events".into());
            }
            result.foreground = Some(h);
            for event in [
                EVENT_SYSTEM_MINIMIZESTART,
                EVENT_SYSTEM_MINIMIZEEND,
                EVENT_OBJECT_HIDE,
                EVENT_OBJECT_DESTROY,
            ] {
                let hook = SetWinEventHook(
                    event,
                    event,
                    None,
                    Some(winevent),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_invalid() {
                    return Err("Cannot subscribe to fullscreen lifecycle events".into());
                }
                result.lifecycle.push(hook);
            }
            result.retarget()?;
        }
    }
    Ok(result)
}
fn bounds(r: RECT) -> Bounds {
    Bounds {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}
/// Classify a visible top-level window from its attributes alone.
fn is_fullscreen(
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    cloaked: bool,
    class: &[u16],
    window: Bounds,
    monitor: Bounds,
) -> bool {
    let ordinary_maximized =
        style.contains(WS_MAXIMIZE) && (style & (WS_CAPTION | WS_THICKFRAME)).0 != 0;
    let overlay = (ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)).0 != 0;
    let shell = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ]
    .iter()
    .any(|name| name.encode_utf16().eq(class.iter().copied()));
    !cloaked
        && !style.contains(WS_MINIMIZE)
        && !ordinary_maximized
        && !overlay
        && !shell
        && covers_monitor(window, monitor)
}
unsafe extern "system" fn fullscreen_window(hwnd: HWND, parameter: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        size_of::<u32>() as u32,
    );
    let mut class = [0u16; 128];
    let length = GetClassNameW(hwnd, &mut class).max(0) as usize;
    let mut rectangle = RECT::default();
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        (&mut rectangle as *mut RECT).cast(),
        size_of::<RECT>() as u32,
    )
    .is_err()
        && GetWindowRect(hwnd, &mut rectangle).is_err()
    {
        return BOOL(1);
    }
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(
        MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
        &mut monitor,
    )
    .as_bool()
        && is_fullscreen(
            WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32),
            WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32),
            cloaked != 0,
            &class[..length],
            bounds(rectangle),
            bounds(monitor.rcMonitor),
        )
    {
        // EnumWindows is synchronous; parameter points to the caller's live bool.
        *(parameter.0 as *mut bool) = true;
        return BOOL(0);
    }
    BOOL(1)
}
fn fullscreen() -> bool {
    unsafe {
        if SHQueryUserNotificationState().is_ok_and(|state| {
            state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE
        }) {
            return true;
        }
        // Notification suitability alone can accept notifications while an unfocused
        // fullscreen game remains visible on a different monitor.
        let mut found = false;
        let result = EnumWindows(
            Some(fullscreen_window),
            LPARAM((&mut found as *mut bool) as isize),
        );
        found || result.is_err() // A failed inspection conservatively defers a rotation.
    }
}

fn startup(enable: bool) -> Result<(), String> {
    // Resolve and allocate the startup value before opening a registry handle.
    let value = if enable {
        Some(wide(format!(
            "\"{}\"",
            std::env::current_exe().map_err(err)?.display()
        )))
    } else {
        None
    };
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(err)?;
        let result = if let Some(value) = value {
            let bytes = std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), value.len() * 2);
            RegSetValueExW(key, w!("Stillshift"), None, REG_SZ, Some(bytes))
                .ok()
                .map_err(err)
        } else {
            let code = RegDeleteValueW(key, w!("Stillshift"));
            if code == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                code.ok().map_err(err)
            }
        };
        let _ = RegCloseKey(key);
        result
    }
}
fn startup_enabled() -> bool {
    unsafe {
        let mut size = 0;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            w!("Stillshift"),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
        .is_ok()
    }
}
fn tray(
    hwnd: HWND,
    operation: NOTIFY_ICON_MESSAGE,
    status: &str,
    warning: &str,
) -> Result<(), String> {
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(None, IDI_APPLICATION).map_err(err)?,
            ..Default::default()
        };
        for (to, from) in data.szTip.iter_mut().take(127).zip(status.encode_utf16()) {
            *to = from;
        }
        if !warning.is_empty() {
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_WARNING;
            for (to, from) in data.szInfo.iter_mut().take(255).zip(warning.encode_utf16()) {
                *to = from;
            }
        }
        Shell_NotifyIconW(operation, &data).ok().map_err(err)
    }
}
fn menu(hwnd: HWND, config: &Config, status: &str) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        let entries = [
            (0, status.to_string()),
            (1, "Next wallpapers  (Ctrl+Win+R)".into()),
            (2, "Choose local folder...".into()),
            (3, "Pause rotation".into()),
            (4, "Pause for fullscreen apps".into()),
            (5, "Launch at login".into()),
            (15, "Every 15 minutes".into()),
            (30, "Every 30 minutes".into()),
            (60, "Every 60 minutes".into()),
            (120, "Every 120 minutes".into()),
            (6, "Exit".into()),
        ];
        for (id, label) in entries {
            let checked = (id == 3 && config.paused)
                || (id == 4 && config.fullscreen_pause)
                || (id == 5 && startup_enabled())
                || (id >= 15 && id == config.minutes);
            let flags = MF_STRING
                | if checked { MF_CHECKED } else { MF_UNCHECKED }
                | if id == 0 { MF_GRAYED } else { MF_ENABLED };
            let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(wide(label).as_ptr()));
        }
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            Some(0),
            hwnd,
            None,
        )
        .0 as u32;
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        id
    }
}

/// COM interfaces and temporary decoder buffers are scoped to an operation.
struct Com;
impl Com {
    unsafe fn new() -> Result<Self, String> {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(err)?;
        Ok(Self)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            CoFreeUnusedLibrariesEx(0, None);
            CoUninitialize();
        }
    }
}
struct ComString(PWSTR);
impl Drop for ComString {
    fn drop(&mut self) {
        unsafe {
            CoTaskMemFree(Some(self.0.0.cast()));
        }
    }
}
impl ComString {
    unsafe fn path(&self) -> PathBuf {
        OsString::from_wide(self.0.as_wide()).into()
    }
    fn id(&self) -> PCWSTR {
        PCWSTR(self.0.0)
    }
}
unsafe fn desktop() -> Result<IDesktopWallpaper, String> {
    CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).map_err(err)
}
unsafe fn attached_rect(wall: &IDesktopWallpaper, id: PCWSTR) -> Option<RECT> {
    // The generated wrapper accepts S_FALSE; use the vtable to retain its meaning.
    let mut rect = RECT::default();
    let hr = (Interface::vtable(wall).GetMonitorRECT)(Interface::as_raw(wall), id, &mut rect);
    (hr == S_OK && rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}
unsafe fn monitors(wall: &IDesktopWallpaper) -> Result<Vec<(ComString, RECT)>, String> {
    let mut result = Vec::new();
    for i in 0..wall.GetMonitorDevicePathCount().map_err(err)? {
        let id = ComString(wall.GetMonitorDevicePathAt(i).map_err(err)?);
        if let Some(rect) = attached_rect(wall, id.id()) {
            result.push((id, rect));
        }
    }
    Ok(result)
}
unsafe fn valid_image(factory: &IWICImagingFactory, path: &Path) -> Result<(), HRESULT> {
    local_folder(path).map_err(|_| E_FAIL)?;
    use std::os::windows::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).map_err(|e| {
        e.raw_os_error()
            .map_or(E_FAIL, |code| HRESULT::from_win32(code as u32))
    })?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(E_FAIL);
    }
    let decoder = factory
        .CreateDecoderFromFilename(
            PCWSTR(wide(path).as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )
        .map_err(|e| e.code())?;
    let frame = decoder.GetFrame(0).map_err(|e| e.code())?;
    let mut width = 0;
    let mut height = 0;
    frame
        .GetSize(&mut width, &mut height)
        .map_err(|e| e.code())?;
    if width == 0 || height == 0 || width > 32768 || height > 32768 {
        return Err(E_FAIL);
    }
    let converter = factory.CreateFormatConverter().map_err(|e| e.code())?;
    converter
        .Initialize(
            &frame,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .map_err(|e| e.code())?;
    let stride = width * 4;
    let mut row = vec![0u8; stride as usize];
    for y in 0..height {
        let rect = WICRect {
            X: 0,
            Y: y as i32,
            Width: width as i32,
            Height: 1,
        };
        converter
            .CopyPixels(&rect, stride, &mut row)
            .map_err(|e| e.code())?;
    }
    Ok(())
}
unsafe fn process_cpu_ticks() -> Result<u64, String> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    GetProcessTimes(
        GetCurrentProcess(),
        &mut created,
        &mut exited,
        &mut kernel,
        &mut user,
    )
    .map_err(err)?;
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    Ok(ticks(kernel) + ticks(user))
}
type PickerResult = Result<Option<PathBuf>, String>;

fn encode_picker_reply(token: u64, result: PickerResult) -> Vec<u8> {
    let (status, text): (u8, Vec<u16>) = match result {
        Ok(None) => (0, Vec::new()),
        Ok(Some(path)) => (1, path.as_os_str().encode_wide().collect()),
        Err(error) => (2, error.encode_utf16().collect()),
    };
    let mut data = token.to_le_bytes().to_vec();
    data.push(status);
    data.extend(text.into_iter().flat_map(u16::to_le_bytes));
    data
}

fn decode_picker_reply(data: &[u8], token: u64) -> Result<PickerResult, String> {
    if data.len() < 9
        || data.len() > MAX_PICKER_REPLY
        || (data.len() - 9) % 2 != 0
        || data[..8] != token.to_le_bytes()
    {
        return Err("Invalid folder picker response".into());
    }
    let text: Vec<u16> = data[9..]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    match data[8] {
        0 if text.is_empty() => Ok(Ok(None)),
        1 if !text.is_empty() && !text.contains(&0) => {
            Ok(Ok(Some(OsString::from_wide(&text).into())))
        }
        2 => Ok(Err(String::from_utf16(&text).map_err(err)?)),
        _ => Err("Invalid folder picker response".into()),
    }
}

struct Picker {
    child: Child,
    token: u64,
}
impl Picker {
    fn start(owner: HWND) -> Result<Self, String> {
        *PICKER_REPLY.lock().map_err(err)? = None;
        let token = seed();
        let child = Command::new(std::env::current_exe().map_err(err)?)
            .arg("--picker-child")
            .arg((owner.0 as usize).to_string())
            .arg(token.to_string())
            .spawn()
            .map_err(err)?;
        // The tray click grants foreground permission; pass it only to our helper.
        unsafe {
            let _ = AllowSetForegroundWindow(child.id());
        }
        Ok(Self { child, token })
    }
    fn handle(&self) -> HANDLE {
        HANDLE(self.child.as_raw_handle())
    }
}
impl Drop for Picker {
    fn drop(&mut self) {
        // Resident exit must not leave a detached picker or a zombie process.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

unsafe fn picker_child(owner: HWND, token: u64) -> Result<(), String> {
    // No owner window: a modal child must not disable the resident's message window.
    let data = encode_picker_reply(token, choose_folder(None));
    if data.len() > MAX_PICKER_REPLY {
        return Err("Folder picker response too large".into());
    }
    let packet = COPYDATASTRUCT {
        dwData: PICKER_DATA,
        cbData: data.len() as u32,
        lpData: data.as_ptr().cast_mut().cast(),
    };
    let mut accepted = 0;
    if SendMessageTimeoutW(
        owner,
        WM_COPYDATA,
        WPARAM(0),
        LPARAM((&packet as *const COPYDATASTRUCT) as isize),
        SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
        5000,
        Some(&mut accepted),
    )
    .0 == 0
        || accepted == 0
    {
        return Err("Folder picker owner is unavailable".into());
    }
    Ok(())
}

unsafe fn choose_folder(owner: Option<HWND>) -> Result<Option<PathBuf>, String> {
    let _com = Com::new()?;
    let dialog: IFileOpenDialog =
        CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(err)?;
    dialog
        .SetOptions(
            FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_DONTADDTORECENT,
        )
        .map_err(err)?;
    dialog
        .SetTitle(w!("Stillshift — choose a local wallpaper folder"))
        .map_err(err)?;
    match dialog.Show(owner) {
        Ok(()) => (),
        Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
        Err(e) => return Err(err(e)),
    }
    let chosen = ComString(
        dialog
            .GetResult()
            .map_err(err)?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(err)?,
    );
    let path = chosen.path();
    local_folder(&path)?;
    Ok(Some(path))
}
unsafe fn monitor_count() -> Result<usize, String> {
    let _com = Com::new()?;
    Ok(monitors(&desktop()?)?.len())
}
unsafe fn inspect_desktop() -> Result<String, String> {
    let _com = Com::new()?;
    let wall = desktop()?;
    let mut output = format!(
        "position={}\nstatus={}\n",
        wall.GetPosition().map_err(err)?.0,
        wall.GetStatus().map_err(err)?.0
    );
    let mut options = DESKTOP_SLIDESHOW_OPTIONS::default();
    let mut tick = 0;
    wall.GetSlideshowOptions(&mut options, &mut tick)
        .map_err(err)?;
    output.push_str(&format!(
        "slideshow_options={}\nslideshow_ms={tick}\n",
        options.0
    ));
    for (i, (id, rect)) in monitors(&wall)?.iter().enumerate() {
        let path = ComString(wall.GetWallpaper(id.id()).map_err(err)?);
        output.push_str(&format!(
            "monitor={i}\nrect={},{},{},{}\nwallpaper={}\n",
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            path.path().display()
        ));
    }
    Ok(output)
}
struct Unusable {
    path: PathBuf,
    /// A Win32 failure such as a sharing violation, not a verdict on the image data.
    transient: bool,
}
unsafe fn unusable(paths: &[PathBuf]) -> Result<Vec<Unusable>, String> {
    let _com = Com::new()?;
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(err)?;
    Ok(paths
        .iter()
        .filter_map(|path| {
            let code = valid_image(&factory, path).err()?;
            Some(Unusable {
                path: path.clone(),
                transient: code == HRESULT::from_win32(code.0 as u32 & 0xffff),
            })
        })
        .collect())
}
/// Assign one image per monitor, replacing unusable and refused images in place.
/// `set` returns the Windows error when it refuses an image, or fails the rotation.
/// Refused images stay rejected only if the rotation succeeds.
fn assign_wallpapers(
    collection: &mut Collection,
    count: usize,
    mut unusable: impl FnMut(&[PathBuf]) -> Result<Vec<Unusable>, String>,
    mut set: impl FnMut(usize, &Path) -> Result<Option<String>, String>,
) -> Result<(), String> {
    let mut plan = collection.assign(count)?;
    let mut unchecked: Vec<usize> = (0..count).collect();
    let mut applied = 0;
    let mut transient = Vec::new();
    let mut refused = Vec::new();
    let mut refusal = None;
    let result = loop {
        if !unchecked.is_empty() {
            let candidates: Vec<_> = unchecked.iter().map(|&i| plan[i].clone()).collect();
            let bad = match unusable(&candidates) {
                Ok(bad) => bad,
                Err(e) => break Err(e),
            };
            unchecked.retain(|&i| bad.iter().any(|image| image.path == plan[i]));
            for image in bad {
                collection.reject(&image.path);
                if image.transient {
                    transient.push(image.path);
                }
            }
        } else if applied == count {
            break Ok(());
        } else {
            match set(applied, &plan[applied]) {
                Ok(None) => applied += 1,
                Ok(Some(e)) => {
                    collection.reject(&plan[applied]);
                    refused.push(plan[applied].clone());
                    let first = refusal.get_or_insert(e);
                    if refused.len() == count + 3 {
                        break Err(first.clone());
                    }
                    unchecked.push(applied);
                }
                Err(e) => break Err(e),
            }
        }
        if let Err(e) = unchecked
            .iter()
            .try_for_each(|&i| collection.draw(&plan).map(|path| plan[i] = path))
        {
            break Err(refusal.unwrap_or(e));
        }
    };
    if result.is_err() {
        collection.return_unapplied(plan.split_off(applied));
        transient.append(&mut refused);
    }
    for path in &transient {
        collection.release(path);
    }
    result
}
unsafe fn apply(collection: &mut Collection) -> Result<String, String> {
    let cpu_start = process_cpu_ticks()?;
    let _com = Com::new()?;
    let wall = desktop()?;
    let monitors = monitors(&wall)?;
    if monitors.is_empty() {
        return Err("No attached monitors; waiting for display change".into());
    }
    let mut start = None;
    let mut times = Vec::new();
    assign_wallpapers(
        collection,
        monitors.len(),
        |paths| unusable(paths),
        |index, path| {
            if start.is_none() {
                wall.SetPosition(DWPOS_FILL).map_err(err)?;
            }
            let start = start.get_or_insert_with(Instant::now);
            let id = monitors[index].0.id();
            if let Err(e) = wall.SetWallpaper(id, PCWSTR(wide(path).as_ptr())) {
                // Blame the image only while its monitor is still attached.
                return if attached_rect(&wall, id).is_some() {
                    Ok(Some(err(e)))
                } else {
                    Err(err(e))
                };
            }
            times.push(start.elapsed().as_micros().to_string());
            Ok(None)
        },
    )?;
    let mut memory = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    K32GetProcessMemoryInfo(
        GetCurrentProcess(),
        (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
        size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
    )
    .ok()
    .map_err(err)?;
    Ok(format!(
        "applied:{};call_completion_us={};operation_cpu_us={};process_peak_commit={};process_peak_ws={}",
        monitors.len(),
        times.join(","),
        (process_cpu_ticks()? - cpu_start) / 10,
        memory.PeakPagefileUsage,
        memory.PeakWorkingSetSize
    ))
}

struct App {
    config: Config,
    collection: Collection,
    watch: Watch,
    hwnd: HWND,
    hooks: Hooks,
    hotkey: bool,
    pending: bool,
    topology_pending: bool,
    folder_unavailable: bool,
    error: Option<String>,
    last_change_ms: Option<u128>,
    picker: Option<Picker>,
}
impl App {
    fn new(config: Config, hwnd: HWND) -> Self {
        Self {
            config,
            collection: Collection::new(seed()),
            watch: Watch {
                handles: Vec::new(),
            },
            hwnd,
            hooks: Hooks::default(),
            hotkey: false,
            pending: false,
            topology_pending: false,
            folder_unavailable: false,
            error: None,
            last_change_ms: None,
            picker: None,
        }
    }
    fn status(&self) -> String {
        let images = self.collection.available();
        if self.folder_unavailable || self.config.folder.as_os_str().is_empty() {
            "Stillshift — folder unavailable; choose a local folder".into()
        } else if let Some(error) = &self.error {
            format!("Stillshift — {error}")
        } else if self.config.paused {
            "Stillshift — paused".into()
        } else if self.pending {
            "Stillshift — waiting for fullscreen application".into()
        } else if let Some(ms) = self.last_change_ms {
            format!("Stillshift — {images} images; last change {ms} ms")
        } else {
            format!("Stillshift — {images} images")
        }
    }
    /// Benchmark details go only to the hidden window title, never the tray.
    fn show(&self, diagnostic: &str) {
        let status = self.status();
        let title = if diagnostic.is_empty() {
            wide(&status)
        } else {
            wide(format!("{status}; {diagnostic}"))
        };
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(title.as_ptr()));
        }
        if tray(self.hwnd, NIM_MODIFY, &status, "").is_err() {
            self.add_icon();
        }
    }
    /// The shell may not be ready; TaskbarCreated and later status changes retry.
    fn add_icon(&self) {
        let warning = if self.hotkey {
            ""
        } else {
            "Ctrl+Win+R is already registered by another application or Windows. Use Next wallpapers in the tray menu. Exit the conflicting application, then choose Next to retry registration."
        };
        let _ = tray(self.hwnd, NIM_ADD, &self.status(), warning);
    }
    fn register_hotkey(&mut self) {
        if !self.hotkey {
            self.hotkey = unsafe {
                RegisterHotKey(
                    Some(self.hwnd),
                    1,
                    MOD_CONTROL | MOD_WIN | MOD_NOREPEAT,
                    b'R' as u32,
                )
            }
            .is_ok();
        }
    }
    fn next(&mut self) -> Result<(), String> {
        self.register_hotkey();
        self.rotate(true)
    }
    fn refresh(&mut self) {
        let files = local_folder(&self.config.folder).and_then(|_| {
            self.watch = Watch::new(&self.config.folder);
            scan(&self.config.folder).map_err(err)
        });
        self.folder_unavailable = files.is_err();
        self.collection.reconcile(files.unwrap_or_default());
    }
    fn timer(&self) -> Result<(), String> {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), ROTATE_TIMER);
            if !self.config.paused
                && !self.pending
                && SetTimer(
                    Some(self.hwnd),
                    ROTATE_TIMER,
                    self.config.minutes * 60_000,
                    None,
                ) == 0
            {
                return Err("Cannot create wallpaper timer".into());
            }
            Ok(())
        }
    }
    fn rotate(&mut self, manual: bool) -> Result<(), String> {
        EVENTS.fetch_and(!ROTATE_EVENT, Ordering::Relaxed);
        let outcome = self.try_rotate(manual);
        let timer = self.timer();
        let outcome = outcome.and_then(|diagnostic| timer.map(|_| diagnostic));
        self.error = outcome.as_ref().err().cloned();
        self.show(outcome.as_deref().unwrap_or_default());
        outcome.map(|_| ())
    }
    /// Return benchmark details, or an empty string when the rotation is deferred.
    fn try_rotate(&mut self, manual: bool) -> Result<String, String> {
        if self.config.paused && !manual {
            self.pending = true;
            return Ok(String::new());
        }
        if !manual && self.config.fullscreen_pause && fullscreen() {
            if self.hooks.foreground.is_none() {
                self.pending = false;
                self.hooks = hooks(true)?;
            }
            // Close the inspection/subscription race without periodic retry polling.
            if fullscreen() {
                self.pending = true;
                return Ok(String::new());
            }
        }
        self.pending = false;
        self.hooks = Hooks::default();
        let started = Instant::now();
        self.refresh();
        let diagnostic = unsafe { apply(&mut self.collection) }?;
        self.last_change_ms = Some(started.elapsed().as_millis());
        Ok(diagnostic)
    }
    fn configure(&mut self, change: impl FnOnce(&mut Config)) -> Result<(), String> {
        let mut config = self.config.clone();
        change(&mut config);
        save(&config)?;
        self.config = config;
        Ok(())
    }
    fn handle(&mut self, mut events: u32) {
        if events & TASKBAR_EVENT != 0 {
            self.add_icon();
        }
        if events & DISPLAY_EVENT != 0 {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), ROTATE_TIMER);
                SetTimer(Some(self.hwnd), RECONCILE_TIMER, 1500, None);
            }
            self.topology_pending = true;
            events &= !RECONCILE_EVENT;
        }
        let mut due = events & ROTATE_EVENT != 0 && !self.topology_pending;
        if events & RECONCILE_EVENT != 0 {
            if self.topology_pending {
                self.topology_pending = false;
                due = true;
            } else {
                self.refresh();
                self.show("");
            }
        }
        // rotate() keeps its own failure in the status.
        if events & NEXT_EVENT != 0 {
            let _ = self.next();
        } else if due {
            let _ = self.rotate(false);
        }
        if events & WINDOW_EVENT != 0 && self.pending {
            unsafe {
                SetTimer(Some(self.hwnd), FULLSCREEN_TIMER, 200, None);
            }
        }
        if events & FULLSCREEN_EVENT != 0 && self.pending && !self.config.paused {
            if let Err(e) = self.hooks.retarget() {
                self.error = Some(e);
                self.show("");
            } else if !fullscreen() {
                let _ = self.rotate(false);
            }
        }
    }
    fn command(&mut self, id: u32) -> Result<bool, String> {
        match id {
            1 => self.next()?,
            2 => {
                if self.picker.is_none() {
                    self.picker = Some(Picker::start(self.hwnd)?);
                }
            }
            3 => {
                self.configure(|config| config.paused = !config.paused)?;
                self.timer()?;
                if self.config.paused {
                    self.hooks = Hooks::default();
                }
                if !self.config.paused && self.pending {
                    self.rotate(false)?;
                } else {
                    self.show("");
                }
            }
            4 => {
                self.configure(|config| config.fullscreen_pause = !config.fullscreen_pause)?;
                if !self.config.fullscreen_pause {
                    self.hooks = Hooks::default();
                    if self.pending && !self.config.paused {
                        self.rotate(false)?;
                    }
                }
                self.timer()?;
            }
            5 => startup(!startup_enabled())?,
            6 => return Ok(false),
            15 | 30 | 60 | 120 => {
                self.configure(|config| config.minutes = id)?;
                self.timer()?;
            }
            _ => (),
        }
        Ok(true)
    }
    fn finish_picker(&mut self, report: impl FnOnce(&str)) {
        if let Err(e) = self.accept_picker() {
            report(&e);
        }
    }
    fn accept_picker(&mut self) -> Result<(), String> {
        let Some(mut picker) = self.picker.take() else {
            return Ok(());
        };
        picker.child.wait().map_err(err)?;
        let data = PICKER_REPLY
            .lock()
            .map_err(err)?
            .take()
            .ok_or("Folder picker exited without a response")?;
        if let Some(folder) = decode_picker_reply(&data, picker.token)?? {
            local_folder(&folder)?;
            if !folder.is_dir() {
                return Err("Selected folder is unavailable".into());
            }
            self.configure(|config| config.folder = folder)?;
            self.collection = Collection::new(seed());
            self.refresh();
            self.rotate(false)?;
        }
        Ok(())
    }
}
fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
        ^ std::process::id() as u64
}

pub fn run() -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).map_err(err)?;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--picker-child") {
        if args.len() != 3 {
            return Err("Invalid folder picker launch".into());
        }
        let owner = args[1].parse::<usize>().map_err(err)?;
        let token = args[2].parse::<u64>().map_err(err)?;
        return unsafe { picker_child(HWND(owner as *mut _), token) };
    }
    let mut report = None;
    let mut folder = None;
    let mut minutes = None;
    let mut startup_option = None;
    let mut dry_run = false;
    let mut inspect = false;
    let mut exit = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--folder" => folder = Some(PathBuf::from(iter.next().ok_or("Missing folder")?)),
            "--interval-minutes" => minutes = Some(iter.next().ok_or("Missing minutes")?.parse::<u32>().ok().filter(|v| (1..=10080).contains(v)).ok_or("Interval must be 1..10080 minutes")?),
            "--startup" => startup_option = Some(match iter.next().map(String::as_str) { Some("on") => true, Some("off") => false, _ => return Err("Use --startup on or off".into()) }),
            "--report" => report = Some(PathBuf::from(iter.next().ok_or("Missing report path")?)),
            "--dry-run" => dry_run = true,
            "--inspect" => inspect = true,
            "--exit" => exit = true,
            _ => return Err("Usage: stillshift [--folder PATH] [--interval-minutes 1..10080] [--startup on|off] [--dry-run | --inspect] [--report FILE] [--exit]".into()),
        }
    }
    if report.is_some() && !(dry_run || inspect) {
        return Err("--report requires --dry-run or --inspect".into());
    }
    if exit {
        if dry_run || inspect || folder.is_some() || minutes.is_some() || startup_option.is_some() {
            return Err("--exit cannot be combined with configuration or inspection".into());
        }
        unsafe {
            let hwnd = FindWindowW(CLASS, None).map_err(|_| "Stillshift is not running")?;
            PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(err)?;
        }
        return Ok(());
    }
    if inspect {
        let text = unsafe { inspect_desktop() }?;
        if let Some(path) = report {
            std::fs::write(path, text).map_err(err)?;
        } else {
            notify(&text);
        }
        return Ok(());
    }
    let mut config = load()?;
    if let Some(path) = folder {
        local_folder(&path)?;
        config.folder = path;
    }
    if let Some(n) = minutes {
        config.minutes = n;
    }
    if dry_run {
        local_folder(&config.folder)?;
        let files = scan(&config.folder).map_err(err)?;
        let paths: Vec<_> = files.keys().cloned().collect();
        let bad = unsafe { unusable(&paths) }?;
        let mut bag = Collection::new(seed());
        bag.reconcile(files);
        for image in &bad {
            bag.reject(&image.path);
        }
        let count = unsafe { monitor_count() }?;
        let plan = bag.assign(count)?;
        let text = format!(
            "Dry run: no desktop, settings or startup changes\nimages={}\nmonitors={}\nvalid={}\n{}plan={}\n",
            bag.total(),
            count,
            bag.available(),
            bad.iter()
                .map(|image| format!("rejected={}\n", image.path.display()))
                .collect::<String>(),
            plan.iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n")
        );
        if let Some(path) = report {
            std::fs::write(path, text).map_err(err)?;
        } else {
            notify(&text);
        }
        return Ok(());
    }
    // Acquire before any settings/startup mutation.
    let instance =
        unsafe { CreateMutexW(None, false, w!("Local\\Stillshift.Instance.v1")).map_err(err)? };
    let _instance = Handle(instance);
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Err("Stillshift is already running. Use its tray menu.".into());
    }
    if !config.folder.as_os_str().is_empty() {
        local_folder(&config.folder)?;
    }
    if !args.is_empty() {
        save(&config)?;
    }
    if let Some(enabled) = startup_option {
        startup(enabled)?;
    }
    unsafe { run_loop(config) }
}

unsafe fn run_loop(config: Config) -> Result<(), String> {
    let module = GetModuleHandleW(None).map_err(err)?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: module.into(),
        lpszClassName: CLASS,
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(err(windows::core::Error::from_thread()));
    }
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        CLASS,
        w!("Stillshift"),
        WS_OVERLAPPED,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(module.into()),
        None,
    )
    .map_err(err)?;
    TASKBAR_MESSAGE.store(
        RegisterWindowMessageW(w!("TaskbarCreated")),
        Ordering::Relaxed,
    );
    let mut app = App::new(config, hwnd);
    app.register_hotkey();
    app.add_icon();
    if app.config.folder.as_os_str().is_empty() {
        if let Err(e) = app.command(2) {
            notify(&e);
        }
    } else {
        let _ = app.rotate(false);
    }
    app.timer()?;
    let mut running = true;
    loop {
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            match message.message {
                WM_QUIT => running = false,
                _ => {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
        if !running {
            break;
        }
        // Sent messages and hook callbacks run inside PeekMessage, so check before waiting.
        let events = EVENTS.swap(0, Ordering::Relaxed);
        if events != 0 {
            app.handle(events);
            if events & TRAY_EVENT != 0 {
                let id = menu(hwnd, &app.config, &app.status());
                match app.command(id) {
                    Ok(true) => (),
                    Ok(false) => break,
                    Err(e) => notify(&e),
                }
                // Clicks made while the menu or its dialogs were open must not reopen it.
                EVENTS.fetch_and(!TRAY_EVENT, Ordering::Relaxed);
            }
            continue;
        }
        let mut handles: Vec<HANDLE> = app.watch.handles.iter().map(|h| h.0).collect();
        if let Some(picker) = &app.picker {
            handles.push(picker.handle());
        }
        let wait =
            MsgWaitForMultipleObjectsEx(Some(&handles), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        if wait == WAIT_FAILED {
            return Err(err(windows::core::Error::from_thread()));
        }
        let index = wait.0 as usize;
        if index < app.watch.handles.len() {
            if FindNextChangeNotification(app.watch.handles[index].0).is_err() {
                app.watch.handles.clear();
            }
            SetTimer(
                Some(hwnd),
                RECONCILE_TIMER,
                if app.topology_pending { 1500 } else { 500 },
                None,
            );
        } else if app.picker.is_some() && index == app.watch.handles.len() {
            app.finish_picker(notify);
        }
    }
    let _ = tray(hwnd, NIM_DELETE, "", "");
    let _ = UnregisterHotKey(Some(hwnd), 1);
    let _ = DestroyWindow(hwnd);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_messages_round_trip_unicode_cancel_and_failure() {
        let token = 42;
        let path = PathBuf::from("C:\\Pictures\\雪 🏞\\wallpapers");
        let selected = encode_picker_reply(token, Ok(Some(path.clone())));
        assert_eq!(
            decode_picker_reply(&selected, token).unwrap().unwrap(),
            Some(path)
        );
        let canceled = encode_picker_reply(token, Ok(None));
        assert_eq!(
            decode_picker_reply(&canceled, token).unwrap().unwrap(),
            None
        );
        let failed = encode_picker_reply(token, Err("Picker unavailable".into()));
        assert_eq!(
            decode_picker_reply(&failed, token).unwrap().unwrap_err(),
            "Picker unavailable"
        );
        assert!(decode_picker_reply(&selected, token + 1).is_err());
        assert!(decode_picker_reply(&selected[..selected.len() - 1], token).is_err());
        assert!(decode_picker_reply(&[], token).is_err());
        assert!(
            decode_picker_reply(
                &encode_picker_reply(token, Ok(Some(PathBuf::from("bad\0path")))),
                token
            )
            .is_err()
        );
        assert!(decode_picker_reply(&vec![0; MAX_PICKER_REPLY + 1], 0).is_err());
    }
    #[test]
    fn picker_failures_are_reported_without_changing_settings_or_status() {
        let token = 7;
        let finish = |app: &mut App, reply: Option<PickerResult>| {
            let child = Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
            app.picker = Some(Picker { child, token });
            if let Some(reply) = reply {
                let data = encode_picker_reply(token, reply);
                let packet = COPYDATASTRUCT {
                    dwData: PICKER_DATA,
                    cbData: data.len() as u32,
                    lpData: data.as_ptr().cast_mut().cast(),
                };
                let packet = LPARAM(&packet as *const COPYDATASTRUCT as isize);
                let accepted = unsafe { wndproc(HWND::default(), WM_COPYDATA, WPARAM(0), packet) };
                assert_eq!(accepted, LRESULT(1));
            }
            let mut reported = None;
            app.finish_picker(|text| reported = Some(text.to_owned()));
            assert!(app.picker.is_none());
            reported
        };
        for folder in ["", r"C:\Pictures"] {
            let config = Config {
                folder: folder.into(),
                paused: true,
                ..Config::default()
            };
            let mut app = App::new(config, HWND::default());
            let status = app.status();
            let network = PathBuf::from(r"\\server\share");
            assert_eq!(
                finish(&mut app, Some(Err("Picker unavailable".into()))).as_deref(),
                Some("Picker unavailable")
            );
            assert_eq!(
                finish(&mut app, Some(Ok(Some(network.clone())))),
                local_folder(&network).err()
            );
            assert!(finish(&mut app, None).is_some());
            assert_eq!(finish(&mut app, Some(Ok(None))), None);
            assert_eq!(app.config.folder, Path::new(folder));
            assert_eq!(app.status(), status);
        }
    }
    #[test]
    fn local_paths_reject_network_and_relative_paths() {
        for path in [
            r"\\server\share\image.jpg",
            "relative",
            r"C:relative",
            r"\\?\C:\images",
        ] {
            assert!(local_folder(Path::new(path)).is_err(), "{path}");
        }
        let temp = std::env::temp_dir();
        assert!(local_folder(&temp).is_ok());
    }
    #[test]
    fn tray_clicks_sent_to_the_window_procedure_are_recorded() {
        // The shell may send the callback, bypassing the message loop.
        let recorded = |mouse: u32| unsafe {
            EVENTS.fetch_and(!TRAY_EVENT, Ordering::Relaxed);
            wndproc(HWND::default(), TRAY, WPARAM(1), LPARAM(mouse as isize));
            EVENTS.fetch_and(!TRAY_EVENT, Ordering::Relaxed) & TRAY_EVENT != 0
        };
        for click in [WM_RBUTTONUP, WM_CONTEXTMENU, WM_LBUTTONUP] {
            assert!(recorded(click), "{click:#x}");
        }
        assert!(!recorded(WM_MOUSEMOVE));
        assert!(!recorded(WM_RBUTTONDOWN));
    }
    const SCREEN: Bounds = Bounds {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1080,
    };
    fn covering(style: WINDOW_STYLE, ex_style: WINDOW_EX_STYLE) -> bool {
        is_fullscreen(style, ex_style, false, &[], SCREEN, SCREEN)
    }
    #[test]
    fn borderless_windows_covering_a_monitor_are_fullscreen() {
        let none = WINDOW_EX_STYLE::default();
        assert!(covering(WS_POPUP | WS_VISIBLE, none));
        assert!(covering(WS_POPUP | WS_VISIBLE | WS_MAXIMIZE, none));
        assert!(covering(WS_POPUP, WS_EX_TOPMOST | WS_EX_LAYERED));
        let partial = Bounds {
            bottom: 1040,
            ..SCREEN
        };
        assert!(!is_fullscreen(WS_POPUP, none, false, &[], partial, SCREEN));
    }
    #[test]
    fn ordinary_maximized_and_minimized_windows_are_not_fullscreen() {
        let none = WINDOW_EX_STYLE::default();
        assert!(!covering(WS_OVERLAPPEDWINDOW | WS_MAXIMIZE, none));
        assert!(!covering(WS_THICKFRAME | WS_MAXIMIZE, none));
        assert!(!covering(WS_POPUP | WS_MINIMIZE, none));
    }
    #[test]
    fn overlays_cloaked_windows_and_the_shell_are_not_fullscreen() {
        for ex_style in [WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT] {
            assert!(!covering(WS_POPUP, ex_style), "{ex_style:?}");
        }
        let none = WINDOW_EX_STYLE::default();
        assert!(!is_fullscreen(WS_POPUP, none, true, &[], SCREEN, SCREEN));
        for (class, expected) in [
            ("Progman", false),
            ("WorkerW", false),
            ("Shell_TrayWnd", false),
            ("Shell_SecondaryTrayWnd", false),
            ("Game", true),
        ] {
            let class: Vec<u16> = class.encode_utf16().collect();
            assert_eq!(
                is_fullscreen(WS_POPUP, none, false, &class, SCREEN, SCREEN),
                expected
            );
        }
    }
    #[test]
    fn folder_refresh_preserves_paused_waiting_and_error_status() {
        let dir = std::env::temp_dir().join(format!("stillshift-status-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jpg"), b"x").unwrap();
        let config = Config {
            folder: dir.clone(),
            ..Config::default()
        };
        let mut app = App::new(config, HWND::default());
        app.refresh();
        assert!(app.status().ends_with("1 images"));
        app.pending = true;
        app.refresh();
        assert!(app.status().contains("waiting for fullscreen"));
        app.config.paused = true;
        app.refresh();
        assert!(app.status().ends_with("paused"));
        app.error = Some("Not enough usable images".into());
        app.refresh();
        assert!(app.status().contains("Not enough usable images"));
        std::fs::remove_dir_all(&dir).unwrap();
        app.refresh();
        assert!(app.status().contains("folder unavailable"));
    }
    fn collection(images: usize) -> Collection {
        let mut collection = Collection::new(3);
        collection.reconcile(
            (0..images)
                .map(|i| {
                    let stamp = stillshift::Stamp {
                        length: 1,
                        modified: None,
                    };
                    (format!("{i}.jpg").into(), stamp)
                })
                .collect(),
        );
        collection
    }
    type SetCalls = Vec<(usize, PathBuf)>;
    /// Refuse the named images; return the result, set calls and validated batches.
    fn assign_with_refusals(
        images: &mut Collection,
        refuse: impl Fn(&Path) -> bool,
    ) -> (Result<(), String>, SetCalls, Vec<usize>) {
        let mut calls = Vec::new();
        let mut validated = Vec::new();
        let result = assign_wallpapers(
            images,
            2,
            |paths| {
                validated.push(paths.len());
                Ok(Vec::new())
            },
            |monitor, path| {
                calls.push((monitor, path.to_path_buf()));
                Ok(refuse(path).then(|| format!("refused {}", path.display())))
            },
        );
        (result, calls, validated)
    }
    #[test]
    fn one_refused_image_is_replaced_and_rejected() {
        let mut images = collection(5);
        let bad = collection(5).assign(2).unwrap().remove(1);
        let (result, calls, validated) = assign_with_refusals(&mut images, |path| path == bad);
        result.unwrap();
        assert_eq!(calls.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1, 1]);
        assert_ne!(calls[0].1, calls[2].1);
        assert_eq!(validated, [2, 1]);
        assert_eq!(images.available(), 4);
    }
    #[test]
    fn several_refused_images_do_not_abort_two_monitors() {
        let mut order = collection(8).assign(8).unwrap();
        let good = [order.remove(5), order.remove(2)];
        let mut images = collection(8);
        let (result, calls, validated) =
            assign_with_refusals(&mut images, |path| !good.iter().any(|g| g == path));
        result.unwrap();
        let mut shown: Vec<_> = calls
            .iter()
            .filter(|(_, path)| good.contains(path))
            .collect();
        shown.sort();
        assert_eq!(shown.iter().map(|c| c.0).collect::<Vec<_>>(), [0, 1]);
        assert_ne!(shown[0].1, shown[1].1);
        assert_eq!(calls.len(), 6);
        assert_eq!(validated, [2, 1, 1, 1, 1]);
        assert_eq!(images.available(), 4);
    }
    #[test]
    fn refusing_every_image_is_bounded_and_releases_them_all() {
        let mut images = collection(1000);
        let (result, calls, _) = assign_with_refusals(&mut images, |_| true);
        assert_eq!(calls.len(), 5);
        assert_eq!(
            result.unwrap_err(),
            format!("refused {}", calls[0].1.display())
        );
        assert_eq!(images.available(), 1000);
    }
    #[test]
    fn small_collections_report_the_refusal_and_release_images() {
        for (count, attempts) in [(2, 1), (3, 2)] {
            let mut images = collection(count);
            let (result, calls, _) = assign_with_refusals(&mut images, |_| true);
            assert!(result.unwrap_err().starts_with("refused"));
            assert_eq!(calls.len(), attempts);
            assert_eq!(images.available(), count);
            assert!(assign_with_refusals(&mut images, |_| false).0.is_ok());
        }
    }
    #[test]
    fn other_failures_release_refused_images() {
        let mut images = collection(5);
        let mut calls = 0;
        let result = assign_wallpapers(
            &mut images,
            2,
            |_| Ok(Vec::new()),
            |_, _| {
                calls += 1;
                if calls == 1 {
                    Ok(Some("refused".into()))
                } else {
                    Err("monitor detached".into())
                }
            },
        );
        assert_eq!(result.unwrap_err(), "monitor detached");
        assert_eq!(images.available(), 5);
    }
    #[test]
    fn transient_read_failures_skip_an_image_without_rejecting_it() {
        for (transient, available) in [(true, 3), (false, 2)] {
            let mut images = collection(3);
            let mut skipped = None;
            assign_wallpapers(
                &mut images,
                2,
                |paths| {
                    if skipped.is_some() {
                        assert_eq!(paths.len(), 1);
                        return Ok(Vec::new());
                    }
                    let path = paths[0].clone();
                    skipped = Some(path.clone());
                    Ok(vec![Unusable { path, transient }])
                },
                |_, _| Ok(None),
            )
            .unwrap();
            assert_eq!(images.available(), available);
        }
    }
    #[test]
    fn windows_decoder_accepts_pixels_and_rejects_corrupt_or_vanished_files() {
        let dir = std::env::temp_dir().join(format!("stillshift-wic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // An original 1x1 24-bit uncompressed BMP (one blue pixel, padded row).
        let mut bmp = vec![0u8; 58];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&58u32.to_le_bytes());
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&1u32.to_le_bytes());
        bmp[22..26].copy_from_slice(&1u32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        bmp[54] = 255;
        let good = dir.join("good.bmp");
        let bad = dir.join("bad.png");
        std::fs::write(&good, bmp).unwrap();
        std::fs::write(&bad, b"corrupted").unwrap();
        unsafe {
            let _com = Com::new().unwrap();
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            assert!(valid_image(&factory, &good).is_ok());
            // An unpaired surrogate is a legal NTFS name but not valid Unicode.
            let mut name: Vec<u16> = "odd.bmp".encode_utf16().collect();
            name.insert(0, 0xd800);
            let odd = dir.join(OsString::from_wide(&name));
            std::fs::copy(&good, &odd).unwrap();
            let found = unusable(&[odd, bad.clone(), good.clone()]).unwrap();
            assert_eq!(found.len(), 1);
            assert!(found[0].path == bad && !found[0].transient);
            use std::os::windows::fs::OpenOptionsExt;
            let lock = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&good)
                .unwrap();
            let found = unusable(std::slice::from_ref(&good)).unwrap();
            assert!(found.len() == 1 && found[0].transient);
            drop(lock);
            assert!(unusable(std::slice::from_ref(&good)).unwrap().is_empty());
            assert!(valid_image(&factory, &bad).is_err());
            std::fs::remove_file(&good).unwrap();
            assert!(valid_image(&factory, &good).is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
