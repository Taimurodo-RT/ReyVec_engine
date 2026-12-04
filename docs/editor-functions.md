# Что умеет каждая вкладка редактора

Список умений вкладок для переделки на каркас (К.2, `docs/editor-growth.md`). Перед тем как перенести вкладку, её умения выписываются сюда, и у каждого указан тест, который его держит. После переделки те же тесты должны быть зелёными. Если умение сознательно меняется, это строка «было → стало» в описании PR.

Тесты лежат в `apps/editor/src/editor/` и запускаются `cargo test -p reyvec-editor <имя>`. «Руками» — тестом пока не закрыто, проверяется глазами на ПК.

## Каркас (общее для всех вкладок)

| Умение | Тест |
|---|---|
| Вкладки на всё окно рисуются через общий разъём (`tool.rs`), видимая рисуется, остальные записывают правки | `full_window_tabs_work_through_the_shell` |
| Просьба вкладки «открыть уровень» уводит в «Мир» | `full_window_tabs_work_through_the_shell` |
| Файлы пишутся только через службу `disk::write` | `nobody_writes_past_the_service` |
| Плашка «поменяли в другом месте» над сценой «Мира» | `level_conflict_banner_offers_both_choices` |
| Ctrl+Shift+S — «Сохранить всё» в любой вкладке | `save_all_from_keys_in_any_tab` |
| Ошибка во вкладке не роняет редактор, «Сбросить вкладку» | `monkey_cannot_break_the_editor` (бот-хулиган), руками |

## «Данные»

| Умение | Тест |
|---|---|
| Создать таблицу «+ таблица», файл появляется в `data/` | `full_window_tabs_work_through_the_shell`, `create_undo_delete` |
| Удалить таблицу (в корзину проекта), отменить удаление | `create_undo_delete` |
| Лист и карточка строки рисуются | `draws_sheet_and_card` |
| Переименовать строку: ссылки во всех таблицах правятся, файл записан | `rename_row_fixes_refs_and_saves` |
| Переименовать таблицу: файл переезжает, ссылки на неё правятся | `rename_table_moves_file_and_refs` |
| Переименовать поле внутри вложенного списка | `rename_key_inside_lists` |
| Имена «из сюжета» проверяются | `story_names_are_checked` |
| Таблицу поменяли снаружи: перечитать молча или плашка | `table_changed_elsewhere_is_reloaded_or_held_back` |
| Автосохранение через секунду, Ctrl+S сразу | руками |
| Поиск таблиц и строк, столбцы ↑ ↓, настройка столбца, «Проверка» | руками |

## «Сюжет»

| Умение | Тест |
|---|---|
| Дерево заметок нарисовано (Мир, Персонажи, Диалоги, Задания, Переводы) | `full_window_tabs_work_through_the_shell` |
| Правка заметок и автосохранение, новые задания | `edit_and_autosave_roundtrip` |
| Создать, в избранное, переименовать, удалить заметку | `create_favorite_rename_delete`, `favorites_roundtrip` |
| Переименование правит файлы сюжета и скрипты | `rename_fixes_story_files_and_scripts` |
| «Ссылки сюда» | `backlinks_of_example` |
| Поиск с подсветкой строк, нижняя панель | `search_snippets_and_bottom_panel_are_drawn` |
| Диалог текстом, шаг в шаг с графом | `dialog_as_text_is_drawn_and_kept_in_step` |
| Граф диалога: добавить, убрать, отменить, повторить, правки полей | `add_remove_undo_redo`, `field_edits_undo_by_field`, `new_nodes_pass_parse_after_write` |
| Подсказки модели заменяют строку и добавляют ответы | `model_suggestions_replace_the_line_and_add_answers` |
| Переводы: ключи как у игрока, таблица наружу и обратно, пометки «машинный» | `translation_keys_match_player`, `new_language_table_out_and_back`, `marks_roundtrip`, `request_body_and_reply` |
| Схема, карта сюжета, дорожки задания | `edges_of_example`, `reads_whole_names_only`, `map_has_every_note_and_search_keeps_neighbours`, `lanes_of_example_quest` |
| Проигрыватель разговора | `first_meeting_takes_the_sword_quest`, `start_values_change_the_path`, `highlight_follows_the_talk`, `live_line_without_a_model_says_the_fallback` |
| Заметку поменяли снаружи: перечитать молча или плашка | `note_changed_elsewhere_is_reloaded_or_held_back` |
| Лист персонажа: инициалы, отношения, цвета мест | `initials_and_tagline`, `relation_words_and_place_colors` |

## Дальше

«Интерфейс», «Ассеты», «Логика», «Мир» выписываются сюда перед своей переделкой.
