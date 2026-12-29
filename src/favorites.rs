//! Conservative, reversible operations on the user portion of an FL Plugin database.
use crate::path_key;
use crate::plugin_database::{files_under, plain_path, read_preset, valid_root, Database, Kind};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT: AtomicU64 = AtomicU64::new(0);

// SHA-256, used to identify preset contents and verify backups.
pub fn digest(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes(chunk.try_into().unwrap());
        }
        for i in 16..64 {
            let x = w[i - 15];
            let y = w[i - 2];
            let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut z] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let t1 = z
                .wrapping_add(s1)
                .wrapping_add((e & f) ^ (!e & g))
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            z = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (v, x) in h.iter_mut().zip([a, b, c, d, e, f, g, z]) {
            *v = v.wrapping_add(x);
        }
    }
    h.iter().map(|n| format!("{n:08x}")).collect()
}

fn hash_file(path: &Path) -> io::Result<String> {
    Ok(digest(&read_preset(path)?))
}

fn favorites_in(root: &Path, kind: Kind) -> HashMap<String, Vec<PathBuf>> {
    let mut map: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for p in files_under(&root.join(kind.folder()), "fst") {
        if let Ok(hash) = hash_file(&p) {
            map.entry(hash).or_default().push(p);
        }
    }
    map
}

fn preset_owners(db: &Database) -> HashMap<(String, String), HashSet<String>> {
    let mut owners: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for r in &db.records {
        owners
            .entry((r.kind.folder().into(), r.preset_hash.clone()))
            .or_default()
            .insert(path_key(&r.binary));
    }
    owners
}

pub fn starred_paths(root: &Path, db: &Database) -> HashSet<String> {
    let effects = favorites_in(root, Kind::Effect);
    let generators = favorites_in(root, Kind::Generator);
    let owners = preset_owners(db);
    let mut binary_counts = HashMap::<String, usize>::new();
    for record in &db.records {
        *binary_counts.entry(path_key(&record.binary)).or_default() += 1;
    }
    db.records
        .iter()
        .filter_map(|record| {
            let map = if record.kind == Kind::Effect {
                &effects
            } else {
                &generators
            };
            let unique = owners
                .get(&(record.kind.folder().into(), record.preset_hash.clone()))
                .is_some_and(|paths| paths.len() == 1);
            let binary = path_key(&record.binary);
            (unique
                && binary_counts.get(&binary) == Some(&1)
                && map.contains_key(&record.preset_hash))
            .then_some(binary)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub hash: String,
}

fn record_result(dir: &Path, index: usize, status: &str) -> io::Result<()> {
    let mut log = OpenOptions::new()
        .append(true)
        .create(true)
        .open(dir.join("results.tsv"))?;
    writeln!(log, "{index}\t{status}")?;
    log.sync_all()
}

#[derive(Debug)]
pub struct Plan {
    pub items: Vec<Item>,
    pub skipped: Vec<String>,
}

/// Build a preview without modifying the database. Removal requires unique identity.
pub fn plan(root: &Path, db: &Database, binaries: &[PathBuf], star: bool) -> io::Result<Plan> {
    if !valid_root(root) {
        return Err(io::Error::other("Invalid FL Plugin database"));
    }
    let effects = favorites_in(root, Kind::Effect);
    let generators = favorites_in(root, Kind::Generator);
    let owners = preset_owners(db);
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut seen = HashMap::<String, String>::new();
    for binary in binaries {
        let result = (|| -> Result<Vec<Item>, String> {
            let r = db.resolve(binary).map_err(str::to_owned)?;
            let hash = hash_file(&r.preset).map_err(|e| e.to_string())?;
            if hash != r.preset_hash {
                return Err("Installed preset changed. Rescan the catalog.".into());
            }
            // A shared preset cannot safely identify which plugin owns a favorite.
            if owners
                .get(&(r.kind.folder().into(), hash.clone()))
                .is_some_and(|v| v.len() > 1)
            {
                return Err("Preset is shared by several plugins".into());
            }
            let map = if r.kind == Kind::Effect {
                &effects
            } else {
                &generators
            };
            if star {
                if map.contains_key(&hash) {
                    return Ok(vec![]);
                }
                let name = r.preset.file_name().ok_or("Invalid preset name")?;
                let target = root.join(r.kind.folder()).join(name);
                if target.exists() {
                    return Err("A different favorite already uses this filename".into());
                }
                Ok(vec![Item { path: target, hash }])
            } else {
                Ok(map
                    .get(&hash)
                    .into_iter()
                    .flatten()
                    .map(|p| Item {
                        path: p.clone(),
                        hash: hash.clone(),
                    })
                    .collect())
            }
        })();
        match result {
            Ok(found) => {
                for item in found {
                    let key = path_key(&item.path);
                    if let Some(previous) = seen.get(&key) {
                        if previous != &item.hash {
                            return Err(io::Error::other(
                                "Several plugins would use the same favorite filename",
                            ));
                        }
                    } else {
                        seen.insert(key, item.hash.clone());
                        items.push(item);
                    }
                }
            }
            Err(e) => skipped.push(format!("{} — {e}", binary.display())),
        }
    }
    Ok(Plan { items, skipped })
}

fn target_allowed(root: &Path, path: &Path) -> bool {
    [Kind::Effect, Kind::Generator].iter().any(|kind| {
        path.strip_prefix(root.join(kind.folder()))
            .is_ok_and(|relative| {
                relative.components().next().is_some()
                    && relative
                        .components()
                        .all(|c| matches!(c, Component::Normal(_)))
            })
    }) && path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("fst"))
        && path.parent().is_some_and(plain_path)
}

fn create_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

fn journal_dir(root: &Path, base: &Path, operation: &str) -> io::Result<PathBuf> {
    let root_key = path_key(root);
    let base_key = path_key(base);
    if !base.is_absolute()
        || base.components().any(|c| matches!(c, Component::ParentDir))
        || base_key == root_key
        || base_key.starts_with(&format!("{}/", root_key.trim_end_matches('/')))
    {
        return Err(io::Error::other("Journal must be outside the FL database"));
    }
    if !base
        .ancestors()
        .find(|p| p.exists())
        .is_some_and(plain_path)
    {
        return Err(io::Error::other("Journal directory contains a link"));
    }
    fs::create_dir_all(base)?;
    if !plain_path(base) {
        return Err(io::Error::other("Journal directory contains a link"));
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let dir = base.join(format!(
        "{operation}-{stamp}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir)?;
    Ok(dir)
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// Back up every file and persist the manifest before removing any favorite.
pub fn unstar(root: &Path, backup_base: &Path, items: &[Item]) -> io::Result<PathBuf> {
    if !valid_root(root) || items.is_empty() {
        return Err(io::Error::other("Invalid or empty operation"));
    }
    let dir = journal_dir(root, backup_base, "unstar")?;
    let result = (|| -> io::Result<()> {
        let mut manifest = String::new();
        let mut seen = HashSet::new();
        for (i, item) in items.iter().enumerate() {
            if !target_allowed(root, &item.path) || !seen.insert(path_key(&item.path)) {
                return Err(io::Error::other("Invalid or duplicate favorite"));
            }
            let data = read_preset(&item.path)?;
            if digest(&data) != item.hash {
                return Err(io::Error::other("Favorite changed after preview"));
            }
            create_file(&dir.join(format!("{i}.fst")), &data)?;
            if hash_file(&dir.join(format!("{i}.fst")))? != item.hash {
                return Err(io::Error::other("Backup verification failed"));
            }
            let relative = item.path.strip_prefix(root).map_err(io::Error::other)?;
            let relative = relative
                .to_str()
                .ok_or_else(|| io::Error::other("Unsupported path encoding"))?;
            manifest.push_str(&format!(
                "{i}\t{}\t{}\n",
                item.hash,
                hex(relative.as_bytes())
            ));
        }
        create_file(&dir.join("manifest.tsv"), manifest.as_bytes())?;
        for (i, item) in items.iter().enumerate() {
            if !target_allowed(root, &item.path) || hash_file(&item.path)? != item.hash {
                return Err(io::Error::other(format!(
                    "Favorite changed; backup is at {}",
                    dir.display()
                )));
            }
            record_result(&dir, i, "removal-started")?;
            fs::remove_file(&item.path)
                .map_err(|e| io::Error::other(format!("{e}; backup is at {}", dir.display())))?;
            record_result(&dir, i, "removed")
                .map_err(|e| io::Error::other(format!("{e}; backup is at {}", dir.display())))?;
        }
        Ok(())
    })();
    result.map_err(|e| io::Error::other(format!("{e}; backup directory: {}", dir.display())))?;
    Ok(dir)
}

/// Restore only missing files. Existing files are never overwritten.
pub fn restore(root: &Path, dir: &Path) -> io::Result<usize> {
    if !valid_root(root) || !plain_path(dir) {
        return Err(io::Error::other("Invalid database or backup"));
    }
    if dir.join("records.tsv").exists() {
        return restore_records(root, dir);
    }
    let manifest_path = dir.join("manifest.tsv");
    if !plain_path(&manifest_path) || fs::metadata(&manifest_path)?.len() > 16 * 1024 * 1024 {
        return Err(io::Error::other("Invalid backup manifest"));
    }
    let manifest = fs::read_to_string(manifest_path)?;
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for line in manifest.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 3 {
            return Err(io::Error::other("Invalid backup manifest"));
        }
        let i: usize = fields[0].parse().map_err(io::Error::other)?;
        let relative = unhex(fields[2])
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or_else(|| io::Error::other("Invalid backup path"))?;
        let relative = Path::new(&relative);
        if relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(io::Error::other("Unsafe backup path"));
        }
        let target = root.join(relative);
        if !target_allowed(root, &target) || !seen.insert(path_key(&target)) {
            return Err(io::Error::other("Unsafe backup target"));
        }
        let data = read_preset(&dir.join(format!("{i}.fst")))?;
        if digest(&data) != fields[1] {
            return Err(io::Error::other("Backup checksum mismatch"));
        }
        if target.exists() && hash_file(&target)? != fields[1] {
            return Err(io::Error::other(format!(
                "Existing file differs: {}",
                target.display()
            )));
        }
        entries.push((target, data));
    }
    let mut restored = 0;
    for (target, data) in entries {
        if !target.exists() {
            create_file(&target, &data)?;
            restored += 1;
        }
    }
    Ok(restored)
}

fn record_allowed(root: &Path, path: &Path) -> bool {
    if target_allowed(root, path) {
        return true;
    }
    path.strip_prefix(root.join("Installed")).is_ok_and(|rel| {
        let parts: Vec<_> = rel.components().collect();
        parts.len() >= 2
            && matches!(parts[0], Component::Normal(s) if s.eq_ignore_ascii_case("Effects") || s.eq_ignore_ascii_case("Generators"))
            && parts.iter().all(|c| matches!(c, Component::Normal(_)))
    }) && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("nfo") || e.eq_ignore_ascii_case("fst"))
        && path.parent().is_some_and(plain_path)
}

fn record_bytes(path: &Path) -> io::Result<Vec<u8>> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("fst"))
    {
        return read_preset(path);
    }
    if !plain_path(path) || !path.is_file() || fs::metadata(path)?.len() > 1024 * 1024 {
        return Err(io::Error::other("Invalid installed metadata file"));
    }
    fs::read(path)
}

/// Plan removal of FL database records, including uniquely identified favorites.
/// Plug-in binaries and vendor installers are never targets.
pub fn plan_remove(root: &Path, db: &Database, binaries: &[PathBuf]) -> io::Result<Vec<Item>> {
    if !valid_root(root) {
        return Err(io::Error::other("Invalid FL database"));
    }
    let favorites = plan(root, db, binaries, false)?;
    if !favorites.skipped.is_empty() {
        return Err(io::Error::other(favorites.skipped.join("\n")));
    }
    let mut paths: Vec<_> = favorites.items.into_iter().map(|i| i.path).collect();
    for binary in binaries {
        let record = db.resolve(binary).map_err(io::Error::other)?;
        paths.push(record.preset.clone());
        paths.push(record.preset.with_extension("nfo"));
    }
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for path in paths {
        if !record_allowed(root, &path) {
            return Err(io::Error::other("Unsafe database target"));
        }
        if seen.insert(path_key(&path)) {
            items.push(Item {
                hash: digest(&record_bytes(&path)?),
                path,
            });
        }
    }
    Ok(items)
}

pub fn remove_records(root: &Path, base: &Path, items: &[Item]) -> io::Result<PathBuf> {
    if !valid_root(root) || items.is_empty() {
        return Err(io::Error::other("Invalid operation"));
    }
    let dir = journal_dir(root, base, "remove-records")?;
    let result = (|| -> io::Result<()> {
        let mut manifest = String::new();
        let mut seen = HashSet::new();
        for (i, item) in items.iter().enumerate() {
            if !record_allowed(root, &item.path) || !seen.insert(path_key(&item.path)) {
                return Err(io::Error::other("Unsafe or duplicate database target"));
            }
            let bytes = record_bytes(&item.path)?;
            if digest(&bytes) != item.hash {
                return Err(io::Error::other("Database changed"));
            }
            create_file(&dir.join(format!("{i}.bin")), &bytes)?;
            let relative = item
                .path
                .strip_prefix(root)
                .map_err(io::Error::other)?
                .to_str()
                .ok_or_else(|| io::Error::other("Unsupported path encoding"))?;
            manifest.push_str(&format!(
                "{i}\t{}\t{}\n",
                item.hash,
                hex(relative.as_bytes())
            ));
        }
        create_file(&dir.join("records.tsv"), manifest.as_bytes())?;
        for (i, item) in items.iter().enumerate() {
            if !record_allowed(root, &item.path) || digest(&record_bytes(&item.path)?) != item.hash
            {
                return Err(io::Error::other("Database changed during removal"));
            }
            record_result(&dir, i, "removal-started")?;
            fs::remove_file(&item.path)?;
            record_result(&dir, i, "removed")?;
        }
        Ok(())
    })();
    result.map_err(|e| io::Error::other(format!("{e}; backup: {}", dir.display())))?;
    Ok(dir)
}

fn restore_records(root: &Path, dir: &Path) -> io::Result<usize> {
    let manifest = dir.join("records.tsv");
    if !plain_path(&manifest) || fs::metadata(&manifest)?.len() > 16 * 1024 * 1024 {
        return Err(io::Error::other("Invalid record manifest"));
    }
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for line in fs::read_to_string(manifest)?.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 3 {
            return Err(io::Error::other("Invalid record manifest"));
        }
        let index: usize = fields[0].parse().map_err(io::Error::other)?;
        let relative = unhex(fields[2])
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or_else(|| io::Error::other("Invalid record path"))?;
        let relative = Path::new(&relative);
        if relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(io::Error::other("Unsafe record path"));
        }
        let target = root.join(relative);
        let backup = dir.join(format!("{index}.bin"));
        if !record_allowed(root, &target)
            || !seen.insert(path_key(&target))
            || !plain_path(&backup)
            || fs::metadata(&backup)?.len() > 64 * 1024 * 1024
        {
            return Err(io::Error::other("Unsafe record backup"));
        }
        let data = fs::read(backup)?;
        if digest(&data) != fields[1]
            || (target.exists() && digest(&record_bytes(&target)?) != fields[1])
        {
            return Err(io::Error::other("Record checksum mismatch"));
        }
        entries.push((target, data));
    }
    let mut count = 0;
    for (target, data) in entries {
        if !target.exists() {
            create_file(&target, &data)?;
            count += 1;
        }
    }
    Ok(count)
}

/// Copy an installed preset without replacing an existing file.
pub fn star(
    root: &Path,
    db: &Database,
    binaries: &[PathBuf],
    items: &[Item],
    journal_base: &Path,
) -> io::Result<usize> {
    if !valid_root(root) {
        return Err(io::Error::other("Invalid FL Plugin database"));
    }
    // Rebuild the preview to detect changes since confirmation.
    let fresh = plan(root, db, binaries, true)?;
    if fresh.items.len() != items.len()
        || items.iter().any(|item| {
            !fresh
                .items
                .iter()
                .any(|f| f.path == item.path && f.hash == item.hash)
        })
    {
        return Err(io::Error::other("Favorites changed after preview"));
    }
    let dir = journal_dir(root, journal_base, "star")?;
    let result = (|| -> io::Result<usize> {
        let mut journal = String::new();
        let mut sources = String::new();
        let mut records = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let relative = item.path.strip_prefix(root).map_err(io::Error::other)?;
            let relative = relative
                .to_str()
                .ok_or_else(|| io::Error::other("Unsupported path encoding"))?;
            journal.push_str(&format!("{}\t{}\n", item.hash, hex(relative.as_bytes())));
            let record = db
                .records
                .iter()
                .find(|r| {
                    r.kind.folder()
                        == item
                            .path
                            .strip_prefix(root)
                            .ok()
                            .and_then(|p| p.components().next())
                            .and_then(|c| c.as_os_str().to_str())
                            .unwrap_or_default()
                        && r.preset.file_name() == item.path.file_name()
                        && hash_file(&r.preset).is_ok_and(|h| h == item.hash)
                })
                .ok_or_else(|| io::Error::other("Installed preset changed"))?;
            let source = record
                .preset
                .to_str()
                .ok_or_else(|| io::Error::other("Unsupported path encoding"))?;
            sources.push_str(&format!(
                "{i}\t{}\t{}\t{}\n",
                item.hash,
                hex(source.as_bytes()),
                hex(relative.as_bytes())
            ));
            records.push(record);
        }
        create_file(&dir.join("additions.tsv"), journal.as_bytes())?;
        create_file(&dir.join("sources.tsv"), sources.as_bytes())?;
        let mut count = 0;
        for (i, (item, record)) in items.iter().zip(records).enumerate() {
            if !target_allowed(root, &item.path) {
                return Err(io::Error::other("Unsafe favorite target"));
            }
            let data = read_preset(&record.preset)?;
            if digest(&data) != item.hash {
                return Err(io::Error::other("Installed preset changed"));
            }
            record_result(&dir, i, "addition-started")?;
            create_file(&item.path, &data)?;
            if hash_file(&item.path)? != item.hash {
                return Err(io::Error::other(format!(
                    "Verification failed; journal is at {}",
                    dir.display()
                )));
            }
            record_result(&dir, i, "added")
                .map_err(|e| io::Error::other(format!("{e}; journal is at {}", dir.display())))?;
            count += 1;
        }
        Ok(count)
    })();
    result.map_err(|e| io::Error::other(format!("{e}; journal directory: {}", dir.display())))
}
