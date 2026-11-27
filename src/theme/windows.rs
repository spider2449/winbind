use std::{
    env, fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr,
};

use windows_sys::Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    },
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
};

use image::{Rgb, RgbImage};

use super::{Draft, Result, WallpaperMode, WallpaperPosition, artwork};

fn theme_text(draft: &Draft, wallpaper: &Path) -> String {
    let [r, g, b] = draft.accent;
    let fit = if draft.wallpaper.mode() == WallpaperMode::Solid {
        WallpaperPosition::Stretch
    } else {
        draft.fit
    };
    format!(
        "[Theme]\r\nDisplayName=WinBind · {name}\r\n\r\n\
         [Control Panel\\Desktop]\r\nWallpaper={wallpaper}\r\nTileWallpaper=0\r\nWallpaperStyle={fit}\r\n\r\n\
         [VisualStyles]\r\nPath=%ResourceDir%\\Themes\\Aero\\Aero.msstyles\r\n\
         ColorStyle=NormalColor\r\nSize=NormalSize\r\nAutoColorization=0\r\n\
         ColorizationColor=0xC4{r:02X}{g:02X}{b:02X}\r\nSystemMode={system}\r\nAppMode={apps}\r\n\r\n\
         [MasterThemeSelector]\r\nMTSM=RJSPBS\r\n",
        name = draft.name,
        wallpaper = wallpaper.display(),
        fit = fit.windows_value(),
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
    match draft.wallpaper.mode() {
        WallpaperMode::Picture => {
            let picture = draft
                .wallpaper
                .picture()
                .expect("selected wallpaper picture");
            picture.pixels.save(&wallpaper)?;
        }
        WallpaperMode::Pattern => {
            artwork(draft.preset, draft.wallpaper.pattern_color, 1920, 1080).save(&wallpaper)?;
        }
        WallpaperMode::Solid => {
            RgbImage::from_pixel(16, 16, Rgb(draft.wallpaper.solid_color)).save(&wallpaper)?;
        }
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

pub(super) fn open_in_shell(target: &std::ffi::OsStr) -> Result<()> {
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
    use crate::theme::{CustomWallpaper, Mode, PRESETS};
    use windows_sys::Win32::System::WindowsProgramming::GetPrivateProfileStringW;

    fn read_value(path: &Path, section: &str, key: &str) -> Result<String> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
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
        Ok(String::from_utf16(&result[..len as usize])?)
    }

    #[test]
    fn generates_windows_theme_with_utf16_and_existing_wallpaper() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut draft = Draft::new(PRESETS[0]);
        draft.apps = Mode::Light;
        draft.fit = WallpaperPosition::Center;
        draft.accent = [0x12, 0xAB, 0x03];
        let pixels = RgbImage::from_pixel(19, 13, Rgb([42, 81, 190]));
        draft.wallpaper.set_picture(CustomWallpaper {
            name: "測試.png".into(),
            pixels: pixels.clone(),
        });
        assert!(draft.wallpaper.select(WallpaperMode::Solid));
        assert!(draft.wallpaper.select(WallpaperMode::Pattern));
        assert!(draft.wallpaper.select(WallpaperMode::Picture));
        let prepared = prepare(&draft, &temp.path().join("主題 圖片"))?;
        let bytes = fs::read(&prepared.path)?;
        assert_eq!(&bytes[..2], &[0xff, 0xfe]);
        let read = |section, key| read_value(&prepared.path, section, key);
        assert_eq!(
            image::open(read("Control Panel\\Desktop", "Wallpaper")?)?.into_rgb8(),
            pixels
        );
        assert_eq!(read("Theme", "DisplayName")?, "WinBind · 白金");
        assert_eq!(read("VisualStyles", "SystemMode")?, "Light");
        assert_eq!(read("VisualStyles", "AppMode")?, "Light");
        assert_eq!(read("VisualStyles", "ColorizationColor")?, "0xC412AB03");
        assert_eq!(read("Control Panel\\Desktop", "WallpaperStyle")?, "0");
        Ok(())
    }

    #[test]
    fn exports_colored_pattern_and_solid_wallpapers() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut draft = Draft::new(PRESETS[0]);
        draft.name = "自訂白金".into();
        let color = [180, 70, 30];
        let desktop = "Control Panel\\Desktop";
        draft.fit = WallpaperPosition::Center;

        draft.wallpaper.pattern_color = color;
        let pattern = prepare(&draft, temp.path())?;
        assert_eq!(
            read_value(&pattern.path, "Theme", "DisplayName")?,
            "WinBind · 自訂白金"
        );
        assert_eq!(read_value(&pattern.path, desktop, "WallpaperStyle")?, "0");
        let picture = image::open(read_value(&pattern.path, desktop, "Wallpaper")?)?.into_rgb8();
        assert_eq!(picture.get_pixel(0, 0), &Rgb(color));
        assert_eq!(picture.get_pixel(80, 80), &Rgb([185, 75, 34]));

        assert!(draft.wallpaper.select(WallpaperMode::Solid));
        draft.wallpaper.solid_color = color;
        let solid = prepare(&draft, temp.path())?;
        assert_eq!(read_value(&solid.path, desktop, "WallpaperStyle")?, "2");
        let picture = image::open(read_value(&solid.path, desktop, "Wallpaper")?)?.into_rgb8();
        assert!(picture.pixels().all(|pixel| *pixel == Rgb(color)));
        Ok(())
    }
}
