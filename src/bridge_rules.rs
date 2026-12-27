use std::path::Path;

pub fn is_fl_process(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.eq_ignore_ascii_case("FL64.exe") || name.eq_ignore_ascii_case("FL.exe")
        })
}

pub fn is_manager_title(title: &str) -> bool {
    let title = title.trim().to_ascii_lowercase();
    title == "plugin manager"
        || title == "manage plugins"
        || title.starts_with("fl studio plugin manager")
}

pub fn is_native_manager_process(path: &Path) -> bool {
    let matches = |part: Option<&Path>, expected: &str| {
        part.and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(expected))
    };
    let folder = path.parent();
    let tools = folder.and_then(Path::parent);
    let system = tools.and_then(Path::parent);
    let installation = system.and_then(Path::parent);
    matches(Some(path), "PluginManager.exe")
        && matches(folder, "Plugin Manager")
        && matches(tools, "Tools")
        && matches(system, "System")
        && installation
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                let name = name.to_ascii_lowercase();
                name == "fl studio" || name.starts_with("fl studio ")
            })
}

pub fn is_scan_close_prompt(title: &str, class: &str) -> bool {
    class == "#32770"
        && title.trim().to_ascii_lowercase().starts_with(
            "the program is still scanning for plugins. are you sure you want to close",
        )
}

pub const CTRL_ALT_P: (u32, u32) = (0x4000 | 1 | 2, 0x50);

pub fn hotkey_enabled(observe: bool, foreground: Option<&Path>) -> bool {
    !observe && foreground.is_some_and(is_fl_process)
}

pub fn should_replace_manager(path: &Path, title: &str, fl_open: impl FnOnce() -> bool) -> bool {
    is_native_manager_process(path) && is_manager_title(title) && fl_open()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_manage_plugins_requires_native_window_and_visible_fl() {
        let manager = Path::new(r"C:\FL Studio 21\System\Tools\Plugin Manager\PluginManager.exe");
        for title in ["Manage plugins", "FL Studio Plugin Manager v1.8"] {
            assert!(should_replace_manager(manager, title, || true));
            assert!(!should_replace_manager(manager, title, || false));
            for other in ["FL64.exe", "PluginManager.exe", "plugin-catalog.exe"] {
                assert!(!should_replace_manager(Path::new(other), title, || true));
            }
        }
        assert!(!should_replace_manager(manager, "Plugin Picker", || true));
    }

    #[test]
    fn ctrl_alt_p_requires_foreground_fl_and_active_bridge() {
        assert_eq!(CTRL_ALT_P, (0x4003, u32::from(b'P')));
        for exe in ["FL.exe", "FL64.exe"] {
            assert!(hotkey_enabled(false, Some(Path::new(exe))));
            assert!(!hotkey_enabled(true, Some(Path::new(exe))));
        }
        assert!(!hotkey_enabled(false, None));
        assert!(!hotkey_enabled(false, Some(Path::new("editor.exe"))));
    }

    #[test]
    fn recognizes_only_fl_executables() {
        assert!(is_fl_process(Path::new(r"C:\Program Files\FL64.exe")));
        assert!(is_fl_process(Path::new("fl.exe")));
        assert!(!is_fl_process(Path::new("FL64-helper.exe")));
    }

    #[test]
    fn recognizes_manager_titles_without_matching_other_tools() {
        assert!(is_manager_title("FL Studio Plugin Manager v1.8.1.5885"));
        assert!(is_manager_title(" Manage plugins "));
        assert!(!is_manager_title("Plugin Picker"));
        assert!(!is_manager_title("FL Studio 2026"));
    }

    #[test]
    fn recognizes_only_the_manager_in_an_fl_installation() {
        for version in [
            "FL Studio 12",
            "FL Studio 20",
            "FL Studio 21",
            "FL Studio 2026",
            "FL Studio",
        ] {
            let path = Path::new(r"C:\Program Files (x86)\Image-Line")
                .join(version)
                .join(r"System\Tools\Plugin Manager\PluginManager.exe");
            assert!(is_native_manager_process(&path));
        }
        assert!(is_native_manager_process(Path::new(
            r"C:\Program Files\Image-Line\FL Studio 2026\System\Tools\Plugin Manager\PluginManager.exe"
        )));
        assert!(!is_native_manager_process(Path::new(
            r"C:\Other\System\Tools\Plugin Manager\PluginManager.exe"
        )));
        assert!(!is_native_manager_process(Path::new(
            r"C:\FL Studio 2026\System\Tools\Plugin Manager\Other.exe"
        )));
    }

    #[test]
    fn recognizes_only_the_scan_close_confirmation() {
        assert!(is_scan_close_prompt(
            "The program is still scanning for plugins. Are you sure you want to close it now?",
            "#32770"
        ));
        assert!(!is_scan_close_prompt("Close project?", "#32770"));
        assert!(!is_scan_close_prompt(
            "The program is still scanning for plugins. Are you sure you want to close it now?",
            "TForm"
        ));
    }
}
