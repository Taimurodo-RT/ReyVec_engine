# Lucide в ReyVec

Значки [Lucide](https://lucide.dev), версия в `src/lib.rs` (`LUCIDE_VERSION`). Лицензия — `LICENSE` (ISC; значки из Feather — MIT).

Как обновить: скачать пакет `lucide-static` с npm, взять из него `icon-nodes.json`, `tags.json` и `LICENSE`, пересобрать два файла:

- `icons.txt` — строка на значок: `имя|<элементы SVG>` (атрибуты из `icon-nodes.json` без `key`);
- `tags.txt` — `имя|слово,слово`.

Потом поменять `LUCIDE_VERSION` и прогнать `cargo test -p reyvec-icons`.
