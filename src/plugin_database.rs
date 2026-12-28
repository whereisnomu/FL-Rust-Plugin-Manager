//! Read-only inspection of FL Studio's user Plugin database.
use crate::path_key;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Effect,
    Generator,
}

impl Kind {
    pub fn folder(self) -> &'static str {
        match self {
            Self::Effect => "Effects",
            Self::Generator => "Generators",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Record {
    pub binary: PathBuf,
    pub preset: PathBuf,
    pub kind: Kind,
    pub name: String,
    pub preset_hash: String,
}

#[derive(Clone, Debug, Default)]
pub struct Database {
    pub records: Vec<Record>,
}

/// Reject links and Windows junctions, including in ancestor directories.
pub fn plain_path(path: &Path) -> bool {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    path.ancestors().all(|p| {
        if p.as_os_str().is_empty() {
            return true;
        }
        plain_leaf(p)
    })
}

fn plain_leaf(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        !m.file_type().is_symlink()
    })
}

pub fn valid_root(root: &Path) -> bool {
    plain_path(root)
        && ["Installed", "Effects", "Generators"]
            .iter()
            .all(|p| root.join(p).is_dir() && plain_path(&root.join(p)))
}

pub fn read_preset(path: &Path) -> io::Result<Vec<u8>> {
    if !plain_path(path) || !path.is_file() {
        return Err(io::Error::other("Preset is missing or is a link"));
    }
    let size = fs::metadata(path)?.len();
    if !(22..=64 * 1024 * 1024).contains(&size) {
        return Err(io::Error::other("Invalid preset size"));
    }
    let data = fs::read(path)?;
    if data.len() < 22 {
        return Err(io::Error::other("Truncated FL preset"));
    }
    let header = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if &data[..4] != b"FLhd" || header < 6 || header > data.len().saturating_sub(16) {
        return Err(io::Error::other("Invalid FL preset header"));
    }
    let at = 8 + header;
    if data.get(at..at + 4) != Some(b"FLdt") {
        return Err(io::Error::other("Invalid FL preset data chunk"));
    }
    let length = u32::from_le_bytes(data[at + 4..at + 8].try_into().unwrap()) as usize;
    if length > data.len() - at - 8 {
        return Err(io::Error::other("Truncated FL preset"));
    }
    Ok(data)
}

fn text_file(path: &Path) -> Option<String> {
    if !plain_leaf(path) || fs::metadata(path).ok()?.len() > 1024 * 1024 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.starts_with(&[0xff, 0xfe]) {
        let words: Vec<_> = bytes[2..]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        return String::from_utf16(&words).ok();
    }
    String::from_utf8(bytes)
        .ok()
        .map(|s| s.trim_start_matches('\u{feff}').to_owned())
}

fn expand(value: &str, root: &Path, fl: &Path) -> Option<PathBuf> {
    let mut value = value.trim().to_owned();
    for (token, path) in [("%FLPluginDBPath%", root), ("%FLPath%", fl)] {
        if let Some(tail) = value.strip_prefix(token) {
            if path.as_os_str().is_empty() || (!tail.is_empty() && !tail.starts_with(['\\', '/'])) {
                return None;
            }
            value = format!("{}{}", path.display(), tail);
            break;
        }
    }
    let path = PathBuf::from(value);
    (path.is_absolute() && !path.components().any(|c| matches!(c, Component::ParentDir)))
        .then_some(path)
}

pub fn files_under(root: &Path, extension: &str) -> Vec<PathBuf> {
    if !plain_path(root) {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !plain_leaf(&path) {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
            {
                result.push(path);
            }
        }
    }
    result.sort();
    result
}

impl Database {
    pub fn read(root: &Path, fl: &Path) -> io::Result<Self> {
        if !valid_root(root) {
            return Err(io::Error::other(
                "FL Plugin database folder is missing or contains links",
            ));
        }
        let installed = root.join("Installed");
        let mut records = Vec::new();
        for nfo in files_under(&installed, "nfo") {
            let Some(text) = text_file(&nfo) else {
                continue;
            };
            let fields: HashMap<_, _> = text
                .lines()
                .filter_map(|line| line.split_once('='))
                .collect();
            if fields.get("ps_files") != Some(&"1") {
                continue;
            }
            let Some(binary) = fields
                .get("ps_file_filename_0")
                .and_then(|v| expand(v, root, fl))
            else {
                continue;
            };
            let Some(preset) = fields
                .get("ps_presetfilename")
                .and_then(|v| expand(v, root, fl))
            else {
                continue;
            };
            // Only use the preset paired with this metadata in Installed.
            let paired_preset = nfo.with_extension("fst");
            if path_key(&preset) != path_key(&paired_preset) {
                continue;
            }
            let Ok(data) = read_preset(&paired_preset) else {
                continue;
            };
            let preset_hash = crate::favorites::digest(&data);
            let Ok(relative) = paired_preset.strip_prefix(&installed) else {
                continue;
            };
            let Some(folder) = relative
                .components()
                .next()
                .and_then(|c| c.as_os_str().to_str())
            else {
                continue;
            };
            let kind = if folder.eq_ignore_ascii_case("Effects") {
                Kind::Effect
            } else if folder.eq_ignore_ascii_case("Generators") {
                Kind::Generator
            } else {
                continue;
            };
            let name = fields
                .get("ps_name")
                .copied()
                .unwrap_or_default()
                .to_owned();
            records.push(Record {
                binary,
                preset: paired_preset,
                kind,
                name,
                preset_hash,
            });
        }
        Ok(Self { records })
    }

    /// A path must identify exactly one installed record. Names are never used as identity.
    pub fn resolve(&self, binary: &Path) -> Result<&Record, &'static str> {
        let key = path_key(binary);
        let mut matches = self.records.iter().filter(|r| path_key(&r.binary) == key);
        let first = matches
            .next()
            .ok_or("No matching FL installed record. Scan this plugin once in FL Studio.")?;
        if matches.next().is_some() {
            return Err("Several FL records match this binary. No changes were made for it.");
        }
        Ok(first)
    }
}
