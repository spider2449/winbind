use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    CustomWallpaper, Draft, Mode, PRESETS, PresetId, Result, WallpaperMode, WallpaperPosition,
    windows::open_in_shell,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    name: String,
    #[serde(default)]
    base: PresetId,
    accent: Option<[u8; 3]>,
    apps: Option<Mode>,
    system: Option<Mode>,
    position: Option<WallpaperPosition>,
    wallpaper: Option<WallpaperFile>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
enum WallpaperFile {
    Pattern {
        #[serde(skip_serializing_if = "Option::is_none")]
        color: Option<[u8; 3]>,
    },
    Solid {
        color: [u8; 3],
    },
    Picture {
        path: PathBuf,
    },
}

impl ThemeFile {
    fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path)?;
        let mut theme: Self =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))?;
        theme.name = checked_name(&theme.name)?.into();
        Ok(theme)
    }

    fn into_draft(self, directory: &Path) -> Result<(Draft, Option<PathBuf>)> {
        let preset = PRESETS
            .into_iter()
            .find(|preset| preset.id == self.base)
            .expect("each preset ID has a built-in preset");
        let mut draft = Draft::new(preset);
        draft.name = self.name;
        draft.accent = self.accent.unwrap_or(preset.accent);
        draft.apps = self.apps.unwrap_or(preset.apps);
        draft.system = self.system.unwrap_or(preset.system);
        draft.fit = self.position.unwrap_or(WallpaperPosition::Fill);
        let mut picture_path = None;
        match self.wallpaper {
            Some(WallpaperFile::Pattern { color: Some(color) }) => {
                draft.wallpaper.pattern_color = color;
            }
            Some(WallpaperFile::Solid { color }) => {
                draft.wallpaper.solid_color = color;
                draft.wallpaper.select(WallpaperMode::Solid);
            }
            Some(WallpaperFile::Picture { path }) => {
                let resolved = directory.join(&path);
                let picture = CustomWallpaper::load(&resolved)
                    .map_err(|error| format!("無法讀取桌布 {}。{error}", resolved.display()))?;
                draft.wallpaper.set_picture(picture);
                picture_path = Some(path);
            }
            _ => {}
        }
        Ok((draft, picture_path))
    }
}

pub fn custom_directory() -> io::Result<PathBuf> {
    let local = env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到 LOCALAPPDATA"))?;
    Ok(PathBuf::from(local).join("WinBind").join("CustomThemes"))
}

pub fn open_custom_directory() -> Result<()> {
    let directory = custom_directory()?;
    fs::create_dir_all(&directory)?;
    open_in_shell(directory.as_os_str())
}

#[derive(Default)]
pub struct ThemeLibrary {
    pub entries: Vec<ThemeEntry>,
    pub errors: Vec<String>,
}

pub struct ThemeEntry {
    pub path: PathBuf,
    pub name: String,
}

impl ThemeLibrary {
    pub fn scan(directory: &Path) -> Result<Self> {
        let files = match fs::read_dir(directory) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
        };
        let mut paths = Vec::new();
        for entry in files {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
                && path.is_file()
            {
                paths.push(path);
            }
        }
        paths.sort();
        let mut library = Self::default();
        for path in paths {
            match ThemeFile::read(&path) {
                Ok(theme) => library.entries.push(ThemeEntry {
                    path,
                    name: theme.name,
                }),
                Err(error) => library.errors.push(file_error(&path, &error)),
            }
        }
        Ok(library)
    }
}

pub struct SavedTheme {
    pub path: PathBuf,
    pub draft: Draft,
    picture_path: Option<PathBuf>,
}

pub fn load_custom(path: &Path) -> Result<SavedTheme> {
    let path = std::path::absolute(path)?;
    let directory = path.parent().ok_or("請選擇 WinBind JSON 主題檔")?;
    let (draft, picture_path) = ThemeFile::read(&path)
        .and_then(|theme| theme.into_draft(directory))
        .map_err(|error| file_error(&path, &error))?;
    Ok(SavedTheme {
        path,
        draft,
        picture_path,
    })
}

pub fn save_custom(
    path: &Path,
    draft: &Draft,
    previous: Option<&SavedTheme>,
) -> Result<SavedTheme> {
    let path = std::path::absolute(path)?;
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("請使用 .json 作為主題副檔名".into());
    }
    let directory = path.parent().ok_or("請選擇主題檔的儲存位置")?;
    let name = checked_name(&draft.name)?;

    let mut assets = None;
    let mut picture_path = None;
    let wallpaper = match draft.wallpaper.mode() {
        WallpaperMode::Pattern => WallpaperFile::Pattern {
            color: Some(draft.wallpaper.pattern_color),
        },
        WallpaperMode::Solid => WallpaperFile::Solid {
            color: draft.wallpaper.solid_color,
        },
        WallpaperMode::Picture => {
            let reusable = previous
                .filter(|previous| {
                    previous.path == path && previous.draft.wallpaper.same_picture(&draft.wallpaper)
                })
                .and_then(|previous| previous.picture_path.as_ref())
                .filter(|asset| directory.join(asset).is_file());
            let path = if let Some(asset) = reusable {
                asset.clone()
            } else {
                let folder = tempfile::Builder::new()
                    .prefix("wallpaper-")
                    .tempdir_in(directory)?;
                let filename = "wallpaper.png";
                draft
                    .wallpaper
                    .picture()
                    .expect("selected wallpaper picture")
                    .pixels
                    .save(folder.path().join(filename))?;
                let path = PathBuf::from(folder.path().file_name().expect("wallpaper folder name"))
                    .join(filename);
                assets = Some(folder);
                path
            };
            picture_path = Some(path.clone());
            WallpaperFile::Picture { path }
        }
    };
    let file = ThemeFile {
        name: name.into(),
        base: draft.preset.id,
        accent: Some(draft.accent),
        apps: Some(draft.apps),
        system: Some(draft.system),
        position: Some(draft.fit),
        wallpaper: Some(wallpaper),
    };
    let mut staged = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer_pretty(staged.as_file_mut(), &file)?;
    staged.as_file().sync_all()?;
    staged.persist(&path)?;
    if let Some(folder) = assets {
        let _ = folder.keep();
    }
    let mut draft = draft.clone();
    draft.name = file.name;
    Ok(SavedTheme {
        path,
        draft,
        picture_path,
    })
}

pub fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err("主題名稱必須包含文字且不能含有控制字元".into());
    }
    Ok(name)
}

fn file_error(path: &Path, error: &dyn std::fmt::Display) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    format!("無法讀取主題 {}。{error}", name.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    #[test]
    fn discovers_example_and_reports_an_invalid_theme() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("forest.JSON");
        fs::write(&path, include_str!("../../examples/themes/forest.json"))?;
        fs::write(
            folder.path().join("invalid.json"),
            r#"{"name":"Invalid","accent":[256,0,0]}"#,
        )?;
        fs::write(folder.path().join("windows.theme"), "[Theme]")?;

        let library = ThemeLibrary::scan(folder.path())?;
        assert_eq!(library.entries.len(), 1);
        assert_eq!(library.entries[0].path, path);
        assert_eq!(library.entries[0].name, "森林");
        assert_eq!(library.errors.len(), 1);
        assert!(library.errors[0].contains("invalid.json"));

        let draft = load_custom(&path)?.draft;
        assert!(draft.preset.id == PresetId::Tide);
        assert!(draft.apps == Mode::Dark && draft.system == Mode::Dark);
        assert_eq!(draft.accent, [143, 205, 136]);
        assert_eq!(draft.wallpaper.pattern_color, [14, 57, 39]);
        Ok(())
    }

    #[test]
    fn loads_relative_picture_and_exports_a_movable_copy() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let image_dir = folder.path().join("圖片 assets");
        fs::create_dir(&image_dir)?;
        let pixels = RgbImage::from_pixel(19, 13, Rgb([42, 81, 190]));
        pixels.save(image_dir.join("桌布.png"))?;
        let source = folder.path().join("source.json");
        fs::write(
            &source,
            r#"{"name":"自訂圖片","position":"center","wallpaper":{"mode":"picture","path":"圖片 assets/桌布.png"}}"#,
        )?;

        let saved = load_custom(&source)?;
        let mut draft = saved.draft.clone();
        assert!(draft.preset.id == PresetId::Platinum);
        assert!(draft.fit == WallpaperPosition::Center);
        assert_eq!(draft.wallpaper.picture().unwrap().pixels, pixels);

        draft.name = "更名後的圖片主題".into();
        let updated = save_custom(&source, &draft, Some(&saved))?;
        assert_eq!(updated.picture_path, saved.picture_path);
        assert_eq!(load_custom(&source)?.draft.name, draft.name);

        let export_dir = folder.path().join("export");
        fs::create_dir(&export_dir)?;
        let filename = "自訂圖片.json";
        let copy = save_custom(&export_dir.join(filename), &draft, Some(&updated))?;
        assert_ne!(copy.picture_path, updated.picture_path);
        assert!(export_dir.join(copy.picture_path.unwrap()).is_file());
        let moved_dir = folder.path().join("moved");
        fs::rename(export_dir, &moved_dir)?;
        let draft = load_custom(&moved_dir.join(filename))?.draft;
        assert_eq!(draft.name, "更名後的圖片主題");
        assert!(draft.wallpaper.mode() == WallpaperMode::Picture);
        assert!(draft.fit == WallpaperPosition::Center);
        assert_eq!(draft.wallpaper.picture().unwrap().pixels, pixels);
        Ok(())
    }

    #[test]
    fn round_trips_edited_pattern_and_solid_wallpaper() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edited.json");
        let mut draft = Draft::new(PRESETS[2]);
        draft.name = "  自訂潮汐  ".into();
        draft.apps = Mode::Light;
        draft.accent = [1, 2, 3];
        draft.wallpaper.pattern_color = [10, 20, 30];
        save_custom(&path, &draft, None)?;
        let saved = load_custom(&path)?;
        let mut loaded = saved.draft.clone();
        assert_eq!(loaded.name, "自訂潮汐");
        assert!(draft.same_settings(&loaded));
        assert!(loaded.preset.id == draft.preset.id);
        assert!(loaded.apps == Mode::Light && loaded.system == Mode::Dark);
        assert_eq!(loaded.accent, draft.accent);
        assert!(loaded.wallpaper.mode() == WallpaperMode::Pattern);
        assert_eq!(loaded.wallpaper.pattern_color, [10, 20, 30]);

        loaded.wallpaper.select(WallpaperMode::Solid);
        loaded.wallpaper.solid_color = [40, 50, 60];
        assert!(!loaded.same_settings(&saved.draft));
        save_custom(&path, &loaded, Some(&saved))?;
        let loaded = load_custom(&path)?.draft;
        assert!(loaded.wallpaper.mode() == WallpaperMode::Solid);
        assert_eq!(loaded.wallpaper.solid_color, [40, 50, 60]);
        Ok(())
    }

    #[test]
    fn invalid_display_name_leaves_the_existing_theme_intact() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("theme.json");
        let saved = save_custom(&path, &Draft::new(PRESETS[0]), None)?;
        let mut draft = saved.draft.clone();
        draft.name = "  ".into();
        assert!(save_custom(&path, &draft, Some(&saved)).is_err());
        draft.name = "invalid\nname".into();
        assert!(save_custom(&path, &draft, Some(&saved)).is_err());
        assert!(load_custom(&path)?.draft.same_settings(&saved.draft));
        Ok(())
    }
}
