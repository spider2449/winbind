use std::{io, mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr, slice};

use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
        HBITMAP, HDC, HGDIOBJ, SelectObject,
    },
    UI::{
        Shell::SHDefExtractIconW,
        WindowsAndMessaging::{
            DI_NORMAL, DestroyIcon, DrawIconEx, HICON, IDI_APPLICATION, LoadIconW, ULW_ALPHA,
            UpdateLayeredWindow,
        },
    },
};

const ICON_PIXELS: i32 = 64;
const HEIGHT: f32 = 50.0;
const BOTTOM_GAP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Previous,
    App(usize),
    Next,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Layout {
    pub origin: (i32, i32),
    pub width: i32,
    pub height: i32,
    pub first: usize,
    pub end: usize,
    pub total: usize,
    scale: f32,
}

impl Layout {
    pub fn reserved_height(dpi: u32) -> i32 {
        let scale = dpi_scale(dpi);
        (HEIGHT * scale).round() as i32 + (BOTTOM_GAP * scale).round() as i32
    }

    pub fn new(area: RECT, dpi: u32, total: usize, first: usize) -> Self {
        let scale = dpi_scale(dpi);
        let space = (area.right - area.left) as f32 / scale - 12.0;
        let capacity = ((space - 24.0) / 55.0).floor().max(1.0) as usize;
        let count = if total > capacity {
            total.min(((space - 24.0 - 52.0) / 55.0).floor().max(1.0) as usize)
        } else {
            total
        };
        let first = first.min(total - count);
        let width = ((24.0 + count as f32 * 55.0 + if total > count { 52.0 } else { 0.0 }) * scale)
            .round() as i32;
        let height = (HEIGHT * scale).round() as i32;
        Self {
            origin: (
                area.left + (area.right - area.left - width) / 2,
                area.bottom - Self::reserved_height(dpi),
            ),
            width,
            height,
            first,
            end: first + count,
            total,
            scale,
        }
    }

    pub fn target(self, x: i32, y: i32) -> Option<Target> {
        if y < 0 || y >= self.height {
            return None;
        }
        let x = x as f32 / self.scale - 12.0;
        let offset = self.app_left();
        let app_width = (self.end - self.first) as f32 * 55.0;
        if (offset..offset + app_width).contains(&x) {
            return Some(Target::App(self.first + ((x - offset) / 55.0) as usize));
        }
        if self.overflow() {
            if self.first > 0 && (0.0..offset).contains(&x) {
                return Some(Target::Previous);
            }
            if self.end < self.total && (offset + app_width..offset + app_width + 26.0).contains(&x)
            {
                return Some(Target::Next);
            }
        }
        None
    }

    fn overflow(self) -> bool {
        self.end - self.first < self.total
    }

    fn app_left(self) -> f32 {
        if self.overflow() { 26.0 } else { 0.0 }
    }

    fn app_center(self, index: usize) -> f32 {
        (12.0 + self.app_left() + (index - self.first) as f32 * 55.0 + 27.5) * self.scale
    }
}

fn dpi_scale(dpi: u32) -> f32 {
    dpi.max(96) as f32 / 96.0
}

pub(super) struct Icon(Vec<u32>);

impl Icon {
    pub fn load(path: &Path) -> Option<Self> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut icon = ptr::null_mut();
        unsafe {
            SHDefExtractIconW(
                path.as_ptr(),
                0,
                0,
                &mut icon,
                ptr::null_mut(),
                ICON_PIXELS as u32,
            );
        }
        let result = if icon.is_null() {
            Self::rasterize(unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) })
        } else {
            let result = Self::rasterize(icon);
            unsafe { DestroyIcon(icon) };
            result
        };
        result.ok()
    }

    fn rasterize(icon: HICON) -> io::Result<Self> {
        let mut dib = Bitmap::new(ICON_PIXELS, ICON_PIXELS)?;
        let mut black = Vec::new();
        for background in [0xff000000, 0xffffffff] {
            dib.pixels().fill(background);
            unsafe {
                DrawIconEx(
                    dib.dc,
                    0,
                    0,
                    icon,
                    ICON_PIXELS,
                    ICON_PIXELS,
                    0,
                    ptr::null_mut(),
                    DI_NORMAL,
                );
                GdiFlush();
            }
            if black.is_empty() {
                black.extend_from_slice(dib.pixels());
            }
        }
        // Recover transparency from two backgrounds, including icons with a legacy GDI mask.
        for (dark, light) in black.iter_mut().zip(dib.pixels()) {
            let difference = [0, 8, 16]
                .into_iter()
                .map(|shift| (channel(*light, shift)).saturating_sub(channel(*dark, shift)))
                .max()
                .unwrap_or(0);
            let alpha = 255 - difference;
            let masked = |shift| channel(*dark, shift).min(alpha) << shift;
            *dark = (alpha << 24) | masked(16) | masked(8) | masked(0);
        }
        Ok(Self(black))
    }
}

pub(super) struct Bitmap {
    dc: HDC,
    image: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u32,
    width: i32,
    height: i32,
}

impl Bitmap {
    pub fn new(width: i32, height: i32) -> io::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = ptr::null_mut();
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let image =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, ptr::null_mut(), 0);
            if image.is_null() {
                let error = io::Error::last_os_error();
                DeleteDC(dc);
                return Err(error);
            }
            let previous = SelectObject(dc, image);
            if previous.is_null() {
                let error = io::Error::last_os_error();
                DeleteObject(image);
                DeleteDC(dc);
                return Err(error);
            }
            Ok(Self {
                dc,
                image,
                previous,
                pixels: pixels.cast(),
                width,
                height,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize) }
    }

    pub fn fits(&self, layout: Layout) -> bool {
        self.width == layout.width && self.height == layout.height
    }

    pub fn draw<'a>(
        &mut self,
        window: HWND,
        layout: Layout,
        hovered_x: Option<i32>,
        apps: impl Iterator<Item = (Option<&'a Icon>, bool, bool)>,
    ) -> io::Result<()> {
        let s = layout.scale;
        let width = self.width as f32;
        let bottom = self.height as f32;
        let top = s;
        self.pixels().fill(0);
        self.rounded([0.0, 0.0, width, bottom], 15.0 * s, |_, coverage| {
            color([10, 12, 20], 75.0 * coverage)
        });
        self.rounded(
            [s, top, width - s, bottom - 2.0 * s],
            14.0 * s,
            |y, coverage| {
                if y < top + s {
                    return color([131, 135, 158], 210.0 * coverage);
                }
                let shade = ((bottom - y) / (bottom - top)).clamp(0.0, 1.0);
                color(
                    [
                        25 + (17.0 * shade) as u8,
                        26 + (17.0 * shade) as u8,
                        38 + (18.0 * shade) as u8,
                    ],
                    222.0 * coverage,
                )
            },
        );
        for (index, (icon, running, active)) in (layout.first..layout.end).zip(apps) {
            let x = layout.app_center(index);
            let emphasis = hovered_x.map_or(0.0, |mouse| {
                (1.0 - (mouse as f32 - x).abs() / (67.0 * s)).max(0.0)
            });
            let size = ((31.0 + 7.0 * emphasis * emphasis) * s).round() as i32;
            let y = bottom - 11.0 * s;
            if emphasis > 0.0 {
                let halo = 0.5 * size as f32 + 4.0 * s;
                self.rounded(
                    [
                        x - halo,
                        (y - size as f32 - 2.0 * s).max(top),
                        x + halo,
                        y + 2.0 * s,
                    ],
                    8.0 * s,
                    |_, coverage| color([172, 160, 248], 52.0 * coverage * emphasis),
                );
            }
            if let Some(icon) = icon {
                self.icon(
                    icon,
                    (x - size as f32 * 0.5).round() as i32,
                    (y - size as f32).round() as i32,
                    size,
                );
            }
            if running {
                let half = if active { 6.0 * s } else { 2.0 * s };
                let dot = if active {
                    [204, 186, 255]
                } else {
                    [181, 185, 205]
                };
                self.rounded(
                    [x - half, bottom - 7.0 * s, x + half, bottom - 4.0 * s],
                    1.5 * s,
                    |_, coverage| color(dot, 255.0 * coverage),
                );
            }
        }
        if layout.overflow() {
            let y = bottom - 26.0 * s;
            self.chevron(25.0 * s, y, -1.0, s, layout.first != 0);
            self.chevron(width - 25.0 * s, y, 1.0, s, layout.end != layout.total);
        }

        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let origin = POINT {
            x: layout.origin.0,
            y: layout.origin.1,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let result = unsafe {
            UpdateLayeredWindow(
                window,
                ptr::null_mut(),
                &origin,
                &size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            )
        };
        if result == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn chevron(&mut self, x: f32, y: f32, direction: f32, scale: f32, enabled: bool) {
        let alpha = if enabled { 238.0 } else { 68.0 };
        let radius = scale.max(0.9);
        for step in -4i32..=4 {
            let cx = x + (2.0 - step.abs() as f32) * direction * scale;
            let cy = y + step as f32 * scale;
            self.rounded(
                [cx - radius, cy - radius, cx + radius, cy + radius],
                radius,
                |_, coverage| color([225, 222, 248], alpha * coverage),
            );
        }
    }

    fn icon(&mut self, icon: &Icon, x: i32, y: i32, size: i32) {
        let width = self.width;
        let height = self.height;
        let canvas = self.pixels();
        for row in 0.max(-y)..size.min(height - y) {
            for col in 0.max(-x)..size.min(width - x) {
                let source = ((row * ICON_PIXELS / size) * ICON_PIXELS + (col * ICON_PIXELS / size))
                    as usize;
                let target = ((y + row) * width + x + col) as usize;
                canvas[target] = over(icon.0[source], canvas[target]);
            }
        }
    }

    fn rounded(&mut self, bounds: [f32; 4], radius: f32, fill: impl Fn(f32, f32) -> u32) {
        let [left, top, right, bottom] = bounds;
        let width = self.width;
        let height = self.height;
        let canvas = self.pixels();
        for row in (top.floor() as i32).max(0)..(bottom.ceil() as i32).min(height) {
            let y = row as f32 + 0.5;
            for col in (left.floor() as i32).max(0)..(right.ceil() as i32).min(width) {
                let x = col as f32 + 0.5;
                let dx = (left + radius - x).max(x - (right - radius)).max(0.0);
                let dy = (top + radius - y).max(y - (bottom - radius)).max(0.0);
                let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                let index = (row * width + col) as usize;
                canvas[index] = over(fill(y, coverage), canvas[index]);
            }
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.image);
            DeleteDC(self.dc);
        }
    }
}

fn channel(pixel: u32, shift: u32) -> u32 {
    (pixel >> shift) & 255
}

fn color([r, g, b]: [u8; 3], alpha: f32) -> u32 {
    let alpha = alpha.round() as u32;
    let premultiply = |channel| (u32::from(channel) * alpha + 127) / 255;
    (alpha << 24) | (premultiply(r) << 16) | (premultiply(g) << 8) | premultiply(b)
}

fn over(source: u32, dest: u32) -> u32 {
    let alpha = channel(source, 24);
    if alpha == 0 {
        return dest;
    }
    let blend = |shift| {
        (channel(source, shift) + (channel(dest, shift) * (255 - alpha) + 127) / 255) << shift
    };
    blend(24) | blend(16) | blend(8) | blend(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_reserves_its_compact_height_and_bottom_gap() {
        let area = RECT {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 760,
        };
        for (dpi, height, gap) in [(96, 50, 4), (144, 75, 6)] {
            let layout = Layout::new(area, dpi, 3, 0);
            assert_eq!(layout.height, height);
            assert_eq!(Layout::reserved_height(dpi), height + gap);
            assert_eq!(layout.origin.1, area.bottom - height - gap);
        }
    }

    #[test]
    fn overflow_keeps_the_dock_centered_and_maps_visible_items_at_high_dpi() {
        let area = RECT {
            left: 100,
            top: 0,
            right: 700,
            bottom: 800,
        };
        let initial = Layout::new(area, 144, 10, 0);
        let y = initial.height / 2;
        assert!((2 * initial.origin.0 + initial.width - 800).abs() <= 1);
        assert!(initial.width < area.right - area.left);
        assert_eq!(initial.target(37, y), None);
        assert_eq!(initial.target(98, y), Some(Target::App(0)));
        assert_eq!(initial.target(initial.width - 37, y), Some(Target::Next));

        let last = Layout::new(area, 144, 10, usize::MAX);
        assert_eq!(last.end, 10);
        assert_eq!(last.target(37, y), Some(Target::Previous));
        assert_eq!(last.target(98, y), Some(Target::App(last.first)));
        assert_eq!(last.target(last.width - 37, y), None);

        let after_removal = Layout::new(area, 144, 2, last.first);
        assert_eq!(after_removal.first, 0);
        assert_eq!(after_removal.end, 2);
    }
}
