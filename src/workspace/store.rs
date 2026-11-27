use std::{
    fs, io,
    path::{Path, PathBuf},
};

use super::Snapshot;

pub(super) const VERSION: u32 = 1;

pub(crate) struct Saved {
    pub path: PathBuf,
    pub snapshot: Snapshot,
}

#[derive(Default)]
pub(crate) struct Library {
    pub entries: Vec<Saved>,
    pub errors: Vec<String>,
}

impl Library {
    pub fn load() -> io::Result<Self> {
        Self::load_from(&directory()?)
    }

    pub(super) fn load_from(directory: &Path) -> io::Result<Self> {
        let files = match fs::read_dir(directory) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut library = Self::default();
        for file in files {
            let file = match file {
                Ok(file) => file,
                Err(error) => {
                    library.errors.push(error.to_string());
                    continue;
                }
            };
            let name = file.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("layout-") || !name.ends_with(".json") {
                continue;
            }
            let path = file.path();
            match read(&path) {
                Ok(snapshot) => library.entries.push(Saved { path, snapshot }),
                Err(error) => library.errors.push(format!("{name} · {error}")),
            }
        }
        library.entries.sort_by(|a, b| {
            a.snapshot
                .name
                .cmp(&b.snapshot.name)
                .then_with(|| a.path.cmp(&b.path))
        });
        Ok(library)
    }
}

fn read(path: &Path) -> io::Result<Snapshot> {
    let snapshot: Snapshot = serde_json::from_reader(io::BufReader::new(fs::File::open(path)?))?;
    if snapshot.version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "不支援此快照版本。",
        ));
    }
    if snapshot.name.trim().is_empty()
        || snapshot.windows.is_empty()
        || snapshot
            .displays
            .iter()
            .any(|display| !display.bounds.valid() || !display.work.valid())
        || snapshot.windows.iter().any(|slot| {
            slot.display >= snapshot.displays.len()
                || !slot.relative.valid()
                || !slot.label.executable.is_absolute()
                || slot.label.class.is_empty()
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "快照的視窗或螢幕資料無效。",
        ));
    }
    Ok(snapshot)
}

pub(super) fn write(snapshot: Snapshot) -> io::Result<Saved> {
    write_to(snapshot, &directory()?)
}

pub(super) fn write_to(snapshot: Snapshot, directory: &Path) -> io::Result<Saved> {
    fs::create_dir_all(directory)?;
    let mut file = tempfile::Builder::new()
        .prefix(".layout-")
        .suffix(".tmp")
        .tempfile_in(directory)?;
    let filename = file
        .path()
        .file_stem()
        .and_then(|stem| stem.to_str())
        .expect("ASCII temporary file name");
    let path = directory.join(format!("{}.json", filename.trim_start_matches('.')));
    serde_json::to_writer_pretty(file.as_file_mut(), &snapshot)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(&path)?;
    Ok(Saved { path, snapshot })
}

fn directory() -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到 LOCALAPPDATA"))?;
    Ok(PathBuf::from(local).join("WinBind").join("Workspaces"))
}
