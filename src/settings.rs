//! Short-lived native settings editor. Only the resident writes preferences.
use super::*;
use windows::Win32::UI::Controls::{EM_SETLIMITTEXT, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX};

const UI_WAKE: u32 = WM_APP + 11;
const SETTINGS_CLASS: PCWSTR = w!("Stillshift.Settings.v1");
const DEFAULT_FOLDER: u16 = 100;
const BROWSE_DEFAULT: u16 = 101;
const RULES: u16 = 102;
const SCOPE: u16 = 103;
const TARGET: u16 = 104;
const RULE_FOLDER: u16 = 105;
const BROWSE_RULE: u16 = 106;
const SET_RULE: u16 = 107;
const REMOVE_RULE: u16 = 108;
const INTERVAL: u16 = 109;
const FIT: u16 = 110;
const FULLSCREEN: u16 = 111;
const STARTUP: u16 = 112;
const APPLY: u16 = 113;
const STATUS: u16 = 114;
const STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);
/// Logical size of the client area laid out by `init`.
const CONTENT: (i32, i32) = (660, 528);
/// SS_NOPREFIX | SS_EDITCONTROL: show paths literally and wrap long ones.
const STATUS_STYLE: u32 = 0x2080;

struct Control {
    hwnd: HWND,
    rect: (i32, i32, i32, i32),
}
struct Editor {
    owner: HWND,
    token: u64,
    hwnd: HWND,
    /// Values last loaded or applied; anything different is a user change.
    snapshot: Config,
    startup: bool,
    config: Config,
    monitors: Vec<(String, String)>,
    rule_keys: Vec<Rule>,
    controls: Vec<Control>,
    font: HFONT,
    close_after_apply: bool,
    /// Rule fields as last filled in by the editor itself; anything else is a user edit.
    rule_fields: (isize, String, String),
    /// Settings sent to the resident and not yet answered.
    applying: Option<(Config, bool)>,
}
#[derive(Clone)]
enum Rule {
    Monitor(String),
    Resolution(Resolution),
}
impl Editor {
    unsafe fn control(
        &mut self,
        class: PCWSTR,
        text: &str,
        id: u16,
        style: u32,
        rect: (i32, i32, i32, i32),
    ) -> Result<HWND, String> {
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            PCWSTR(wide(text).as_ptr()),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            0,
            0,
            0,
            0,
            Some(self.hwnd),
            Some(HMENU(id as usize as *mut _)),
            Some(GetModuleHandleW(None).map_err(err)?.into()),
            None,
        )
        .map_err(err)?;
        self.controls.push(Control { hwnd, rect });
        Ok(hwnd)
    }
    unsafe fn label(&mut self, text: &str, rect: (i32, i32, i32, i32)) -> Result<(), String> {
        self.control(w!("STATIC"), text, 0, 0, rect)?;
        Ok(())
    }
    unsafe fn button(
        &mut self,
        text: &str,
        id: u16,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), String> {
        self.control(w!("BUTTON"), text, id, WS_TABSTOP.0, rect)?;
        Ok(())
    }
    unsafe fn edit(
        &mut self,
        text: &str,
        id: u16,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), String> {
        let hwnd = self.control(
            w!("EDIT"),
            text,
            id,
            WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL as u32,
            rect,
        )?;
        SendMessageW(hwnd, EM_SETLIMITTEXT, Some(WPARAM(32767)), None);
        Ok(())
    }
    unsafe fn combo(
        &mut self,
        id: u16,
        editable: bool,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), String> {
        self.control(
            w!("COMBOBOX"),
            "",
            id,
            WS_TABSTOP.0
                | WS_VSCROLL.0
                | if editable {
                    CBS_DROPDOWN
                } else {
                    CBS_DROPDOWNLIST
                } as u32,
            rect,
        )?;
        Ok(())
    }
    unsafe fn get(&self, id: u16) -> HWND {
        GetDlgItem(Some(self.hwnd), id as i32).unwrap_or_default()
    }
    unsafe fn text(&self, id: u16) -> String {
        let hwnd = self.get(id);
        let mut text = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
        let len = GetWindowTextW(hwnd, &mut text);
        String::from_utf16_lossy(&text[..len as usize])
    }
    unsafe fn set_text(&self, id: u16, text: &str) {
        let _ = SetWindowTextW(self.get(id), PCWSTR(wide(text).as_ptr()));
    }
    unsafe fn send(&self, id: u16, msg: u32, value: usize) -> isize {
        SendMessageW(self.get(id), msg, Some(WPARAM(value)), None).0
    }
    unsafe fn add_string(&self, id: u16, msg: u32, text: &str) {
        SendMessageW(
            self.get(id),
            msg,
            None,
            Some(LPARAM(wide(text).as_ptr() as isize)),
        );
    }
    unsafe fn init(&mut self, hotkey: bool) -> Result<(), String> {
        self.label("Default &folder", (20, 12, 600, 20))?;
        self.edit(
            &self.config.folder.display().to_string(),
            DEFAULT_FOLDER,
            (20, 32, 518, 26),
        )?;
        self.button("&Browse...", BROWSE_DEFAULT, (548, 32, 92, 26))?;
        self.label(
            "Folder overrides — monitor, then resolution, then default",
            (20, 68, 620, 20),
        )?;
        self.control(
            w!("LISTBOX"),
            "",
            RULES,
            WS_BORDER.0
                | WS_TABSTOP.0
                | WS_VSCROLL.0
                | LBS_NOTIFY as u32
                | LBS_NOINTEGRALHEIGHT as u32,
            (20, 90, 620, 84),
        )?;
        self.label("&Rule type", (20, 182, 150, 20))?;
        self.combo(SCOPE, false, (20, 202, 150, 130))?;
        self.add_string(SCOPE, CB_ADDSTRING, "Monitor");
        self.add_string(SCOPE, CB_ADDSTRING, "Resolution");
        self.send(SCOPE, CB_SETCURSEL, 0);
        self.label("&Monitor or width x height", (182, 182, 458, 20))?;
        self.combo(TARGET, true, (182, 202, 458, 220))?;
        self.label("Override f&older (non-recursive)", (20, 234, 620, 20))?;
        self.edit("", RULE_FOLDER, (20, 254, 518, 26))?;
        self.button("Br&owse...", BROWSE_RULE, (548, 254, 92, 26))?;
        self.button("Add / &update rule", SET_RULE, (20, 288, 155, 28))?;
        self.button("&Remove selected", REMOVE_RULE, (185, 288, 155, 28))?;
        self.label(
            "Missing or empty overrides use the default folder.",
            (20, 322, 620, 20),
        )?;
        self.label("&Interval (minutes)", (20, 354, 180, 20))?;
        self.edit(
            &self.config.minutes.to_string(),
            INTERVAL,
            (208, 350, 72, 26),
        )?;
        self.label("Picture f&it", (320, 354, 90, 20))?;
        self.combo(FIT, false, (414, 350, 226, 140))?;
        for value in ["Fill", "Fit", "Stretch", "Center"] {
            self.add_string(FIT, CB_ADDSTRING, value);
        }
        self.send(
            FIT,
            CB_SETCURSEL,
            match self.config.fit {
                Fit::Fill => 0,
                Fit::Fit => 1,
                Fit::Stretch => 2,
                Fit::Center => 3,
            },
        );
        self.control(
            w!("BUTTON"),
            "Pause during &fullscreen",
            FULLSCREEN,
            WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            (20, 382, 300, 26),
        )?;
        self.control(
            w!("BUTTON"),
            "Start with &Windows",
            STARTUP,
            WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
            (330, 382, 310, 26),
        )?;
        self.send(
            FULLSCREEN,
            BM_SETCHECK,
            usize::from(self.config.fullscreen_pause),
        );
        self.send(STARTUP, BM_SETCHECK, usize::from(self.startup));
        self.label(
            if hotkey {
                "Ctrl+Win+R: registered"
            } else {
                "Ctrl+Win+R: unavailable / in use by another app"
            },
            (20, 414, 450, 20),
        )?;
        self.label(
            concat!("Stillshift ", env!("CARGO_PKG_VERSION")),
            (490, 414, 150, 20),
        )?;
        self.control(w!("STATIC"), "", STATUS, STATUS_STYLE, (20, 438, 620, 40))?;
        self.control(
            w!("BUTTON"),
            "OK",
            IDOK.0 as u16,
            WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
            (348, 484, 90, 30),
        )?;
        self.button("Cancel", IDCANCEL.0 as u16, (448, 484, 90, 30))?;
        self.button("&Apply", APPLY, (548, 484, 92, 30))?;
        self.targets();
        self.rules();
        self.place()?;
        let _ = SetFocus(Some(self.get(DEFAULT_FOLDER)));
        Ok(())
    }
    /// Size and scale the window for its monitor, keeping every control on screen.
    unsafe fn place(&mut self) -> Result<(), String> {
        let dpi = GetDpiForWindow(self.hwnd);
        let mut frame = RECT::default();
        AdjustWindowRectExForDpi(&mut frame, STYLE, false, WS_EX_CONTROLPARENT, dpi)
            .map_err(err)?;
        let mut current = RECT::default();
        GetWindowRect(self.hwnd, &mut current).map_err(err)?;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .ok()
        .map_err(err)?;
        let (window, layout_dpi) = fit_window(
            (current.left, current.top),
            (frame.right - frame.left, frame.bottom - frame.top),
            CONTENT,
            bounds(monitor.rcWork),
            dpi,
        );
        SetWindowPos(
            self.hwnd,
            None,
            window.left,
            window.top,
            window.right - window.left,
            window.bottom - window.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(err)?;
        self.layout(layout_dpi);
        set_window_icons(self.hwnd, dpi);
        Ok(())
    }
    unsafe fn layout(&mut self, dpi: u32) {
        let scale = |v: i32| scaled(v, dpi);
        let next = CreateFontW(
            -scale(14),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        for control in &self.controls {
            let (x, y, w, h) = control.rect;
            let _ = SetWindowPos(
                control.hwnd,
                None,
                scale(x),
                scale(y),
                scale(w),
                scale(h),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            SendMessageW(
                control.hwnd,
                WM_SETFONT,
                Some(WPARAM(next.0 as usize)),
                Some(LPARAM(1)),
            );
        }
        if !self.font.is_invalid() {
            let _ = DeleteObject(self.font.into());
        }
        self.font = next;
    }
    unsafe fn targets(&mut self) {
        self.send(TARGET, CB_RESETCONTENT, 0);
        if self.send(SCOPE, CB_GETCURSEL, 0) == 0 {
            for (_, name) in &self.monitors {
                self.add_string(TARGET, CB_ADDSTRING, name);
            }
        } else {
            let mut resolutions: Vec<_> = [
                "3840x2160",
                "2560x1440",
                "1920x1080",
                "1440x2560",
                "1080x1920",
            ]
            .into_iter()
            .map(str::to_string)
            .collect();
            resolutions.extend(self.config.resolutions.keys().map(|r| r.name()));
            resolutions.sort();
            resolutions.dedup();
            for resolution in resolutions {
                self.add_string(TARGET, CB_ADDSTRING, &resolution);
            }
        }
        self.send(TARGET, CB_SETCURSEL, usize::MAX);
        self.set_text(RULE_FOLDER, "");
        self.rule_fields = self.current_rule_fields();
    }
    unsafe fn rules(&mut self) {
        self.send(RULES, LB_RESETCONTENT, 0);
        self.rule_keys.clear();
        for (id, path) in &self.config.monitors {
            let name = self
                .monitors
                .iter()
                .find(|(key, _)| key == id)
                .map(|(_, name)| name.as_str())
                .unwrap_or("Disconnected monitor");
            self.add_string(
                RULES,
                LB_ADDSTRING,
                &format!("Monitor: {name}  —  {}", path.display()),
            );
            self.rule_keys.push(Rule::Monitor(id.clone()));
        }
        for (resolution, path) in &self.config.resolutions {
            self.add_string(
                RULES,
                LB_ADDSTRING,
                &format!("Resolution: {}  —  {}", resolution.name(), path.display()),
            );
            self.rule_keys.push(Rule::Resolution(*resolution));
        }
    }
    unsafe fn current_rule_fields(&self) -> (isize, String, String) {
        (
            self.send(SCOPE, CB_GETCURSEL, 0),
            self.text(TARGET),
            self.text(RULE_FOLDER),
        )
    }
    unsafe fn select_rule(&mut self) {
        let index = self.send(RULES, LB_GETCURSEL, 0);
        if index < 0 {
            return;
        }
        if let Some(rule) = self.rule_keys.get(index as usize).cloned() {
            match &rule {
                Rule::Monitor(id) => {
                    self.send(SCOPE, CB_SETCURSEL, 0);
                    self.targets();
                    if let Some(index) = self.monitors.iter().position(|(key, _)| key == id) {
                        self.send(TARGET, CB_SETCURSEL, index);
                    }
                    self.set_text(RULE_FOLDER, &self.config.monitors[id].display().to_string());
                }
                Rule::Resolution(resolution) => {
                    self.send(SCOPE, CB_SETCURSEL, 1);
                    self.targets();
                    self.set_text(TARGET, &resolution.name());
                    self.set_text(
                        RULE_FOLDER,
                        &self.config.resolutions[resolution].display().to_string(),
                    );
                }
            }
            self.rule_fields = self.current_rule_fields();
        }
    }
    unsafe fn update_rule(&mut self) -> Result<(), String> {
        let path = PathBuf::from(self.text(RULE_FOLDER));
        if path.as_os_str().is_empty() {
            return Err("Choose a folder for this override rule".into());
        }
        new_folder(&path)?;
        if self.send(SCOPE, CB_GETCURSEL, 0) == 0 {
            let target = self.text(TARGET);
            let (id, _) = self
                .monitors
                .iter()
                .find(|(_, name)| *name == target)
                .ok_or("Choose a monitor from the list")?;
            self.config.monitors.insert(id.clone(), path);
        } else {
            let resolution = Resolution::parse(&self.text(TARGET))?;
            self.config.resolutions.insert(resolution, path);
        }
        self.rules();
        self.rule_fields = self.current_rule_fields();
        self.set_text(STATUS, "Rule staged. Choose Apply or OK to save.");
        Ok(())
    }
    unsafe fn apply(&mut self, close: bool) -> Result<(), String> {
        if self.applying.is_some() {
            return Ok(());
        }
        if self.current_rule_fields() != self.rule_fields {
            self.update_rule()?;
        }
        let mut config = self.config.clone();
        config.folder = self.text(DEFAULT_FOLDER).into();
        config.minutes = self
            .text(INTERVAL)
            .parse::<u32>()
            .ok()
            .filter(|v| (1..=10080).contains(v))
            .ok_or("Interval must be 1..10080 minutes")?;
        config.fit = match self.send(FIT, CB_GETCURSEL, 0) {
            0 => Fit::Fill,
            1 => Fit::Fit,
            2 => Fit::Stretch,
            3 => Fit::Center,
            _ => return Err("Choose a picture fit".into()),
        };
        config.fullscreen_pause = self.send(FULLSCREEN, BM_GETCHECK, 0) == 1;
        let startup = self.send(STARTUP, BM_GETCHECK, 0) == 1;
        let bytes = encode_settings_request(
            self.token,
            &SettingsRequest {
                snapshot: self.snapshot.clone(),
                edited: config.clone(),
                startup: (startup != self.startup).then_some(startup),
            },
        )?;
        let packet = COPYDATASTRUCT {
            dwData: SETTINGS_DATA,
            cbData: bytes.len() as u32,
            lpData: bytes.as_ptr().cast_mut().cast(),
        };
        let mut accepted = 0;
        if SendMessageTimeoutW(
            self.owner,
            WM_COPYDATA,
            WPARAM(self.hwnd.0 as usize),
            LPARAM((&packet as *const COPYDATASTRUCT) as isize),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            5000,
            Some(&mut accepted),
        )
        .0 == 0
            || accepted == 0
        {
            return Err(
                "The running app did not accept settings. Close and reopen Settings.".into(),
            );
        }
        self.close_after_apply = close;
        self.applying = Some((config, startup));
        self.set_text(STATUS, "Applying...");
        Ok(())
    }
    unsafe fn command(&mut self, id: u16, notification: u16) -> Result<(), String> {
        match id {
            x if x == IDCANCEL.0 as u16 => {
                let _ = DestroyWindow(self.hwnd);
            }
            x if x == IDOK.0 as u16 => self.apply(true)?,
            APPLY => self.apply(false)?,
            BROWSE_DEFAULT | BROWSE_RULE => {
                if let Some(path) = choose_folder(Some(self.hwnd))? {
                    self.set_text(
                        if id == BROWSE_DEFAULT {
                            DEFAULT_FOLDER
                        } else {
                            RULE_FOLDER
                        },
                        &path.display().to_string(),
                    );
                }
            }
            SCOPE
                if notification == CBN_SELCHANGE as u16
                    && self.send(SCOPE, CB_GETCURSEL, 0) != self.rule_fields.0 =>
            {
                self.targets()
            }
            RULES if notification == LBN_SELCHANGE as u16 => self.select_rule(),
            SET_RULE => self.update_rule()?,
            REMOVE_RULE => {
                let index = self.send(RULES, LB_GETCURSEL, 0);
                if index >= 0 {
                    if let Some(rule) = self.rule_keys.get(index as usize) {
                        match rule {
                            Rule::Monitor(id) => {
                                self.config.monitors.remove(id);
                            }
                            Rule::Resolution(r) => {
                                self.config.resolutions.remove(r);
                            }
                        }
                    }
                    self.rules();
                    self.targets();
                    self.set_text(STATUS, "Rule removed. Choose Apply or OK to save.");
                }
            }
            _ => (),
        }
        Ok(())
    }
}
enum UiEvent {
    Command(u16, u16),
    /// Whether the settings were saved, and an error to show.
    Applied(bool, String),
    Dpi,
    Close,
}
static UI_EVENTS: Mutex<Vec<UiEvent>> = Mutex::new(Vec::new());
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let event = match msg {
        WM_COMMAND => Some(UiEvent::Command(wp.0 as u16, (wp.0 >> 16) as u16)),
        WM_COPYDATA if lp.0 != 0 => {
            let packet = &*(lp.0 as *const COPYDATASTRUCT);
            if packet.dwData == SETTINGS_DATA
                && packet.cbData >= 4
                && packet.cbData < 131072
                && packet.cbData % 2 == 0
                && !packet.lpData.is_null()
            {
                let text = std::slice::from_raw_parts(
                    packet.lpData.cast::<u16>(),
                    packet.cbData as usize / 2,
                );
                if let Ok(mut events) = UI_EVENTS.lock() {
                    events.push(UiEvent::Applied(
                        text[0] != 0,
                        String::from_utf16_lossy(&text[1..text.len() - 1]),
                    ));
                }
                // Sent messages can run inside GetMessage without making it return.
                let _ = PostMessageW(Some(hwnd), UI_WAKE, WPARAM(0), LPARAM(0));
                return LRESULT(1);
            }
            None
        }
        WM_DPICHANGED => Some(UiEvent::Dpi),
        WM_CLOSE => Some(UiEvent::Close),
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        // IsDialogMessage uses the standard dialog default-button contract.
        DM_GETDEFID => return LRESULT(0x534b0000 | IDOK.0 as isize),
        _ => None,
    };
    if let Some(event) = event {
        if let Ok(mut events) = UI_EVENTS.lock() {
            events.push(event);
        }
        let _ = PostMessageW(Some(hwnd), UI_WAKE, WPARAM(0), LPARAM(0));
        LRESULT(0)
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}
pub(super) unsafe fn run(owner: HWND, token: u64, hotkey: bool) -> Result<(), String> {
    // Resolve in the temporary editor only: the resident need not map comctl32.
    let controls =
        LoadLibraryExW(w!("comctl32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(err)?;
    let init = GetProcAddress(controls, windows::core::s!("InitCommonControlsEx"))
        .ok_or("Common Controls initialization is unavailable")?;
    let init: unsafe extern "system" fn(*const INITCOMMONCONTROLSEX) -> BOOL =
        std::mem::transmute(init);
    init(&INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_STANDARD_CLASSES,
    })
    .ok()
    .map_err(err)?;
    let _com = Com::new()?;
    let config = load()?;
    let mut names = Vec::new();
    if let Ok(wall) = desktop() {
        for (id, rect) in monitors(&wall)? {
            let id = id.path().to_string_lossy().to_string();
            let name = format!("{} — {}", friendly_monitor(&id), resolution(rect).name());
            // Include ordinal to distinguish two identical panels without exposing paths.
            names.push((id, format!("{}: {name}", names.len() + 1)));
        }
    }
    for id in config.monitors.keys() {
        if !names.iter().any(|(key, _)| key == id) {
            names.push((
                id.clone(),
                format!("Disconnected monitor {}", names.len() + 1),
            ));
        }
    }
    let mut editor = Box::new(Editor {
        owner,
        token,
        hwnd: HWND::default(),
        snapshot: config.clone(),
        startup: startup_enabled(),
        config,
        monitors: names,
        rule_keys: Vec::new(),
        controls: Vec::new(),
        font: HFONT::default(),
        close_after_apply: false,
        rule_fields: Default::default(),
        applying: None,
    });
    let module = GetModuleHandleW(None).map_err(err)?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: module.into(),
        lpszClassName: SETTINGS_CLASS,
        hCursor: LoadCursorW(None, IDC_ARROW).map_err(err)?,
        hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(err(windows::core::Error::from_thread()));
    }
    let hwnd = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        SETTINGS_CLASS,
        w!("Stillshift Settings"),
        STYLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        660,
        660,
        None,
        None,
        Some(module.into()),
        None,
    )
    .map_err(err)?;
    editor.hwnd = hwnd;
    editor.init(hotkey)?;
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let mut msg = MSG::default();
    loop {
        let result = GetMessageW(&mut msg, None, 0, 0).0;
        if result == -1 {
            return Err(err(windows::core::Error::from_thread()));
        }
        if result == 0 {
            break;
        }
        if !IsDialogMessageW(hwnd, &msg).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let events = UI_EVENTS
            .lock()
            .map(|mut events| std::mem::take(&mut *events))
            .map_err(err)?;
        for event in events {
            match event {
                UiEvent::Command(id, notification) => {
                    if let Err(e) = editor.command(id, notification) {
                        editor.set_text(STATUS, &e);
                    }
                }
                UiEvent::Applied(saved, text) => {
                    if let Some(applied) = editor.applying.take().filter(|_| saved) {
                        (editor.snapshot, editor.startup) = applied;
                    }
                    if text.is_empty() && editor.close_after_apply {
                        let _ = DestroyWindow(hwnd);
                    } else {
                        editor.set_text(
                            STATUS,
                            if text.is_empty() {
                                "Settings applied."
                            } else {
                                &text
                            },
                        );
                    }
                }
                UiEvent::Dpi => {
                    let _ = editor.place();
                }
                UiEvent::Close => {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
    }
    if !editor.font.is_invalid() {
        let _ = DeleteObject(editor.font.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_rule_fields_entered_by_the_user_are_pending() {
        unsafe {
            let folder = std::env::temp_dir();
            let mut config = Config::default();
            config.monitors.insert("fixture".into(), folder.clone());
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(GetModuleHandleW(None).unwrap().into()),
                None,
            )
            .unwrap();
            let mut editor = Editor {
                owner: HWND::default(),
                token: 0,
                hwnd,
                snapshot: config.clone(),
                startup: false,
                config,
                monitors: vec![("fixture".into(), "1: Fixture".into())],
                rule_keys: Vec::new(),
                controls: Vec::new(),
                font: HFONT::default(),
                close_after_apply: false,
                rule_fields: Default::default(),
                applying: None,
            };
            let none = (0, 0, 0, 0);
            editor.control(w!("LISTBOX"), "", RULES, 0, none).unwrap();
            editor.combo(SCOPE, false, none).unwrap();
            editor.add_string(SCOPE, CB_ADDSTRING, "Monitor");
            editor.add_string(SCOPE, CB_ADDSTRING, "Resolution");
            editor.send(SCOPE, CB_SETCURSEL, 0);
            editor.combo(TARGET, true, none).unwrap();
            editor.edit("", RULE_FOLDER, none).unwrap();
            editor.targets();
            editor.rules();
            assert_eq!(editor.text(TARGET), "");

            editor.send(RULES, LB_SETCURSEL, 0);
            editor.command(RULES, LBN_SELCHANGE as u16).unwrap();
            assert_eq!(editor.text(TARGET), "1: Fixture");
            assert_eq!(editor.text(RULE_FOLDER), folder.display().to_string());

            editor.send(SCOPE, CB_SETCURSEL, 1);
            editor.command(SCOPE, CBN_SELCHANGE as u16).unwrap();
            assert_eq!(editor.text(TARGET), "");
            assert_eq!(editor.text(RULE_FOLDER), "");
            // The fixture has no interval field, so apply stops there once rules are accepted.
            let accepted = "Interval must be 1..10080 minutes";
            assert_eq!(editor.apply(true).unwrap_err(), accepted);
            assert!(editor.config.resolutions.is_empty());

            editor.set_text(TARGET, "1920x1080");
            let message = editor.apply(true).unwrap_err();
            assert_eq!(message, "Choose a folder for this override rule");
            editor.set_text(RULE_FOLDER, &folder.display().to_string());
            assert_eq!(editor.apply(true).unwrap_err(), accepted);
            assert_eq!(editor.config.resolutions.len(), 1);
            DestroyWindow(hwnd).unwrap();
        }
    }
    #[test]
    fn sent_editor_commands_wake_the_message_loop_without_visible_ui() {
        unsafe {
            let module = GetModuleHandleW(None).unwrap();
            let class_name = w!("Stillshift.Settings.EventsTest");
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class_name,
                w!(""),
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
            .unwrap();
            UI_EVENTS.lock().unwrap().clear();
            SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(APPLY as usize)), None);
            let mut msg = MSG::default();
            assert!(PeekMessageW(&mut msg, Some(hwnd), UI_WAKE, UI_WAKE, PM_REMOVE).as_bool());
            assert_eq!(msg.message, UI_WAKE);
            assert!(matches!(
                UI_EVENTS.lock().unwrap().pop(),
                Some(UiEvent::Command(APPLY, 0))
            ));
            let text = [1u16, 0];
            let packet = COPYDATASTRUCT {
                dwData: SETTINGS_DATA,
                cbData: (text.len() * 2) as u32,
                lpData: text.as_ptr().cast_mut().cast(),
            };
            assert_eq!(
                SendMessageW(
                    hwnd,
                    WM_COPYDATA,
                    None,
                    Some(LPARAM((&packet as *const COPYDATASTRUCT) as isize))
                ),
                LRESULT(1)
            );
            assert!(PeekMessageW(&mut msg, Some(hwnd), UI_WAKE, UI_WAKE, PM_REMOVE).as_bool());
            assert!(
                matches!(UI_EVENTS.lock().unwrap().pop(),Some(UiEvent::Applied(true, text)) if text.is_empty())
            );
            DestroyWindow(hwnd).unwrap();
            UnregisterClassW(class_name, Some(module.into())).unwrap();
        }
    }
}
