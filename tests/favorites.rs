use fl_plugin_manager_rust::favorites::{
    digest, plan, plan_remove, remove_records, restore, star, starred_paths, unstar,
};
use fl_plugin_manager_rust::plugin_database::{read_preset, Database};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    base: PathBuf,
    root: PathBuf,
    fl: PathBuf,
}

fn preset(payload: &[u8]) -> Vec<u8> {
    let mut bytes = b"FLhd\x06\0\0\0\x30\0\x02\0\x30\0FLdt".to_vec();
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

impl Fixture {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "fl-favorites-test-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let root = base.join("Plugin database");
        let fl = base.join("FL Studio 12");
        for dir in [
            "Installed/Effects/VST3",
            "Installed/Generators/VST3",
            "Effects",
            "Generators",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::create_dir_all(&fl).unwrap();
        Self { base, root, fl }
    }

    fn record(&self, name: &str, kind: &str, payload: &[u8]) -> PathBuf {
        let dir = self.root.join("Installed").join(kind).join("VST3");
        fs::create_dir_all(&dir).unwrap();
        let fst = dir.join(format!("{name}.fst"));
        let binary = self.base.join(format!("{name}.vst3"));
        fs::write(&fst, preset(payload)).unwrap();
        let relative = fst.strip_prefix(&self.root).unwrap();
        let nfo = format!(
            "fileversion=2\nps_name={name}\nps_presetfilename=%FLPluginDBPath%{}{relative}\nps_files=1\nps_file_filename_0={}\n",
            std::path::MAIN_SEPARATOR, binary.display(), relative = relative.display()
        );
        fs::write(dir.join(format!("{name}.nfo")), nfo).unwrap();
        binary
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn sha256_matches_known_vectors() {
    assert_eq!(
        digest(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        digest(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn removing_database_records_is_reversible_and_never_touches_binaries() {
    let f = Fixture::new();
    let a = f.record("Echo", "Effects", b"echo");
    let b = f.record("Keys", "Generators", b"keys");
    fs::write(&a, b"plugin binary").unwrap();
    fs::write(&b, b"other binary").unwrap();
    let db = Database::read(&f.root, &f.fl).unwrap();
    let binaries = vec![a.clone(), b.clone()];
    let add = plan(&f.root, &db, &binaries, true).unwrap();
    star(&f.root, &db, &binaries, &add.items, &f.base.join("backups")).unwrap();
    let items = plan_remove(&f.root, &db, &binaries).unwrap();
    assert_eq!(items.len(), 6);
    let backup = remove_records(&f.root, &f.base.join("backups"), &items).unwrap();
    assert!(items.iter().all(|i| !i.path.exists()));
    assert_eq!(fs::read(&a).unwrap(), b"plugin binary");
    assert_eq!(fs::read(&b).unwrap(), b"other binary");
    assert_eq!(restore(&f.root, &backup).unwrap(), 6);
    assert_eq!(Database::read(&f.root, &f.fl).unwrap().records.len(), 2);
}

#[test]
fn changed_record_prevents_database_removal() {
    let f = Fixture::new();
    let a = f.record("Echo", "Effects", b"echo");
    let db = Database::read(&f.root, &f.fl).unwrap();
    let items = plan_remove(&f.root, &db, &[a]).unwrap();
    fs::write(&items[1].path, b"changed").unwrap();
    assert!(remove_records(&f.root, &f.base.join("backups"), &items).is_err());
    assert!(items.iter().all(|i| i.path.exists()));
}

#[test]
fn bulk_star_unstar_and_restore_are_reversible() {
    let f = Fixture::new();
    let a = f.record("Echo", "Effects", b"echo");
    let b = f.record("Keys", "Generators", b"keys");
    let db = Database::read(&f.root, &f.fl).unwrap();
    assert_eq!(db.records.len(), 2);
    let binaries = vec![a, b];
    let add = plan(&f.root, &db, &binaries, true).unwrap();
    assert_eq!(add.items.len(), 2);
    assert!(add.skipped.is_empty());
    assert_eq!(
        star(&f.root, &db, &binaries, &add.items, &f.base.join("backups")).unwrap(),
        2
    );
    let remove = plan(&f.root, &db, &binaries, false).unwrap();
    assert_eq!(remove.items.len(), 2);
    let backup = unstar(&f.root, &f.base.join("backups"), &remove.items).unwrap();
    let results = fs::read_to_string(backup.join("results.tsv")).unwrap();
    assert!(results.contains("0\tremoved"));
    assert!(results.contains("1\tremoved"));
    let star_dir = fs::read_dir(f.base.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.join("sources.tsv").is_file())
        .unwrap();
    assert_eq!(
        fs::read_to_string(star_dir.join("sources.tsv"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    assert!(fs::read_to_string(star_dir.join("results.tsv"))
        .unwrap()
        .contains("1\tadded"));
    assert!(!f.root.join("Effects/Echo.fst").exists());
    assert!(!f.root.join("Generators/Keys.fst").exists());
    assert_eq!(restore(&f.root, &backup).unwrap(), 2);
    assert_eq!(restore(&f.root, &backup).unwrap(), 0);
    assert_eq!(
        fs::read(f.root.join("Effects/Echo.fst")).unwrap(),
        preset(b"echo")
    );
}

#[test]
fn changed_favorite_prevents_any_removal() {
    let f = Fixture::new();
    let a = f.record("A", "Effects", b"a");
    let b = f.record("B", "Effects", b"b");
    let db = Database::read(&f.root, &f.fl).unwrap();
    let binaries = vec![a, b];
    let add = plan(&f.root, &db, &binaries, true).unwrap();
    star(&f.root, &db, &binaries, &add.items, &f.base.join("backups")).unwrap();
    let remove = plan(&f.root, &db, &binaries, false).unwrap();
    fs::write(&remove.items[1].path, preset(b"changed")).unwrap();
    assert!(unstar(&f.root, &f.base.join("backups"), &remove.items).is_err());
    assert!(remove.items.iter().all(|i| i.path.exists()));
}

#[test]
fn restore_never_overwrites_a_different_file() {
    let f = Fixture::new();
    let a = f.record("A", "Effects", b"a");
    let db = Database::read(&f.root, &f.fl).unwrap();
    let bins = vec![a];
    let add = plan(&f.root, &db, &bins, true).unwrap();
    star(&f.root, &db, &bins, &add.items, &f.base.join("backups")).unwrap();
    let remove = plan(&f.root, &db, &bins, false).unwrap();
    let backup = unstar(&f.root, &f.base.join("backups"), &remove.items).unwrap();
    fs::write(&remove.items[0].path, preset(b"new")).unwrap();
    assert!(restore(&f.root, &backup).is_err());
    assert_eq!(fs::read(&remove.items[0].path).unwrap(), preset(b"new"));
}

#[test]
fn same_name_or_shared_preset_does_not_authorize_changes() {
    let f = Fixture::new();
    let a = f.record("A", "Effects", b"shared");
    let _b = f.record("B", "Effects", b"shared");
    let db = Database::read(&f.root, &f.fl).unwrap();
    let p = plan(&f.root, &db, &[a, Path::new("A.vst3").to_owned()], true).unwrap();
    assert!(p.items.is_empty());
    assert_eq!(p.skipped.len(), 2);
}

#[test]
fn shared_preset_does_not_mark_multiple_binaries_as_favorites() {
    let f = Fixture::new();
    f.record("A", "Effects", b"shared");
    f.record("B", "Effects", b"shared");
    fs::write(f.root.join("Effects/A.fst"), preset(b"shared")).unwrap();
    let db = Database::read(&f.root, &f.fl).unwrap();
    assert!(starred_paths(&f.root, &db).is_empty());
}

#[cfg(windows)]
#[test]
fn paired_preset_accepts_different_windows_path_casing() {
    let f = Fixture::new();
    f.record("Echo", "Effects", b"echo");
    let nfo = f.root.join("Installed/Effects/VST3/Echo.nfo");
    let original = fs::read_to_string(&nfo).unwrap();
    let modified = original
        .replace("Installed", "iNSTALLED")
        .replace("Effects", "eFFECTS");
    fs::write(nfo, modified).unwrap();
    assert_eq!(Database::read(&f.root, &f.fl).unwrap().records.len(), 1);
}

#[test]
fn rejects_truncated_presets_and_manifest_traversal() {
    let f = Fixture::new();
    let broken = f.root.join("Effects/broken.fst");
    fs::write(&broken, b"FLhd").unwrap();
    assert!(read_preset(&broken).is_err());
    let dir = f.base.join("backup");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("manifest.tsv"),
        "0\t00\t2e2e2f6573636170652e667374\n",
    )
    .unwrap();
    assert!(restore(&f.root, &dir).is_err());
}

#[test]
fn existing_different_favorite_is_never_replaced() {
    let f = Fixture::new();
    let a = f.record("A", "Effects", b"a");
    fs::write(f.root.join("Effects/A.fst"), preset(b"other")).unwrap();
    let db = Database::read(&f.root, &f.fl).unwrap();
    let p = plan(&f.root, &db, &[a], true).unwrap();
    assert!(p.items.is_empty());
    assert_eq!(p.skipped.len(), 1);
    assert_eq!(
        fs::read(f.root.join("Effects/A.fst")).unwrap(),
        preset(b"other")
    );
}

#[test]
fn rescan_with_changed_installed_preset_preserves_old_favorite() {
    let f = Fixture::new();
    let binary = f.record("Echo", "Effects", b"old");
    let db = Database::read(&f.root, &f.fl).unwrap();
    let bins = vec![binary];
    let add = plan(&f.root, &db, &bins, true).unwrap();
    star(&f.root, &db, &bins, &add.items, &f.base.join("backups")).unwrap();
    fs::write(&db.records[0].preset, preset(b"updated")).unwrap();
    let refreshed = Database::read(&f.root, &f.fl).unwrap();
    assert!(starred_paths(&f.root, &refreshed).is_empty());
    let add_again = plan(&f.root, &refreshed, &bins, true).unwrap();
    assert!(add_again.items.is_empty());
    assert_eq!(add_again.skipped.len(), 1);
    assert_eq!(
        fs::read(f.root.join("Effects/Echo.fst")).unwrap(),
        preset(b"old")
    );
    let remove = plan(&f.root, &refreshed, &bins, false).unwrap();
    assert!(remove.items.is_empty());
    assert!(f.root.join("Effects/Echo.fst").exists());
}

#[test]
fn unrelated_favorite_survives_bulk_changes() {
    let f = Fixture::new();
    let binary = f.record("Echo", "Effects", b"echo");
    let orphan = f.root.join("Effects/Orphan.fst");
    fs::write(&orphan, preset(b"unrelated")).unwrap();
    let db = Database::read(&f.root, &f.fl).unwrap();
    let bins = vec![binary];
    let add = plan(&f.root, &db, &bins, true).unwrap();
    star(&f.root, &db, &bins, &add.items, &f.base.join("backups")).unwrap();
    assert!(plan(&f.root, &db, &bins, true).unwrap().items.is_empty());
    let remove = plan(&f.root, &db, &bins, false).unwrap();
    unstar(&f.root, &f.base.join("backups"), &remove.items).unwrap();
    assert_eq!(fs::read(orphan).unwrap(), preset(b"unrelated"));
    assert!(plan(&f.root, &db, &bins, false).unwrap().items.is_empty());
}

#[test]
fn metadata_cannot_point_to_an_unpaired_preset() {
    let f = Fixture::new();
    f.record("Echo", "Effects", b"echo");
    let nfo = f.root.join("Installed/Effects/VST3/Echo.nfo");
    let original = fs::read_to_string(&nfo).unwrap();
    fs::write(nfo, original.replace("Echo.fst", "Other.fst")).unwrap();
    fs::write(
        f.root.join("Installed/Effects/VST3/Other.fst"),
        preset(b"other"),
    )
    .unwrap();
    assert!(Database::read(&f.root, &f.fl).unwrap().records.is_empty());
}

#[test]
#[ignore = "read-only audit; set FL_DB_ROOT and FL_INSTALL_ROOT explicitly"]
fn audit_local_database() {
    let root = PathBuf::from(std::env::var_os("FL_DB_ROOT").expect("FL_DB_ROOT"));
    let fl = PathBuf::from(std::env::var_os("FL_INSTALL_ROOT").expect("FL_INSTALL_ROOT"));
    let start = std::time::Instant::now();
    let db = Database::read(&root, &fl).unwrap();
    let read = start.elapsed();
    let starred = fl_plugin_manager_rust::favorites::starred_paths(&root, &db);
    eprintln!(
        "Verified installed records: {}, matched favorites: {}, read: {:?}, total: {:?}",
        db.records.len(),
        starred.len(),
        read,
        start.elapsed()
    );
    assert!(!db.records.is_empty());
}
