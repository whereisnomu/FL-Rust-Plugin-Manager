use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt::Write;

/// Tracks paths across scans. Missing paths remain known after partial scans.
#[derive(Default)]
pub struct Discovery {
    initialized: bool,
    known: HashSet<String>,
    pending: HashSet<String>,
}

impl Discovery {
    /// An explicit scan clears the previous highlights and marks its discoveries.
    pub fn observe(&mut self, paths: impl IntoIterator<Item = String>) -> bool {
        let changed = !self.pending.is_empty();
        self.pending.clear();
        self.refresh(paths) || changed
    }

    /// Background refreshes preserve highlights. The first refresh establishes a baseline.
    pub fn refresh(&mut self, paths: impl IntoIterator<Item = String>) -> bool {
        let mut changed = !self.initialized;
        for path in paths {
            if self.known.insert(path.clone()) {
                if self.initialized {
                    self.pending.insert(path);
                }
                changed = true;
            }
        }
        self.initialized = true;
        changed
    }

    pub fn is_new(&self, path: &str) -> bool {
        self.pending.contains(path)
    }

    pub fn encode(&self) -> String {
        if !self.initialized {
            return String::new();
        }
        let mut paths: Vec<_> = self.known.iter().collect();
        paths.sort_unstable();
        let mut out = String::from("discovery-v1\n");
        for path in paths {
            out.push(if self.pending.contains(path) {
                '1'
            } else {
                '0'
            });
            out.push('\t');
            for byte in path.as_bytes() {
                write!(&mut out, "{byte:02x}").expect("writing to a string");
            }
            out.push('\n');
        }
        out
    }

    /// Reject malformed state so it cannot produce misleading new markers.
    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != "discovery-v1" {
            return None;
        }
        let mut result = Self {
            initialized: true,
            ..Self::default()
        };
        for line in lines {
            let (flag, hex) = line.split_once('\t')?;
            if !matches!(flag, "0" | "1") || hex.is_empty() || hex.len() % 2 != 0 {
                return None;
            }
            let bytes: Option<Vec<_>> = hex
                .as_bytes()
                .chunks_exact(2)
                .map(|pair| {
                    let part = std::str::from_utf8(pair).ok()?;
                    u8::from_str_radix(part, 16).ok()
                })
                .collect();
            let path = String::from_utf8(bytes?).ok()?;
            if !result.known.insert(path.clone()) {
                return None;
            }
            if flag == "1" {
                result.pending.insert(path);
            }
        }
        Some(result)
    }
}

/// Keep new entries above older ones regardless of the selected column direction.
pub fn new_first(a_new: bool, b_new: bool, order: Ordering, descending: bool) -> Ordering {
    b_new
        .cmp(&a_new)
        .then_with(|| if descending { order.reverse() } else { order })
}
