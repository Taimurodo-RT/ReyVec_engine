# Шрифты панели отладки, редактора и текста сцены

Встроены в программу (`include_bytes!` в `crates/reyvec-app/src/panel/fonts.rs`; Inter ещё и в `crates/reyvec-text/src/lib.rs`: шрифт текста на векторном слое по умолчанию).

| Файл | Шрифт | Зачем | Лицензия |
| --- | --- | --- | --- |
| `Inter-Regular.otf` | [Inter](https://github.com/rsms/inter) 4.0, © The Inter Project Authors | текст интерфейса | SIL OFL 1.1, текст в `OFL-Inter.txt` |
| `Inter-SemiBold.otf` | Inter 4.0 SemiBold, оттуда же | заголовки редактора | SIL OFL 1.1, `OFL-Inter.txt` |
| `JetBrainsMono-Regular.ttf` | [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) 2.304, © JetBrains s.r.o. | код и числа | Apache-2.0 (так помечена эта сборка в Debian; новые выпуски выходят под SIL OFL 1.1) |
| `NotoSansSymbols2-Regular.ttf` | [Noto Sans Symbols 2](https://fonts.google.com/noto/specimen/Noto+Sans+Symbols+2) 2.008, © Google LLC | запасной: знаки ✎ ☐ ✦ ⠿ и подобные, которых нет в Inter | SIL OFL 1.1, `OFL-NotoSansSymbols2.txt` |
| `NotoEmoji-Regular.ttf` | [Noto Emoji](https://fonts.google.com/noto/specimen/Noto+Emoji) 3.006 (одноцветный, начертание 400), © Google LLC | запасной: смайлики | SIL OFL 1.1, `OFL-NotoEmoji.txt` |

Китайский, японский и корейский не встроены (по 10–20 МБ): редактор и панель берут их из системы, если есть (Windows: Yu Gothic, MS Gothic, Microsoft YaHei, Malgun Gothic; Linux: Noto Sans CJK). Игра берёт запасные шрифты из `ui/fonts` (см. `ui/fonts/get-fonts.md`).

Шрифты egui по умолчанию не используются: среди них Ubuntu-Light с лицензией Ubuntu Font Licence, которой нет в `deny.toml`.
