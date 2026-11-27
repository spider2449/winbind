use std::{path::Path, sync::Arc};

use image::{Rgb, RgbImage};

use super::{Preset, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WallpaperMode {
    Pattern,
    Solid,
    Picture,
}

#[derive(Clone)]
pub struct Wallpaper {
    mode: WallpaperMode,
    pub pattern_color: [u8; 3],
    pub solid_color: [u8; 3],
    picture: Option<Arc<CustomWallpaper>>,
}

impl Wallpaper {
    pub(super) fn new(color: [u8; 3]) -> Self {
        Self {
            mode: WallpaperMode::Pattern,
            pattern_color: color,
            solid_color: color,
            picture: None,
        }
    }

    pub fn mode(&self) -> WallpaperMode {
        self.mode
    }

    pub fn select(&mut self, mode: WallpaperMode) -> bool {
        if self.mode == mode || (mode == WallpaperMode::Picture && self.picture.is_none()) {
            return false;
        }
        self.mode = mode;
        true
    }

    pub fn picture(&self) -> Option<&CustomWallpaper> {
        self.picture.as_deref()
    }

    pub fn set_picture(&mut self, picture: CustomWallpaper) {
        self.picture = Some(Arc::new(picture));
        self.mode = WallpaperMode::Picture;
    }

    pub(super) fn same_picture(&self, other: &Self) -> bool {
        self.picture
            .as_ref()
            .zip(other.picture.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    }

    pub(super) fn same_settings(&self, other: &Self) -> bool {
        self.mode == other.mode
            && match self.mode {
                WallpaperMode::Pattern => self.pattern_color == other.pattern_color,
                WallpaperMode::Solid => self.solid_color == other.solid_color,
                WallpaperMode::Picture => self.same_picture(other),
            }
    }
}

pub struct CustomWallpaper {
    pub name: String,
    pub pixels: RgbImage,
}

impl CustomWallpaper {
    pub fn load(path: &Path) -> Result<Self> {
        let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16_384);
        limits.max_image_height = Some(16_384);
        reader.limits(limits);
        Ok(Self {
            name: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            pixels: reader.decode()?.into_rgb8(),
        })
    }
}

pub fn artwork(preset: Preset, color: [u8; 3], width: u32, height: u32) -> RgbImage {
    let original = preset.colors[0];
    let [base, mid, bright, pale] = preset.colors.map(|shade| {
        std::array::from_fn(|i| {
            let offset = i16::from(shade[i]) - i16::from(original[i]);
            (i16::from(color[i]) + offset).clamp(0, 255) as u8
        })
    });
    if preset.platinum {
        // Render the same small embossed diamond repeat in the preview and the saved wallpaper.
        let tile = (width / 12).max(12);
        return RgbImage::from_fn(width, height, |x, y| {
            let offset = (y / tile % 2) * (tile / 2);
            let dx = ((x + offset) % tile).abs_diff(tile / 2);
            let dy = (y % tile).abs_diff(tile / 2);
            let radius = tile / 5;
            Rgb(match (dx + dy, y % tile < tile / 2) {
                (distance, true) if distance == radius => mid,
                (distance, false) if distance == radius => bright,
                (distance, _) if distance < radius => pale,
                _ => base,
            })
        });
    }
    let mut img = RgbImage::new(width, height);
    if width == 0 || height == 0 {
        return img;
    }
    let columns: Vec<_> = (0..width)
        .map(|x| {
            let u = x as f32 / width as f32;
            let angle = u * 5.4 + preset.phase;
            let ridge = 0.62 - 0.25 * u + 0.17 * angle.sin() + 0.045 * (2.1 * angle).cos();
            let lower = ridge + 0.23 + 0.048 * (angle * 1.35).sin();
            (angle, ridge, lower, (u - 0.75).powi(2), x.wrapping_mul(73))
        })
        .collect();
    for (y, row) in img
        .as_mut()
        .chunks_exact_mut(width as usize * 3)
        .enumerate()
    {
        let v = y as f32 / height as f32;
        let vertical_radial = 0.68 * (v - 0.19).powi(2);
        let row_grain = (y as u32).wrapping_mul(151);
        let (pixels, _) = row.as_chunks_mut::<3>();
        for (&(angle, ridge, lower, horizontal_radial, column_grain), pixel) in
            columns.iter().zip(pixels)
        {
            let color = if v >= lower {
                let edge = (-(v - lower) * 12.0).exp() * 0.78;
                blend(base, bright, edge)
            } else if v >= ridge {
                let distance = v - ridge;
                let edge = (-distance * 15.0).exp() * 0.85;
                let sheen = ((distance * 13.0 + angle).sin() * 0.5 + 0.5) * 0.18;
                let surface = blend(mid, bright, (edge + sheen).min(1.0));
                blend(surface, pale, (-distance * 100.0).exp() * 0.65)
            } else {
                let radial = horizontal_radial + vertical_radial;
                let sky = blend(base, mid, (0.78 - 1.55 * radial).clamp(0.0, 1.0));
                let behind = (-(v - ridge).abs() * 17.0).exp() * 0.40;
                blend(sky, bright, behind)
            };
            let grain = ((column_grain ^ row_grain) % 7) as i16 - 3;
            *pixel = color.map(|value| (value as i16 + grain).clamp(0, 255) as u8);
        }
    }
    img
}

fn blend(from: [u8; 3], to: [u8; 3], amount: f32) -> [u8; 3] {
    std::array::from_fn(|i| {
        (from[i] as f32 + (to[i] as f32 - from[i] as f32) * amount).round() as u8
    })
}
