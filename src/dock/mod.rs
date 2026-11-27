mod paint;
mod windows;
mod work_area;

use std::{fs, io, path::PathBuf};

use serde::{Deserialize, Serialize};

pub use windows::{Dock, taskbar_auto_hide};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub enabled: bool,
    pub pins: Vec<PathBuf>,
}

impl Preferences {
    pub fn load() -> io::Result<Self> {
        match fs::read(Self::path()?) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let path = Self::path()?;
        let directory = path.parent().expect("preferences path has a parent");
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    fn path() -> io::Result<PathBuf> {
        let directory = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到 LOCALAPPDATA"))?;
        Ok(PathBuf::from(directory).join("WinBind").join("dock.json"))
    }
}
