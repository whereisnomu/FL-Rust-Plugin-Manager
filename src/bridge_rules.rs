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
        || title == "fl studio plugin manager"
        || title
            .strip_prefix("fl studio plugin manager v")
            .is_some_and(|version| {
                !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')
            })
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

/// Recognize the idle layout of FL's custom-drawn scanner without invoking controls.
pub fn is_idle_layout(
    form: &str,
    find_button: bool,
    options: bool,
    grid: bool,
    busy: bool,
) -> bool {
    form.eq_ignore_ascii_case("TFLStudioPluginScannerMainForm")
        && (find_button || (options && grid))
        && !busy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_layout_rejects_unknown_and_busy_windows() {
        let form = "TFLStudioPluginScannerMainForm";
        assert!(is_idle_layout(form, false, true, true, false));
        assert!(is_idle_layout(form, true, false, false, false));
        assert!(!is_idle_layout(form, false, true, false, false));
        assert!(!is_idle_layout(form, true, true, true, true));
        assert!(!is_idle_layout("OtherForm", true, true, true, false));
    }

    #[test]
    fn add_manage_plugins_requires_native_window_and_visible_fl() {
        let manager = Path::new(r"C:\FL Studio 21\System\Tools\Plugin Manager\PluginManager.exe");
        for title in ["Manage plugins", "FL Studio Plugin Manager v1.8"] {
            assert!(is_native_manager_process(manager) && is_manager_title(title));
            for other in [
                "FL64.exe",
                "PluginManager.exe",
                "fl-rust-plugin-manager.exe",
            ] {
                assert!(!is_native_manager_process(Path::new(other)));
            }
        }
        assert!(!is_manager_title("Plugin Picker"));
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
    fn rejects_other_windows_with_similar_titles() {
        assert!(!is_manager_title("FL Studio Plugin Manager - scanning"));
        assert!(!is_manager_title(
            "The program is still scanning for plugins"
        ));
    }
}
