use std::{
    collections::HashMap,
    io,
    mem::size_of,
    path::PathBuf,
    ptr,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use winbind_skin::app_rules::same_executable;
use windows_sys::{
    Win32::{
        Foundation::{ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
            Shell::{
                ABM_ACTIVATE, ABM_GETSTATE, ABM_SETSTATE, ABM_WINDOWPOSCHANGED, ABN_POSCHANGED,
                ABS_AUTOHIDE, SHAppBarMessage,
            },
            WindowsAndMessaging::*,
        },
    },
    w,
};

use super::paint::{Bitmap, Icon, Layout, Target};
use super::work_area::{APPBAR_NOTIFY, WORK_AREA_CHANGED, WorkArea, appbar_data, taskbar_window};
use crate::{theme::open_in_shell, window_skin::executable_path};

const CLASS: *const u16 = w!("WinBind.Dock");
const REFRESH: Duration = Duration::from_millis(450);

pub fn taskbar_auto_hide(set: Option<bool>) -> io::Result<bool> {
    let taskbar = taskbar_window();
    if taskbar.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "找不到 Windows 工作列。",
        ));
    }
    let mut data = appbar_data(taskbar);
    let mut state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
    if let Some(enabled) = set {
        if enabled {
            state |= ABS_AUTOHIDE as usize;
        } else {
            state &= !(ABS_AUTOHIDE as usize);
        }
        data.lParam = state as LPARAM;
        if unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) } == 0 {
            return Err(io::Error::last_os_error());
        }
        state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
        if (state & ABS_AUTOHIDE as usize != 0) != enabled {
            return Err(io::Error::other("Windows 尚未套用自動隱藏設定。"));
        }
    }
    Ok(state & ABS_AUTOHIDE as usize != 0)
}

pub struct Dock {
    handle: usize,
    pins: Sender<Vec<PathBuf>>,
    errors: Receiver<String>,
    thread: Option<JoinHandle<()>>,
}

impl Dock {
    pub fn start(
        initial_pins: Vec<PathBuf>,
        on_error: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (pins, updates) = mpsc::channel();
        let (report, errors) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("winbind-dock".into())
            .spawn(move || match create_window() {
                Ok(window) => {
                    if ready.send(Ok(window as usize)).is_ok() {
                        let mut runtime = Runtime::new(window, initial_pins);
                        runtime.run(updates, |error| {
                            let _ = report.send(error);
                            on_error();
                        });
                    }
                    unsafe { DestroyWindow(window) };
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            })?;
        let handle = started.recv().map_err(io::Error::other)??;
        Ok(Self {
            handle,
            pins,
            errors,
            thread: Some(thread),
        })
    }

    pub fn set_pins(&self, pins: Vec<PathBuf>) {
        let _ = self.pins.send(pins);
    }

    pub fn take_error(&self) -> Option<String> {
        self.errors.try_iter().last()
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.handle as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn create_window() -> io::Result<HWND> {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_CLASS_ALREADY_EXISTS as i32) {
                return Err(error);
            }
        }
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            CLASS,
            w!("WinBind Dock"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        );
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        if SetTimer(window, 1, 35, None) == 0 {
            let error = io::Error::last_os_error();
            DestroyWindow(window);
            return Err(error);
        }
        Ok(window)
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_CLOSE => {
            unsafe {
                EndMenu();
                PostQuitMessage(0);
            }
            0
        }
        APPBAR_NOTIFY if wparam == ABN_POSCHANGED as WPARAM => {
            unsafe { PostMessageW(window, WORK_AREA_CHANGED, 0, 0) };
            0
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => unsafe {
            PostMessageW(window, WORK_AREA_CHANGED, 0, 0);
            DefWindowProcW(window, msg, wparam, lparam)
        },
        WM_ACTIVATE => {
            unsafe { SHAppBarMessage(ABM_ACTIVATE, &mut appbar_data(window)) };
            unsafe { DefWindowProcW(window, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(window, msg, wparam, lparam) },
    }
}

struct AppWindow {
    handle: HWND,
    pid: u32,
    title: String,
}

struct App {
    path: PathBuf,
    windows: Vec<AppWindow>,
    launchable: bool,
}

impl App {
    fn new(path: PathBuf, launchable: bool) -> Self {
        Self {
            path,
            windows: Vec::new(),
            launchable,
        }
    }

    fn active(&self, foreground: HWND) -> bool {
        self.windows
            .iter()
            .any(|window| window.handle == foreground)
    }
}

struct Runtime {
    window: HWND,
    work_area: WorkArea,
    reflow: bool,
    pins: Vec<PathBuf>,
    apps: Vec<App>,
    icons: HashMap<PathBuf, Option<Icon>>,
    surface: Option<Bitmap>,
    layout: Option<Layout>,
    hovered: Option<i32>,
    pressed: Option<(Target, Option<PathBuf>)>,
    offset: usize,
    foreground: HWND,
    fullscreen: bool,
    visible: bool,
    dirty: bool,
    next_scan: Instant,
    last_draw_error: Option<String>,
    wheel_delta: i32,
}

impl Runtime {
    fn new(window: HWND, pins: Vec<PathBuf>) -> Self {
        Self {
            window,
            work_area: WorkArea::new(window),
            reflow: true,
            pins,
            apps: Vec::new(),
            icons: HashMap::new(),
            surface: None,
            layout: None,
            hovered: None,
            pressed: None,
            offset: 0,
            foreground: ptr::null_mut(),
            fullscreen: false,
            visible: false,
            dirty: true,
            next_scan: Instant::now(),
            last_draw_error: None,
            wheel_delta: 0,
        }
    }

    fn run(&mut self, updates: Receiver<Vec<PathBuf>>, report: impl Fn(String)) {
        let mut msg = MSG::default();
        loop {
            match unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } {
                0 => break,
                -1 => {
                    report(format!("Dock 訊息處理失敗。{}", io::Error::last_os_error()));
                    break;
                }
                _ => {}
            }
            let result = match msg.message {
                WORK_AREA_CHANGED if msg.hwnd == self.window => {
                    self.reflow = true;
                    Ok(())
                }
                WM_TIMER if msg.hwnd == self.window => {
                    if let Some(pins) = updates.try_iter().last() {
                        self.pins = pins;
                        self.next_scan = Instant::now();
                    }
                    match self.tick() {
                        Ok(()) => self.last_draw_error = None,
                        Err(error) => {
                            let error = format!("無法顯示 Dock。{error}");
                            if self.last_draw_error.as_ref() != Some(&error) {
                                report(error.clone());
                                self.last_draw_error = Some(error);
                            }
                        }
                    }
                    continue;
                }
                WM_LBUTTONDOWN if msg.hwnd == self.window => {
                    self.pressed = self
                        .hit(msg.pt)
                        .map(|target| (target, self.target_path(target)));
                    Ok(())
                }
                WM_LBUTTONUP if msg.hwnd == self.window => {
                    let pressed = self.pressed.take();
                    if let Some(target) = self.hit(msg.pt)
                        && pressed == Some((target, self.target_path(target)))
                    {
                        self.click(target)
                    } else {
                        Ok(())
                    }
                }
                WM_RBUTTONUP if msg.hwnd == self.window => {
                    if let Some(Target::App(index)) = self.hit(msg.pt)
                        && let Some(app) = self.apps.get(index)
                    {
                        show_menu(self.window, msg.pt, app)
                    } else {
                        Ok(())
                    }
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL if msg.hwnd == self.window => {
                    let delta = ((msg.wParam >> 16) as i16) as i32;
                    self.scroll(if msg.message == WM_MOUSEWHEEL {
                        -delta
                    } else {
                        delta
                    });
                    Ok(())
                }
                _ => {
                    unsafe { DispatchMessageW(&msg) };
                    Ok(())
                }
            };
            if let Err(error) = result {
                report(error.to_string());
            }
        }
    }

    fn tick(&mut self) -> io::Result<()> {
        let now = Instant::now();
        let scan = now >= self.next_scan;
        if scan {
            self.refresh();
            self.next_scan = now + REFRESH;
        }
        let foreground = unsafe { GetForegroundWindow() };
        let Some((unreserved_area, screen)) = primary_display() else {
            self.work_area.clear();
            self.set_visible(false);
            return Ok(());
        };
        if foreground != self.foreground || scan {
            self.dirty |= self.foreground != foreground;
            self.foreground = foreground;
            self.fullscreen = is_fullscreen(foreground, screen);
        }
        if self.apps.is_empty() {
            self.work_area.clear();
            self.set_visible(false);
            return Ok(());
        }
        let dpi = unsafe { GetDpiForWindow(self.window) };
        if scan || self.reflow {
            self.work_area.update(screen, Layout::reserved_height(dpi));
            self.reflow = false;
        }
        if self.fullscreen {
            self.set_visible(false);
            return Ok(());
        }
        let work_area = self.work_area.band().unwrap_or(unreserved_area);
        let layout = Layout::new(work_area, dpi, self.apps.len(), self.offset);
        let moved = self.layout.is_none_or(|previous| {
            previous.origin != layout.origin
                || previous.width != layout.width
                || previous.height != layout.height
        });
        self.offset = layout.first;
        let mut cursor = POINT::default();
        let hovering =
            unsafe { GetCursorPos(&mut cursor) != 0 && WindowFromPoint(cursor) == self.window };
        let x = cursor.x - layout.origin.0;
        let y = cursor.y - layout.origin.1;
        let hovered =
            (hovering && matches!(layout.target(x, y), Some(Target::App(_)))).then_some(x);
        if self.dirty || self.layout != Some(layout) || self.hovered != hovered {
            if !self
                .surface
                .as_ref()
                .is_some_and(|surface| surface.fits(layout))
            {
                self.surface = Some(Bitmap::new(layout.width, layout.height)?);
            }
            let icons = &mut self.icons;
            let on_screen = &self.apps[layout.first..layout.end];
            for app in on_screen {
                if !icons.contains_key(&app.path) {
                    icons.insert(app.path.clone(), Icon::load(&app.path));
                }
            }
            self.surface.as_mut().unwrap().draw(
                self.window,
                layout,
                hovered,
                on_screen.iter().map(|app| {
                    (
                        icons.get(&app.path).and_then(Option::as_ref),
                        !app.windows.is_empty(),
                        app.active(foreground),
                    )
                }),
            )?;
            self.layout = Some(layout);
            self.hovered = hovered;
            self.dirty = false;
        }
        self.set_visible(true);
        if moved && self.work_area.band().is_some() {
            unsafe { SHAppBarMessage(ABM_WINDOWPOSCHANGED, &mut appbar_data(self.window)) };
        }
        Ok(())
    }

    fn refresh(&mut self) {
        let apps = scan_apps(&self.pins);
        self.dirty |= self.apps.len() != apps.len()
            || self.apps.iter().zip(&apps).any(|(before, after)| {
                before.path != after.path
                    || before.windows.is_empty() != after.windows.is_empty()
                    || before.active(self.foreground) != after.active(self.foreground)
            });
        self.icons
            .retain(|path, _| apps.iter().any(|app| &app.path == path));
        self.apps = apps;
    }

    fn set_visible(&mut self, visible: bool) {
        if visible != self.visible {
            unsafe {
                SetWindowPos(
                    self.window,
                    ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOACTIVATE
                        | SWP_NOZORDER
                        | if visible {
                            SWP_SHOWWINDOW
                        } else {
                            SWP_HIDEWINDOW
                        },
                );
            }
            self.visible = visible;
        }
    }

    fn hit(&self, point: POINT) -> Option<Target> {
        let layout = self.layout?;
        layout.target(point.x - layout.origin.0, point.y - layout.origin.1)
    }

    fn target_path(&self, target: Target) -> Option<PathBuf> {
        match target {
            Target::App(index) => self.apps.get(index).map(|app| app.path.clone()),
            _ => None,
        }
    }

    fn click(&mut self, target: Target) -> crate::theme::Result<()> {
        match target {
            Target::Previous => self.offset = self.offset.saturating_sub(1),
            Target::Next => self.offset += 1,
            Target::App(index) => {
                if let Some(app) = self.apps.get(index) {
                    if let Some(window) = app.windows.first() {
                        let foreground = unsafe { GetForegroundWindow() };
                        let active = app
                            .windows
                            .iter()
                            .find(|window| window.handle == foreground);
                        select_window(active.unwrap_or(window), active.is_some());
                    } else if app.launchable {
                        open_in_shell(app.path.as_os_str())?;
                    }
                }
            }
        }
        Ok(())
    }

    fn scroll(&mut self, delta: i32) {
        let Some(layout) = self.layout else { return };
        self.wheel_delta += delta;
        let steps = self.wheel_delta / 120;
        self.wheel_delta %= 120;
        let max_offset = layout.total - (layout.end - layout.first);
        self.offset = self
            .offset
            .saturating_add_signed(steps as isize)
            .min(max_offset);
    }
}

fn primary_display() -> Option<(RECT, RECT)> {
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then_some((info.rcWork, info.rcMonitor))
}

fn is_fullscreen(window: HWND, screen: RECT) -> bool {
    if window.is_null() || unsafe { window == GetShellWindow() || IsZoomed(window) != 0 } {
        return false;
    }
    let mut class = [0; 64];
    let len = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) } as usize;
    if String::from_utf16_lossy(&class[..len]) == "WorkerW" {
        return false;
    }
    let mut bounds = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut bounds as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) < 0
            && GetWindowRect(window, &mut bounds) == 0
        {
            return false;
        }
    }
    bounds.left <= screen.left
        && bounds.top <= screen.top
        && bounds.right >= screen.right
        && bounds.bottom >= screen.bottom
}

#[derive(Default)]
struct Scan {
    windows: Vec<(PathBuf, AppWindow, bool)>,
    paths: HashMap<u32, Option<PathBuf>>,
    buffer: Vec<u16>,
}

fn scan_apps(pins: &[PathBuf]) -> Vec<App> {
    let mut scan = Scan::default();
    unsafe { EnumWindows(Some(scan_window), (&mut scan as *mut Scan) as LPARAM) };
    let mut apps: Vec<App> = Vec::new();
    for path in pins {
        if path.is_absolute()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            && !apps.iter().any(|app| same_executable(&app.path, path))
        {
            apps.push(App::new(path.clone(), true));
        }
    }
    let pin_count = apps.len();
    for (path, window, launchable) in scan.windows {
        if let Some(app) = apps
            .iter_mut()
            .find(|app| same_executable(&app.path, &path))
        {
            app.windows.push(window);
        } else {
            let mut app = App::new(path, launchable);
            app.windows.push(window);
            apps.push(app);
        }
    }
    apps[pin_count..].sort_by(|left, right| {
        left.path
            .file_name()
            .cmp(&right.path.file_name())
            .then_with(|| left.path.cmp(&right.path))
    });
    apps
}

unsafe extern "system" fn scan_window(window: HWND, data: LPARAM) -> i32 {
    let mut pid = 0;
    let mut title = [0u16; 512];
    let len = unsafe {
        if IsWindowVisible(window) == 0 || window == GetShellWindow() {
            return 1;
        }
        let styles = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if styles & WS_EX_APPWINDOW == 0
            && (styles & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0
                || !GetWindow(window, GW_OWNER).is_null())
        {
            return 1;
        }
        GetWindowThreadProcessId(window, &mut pid);
        GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32)
    };
    if pid == 0 || len == 0 {
        return 1;
    }
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    if cloaked != 0 {
        return 1;
    }
    let scan = unsafe { &mut *(data as *mut Scan) };
    let Some(path) = scan
        .paths
        .entry(pid)
        .or_insert_with(|| executable_path(pid, &mut scan.buffer))
        .clone()
    else {
        return 1;
    };
    let hosted = path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("ApplicationFrameHost.exe"));
    let path = if hosted {
        let mut child = (pid, 0u32);
        unsafe {
            EnumChildWindows(
                window,
                Some(find_app_child),
                (&mut child as *mut (u32, u32)) as LPARAM,
            )
        };
        let Some(path) = scan
            .paths
            .entry(child.1)
            .or_insert_with(|| executable_path(child.1, &mut scan.buffer))
            .clone()
        else {
            return 1;
        };
        path
    } else {
        path
    };
    let title = String::from_utf16_lossy(&title[..len as usize]);
    scan.windows.push((
        path,
        AppWindow {
            handle: window,
            pid,
            title,
        },
        !hosted,
    ));
    1
}

unsafe extern "system" fn find_app_child(window: HWND, data: LPARAM) -> i32 {
    let state = unsafe { &mut *(data as *mut (u32, u32)) };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid != 0 && pid != state.0 {
        state.1 = pid;
        return 0;
    }
    1
}

fn select_window(window: &AppWindow, minimize: bool) {
    unsafe {
        let mut pid = 0;
        if GetWindowThreadProcessId(window.handle, &mut pid) == 0 || pid != window.pid {
            return;
        }
        if minimize {
            ShowWindowAsync(window.handle, SW_MINIMIZE);
        } else {
            if IsIconic(window.handle) != 0 {
                ShowWindowAsync(window.handle, SW_RESTORE);
            }
            let popup = GetLastActivePopup(window.handle);
            let target = if popup.is_null() || IsWindowVisible(popup) == 0 {
                window.handle
            } else {
                popup
            };
            SetForegroundWindow(target);
        }
    }
}

fn show_menu(owner: HWND, point: POINT, app: &App) -> crate::theme::Result<()> {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    for (index, window) in app.windows.iter().enumerate() {
        let title: String = window.title.chars().take(100).collect();
        let label: Vec<u16> = title
            .replace('&', "&&")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe { AppendMenuW(menu, MF_STRING, index + 1, label.as_ptr()) };
    }
    let launch_id = app.windows.len() + 1;
    if app.launchable {
        if !app.windows.is_empty() {
            unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null()) };
        }
        unsafe { AppendMenuW(menu, MF_STRING, launch_id, w!("開啟應用程式")) };
    }
    let command = unsafe {
        // The menu owner must be foreground for the menu to dismiss on outside clicks.
        let previous = GetForegroundWindow();
        SetForegroundWindow(owner);
        let selected = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            owner,
            ptr::null(),
        );
        DestroyMenu(menu);
        if GetForegroundWindow() == owner && !previous.is_null() {
            SetForegroundWindow(previous);
        }
        selected as usize
    };
    if command == launch_id && app.launchable {
        open_in_shell(app.path.as_os_str())?;
    } else if let Some(window) = command
        .checked_sub(1)
        .and_then(|index| app.windows.get(index))
    {
        select_window(window, false);
    }
    Ok(())
}
