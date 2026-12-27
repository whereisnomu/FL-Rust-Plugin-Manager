use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct Inspection {
    pub bits: &'static str,
    pub status: &'static str,
}

pub fn binary_path(path: &Path) -> PathBuf {
    if !path.is_dir() {
        return path.to_owned();
    }
    let contents = path.join("Contents");
    for arch in ["x86_64-win", "x86-win", "arm64-win"] {
        let dir = contents.join(arch);
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("vst3"))
                {
                    return p;
                }
            }
        }
    }
    path.to_owned()
}

fn read_at(file: &mut File, offset: u64, size: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

// Inspect PE headers and named exports without executing third-party code.
pub fn inspect(path: &Path, vst3: bool, verify: bool) -> Inspection {
    let failed = || Inspection {
        bits: "?",
        status: if verify { "error" } else { "found" },
    };
    let Ok(mut file) = File::open(binary_path(path)) else {
        return failed();
    };
    let Some(dos) = read_at(&mut file, 0, 64) else {
        return failed();
    };
    if dos.get(0..2) != Some(b"MZ") {
        return failed();
    }
    let Some(pe_offset) = u32_at(&dos, 0x3c) else {
        return failed();
    };
    if pe_offset > 16 * 1024 * 1024 {
        return failed();
    }
    let Some(header) = read_at(&mut file, pe_offset as u64, 24) else {
        return failed();
    };
    if header.get(0..4) != Some(b"PE\0\0") {
        return failed();
    }
    let bits = match u16_at(&header, 4) {
        Some(0x14c) => "32",
        Some(0x8664 | 0xaa64) => "64",
        _ => "?",
    };
    if !verify {
        return Inspection {
            bits,
            status: "found",
        };
    }
    let result = check_exports(&mut file, pe_offset as u64, &header, vst3);
    Inspection {
        bits,
        status: match result {
            Some(true) => "export",
            _ => "error",
        },
    }
}

fn check_exports(file: &mut File, pe: u64, header: &[u8], vst3: bool) -> Option<bool> {
    let sections = u16_at(header, 6)? as usize;
    let opt_size = u16_at(header, 20)? as usize;
    if sections > 96 || opt_size > 4096 {
        return None;
    }
    let opt = read_at(file, pe + 24, opt_size)?;
    let directory = match u16_at(&opt, 0)? {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    let export_rva = u32_at(&opt, directory)?;
    if export_rva == 0 {
        return Some(false);
    }
    let table = read_at(file, pe + 24 + opt_size as u64, sections * 40)?;
    let offset = |rva: u32| -> Option<u64> {
        for i in 0..sections {
            let s = i * 40;
            let va = u32_at(&table, s + 12)?;
            let raw_size = u32_at(&table, s + 16)?;
            let raw = u32_at(&table, s + 20)?;
            if rva >= va && rva - va < raw_size {
                return Some(raw as u64 + (rva - va) as u64);
            }
        }
        None
    };
    let export = read_at(file, offset(export_rva)?, 40)?;
    let count = u32_at(&export, 24)? as usize;
    if count > 1_000_000 {
        return None;
    }
    let names = read_at(file, offset(u32_at(&export, 32)?)?, count * 4)?;
    // PE specifies that export names are sorted lexicographically.
    // Search the name table without reading every export of a large DLL.
    let mut has_name = |target: &[u8]| -> Option<bool> {
        let (mut lo, mut hi) = (0, count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let pos = offset(u32_at(&names, mid * 4)?)?;
            file.seek(SeekFrom::Start(pos)).ok()?;
            let mut buf = [0u8; 64];
            let n = file.read(&mut buf).ok()?;
            // A long C++ export may exceed the buffer. Its prefix is already
            // sufficient to compare it with our short ASCII entry points.
            let end = buf[..n]
                .iter()
                .position(|b| *b == 0)
                .or_else(|| (n == buf.len()).then_some(n))?;
            match buf[..end].cmp(target) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(true),
            }
        }
        Some(false)
    };
    if vst3 {
        has_name(b"GetPluginFactory")
    } else {
        Some(has_name(b"VSTPluginMain")? || has_name(b"main")?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(machine: u16, pe32_plus: bool, names: &[&str]) -> Self {
            let mut b = vec![0u8; 2048];
            let put16 = |b: &mut [u8], at: usize, n: u16| {
                b[at..at + 2].copy_from_slice(&n.to_le_bytes());
            };
            let put32 = |b: &mut [u8], at: usize, n: u32| {
                b[at..at + 4].copy_from_slice(&n.to_le_bytes());
            };
            b[0..2].copy_from_slice(b"MZ");
            put32(&mut b, 0x3c, 0x80);
            b[0x80..0x84].copy_from_slice(b"PE\0\0");
            put16(&mut b, 0x84, machine);
            put16(&mut b, 0x86, 1);
            let opt_size = if pe32_plus { 0xf0 } else { 0xe0 };
            put16(&mut b, 0x94, opt_size);
            put16(&mut b, 0x98, if pe32_plus { 0x20b } else { 0x10b });
            put32(&mut b, 0x98 + if pe32_plus { 112 } else { 96 }, 0x1000);
            let section = 0x98 + opt_size as usize;
            put32(&mut b, section + 12, 0x1000);
            put32(&mut b, section + 16, 0x600);
            put32(&mut b, section + 20, 0x200);
            put32(&mut b, 0x200 + 24, names.len() as u32);
            put32(&mut b, 0x200 + 32, 0x1040);
            let mut pos = 0x280;
            for (i, name) in names.iter().enumerate() {
                put32(&mut b, 0x240 + i * 4, (pos - 0x200 + 0x1000) as u32);
                b[pos..pos + name.len()].copy_from_slice(name.as_bytes());
                pos += name.len() + 1;
            }
            let path = std::env::temp_dir().join(format!(
                "catalog-pe-{}-{}.dll",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::write(&path, b).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn identifies_vst3_and_architecture_without_loading() {
        let f = Fixture::new(0x8664, true, &["GetPluginFactory", "Other"]);
        let result = inspect(&f.0, true, true);
        assert_eq!((result.bits, result.status), ("64", "export"));
        assert_eq!(inspect(&f.0, false, true).status, "error");
    }

    #[test]
    fn identifies_vst2_main_and_32_bit() {
        let f = Fixture::new(0x14c, false, &["VSTPluginMain", "main"]);
        let result = inspect(&f.0, false, true);
        assert_eq!((result.bits, result.status), ("32", "export"));
        assert_eq!(inspect(&f.0, true, false).status, "found");
        let legacy = Fixture::new(0x14c, false, &["main"]);
        assert_eq!(inspect(&legacy.0, false, true).status, "export");
    }

    #[test]
    fn handles_long_exports_and_malformed_files() {
        let long = "Z".repeat(100);
        let f = Fixture::new(0x8664, true, &["GetPluginFactory", &long]);
        assert_eq!(inspect(&f.0, true, true).status, "export");
        fs::write(&f.0, b"MZ").unwrap();
        assert_eq!(inspect(&f.0, true, true).status, "error");
    }
}
