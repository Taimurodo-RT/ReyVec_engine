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
| `fonts/JetBrainsMono-Regular.ttf` | Шрифт с буквами одной ширины (код, числа). Вшит в панель отладки. |
| `fonts/NotoSansJP-ui.ttf` | Японские знаки, урезанный набор: только знаки из `ui/lang/ja.ron`. Копия `ui/fonts/NotoSansJP-ui.ttf`; как пересобрать — `ui/fonts/get-fonts.md`. |
| `scenes/empty.rscene` | Пустая сцена 2D: свет, пол и герой. С неё начинают новую сцену. |
| `ui/screen.rui` | Заготовка экрана интерфейса: один слой с надписью. |

## Лицензии шрифтов

| Файл | Шрифт | Лицензия |
| --- | --- | --- |
| `Inter-Regular.otf` | [Inter](https://github.com/rsms/inter) 4.0, © The Inter Project Authors | SIL OFL 1.1, текст в `fonts/OFL-Inter.txt` |
| `JetBrainsMono-Regular.ttf` | [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) 2.304, © JetBrains s.r.o. | Apache-2.0 (так помечена эта сборка в Debian; новые выпуски выходят под SIL OFL 1.1) |
| `NotoSansJP-ui.ttf` | Noto Sans JP, © The Noto Project Authors | SIL OFL 1.1, текст в `fonts/OFL-NotoSansJP.txt` |

Шрифты egui по умолчанию не используются: среди них Ubuntu-Light с лицензией Ubuntu Font Licence, которой нет в `deny.toml`.
