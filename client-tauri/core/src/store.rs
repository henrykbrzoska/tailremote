//! Saved hosts, kept in a small JSON file. Passcodes are never stored here.

use std::path::{Path, PathBuf};
use std::io::Write;
use std::{fs, io};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Reads a JSON file. `None` means that it does not exist yet.
pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("The file {} is damaged: {e}", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not read {}: {e}", path.display())),
    }
}

/// Replaces a JSON file in one step. On Unix only the user can read it.
pub(crate) fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let write = || -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        let temporary = path.with_extension("tmp");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&temporary)?.write_all(&serde_json::to_vec_pretty(value)?)?;
        fs::rename(&temporary, path)
    };
    write().map_err(|e| format!("Could not save {}: {e}", path.display()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedHost {
    pub name: String,
    pub origin: String,
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn load(&self) -> Result<Vec<SavedHost>, String> {
        Ok(read_json(&self.path)?.unwrap_or_default())
    }

    /// Puts the host first. An empty name keeps the name it already had.
    pub fn remember(&self, name: &str, origin: &str) -> Result<SavedHost, String> {
        let mut hosts = self.load()?;
        let previous = hosts.iter().position(|h| h.origin == origin).map(|i| hosts.remove(i));
        let name = match (name.trim(), previous) {
            ("", Some(previous)) => previous.name,
            ("", None) => origin.split("://").last().unwrap_or(origin).to_owned(),
            (name, _) => name.to_owned(),
        };
        let host = SavedHost { name, origin: origin.to_owned() };
        hosts.insert(0, host.clone());
        write_json(&self.path, &hosts)?;
        Ok(host)
    }

    pub fn forget(&self, origin: &str) -> Result<(), String> {
        let mut hosts = self.load()?;
        hosts.retain(|h| h.origin != origin);
        write_json(&self.path, &hosts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("tailremote-client-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::new(dir.join("hosts.json"))
    }

    #[test]
    fn remembers_most_recent_first_without_duplicates() {
        let store = temp_store("recent");
        assert_eq!(store.load().unwrap(), []);
        store.remember("One", "http://10.0.0.1:7444").unwrap();
        assert_eq!(store.remember("", "http://10.0.0.2:7444").unwrap().name, "10.0.0.2:7444");
        assert_eq!(store.remember("", "http://10.0.0.1:7444").unwrap().name, "One");

        let names: Vec<_> = store.load().unwrap().into_iter().map(|h| h.name).collect();
        assert_eq!(names, ["One", "10.0.0.2:7444"]);

        store.forget("http://10.0.0.1:7444").unwrap();
        assert_eq!(store.load().unwrap().len(), 1);
    }

    #[test]
    fn a_damaged_file_is_reported_and_not_overwritten() {
        let store = temp_store("damaged");
        fs::create_dir_all(store.path.parent().unwrap()).unwrap();
        fs::write(&store.path, "{oops").unwrap();
        assert!(store.remember("One", "http://10.0.0.1:7444").is_err());
        assert_eq!(fs::read_to_string(&store.path).unwrap(), "{oops");
    }
}
