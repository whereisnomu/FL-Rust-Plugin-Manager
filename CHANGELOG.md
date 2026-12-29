# Changelog

## 0.4.3

- Added metadata settings, static VST3 and version-resource metadata, and isolated VST2/VST3 metadata probing.
- Enlarged window and folder controls. Star and Unstar now apply without a confirmation dialog.
- Added reversible removal of selected FL database records, separate from uninstalling plugins.

## 0.4.2

- Inspect both 32-bit and 64-bit binaries in Windows VST3 bundles and display `32/64` when both are present.
- Add the MITNC terms for project code, including the No Claude training restriction.

## 0.4.1

- Highlight newly discovered plugins at the top until the next manual scan.
- Refresh the catalog on window activation after 30 seconds, preserving selection.
- Fixed ambiguous shared-preset favorites and case-insensitive paired preset paths.
- Added optional Authenticode signing and verification for the catalog, scanner and installer.
- Documented public FL Studio Plugin Manager reports and verification limits.

## 0.4.0

- Added multi-selection with Ctrl, Shift, Select all and Clear.
- Added bulk Star and Unstar with a file preview, backups and recovery.
- Added matching against FL Studio's Installed database using binary paths and preset hashes.
- Reworked the menu bridge to wait for the catalog and leave unrecognized or busy windows open. Removed the mandatory hotkey.
- Verified the menu launch and catalog activation with FL Studio 2026.
- Renamed the main executable to fl-rust-plugin-manager.exe.
- Added uninstall previews for registered Windows products and reversible removal of verified standalone files.
- Refresh FL favorites when the catalog is activated.

## 0.3.0

- Renamed the application to FL Rust Plugin Manager.
- Added a standalone per-user Windows installer with bridge startup and uninstall registration.
- Added installer payload and simulated installation checks.

## 0.2.0

- Simplified the FL Studio hotkey to Ctrl+Alt+P.
- Added discovery of older FL Studio installations under Program Files (x86).
- Added a demo catalog and screenshots for the README.
- Added the MIT license and a portable Windows x64 release package.
- Tested menu and hotkey launch with FL Studio 2026. Older installation paths are covered by automated tests.
