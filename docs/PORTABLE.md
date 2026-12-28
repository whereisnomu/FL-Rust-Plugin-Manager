# FL Rust Plugin Manager — сборка Windows

## Переносимая сборка

1. Распакуйте весь ZIP в постоянную папку.
2. Запустите `fl-rust-plugin-manager.exe`.
3. Для запуска через Add → Manage plugins выполните из папки архива `.\scripts\install-bridge.ps1` в PowerShell.
4. Для отключения выполните `.\scripts\uninstall-bridge.ps1`.

Не перемещайте папку после установки ярлыка моста. Настройки и резервные копии хранятся в `%LOCALAPPDATA%\RustPluginCatalog`. Горячая клавиша не требуется. Новый мост оставляет штатное окно открытым, если не может подтвердить безопасное закрытие.

Для установщика из исходников используйте `scripts\build-installer.ps1`. Подробности и ограничения приведены в [README](../README.md).
