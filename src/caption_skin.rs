use std::{
    collections::{HashMap, HashSet},
    ptr::{null, null_mut},
};

use windows_sys::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::{
            Dwm::{
                DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
                DWMWA_TRANSITIONS_FORCEDISABLED, DwmGetWindowAttribute, DwmSetWindowAttribute,
            },
            Gdi::{
                ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, DC_BRUSH,
                DEFAULT_CHARSET, DEFAULT_GUI_FONT, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS,
                DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
                FillRect, GetDC, GetPixel, GetStockObject, HDC, ReleaseDC, SelectObject, SetBkMode,
                SetDCBrushColor, SetTextColor, TRANSPARENT,
            },
        },
        UI::{
            Controls::{STATE_SYSTEM_INVISIBLE, STATE_SYSTEM_OFFSCREEN, STATE_SYSTEM_UNAVAILABLE},
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
            WindowsAndMessaging::{
                CreateWindowExW, DI_NORMAL, DestroyWindow, DispatchMessageW, DrawIconEx, GA_ROOT,
                GW_HWNDPREV, GWL_STYLE, GetAncestor, GetCursorPos, GetForegroundWindow, GetWindow,
                GetWindowLongW, GetWindowRect, HICON, ICON_SMALL2, IDI_APPLICATION, IsIconic,
                IsWindow, IsWindowVisible, IsZoomed, LoadIconW, MSG, PM_REMOVE, PeekMessageW,
                SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, SW_HIDE, SWP_NOACTIVATE,
                SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageTimeoutW,
                SetWindowPos, ShowWindow, TITLEBARINFOEX, ULW_COLORKEY, UpdateLayeredWindow,
                WM_GETICON, WM_GETTITLEBARINFOEX, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE,
                WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_SYSMENU, WindowFromPoint,
            },
        },
    },
    w,
};

use crate::app_windows::is_same_window;
use winbind_skin::platinum::{self, colorref};

const OVERLAY_NAME: *const u16 = w!("WinBind.RetroCaption");
const COLOR_KEY: COLORREF = 0xff00ff;
const LIGHT: COLORREF = colorref(platinum::HIGHLIGHT);
const INK: COLORREF = colorref(platinum::INK);
const EDGE: COLORREF = colorref(platinum::SHADOW);
const CHROME: COLORREF = colorref(platinum::FACE);

#[derive(Clone, Copy)]
pub(crate) enum Coverage {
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

pub(crate) struct CaptionSkins {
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
pub(crate) struct FrameInput {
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    fn width(self) -> i32 {
        self.right - self.left
    }
    fn height(self) -> i32 {
        self.bottom - self.top
    }

    fn contains(self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    fn offset(self, x: i32, y: i32) -> Self {
        Self::new(self.left + x, self.top + y, self.right + x, self.bottom + y)
    }

    fn intersection(self, other: Self) -> Option<Self> {
        let result = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (result.width() > 0 && result.height() > 0).then_some(result)
    }

    fn union(self, other: Self) -> Self {
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }
}

impl From<RECT> for Rect {
    fn from(rect: RECT) -> Self {
        Self::new(rect.left, rect.top, rect.right, rect.bottom)
    }
}

impl From<Rect> for RECT {
    fn from(rect: Rect) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Button {
    rect: Rect,
    enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Geometry {
    // The art uses overlay-local coordinates. Only the bounds are relative to the target window.
    bounds: Rect,
    title: Option<Rect>,
    icon: Option<Rect>,
    buttons_on_right: bool,
    buttons: [Option<Button>; 4],
}

impl Geometry {
    fn read(target: HWND, window: Rect) -> Option<Self> {
        let style = unsafe { GetWindowLongW(target, GWL_STYLE) } as u32;
        if style & WS_CAPTION != WS_CAPTION {
            return None;
        }
        let native_buttons = Rect::from(dwm_value::<RECT>(
            target,
            DWMWA_CAPTION_BUTTON_BOUNDS as u32,
        )?)
        .offset(window.left, window.top);
        let frame = Rect::from(dwm_value::<RECT>(
            target,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        )?);
        let caption_area = native_buttons.intersection(frame)?;
        let mut info = TITLEBARINFOEX {
            cbSize: size_of::<TITLEBARINFOEX>() as u32,
            ..Default::default()
        };
        let ok = unsafe {
            SendMessageTimeoutW(
                target,
                WM_GETTITLEBARINFOEX,
                0,
                &mut info as *mut _ as isize,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                20,
                null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let hidden = STATE_SYSTEM_INVISIBLE | STATE_SYSTEM_OFFSCREEN;
        let mut buttons = [2, 3, 4, 5].map(|index| {
            if info.rgstate[index] & hidden != 0 {
                return None;
            }
            let rect = Rect::from(info.rgrect[index]).intersection(frame)?;
            // Verify the accessibility geometry against DWM before covering any pixels.
            let center = (rect.left + rect.width() / 2, rect.top + rect.height() / 2);
            caption_area.contains(center.0, center.1).then_some(Button {
                rect,
                enabled: info.rgstate[index] & STATE_SYSTEM_UNAVAILABLE == 0,
            })
        });
        let buttons_bounds = buttons
            .iter()
            .flatten()
            .map(|button| button.rect)
            .reduce(Rect::union)?;

        // Apps can extend their client UI into the title bar while retaining native buttons.
        // Cover only the buttons there so tabs, search fields, and other content stay visible.
        let mut client = POINT::default();
        let title = if info.rgstate[0] & hidden == 0
            && unsafe { ClientToScreen(target, &mut client) } != 0
        {
            let mut title = Rect::from(info.rcTitleBar);
            title.bottom = title.bottom.min(client.y);
            title.intersection(frame).filter(|rect| rect.height() >= 14)
        } else {
            None
        };
        let buttons_on_right =
            buttons_bounds.right - frame.left > frame.right - buttons_bounds.left;
        let bounds = title.map_or(buttons_bounds, |title| {
            // Use the visible frame and one shared baseline for the entire non-client strip.
            // Stop at the measured caption bottom so a native menu below it stays visible.
            Rect::new(
                frame.left + 1,
                frame.top + 1,
                frame.right - 1,
                title.bottom.max(buttons_bounds.bottom).min(client.y),
            )
        });
        if bounds.height() > 192 || bounds.height() < 12 || bounds.width() < 12 {
            return None;
        }
        let padding = (bounds.height() / 4).max(4);
        let icon = title.filter(|_| style & WS_SYSMENU != 0).and_then(|title| {
            let size = bounds.height() * 5 / 9;
            let left = if buttons_on_right {
                bounds.left + padding
            } else {
                bounds.right - padding - size
            };
            let top = bounds.top + (bounds.height() - size) / 2;
            let icon = Rect::new(left, top, left + size, top + size);
            (if buttons_on_right {
                icon.right <= title.left + 4
            } else {
                icon.left >= title.right - 4
            })
            .then_some(icon)
        });
        let title = title.map(|_| {
            let button_gap = if buttons_on_right {
                bounds.right - buttons_bounds.left
            } else {
                buttons_bounds.right - bounds.left
            };
            let opposite_gap = icon.map_or(0, |icon| padding + icon.width());
            let (left, right) = if bounds.width() > 2 * (button_gap + padding) + 55 {
                (button_gap, button_gap)
            } else if buttons_on_right {
                (opposite_gap, button_gap)
            } else {
                (button_gap, opposite_gap)
            };
            Rect::new(
                bounds.left + left + padding,
                bounds.top,
                bounds.right - right - padding,
                bounds.bottom,
            )
        });
        for button in &mut buttons {
            *button = button.and_then(|mut button| {
                button.rect = button
                    .rect
                    .intersection(bounds)?
                    .offset(-bounds.left, -bounds.top);
                Some(button)
            });
        }
        Some(Self {
            bounds: bounds.offset(-window.left, -window.top),
            title: title.map(|rect| rect.offset(-bounds.left, -bounds.top)),
            icon: icon.map(|rect| rect.offset(-bounds.left, -bounds.top)),
            buttons_on_right,
            buttons,
        })
    }
}

fn window_icon(target: HWND, dpi: u32) -> HICON {
    let mut result = 0usize;
    unsafe {
        if SendMessageTimeoutW(
            target,
            WM_GETICON,
            ICON_SMALL2 as usize,
            dpi as isize,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            15,
            &mut result,
        ) != 0
            && result != 0
        {
            result as HICON
        } else {
            LoadIconW(null_mut(), IDI_APPLICATION)
        }
    }
}

fn sample_client_color(target: HWND, geometry: Geometry, x: i32, y: i32) -> Option<COLORREF> {
    // Only match a visibly flat surface next to the verified native buttons. The app's
    // client widgets can occupy the rest of this row, so leave that area untouched.
    let adjacent = if geometry.buttons_on_right {
        x - 1
    } else {
        x + geometry.bounds.width()
    };
    let direction = if geometry.buttons_on_right { -1 } else { 1 };
    let height = geometry.bounds.height();
    let screen = unsafe { GetDC(null_mut()) };
    if screen.is_null() {
        return None;
    }
    let mut samples = Vec::new();
    for dx in [1, 5, 9] {
        for dy in [height / 4, height / 2, 3 * height / 4] {
            let point = POINT {
                x: adjacent + direction * dx,
                y: y + dy,
            };
            if unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) } == target {
                let color = unsafe { GetPixel(screen, point.x, point.y) };
                if color <= 0xffffff {
                    samples.push(color);
                }
            }
        }
    }
    unsafe { ReleaseDC(null_mut(), screen) };
    let base = *samples.first()?;
    (samples.len() >= 6
        && samples.into_iter().all(|color| {
            [0, 8, 16]
                .into_iter()
                .all(|shift| ((base >> shift) & 0xff).abs_diff((color >> shift) & 0xff) <= 14)
        }))
    .then_some(base)
}

fn dwm_value<T: Default>(window: HWND, attribute: u32) -> Option<T> {
    let mut value = T::default();
    let result = unsafe {
        DwmGetWindowAttribute(
            window,
            attribute,
            (&mut value as *mut T).cast(),
            size_of::<T>() as u32,
        )
    };
    (result >= 0).then_some(value)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Appearance {
    geometry: Geometry,
    background: Option<COLORREF>,
    icon: HICON,
    maximized: bool,
    active: bool,
    hovered: Option<usize>,
    pressed: bool,
}

impl Appearance {
    fn draw(self, overlay: HWND, x: i32, y: i32, title: &str) -> bool {
        let bounds = self.geometry.bounds;
        let size = SIZE {
            cx: bounds.width(),
            cy: bounds.height(),
        };
        let screen = unsafe { GetDC(null_mut()) };
        if screen.is_null() {
            return false;
        }
        let dc = unsafe { CreateCompatibleDC(screen) };
        let bitmap = unsafe { CreateCompatibleBitmap(screen, size.cx, size.cy) };
        let ok = if dc.is_null() || bitmap.is_null() {
            false
        } else {
            let previous = unsafe { SelectObject(dc, bitmap) };
            if previous.is_null() {
                false
            } else {
                self.paint(dc, size, title);
                let result = unsafe {
                    UpdateLayeredWindow(
                        overlay,
                        screen,
                        &POINT { x, y },
                        &size,
                        dc,
                        &POINT { x: 0, y: 0 },
                        COLOR_KEY,
                        null(),
                        ULW_COLORKEY,
                    )
                };
                unsafe { SelectObject(dc, previous) };
                result != 0
            }
        };
        unsafe {
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
        }
        ok
    }

    fn paint(self, dc: HDC, size: SIZE, title: &str) {
        let bar = Rect::new(0, 0, size.cx, size.cy);
        let chrome = self.background.unwrap_or(CHROME);
        let dark = [0, 8, 16]
            .into_iter()
            .map(|shift| (chrome >> shift) & 0xff)
            .sum::<u32>()
            < 384;
        let ink = if dark { 0xf4f3f4 } else { INK };
        let buttons = self
            .geometry
            .buttons
            .into_iter()
            .flatten()
            .map(|button| button.rect)
            .reduce(Rect::union);
        if let Some(lane) = self.geometry.title {
            let (top, bottom) = if self.active {
                (colorref(platinum::CONTROL), colorref(platinum::LIGHT_EDGE))
            } else {
                (LIGHT, CHROME)
            };
            for y in 0..size.cy {
                fill(
                    dc,
                    Rect::new(0, y, size.cx, y + 1),
                    mix(top, bottom, y as u32, size.cy as u32),
                );
            }
            fill(dc, Rect::new(0, 0, size.cx, 1), LIGHT);
            fill(dc, Rect::new(0, size.cy - 1, size.cx, size.cy), EDGE);
            let mut grooves = Rect::new(7, 0, size.cx - 7, size.cy);
            if let Some(buttons) = buttons {
                let x = if self.geometry.buttons_on_right {
                    grooves.right = buttons.left - 9;
                    buttons.left
                } else {
                    grooves.left = buttons.right + 9;
                    buttons.right - 1
                };
                fill(dc, Rect::new(x, 5, x + 1, size.cy - 5), EDGE);
                fill(dc, Rect::new(x + 1, 5, x + 2, size.cy - 5), LIGHT);
            }
            if let Some(icon) = self.geometry.icon {
                unsafe {
                    DrawIconEx(
                        dc,
                        icon.left,
                        icon.top,
                        self.icon,
                        icon.width(),
                        icon.height(),
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                }
                if self.geometry.buttons_on_right {
                    grooves.left = icon.right + 9;
                } else {
                    grooves.right = icon.left - 9;
                }
            }
            paint_title(dc, lane, grooves, title, self.active);
        } else {
            fill(dc, bar, chrome);
        }
        for (index, button) in self.geometry.buttons.into_iter().enumerate() {
            let Some(button) = button else { continue };
            let rect = button.rect;
            let size = ((rect.width().min(rect.height()) * 3 / 5) | 1).max(1);
            let left = rect.left + (rect.width() - size) / 2;
            let top = if self.geometry.title.is_some() {
                (bar.height() - size) / 2
            } else {
                rect.top + (rect.height() - size) / 2
            };
            let square = Rect::new(left, top, left + size, top + size);
            let hovered = self.hovered == Some(index);
            let pressed = hovered && self.pressed;
            let bright = if dark { 0x7b7675 } else { LIGHT };
            let edge = if dark { 0x131213 } else { EDGE };
            let face = if pressed {
                mix(chrome, colorref(platinum::ACCENT), 2, 5)
            } else if hovered {
                mix(chrome, colorref(platinum::SELECTION), 3, 4)
            } else {
                mix(chrome, bright, 1, 5)
            };
            outline(dc, square, edge);
            let inset = Rect::new(
                square.left + 1,
                square.top + 1,
                square.right - 1,
                square.bottom - 1,
            );
            if inset.width() > 1 {
                bevel(
                    dc,
                    inset,
                    face,
                    if pressed { edge } else { bright },
                    if pressed {
                        bright
                    } else {
                        mix(chrome, edge, 1, 3)
                    },
                );
            }
            let glyph = if button.enabled {
                ink
            } else {
                mix(chrome, ink, 1, 3)
            };
            paint_glyph(dc, square, index, self.maximized, glyph);
        }
    }
}

fn paint_title(dc: HDC, lane: Rect, grooves: Rect, title: &str, active: bool) {
    let utf16: Vec<_> = title.encode_utf16().collect();
    let mut measure = RECT::default();
    let text_height = (lane.height() * 7 / 15).clamp(11, 42);
    unsafe {
        let font = CreateFontW(
            -text_height,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            0,
            0,
            w!("Segoe UI"),
        );
        let selected = if font.is_null() {
            GetStockObject(DEFAULT_GUI_FONT)
        } else {
            font
        };
        let previous = SelectObject(dc, selected);
        DrawTextW(
            dc,
            utf16.as_ptr(),
            utf16.len() as i32,
            &mut measure,
            DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX,
        );
        let width = measure.right.min(lane.width()).max(0);
        let left = lane.left + (lane.width() - width) / 2;
        let label = Rect::new(left, lane.top, left + width, lane.bottom);
        let y = lane.top + lane.height() / 2;
        let ridge = if active {
            EDGE
        } else {
            colorref(platinum::LIGHT_EDGE)
        };
        for dy in [-4, 0, 4] {
            for (start, end) in [(grooves.left, left - 9), (label.right + 9, grooves.right)] {
                fill(dc, Rect::new(start, y + dy, end, y + dy + 1), ridge);
                fill(dc, Rect::new(start, y + dy + 1, end, y + dy + 2), LIGHT);
            }
        }
        if width > 0 {
            let mut text = label.into();
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(
                dc,
                if active {
                    INK
                } else {
                    colorref(platinum::MUTED)
                },
            );
            DrawTextW(
                dc,
                utf16.as_ptr(),
                utf16.len() as i32,
                &mut text,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }
        SelectObject(dc, previous);
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}

fn mix(from: COLORREF, to: COLORREF, amount: u32, scale: u32) -> COLORREF {
    [0, 8, 16]
        .into_iter()
        .map(|shift| {
            let start = (from >> shift) & 0xff;
            let end = (to >> shift) & 0xff;
            ((start * (scale - amount) + end * amount) / scale) << shift
        })
        .sum()
}
fn paint_glyph(dc: HDC, square: Rect, index: usize, maximized: bool, color: COLORREF) {
    if square.width() < 9 {
        return;
    }
    let radius = (square.width() / 4).max(2);
    let x = square.left + square.width() / 2;
    let y = square.top + square.height() / 2;
    let icon = Rect::new(x - radius, y - radius, x + radius + 1, y + radius + 1);
    match index {
        0 => fill(
            dc,
            Rect::new(icon.left, icon.bottom - 2, icon.right, icon.bottom),
            color,
        ),
        1 if maximized => {
            outline(dc, icon.offset(1, -1), color);
            outline(dc, icon.offset(-1, 1), color);
        }
        1 => outline(dc, icon, color),
        2 => {
            let mut text = RECT::from(square);
            unsafe {
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, color);
                DrawTextW(
                    dc,
                    w!("?"),
                    1,
                    &mut text,
                    DT_SINGLELINE | DT_CENTER | DT_VCENTER,
                );
            }
        }
        3 => {
            for step in -radius..=radius {
                fill(
                    dc,
                    Rect::new(x + step, y + step, x + step + 1, y + step + 1),
                    color,
                );
                fill(
                    dc,
                    Rect::new(x + step, y - step, x + step + 1, y - step + 1),
                    color,
                );
            }
        }
        _ => unreachable!(),
    }
}

fn outline(dc: HDC, rect: Rect, color: COLORREF) {
    fill(
        dc,
        Rect::new(rect.left, rect.top, rect.right, rect.top + 1),
        color,
    );
    fill(
        dc,
        Rect::new(rect.left, rect.top, rect.left + 1, rect.bottom),
        color,
    );
    fill(
        dc,
        Rect::new(rect.left, rect.bottom - 1, rect.right, rect.bottom),
        color,
    );
    fill(
        dc,
        Rect::new(rect.right - 1, rect.top, rect.right, rect.bottom),
        color,
    );
}

fn bevel(dc: HDC, rect: Rect, face: COLORREF, light: COLORREF, shadow: COLORREF) {
    fill(dc, rect, face);
    fill(
        dc,
        Rect::new(rect.left, rect.top, rect.right, rect.top + 1),
        light,
    );
    fill(
        dc,
        Rect::new(rect.left, rect.top, rect.left + 1, rect.bottom),
        light,
    );
    fill(
        dc,
        Rect::new(rect.left, rect.bottom - 1, rect.right, rect.bottom),
        shadow,
    );
    fill(
        dc,
        Rect::new(rect.right - 1, rect.top, rect.right, rect.bottom),
        shadow,
    );
}

fn fill(dc: HDC, rect: Rect, color: COLORREF) {
    if rect.width() <= 0 || rect.height() <= 0 {
        return;
    }
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, &rect.into(), GetStockObject(DC_BRUSH));
    }
}
