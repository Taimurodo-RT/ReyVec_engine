# Что умеет каждая вкладка редактора

Список умений вкладок для переделки на каркас (К.2, `docs/editor-growth.md`). Перед тем как перенести вкладку, её умения выписываются сюда, и у каждого указан тест, который его держит. После переделки те же тесты должны быть зелёными. Если умение сознательно меняется, это строка «было → стало» в описании PR.

Тесты лежат в `apps/editor/src/editor/` и запускаются `cargo test -p reyvec-editor <имя>`. «Руками» — тестом пока не закрыто, проверяется глазами на ПК.

## Каркас (общее для всех вкладок)

| Умение | Тест |
|---|---|
| Вкладки на всё окно рисуются через общий разъём (`tool.rs`), видимая рисуется, остальные записывают правки | `full_window_tabs_work_through_the_shell` |
| Вкладка с панелями («Интерфейс») рисует свои вкладки панелей и середину через тот же разъём; незаписанное и «Сбросить вкладку» — через него | `text_mode_writes_only_text_that_parses`, `ui_and_logic_workspaces_with_3d_level` |
| Просьба вкладки «открыть уровень» уводит в «Мир» | `full_window_tabs_work_through_the_shell` |
| Файлы пишутся только через службу `disk::write` | `nobody_writes_past_the_service` |
| Плашка «поменяли в другом месте» над сценой «Мира» | `level_conflict_banner_offers_both_choices` |
| Новый предмет уровня получает постоянный номер `id` один раз (следующий за самым большим в файле), копия — новый, вырезанный и вставленный — свой; старые без номера не трогаются (Сб.1) | `new_items_get_ids_once`, `puzzle_room_logic_is_built_with_the_mouse` |
| Ctrl+Shift+S — «Сохранить всё» в любой вкладке | `save_all_from_keys_in_any_tab` |
| Общая история шагов с подписями; «Правка → Отменить: сдвиг «Ящик»» | `undo_redo_keep_labels_and_limit`, `history_steps_are_labelled` |
| Ctrl+Z и меню «Правка» — про видимую вкладку, сцену из «Сюжета», «Данных», «Интерфейса» не трогают | `story_keys_do_not_touch_scene` |
| Ссылка «файл + место» текстом и обратно; файл уходит в свою вкладку | `link_text_roundtrip`, `files_go_to_their_tabs` |
| Указатель ссылок: кто ссылается на файл или папку, со строками (сцены, скрипты, экраны) | `index_finds_users_with_lines` |
| Перенос называет ссылки в скриптах и экранах, которые не правит (файл:строка) | `move_names_refs_it_does_not_fix` |
| Версии форматов: старый файл переводится цепочкой, прежний вид сохраняется, новый не трогается | `chain_upgrades_and_keeps_newer`, `project_upgrade_writes_and_keeps_old` |
| Примеры каждой версии форматов открываются нынешними службами | `every_version_sample_opens` |
| Резервная копия раз в день, только папки проекта, неизменённое — ссылкой | `daily_copy_once_and_only_project` |
| Копии хранятся 14 дней | `keeps_two_weeks` |
| Возврат проекта к копии сохраняет нынешний вид | `restore_brings_day_back_and_keeps_now` |
| Старые `.ron` переименовываются в свои окончания, ссылки (сцены, скрипты, `project.ron`) правятся, перед этим копия | `old_endings_get_new_names_and_links_follow` |
| Окончания файлов игры узнаются (новые и старые) | `endings_are_known` |
| «Проверить проект»: щелчок ведёт на строку битой ссылки и ошибки скрипта | `example_is_clean_and_breakage_is_found` |
| Переход по ссылке в «Мир», «Данные», «Сюжет»; «Шаг назад» / «Шаг вперёд» через вкладки | `full_window_tabs_work_through_the_shell`, `back_and_forward_like_a_browser` |
| Шаг, который возвращает себя сам (модель, глина), хранит подпись при отмене и повторе | `steps_taken_out_keep_their_labels` |
| Панели вокруг сцены (`egui_dock`): вкладку тащат в другую область, брошенная у края сцены панель встаёт прежней ширины (слева 280, справа 320, снизу 220); щелчок по открытой вкладке внизу сворачивает область и обратно; скрипт и «Консоль» открываются сами | `tab_moves_to_another_area_by_drag`, `panel_dropped_by_the_scene_keeps_its_width`, `bottom_tabs_open_and_fold_by_click`, `script_links_open_in_logic` |
| Ошибка во вкладке не роняет редактор, «Сбросить вкладку» | `monkey_cannot_break_the_editor` (бот-хулиган), руками |
| Сценарий из файла нажимает по надписям, печатает, проверяет, снимает и меряет; сбой останавливает его и объясняет причину | `a_scenario_presses_types_and_measures`, `a_failed_step_stops_and_tells_why` |
| Сценарий находит только видимое человеку и кнопки живого экрана игры | `only_what_a_person_sees_is_found`, `simulation_runs_the_screen_script` |
| Осмотр экрана называет обрезанные надписи | `the_look_finds_cut_text` |

## «Данные»

| Умение | Тест |
|---|---|
| Создать таблицу «+ таблица», файл появляется в `data/` | `full_window_tabs_work_through_the_shell`, `create_undo_delete` |
| Удалить таблицу (в корзину проекта), отменить удаление | `create_undo_delete` |
| Отмена правок таблицы с подписью: «новая строка «yabloko»», ««yabloko» · Лечит» | `create_undo_delete`, `table_steps_say_what_changed` |
| Лист и карточка строки рисуются | `draws_sheet_and_card` |
| Переименовать строку: ссылки во всех таблицах правятся, файл записан | `rename_row_fixes_refs_and_saves` |
| Переименовать таблицу: файл переезжает, ссылки на неё правятся | `rename_table_moves_file_and_refs` |
| Переименовать поле внутри вложенного списка | `rename_key_inside_lists` |
| Имена «из сюжета» проверяются | `story_names_are_checked` |
| Таблицу поменяли снаружи: перечитать молча или плашка | `table_changed_elsewhere_is_reloaded_or_held_back` |
| Автосохранение через секунду, Ctrl+S сразу | руками |
| Поиск таблиц и строк, столбцы ↑ ↓, настройка столбца, «Проверка» | руками |
| Лист: сортировка по столбцу и имени, поиск строк (и во вложенных списках), перетаскивание строк, копия строки (значок «Копия») / Ctrl+D с отменой (Д.4) | `sheet_sorts_searches_copies_and_moves`, `sort_by_number_text_and_id_and_back`, `search_finds_names_values_and_lists`, `move_rows_up_down_and_to_end`, `copy_gets_free_name_under_the_source`; перетаскивание мышью — руками |
| Ячейка «файл проекта»: картинка, выбор из файлов проекта «…» с поиском, «файла нет» в «Проверке» (Д.5) | `asset_cells_list_files_and_report_missing_ones`, `scan_lists_assets_without_service_folders`, `missing_file_is_a_problem`, `raster_thumb_is_read_once`; меню «…» — руками |
| Обмен листом с Excel и Google-таблицами: «Копировать» / Ctrl+C, Ctrl+V — вставка одним шагом отмены, обновление строк по имени (Д.7) | `paste_from_excel_is_one_undo_step_and_copy_fills_clipboard`, `copy_and_paste_back_is_the_same_table`, `excel_rows_without_header_and_with_russian_numbers`, `header_by_titles_updates_matching_rows_and_reports_unknown`, `quoted_cells_keep_tabs_and_newlines`, `names_from_titles`; настоящий Excel — руками |
| Большие таблицы: рисуются только видимые строки (Д.8) | `big_table_draws_only_visible_rows`, `window_takes_visible_rows_with_spare`; прокрутка на ПК — руками |
| Ячейка «условие Luau»: ошибки Luau и опечатки в `data.…`, подсказка по Tab (Д.9) | `expressions_and_blocks_are_checked_like_the_engine`, `suggestions_after_data_and_words`; Tab в поле — руками |
| Правка многих строк: галочки, «=», «+», «×», «пусто», удаление выбранных; смена вида столбца переводит значения (Д.10) | `set_add_multiply_and_clear_selected_rows`, `selected_rows_bar_and_bulk_labels`, `new_kind_converts_values`; кнопки полосы — руками |
| Кнопки и метки вкладки — значки Lucide (`icons::button`, `icons::paint`); неизвестное имя значка роняет отладочную сборку | `draws_sheet_and_card`, `big_table_draws_only_visible_rows`, `monkey_cannot_break_the_editor` |
| «Где используется»: скрипты и персонажи, переход к месту; удаление используемой строки — с вопросом (Д.6) | `used_rows_are_listed_and_asked_before_delete`, `script_refs_skip_comments_strings_and_longer_names`, `engine_project_uses_are_found` |
| «+ таблица» по образцу: Еда, Оружие, Враги, Добыча, виды блоков RPG в `data/bloki` (Д.11) | `templates_parse_and_land_in_their_folders` |
| Виды столбцов «несколько ссылок», «шанс, %», «диапазон от–до» (Д.12): ячейки, проверка, переименование строк, перевод при смене вида | `refs_chance_and_range_kinds`, `chance_sum_over_100_in_a_list_is_a_warning` (reyvec-data), `script_reads_refs_chance_and_range` (reyvec-script), `rename_row_fixes_refs_and_saves`, `draws_sheet_and_card`, `new_kind_converts_values`; галочки в списке — руками |
| Образец строки (Д.13): поля берутся у образца, правка делает своим, «+ строка на основе этой», переименование и удаление образца | `row_takes_missing_fields_from_its_base` (reyvec-data), `row_with_base_reads_inherited_fields` (reyvec-script), `row_base_is_drawn_renamed_and_guarded`; круговая стрелка и цепочка — руками |

## «Сюжет»

| Умение | Тест |
|---|---|
| Дерево заметок нарисовано (Мир, Персонажи, Диалоги, Задания, Переводы) | `full_window_tabs_work_through_the_shell` |
| Правка заметок и автосохранение, новые задания | `edit_and_autosave_roundtrip` |
| Отмена в заметке персонажа, задания, мира: буквы поля — один шаг, подпись «правка «Лиса»» | `character_edits_undo_by_field` |
| Создать, в избранное, переименовать, удалить заметку | `create_favorite_rename_delete`, `favorites_roundtrip` |
| Переименование правит файлы сюжета и скрипты | `rename_fixes_story_files_and_scripts` |
| «Ссылки сюда» | `backlinks_of_example` |
| Поиск с подсветкой строк, нижняя панель | `search_snippets_and_bottom_panel_are_drawn` |
| Диалог текстом, шаг в шаг с графом | `dialog_as_text_is_drawn_and_kept_in_step` |
| Граф диалога: добавить, убрать, отменить, повторить (с подписями «удаление «vopros»»), правки полей | `add_remove_undo_redo`, `field_edits_undo_by_field`, `new_nodes_pass_parse_after_write` |
| Подсказки модели заменяют строку и добавляют ответы | `model_suggestions_replace_the_line_and_add_answers` |
| Переводы: ключи как у игрока, таблица наружу и обратно, пометки «машинный» | `translation_keys_match_player`, `new_language_table_out_and_back`, `marks_roundtrip`, `request_body_and_reply` |
| Готовые экраны читаются без ошибок отладчика и влезают; экраны в открытый файл получают свободные имена; свои куски пишутся и ставятся; всё мышью | `every_ready_screen_reads_without_problems`, `template_screens_get_free_names_in_an_open_file`, `piece_is_saved_and_read_back`, `ready_screens_and_pieces_with_the_mouse` |
| Несколько блоков (Shift+щелчок в дереве и на экране): выравнивание обоих, Ctrl+C / Ctrl+V в другой файл, не-блоки не вставляются, Delete одним шагом отмены; `.align` прижимает блок; расстояния с Alt; все размеры окна сразу | `shift_choice_skips_root_inner_and_button_text`, `align_words_and_distances`, `many_blocks_align_copy_and_paste_with_the_mouse`, `all_window_sizes_with_the_mouse` |
| Режимы — значки; вкладки, которые не помещаются, узкие (первые буквы), видимая широкая и не залезает на значки | `narrow_tab_letters`, `mode_icons_and_narrow_tabs_with_the_mouse` |
| Текстовый режим без правой панели; быстрые панели: квадратик цвета, Ctrl+щелчок по цвету и числу, «+» правит текст и файл, Esc закрывает; панели модификаторов `.size`, `.align`, `.padding`/`.margin`, `.shadow`/`.glow`, `.transition`; картинки, градиент, `var`, `.class`; перевод, переход, функция кнопки, подсказка после точки; значок `Icon("…")` — поиск по Lucide и своим `ui/icons` | `values_under_the_cursor`, `icon_panel_searches_lucide_and_the_game_icons`, `russian_letters_never_break_the_lookups`, `own_write_is_not_a_change_from_elsewhere`, `tab_shows_whether_the_file_is_written`, `theme_gaps_are_listed_and_filled`, `modifier_panels_read_and_write_their_brackets`, `picture_gradient_var_and_class_panels_know_the_project`, `translation_screen_and_function_panels`, `hints_screens_and_functions_are_found`, `hint_after_a_dot_inserts_a_modifier`, `quick_panels_in_text_mode_with_the_mouse` |
| Значки из библиотеки Lucide: есть в наборе, рисуются один раз на размер, середина шестерёнки пустая | `icons_are_there_and_whole`, `search_by_name_then_words`, `icon_is_drawn_once_per_size` |
| Тема = переменные + базовые стили, файл стилей поверх, системные темы, расширения `.ruit`/`.ruis` (движок `reyvec-ui`) | `theme_base_styles_sit_under_everything`, `system_themes_cover_every_block_kind`, `theme_and_styles_files_have_own_extensions` |
| Таблица темы при открытии её файла, переменные темы справа, блоки в таблицу не добавляются; щелчок по блоку — его базовый стиль справа, правка в `style Вид { }` темы, Ctrl+Z; тема и стили экрана в шестерёнке пишутся в head, Ctrl+Z | `head_lines_change_one_by_one`, `base_styles_of_a_theme_are_edited_in_place`, `theme_files_and_table_screen`, `theme_table_and_screen_head_with_the_mouse` |
| Схема диалога на общем холсте узлов (`egui-snarl`): все карточки, перенос, стрелки мышью, меню «новая карточка» и меню карточки | `canvas_shows_every_card_and_keeps_the_dialog`, `canvas_wire_sets_the_target`, `add_remove_undo_redo` |
| Карточки диалога на общих основах холста; настройки реплики — свёрнутой полосой внизу с фишками заданного | `cards_use_canvas_bases_and_line_settings_marks` |
| Схема, карта сюжета, дорожки задания | `edges_of_example`, `reads_whole_names_only`, `map_has_every_note_and_search_keeps_neighbours`, `lanes_of_example_quest` |
| Проигрыватель разговора | `first_meeting_takes_the_sword_quest`, `start_values_change_the_path`, `highlight_follows_the_talk`, `live_line_without_a_model_says_the_fallback` |
| Заметку поменяли снаружи: перечитать молча или плашка | `note_changed_elsewhere_is_reloaded_or_held_back` |
| Лист персонажа: инициалы, отношения, цвета мест | `initials_and_tagline`, `relation_words_and_place_colors` |
| Конструктор персонажа (Сю.34а): лист из блоков по порядку `parts`, пустая страница у нового, «+ Блок» с поиском, выше/ниже/убрать, перетаскивание | `old_files_show_what_is_filled`, `parts_are_added_moved_and_removed`, `character_sheet_is_built_from_blocks` |
| Наборы под жанр (Сю.34б): «Набор…» добавляет блоки «Визуальной новеллы» или «РПГ», набор проекта для новых персонажей в `story/nabor.ron` | `presets_add_their_blocks`, `character_sheet_is_built_from_blocks` |
| Подсказки недостающих блоков (Сю.34в): под плашкой листа и в «Проверке», кнопка «+ Блок» | `story_asks_for_missing_blocks` |
| Свободные заметки (Сю.14): создать, писать, ссылки `[[…]]`, переименовать с правкой ссылок, ссылка в никуда создаёт заметку, удалить; «Правка» и «Чтение» | `notes_are_created_written_renamed_and_drawn`, `typed_link_is_completed`, `candidates_after_brackets`, `highlight_keeps_every_letter`, `example_note_links_resolve`, `renames_fix_links_in_notes` |
| Умная проверка (Сю.15): карточки, до которых не дойти, разговоры без конца, условия на переменные, которые никто не меняет (и скрипты), тупики заданий; на примере — одна настоящая дыра | `dead_cards_loops_and_frozen_vars`, `example_has_no_deep_problems`, `smart_check_of_engine_example` |
| Места (Сю.16): раздел «Места», список места в распорядке, цвет места на полосе дня, «Кто здесь бывает», опечатка места в проверке, переименование правит распорядки | `places_are_drawn_created_and_renamed`, `hours_at_a_place_go_round_the_clock`, `locations_typos_and_rename`, `relation_words_and_place_colors` |
| Портреты (Сю.17): картинки по настроениям в `story/characters/<id>/`, перетаскивание на лист, портрет на листе, карточке реплики и в «Тесте», предупреждение о настроении без картинки, папка переезжает при переименовании | `portraits_are_dropped_drawn_checked_and_moved`, `pictures_load_small_and_reload_when_changed`, `mood_then_usual_then_first`, `pictures_are_found_in_the_character_folder` |
| Подпапки и метки (Сю.18): папки в разделах, перенос мышью, создать/переименовать/удалить пустую папку, игра читает подпапки, метки `#слово` и поиск по ним | `folders_are_made_filled_renamed_and_tags_filter`, `folder_names_and_order`, `files_in_subfolders_are_read`, `tags_are_words_after_a_hash` |
| Доска глав (Сю.27): главы столбцами, сцены карточками (портрет, место, «что происходит»), перенос мышью между главами и внутри, порядок в `story/doska.ron`, место сцены в проверке и переименовании | `board_orders_chapters_and_moves_scenes`, `lead_is_first_speaker_who_is_not_the_hero`, `locations_typos_and_rename` |
| Линза (Сю.28): глава или персонаж — дерево, карта, доска и «Проверка» только про него и его связи на шаг; перенос карточки под линзой встаёт рядом с видимыми | `lens_keeps_a_chapter_or_a_person_with_their_links`, `drop_under_a_lens_lands_next_to_the_visible_cards` |
| Карта мест (Сю.29): места кружками, ползунок часа и «▶», кто где по распорядку, кто может заговорить, сцен в месте; расстановка в `story/karta-mest.ron` | `who_is_where_follows_the_daily_routine`, `new_places_stand_on_a_circle_and_moved_ones_stay` |
| Паутина отношений (Сю.30): персонажи кругами, отношения стрелками (цвет — знак, толщина — сила, «начало → куда дойдёт»), щелчок по стрелке — где меняется, со ссылками на диалоги | `relations_of_example_start_and_change` |
| Сводка главы (Сю.31): «≡» у главы на доске — сцены, реплики, слова, без голоса, где кончаются задания; список дел со ссылками (ошибки, нет «что происходит» или места, перевод, задание без конца) | `summary_counts_lines_and_lists_what_to_finish`, `quest_that_never_ends_is_a_red_todo` |
| Сыграть отсюда (Сю.32): с карточки схемы, сцены доски или главы — раньше стоящие сцены сыграны сами, путь до карточки пройден, подогнанное — строками «Подогнано» | `play_from_a_card_after_earlier_scenes`, `walk_to_a_card_sets_the_world_on_the_way`, `walk_says_what_it_had_to_force` |
| Прогон задания целиком (Сю.20): после конца разговора «Продолжить» другим с тем же миром (диалоги взятых заданий первыми), сохранённые миры «Начать с него» | `quest_run_continues_with_the_same_world`, `saved_world_becomes_the_start` |
| Свой экран реплики (МС.5): поле «Свой экран», проверка имени и того, что экран с такой ролью есть | `screen_names_are_checked`, `own_screen_needs_a_screen_with_that_role` |
| «Как в игре» в «Тесте» (МС.5): реплика показана настоящим экраном игры своей роли (`ui/story.rui` проекта или полка движка) с ключами `story.*` и печатью по буквам (МС.6, «Дальше» допечатывает); движок рисует его под панелью, «Сюжет» это место не закрашивает | `as_game_gives_the_engine_a_say_screen`, `preview_draws_the_say_screen_with_story_keys` |
| Две заметки рядом (Сю.19): «Открыть рядом» в дереве и на вкладке, правая половина листом, «⇄» и «×», та же или удалённая заметка закрывает половину | `two_notes_side_by_side` |
| Озвучка (Сю.22): реплики со звуком и без, таблица для актёров туда и обратно | `voice_table_out_and_back_in_a_project`, `table_out_and_back`, `existing_file_is_seen_and_suggested_file_is_taken` |
| Копировать, вставить и повторить карточки схемы (Сю.21): Ctrl+C/V/D, новые имена, стрелки внутри группы — к копиям, отмена | `copied_cards_paste_with_new_names_and_inner_arrows` |
| Карточка «Сцена» визуальной новеллы (Сю.24): фон, три места, музыка, затемнение; кадр в «Тесте»; текстом туда и обратно | `scene_card_round_trips_and_sets_the_shot`, `scene_shot_reaches_the_keys` |
| Концовки (Сю.25): карточка «Концовка», таблица «выбор → концовка», счёт пройденных в «Тесте» | `choices_lead_to_endings_and_decisive_ones_are_marked`, `ending_is_remembered_and_goes_through_text`, `jumps_carry_endings_from_other_dialogs`, `endings_view_lists_endings_and_counts_test_runs` |
| Рамки-группы на схеме (Сю.21): Ctrl+G, подпись, «Убрать рамку», рамка вокруг карточек, в файле диалога | `group_frames_follow_cards_and_survive_the_file` |
| Глава одним текстом (Сю.33): «текст» у главы на доске — сцены подряд `=== Название [имя]`, правка сразу в диалоги, новая сцена — новый диалог в папке главы, порядок текста — порядок доски | `chapter_text_edits_scenes_and_adds_a_new_one`, `chapter_goes_to_text_and_back_unchanged`, `new_scene_written_in_text_becomes_a_dialog`, `errors_point_to_lines_of_the_whole_chapter` |

## «Речь»

Мастерская диалоговой системы `dlg-*` (Рч.3, `speech_ui.rs`); логика — в `dlg-studio`, его тесты в `crates/dlg-studio`.

| Умение | Тест |
|---|---|
| Набор проекта (`dialog/` с `layers.ron`) или, без него, набор движка `engine:/dialog/ru`; жители и матрица знаний читаются | `opens_the_engine_set_without_a_project` |
| Превью разговора: житель, доверие, своя реплика, ответ; «почему так» по шагам и правила последней фразы | `preview_answers_and_explains` |
| Формы слова по индексу Зализняка | `word_table_declines_by_index` |
| Синоним понятию пишется в файл набора проекта; набор движка только для просмотра | `project_set_takes_a_synonym`, `engine_set_is_read_only_for_synonyms` |
| Все четыре страницы рисуются | `every_page_draws`, `every_workspace_lays_out` |
| Проблемы набора со строкой, щелчок открывает файл; «Пересобрать» | руками |

## «Интерфейс»

| Умение | Тест |
|---|---|
| Экран игры в рамке размера окна, рамка вписана в окно и держит стороны | `frame_fits_in_the_view_and_keeps_its_sides`, `screen_frame_handles_resize_and_turn` |
| Экраны видны и с открытым 3D-уровнем, панели знают проект | `ui_and_logic_workspaces_with_3d_level` |
| Папка `ui/` движка открывается, блоки выбираются щелчком | `engine_ui_folder_opens_and_blocks_are_picked` |
| Спрятанные и закреплённые блоки щелчок проходит насквозь | `hidden_and_locked_blocks_are_clicked_through` |
| «Открыть»: снимок каждого экрана | `open_dialog_has_shots_of_every_screen` |
| Вкладки файлов, «Создать», «Импорт» | `tabs_create_and_import` |
| Каждый блок библиотеки ставится в пустой экран | `every_library_block_goes_into_an_empty_screen` |
| Правка свойств пишет файл строками, «Отменить» с подписью («свойство «font»», «текст») | `edits_go_into_the_file_line_by_line_and_undo` |
| «Стиль» разделами: обводка, тень, свечение, градиент, место у родителя — по модификатору в файле | `style_sections_write_modifiers` |
| «Стиль» СП.2: толщина букв, строки слева/по центру/справа, ширина и высота с режимом (своя, авто, во всё, доля %), место сеткой 3×3 и «Растянуть», «виден в игре», разделы «Полоска» и «Ползунок» | `text_and_layout_are_set_with_the_mouse` |
| «Стиль», вкладка «Состояния» Вз.2: «Удерживают», «Над ним несут», «Проиграть» (движение при входе), «Показать часть» | `state_motion_and_parts_are_set_with_the_mouse` |
| «Стиль» СП.3, вкладка «Состояния»: поля пишут внутрь `.pressed { }` / `.hover { }`, точка убирает своё из состояния | `states_are_set_with_the_mouse` |
| «Стиль» АН.1, раздел «Движение»: появление, отклик (подпрыгнуть, вдавиться), внимание (пульс…), «▶ Показать», вид кнопки, подсветка при наведении | `ready_motions_are_set_with_the_mouse` |
| У каждого модификатора языка экранов есть место: мышью (где) или только текстом (почему) | `every_modifier_has_a_place` |
| Тема и стили: переменные темы правятся с комментариями, правила стилей находятся, «Сделать стилем» — та же картинка, Ctrl+Z одним шагом | `theme_vars_are_found_and_set_keeping_comments`, `engine_theme_and_styles_are_read`, `make_style_moves_look_and_keeps_the_picture`, `make_style_with_the_mouse` |
| Переводы: слово языка правится и дописывается, файлы языков движка читаются после правки, «Сделать переводимым» мышью | `lang_values_are_read_changed_and_added`, `engine_lang_files_take_a_new_key`, `text_is_made_translatable_with_the_mouse` |
| Экран собран мышью с нуля: библиотека, перетаскивание, копия, текст, новый экран | `game_screen_is_built_with_the_mouse_from_scratch` |
| Рамка: размер и поворот ручками, видно сразу; Ctrl+Z, Ctrl+Y, Delete с клавиатуры | `screen_frame_handles_resize_and_turn`, `frame_drag_is_seen_live_and_keys_undo` |
| Действия кнопки во вкладке «Логика» | `button_actions_are_set_in_the_logic_tab` |
| «Симуляция»: кнопки нажимаются, реакции в «Консоли», Esc назад | `screen_simulation_presses_buttons_and_logs_reactions` |
| «Симуляция» выполняет функции скриптов: `game.heal` меняет пример, `ui.open` переходит, ошибка видна | `simulation_runs_script_functions` |
| Текстовый режим: записывается только правильный текст, ошибка видна | `text_mode_writes_only_text_that_parses` |
| Подсветка текста `.rui` | `rui_text_is_coloured_without_gaps` |
| «Отладка»: мёртвые кнопки и нет функции, экраны движка без ошибок, число на ярлыке | `finds_dead_buttons_and_missing_functions`, `engine_demo_screens_have_no_errors` |
| Пример данных игры: пути и списки из текста экрана, придуманные значения, окно «Данные игры для просмотра», «Симуляцию» не затирает | `finds_game_paths_and_lists_in_screen_text`, `sample_fills_engine_screens_and_keeps_live_changes`, `sample_window_feeds_the_open_screen` |
| Настройки просмотра (тема, язык, уровень позади), дерево блоков: глаз, замок, «Переименовать» | руками |

## «Ассеты»

Проводник (К.2в) подключён к каркасу разъёмом и шлёт общие просьбы (`Request`). «Ассеты» — только файлы: проводник, перенос, конвертация, предпросмотр (решение Романа 2026-12-06, К.7). Редактор моделей переехал во вкладку «Формы», редактор кода — на страницу «Поведения» «Логики» (ЛК.1); их строки ниже остались здесь, чтобы тесты не потерялись.

| Умение | Тест |
|---|---|
| Дерево проекта, хлебные крошки, цвета видов файлов | `project_tree_has_scenes_and_assets`, `crumbs_follow_path`, `file_kinds_have_their_own_colours` |
| Плитки, выделение рамкой, подписи, размеры и порядок | `band_selects_tiles`, `words_sizes_and_order` |
| Клавиши: переименовать, удалить, отменить, открыть | `keys_rename_delete_undo_and_open` |
| Подписи шагов отмены: «переименование «a.svg» → «a2.svg»», «удаление «a.svg»» | `labels_follow_files` |
| Открыть: модель — в «Формы», скрипт — в «Логику», сцену — в «Мир», таблицу — в «Данные» | `script_links_open_in_logic`, `keys_rename_delete_undo_and_open`, `data_table_opens_in_data_tab` |
| Открытую сцену не перенести, корень на месте | `open_scene_cannot_move_and_root_is_fixed` |
| Перенос и переименование правят ссылки в сценах, моделях, глине; отмена | `rename_svg_rewrites_scene_and_undo_restores`, `moving_model_folder_fixes_use_and_clay`, `moving_scene_keeps_its_own_links` |
| Копия, корзина проекта, конфликты имён, восстановление | `copy_trash_undo_and_conflicts`, `trash_lists_restores_and_erases`, `bin_restores_undoes_and_erases` |
| Метки файлов едут за файлами | `labels_follow_files`, `set_follow_copy_and_erase` |
| Ступень готовности (Фб.6): поставить, снять, фильтр «Готовность» и «Без отметки», едет за файлом | `stages_mark_files_and_filter_them`, `set_follow_copy_and_erase` |
| Новые ассеты по шаблонам читаются | `new_asset_texts_parse`, `names_split_and_check` |
| Конвертер звука, отмена | `convert_sound_and_undo`, `kbps_table` |
| Ручки рецепта в свойствах (Фб.1б): «Другой», ползунок пишет файл, когда отпустили, «Ручки по умолчанию»; комментарии в начале файла остаются | `recipe_knobs_write_the_file_when_released`, `recipe_text_keeps_comments_and_reads_back` |
| Миниатюры моделей, рецептов и сцен | `recipe_thumbnail_builds_the_fence`, `rack_thumbnail_has_model_in_middle`, `forge_billet_lists_clay_and_scene_renders`, `saved_thumbnail_is_fresh_until_file_changes`, `old_size_thumbnail_is_stale`, `half_keeps_colour_at_edges` |
| Миниатюры картинок (мелкая — без размытия), рисунков SVG, звука (волна), шрифтов («Аа» буквами шрифта), сеток glTF | `every_media_kind_gets_a_picture`, `small_picture_is_enlarged_without_blur_and_centered`, `sound_wave_and_font_letters_sit_in_the_middle` |
| «Проверить проект» | `example_is_clean_and_breakage_is_found` |
| Где используется (один проход для карты сюжета) | `users_by_ext_matches_used_in_in_one_pass` |
| Редактор кода: проверка типов, подсказки, сохранение, закрытие, пары скобок, поиск, переход к строке | `type_check_complete_save_and_close`, `pairs_comment_find_goto_and_warnings`, `luau_text.rs` (9 тестов) |
| Скрипту экрана не нужна `update`; инструменты не закрывают экран игры и его ошибку | `screen_script_is_created_from_the_card`, `tools_do_not_cover_the_screen_or_the_error` |
| Избранные значки ищутся по-русски | `favourites_are_searched_in_russian` |
| Скрипт поменяли снаружи — правки не затираются | `script_changed_elsewhere_is_not_overwritten` |
| Редактор моделей: Esc, ошибки, колесо, клавиши частей, ручки, глина, контуры | `shape_view_closes_on_esc_and_shows_error`, `shape_view_wheel_keys_and_part_commands`, `turn_and_size_handles_edit_the_part`, `brush_on_clay_dabs_and_click_beside_selects`, `contour_points_are_dragged_and_added_with_the_mouse`, `new_extrude_and_revolve_parts_read_and_stretch` |
| Переход «Мир» → «Формы» без мелькания уровня; «Формы» без модели — список моделей | `switch_to_shapes_does_not_flash_level`, `every_workspace_lays_out` |
| Файлы из Windows перетаскиванием: копия в открытую папку (из корня — в `assets`), выбраны, MP3/FLAC и большие или редкие картинки — сразу окно «Конвертировать…», Ctrl+Z уносит | `files_dropped_from_windows_are_copied_and_mp3_offers_convert` |
| Фильтр по виду, метке и дате: ищет и во вложенных папках, папки не показывает, снимается «×» | `filter_by_kind_label_and_age_looks_into_subfolders` |
| Фильтр «не используются нигде» (ассеты без ссылок) и «со ссылками на пропавшие файлы» | `unused_assets_and_files_with_missing_links_are_found` |
| Поле переименования не сдвигает плитки | `rename_field_keeps_tiles_in_place` |
| «Движок»: полка только для чтения, перетаскивание с неё — копия | `engine_shelf_is_read_only_and_drag_copies` |
| Стандартные папки: создаются, закрыты от переименования и удаления, «Создать» и перенос из Windows раскладывают по виду | `standard_folders_are_made_locked_and_used_for_new_files`, `files_dropped_from_windows_are_copied_and_mp3_offers_convert` |
| Удаление предупреждает о ссылках снаружи по указателю ссылок, без обхода проекта в кадре | `delete_counts_outside_users_from_index` |
| «Быстрый доступ»: закреплённые папки и недавние файлы в `.dostup.ron`, переименование ведёт запись | `quick_access_remembers_pins_and_recent_and_follows_renames`, `moves_carry_pins_and_recent_including_inside_folders` |
| Переименование нескольких: «Заменить», «Добавить», «Нумерация» по порядку папки, окончание остаётся, повторы и занятые имена не пускают, один шаг отмены | `f2_with_several_selected_numbers_them_in_one_step`, `replace_affix_and_number_keep_the_ending`, `repeats_and_bad_names_are_problems` |
| Быстрый просмотр по пробелу: картинка, рисунок, звук с волной и прослушиванием, шрифт, текст, модель; стрелки ведут просмотр, Esc и пробел закрывают, Enter открывает | `space_looks_arrows_follow_and_esc_closes`, `pictures_svg_fonts_text_and_sound_load`, `mono_goes_to_both_ears_and_stops_at_the_end`, `half_rate_file_is_stretched_between_samples` |

## «Логика»

«Логика» — другой взгляд на тот же уровень, что в «Мире»: та же сцена, то же дерево, свои карточки в «Свойствах», провода поверх сцены, вкладка «Управление». С ЛК.1 у неё три страницы: «Уровень» (это всё), «Поведения» (библиотека поведений проекта и код на всё место, `logic_ui/pages.rs`) и «Журнал игры». Её код уже живёт отдельно (`logic_ui/`) и с каркасом говорит только действиями (`Action`), сцену меняет через них же. Поэтому своего разъёма у неё нет: она переедет вместе с «Миром» (К.2д), когда у уровня появится свой разъём «вид на сцену» — им будут пользоваться и «Мир», и «Логика».

| Умение | Тест |
|---|---|
| Вся логика комнаты-головоломки собирается щелчками и цифрами: точка появления, счётчик-замок, провода плит и рычага, урон шипов, пути плота и лифта; сцена совпадает с написанной руками и проходится | `puzzle_room_logic_is_built_with_the_mouse` |
| Свойства и метки предмета пишутся в файл сцены и читаются обратно | `props_and_tags_round_trip_through_scene_file`, `kinds_convert_and_names_checked` |
| Провода: в файл и обратно, цели находятся, плохие провода объяснены словами | `wires_round_trip_and_targets_resolve`, `bad_wires_are_explained` |
| Детали (кнопка, дверь, таймер, путь, точка появления, счётчик, зона) — новые читаются сценой | `fresh_pieces_parse_in_scene_file` |
| Скрипты: свободные имена, шаблоны компилируются | `new_scripts_get_free_names_and_template_text`, `templates_compile` |
| Три страницы: «Поведения» и «Журнал» без сцены, «Играть» возвращает на «Уровень» (ЛК.1) | `logic_pages_switch` |
| Библиотека поведений: группы по месту и тексту, поведения проекта находятся (ЛК.1) | `groups_by_place_and_text`, `project_behaviours_are_found` |
| Карточка «Поведения»: настройки мышкой, второе поведение из меню, запись `behaviours` с `params` (ЛК.2) | `behaviour_settings_are_set_with_the_mouse`, `behaviours_text_round_trips`, `defaults_follow_kind` |
| Иерархия «Логики»: деталь и число проводов у предмета, фильтр «Только с логикой» (ЛК.3) | `badges_name_piece_and_wires`, `logic_filter_keeps_only_objects_with_logic` |
| Вкладка «Проблемы»: провода, поведения без файла, ошибки скриптов, лишние настройки (ЛК.4) | `wires_scripts_and_params_are_listed` |
| «Поведения»: «+» создаёт поведение из образца, «Где используется» называет предметы (ЛК.5а) | `new_behaviour_from_the_library`, `holders_are_named_by_scene` |
| «Поведения»: файлы вкладками, слова каталога (с ЛН.2 — в библиотеке справа) — перетащить или дважды щёлкнуть (ЛК.5б) | `behaviour_files_open_as_tabs`, `book_words_are_inserted_and_dropped`, `snippets_put_caret_inside_brackets` |
| «Поведения»: вид «Кратко» — обработчики и шаги словами (ЛК.6) | `trap_reads_as_steps`, `else_and_loops_and_own_functions`, `brief_view_follows_text` |
| «Журнал игры»: сигналы за игру, поиск, переход к предмету (ЛК.7) | `feed_keeps_new_and_restarts`, `line_reads_as_sentence` |
| «Стенд» под кодом: поведение без уровня (ЛК.8) | `trap_runs_on_the_stand`, `unknown_thing_is_an_error_line` |
| Поведение узлами (`.rlogic`): холст, провод в пустоту → подходящие узлы, значения в карточке, «Как код» (ЛВ.2) | `nodes_are_built_with_the_mouse`, `nodes_behaviour_opens_as_canvas`, `wires_only_join_fitting_pins`, `dropped_wire_lists_fitting_nodes` |
| Ошибки узлов: перевод и игра — на узле, «Проблемы» и карточка предмета называют узел (ЛВ.3) | `game_errors_land_on_their_node`, `behaviour_text_of_nodes_is_luau`, `wires_scripts_and_params_are_listed` |
| Значения в полях узлов: «▾» — настройка, своё поле, поле героя; значение с одним проводом сворачивается в поле; «предмет» — списком уровня (ЛН.1) | `field_value_is_picked_from_the_menu`, `values_fold_into_fields`, `value_wired_alone_folds_and_comes_back` |
| Библиотека узлов справа: группы свёрнуты, двойной щелчок ставит узел следом с проводом, узел тянут на холст; у кода — те же группы со словами каталога; слева дерево папки скриптов и карточка файла (ЛН.2) | `library_nodes_are_added_with_double_clicks_and_drag`, `every_node_has_a_group_and_a_title`, `code_has_the_same_words_as_the_old_book`, `scripts_tree_has_folders_and_outside` |
| Порядок на холсте: «Разложить», «Столбцом» / «Строкой», рамки (ЛВ.4) | `nodes_are_arranged_with_one_click`, `arrange_follows_the_flow`, `frame_moves_with_its_nodes` |
| Карточки узлов: обычный размер, только нужные входы a–d, данные экрана в поле | `every_node_card_has_a_sane_size`, `only_needed_letters_are_shown` |
| Карточки разложенного графа не перекрываются, провода идут слева направо; новый узел встаёт на свободное место | `nothing_overlaps_and_wires_go_right`, `nodes_are_arranged_with_one_click`, `loops_and_loners_are_placed`, `a_new_node_goes_below_the_taken_place` |
| Холст узлов: щелчок выделяет узел, рамка левой кнопкой, Delete убирает выделенные, крестик в шапке — узел (Роман 2026-12-09) | `nodes_are_picked_with_the_left_button_and_deleted` |
| Дерево скриптов: правый щелчок — новая вкладка, «Переименовать…» (ссылки в сценах правятся), «Удалить…» с подтверждением | `renaming_a_script_keeps_extension_and_fixes_the_scene` |
| Образцы узлами в «+»: «Ходит туда-сюда» (стена, обрыв), «Шипы по таймеру», «Видит героя и бежит» (путь по платформам), «Стреляет издали», «Летает туда-сюда»; узлы «Посчитать», «Одно из», «Забыть своё» | `walker_sample_is_made_from_the_menu`, `every_sample_becomes_luau_and_runs`, `spikes_show_and_hide_by_time`, `walker_turns_at_walls_and_edges`, `chaser_goes_to_the_hero_only_when_near`, `shooter_faces_the_hero_and_fires_on_reload`, `flyer_turns_at_its_range`, `clear_me_writes_nil` |
| Консоль под кодом: проблемы файла (щелчок — к узлу), ошибки из игры по одной, стенд | `console_names_the_node_and_shows_it`, `console_keeps_each_game_error_once` |
| Деталь «Выход на уровень»: уровень и точка списками, провод «перейти» (Пр.2) | `exit_to_another_level_is_set_with_the_mouse`, `fresh_pieces_parse_in_scene_file` |
| Ссылка на скрипт открывает «Поведения» | `script_links_open_in_logic` |
| «Управление»: действия игры в файл и обратно, имена и клавиши проверяются как в движке | `actions_round_trip_through_the_scene_file`, `names_and_keys_are_checked_like_the_engine` |
| «Логика» с 3D-уровнем: свои подсказки и двери | `ui_and_logic_workspaces_with_3d_level` |
| Провода видны поверх сцены, наведение подсвечивает | руками |

## «Мир»

Код «Мира» вынесен из `ui.rs` в `apps/editor/src/editor/ui/world/` (К.2д1): `level.rs` — уровень 2D (дерево, свойства, окно сцены), `shape.rs` — вид на 3D-уровень и модель (он же редактор моделей «Ассетов»). Следующий шаг — свой разъём «вид на сцену» с ручкой к движку (`engine.rs`), им будет пользоваться и «Логика».

| Умение | Тест |
|---|---|
| Окно любого размера, все вкладки раскладываются, края окна без рамки | `tiny_window_does_not_panic`, `every_workspace_lays_out`, `window_edges` |
| Выбор предмета виден и переживает перечитывание файла | `selection_shows_node_and_survives_reload` |
| Щелчок выбирает, ручка двигает; несколько выбранных, группа, выравнивание | `click_selects_and_handle_moves`, `several_selected_group_and_tools`, `align_and_spread`, `nested_follow_parent` |
| Клавиши правки, буфер обмена, дерево | `edit_hotkeys`, `clipboard_keys_and_hierarchy`, `scene_objects_copy_cut_and_paste` |
| Дерево сцены: поиск, раскрытие, пути | `search_keeps_parents`, `rows_follow_open_nodes`, `node_paths_point_to_nodes`, `example_has_hero_with_parts` |
| Карточки деталей у каждого предмета, шаблоны деталей | `parts_card_for_every_node`, `templates_are_valid_scene_text` |
| F5 — «Симуляция» и стоп; анимация стоит при правке; спрятанное не уходит в движок | `f5_plays_and_stops`, `scene_animation_stands_still_while_editing`, `hidden_nodes_leave_engine_text` |
| Кнопки «Сохранить файл» (то, что правят в видимой вкладке: скрипт, сцену, уровень, файлы вкладки) и «Сохранить проект» (всё несохранённое) в полосе окна | `save_file_and_project_buttons` |
| «Играть» — вся игра отдельным окном: «С начала (главное меню)» или «С этой сцены», есть и в «Интерфейсе»; рядом «Симуляция» и «Без героя»; флаги запуска игры | `play_game_offers_menu_or_open_scene`, `game_flags_for_menu_and_open_scene` |
| «Симуляция» дошла до выхода на другой уровень — надпись «Здесь переход на уровень X» над сценой | `simulation_shows_travel_note` |
| Камера окна: туда и обратно, фокус, шаги ручек | `view_round_trip`, `focus_centers_bounds_in_viewport`, `move_along_axis_snaps_only_that_axis`, `rotate_and_scale_snap` |
| Клавиши «Сюжета» не трогают сцену | `story_keys_do_not_touch_scene` |
| Уровень 3D: игра с полётом без правки, лампы выбираются, тянутся, удаляются | `level_3d_play_flies_and_does_not_edit`, `scene_lamps_are_picked_dragged_and_deleted`, `lamp_moves_along_the_floor_or_up`, `lamps_are_added_moved_recoloured_and_removed` |
| Уровень 3D: новые предметы с именами и материалом, материалы, модели из других папок | `new_objects_get_unique_names_and_a_material`, `materials_are_added_renamed_and_kept_while_used`, `models_from_other_folders_do_not_go_into_the_scene` |
| Модель: правой кнопкой с WASD — полёт, щелчок по подставке, меню части | `right_button_with_wasd_flies_the_camera_without_switching_handles`, `click_on_the_stand_selects_a_part_and_right_click_opens_its_menu` |
| Модель: части, их дерево, объединение, вырезание, повтор, растяжение | `tree_merges_move_and_paint`, `edits_keep_comments_and_parse`, `combine_adds_cuts_and_intersects`, `real_models_parse`, `tree_actions_duplicate_swap_wrap_unwrap`, `split_repeat_makes_separate_parts_in_the_same_places`, `stretch_scales_sizes_places_and_steps_along_axes` |
| Модель: глина и кисть | `part_turns_into_clay_and_brush_changes_it`, `forge_billet_is_clay_on_the_stand`, `brush_on_clay_dabs_and_click_beside_selects` |
| Параметры копии модели пишутся в `Use` | `copy_params_are_written_into_use` |
| Контуры и тела вращения: точки мышью, новые части читаются и тянутся | `contour_points_are_dragged_and_added_with_the_mouse`, `new_extrude_and_revolve_parts_read_and_stretch` |
| Формы физики видны контуром | `shapes_have_closed_outlines` |
| Точки крепления (Фб.4): «+ Точка», стрелки-оси, тянуть мышью, имя и поворот в карточке; деталь из «Ассетов» прилипает к ближайшей точке предмета уровня (`on`) | `sockets_are_added_dragged_and_catch_dropped_details`, `sockets_are_read_moved_added_renamed_and_removed_in_place`, `scene_sockets_follow_turned_houses_and_details_on_sockets` |
| Качество картинки, плашка «поменяли в другом месте» над сценой | `level_conflict_banner_offers_both_choices`, руками |

## Дальше

После «Мира» у каждой вкладки свой список здесь; новое умение — строка с тестом.
