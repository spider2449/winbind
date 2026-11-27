use std::ptr::null_mut;

use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, POINT, RECT},
    Graphics::{
        Dwm::{DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::{ClientToScreen, GetDC, GetPixel, ReleaseDC},
    },
    UI::{
        Controls::{STATE_SYSTEM_INVISIBLE, STATE_SYSTEM_OFFSCREEN, STATE_SYSTEM_UNAVAILABLE},
        WindowsAndMessaging::{
            GA_ROOT, GWL_STYLE, GetAncestor, GetWindowLongW, HICON, ICON_SMALL2, IDI_APPLICATION,
            LoadIconW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, SendMessageTimeoutW,
            TITLEBARINFOEX, WM_GETICON, WM_GETTITLEBARINFOEX, WS_CAPTION, WS_SYSMENU,
            WindowFromPoint,
        },
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Rect {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

impl Rect {
    pub(super) fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub(super) fn width(self) -> i32 {
        self.right - self.left
    }
    pub(super) fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub(super) fn contains(self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    pub(super) fn offset(self, x: i32, y: i32) -> Self {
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

    pub(super) fn union(self, other: Self) -> Self {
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
pub(super) struct Button {
    pub(super) rect: Rect,
    pub(super) enabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Geometry {
    // The art uses overlay-local coordinates. Only the bounds are relative to the target window.
    pub(super) bounds: Rect,
    pub(super) title: Option<Rect>,
    pub(super) icon: Option<Rect>,
    pub(super) buttons_on_right: bool,
    pub(super) buttons: [Option<Button>; 4],
}

impl Geometry {
    pub(super) fn read(target: HWND, window: Rect) -> Option<Self> {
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

pub(super) fn window_icon(target: HWND, dpi: u32) -> HICON {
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

pub(super) fn sample_client_color(
    target: HWND,
    geometry: Geometry,
    x: i32,
    y: i32,
) -> Option<COLORREF> {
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

pub(super) fn dwm_value<T: Default>(window: HWND, attribute: u32) -> Option<T> {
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
