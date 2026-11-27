use std::{collections::HashMap, io, mem::size_of, path::PathBuf};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::*,
};

use crate::window_skin::executable_path;

pub(crate) struct Window {
    pub handle: HWND,
    pub pid: u32,
    pub thread: u32,
    pub executable: PathBuf,
    pub title: String,
    pub hosted: bool,
}

#[derive(Default)]
struct Scan {
    windows: Vec<Window>,
    paths: HashMap<u32, Option<PathBuf>>,
    buffer: Vec<u16>,
    include_untitled: bool,
}

pub(crate) fn scan(include_untitled: bool) -> io::Result<Vec<Window>> {
    let mut scan = Scan {
        include_untitled,
        ..Scan::default()
    };
    if unsafe { EnumWindows(Some(collect), (&mut scan as *mut Scan) as LPARAM) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(scan.windows)
}

pub(crate) fn eligible(window: HWND) -> bool {
    has_app_styles(window) && uncloaked(window)
}

fn has_app_styles(window: HWND) -> bool {
    unsafe {
        if IsWindowVisible(window) == 0 || window == GetShellWindow() {
            return false;
        }
        let styles = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        styles & WS_EX_APPWINDOW != 0
            || (styles & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
                && GetWindow(window, GW_OWNER).is_null())
    }
}

fn uncloaked(window: HWND) -> bool {
    unsafe {
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
        cloaked == 0
    }
}

pub(crate) fn title(window: HWND) -> String {
    let mut title = [0u16; 512];
    let length = unsafe { GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) };
    String::from_utf16_lossy(&title[..length as usize])
}

unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> i32 {
    let scan = unsafe { &mut *(data as *mut Scan) };
    if !has_app_styles(window) {
        return 1;
    }
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
    let title = title(window);
    if pid == 0 || (!scan.include_untitled && title.is_empty()) || !uncloaked(window) {
        return 1;
    }
    let Some(mut executable) = scan
        .paths
        .entry(pid)
        .or_insert_with(|| executable_path(pid, &mut scan.buffer))
        .clone()
    else {
        return 1;
    };
    let hosted = executable
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("ApplicationFrameHost.exe"));
    if hosted {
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
        else {
            return 1;
        };
        executable.clone_from(path);
    }
    scan.windows.push(Window {
        handle: window,
        pid,
        thread,
        executable,
        title,
        hosted,
    });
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
