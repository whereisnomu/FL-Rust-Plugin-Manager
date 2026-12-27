use fl_plugin_manager_rust::{default_roots, scan};
use std::path::PathBuf;

fn usage() {
    println!("FL Rust Plugin Manager");
    println!("plugin-scan [--bench [--runs N]] [ROOT ...]");
    println!("Without roots, scans existing standard Windows VST folders.");
    println!("DLL files are unverified VST2 candidates. No plugin code is loaded.");
}

fn clean(value: &str) -> String {
    value.replace(['\t', '\r', '\n'], " ")
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let mut bench = false;
    let mut runs = 5usize;
    let mut roots = Vec::new();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                usage();
                return;
            }
            Some("--bench") => bench = true,
            Some("--runs") => {
                runs = args
                    .next()
                    .and_then(|n| n.to_str().and_then(|s| s.parse().ok()))
                    .filter(|n| (1..=100).contains(n))
                    .unwrap_or_else(|| {
                        eprintln!("--runs must be between 1 and 100");
                        std::process::exit(2)
                    });
            }
            Some(s) if s.starts_with("--") => {
                eprintln!("Unknown option: {s}");
                std::process::exit(2);
            }
            _ => roots.push(PathBuf::from(arg)),
        }
    }
    if roots.is_empty() {
        roots = default_roots();
    }
    if roots.is_empty() {
        eprintln!("No standard folders found. Specify at least one root.");
        std::process::exit(2);
    }
    if bench {
        let mut times = Vec::new();
        let mut expected = None;
        let mut failed = false;
        for i in 0..runs {
            let result = scan(&roots);
            let counts = (result.candidates.len(), result.error_count);
            if let Some(first) = expected {
                if first != counts {
                    failed = true;
                }
            } else {
                expected = Some(counts);
            }
            let ms = result.elapsed.as_secs_f64() * 1000.0;
            times.push(ms);
            println!(
                "run={} ms={:.3} candidates={} errors={}",
                i + 1,
                ms,
                counts.0,
                counts.1
            );
            if counts.1 > 0 {
                failed = true;
            }
        }
        times.sort_by(f64::total_cmp);
        let n = times.len();
        let median = if n % 2 == 0 {
            (times[n / 2 - 1] + times[n / 2]) / 2.0
        } else {
            times[n / 2]
        };
        println!(
            "median_ms={median:.3} min_ms={:.3} max_ms={:.3}",
            times[0],
            times[n - 1]
        );
        println!("Filesystem cache is not controlled. Counts alone do not prove equal coverage.");
        if failed {
            std::process::exit(1);
        }
    } else {
        let result = scan(&roots);
        println!("format\tname\tpath");
        for c in &result.candidates {
            println!(
                "{}\t{}\t{}",
                c.format.label(),
                clean(&c.name),
                clean(&c.path.to_string_lossy())
            );
        }
        eprintln!(
            "candidates={} errors={} ms={:.3}",
            result.candidates.len(),
            result.error_count,
            result.elapsed.as_secs_f64() * 1000.0
        );
        for error in &result.errors {
            eprintln!("{error}");
        }
        if result.error_count > 0 {
            std::process::exit(1);
        }
    }
}
