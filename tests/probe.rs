#![cfg(windows)]
use std::os::windows::process::CommandExt;
use std::process::Command;

#[test]
fn isolated_probe_reads_synthetic_vst2_and_vst3() {
    let dir = std::env::temp_dir().join(format!("fl-probe-fixture-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let dll = dir.join("fixture.dll");
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/probe_plugin.rs");
    let build = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .creation_flags(0x08000000)
        .args(["--crate-type", "cdylib", "--edition", "2021"])
        .arg(&source)
        .arg("-o")
        .arg(&dll)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    for format in ["vst2", "vst3"] {
        let output = Command::new(env!("CARGO_BIN_EXE_plugin-scan"))
            .creation_flags(0x08000000)
            .args(["--probe-metadata", format])
            .arg(&dll)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{format}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["kind"], "Synth");
        assert_eq!(value["vendor"], "Fixture Audio");
    }
    for name in [
        "fixture.dll",
        "fixture.dll.exp",
        "fixture.dll.lib",
        "fixture.pdb",
    ] {
        let file = dir.join(name);
        if file.exists() {
            std::fs::remove_file(file).unwrap();
        }
    }
    std::fs::remove_dir(dir).unwrap();
}
