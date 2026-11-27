use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Frame,
    Controls,
    Excluded,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Frame, Self::Controls, Self::Excluded];

    pub fn label(self) -> &'static str {
        match self {
            Self::Frame => "僅視窗框架",
            Self::Controls => "框架與相容控制項",
            Self::Excluded => "排除",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skin {
    Midnight,
    Tide,
    Coral,
    Mist,
    #[default]
    Platinum,
}

impl Skin {
    // This order also maps the enum discriminants passed to the Win32 subclass.
    pub const ALL: [Self; 5] = [
        Self::Midnight,
        Self::Tide,
        Self::Coral,
        Self::Mist,
        Self::Platinum,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Midnight => "極夜",
            Self::Tide => "潮汐",
            Self::Coral => "珊瑚",
            Self::Mist => "晨霧",
            Self::Platinum => "白金",
        }
    }

    pub fn colors(self) -> [u32; 3] {
        match self {
            Self::Midnight => [0x211d31, 0xc7ae8f, 0xfef7f3],
            Self::Tide => [0x4b3424, 0xcec369, 0xffffff],
            Self::Coral => [0x3c244e, 0x9387f7, 0xfff5ff],
            Self::Mist => [0xf9ebda, 0x94654b, 0x352718],
            Self::Platinum => {
                use crate::platinum::{FACE, INK, SHADOW, colorref};
                [colorref(FACE), colorref(SHADOW), colorref(INK)]
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Rule {
    pub executable: PathBuf,
    pub scope: Scope,
    pub skin: Skin,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AppRules {
    pub enabled: bool,
    #[serde(default = "default_retro_captions")]
    pub retro_captions: bool,
    pub rules: Vec<Rule>,
}

fn default_retro_captions() -> bool {
    true
}

impl Default for AppRules {
    fn default() -> Self {
        Self {
            enabled: true,
            retro_captions: default_retro_captions(),
            rules: Vec::new(),
        }
    }
}

impl AppRules {
    pub fn load() -> io::Result<Self> {
        let path = rules_path()?;
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let path = rules_path()?;
        let dir = path.parent().expect("rules path has a parent");
        fs::create_dir_all(dir)?;
        let mut file = NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    pub fn for_executable(&self, executable: &Path) -> Option<&Rule> {
        self.rules
            .iter()
            .find(|rule| same_executable(&rule.executable, executable))
    }

    pub fn control_skin(&self, rule: Option<&Rule>) -> Option<Skin> {
        match rule {
            Some(rule) if self.enabled && rule.scope == Scope::Controls => Some(rule.skin),
            None if self.enabled && self.retro_captions => Some(Skin::Platinum),
            _ => None,
        }
    }

    pub fn has_active_skins(&self) -> bool {
        self.enabled
            && (self.retro_captions || self.rules.iter().any(|rule| rule.scope != Scope::Excluded))
    }
}

pub fn same_executable(left: &Path, right: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;

    // Compare using Windows ordinal casing and retain unpaired UTF-16 code units.
    let left: Vec<_> = without_verbatim_prefix(left).encode_wide().collect();
    let right: Vec<_> = without_verbatim_prefix(right).encode_wide().collect();
    unsafe {
        windows_sys::Win32::Globalization::CompareStringOrdinal(
            left.as_ptr(),
            left.len() as i32,
            right.as_ptr(),
            right.len() as i32,
            1,
        ) == 2
    }
}

fn without_verbatim_prefix(path: &Path) -> &OsStr {
    let Some(path_str) = path.to_str() else {
        return path.as_os_str();
    };
    match path_str.strip_prefix(r"\\?\") {
        Some(tail) if tail.as_bytes().get(1) == Some(&b':') => OsStr::new(tail),
        _ => path.as_os_str(),
    }
}

pub const CONTROL_STATUS: *const u16 = windows_sys::w!("WinBind.Controls");

pub fn high_contrast() -> bool {
    use windows_sys::Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
    };
    let mut state = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            state.cbSize,
            (&mut state as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && state.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

fn rules_path() -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到 LOCALAPPDATA"))?;
    Ok(PathBuf::from(local).join("WinBind").join("app-skins.json"))
}
