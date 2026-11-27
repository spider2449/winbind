use std::{mem::size_of, ptr};

use windows_sys::{
    Win32::{
        Foundation::{HWND, RECT},
        UI::{
            Shell::{
                ABE_BOTTOM, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
                SHAppBarMessage,
            },
            WindowsAndMessaging::{FindWindowW, WM_APP},
        },
    },
    w,
};

pub(super) const APPBAR_NOTIFY: u32 = WM_APP + 1;
pub(super) const WORK_AREA_CHANGED: u32 = WM_APP + 2;

pub(super) fn taskbar_window() -> HWND {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), ptr::null()) }
}

pub(super) fn appbar_data(window: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: window,
        ..Default::default()
    }
}

pub(super) struct WorkArea {
    window: HWND,
    shell: HWND,
    band: Option<RECT>,
}

impl WorkArea {
    pub fn new(window: HWND) -> Self {
        Self {
            window,
            shell: ptr::null_mut(),
            band: None,
        }
    }

    pub fn update(&mut self, screen: RECT, height: i32) {
        let shell = taskbar_window();
        if shell != self.shell {
            self.shell = ptr::null_mut();
            self.band = None;
            if !shell.is_null() {
                let mut data = appbar_data(self.window);
                data.uCallbackMessage = APPBAR_NOTIFY;
                if unsafe { SHAppBarMessage(ABM_NEW, &mut data) } != 0 {
                    self.shell = shell;
                }
            }
        }
        if self.shell.is_null() {
            return;
        }

        let mut data = appbar_data(self.window);
        data.uEdge = ABE_BOTTOM;
        // Start from the monitor bounds because the work area includes this reservation.
        data.rc = screen;
        data.rc.top = data.rc.bottom - height;
        if unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut data) } == 0 {
            return;
        }
        data.rc.top = data.rc.bottom - height;
        if self.band.is_some_and(|band| edges(band) == edges(data.rc)) {
            return;
        }
        if unsafe { SHAppBarMessage(ABM_SETPOS, &mut data) } != 0 {
            self.band = Some(data.rc);
        }
    }

    pub fn band(&self) -> Option<RECT> {
        self.band
    }

    pub fn clear(&mut self) {
        if !self.shell.is_null() {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut appbar_data(self.window)) };
        }
        self.shell = ptr::null_mut();
        self.band = None;
    }
}

impl Drop for WorkArea {
    fn drop(&mut self) {
        self.clear();
    }
}

fn edges(rect: RECT) -> [i32; 4] {
    [rect.left, rect.top, rect.right, rect.bottom]
}
