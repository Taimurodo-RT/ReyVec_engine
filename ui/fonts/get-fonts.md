# Запасные шрифты интерфейса

Сюда кладутся шрифты для букв, которых нет во встроенном (кириллица и латиница). Игра
читает все `*.ttf` и `*.otf` этой папки по имени файла по порядку и берёт из них только
недостающие знаки (шаг И.10б в `docs/game-ui.md`).

## NotoSansJP-ui.ttf

Урезанный Noto Sans JP (лицензия OFL, текст — `OFL-NotoSansJP.txt`): в нём только знаки
из `ui/lang/ja.ron`, поэтому он весит 66 КБ вместо 5 МБ. Добавили в `ja.ron` новые
японские знаки — пересоберите шрифт:

1. Соберите все знаки файла в одну строку и закодируйте её для адреса (URL-encode).
2. Откройте `https://fonts.googleapis.com/css2?family=Noto+Sans+JP&text=<строка>` с
   простым User-Agent (например `Mozilla/4.0`, тогда отдаётся ссылка на `.ttf`).
3. Скачайте файл по ссылке `fonts.gstatic.com/...` из ответа и положите сюда под тем же
   именем.

Можно и проще: положить сюда полный Noto Sans JP — тогда пересобирать не нужно.

Пример для Linux (из корня репозитория):

```sh
T=$(python3 -c "import re,urllib.parse;s=open('ui/lang/ja.ron',encoding='utf-8').read();print(urllib.parse.quote(''.join(sorted(set(c for c in s if ord(c)>=0x3000)))))")
U=$(curl -s -A 'Mozilla/4.0' "https://fonts.googleapis.com/css2?family=Noto+Sans+JP&text=$T" | grep -o 'https://[^)]*')
curl -s -o ui/fonts/NotoSansJP-ui.ttf "$U"
```
