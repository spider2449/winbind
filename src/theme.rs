use std::{
    env, fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
    sync::Arc,
};

use image::{Rgb, RgbImage};
use winbind_skin::platinum;
use windows_sys::Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    },
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, PartialEq, Eq)]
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

#[derive(Clone, Copy, PartialEq, Eq)]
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
    pub name: &'static str,
    pub accent: [u8; 3],
    pub colors: [[u8; 3]; 4],
    pub apps: Mode,
    pub system: Mode,
    pub phase: f32,
    pub platinum: bool,
}

pub const PRESETS: [Preset; 5] = [
    Preset {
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
        name: "極夜",
        accent: [126, 132, 255],
        colors: [[8, 12, 38], [38, 48, 122], [127, 125, 246], [76, 215, 246]],
        apps: Mode::Dark,
        system: Mode::Dark,
        phase: 0.1,
        platinum: false,
    },
    Preset {
        name: "潮汐",
        accent: [40, 187, 169],
        colors: [[6, 28, 37], [12, 87, 102], [57, 208, 180], [139, 236, 209]],
        apps: Mode::Dark,
        system: Mode::Dark,
        phase: 0.9,
        platinum: false,
    },
    Preset {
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
    pub accent: [u8; 3],
    pub apps: Mode,
    pub system: Mode,
    pub fit: WallpaperPosition,
    pub wallpaper: Option<Arc<CustomWallpaper>>,
}

impl Draft {
    pub fn new(preset: Preset) -> Self {
        Self {
            preset,
            accent: preset.accent,
            apps: preset.apps,
            system: preset.system,
            fit: WallpaperPosition::Fill,
            wallpaper: None,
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

pub fn artwork(preset: Preset, width: u32, height: u32) -> RgbImage {
    let [base, mid, bright, pale] = preset.colors;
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

fn theme_text(draft: &Draft, wallpaper: &Path) -> String {
    let [r, g, b] = draft.accent;
    format!(
        "[Theme]\r\nDisplayName=WinBind · {name}\r\n\r\n\
         [Control Panel\\Desktop]\r\nWallpaper={wallpaper}\r\nTileWallpaper=0\r\nWallpaperStyle={fit}\r\n\r\n\
         [VisualStyles]\r\nPath=%ResourceDir%\\Themes\\Aero\\Aero.msstyles\r\n\
         ColorStyle=NormalColor\r\nSize=NormalSize\r\nAutoColorization=0\r\n\
         ColorizationColor=0xC4{r:02X}{g:02X}{b:02X}\r\nSystemMode={system}\r\nAppMode={apps}\r\n\r\n\
         [MasterThemeSelector]\r\nMTSM=RJSPBS\r\n",
        name = draft.preset.name,
        wallpaper = wallpaper.display(),
        fit = draft.fit.windows_value(),
        system = draft.system.windows_value(),
        apps = draft.apps.windows_value(),
    )
}

struct PreparedTheme {
    directory: tempfile::TempDir,
    path: PathBuf,
}

fn prepare(draft: &Draft, directory: &Path) -> Result<PreparedTheme> {
    fs::create_dir_all(directory)?;
    let directory = tempfile::Builder::new()
        .prefix("theme-")
        .tempdir_in(directory)?;
    let wallpaper = directory.path().join("wallpaper.png");
    match &draft.wallpaper {
        Some(custom) => custom.pixels.save(&wallpaper)?,
        None => artwork(draft.preset, 1920, 1080).save(&wallpaper)?,
    }
    let absolute_wallpaper = std::path::absolute(&wallpaper)?;
    let path = directory.path().join("WinBind.theme");
    let contents: Vec<u8> = std::iter::once(0xFEFFu16)
        .chain(theme_text(draft, &absolute_wallpaper).encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    fs::write(&path, contents)?;
    Ok(PreparedTheme { directory, path })
}

pub fn apply(draft: &Draft) -> Result<()> {
    let local = env::var_os("LOCALAPPDATA").ok_or("找不到 LOCALAPPDATA")?;
    let prepared = prepare(draft, &PathBuf::from(local).join("WinBind").join("Themes"))?;
    open_theme(&prepared.path)?;
    // Windows resolves wallpaper paths after accepting the shell request.
    let _ = prepared.directory.keep();
    Ok(())
}

pub fn open_theme(path: &Path) -> Result<()> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    if !extension.is_some_and(|extension| {
        ["theme", "themepack", "deskthemepack"]
            .iter()
            .any(|allowed| extension.eq_ignore_ascii_case(allowed))
    }) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "請選擇 Windows 主題檔").into());
    }
    if !path.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "找不到主題檔案").into());
    }
    open_in_shell(std::path::absolute(path)?.as_os_str())
}

pub fn personalization() -> Result<()> {
    open_in_shell(std::ffi::OsStr::new("ms-settings:themes"))
}

fn open_in_shell(target: &std::ffi::OsStr) -> Result<()> {
    let com = unsafe {
        CoInitializeEx(
            ptr::null_mut(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    if com < 0 && com != RPC_E_CHANGED_MODE {
        return Err(
            io::Error::other(format!("無法初始化 Windows 元件（0x{:08X}）", com as u32)).into(),
        );
    }
    let target: Vec<u16> = target.encode_wide().chain(Some(0)).collect();
    let verb = [b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if com >= 0 {
        unsafe { CoUninitialize() };
    }
    if result <= 32 {
        return Err(io::Error::other(format!(
            "Windows 無法開啟主題或設定（ShellExecute {result}）"
        ))
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::WindowsProgramming::GetPrivateProfileStringW;

    #[test]
    fn generates_windows_theme_with_utf16_and_existing_wallpaper() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut draft = Draft::new(PRESETS[0]);
        draft.apps = Mode::Light;
        draft.fit = WallpaperPosition::Center;
        draft.accent = [0x12, 0xAB, 0x03];
        draft.wallpaper = Some(Arc::new(CustomWallpaper {
            name: "測試.png".into(),
            pixels: RgbImage::from_pixel(19, 13, Rgb([42, 81, 190])),
        }));
        let prepared = prepare(&draft, &temp.path().join("主題 圖片"))?;
        let bytes = fs::read(&prepared.path)?;
        assert_eq!(&bytes[..2], &[0xff, 0xfe]);
        let path: Vec<u16> = prepared
            .path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let read_value = |section: &str, key: &str| {
            let section: Vec<u16> = section.encode_utf16().chain(Some(0)).collect();
            let key: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
            let mut result = [0; 1024];
            let len = unsafe {
                GetPrivateProfileStringW(
                    section.as_ptr(),
                    key.as_ptr(),
                    ptr::null(),
                    result.as_mut_ptr(),
                    result.len() as u32,
                    path.as_ptr(),
                )
            };
            String::from_utf16(&result[..len as usize])
        };
        assert_eq!(
            image::open(read_value("Control Panel\\Desktop", "Wallpaper")?)?.into_rgb8(),
            draft.wallpaper.unwrap().pixels
        );
        assert_eq!(read_value("Theme", "DisplayName")?, "WinBind · 白金");
        assert_eq!(read_value("VisualStyles", "SystemMode")?, "Light");
        assert_eq!(read_value("VisualStyles", "AppMode")?, "Light");
        assert_eq!(
            read_value("VisualStyles", "ColorizationColor")?,
            "0xC412AB03"
        );
        assert_eq!(read_value("Control Panel\\Desktop", "WallpaperStyle")?, "0");
        Ok(())
    }
}
