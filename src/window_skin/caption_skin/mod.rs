mod geometry;
mod paint;

use std::{
    collections::{HashMap, HashSet},
    ptr::{null, null_mut},
};

use winbind_skin::platinum::{self, colorref};
use windows_sys::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT},
        Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute},
        UI::{
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, DispatchMessageW, GW_HWNDPREV, GetCursorPos,
                GetForegroundWindow, GetWindow, GetWindowRect, HICON, IsIconic, IsWindow,
                IsWindowVisible, IsZoomed, MSG, PM_REMOVE, PeekMessageW, SW_HIDE, SWP_NOACTIVATE,
                SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos,
                ShowWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
                WS_POPUP, WindowFromPoint,
            },
        },
    },
    w,
};

use super::is_same_window;

use geometry::{Geometry, Rect, dwm_value, sample_client_color, window_icon};
use paint::Appearance;

const OVERLAY_NAME: *const u16 = w!("WinBind.RetroCaption");
const INK: COLORREF = colorref(platinum::INK);
const EDGE: COLORREF = colorref(platinum::SHADOW);
const CHROME: COLORREF = colorref(platinum::FACE);

#[derive(Clone, Copy)]
pub(super) enum Coverage {
    Caption,
    Buttons,
}

impl Coverage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Caption => "復古標題列與按鈕",
            Self::Buttons => "復古標題列按鈕",
        }
    }

    pub fn frame_colors(self) -> Option<[Option<u32>; 3]> {
        match self {
            Self::Caption => Some([Some(CHROME), Some(EDGE), Some(INK)]),
            Self::Buttons => None,
        }
    }
}

pub(super) struct CaptionSkins {
    windows: HashMap<HWND, Caption>,
}

impl Default for CaptionSkins {
    fn default() -> Self {
        // DWM bounds use physical pixels. Keep this worker's geometry in that space as well.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self {
            windows: HashMap::new(),
        }
    }
}

impl CaptionSkins {
    pub fn sync(
        &mut self,
        target: HWND,
        pid: u32,
        title: &str,
        input: FrameInput,
    ) -> Option<Coverage> {
        if !is_same_window(target, pid) {
            self.windows.remove(&target);
            return None;
        }
        let caption = self
            .windows
            .entry(target)
            .or_insert_with(|| Caption::new(pid));
        if caption.pid != pid {
            *caption = Caption::new(pid);
        }
        if caption.title != title {
            caption.title = title.to_owned();
            caption.drawn = None;
        }
        if !caption.update(target, input, true) {
            return None;
        }
        Some(if caption.geometry?.title.is_some() {
            Coverage::Caption
        } else {
            Coverage::Buttons
        })
    }

    pub fn retain(&mut self, targets: &HashSet<HWND>) {
        self.windows.retain(|target, _| targets.contains(target));
    }

    pub fn has_visible_overlay(&self) -> bool {
        self.windows
            .values()
            .any(|caption| caption.position.is_some())
    }

    pub fn update(&mut self) {
        if self.windows.is_empty() {
            return;
        }
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&message);
            }
        }
        let input = FrameInput::read();
        self.windows.retain(|&target, caption| {
            if !is_same_window(target, caption.pid) {
                return false;
            }
            caption.update(target, input, false);
            true
        });
    }
}

#[derive(Clone, Copy)]
pub(super) struct FrameInput {
    active: HWND,
    under_cursor: HWND,
    cursor: POINT,
    pressed: bool,
}

impl FrameInput {
    pub fn read() -> Self {
        let mut cursor = POINT::default();
        unsafe {
            let under_cursor = if GetCursorPos(&mut cursor) != 0 {
                WindowFromPoint(cursor)
            } else {
                null_mut()
            };
            Self {
                active: GetForegroundWindow(),
                under_cursor,
                cursor,
                pressed: GetAsyncKeyState(VK_LBUTTON as i32) < 0,
            }
        }
    }
}

struct Caption {
    pid: u32,
    overlay: HWND,
    title: String,
    metrics: Option<(i32, i32, u32, bool)>,
    geometry: Option<Geometry>,
    borrowed_icon: HICON,
    client_fill: Option<COLORREF>,
    drawn: Option<Appearance>,
    position: Option<(i32, i32)>,
}

impl Caption {
    fn new(pid: u32) -> Self {
        Self {
            pid,
            overlay: null_mut(),
            title: String::new(),
            metrics: None,
            geometry: None,
            borrowed_icon: null_mut(),
            client_fill: None,
            drawn: None,
            position: None,
        }
    }

    fn update(&mut self, target: HWND, input: FrameInput, refresh_geometry: bool) -> bool {
        let mut window_rect = RECT::default();
        let hidden = unsafe {
            IsIconic(target) != 0
                || IsWindowVisible(target) == 0
                || dwm_value::<u32>(target, DWMWA_CLOAKED as u32).is_some_and(|value| value != 0)
                || GetWindowRect(target, &mut window_rect) == 0
        };
        if hidden {
            self.metrics = None;
            self.hide();
            return false;
        }
        let window = Rect::from(window_rect);
        let dpi = unsafe { GetDpiForWindow(target) };
        let maximized = unsafe { IsZoomed(target) != 0 };
        let metrics = (window.width(), window.height(), dpi, maximized);
        let geometry_changed = self.metrics != Some(metrics);
        if refresh_geometry || geometry_changed {
            self.metrics = Some(metrics);
            self.geometry = Geometry::read(target, window);
        }
        let Some(geometry) = self.geometry else {
            self.hide();
            return false;
        };
        let x = window.left + geometry.bounds.left;
        let y = window.top + geometry.bounds.top;
        if (refresh_geometry || geometry_changed) && geometry.icon.is_some() {
            self.borrowed_icon = window_icon(target, dpi);
        }
        let active = input.active == target;
        let background = if geometry.title.is_none() {
            if refresh_geometry
                || geometry_changed
                || self
                    .drawn
                    .is_some_and(|appearance| appearance.active != active)
            {
                self.client_fill = sample_client_color(target, geometry, x, y);
            }
            let Some(color) = self.client_fill else {
                self.hide();
                return false;
            };
            Some(color)
        } else {
            None
        };
        let hovered = if input.under_cursor == target {
            geometry.buttons.iter().position(|button| {
                button.is_some_and(|button| {
                    button.enabled && button.rect.contains(input.cursor.x - x, input.cursor.y - y)
                })
            })
        } else {
            None
        };
        let appearance = Appearance {
            geometry,
            background,
            icon: self.borrowed_icon,
            maximized,
            hovered,
            pressed: hovered.is_some() && input.pressed,
            active,
        };
        if self.overlay.is_null() || unsafe { IsWindow(self.overlay) == 0 } {
            self.overlay = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                    w!("STATIC"),
                    OVERLAY_NAME,
                    WS_POPUP,
                    x,
                    y,
                    0,
                    0,
                    target,
                    null_mut(),
                    null_mut(),
                    null(),
                )
            };
            if !self.overlay.is_null() {
                let disabled = 1i32;
                unsafe {
                    DwmSetWindowAttribute(
                        self.overlay,
                        DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                        (&disabled as *const i32).cast(),
                        size_of::<i32>() as u32,
                    );
                }
            }
            self.drawn = None;
            self.position = None;
        }
        if self.overlay.is_null() {
            return false;
        }
        if self.drawn != Some(appearance) {
            if !appearance.draw(self.overlay, x, y, &self.title) {
                self.hide();
                return false;
            }
            self.drawn = Some(appearance);
        }
        let previous = unsafe { GetWindow(target, GW_HWNDPREV) };
        if previous != self.overlay
            || self.position != Some((x, y))
            || unsafe { IsWindowVisible(self.overlay) == 0 }
        {
            let z_order = if previous == self.overlay {
                SWP_NOZORDER
            } else {
                0
            };
            let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSIZE | SWP_SHOWWINDOW | z_order;
            if unsafe { SetWindowPos(self.overlay, previous, x, y, 0, 0, flags) } == 0 {
                self.hide();
                return false;
            }
            self.position = Some((x, y));
        }
        true
    }

    fn hide(&mut self) {
        if !self.overlay.is_null() && self.position.take().is_some() {
            unsafe { ShowWindow(self.overlay, SW_HIDE) };
        }
    }
}

impl Drop for Caption {
    fn drop(&mut self) {
        if !self.overlay.is_null() {
            unsafe { DestroyWindow(self.overlay) };
        }
    }
}
