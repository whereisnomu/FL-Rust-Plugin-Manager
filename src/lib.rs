use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub mod discovery;
pub mod favorites;
pub mod metadata;
pub mod plugin_database;
pub mod quarantine;
pub mod uninstall;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Vst2Candidate,
    Vst3,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Vst2Candidate => "VST2?",
            Self::Vst3 => "VST3",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub name: String,
    pub path: PathBuf,
    pub format: Format,
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub candidates: Vec<Candidate>,
    pub errors: Vec<String>,
    pub error_count: usize,
    pub elapsed: Duration,
}

pub fn path_key(path: &Path) -> String {
    let value = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        value.to_lowercase()
    } else {
        value
    }
}

pub fn search_key(text: &str) -> String {
    text.replace('\\', "/").to_lowercase()
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn add_error(result: &mut ScanResult, path: &Path, error: impl std::fmt::Display) {
    result.error_count += 1;
    if result.errors.len() < 100 {
        result.errors.push(format!("{}: {}", path.display(), error));
    }
}

fn format_for(path: &Path, is_dir: bool) -> Option<Format> {
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("vst3") {
        Some(Format::Vst3)
    } else if !is_dir && extension.eq_ignore_ascii_case("dll") {
        Some(Format::Vst2Candidate)
    } else {
        None
    }
}

pub fn canonical_root(path: &Path) -> std::io::Result<PathBuf> {
    if is_link(&fs::symlink_metadata(path)?) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "links are skipped",
        ));
    }
    let path = fs::canonicalize(path)?;
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{}", unc)));
        }
        if let Some(local) = text.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(local));
        }
    }
    Ok(path)
}

/// Enumerates names and filesystem metadata only. It never loads a plugin.
pub fn scan(roots: &[PathBuf]) -> ScanResult {
    let start = Instant::now();
    let mut result = ScanResult::default();
    let mut visited = HashSet::new();
    let mut pending = Vec::new();
    for root in roots {
        match fs::symlink_metadata(root) {
            Ok(meta) if is_link(&meta) => continue,
            Ok(_) => match canonical_root(root) {
                Ok(path) => pending.push(path),
                Err(error) => add_error(&mut result, root, error),
            },
            Err(error) => add_error(&mut result, root, error),
        }
    }
    while let Some(path) = pending.pop() {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) => {
                add_error(&mut result, &path, error);
                continue;
            }
        };
        if is_link(&metadata) {
            continue;
        }
        if !visited.insert(path_key(&path)) {
            continue;
        }
        if let Some(format) = format_for(&path, metadata.is_dir()) {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            result.candidates.push(Candidate { name, path, format });
            // A VST3 bundle is one candidate. Do not descend into its contents.
            continue;
        }
        if !metadata.is_dir() {
            continue;
        }
        match fs::read_dir(&path) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) => pending.push(entry.path()),
                        Err(error) => add_error(&mut result, &path, error),
                    }
                }
            }
            Err(error) => add_error(&mut result, &path, error),
        }
    }
    result.candidates.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| path_key(&a.path).cmp(&path_key(&b.path)))
    });
    result.elapsed = start.elapsed();
    result
}

pub fn default_roots() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        paths.push(
            PathBuf::from(base)
                .join("Programs")
                .join("Common")
                .join("VST3"),
        );
    }
    for variable in ["CommonProgramFiles", "CommonProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(variable) {
            let base = PathBuf::from(base);
            paths.push(base.join("VST3"));
            paths.push(base.join("VST2"));
            paths.push(base.join("Steinberg").join("VST2"));
        }
    }
    for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(variable) {
            let base = PathBuf::from(base);
            paths.push(base.join("VST3"));
            paths.push(base.join("VstPlugins"));
            paths.push(base.join("Steinberg").join("VstPlugins"));
        }
    }
    paths.retain(|p| p.is_dir());
    let mut seen = HashSet::new();
    paths.retain(|p| seen.insert(path_key(p)));
    paths
}

/// Discover standard Windows installations, including older 32-bit locations.
pub fn discover_fl_installations(program_folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for (priority, base) in program_folders.iter().enumerate() {
        let Ok(entries) = fs::read_dir(base.join("Image-Line")) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if (name == "fl studio" || name.starts_with("fl studio "))
                && (path.join("Plugins/Fruity").is_dir()
                    || path.join("FL.exe").is_file()
                    || path.join("FL64.exe").is_file())
            {
                let version = name
                    .strip_prefix("fl studio ")
                    .and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next())
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                found.push((version, std::cmp::Reverse(priority), path));
            }
        }
    }
    found.sort();
    found.into_iter().map(|(_, _, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn discovers_legacy_and_current_fl_installations_in_version_order() {
        let fixture = Fixture::new();
        let program = fixture.0.join("Program Files");
        let legacy = fixture.0.join("Program Files (x86)");
        for (base, version) in [
            (&legacy, "FL Studio 12"),
            (&program, "FL Studio 21"),
            (&program, "FL Studio 2026"),
        ] {
            let install = base.join("Image-Line").join(version);
            fs::create_dir_all(&install).unwrap();
            fs::write(install.join("FL.exe"), b"fixture").unwrap();
        }
        fs::create_dir_all(program.join("Image-Line/FL Studio unrelated")).unwrap();
        let installs = discover_fl_installations(&[program, legacy]);
        assert_eq!(installs.len(), 3);
        assert!(installs[0].ends_with("FL Studio 12"));
        assert!(installs[1].ends_with("FL Studio 21"));
        assert!(installs[2].ends_with("FL Studio 2026"));
    }

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "plugin-catalog-test-{}-{}",
                std::process::id(),
                id
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_files_and_bundles_without_entering_bundles() {
        let f = Fixture::new();
        fs::create_dir_all(f.0.join("Synth.VST3/Contents")).unwrap();
        fs::write(f.0.join("Synth.VST3/Contents/inner.dll"), b"not a plugin").unwrap();
        fs::write(f.0.join("Effect.DLL"), b"not a plugin").unwrap();
        fs::write(f.0.join("Loose.vst3"), b"not a plugin").unwrap();
        fs::write(f.0.join("readme.txt"), b"text").unwrap();
        let result = scan(std::slice::from_ref(&f.0));
        assert_eq!(result.error_count, 0);
        assert_eq!(result.candidates.len(), 3);
        assert!(result
            .candidates
            .iter()
            .any(|c| c.name == "Effect" && c.format == Format::Vst2Candidate));
        assert!(!result.candidates.iter().any(|c| c.name == "inner"));
    }

    #[test]
    fn overlapping_roots_do_not_duplicate_results() {
        let f = Fixture::new();
        fs::create_dir_all(f.0.join("sub")).unwrap();
        fs::write(f.0.join("sub/A.vst3"), b"x").unwrap();
        let result = scan(&[f.0.clone(), f.0.join("sub"), f.0.clone()]);
        assert_eq!(result.candidates.len(), 1);
    }

    #[test]
    fn missing_root_does_not_stop_other_roots() {
        let f = Fixture::new();
        fs::write(f.0.join("A.vst3"), b"x").unwrap();
        let result = scan(&[f.0.clone(), f.0.join("missing")]);
        assert_eq!(result.candidates.len(), 1);
        assert_eq!(result.error_count, 1);
    }

    #[test]
    fn does_not_treat_dll_directories_as_plugins() {
        let f = Fixture::new();
        fs::create_dir_all(f.0.join("folder.dll")).unwrap();
        assert!(scan(std::slice::from_ref(&f.0)).candidates.is_empty());
    }

    #[test]
    fn normalizes_windows_search_paths() {
        assert_eq!(search_key(r"D:\Audio\VST3"), "d:/audio/vst3");
    }

    #[test]
    fn normalizes_equivalent_roots() {
        let f = Fixture::new();
        assert_eq!(
            canonical_root(&f.0).unwrap(),
            canonical_root(&f.0.join(".")).unwrap()
        );
    }

    #[test]
    fn skips_directory_links_when_available() {
        let f = Fixture::new();
        fs::create_dir_all(f.0.join("outside")).unwrap();
        fs::write(f.0.join("outside/A.vst3"), b"x").unwrap();
        let scan_root = f.0.join("scan");
        fs::create_dir_all(&scan_root).unwrap();
        #[cfg(windows)]
        let link = std::os::windows::fs::symlink_dir(f.0.join("outside"), scan_root.join("link"));
        #[cfg(unix)]
        let link = std::os::unix::fs::symlink(f.0.join("outside"), scan_root.join("link"));
        #[cfg(any(windows, unix))]
        if link.is_ok() {
            assert!(scan(&[scan_root]).candidates.is_empty());
        }
    }
}
