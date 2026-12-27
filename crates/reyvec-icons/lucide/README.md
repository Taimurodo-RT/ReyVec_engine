# Lucide в ReyVec

Значки [Lucide](https://lucide.dev), версия в `src/lib.rs` (`LUCIDE_VERSION`). Лицензия — `LICENSE` (ISC; значки из Feather — MIT).

Как обновить: скачать пакет `lucide-static` с npm, взять из него `icon-nodes.json`, `tags.json` и `LICENSE`, пересобрать файлы:

- `icons.txt` — строка на значок: `имя|<элементы SVG>` (атрибуты из `icon-nodes.json` без `key`);
- `tags.txt` — `имя|слово,слово`;
- `categories.txt` — `имя|категория,категория` из файлов `icons/<имя>.json` репозитория Lucide (поле `categories`; `$extends:<имя>` — взять категории того значка). Новая категория Lucide — строкой в `CATEGORY_LIST` (`src/lib.rs`), иначе тест упадёт.

Потом поменять `LUCIDE_VERSION`, скопировать `LICENSE` в `engine-content/icons/lucide/LICENSE` (едет с игрой) и прогнать `cargo test -p reyvec-icons`.

Русский поиск (общий с Phosphor) — `../ru.txt`: строка `русское,русское|english,english`; английские слова ищутся среди имён и слов значков. Тест `russian_words_find_icons` падает, если строка ничего не находит (например, значок переименовали).
