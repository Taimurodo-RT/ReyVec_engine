# Чужие библиотеки копией в репозитории

Здесь лежат библиотеки, которые движок собирает из своей копии, а не скачивает с crates.io
(решение [0015](../docs/decisions/0015-physics-rapier-local.md)). Подключены в корневом
`Cargo.toml` через `[patch.crates-io]`. В проверки `cargo fmt` и `cargo clippy` они не входят:
это не наш код, его стиль мы не правим.

| Папка | Что это | Версия | Откуда | Лицензия |
| --- | --- | --- | --- | --- |
| `rapier2d` | физика твёрдых и мягких тел | 0.36.1 | crates.io, выпуск 2026-10-10 | Apache-2.0 |
| `parry2d` | геометрия и столкновения для Rapier | 0.31.1 | crates.io, выпуск 2026-09-18 | Apache-2.0 |
| `rapier3d` | физика твёрдых тел в 3D (9.15) | 0.36.1 | crates.io, тот же выпуск, что `rapier2d` | Apache-2.0 |
| `parry3d` | геометрия и столкновения для Rapier 3D | 0.31.1 | crates.io, тот же выпуск, что `parry2d` | Apache-2.0 |

Файлы взяты из опубликованных пакетов без изменений; добавлены только `LICENSE` (текст
Apache-2.0) и удалены `Cargo.lock` пакетов.

## Как обновить

1. Скачать новый пакет: `https://crates.io/api/v1/crates/rapier2d/<версия>/download` (это
   архив `.tar.gz`), так же `rapier3d`, `parry2d` и `parry3d` той версии, которую требует новый Rapier.
2. Заменить папку целиком, вернуть `LICENSE`, удалить `Cargo.lock`.
3. Если правили что-то своё — перенести правку (список правок ниже) и записать сюда версию.
4. `cargo test --workspace`, полигон физики в песочнице, замеры.

## Наши правки

Пока нет.

## Данные чужих проектов внутри наших крейтов

Не библиотеки, а данные, вшитые в наш код: `cargo deny` их лицензий не видит, поэтому они
записаны здесь, а текст лицензии лежит рядом с данными.

| Где | Что это | Версия | Откуда | Лицензия |
| --- | --- | --- | --- | --- |
| `crates/reyvec-icons/lucide` | значки Lucide (И.14в): `icons.txt`, `tags.txt` | 1.88.0 | npm `lucide-static` | ISC (часть значков из Feather — MIT), `lucide/LICENSE` |
| `engine-content/icons/phosphor` | значки Phosphor (И.14в2б), 6 весов и `tags.txt`, на полке движка | 2.1.1 | npm `@phosphor-icons/core` | MIT, `engine-content/icons/phosphor/LICENSE` |
| `engine-content/fonts` | шрифты окон: Inter (обычный и полужирный), JetBrains Mono, Noto Sans Symbols 2, Noto Emoji; таблица и откуда — в `engine-content/README.md` | Inter 4.0, JetBrains Mono 2.304, Symbols 2 2.008, Emoji 3.006 | github.com/rsms/inter, Debian, Google Fonts | SIL OFL 1.1 (JetBrains Mono этой сборки — Apache-2.0), тексты `OFL-*.txt` рядом |
| `ui/fonts/NotoSansJP-ui.ttf` | урезанный Noto Sans JP для японского в игре | — | Google Fonts | SIL OFL 1.1, `ui/fonts/OFL-NotoSansJP.txt` |
