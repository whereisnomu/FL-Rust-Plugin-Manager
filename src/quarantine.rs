//! Reversible removal of an unregistered standalone plugin file.
//! Vendor uninstallers are preferred for complete product removal.
use crate::{favorites::digest, plugin_database::plain_path};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: u64 = 128 * 1024 * 1024;

fn plugin_file(path: &Path) -> bool {
    plain_path(path)
        && path.is_file()
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dll") || e.eq_ignore_ascii_case("vst3"))
}

fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    if !plain_path(path) || !path.is_file() || fs::metadata(path)?.len() > LIMIT {
        return Err(io::Error::other(
            "File is missing, linked, or larger than 128 MiB",
        ));
    }
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err(io::Error::other("File exceeds size limit"));
    }
    Ok(data)
}

pub fn fingerprint(path: &Path) -> io::Result<String> {
    if !plugin_file(path) {
        return Err(io::Error::other("Not a standalone plugin file"));
    }
    Ok(digest(&read_file(path)?))
}

fn create(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

/// The caller must first verify the plugin export and exclude protected locations.
pub fn quarantine(path: &Path, expected: &str, base: &Path) -> io::Result<PathBuf> {
    if !plugin_file(path) || !base.is_absolute() || base.starts_with(path.parent().unwrap_or(path))
    {
        return Err(io::Error::other("Invalid plugin or backup location"));
    }
    let original = path
        .to_str()
        .filter(|s| !s.contains(['\n', '\r']))
        .ok_or_else(|| io::Error::other("Unsupported path"))?;
    let data = read_file(path)?;
    if digest(&data) != expected {
        return Err(io::Error::other("Plugin changed after preview"));
    }
    let ancestor = base
        .ancestors()
        .find(|p| p.exists())
        .ok_or_else(|| io::Error::other("Invalid backup directory"))?;
    if !plain_path(ancestor) {
        return Err(io::Error::other("Backup directory contains a link"));
    }
    fs::create_dir_all(base)?;
    if !plain_path(base) {
        return Err(io::Error::other("Backup directory contains a link"));
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let dir = base.join(format!("plugin-{stamp}-{}", std::process::id()));
    fs::create_dir(&dir)?;
    create(&dir.join("plugin.bin"), &data)?;
    create(&dir.join("original.txt"), original.as_bytes())?;
    create(&dir.join("sha256.txt"), expected.as_bytes())?;
    if digest(&read_file(&dir.join("plugin.bin"))?) != expected || fingerprint(path)? != expected {
        return Err(io::Error::other(format!(
            "Plugin changed or backup verification failed: {}",
            dir.display()
        )));
    }
    fs::remove_file(path)
        .map_err(|e| io::Error::other(format!("{e}; backup: {}", dir.display())))?;
    Ok(dir)
}

/// Restore only to the recorded, existing directory, without overwriting anything.
pub fn restore(dir: &Path) -> io::Result<PathBuf> {
    if !plain_path(dir) {
        return Err(io::Error::other("Invalid backup directory"));
    }
    for name in ["original.txt", "sha256.txt"] {
        let p = dir.join(name);
        if !plain_path(&p) || fs::metadata(&p)?.len() > 32768 {
            return Err(io::Error::other("Invalid backup metadata"));
        }
    }
    let path = PathBuf::from(fs::read_to_string(dir.join("original.txt"))?);
    let hash = fs::read_to_string(dir.join("sha256.txt"))?;
    let data = read_file(&dir.join("plugin.bin"))?;
    let valid_extension = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dll") || e.eq_ignore_ascii_case("vst3"));
    if !path.is_absolute()
        || !valid_extension
        || !path.parent().is_some_and(plain_path)
        || digest(&data) != hash
    {
        return Err(io::Error::other("Invalid backup or destination"));
    }
    create(&path, &data)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_root() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("flrpm-quarantine-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("plugins")).unwrap();
        root
    }
    #[test]
    fn backup_restore_and_never_overwrite() {
        let root = test_root();
        let file = root.join("plugins/Synth.dll");
        fs::write(&file, b"test plugin").unwrap();
        let hash = fingerprint(&file).unwrap();
        let dir = quarantine(&file, &hash, &root.join("backups")).unwrap();
        assert!(!file.exists());
        restore(&dir).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"test plugin");
        assert!(restore(&dir).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn refuses_changed_file() {
        let root = test_root();
        let file = root.join("plugins/Synth.vst3");
        fs::write(&file, b"old").unwrap();
        let hash = fingerprint(&file).unwrap();
        fs::write(&file, b"new").unwrap();
        assert!(quarantine(&file, &hash, &root.join("backups")).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"new");
        fs::remove_dir_all(root).unwrap();
    }
}
