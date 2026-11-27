use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
};

use winbind_skin::app_rules::{self, AppRules, CONTROL_STATUS, Scope};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM},
    Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmGetWindowAttribute,
        DwmSetWindowAttribute,
    },
    System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GA_ROOTOWNER, GWL_STYLE, GetAncestor, GetPropW, GetWindowLongW,
        GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, WS_CAPTION,
    },
};

use crate::{caption_skin::CaptionSkins, list_skin::ListSkins};

const ATTRIBUTES: [i32; 3] = [DWMWA_CAPTION_COLOR, DWMWA_BORDER_COLOR, DWMWA_TEXT_COLOR];
const COLOR_DEFAULT: u32 = u32::MAX;

struct AppWindow {
    handle: HWND,
    pid: u32,
    listed: bool,
    info: WindowInfo,
}

#[derive(Clone, PartialEq)]
pub struct WindowInfo {
    pub executable: PathBuf,
    pub title: String,
    pub status: &'static str,
}

#[derive(Default)]
pub struct AppWindows {
    applied: HashMap<HWND, AppliedFrame>,
    lists: ListSkins,
    captions: CaptionSkins,
}

struct AppliedFrame {
    pid: u32,
    colors: [Option<u32>; 3],
    previous: [Option<u32>; 3],
}

impl AppWindows {
    pub fn has_pending_lists(&self) -> bool {
        self.lists.has_applied()
    }

    pub fn update_captions(&mut self) {
        self.captions.update();
    }

    pub fn has_visible_captions(&self) -> bool {
        self.captions.has_visible_overlay()
    }

    pub fn refresh(&mut self, rules: &AppRules) -> Vec<WindowInfo> {
        let high_contrast = rules.enabled && app_rules::high_contrast();
        let mut scan = WindowScan {
            retro: rules.enabled && rules.retro_captions && !high_contrast,
            ..Default::default()
        };
        unsafe {
            EnumWindows(Some(collect_window), &mut scan as *mut WindowScan as LPARAM);
        }
        let mut active_frames = HashSet::new();
        let mut active_lists = HashSet::new();
        let mut active_captions = HashSet::new();
        for window in &mut scan.windows {
            let rule = rules.for_executable(&window.info.executable);
            let excluded = rule.is_some_and(|rule| rule.scope == Scope::Excluded);
            let retro = scan.retro && !excluded;
            let coverage = if retro {
                active_captions.insert(window.handle);
                self.captions
                    .sync(window.handle, window.pid, &window.info.title)
            } else {
                None
            };
            let colors = coverage
                .and_then(|coverage| coverage.frame_colors())
                .or_else(|| {
                    rule.filter(|_| window.listed && rules.enabled && !high_contrast && !excluded)
                        .map(|rule| rule.skin.colors().map(Some))
                });
            let frame = colors.is_some_and(|colors| {
                active_frames.insert(window.handle);
                self.apply_frame(window.handle, window.pid, colors)
            });
            if !window.listed {
                continue;
            }
            let controls = if !high_contrast && let Some(skin) = rules.control_skin(rule) {
                let list = self
                    .lists
                    .apply(window.handle, window.pid, skin, &mut active_lists);
                let plugin = unsafe { GetPropW(window.handle, CONTROL_STATUS) as usize };
                plugin | (usize::from(list) << 1)
            } else {
                0
            };
            let Some(rule) = rule else {
                window.info.status = match (coverage, controls & 6) {
                    (Some(_), 6) => "白金框架、按鈕及清單",
                    (Some(_), 4) => "白金框架及按鈕",
                    (Some(_), 2) => "白金框架及清單",
                    (Some(coverage), _) => coverage.label(),
                    (None, 6) => "白金按鈕及清單",
                    (None, 4) => "白金按鈕",
                    (None, 2) => "白金清單",
                    (None, _) if retro => "目前無相容的外框或控制項",
                    (None, _) if rules.enabled && rules.retro_captions && high_contrast => {
                        "高對比模式，已暫停"
                    }
                    _ => "未設定",
                };
                continue;
            };
            window.info.status = if rule.scope == Scope::Excluded {
                "已排除"
            } else if !rules.enabled {
                "已停用"
            } else if high_contrast {
                "高對比模式，已暫停"
            } else {
                match (coverage.is_some() || frame, controls & 6) {
                    (true, 6) => "框架、按鈕及清單",
                    (true, 4) => "框架及按鈕",
                    (true, 2) => "框架及清單",
                    (true, _) => coverage.map_or("視窗框架", |coverage| coverage.label()),
                    (false, 6) => "按鈕及清單",
                    (false, 4) => "按鈕",
                    (false, 2) => "清單",
                    (false, _) if controls & 1 != 0 => "等待相容控制項",
                    (false, _) if rule.scope == Scope::Controls => "目前無可套用的框架或控制項",
                    (false, _) => "視窗框架不可套用",
                }
            };
        }
        self.captions.retain(&active_captions);
        self.applied.retain(|&handle, frame| {
            if active_frames.contains(&handle) {
                return true;
            }
            if is_same_window(handle, frame.pid) {
                frame.restore(handle);
            }
            false
        });
        self.lists.restore_inactive(&active_lists);
        let mut windows: Vec<_> = scan
            .windows
            .into_iter()
            .filter(|window| window.listed)
            .map(|window| window.info)
            .collect();
        windows.sort_by(|left, right| {
            left.title
                .cmp(&right.title)
                .then_with(|| left.executable.cmp(&right.executable))
        });
        windows
    }

    fn apply_frame(&mut self, window: HWND, pid: u32, colors: [Option<u32>; 3]) -> bool {
        if self
            .applied
            .get(&window)
            .is_some_and(|frame| frame.pid != pid || frame.colors != colors)
            && let Some(frame) = self.applied.remove(&window)
            && frame.pid == pid
            && is_same_window(window, pid)
        {
            frame.restore(window);
        }
        self.applied
            .entry(window)
            .or_insert_with(|| AppliedFrame::apply(window, pid, colors))
            .previous
            .iter()
            .any(Option::is_some)
    }
}

impl Drop for AppWindows {
    fn drop(&mut self) {
        for (handle, frame) in self.applied.drain() {
            if is_same_window(handle, frame.pid) {
                frame.restore(handle);
            }
        }
    }
}

impl AppliedFrame {
    fn apply(window: HWND, pid: u32, colors: [Option<u32>; 3]) -> Self {
        let mut previous = [None; 3];
        let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;
        if style & WS_CAPTION == WS_CAPTION && is_same_window(window, pid) {
            for (index, attribute) in ATTRIBUTES.into_iter().enumerate() {
                if let Some(color) = colors[index] {
                    let original = read_color(window, attribute).unwrap_or(COLOR_DEFAULT);
                    if set_color(window, attribute, color) {
                        previous[index] = Some(original);
                    }
                }
            }
        }
        Self {
            pid,
            colors,
            previous,
        }
    }

    fn restore(&self, window: HWND) {
        for (index, attribute) in ATTRIBUTES.into_iter().enumerate() {
            if let Some(original) = self.previous[index]
                && read_color(window, attribute)
                    .is_none_or(|color| Some(color) == self.colors[index])
            {
                set_color(window, attribute, original);
            }
        }
    }
}

fn read_color(window: HWND, attribute: i32) -> Option<u32> {
    let mut color = 0u32;
    let result = unsafe {
        DwmGetWindowAttribute(window, attribute as u32, (&mut color as *mut u32).cast(), 4)
    };
    (result >= 0).then_some(color)
}

fn set_color(window: HWND, attribute: i32, color: u32) -> bool {
    unsafe {
        DwmSetWindowAttribute(window, attribute as u32, (&color as *const u32).cast(), 4) >= 0
    }
}

pub(crate) fn is_same_window(window: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe {
        if IsWindow(window) == 0 {
            return false;
        }
        GetWindowThreadProcessId(window, &mut owner) != 0 && owner == pid
    }
}

#[derive(Default)]
struct WindowScan {
    retro: bool,
    processes: HashMap<u32, Option<PathBuf>>,
    windows: Vec<AppWindow>,
}

unsafe extern "system" fn collect_window(window: HWND, state: LPARAM) -> i32 {
    let mut pid = 0;
    let mut title = [0u16; 512];
    let len = unsafe {
        if IsWindowVisible(window) == 0 {
            return 1;
        }
        GetWindowThreadProcessId(window, &mut pid);
        GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32)
    };
    let own_window = pid == std::process::id();
    if pid == 0 || len == 0 || own_window {
        return 1;
    }
    let scan = unsafe { &mut *(state as *mut WindowScan) };
    let listed = unsafe { GetAncestor(window, GA_ROOTOWNER) == window };
    if !listed && !scan.retro {
        return 1;
    }
    if let Some(executable) = scan
        .processes
        .entry(pid)
        .or_insert_with(|| executable_path(pid))
    {
        scan.windows.push(AppWindow {
            handle: window,
            pid,
            listed,
            info: WindowInfo {
                executable: executable.clone(),
                title: String::from_utf16_lossy(&title[..len as usize]),
                status: "未設定",
            },
        });
    }
    1
}

fn executable_path(pid: u32) -> Option<PathBuf> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    let ok = unsafe {
        let result =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut len);
        CloseHandle(process);
        result != 0
    };
    ok.then(|| OsString::from_wide(&buffer[..len as usize]).into())
}
