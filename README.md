# FL Rust Plugin Manager

**English** · [Русский](README.ru.md)

A Windows audio plugin catalog written in Rust. Discover VST2/VST3 plugins, sync favorites with FL Studio, and select or uninstall multiple plugins.

[Download the Windows installer](https://github.com/whereisnomu/FL-Rust-Plugin-Manager/releases/latest/download/FL-Rust-Plugin-Manager-Setup.exe) · [All releases](https://github.com/whereisnomu/FL-Rust-Plugin-Manager/releases/latest) · [MITNC](LICENSE)

![FL Rust Plugin Manager promo](docs/brand/preview.png)

## Installation

1. Download **FL-Rust-Plugin-Manager-Setup.exe** from the release Assets.
2. Run the installer and confirm the per-user installation.
3. In FL Studio, open **Add → Manage plugins**. The bridge opens the catalog automatically.

Only the setup EXE is needed for installation. `SHA256SUMS.txt` is optional and lets you verify the download.

The installer enables the bridge at user login. No hotkey or PowerShell is needed for normal use. If an earlier version is installed, uninstall it first through Windows Installed apps. Settings and backups are preserved.

Version 0.4.3 uses a self-signed certificate. Windows may show a trust or SmartScreen warning on another computer. Check the release source and checksum before running it. To remove the manager, use Windows Installed apps.

## Usage

- **Find** searches names and paths. Click a column header to sort.
- Newly discovered plugins appear at the top with a warm highlight. The next manual **Find installed plugins** scan clears the previous highlights. Background refreshes preserve them, and sorting keeps new rows first.
- The catalog checks folders on startup and when you return to the window after at least 30 seconds. Use **Find installed plugins** to scan immediately. The first scan establishes the baseline. Reinstalling at the same path does not count as new.
- **Ctrl + click** toggles a row and **Shift + click** selects a range. **Select all** selects visible rows and **Clear** clears the selection.
- **Star / Unstar** updates the FL Studio user database. A row's star affects one plugin. Favorites refresh from FL when you return to the catalog.
- **Unstar** removes selected favorites immediately. Removed files are backed up. A message appears if an operation fails or skips a plugin.
- **Remove from DB** removes selected FL user database entries and matching favorites after confirmation. Plugin binaries remain installed. Use **Plugin → Restore backup** to restore the records. FL may recreate them on its next scan.
- **Settings** controls metadata probing and its cache. The catalog reads VST3 module information and file version resources first, then uses a separate process for missing details. Some plugins do not provide this information and remain marked `?`.
- **Uninstall** previews the selected items. A registered Windows uninstaller may remove an entire product or bundle. A verified standalone file without an uninstaller is backed up before removal. Other product data may remain.
- **Plugin → Restore backup** restores backups of favorites and standalone files without overwriting existing files. Backups are stored in `%LOCALAPPDATA%\RustPluginCatalog`.

Close FL Studio and other audio hosts before uninstalling. Built-in FL plugins, system paths and linked paths are skipped. For ambiguous products or bundles without a known uninstaller, use Windows Installed apps.

If the FL database is missing, use **Plugin → Choose folder** and select the folder containing `Installed`, `Effects` and `Generators`. Favorites require an unambiguous FL database entry. If needed, find the plugin once using FL's built-in manager.

## Interface

![New plugins highlighted at the top](docs/screenshots/new-plugins.jpg)

![Catalog window, Options tab](docs/screenshots/options.jpg)

![Catalog window, Plugin tab](docs/screenshots/plugin-details.jpg)

The first screenshot uses demo data. The other screenshots show an earlier version of the window.

## Compatibility and limits

- Windows x64. Standard FL Studio 12 and newer installation paths are detected. Menu launch was verified with English FL Studio 2026. Other versions and locales need verification.
- The bridge watches the native window and opens the catalog. The FL window may briefly appear. Unknown states are left open. FL files are unchanged.
- Discovery checks file headers and exports without running plugin code. Optional metadata probing loads verified plugins in a separate process with a four-second timeout. A plugin may show its own licensing window. For 32-bit plugins, the x64 application uses static metadata and FL database information only.
- The catalog detects 32-bit and 64-bit Windows VST plugins. A VST3 bundle containing both is shown as `32/64`. The application itself remains Windows x64; plugin loading and bridging are handled by FL Studio.
- Signing trust depends on the publisher and certificate chain. See [signing](docs/SIGNING.md).

## Build from source

Requires Rust 1.85+, MSVC Build Tools and the Windows SDK.

~~~powershell
.\scripts\build.ps1
.\scripts\build-installer.ps1 -SkipBuild
~~~

For a signed build, use `scripts/package-release.ps1` with the parameters in the [signing guide](docs/SIGNING.md). By default, `dist/release-assets.txt` lists the installer and checksum. Add `-IncludePortable` for a portable ZIP.

See [integration checks](tests/INTEGRATION.md), [local verification](docs/LOCAL-VERIFICATION.md), [research on reported issues](research/fl-plugin-manager/findings.md) and [portable builds](docs/PORTABLE.md).

This project is independent of Image-Line. FL Studio and VST belong to their respective owners.

The [MITNC license](LICENSE) adds a restriction on using project source code to train or fine-tune Claude. Using Claude as a coding assistant is permitted. This custom license is not an OSI-approved open-source license. Earlier MIT releases retain their original terms.
