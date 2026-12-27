# FL Rust Plugin Manager — portable Windows release

1. Extract the entire ZIP to a permanent folder.
2. Run `plugin-catalog.exe` to open the catalog.
3. To enable the FL bridge, run `scripts\install-bridge.ps1` from PowerShell in this folder.
4. With FL Studio active, press Ctrl+Alt+P or select Add → Manage plugins.
5. To remove the startup shortcut and stop the bridge, run `scripts\uninstall-bridge.ps1`.

The bridge is optional. Do not move the folder while its startup shortcut is installed.
The app runs locally and stores settings under %LOCALAPPDATA%\RustPluginCatalog.
FL Studio 2026 was tested. Older standard installation paths have automated tests,
but live integration with each older FL version remains unverified.

See README.md in the source repository for details and limitations.
