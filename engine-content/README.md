# Полка движка

Здесь лежит то, что движок даёт любой игре: шрифты, пустая сцена, заготовка экрана. Игра называет эти файлы путём с приставкой `engine:/`, например `engine:/fonts/Inter-Regular.otf`, и не копирует их к себе.

Где движок ищет эту папку (`reyvec_files::engine_root`), по порядку:

1. папка из переменной окружения `REYVEC_ENGINE_CONTENT`;
2. папка `engine-content` рядом с программой (`update.bat` кладёт её в `dist`);
3. эта папка в корне репозитория.

Файлы полки — часть движка: правка здесь меняет все игры сразу. Своё игра хранит у себя.

## Что лежит

| Путь | Что это |
| --- | --- |
| `fonts/Inter-Regular.otf` | Основной шрифт (латиница, кириллица). Он же вшит в программу: панель отладки и текст сцены по умолчанию. |
| `fonts/Inter-SemiBold.otf` | Полужирный Inter: заголовки редактора. Вшит в окна egui. |
| `fonts/JetBrainsMono-Regular.ttf` | Шрифт с буквами одной ширины (код, числа). Вшит в панель отладки. |
| `fonts/NotoSansSymbols2-Regular.ttf`, `fonts/NotoEmoji-Regular.ttf` | Запасные шрифты окон egui (панель, редактор): знаки вроде ✎ ☐ ✦ ⠿ и одноцветные смайлики, которых нет в Inter. Китайский, японский и корейский окна берут из системы (`crates/reyvec-app/src/panel/fonts.rs`). |
| `fonts/NotoSansJP-ui.ttf` | Японские знаки, урезанный набор: только знаки из `ui/lang/ja.ron`. Копия `ui/fonts/NotoSansJP-ui.ttf`; как пересобрать — `ui/fonts/get-fonts.md`. |
| `scenes/empty.rscene` | Пустая сцена 2D: свет, пол и герой. С неё начинают новую сцену. |
| `ui/screen.rui` | Заготовка экрана интерфейса: один слой с надписью. |
| `ui/story.rui` | Стандартный экран разговора (МС.2): реплика, варианты ответа, «История», «Пропуск», «Авто», журнал заданий (J) и реплики, которые герой слышит от персонажей рядом. Игра показывает его, пока своего `ui/story.rui` у неё нет. Вшит в программу. |
| `fx/*.slang` | Библиотека живых фонов для экранов (Эф.1): огонь, дым, портал, щит, молния, вода, небо, космос, северное сияние, дождь, градиент. В экране: `.background(shader("engine:/fx/ogon.slang", height: 1))`, настройки — из шапки файла. В песочнице — окно «Эффекты экрана» с ползунками. Код свой: с Shadertoy брались только идеи приёмов, код по умолчанию там под CC BY-NC-SA. |
| `icons/phosphor/` | Значки [Phosphor](https://phosphoricons.com) 2.1.1 для интерфейсов игры: `Icon("ph:sword")`. По файлу на вес (`thin`, `light`, `regular`, `bold`, `fill`, `duotone`), строка на значок — `имя|<элементы SVG 256×256>`; `tags.txt` — слова для поиска. Около 4 МБ, поэтому не вшиты в программу, а читаются отсюда при первом значке (`reyvec_icons::phosphor`). Лицензия MIT, `icons/phosphor/LICENSE`. Как обновить: пакет `@phosphor-icons/core` с npm, из `assets/<вес>/*.svg` убрать внешний `<svg>`, слова — `tags` из `dist/index.mjs`. |
| `icons/game-icons/` | Игровые значки [game-icons.net](https://game-icons.net), 4170 силуэтов 36 авторов: `Icon("gi:broadsword")`. `icons.txt` — `имя|<path d=…/>` на клетке 512×512, `authors.txt` — `имя|папка автора`, `people.txt` — `папка|имя|сайт|лицензия`, `CREDITS.txt` — титры. Лицензия **CC BY 3.0** (часть — CC0), `icons/game-icons/LICENSE.txt`: авторов нужно назвать, сборка игры кладёт их в `CREDITS.txt`. Как обновить — `crates/reyvec-icons/tools/game_icons.py`. |
| `icons/lucide/LICENSE` | Лицензия Lucide (ISC): сами значки вшиты в программу, текст лицензии едет с игрой. Копия `crates/reyvec-icons/lucide/LICENSE`. |
| `CREDITS.txt` | Авторы и лицензии того, что лежит на полке: начало `CREDITS.txt` готовой игры. |

## Лицензии шрифтов

| Файл | Шрифт | Лицензия |
| --- | --- | --- |
| `Inter-Regular.otf` | [Inter](https://github.com/rsms/inter) 4.0, © The Inter Project Authors | SIL OFL 1.1, текст в `fonts/OFL-Inter.txt` |
| `JetBrainsMono-Regular.ttf` | [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) 2.304, © JetBrains s.r.o. | Apache-2.0 (так помечена эта сборка в Debian; новые выпуски выходят под SIL OFL 1.1) |
| `NotoSansJP-ui.ttf` | Noto Sans JP, © The Noto Project Authors | SIL OFL 1.1, текст в `fonts/OFL-NotoSansJP.txt` |
| `Inter-SemiBold.otf` | Inter 4.0 SemiBold, © The Inter Project Authors | SIL OFL 1.1, `fonts/OFL-Inter.txt` |
| `NotoSansSymbols2-Regular.ttf` | [Noto Sans Symbols 2](https://fonts.google.com/noto/specimen/Noto+Sans+Symbols+2) 2.008, © Google LLC | SIL OFL 1.1, `fonts/OFL-NotoSansSymbols2.txt` |
| `NotoEmoji-Regular.ttf` | [Noto Emoji](https://fonts.google.com/noto/specimen/Noto+Emoji) 3.006, одноцветный, начертание 400, © Google LLC | SIL OFL 1.1, `fonts/OFL-NotoEmoji.txt` |

Шрифты egui по умолчанию не используются: среди них Ubuntu-Light с лицензией Ubuntu Font Licence, которой нет в `deny.toml`.
