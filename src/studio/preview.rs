use eframe::egui::*;
use image::RgbImage;
use winbind_skin::platinum;

use crate::theme::{CustomWallpaper, Draft, Mode, WallpaperMode, WallpaperPosition};

use super::style::{CONTROL, LINE, SURFACE, TEXT, paint_title_band, swatch, title_button};

pub(super) fn texture(ctx: &Context, name: &str, image: &RgbImage) -> TextureHandle {
    let size = [image.width() as usize, image.height() as usize];
    ctx.load_texture(
        name,
        ColorImage::from_rgb(size, image.as_raw()),
        TextureOptions::LINEAR,
    )
}

pub(super) fn picture_texture(ctx: &Context, wallpaper: &CustomWallpaper) -> TextureHandle {
    let (width, height) = wallpaper.pixels.dimensions();
    let scale = (1000.0 / width.max(height) as f32).min(1.0);
    let preview = image::imageops::thumbnail(
        &wallpaper.pixels,
        (width as f32 * scale).round().max(1.0) as u32,
        (height as f32 * scale).round().max(1.0) as u32,
    );
    texture(ctx, &wallpaper.name, &preview)
}

pub(super) fn paint_wallpaper(
    painter: &Painter,
    rect: Rect,
    texture: &TextureHandle,
    fit: WallpaperPosition,
    original_size: Vec2,
) {
    let size = texture.size_vec2();
    let ratio = rect.size() / size;
    let image_size = match fit {
        WallpaperPosition::Fill => size * ratio.x.max(ratio.y),
        WallpaperPosition::Fit => size * ratio.x.min(ratio.y),
        WallpaperPosition::Stretch => rect.size(),
        WallpaperPosition::Center => original_size * (rect.width() / 1920.0),
    };
    painter.rect_filled(rect, 0, Color32::BLACK);
    painter.with_clip_rect(rect).image(
        texture.id(),
        Rect::from_center_size(rect.center(), image_size),
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

pub(super) fn paint_desktop(painter: &Painter, rect: Rect, texture: &TextureHandle, draft: &Draft) {
    if draft.wallpaper.mode() == WallpaperMode::Solid {
        painter.rect_filled(rect, 0, swatch(draft.wallpaper.solid_color));
    } else {
        let original_size = draft
            .wallpaper
            .picture()
            .filter(|_| draft.wallpaper.mode() == WallpaperMode::Picture)
            .map_or(vec2(1920.0, 1080.0), |wallpaper| {
                vec2(
                    wallpaper.pixels.width() as f32,
                    wallpaper.pixels.height() as f32,
                )
            });
        paint_wallpaper(painter, rect, texture, draft.fit, original_size);
    }
    let [r, g, b] = draft.accent;
    let accent = Color32::from_rgb(r, g, b);
    let platinum = draft.preset.platinum;
    let rounding = if platinum { 0 } else { 8 };
    let is_dark = draft.apps == Mode::Dark;
    let window_fill = if is_dark {
        Color32::from_rgb(29, 35, 49)
    } else if platinum {
        swatch(platinum::PAPER)
    } else {
        Color32::from_rgb(250, 251, 254)
    };
    let nav_fill = if is_dark {
        Color32::from_rgb(38, 45, 63)
    } else if platinum {
        CONTROL
    } else {
        Color32::from_rgb(230, 234, 245)
    };
    let ink = if is_dark {
        Color32::from_rgb(240, 243, 251)
    } else if platinum {
        TEXT
    } else {
        Color32::from_rgb(32, 43, 62)
    };
    let window = Rect::from_center_size(
        rect.center() - vec2(0.0, 10.0),
        vec2(rect.width() * 0.64, rect.height() * 0.62),
    );
    painter.rect_filled(
        window.translate(vec2(0.0, 5.0)).expand(3.0),
        rounding,
        Color32::from_black_alpha(58),
    );
    painter.rect_filled(window, rounding, window_fill);
    let title = Rect::from_min_size(window.min, vec2(window.width(), 30.0));
    painter.rect_filled(
        title,
        CornerRadius {
            nw: rounding,
            ne: rounding,
            sw: 0,
            se: 0,
        },
        nav_fill,
    );
    if platinum {
        let lane = title.shrink2(vec2(68.0, 0.0));
        paint_title_band(painter, title, lane, "檔案總管", true);
        for (offset, glyph) in [(54.0, "−"), (34.0, "□"), (14.0, "×")] {
            let button =
                Rect::from_center_size(title.right_center() - vec2(offset, 0.0), Vec2::splat(15.0));
            title_button(painter, button, glyph, CONTROL);
        }
    } else {
        painter.text(
            title.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            "檔案總管",
            FontId::proportional(13.0),
            ink,
        );
        for (offset, symbol) in [(46.0, "−"), (25.0, "□"), (7.0, "×")] {
            painter.text(
                title.right_center() - vec2(offset, 0.0),
                Align2::RIGHT_CENTER,
                symbol,
                FontId::proportional(13.0),
                ink,
            );
        }
    }
    let nav_width = (window.width() * 0.27).max(70.0);
    let nav = Rect::from_min_max(
        pos2(window.left(), title.bottom()),
        pos2(window.left() + nav_width, window.bottom()),
    );
    painter.rect_filled(
        nav,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: rounding,
            se: 0,
        },
        nav_fill,
    );
    painter.rect_filled(
        Rect::from_min_size(nav.min + vec2(6.0, 12.0), vec2(3.0, 18.0)),
        1,
        accent,
    );
    for (row, text) in ["首頁", "桌面", "圖片"].into_iter().enumerate() {
        painter.text(
            nav.min + vec2(14.0, 20.0 + 24.0 * row as f32),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(12.0),
            ink,
        );
    }
    painter.text(
        pos2(nav.right() + 15.0, title.bottom() + 20.0),
        Align2::LEFT_CENTER,
        "常用資料夾",
        FontId::proportional(13.0),
        ink,
    );
    let tile_width = ((window.width() - nav_width - 42.0) / 3.0).min(70.0);
    for (index, label) in ["桌面", "文件", "圖片"].into_iter().enumerate() {
        let tile = Rect::from_min_size(
            pos2(
                nav.right() + 15.0 + (tile_width + 6.0) * index as f32,
                title.bottom() + 38.0,
            ),
            vec2(tile_width, 47.0),
        );
        painter.rect_filled(tile, if platinum { 0 } else { 5 }, nav_fill);
        let icon = Rect::from_center_size(tile.center() - vec2(0.0, 7.0), vec2(19.0, 13.0));
        painter.rect_filled(
            icon.translate(vec2(-4.0, -3.0)).shrink2(vec2(4.0, 0.0)),
            2,
            accent,
        );
        painter.rect_filled(icon, 3, accent);
        painter.text(
            tile.center() + vec2(0.0, 13.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.0),
            ink,
        );
    }
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 30.0), rect.right_bottom());
    let bar_fill = if draft.system == Mode::Dark {
        Color32::from_rgb(19, 23, 34)
    } else if platinum {
        SURFACE
    } else {
        Color32::from_rgb(231, 236, 248)
    };
    let bar_ink = if draft.system == Mode::Dark {
        Color32::from_rgb(165, 176, 201)
    } else {
        Color32::from_rgb(54, 68, 91)
    };
    painter.rect_filled(bar, 0, bar_fill);
    if platinum {
        painter.rect_stroke(window, 0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        painter.hline(bar.x_range(), bar.top(), Stroke::new(1.0_f32, LINE));
    }
    draw_windows(painter, bar.center() - vec2(27.0, 0.0), 6.0, accent);
    for offset in [0.0, 27.0] {
        painter.rect_filled(
            Rect::from_center_size(bar.center() + vec2(offset, 0.0), vec2(11.0, 10.0)),
            2,
            bar_ink,
        );
    }
}

pub(super) fn draw_windows(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let gap = size * 0.21;
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            let offset = (size + gap) / 2.0;
            painter.rect_filled(
                Rect::from_center_size(center + vec2(x * offset, y * offset), Vec2::splat(size)),
                1,
                color,
            );
        }
    }
}
