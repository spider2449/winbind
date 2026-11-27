use std::ptr::{null, null_mut};

use winbind_skin::platinum::{self, colorref};
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
    Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, DC_BRUSH, DEFAULT_CHARSET,
        DEFAULT_GUI_FONT, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
        DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FillRect, GetDC, GetStockObject, HDC,
        ReleaseDC, SelectObject, SetBkMode, SetDCBrushColor, SetTextColor, TRANSPARENT,
    },
    UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON, ULW_COLORKEY, UpdateLayeredWindow},
};
use windows_sys::w;

use super::{
    CHROME, EDGE, INK,
    geometry::{Geometry, Rect},
};

const COLOR_KEY: COLORREF = 0xff00ff;
const LIGHT: COLORREF = colorref(platinum::HIGHLIGHT);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Appearance {
    pub(super) geometry: Geometry,
    pub(super) background: Option<COLORREF>,
    pub(super) icon: HICON,
    pub(super) maximized: bool,
    pub(super) active: bool,
    pub(super) hovered: Option<usize>,
    pub(super) pressed: bool,
}

impl Appearance {
    pub(super) fn draw(self, overlay: HWND, x: i32, y: i32, title: &str) -> bool {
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
