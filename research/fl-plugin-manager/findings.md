# Проблемы FL Studio Plugin Manager

Проверка по открытым материалам, декабрь 2026 года. Идентификаторы ведут к
[`sources.json`](sources.json) и [`claims.json`](claims.json). Сообщения описывают
опыт авторов. Они не доказывают дефект нашего приложения или частоту проблемы.

| Случай | Источник и оценка | Решение |
| --- | --- | --- |
| C-001 | S-004, средняя. Указаны FL 21.0.1, версия FLUX и повтор после переустановки. | Проверить полноту обхода. Каталог показывает кандидатов и не проверяет загрузку. |
| C-002 | S-005, средняя. Один автор сообщает о повторных потерях звёзд после deep scan. | Исправлено неоднозначное сопоставление одинаковых пресетов. При изменении пресета старая копия сохраняется. |
| C-003 | S-006, средняя. Описано меню Insert/Replace, состав удалённых файлов неизвестен. | Чужие пресеты сохраняются. Автоматически удалять сироты по имени небезопасно. |
| C-004 | S-007, низкая. Поддержка ответила, автор сообщил об успехе. Причина не изолирована. | Мост оставляет неизвестные и занятые окна открытыми. Проверка реального зависания требует FL. |
| C-005 | S-008, низкая. Автор связал остановку сканирования с дополнительными путями. | Тесты повторных корней и ссылок проверяют наш обход. Причина цикла FL не доказана. |
| C-006 | S-009, низкая. Дубликаты в разных категориях Browser, автор сообщил об исправлении. | Не объединяем записи по имени. Классификацию загрузкой плагина каталог не выполняет. |
| C-007 | S-011, низкая. Один автор сообщает о сканировании более 10 минут. | Проверить холодный и повторный поиск на одинаковом наборе. Критерии проверки FL и нашего каталога различаются. |
| C-008 | S-012, высокая для содержания журнала изменений. Image-Line перечисляет исправления 22528 и 22519. | Ошибки исправлялись в FL. Наш каталог не изменяет код FL и не проверяет загрузку плагинов. |

S-001 описывает проверку типов и повторное сканирование, S-002 описывает настройки
сканирования и ограниченное подавление окон. S-003 описывает ручную смену типа.
Эти инструкции помогают интерпретировать жалобы, но не подтверждают их причины.
S-010 описывает подписание и проверку Windows. Подпись проверяется отдельно от
доверия Windows, сведения об отзыве зависят от политики и доступности сети.

Поиск охватывал документацию, форум Image-Line и Reddit, включая запросы о
сканировании, звёздах, дубликатах и зависании. Проверялись открытые тексты
первоисточников. Форум частично скрывает ответы, вложения не изучались. Поиск
других публичных трекеров и сообществ не гарантирует полноты. У разных сообщений
разные версии и условия. Повторных независимых воспроизведений не найдено.

## Ссылки на источники

- S-001 — [Installing Plugins](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/basics_externalplugins.htm)
- S-002 — [File Search & Browser Settings](https://www.image-line.com/fl-studio-learning-content/fl-studio-online-manual/html/envsettings_files.htm)
- S-003 — [Plugin manager error / Plugins show error status](https://support.image-line.com/action/knowledgebase?ans=887)
- S-004 — [Plugin Manager Will Not Detect PLugins](https://forum.image-line.com/viewtopic.php?t=297061)
- S-005 — [Favorite plugins disapear after deep scan](https://forum.image-line.com/viewtopic.php?t=255426)
- S-006 — [Plugin Favorites Not Updating](https://forum.image-line.com/viewtopic.php?t=201978)
- S-007 — [Plugin Manager does not open](https://forum.image-line.com/viewtopic.php?t=280829)
- S-008 — [Plugin Scan NEVER STOPS](https://www.reddit.com/r/FL_Studio/comments/11w2h29/)
- S-009 — [Why do plugins appear four times in the browser?](https://www.reddit.com/r/FL_Studio/comments/1bmjbxk/)
- S-010 — [Use SignTool to sign a file](https://learn.microsoft.com/en-us/windows/win32/SecCrypto/using-signtool-to-sign-a-file)
- S-011 — [Why are Plugin Manager scans exruciatingly slow?](https://forum.image-line.com/viewtopic.php?t=330087)
- S-012 — [FL Studio 2026.1.4 Maintenance Update](https://forum.image-line.com/viewtopic.php?p=2070020)
