use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
};

use winbind_skin::app_rules::{self, AppRules, CONTROL_STATUS, Scope, Skin};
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

use crate::list_skin::ListSkins;

const ATTRIBUTES: [i32; 3] = [DWMWA_CAPTION_COLOR, DWMWA_BORDER_COLOR, DWMWA_TEXT_COLOR];
const COLOR_DEFAULT: u32 = u32::MAX;

struct AppWindow {
    handle: HWND,
    pid: u32,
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
}

struct AppliedFrame {
    pid: u32,
    skin: Skin,
    previous: [Option<u32>; 3],
}

impl AppWindows {
    pub fn has_pending_lists(&self) -> bool {
        self.lists.has_applied()
    }

    pub fn refresh(&mut self, rules: &AppRules) -> Vec<WindowInfo> {
        let mut scan = WindowScan::default();
        unsafe {
            EnumWindows(Some(collect_window), &mut scan as *mut WindowScan as LPARAM);
        }
        let high_contrast = rules.enabled && app_rules::high_contrast();
        self.applied.retain(|&handle, frame| {
            if !is_same_window(handle, frame.pid) {
                return false;
            }
            let active = rules.enabled
                && !high_contrast
                && scan.windows.iter().any(|window| {
                    window.handle == handle
                        && rules
                            .for_executable(&window.info.executable)
                            .is_some_and(|rule| {
                                rule.scope != Scope::Excluded && rule.skin == frame.skin
                            })
                });
            if !active {
                frame.restore(handle);
            }
            active
        });

        let mut active_lists = HashSet::new();
        for window in &mut scan.windows {
            let Some(rule) = rules.for_executable(&window.info.executable) else {
                continue;
            };
            window.info.status = if rule.scope == Scope::Excluded {
                "已排除"
            } else if !rules.enabled {
                "已停用"
            } else if high_contrast {
                "高對比模式，已暫停"
            } else {
                let frame = self
                    .applied
                    .entry(window.handle)
                    .or_insert_with(|| AppliedFrame::apply(window.handle, window.pid, rule.skin));
                let controls = if rule.scope == Scope::Controls {
                    let list =
                        self.lists
                            .apply(window.handle, window.pid, rule.skin, &mut active_lists);
                    let plugin = unsafe { GetPropW(window.handle, CONTROL_STATUS) as usize };
                    plugin | (usize::from(list) << 1)
                } else {
                    0
                };
                match (frame.previous.iter().any(Option::is_some), controls & 6) {
                    (true, 6) => "框架、按鈕及清單",
                    (true, 4) => "框架及按鈕",
                    (true, 2) => "框架及清單",
                    (true, _) => "視窗框架",
                    (false, 6) => "按鈕及清單",
                    (false, 4) => "按鈕",
                    (false, 2) => "清單",
                    (false, _) if controls & 1 != 0 => "等待相容控制項",
                    (false, _) if rule.scope == Scope::Controls => "目前無可套用的框架或控制項",
                    (false, _) => "視窗框架不可套用",
                }
            };
        }
        self.lists.restore_inactive(&active_lists);
        let mut windows: Vec<_> = scan.windows.into_iter().map(|window| window.info).collect();
        windows.sort_by(|left, right| {
            left.title
                .cmp(&right.title)
                .then_with(|| left.executable.cmp(&right.executable))
        });
        windows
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
    fn apply(window: HWND, pid: u32, skin: Skin) -> Self {
        let mut previous = [None; 3];
        let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;
        if style & WS_CAPTION == WS_CAPTION && is_same_window(window, pid) {
            for (index, attribute) in ATTRIBUTES.into_iter().enumerate() {
                let original = read_color(window, attribute).unwrap_or(COLOR_DEFAULT);
                if set_color(window, attribute, skin.colors()[index]) {
                    previous[index] = Some(original);
                }
            }
        }
        Self {
            pid,
            skin,
            previous,
        }
    }

    fn restore(&self, window: HWND) {
        for (index, attribute) in ATTRIBUTES.into_iter().enumerate() {
            if let Some(original) = self.previous[index]
                && read_color(window, attribute)
                    .is_none_or(|color| color == self.skin.colors()[index])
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

fn is_same_window(window: HWND, pid: u32) -> bool {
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
    processes: HashMap<u32, Option<PathBuf>>,
    windows: Vec<AppWindow>,
}

unsafe extern "system" fn collect_window(window: HWND, state: LPARAM) -> i32 {
    let mut pid = 0;
    let mut title = [0u16; 512];
    let len = unsafe {
        if IsWindowVisible(window) == 0 || GetAncestor(window, GA_ROOTOWNER) != window {
            return 1;
        }
        GetWindowThreadProcessId(window, &mut pid);
        GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32)
    };
    if pid == 0 || pid == std::process::id() || len == 0 {
        return 1;
    }
    let scan = unsafe { &mut *(state as *mut WindowScan) };
    if let Some(executable) = scan
        .processes
        .entry(pid)
        .or_insert_with(|| executable_path(pid))
    {
        scan.windows.push(AppWindow {
            handle: window,
            pid,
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
