mod custom;
mod wallpaper;
mod windows;

use serde::{Deserialize, Serialize};
use winbind_skin::platinum;

pub use custom::{
    SavedTheme, ThemeLibrary, checked_name, custom_directory, load_custom, open_custom_directory,
    save_custom,
};
pub use wallpaper::{CustomWallpaper, Wallpaper, WallpaperMode, artwork};
pub(crate) use windows::open_in_shell;
pub use windows::{apply, open_theme, personalization};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Light,
    Dark,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "淺色",
            Self::Dark => "深色",
        }
    }

    fn windows_value(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WallpaperPosition {
    Fill,
    Fit,
    Stretch,
    Center,
}

impl WallpaperPosition {
    pub const ALL: [Self; 4] = [Self::Fill, Self::Fit, Self::Stretch, Self::Center];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "填滿",
            Self::Fit => "等比例縮放",
            Self::Stretch => "延展",
            Self::Center => "置中",
        }
    }

    fn windows_value(self) -> u8 {
        match self {
            Self::Fill => 10,
            Self::Fit => 6,
            Self::Stretch => 2,
            Self::Center => 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Preset {
    pub id: PresetId,
    pub name: &'static str,
    pub accent: [u8; 3],
    pub colors: [[u8; 3]; 4],
    pub apps: Mode,
    pub system: Mode,
    pub phase: f32,
    pub platinum: bool,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetId {
    #[default]
    Platinum,
    Midnight,
    Tide,
    Coral,
    Mist,
}

pub const PRESETS: [Preset; 5] = [
    Preset {
        id: PresetId::Platinum,
        name: "白金",
        accent: platinum::ACCENT,
        colors: [
            platinum::DESKTOP,
            [114, 115, 170],
            [83, 85, 139],
            [103, 104, 159],
        ],
        apps: Mode::Light,
        system: Mode::Light,
        phase: 0.0,
        platinum: true,
    },
    Preset {
        id: PresetId::Midnight,
        name: "極夜",
        accent: [126, 132, 255],
        colors: [[8, 12, 38], [38, 48, 122], [127, 125, 246], [76, 215, 246]],
        apps: Mode::Dark,
        system: Mode::Dark,
        phase: 0.1,
        platinum: false,
    },
    Preset {
        id: PresetId::Tide,
        name: "潮汐",
        accent: [40, 187, 169],
        colors: [[6, 28, 37], [12, 87, 102], [57, 208, 180], [139, 236, 209]],
        apps: Mode::Dark,
        system: Mode::Dark,
        phase: 0.9,
        platinum: false,
    },
    Preset {
        id: PresetId::Coral,
        name: "珊瑚",
        accent: [207, 78, 108],
        colors: [
            [66, 29, 62],
            [143, 56, 94],
            [253, 141, 130],
            [255, 211, 164],
        ],
        apps: Mode::Light,
        system: Mode::Dark,
        phase: 1.7,
        platinum: false,
    },
    Preset {
        id: PresetId::Mist,
        name: "晨霧",
        accent: [51, 112, 180],
        colors: [
            [31, 57, 93],
            [70, 118, 162],
            [157, 208, 231],
            [231, 242, 250],
        ],
        apps: Mode::Light,
        system: Mode::Light,
        phase: 2.5,
        platinum: false,
    },
];

#[derive(Clone)]
pub struct Draft {
    pub preset: Preset,
    pub name: String,
    pub accent: [u8; 3],
    pub apps: Mode,
    pub system: Mode,
    pub fit: WallpaperPosition,
    pub wallpaper: Wallpaper,
}

impl Draft {
    pub fn new(preset: Preset) -> Self {
        Self {
            preset,
            name: preset.name.into(),
            accent: preset.accent,
            apps: preset.apps,
            system: preset.system,
            fit: WallpaperPosition::Fill,
            wallpaper: Wallpaper::new(preset.colors[0]),
        }
    }

    pub fn change_base(&mut self, preset: Preset) {
        if self.accent == self.preset.accent {
            self.accent = preset.accent;
        }
        if self.apps == self.preset.apps {
            self.apps = preset.apps;
        }
        if self.system == self.preset.system {
            self.system = preset.system;
        }
        if self.wallpaper.pattern_color == self.preset.colors[0] {
            self.wallpaper.pattern_color = preset.colors[0];
        }
        if self.wallpaper.solid_color == self.preset.colors[0] {
            self.wallpaper.solid_color = preset.colors[0];
        }
        self.preset = preset;
    }

    pub fn same_settings(&self, other: &Self) -> bool {
        self.preset.id == other.preset.id
            && self.name.trim() == other.name.trim()
            && self.accent == other.accent
            && self.apps == other.apps
            && self.system == other.system
            && self.fit == other.fit
            && self.wallpaper.same_settings(&other.wallpaper)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_base_updates_default_colors_and_preserves_custom_values() {
        let mut draft = Draft::new(PRESETS[0]);
        draft.name = "自訂主題".into();
        draft.accent = [1, 2, 3];
        draft.system = Mode::Dark;
        draft.fit = WallpaperPosition::Center;
        draft.wallpaper.pattern_color = [4, 5, 6];

        draft.change_base(PRESETS[4]);
        assert_eq!(draft.name, "自訂主題");
        assert!(draft.preset.id == PRESETS[4].id);
        assert_eq!(draft.accent, [1, 2, 3]);
        assert!(draft.system == Mode::Dark);
        assert!(draft.fit == WallpaperPosition::Center);
        assert_eq!(draft.wallpaper.pattern_color, [4, 5, 6]);
        assert_eq!(draft.wallpaper.solid_color, PRESETS[4].colors[0]);

        draft.change_base(PRESETS[1]);
        assert!(draft.apps == Mode::Dark);
        assert_eq!(draft.wallpaper.solid_color, PRESETS[1].colors[0]);
    }
}
