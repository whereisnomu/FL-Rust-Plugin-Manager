#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod bridge;
#[cfg(windows)]
mod bridge_rules;
#[cfg(windows)]
mod plugin_info;
#[cfg(windows)]
mod skin;

fn main() {
    #[cfg(windows)]
    if !bridge::handle_args() {
        if skin::demo_mode() {
            skin::run();
        } else if let Some(_catalog_guard) = bridge::catalog_guard() {
            skin::run();
        }
    }
    #[cfg(not(windows))]
    eprintln!(
        "FL Rust Plugin Manager: Windows GUI only. Use plugin-scan for command-line scanning."
    );
}
