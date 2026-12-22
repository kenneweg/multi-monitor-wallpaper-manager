//! Win32 boundary. All UI and handles belong to the message-loop thread.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use stillshift::{Bounds, Collection, Config, covers_monitor, scan};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*, Imaging::*},
        Storage::FileSystem::*,
        System::{Com::*, LibraryLoader::*, ProcessStatus::*, Registry::*, Threading::*},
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
const DISPLAY_EVENT: u32 = WM_APP + 5;
const RESUME_EVENT: u32 = WM_APP + 6;
const TASKBAR_EVENT: u32 = WM_APP + 7;
const NEXT: u32 = WM_APP + 2;
const FULLSCREEN: u32 = WM_APP + 3;
const SIMULATE: u32 = WM_APP + 4;
const ROTATE_TIMER: usize = 1;
const RECONCILE_TIMER: usize = 2;
const FULLSCREEN_TIMER: usize = 3;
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
}
pub fn fatal(text: &str) {
    // Explicit report mode must stay non-interactive, including startup errors.
    let mut args = std::env::args_os();
    while let Some(arg) = args.next() {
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
            paths.push(folder.to_path_buf());
        }
        if let Some(parent) = folder.ancestors().skip(1).find(|p| p.is_dir()) {
            paths.push(parent.to_path_buf());
        }
        let handles = paths
            .into_iter()
            .filter_map(|p| unsafe {
                FindFirstChangeNotificationW(
                    PCWSTR(wide(p).as_ptr()),
                    false,
                    FILE_NOTIFY_CHANGE_FILE_NAME
                        | FILE_NOTIFY_CHANGE_DIR_NAME
                        | FILE_NOTIFY_CHANGE_LAST_WRITE
                        | FILE_NOTIFY_CHANGE_SIZE,
                )
                .ok()
                .map(Change)
            })
            .collect();
        Self { handles }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_DISPLAYCHANGE => {
            let _ = PostMessageW(Some(hwnd), DISPLAY_EVENT, wp, lp);
            LRESULT(0)
        }
        WM_POWERBROADCAST if wp.0 == 18 || wp.0 == 7 => {
            let _ = PostMessageW(Some(hwnd), RESUME_EVENT, wp, lp);
            LRESULT(1)
        }
        m if m != 0 && m == TASKBAR_MESSAGE.load(Ordering::Relaxed) => {
            let _ = PostMessageW(Some(hwnd), TASKBAR_EVENT, wp, lp);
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
        if let Ok(target) = FindWindowW(CLASS, None) {
            let _ = PostMessageW(Some(target), FULLSCREEN, WPARAM(0), LPARAM(0));
        }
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
unsafe extern "system" fn fullscreen_window(hwnd: HWND, parameter: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        (&mut cloaked as *mut u32).cast(),
        size_of::<u32>() as u32,
    );
    if cloaked != 0 {
        return BOOL(1);
    }
    let mut class = [0u16; 128];
    let length = GetClassNameW(hwnd, &mut class).max(0) as usize;
    let class = &class[..length];
    for excluded in [
        b"Progman".as_slice(),
        b"WorkerW",
        b"Shell_TrayWnd",
        b"Shell_SecondaryTrayWnd",
    ] {
        if class.len() == excluded.len() && class.iter().zip(excluded).all(|(a, b)| *a == *b as u16)
        {
            return BOOL(1);
        }
    }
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
        && covers_monitor(bounds(rectangle), bounds(monitor.rcMonitor))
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
fn tray(hwnd: HWND, operation: NOTIFY_ICON_MESSAGE, status: &str) -> Result<(), String> {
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
fn shell_operation(mode: &str, input: &str) -> Result<String, String> {
    unsafe { operation(mode, input) }
}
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
    unsafe fn text(&self) -> String {
        self.0.to_string().unwrap_or_default()
    }
}
unsafe fn monitors(wall: &IDesktopWallpaper) -> Result<Vec<String>, String> {
    let mut result = Vec::new();
    for i in 0..wall.GetMonitorDevicePathCount().map_err(err)? {
        let path = ComString(wall.GetMonitorDevicePathAt(i).map_err(err)?);
        // The generated wrapper accepts S_FALSE; use the vtable to retain its meaning.
        let mut rect = RECT::default();
        let hr = (Interface::vtable(wall).GetMonitorRECT)(
            Interface::as_raw(wall),
            PCWSTR(path.0.0),
            &mut rect,
        );
        if hr == S_OK && rect.right > rect.left && rect.bottom > rect.top {
            result.push(path.text());
        }
    }
    Ok(result)
}
unsafe fn valid_image(factory: &IWICImagingFactory, path: &Path) -> Result<(), String> {
    local_folder(path)?;
    use std::os::windows::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).map_err(err)?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err("Not a regular local file".into());
    }
    let decoder = factory
        .CreateDecoderFromFilename(
            PCWSTR(wide(path).as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )
        .map_err(err)?;
    let frame = decoder.GetFrame(0).map_err(err)?;
    let mut width = 0;
    let mut height = 0;
    frame.GetSize(&mut width, &mut height).map_err(err)?;
    if width == 0 || height == 0 || width > 32768 || height > 32768 {
        return Err("Image dimensions outside 1..32768".into());
    }
    let converter = factory.CreateFormatConverter().map_err(err)?;
    converter
        .Initialize(
            &frame,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .map_err(err)?;
    let stride = width * 4;
    let mut row = vec![0u8; stride as usize];
    for y in 0..height {
        let rect = WICRect {
            X: 0,
            Y: y as i32,
            Width: width as i32,
            Height: 1,
        };
        converter.CopyPixels(&rect, stride, &mut row).map_err(err)?;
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
unsafe fn operation(mode: &str, input: &str) -> Result<String, String> {
    let cpu_start = process_cpu_ticks()?;
    let _com = Com::new()?;
    if mode == "choose" {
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
        let owner = FindWindowW(CLASS, None).ok();
        match dialog.Show(owner) {
            Ok(()) => (),
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => {
                return Ok(String::new());
            }
            Err(e) => return Err(err(e)),
        }
        let chosen = ComString(
            dialog
                .GetResult()
                .map_err(err)?
                .GetDisplayName(SIGDN_FILESYSPATH)
                .map_err(err)?,
        );
        let path = chosen.text();
        local_folder(Path::new(&path))?;
        return Ok(path);
    }
    let wall: IDesktopWallpaper =
        CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).map_err(err)?;
    let monitors = monitors(&wall)?;
    if mode == "monitors" {
        return Ok(monitors.join("\n"));
    }
    if mode == "inspect" {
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
        for (i, id) in monitors.iter().enumerate() {
            let id = wide(id);
            let rect = wall.GetMonitorRECT(PCWSTR(id.as_ptr())).map_err(err)?;
            let path = ComString(wall.GetWallpaper(PCWSTR(id.as_ptr())).map_err(err)?);
            output.push_str(&format!(
                "monitor={i}\nrect={},{},{},{}\nwallpaper={}\n",
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                path.text()
            ));
        }
        return Ok(output);
    }
    if mode != "apply" && mode != "validate" {
        return Err("Unknown shell operation".into());
    }
    let paths: Vec<PathBuf> = input.lines().map(PathBuf::from).collect();
    if mode == "apply" && paths.len() != monitors.len() {
        return Err("Monitor topology changed; rotation cancelled".into());
    }
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(err)?;
    let mut bad = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        if valid_image(&factory, path).is_err() {
            bad.push(i.to_string());
        }
    }
    drop(factory);
    if !bad.is_empty() {
        return Ok(format!("bad:{}", bad.join(",")));
    }
    if mode == "validate" {
        return Ok(format!("valid:{}", paths.len()));
    }
    wall.SetPosition(DWPOS_FILL).map_err(err)?;
    let start = Instant::now();
    let mut times = Vec::new();
    for (id, path) in monitors.iter().zip(paths.iter()) {
        wall.SetWallpaper(PCWSTR(wide(id).as_ptr()), PCWSTR(wide(path).as_ptr()))
            .map_err(err)?;
        times.push(start.elapsed().as_micros().to_string());
    }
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
        paths.len(),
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
    status: String,
    hotkey: bool,
    pending: bool,
    pending_manual: bool,
    topology_pending: bool,
}
impl App {
    fn status(&mut self, text: String) {
        self.status = text;
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(wide(&self.status).as_ptr()));
        }
        let _ = tray(self.hwnd, NIM_MODIFY, &self.status);
    }
    fn refresh(&mut self) {
        self.watch = if local_folder(&self.config.folder).is_ok() {
            Watch::new(&self.config.folder)
        } else {
            Watch {
                handles: Vec::new(),
            }
        };
        let result =
            local_folder(&self.config.folder).and_then(|_| scan(&self.config.folder).map_err(err));
        match result {
            Ok(files) => {
                self.collection.reconcile(files);
                self.status(format!(
                    "Stillshift — {} images",
                    self.collection.available()
                ));
            }
            Err(_) => {
                self.collection.reconcile(BTreeMap::new());
                self.status("Stillshift — folder unavailable; choose a local folder".into());
            }
        }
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
        let outcome = self.try_rotate(manual);
        let timer = self.timer();
        outcome.and(timer)
    }
    fn try_rotate(&mut self, manual: bool) -> Result<(), String> {
        if self.config.paused && !manual {
            self.pending = true;
            self.status("Stillshift — schedule paused".into());
            return Ok(());
        }
        if self.config.fullscreen_pause && fullscreen() {
            self.pending = true;
            self.pending_manual |= manual;
            if self.hooks.foreground.is_none() {
                match hooks(true) {
                    Ok(hooks) => self.hooks = hooks,
                    Err(e) => {
                        self.pending = false;
                        self.pending_manual = false;
                        return Err(e);
                    }
                }
            }
            self.status("Stillshift — waiting for fullscreen application".into());
            // Close the inspection/subscription race without periodic retry polling.
            if fullscreen() {
                return Ok(());
            }
        }
        self.pending = false;
        self.pending_manual = false;
        self.hooks = Hooks::default();
        let started = Instant::now();
        self.refresh();
        let ids = shell_operation("monitors", "")?;
        let count = ids.lines().count();
        if count == 0 {
            return Err("No attached monitors; waiting for display change".into());
        }
        let limit = self.collection.available() + 1;
        for _ in 0..limit {
            let plan = self.collection.assign(count)?;
            let input = plan
                .iter()
                .map(|p| p.to_str().ok_or("Image path is not Unicode"))
                .collect::<Result<Vec<_>, _>>()?
                .join("\n");
            let outcome = shell_operation("apply", &input)?;
            if let Some(bad) = outcome.strip_prefix("bad:") {
                for index in bad.split(',').filter_map(|s| s.parse::<usize>().ok()) {
                    if let Some(path) = plan.get(index) {
                        self.collection.reject(path);
                    }
                }
                self.collection.return_unapplied(plan);
                continue;
            }
            self.status(format!(
                "Stillshift — {} images; last change {} ms",
                self.collection.available(),
                started.elapsed().as_millis()
            ));
            // Keep benchmark details out of the user-facing tray menu/tooltip.
            let diagnostic = format!("{}; {}", self.status, outcome);
            unsafe {
                let _ = SetWindowTextW(self.hwnd, PCWSTR(wide(diagnostic).as_ptr()));
            }
            return Ok(());
        }
        Err("No usable wallpapers; desktop unchanged".into())
    }
    fn command(&mut self, id: u32) -> Result<bool, String> {
        match id {
            1 => {
                if !self.hotkey {
                    unsafe {
                        self.hotkey = RegisterHotKey(
                            Some(self.hwnd),
                            1,
                            MOD_CONTROL | MOD_WIN | MOD_NOREPEAT,
                            b'R' as u32,
                        )
                        .is_ok();
                    }
                }
                self.rotate(true)?;
            }
            2 => {
                let folder = shell_operation("choose", "")?;
                if !folder.is_empty() {
                    self.config.folder = folder.into();
                    save(&self.config)?;
                    self.collection = Collection::new(seed());
                    self.refresh();
                    self.rotate(false)?;
                }
            }
            3 => {
                self.config.paused = !self.config.paused;
                save(&self.config)?;
                self.timer()?;
                if self.config.paused && !self.pending_manual {
                    self.hooks = Hooks::default();
                }
                if !self.config.paused && self.pending {
                    self.rotate(self.pending_manual)?;
                }
                self.status(if self.config.paused {
                    "Stillshift — paused".into()
                } else {
                    "Stillshift — resumed".into()
                });
            }
            4 => {
                self.config.fullscreen_pause = !self.config.fullscreen_pause;
                save(&self.config)?;
                if !self.config.fullscreen_pause {
                    self.hooks = Hooks::default();
                    if self.pending && (!self.config.paused || self.pending_manual) {
                        self.rotate(self.pending_manual)?;
                    }
                }
                self.timer()?;
            }
            5 => startup(!startup_enabled())?,
            6 => return Ok(false),
            15 | 30 | 60 | 120 => {
                self.config.minutes = id;
                save(&self.config)?;
                self.timer()?;
            }
            _ => (),
        }
        Ok(true)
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
    let mut report = None;
    let mut folder = None;
    let mut minutes = None;
    let mut startup_option = None;
    let mut dry_run = false;
    let mut inspect = false;
    let mut check_fullscreen = false;
    let mut command = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--folder" => folder = Some(PathBuf::from(iter.next().ok_or("Missing folder")?)),
            "--interval-minutes" => minutes = Some(iter.next().ok_or("Missing minutes")?.parse::<u32>().ok().filter(|v| (1..=10080).contains(v)).ok_or("Interval must be 1..10080 minutes")?),
            "--startup" => startup_option = Some(match iter.next().map(String::as_str) { Some("on") => true, Some("off") => false, _ => return Err("Use --startup on or off".into()) }),
            "--report" => report = Some(PathBuf::from(iter.next().ok_or("Missing report path")?)),
            "--dry-run" => dry_run = true,
            "--inspect" => inspect = true,
            "--check-fullscreen" => check_fullscreen = true,
            "--next" => command = Some(NEXT),
            "--exit" => command = Some(WM_CLOSE),
            "--simulate-events" => command = Some(SIMULATE),
            _ => return Err("Usage: stillshift [--folder PATH] [--interval-minutes 1..10080] [--startup on|off] [--dry-run | --inspect | --check-fullscreen] [--report FILE] [--next | --exit | --simulate-events]".into()),
        }
    }
    if report.is_some() && !(dry_run || inspect || check_fullscreen) {
        return Err("--report requires --dry-run, --inspect or --check-fullscreen".into());
    }
    if let Some(message) = command {
        if dry_run || inspect || folder.is_some() || minutes.is_some() || startup_option.is_some() {
            return Err(
                "Control commands cannot be combined with configuration or inspection".into(),
            );
        }
        unsafe {
            let hwnd = FindWindowW(CLASS, None).map_err(|_| "Stillshift is not running")?;
            PostMessageW(Some(hwnd), message, WPARAM(0), LPARAM(0)).map_err(err)?;
        }
        return Ok(());
    }
    if check_fullscreen {
        let state = unsafe { SHQueryUserNotificationState() }
            .map(|s| s.0.to_string())
            .unwrap_or_else(|_| "unavailable".into());
        let text = format!("notification_state={state}\nfullscreen={}\n", fullscreen());
        if let Some(path) = report {
            std::fs::write(path, text).map_err(err)?;
        } else {
            notify(&text);
        }
        return Ok(());
    }
    if inspect {
        let text = shell_operation("inspect", "")?;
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
        let input = files
            .keys()
            .map(|p| p.to_str().ok_or("Image path is not Unicode"))
            .collect::<Result<Vec<_>, _>>()?
            .join("\n");
        let validation = shell_operation("validate", &input)?;
        let paths: Vec<_> = files.keys().cloned().collect();
        let mut bag = Collection::new(seed());
        bag.reconcile(files);
        let count = shell_operation("monitors", "")?.lines().count();
        if let Some(bad) = validation.strip_prefix("bad:") {
            for index in bad.split(',').filter_map(|s| s.parse::<usize>().ok()) {
                if let Some(path) = paths.get(index) {
                    bag.reject(path);
                }
            }
        }
        let plan = bag.assign(count)?;
        let text = format!(
            "Dry run: no desktop, settings or startup changes\nimages={}\nmonitors={}\n{}\nplan={}\n",
            bag.total(),
            count,
            validation,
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
    let hotkey = RegisterHotKey(
        Some(hwnd),
        1,
        MOD_CONTROL | MOD_WIN | MOD_NOREPEAT,
        b'R' as u32,
    )
    .is_ok();
    let event_hooks = Hooks::default();
    let mut app = App {
        config,
        collection: Collection::new(seed()),
        watch: Watch {
            handles: Vec::new(),
        },
        hwnd,
        hooks: event_hooks,
        status: "Stillshift".into(),
        hotkey,
        pending: false,
        pending_manual: false,
        topology_pending: false,
    };
    tray(hwnd, NIM_ADD, &app.status)?;
    if !hotkey {
        notify(
            "Ctrl+Win+R is already registered by another application or Windows. Stillshift is running; use Next wallpapers in its tray menu. Exit the conflicting application, then choose Next to retry registration.",
        );
    }
    if app.config.folder.as_os_str().is_empty() {
        if let Err(e) = app.command(2) {
            app.status(format!("Stillshift — {e}"));
        }
    } else if let Err(e) = app.rotate(false) {
        app.status(format!("Stillshift — {e}"));
    }
    app.timer()?;
    let mut running = true;
    while running {
        let handles: Vec<HANDLE> = app.watch.handles.iter().map(|h| h.0).collect();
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
        }
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let outcome = match message.message {
                WM_QUIT => {
                    running = false;
                    Ok(())
                }
                WM_HOTKEY | NEXT => {
                    if !app.hotkey {
                        app.hotkey = RegisterHotKey(
                            Some(hwnd),
                            1,
                            MOD_CONTROL | MOD_WIN | MOD_NOREPEAT,
                            b'R' as u32,
                        )
                        .is_ok();
                    }
                    app.rotate(true)
                }
                WM_TIMER if message.wParam.0 == ROTATE_TIMER => {
                    if app.topology_pending {
                        Ok(())
                    } else {
                        app.rotate(false)
                    }
                }
                WM_TIMER if message.wParam.0 == RECONCILE_TIMER => {
                    let _ = KillTimer(Some(hwnd), RECONCILE_TIMER);
                    if app.topology_pending {
                        app.topology_pending = false;
                        app.rotate(false)
                    } else {
                        app.refresh();
                        Ok(())
                    }
                }
                WM_TIMER if message.wParam.0 == FULLSCREEN_TIMER => {
                    let _ = KillTimer(Some(hwnd), FULLSCREEN_TIMER);
                    if app.pending && (!app.config.paused || app.pending_manual) {
                        match app.hooks.retarget() {
                            Err(e) => Err(e),
                            Ok(()) if !fullscreen() => app.rotate(app.pending_manual),
                            Ok(()) => Ok(()),
                        }
                    } else {
                        Ok(())
                    }
                }
                FULLSCREEN => {
                    if app.pending {
                        SetTimer(Some(hwnd), FULLSCREEN_TIMER, 200, None);
                    }
                    Ok(())
                }

                DISPLAY_EVENT | SIMULATE | RESUME_EVENT => {
                    let _ = KillTimer(Some(hwnd), ROTATE_TIMER);
                    app.topology_pending = true;
                    SetTimer(Some(hwnd), RECONCILE_TIMER, 1500, None);
                    Ok(())
                }
                TRAY if matches!(
                    message.lParam.0 as u32,
                    WM_RBUTTONUP | WM_CONTEXTMENU | WM_LBUTTONUP
                ) =>
                {
                    let id = menu(hwnd, &app.config, &app.status);
                    match app.command(id) {
                        Ok(value) => {
                            running = value;
                            Ok(())
                        }
                        Err(e) => {
                            notify(&e);
                            Err(e)
                        }
                    }
                }
                TASKBAR_EVENT => tray(hwnd, NIM_ADD, &app.status),
                _ => {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                    Ok(())
                }
            };
            if let Err(e) = outcome {
                app.status(format!("Stillshift — {e}"));
            }
        }
    }
    let _ = tray(hwnd, NIM_DELETE, "");
    let _ = UnregisterHotKey(Some(hwnd), 1);
    let _ = DestroyWindow(hwnd);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
            assert!(valid_image(&factory, &bad).is_err());
            std::fs::remove_file(&good).unwrap();
            assert!(valid_image(&factory, &good).is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
