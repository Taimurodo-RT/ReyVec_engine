//! Файлы проекта для проводника «Ассетов» (Э.1): создать, переименовать, переместить,
//! скопировать и удалить — с отменой (Ctrl+Z) и починкой ссылок.
//!
//! Удалённое не пропадает: оно уезжает в скрытую папку `.trash` проекта, откуда его
//! возвращает отмена. Сцены и модели ссылаются на файлы путями в кавычках («scripts/coin.luau»,
//! «завод/конвейер», «../assets/svg/illustration.svg»). Когда файл или папку переименовали
//! или перенесли, такие пути во всех `.ron` проекта переписываются, чтобы сцены не
//! сломались; отмена возвращает и их.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// Папки проекта, которые видит проводник. `data` — таблицы данных игры (Д.1): их файл
/// открывается во вкладке «Данные».
pub(crate) const ROOTS: [&str; 3] = ["scenes", "assets", "data"];
/// Скрытая папка, куда уезжает удалённое.
const TRASH: &str = ".trash";
/// Записка в ячейке корзины: откуда удалили (путь от проекта, через «/»).
const FROM: &str = ".откуда";
/// Окончание файла модели формы: «имя.shape.ron» — одно имя, а не «имя.shape» + «.ron».
const DOUBLE_EXT: [&str; 1] = [super::ext::OLD_MODEL];
/// Ссылка на модель пишется без окончания: `Use(model: "завод/конвейер")`.
const MODEL_EXT: &str = super::ext::MODEL;
/// Рецепт (Фб.1): ссылка `Use(model: "фабрика/забор")` ведёт и на `фабрика/забор.rrecipe`.
const RECIPE_EXT: &str = reyvec_sdf::recipe::EXTENSION;

/// Что сделано с файлами: по этому делается отмена.
#[derive(Debug)]
pub(crate) enum Done {
    /// Перенесены или переименованы (откуда, куда) и переписаны ссылки.
    Moved {
        moves: Vec<(PathBuf, PathBuf)>,
        refs: Vec<RefEdit>,
    },
    /// Созданы (новая папка, новый ассет, вставка копий).
    Created(Vec<PathBuf>),
    /// Удалены: (где были, где лежат в корзине).
    Trashed(Vec<(PathBuf, PathBuf)>),
    /// Файл «Движка» заменён копией в проекте или копия — снова файлом «Движка» (Дв.5):
    /// созданные копии, унесённые в корзину (где были, где лежат) и переписанные ссылки.
    Swapped {
        /// Что сделано, для меню «Отменить»: «копия из «Движка»», «сведение одинаковых».
        what: &'static str,
        made: Vec<PathBuf>,
        gone: Vec<(PathBuf, PathBuf)>,
        refs: Vec<RefEdit>,
    },
}

/// Файл, в котором переписали ссылки: текст до и после.
#[derive(Debug)]
pub(crate) struct RefEdit {
    pub file: PathBuf,
    pub before: String,
    pub after: String,
}

/// Имя файла на «основу» и окончание: «стеллаж.rshape» → («стеллаж», «.shape.ron»).
pub(crate) fn split_name(name: &str) -> (&str, &str) {
    let lower = name.to_lowercase();
    for ext in DOUBLE_EXT {
        if lower.ends_with(ext) && name.len() > ext.len() {
            return name.split_at(name.len() - ext.len());
        }
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// Свободное имя в папке: «Новая папка», «Новая папка 2»… Окончание сохраняется.
pub(crate) fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = split_name(name);
    let mut p = dir.join(name);
    let mut k = 2;
    while p.exists() {
        p = dir.join(format!("{stem} {k}{ext}"));
        k += 1;
    }
    p
}

/// Можно ли так назвать файл в Windows. Ошибка — что не так, словами.
pub(crate) fn check_name(name: &str) -> Result<(), String> {
    let name_t = name.trim();
    if name_t.is_empty() {
        return Err("Имя не может быть пустым".into());
    }
    if let Some(c) = name
        .chars()
        .find(|c| r#"\/:*?"<>|"#.contains(*c) || c.is_control())
    {
        return Err(format!("В имени нельзя знак «{c}»"));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("Имя не может кончаться точкой или пробелом".into());
    }
    if name.starts_with('.') {
        return Err("Имя с точки в начале — скрытый файл, проводник его не покажет".into());
    }
    let (stem, _) = split_name(name);
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    let upper = stem.to_uppercase();
    let numbered = (upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.len() == 4
        && upper.as_bytes()[3].is_ascii_digit();
    if reserved.contains(&upper.as_str()) || numbered {
        return Err(format!("Имя «{stem}» Windows держит для себя"));
    }
    Ok(())
}

/// Путь без «.» и «..» (на диск не смотрит).
pub(crate) fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Ключ для сравнения путей: в Windows регистр букв не важен.
fn key(p: &Path) -> String {
    let s = normalize(p).to_string_lossy().replace('\\', "/");
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

/// `p` лежит внутри папки `dir` (не сама папка).
pub(crate) fn inside(p: &Path, dir: &Path) -> bool {
    let (p, d) = (key(p), key(dir));
    p.len() > d.len() && p.starts_with(&d) && p.as_bytes()[d.len()] == b'/'
}

/// Путь `to` относительно папки `from`, через «/»: «../assets/svg/x.svg».
fn relative(to: &Path, from: &Path) -> String {
    let (to, from) = (normalize(to), normalize(from));
    let to: Vec<_> = to.components().collect();
    let from: Vec<_> = from.components().collect();
    let common = to
        .iter()
        .zip(&from)
        .take_while(|(a, b)| same(Path::new(a.as_os_str()), Path::new(b.as_os_str())))
        .count();
    let mut parts: Vec<String> = vec!["..".into(); from.len() - common];
    parts.extend(
        to[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

/// Новое место пути после переносов: сам перенесённый файл или что-то внутри перенесённой
/// папки. `None` — путь переносы не задели.
fn moved_to(p: &Path, moves: &[(PathBuf, PathBuf)]) -> Option<PathBuf> {
    for (from, to) in moves {
        if same(p, from) {
            return Some(to.clone());
        }
        if inside(p, from) {
            let rest = normalize(p);
            let rest = rest.strip_prefix(normalize(from)).ok()?;
            return Some(to.join(rest));
        }
    }
    None
}

/// Все текстовые файлы проекта, где бывают ссылки: `.ron` в `scenes` и `assets`.
fn text_files(project: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let path = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                if depth < 10 {
                    walk(&path, out, depth + 1);
                }
            } else if super::ext::is_game_text(&path) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    for r in ROOTS {
        walk(&project.join(r), &mut out, 0);
    }
    out.sort();
    out
}

/// Откуда считаются пути в файле: его папка и папки выше (до проекта), и у каждой — её
/// `models` (модели сцен 3D: `Use(model: "завод/конвейер")`, глина `"кузница/x.clay"`).
/// Порядок: ближние раньше. Номер — сколько папок вверх, и с `models` ли.
fn bases(file: &Path, project: &Path) -> Vec<((usize, bool), PathBuf)> {
    let mut out = Vec::new();
    let mut dir = file.parent();
    let mut up = 0;
    while let Some(d) = dir {
        out.push(((up, false), d.to_path_buf()));
        out.push(((up, true), d.join("models")));
        if same(d, project) || !inside(d, project) {
            break;
        }
        dir = d.parent();
        up += 1;
    }
    out
}

/// Та же «база», но у файла на новом месте.
fn base_at(file: &Path, (up, models): (usize, bool)) -> Option<PathBuf> {
    let mut d = file.parent()?;
    for _ in 0..up {
        d = d.parent()?;
    }
    Some(if models {
        d.join("models")
    } else {
        d.to_path_buf()
    })
}

/// Строка в кавычках похожа на путь: есть «/» или окончание файла.
fn looks_like_path(s: &str) -> bool {
    if s.is_empty() || s.len() > 400 || s.contains('\n') || s.starts_with('#') {
        return false;
    }
    let last = s.rsplit('/').next().unwrap_or(s);
    s.contains('/') || last.rfind('.').is_some_and(|i| i > 0 && i + 1 < last.len())
}

/// Строки в кавычках текста: (начало, конец) — байты между кавычками.
fn quoted(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            // Комментарий до конца строки: в нём пути не правим.
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && b[j] != b'"' && b[j] != b'\n' {
                    if b[j] == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                if j < b.len() && b[j] == b'"' {
                    out.push((start, j));
                }
                i = j;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Папка базовых файлов движка (полка «Движок», Дв.3/Дв.4), если она есть: та же, что
/// находит движок (`reyvec_files::engine_root`). В тестах её можно подменить
/// ([`set_test_shelf`]).
pub(crate) fn shelf_root() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_SHELF.with(|t| t.borrow().clone()) {
        return Some(dir);
    }
    let root = reyvec_files::engine_root();
    root.is_dir().then(|| normalize(root))
}

#[cfg(test)]
thread_local! {
    static TEST_SHELF: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Подменить полку движка в этом потоке теста.
#[cfg(test)]
pub(crate) fn set_test_shelf(dir: Option<PathBuf>) {
    TEST_SHELF.with(|t| *t.borrow_mut() = dir.map(|d| normalize(&d)));
}

/// Путь `engine:/…` на полке движка (без проверки, есть ли файл).
pub(crate) fn engine_file(s: &str) -> Option<PathBuf> {
    let rest = s.strip_prefix(reyvec_files::ENGINE_PREFIX)?;
    Some(normalize(
        &shelf_root()?.join(rest.trim_start_matches(['/', '\\'])),
    ))
}

/// Файл лежит на полке движка.
pub(crate) fn in_shelf(p: &Path) -> bool {
    shelf_root().is_some_and(|s| same(p, &s) || inside(p, &s))
}

/// Номер «базы» для ссылок `engine:/…`: их не переписывают переносы в проекте.
const ENGINE_BASE: (usize, bool) = (usize::MAX, false);

/// Куда ведёт строка-путь из файла: (база, полный путь, с окончанием модели ли).
/// Берётся первая база, от которой путь существует на диске. `engine:/…` — от полки движка.
fn resolve(s: &str, bases: &[((usize, bool), PathBuf)]) -> Option<((usize, bool), PathBuf, bool)> {
    if reyvec_files::is_engine(s) {
        let full = engine_file(s)?;
        if full.exists() {
            return Some((ENGINE_BASE, full, false));
        }
        let model = engine_file(&format!("{s}{MODEL_EXT}"))?;
        return model.is_file().then_some((ENGINE_BASE, model, true));
    }
    for (id, base) in bases {
        let full = normalize(&base.join(s));
        if looks_like_path(s) && full.exists() {
            return Some((*id, full, false));
        }
        // Рецепт (Фб.1) ставится той же ссылкой `Use(model: …)`, что и модель.
        for ext in [MODEL_EXT, super::ext::OLD_MODEL, RECIPE_EXT] {
            let model = normalize(&base.join(format!("{s}{ext}")));
            if model.is_file() {
                return Some((*id, model, true));
            }
        }
    }
    None
}

/// Окончания файлов, на которые ссылаются сцены, модели и таблицы.
const LINKED: [&str; 28] = [
    "svg", "png", "jpg", "jpeg", "ron", "luau", "rui", "ruit", "ruis", "ogg", "wav", "mp3", "ttf",
    "otf", "clay", "rscene", "rlevel", "rspace", "rshape", "rpart", "ranim", "rtable", "rvars",
    "rchar", "rdlg", "rquest", "rplace", "rlang",
];

/// Строка в кавычках — точно путь к файлу: с известным окончанием (`x.svg`, `a/b.ron`)
/// или после `model:` (модели сцен 3D пишутся без окончания). Пути предметов внутри
/// сцены (`"./огни"`) и рисунки клеток — не файлы.
fn surely_path(s: &str, before: &str) -> bool {
    if !looks_like_path(s) || s.contains([' ', ':', '\\', '#', '{', '}']) {
        return false;
    }
    let last = s.rsplit('/').next().unwrap_or(s);
    let known = last.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty() && LINKED.contains(&ext.to_ascii_lowercase().as_str())
    });
    known || before.trim_end().ends_with("model:")
}

/// Ссылки на файлы, которых нет: в каком файле, строка (с 1) и сама ссылка. Смотрятся
/// строки в кавычках в `.ron` папок `scenes`, `assets`, `data`, похожие на путь.
pub(crate) fn broken_refs(project: &Path) -> Vec<(PathBuf, usize, String)> {
    let mut out = Vec::new();
    for file in text_files(project) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let bases = bases(&file, project);
        for (a, b) in quoted(&text) {
            let s = &text[a..b];
            // `engine:/шрифты/x.ttf` — путь на полке движка: проверяется его хвост.
            let shown = s.strip_prefix(reyvec_files::ENGINE_PREFIX).unwrap_or(s);
            if surely_path(shown, &text[..a - 1]) && resolve(s, &bases).is_none() {
                let line = text[..a].matches('\n').count() + 1;
                out.push((file.clone(), line, s.to_owned()));
            }
        }
    }
    out
}

/// Переписать пути в текстах проекта под переносы `moves` (до самого переноса: файлы
/// ещё на старых местах). Возвращает правки: какой файл (уже на НОВОМ месте) и тексты.
pub(crate) fn plan_refs(project: &Path, moves: &[(PathBuf, PathBuf)]) -> Vec<RefEdit> {
    let mut edits = Vec::new();
    for file in text_files(project) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let new_file = moved_to(&file, moves).unwrap_or_else(|| file.clone());
        let bases = bases(&file, project);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for (a, b) in quoted(&text) {
            let s = &text[a..b];
            if s.contains('\\') {
                continue;
            }
            let Some((id, target, model)) = resolve(s, &bases) else {
                continue;
            };
            // Ссылка на полку движка не зависит от места файла в проекте.
            if id == ENGINE_BASE {
                continue;
            }
            // Ссылка «на саму папку» без «/» — скорее имя материала, чем путь.
            if target.is_dir() && !s.contains('/') {
                continue;
            }
            let new_target = moved_to(&target, moves);
            if new_target.is_none() && same(&new_file, &file) {
                continue;
            }
            let new_target = new_target.unwrap_or(target);
            let Some(new_base) = base_at(&new_file, id) else {
                continue;
            };
            let mut rel = relative(&new_target, &new_base);
            if model
                && let Some(stripped) = rel
                    .strip_suffix(MODEL_EXT)
                    .or_else(|| rel.strip_suffix(super::ext::OLD_MODEL))
                    .or_else(|| rel.strip_suffix(RECIPE_EXT))
            {
                rel = stripped.to_owned();
            }
            if rel != s {
                out.push_str(&text[last..a]);
                out.push_str(&rel);
                last = b;
            }
        }
        if last > 0 {
            out.push_str(&text[last..]);
            edits.push(RefEdit {
                file: new_file,
                before: text,
                after: out,
            });
        }
    }
    edits
}

/// Кто ссылается на файл или папку: (файл, сколько раз).
pub(crate) fn used_in(project: &Path, target: &Path) -> Vec<(PathBuf, usize)> {
    let mut out = Vec::new();
    for file in text_files(project) {
        if same(&file, target) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let bases = bases(&file, project);
        let n = quoted(&text)
            .into_iter()
            .filter(|&(a, b)| {
                let s = &text[a..b];
                resolve(s, &bases).is_some_and(|(_, t, _)| {
                    same(&t, target) || (inside(&t, target) && s.contains('/'))
                })
            })
            .count();
        if n > 0 {
            out.push((file, n));
        }
    }
    out
}

/// Кто ссылается на файлы с окончанием `ext` (без точки): для каждого такого файла —
/// файлы проекта, где он упомянут. Один проход по проекту; на диске проверяются только
/// строки, которые сами кончаются на `.ext` (быстро и на больших сценах).
pub(crate) fn users_by_ext(project: &Path, ext: &str) -> BTreeMap<String, Vec<PathBuf>> {
    let dot = format!(".{}", ext.to_ascii_lowercase());
    let mut out: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for file in text_files(project) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let mut bases_once = None;
        for (a, b) in quoted(&text) {
            let s = &text[a..b];
            if !s.to_ascii_lowercase().ends_with(&dot) {
                continue;
            }
            let bases = bases_once.get_or_insert_with(|| bases(&file, project));
            if let Some((_, t, _)) = resolve(s, bases) {
                let list = out.entry(key(&t)).or_default();
                if !list.contains(&file) {
                    list.push(file.clone());
                }
            }
        }
    }
    out
}

/// Ссылки на файлы проекта в тексте `text` файла `file`: (строка с 1, куда ведёт). Те же
/// правила, что у [`used_in`]: строка в кавычках, путь от папки файла или выше (у моделей
/// — от `models`), файл есть на диске. Для указателя ссылок (К.4б, `refs.rs`).
pub(crate) fn refs_in(project: &Path, file: &Path, text: &str) -> Vec<(usize, PathBuf)> {
    let mut out = Vec::new();
    let mut bases_once = None;
    let mut line = 1;
    let mut counted = 0;
    for (a, b) in quoted(text) {
        let s = &text[a..b];
        if s.is_empty() || s.len() > 400 || s.contains(['\n', '\\']) {
            continue;
        }
        let bases = bases_once.get_or_insert_with(|| bases(file, project));
        if let Some((_, t, _)) = resolve(s, bases) {
            // Ссылка «на саму папку» без «/» — скорее имя материала, чем путь.
            if t.is_dir() && !s.contains('/') {
                continue;
            }
            line += text[counted..a].matches('\n').count();
            counted = a;
            out.push((line, t));
        }
    }
    out
}

/// Ключ пути для [`users_by_ext`]: одинаковый для разных написаний одного файла.
pub(crate) fn path_key(p: &Path) -> String {
    key(p)
}

/// Ссылки на переносимое, которые перенос сам не перепишет: в скриптах (`.luau`), экранах
/// (`.rui`) и текстах вне `scenes`, `assets`, `data` (К.4в). Движок ищет пути в них
/// по-своему, поэтому редактор их не трогает, а называет: (файл, строка первой ссылки).
pub(crate) fn unfixed_refs(project: &Path, moves: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, usize)> {
    let fixed: std::collections::HashSet<String> =
        text_files(project).iter().map(|p| key(p)).collect();
    let mut out = Vec::new();
    for file in super::refs::texts(project) {
        if fixed.contains(&key(&file))
            || moves
                .iter()
                .any(|(f, _)| same(f, &file) || inside(&file, f))
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let hit = refs_in(project, &file, &text).into_iter().find(|(_, t)| {
            moves
                .iter()
                .any(|(from, _)| same(t, from) || inside(t, from))
        });
        if let Some((line, _)) = hit {
            out.push((file, line));
        }
    }
    out
}

/// Перенести или переименовать файлы и папки, переписав ссылки на них.
pub(crate) fn move_all(project: &Path, moves: Vec<(PathBuf, PathBuf)>) -> Result<Done, String> {
    let moves = with_notes(moves);
    for (from, to) in &moves {
        if same(from, to) {
            return Err("Файл уже здесь".into());
        }
        if inside(to, from) {
            return Err(format!(
                "Папку «{}» нельзя положить в саму себя",
                file_name(from)
            ));
        }
        // В Windows «a» и «A» — одно имя: переименовать в другой регистр можно.
        if to.exists() && key(from) != key(to) {
            return Err(format!("Здесь уже есть «{}»", file_name(to)));
        }
    }
    let refs = plan_refs(project, &moves);
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in &moves {
        if let Err(e) = rename(from, to) {
            // Вернуть уже сделанное, чтобы не остаться на полпути.
            for (f, t) in done.iter().rev() {
                let _ = rename(t, f);
            }
            return Err(format!("Не перенести «{}»: {e}", file_name(from)));
        }
        done.push((from.clone(), to.clone()));
    }
    for e in &refs {
        if let Err(err) = crate::editor::disk::write(&e.file, &e.after) {
            tracing::warn!("Ссылки в «{}» не переписаны: {err}", e.file.display());
        }
    }
    super::labels::follow(project, &done);
    Ok(Done::Moved { moves: done, refs })
}

/// Записки настроек импорта (`box.png.rset`, А.14) едут вслед за своими файлами.
fn with_notes(mut moves: Vec<(PathBuf, PathBuf)>) -> Vec<(PathBuf, PathBuf)> {
    let extra: Vec<(PathBuf, PathBuf)> = moves
        .iter()
        .filter(|(from, _)| from.is_file())
        .map(|(from, to)| {
            (
                reyvec_files::import::note_path(from),
                reyvec_files::import::note_path(to),
            )
        })
        .filter(|(n, _)| n.is_file() && !moves.iter().any(|(f, _)| f == n))
        .collect();
    moves.extend(extra);
    moves
}

/// Записки настроек импорта у файлов `items`, которых в `items` ещё нет.
fn notes_of(items: &[PathBuf]) -> Vec<PathBuf> {
    items
        .iter()
        .filter(|p| p.is_file())
        .map(|p| reyvec_files::import::note_path(p))
        .filter(|n| n.is_file() && !items.contains(n))
        .collect()
}

/// Переименование, которое понимает смену одного регистра в Windows (через временное имя).
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    if key(from) == key(to) && from != to {
        let tmp = from.with_file_name(format!(".{}.rename", file_name(from)));
        std::fs::rename(from, &tmp)?;
        return std::fs::rename(&tmp, to);
    }
    std::fs::rename(from, to)
}

/// Скопировать файлы и папки в папку `dir`; имя занято — «имя - копия».
pub(crate) fn copy_into(project: &Path, dir: &Path, items: &[PathBuf]) -> Result<Done, String> {
    let mut made = Vec::new();
    let mut pairs = Vec::new();
    for item in items {
        if same(item, dir) || inside(dir, item) {
            return Err(format!(
                "Папку «{}» нельзя скопировать в саму себя",
                file_name(item)
            ));
        }
        let name = file_name(item);
        let mut to = dir.join(&name);
        if to.exists() {
            let (stem, ext) = split_name(&name);
            to = free_name(dir, &format!("{stem} - копия{ext}"));
        }
        copy_all(item, &to).map_err(|e| format!("Не скопировать «{name}»: {e}"))?;
        // Записка настроек импорта (А.14) — тоже копией.
        let note = reyvec_files::import::note_path(item);
        if item.is_file() && note.is_file() {
            let note_to = reyvec_files::import::note_path(&to);
            if std::fs::copy(&note, &note_to).is_ok() {
                made.push(note_to);
            }
        }
        pairs.push((item.clone(), to.clone()));
        made.push(to);
    }
    super::labels::copied(project, &pairs);
    Ok(Done::Created(made))
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

/// Новая папка или новый файл с текстом `text` (`None` — папка).
pub(crate) fn create(
    dir: &Path,
    name: &str,
    text: Option<&str>,
) -> Result<(Done, PathBuf), String> {
    let path = free_name(dir, name);
    let made = match text {
        None => std::fs::create_dir(&path),
        Some(t) => crate::editor::disk::write(&path, t),
    };
    made.map_err(|e| format!("Не создать «{}»: {e}", file_name(&path)))?;
    Ok((Done::Created(vec![path.clone()]), path))
}

/// Удалить: унести в скрытую корзину проекта (`.trash/<номер>/имя`).
pub(crate) fn trash(project: &Path, items: &[PathBuf]) -> Result<Done, String> {
    let mut items = items.to_vec();
    items.extend(notes_of(&items));
    let items = &items;
    let bin = project.join(TRASH);
    let mut gone = Vec::new();
    for item in items {
        let mut k = 1;
        let mut slot = bin.join(k.to_string());
        while slot.exists() {
            k += 1;
            slot = bin.join(k.to_string());
        }
        let to = slot.join(file_name(item));
        let moved = std::fs::create_dir_all(&slot).and_then(|()| std::fs::rename(item, &to));
        if let Err(e) = moved {
            for (f, t) in gone.iter().rev() {
                let _ = std::fs::rename(t, f);
            }
            return Err(format!("Не удалить «{}»: {e}", file_name(item)));
        }
        if let Ok(rel) = item.strip_prefix(project) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            let _ = crate::editor::disk::write_light(slot.join(FROM), rel);
        }
        gone.push((item.clone(), to));
    }
    super::labels::follow(project, &gone);
    Ok(Done::Trashed(gone))
}

/// Удалённое в корзине: где лежит сейчас, откуда удалили и когда.
#[derive(Clone, Debug)]
pub(crate) struct Binned {
    /// Ячейка корзины (`.trash/<номер>`).
    pub slot: PathBuf,
    /// Сам файл или папка в ячейке.
    pub item: PathBuf,
    /// Откуда удалили; `None` у удалённого до того, как корзина стала это помнить.
    pub from: Option<PathBuf>,
    pub when: Option<std::time::SystemTime>,
    pub folder: bool,
    pub size: u64,
}

/// Что лежит в корзине проекта, недавно удалённое первым.
pub(crate) fn trash_list(project: &Path) -> Vec<Binned> {
    let Ok(slots) = std::fs::read_dir(project.join(TRASH)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for slot in slots.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let note = slot.join(FROM);
        let from = std::fs::read_to_string(&note)
            .ok()
            .map(|rel| project.join(rel.trim()));
        let Ok(inner) = std::fs::read_dir(&slot) else {
            continue;
        };
        for item in inner.flatten().map(|e| e.path()) {
            if file_name(&item) == FROM {
                continue;
            }
            let meta = std::fs::metadata(&item).ok();
            let when = std::fs::metadata(&note)
                .or_else(|_| std::fs::metadata(&slot))
                .and_then(|m| m.modified())
                .ok();
            out.push(Binned {
                folder: item.is_dir(),
                size: size_of(&item),
                slot: slot.clone(),
                from: from.clone().filter(|_| meta.is_some()),
                item,
                when,
            });
        }
    }
    out.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.item.cmp(&b.item)));
    out
}

/// Размер файла или всего в папке.
fn size_of(p: &Path) -> u64 {
    if p.is_dir() {
        std::fs::read_dir(p)
            .map(|d| d.flatten().map(|e| size_of(&e.path())).sum())
            .unwrap_or(0)
    } else {
        std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
    }
}

/// Куда вернуть: на старое место; если имя там занято — рядом с номером; если старое
/// место забыто — в `assets`.
fn restore_target(project: &Path, b: &Binned) -> PathBuf {
    let name = file_name(&b.item);
    let want = b
        .from
        .clone()
        .unwrap_or_else(|| project.join(ROOTS[1]).join(&name));
    let dir = want
        .parent()
        .map_or_else(|| project.to_path_buf(), Path::to_path_buf);
    if want.exists() {
        free_name(&dir, &name)
    } else {
        want
    }
}

/// Вернуть из корзины выбранное (отмена унесёт его обратно в корзину).
pub(crate) fn restore_binned(project: &Path, items: &[Binned]) -> Result<Done, String> {
    let mut back = Vec::new();
    for b in items {
        let to = restore_target(project, b);
        let moved = to
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(&b.item, &to));
        if let Err(e) = moved {
            if back.is_empty() {
                return Err(format!("Не вернуть «{}»: {e}", file_name(&b.item)));
            }
            break;
        }
        super::labels::follow(project, &[(b.item.clone(), to.clone())]);
        drop_slot(&b.slot);
        back.push(to);
    }
    Ok(Done::Created(back))
}

/// Пустую ячейку корзины убрать вместе с запиской.
fn drop_slot(slot: &Path) {
    let only_note = std::fs::read_dir(slot)
        .map(|d| d.flatten().all(|e| file_name(&e.path()) == FROM))
        .unwrap_or(false);
    if only_note {
        let _ = std::fs::remove_file(slot.join(FROM));
        let _ = std::fs::remove_dir(slot);
    }
}

/// Стереть насовсем (без отмены). Возвращает, сколько стёрто.
pub(crate) fn erase(items: &[Binned]) -> Result<usize, String> {
    let mut n = 0;
    for b in items {
        let gone = if b.item.is_dir() {
            std::fs::remove_dir_all(&b.item)
        } else {
            std::fs::remove_file(&b.item)
        };
        gone.map_err(|e| format!("Не стереть «{}»: {e}", file_name(&b.item)))?;
        // Ячейка лежит в `<проект>/.trash/<номер>`.
        if let Some(project) = b.slot.parent().and_then(Path::parent) {
            super::labels::erased(project, std::slice::from_ref(&b.item));
        }
        drop_slot(&b.slot);
        n += 1;
    }
    Ok(n)
}

/// Как повторить отменённое (Ctrl+Y).
#[derive(Debug)]
pub(crate) enum Redo {
    /// Перенести снова (ссылки пересчитываются заново).
    Move(Vec<(PathBuf, PathBuf)>),
    /// Достать из корзины созданное, которое отмена туда унесла.
    Restore(Vec<(PathBuf, PathBuf)>),
    /// Удалить снова.
    Trash(Vec<PathBuf>),
    /// Снова заменить (Дв.5): достать из корзины копии, унести вернувшееся, переписать ссылки.
    Swap {
        what: &'static str,
        restore: Vec<(PathBuf, PathBuf)>,
        trash: Vec<PathBuf>,
        refs: Vec<RefEdit>,
    },
}

/// Отменить сделанное. Возвращает, что вернули (пути, которые выбрать), и как повторить.
pub(crate) fn undo(project: &Path, done: Done) -> Result<(Vec<PathBuf>, Redo), String> {
    match done {
        Done::Moved { moves, refs } => {
            for (from, to) in moves.iter().rev() {
                if from.exists() && key(from) != key(to) {
                    return Err(format!(
                        "Не вернуть «{}»: на старом месте уже есть файл",
                        file_name(from)
                    ));
                }
            }
            for e in &refs {
                // Файл после переноса правили руками — его не трогаем.
                if std::fs::read_to_string(&e.file).is_ok_and(|t| t == e.after) {
                    let _ = crate::editor::disk::write(&e.file, &e.before);
                }
            }
            for (from, to) in moves.iter().rev() {
                rename(to, from).map_err(|e| format!("Не вернуть «{}»: {e}", file_name(to)))?;
                super::labels::follow(project, &[(to.clone(), from.clone())]);
            }
            let back = moves.iter().map(|(f, _)| f.clone()).collect();
            Ok((back, Redo::Move(moves)))
        }
        Done::Created(paths) => {
            // Созданное не стирается насовсем: вдруг в него уже что-то записали.
            let Done::Trashed(gone) = trash(project, &paths)? else {
                unreachable!("trash возвращает Trashed");
            };
            Ok((Vec::new(), Redo::Restore(gone)))
        }
        Done::Trashed(gone) => {
            let back = restore(project, &gone)?;
            Ok((back.clone(), Redo::Trash(back)))
        }
        Done::Swapped {
            what,
            made,
            gone,
            refs,
        } => {
            rewrite(&refs, false);
            let unmade = match trash(project, &made)? {
                Done::Trashed(g) => g,
                _ => unreachable!("trash возвращает Trashed"),
            };
            let back = restore(project, &gone)?;
            Ok((
                back.clone(),
                Redo::Swap {
                    what,
                    restore: unmade,
                    trash: back,
                    refs,
                },
            ))
        }
    }
}

/// Записать правки ссылок вперёд (`after`) или назад (`before`). Файл, который после
/// правки поменяли руками, не трогается.
fn rewrite(refs: &[RefEdit], forward: bool) {
    for e in refs {
        let (now, then) = if forward {
            (&e.before, &e.after)
        } else {
            (&e.after, &e.before)
        };
        if std::fs::read_to_string(&e.file).is_ok_and(|t| t == *now)
            && let Err(err) = crate::editor::disk::write(&e.file, then)
        {
            tracing::warn!("Ссылки в «{}» не переписаны: {err}", e.file.display());
        }
    }
}

/// Ссылки на файл «Движка» `base` переписать на его копию `copy` в проекте (`to_copy`) или
/// ссылки на копию — обратно на `engine:/…` (Дв.5). Тексты — все, где указатель ищет
/// ссылки (сцены, модели, таблицы, сюжет, экраны, скрипты).
pub(crate) fn plan_base_swap(
    project: &Path,
    base: &Path,
    copy: &Path,
    to_copy: bool,
) -> Vec<RefEdit> {
    let Some(shelf) = shelf_root() else {
        return Vec::new();
    };
    plan_retarget_with(project, |engine, target, dir| {
        if to_copy && engine && same(target, base) {
            Some(relative(copy, dir))
        } else if !to_copy && !engine && same(target, copy) {
            Some(format!(
                "{}{}",
                reyvec_files::ENGINE_PREFIX,
                relative(base, &shelf)
            ))
        } else {
            None
        }
    })
}

/// Общий проход по текстам проекта: для каждой ссылки `new(с полки ли, куда ведёт, папка
/// файла)` даёт новый путь или `None` (не трогать).
fn plan_retarget_with(
    project: &Path,
    new: impl Fn(bool, &Path, &Path) -> Option<String>,
) -> Vec<RefEdit> {
    let mut edits = Vec::new();
    for file in crate::editor::refs::texts(project) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let Some(dir) = file.parent() else {
            continue;
        };
        let bases = bases(&file, project);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for (a, b) in quoted(&text) {
            let s = &text[a..b];
            if s.contains('\\') {
                continue;
            }
            let Some((id, target, model)) = resolve(s, &bases) else {
                continue;
            };
            let Some(mut path) = new(id == ENGINE_BASE, &target, dir) else {
                continue;
            };
            if model
                && let Some(stripped) = path
                    .strip_suffix(MODEL_EXT)
                    .or_else(|| path.strip_suffix(RECIPE_EXT))
            {
                path = stripped.to_owned();
            }
            out.push_str(&text[last..a]);
            out.push_str(&path);
            last = b;
        }
        if last > 0 {
            out.push_str(&text[last..]);
            edits.push(RefEdit {
                file,
                before: text,
                after: out,
            });
        }
    }
    edits
}

/// Свести одинаковые файлы в один (А.12): ссылки на `others` переходят на `keep`, сами
/// `others` — в корзину. Одна отмена.
pub(crate) fn merge_same(project: &Path, keep: &Path, others: &[PathBuf]) -> Result<Done, String> {
    let refs = plan_retarget_with(project, |engine, target, dir| {
        (!engine && others.iter().any(|o| same(target, o))).then(|| relative(keep, dir))
    });
    rewrite(&refs, true);
    let gone = match trash(project, others) {
        Ok(Done::Trashed(g)) => g,
        Ok(_) => unreachable!("trash возвращает Trashed"),
        Err(e) => {
            rewrite(&refs, false);
            return Err(e);
        }
    };
    Ok(Done::Swapped {
        what: "сведение одинаковых",
        made: Vec::new(),
        gone,
        refs,
    })
}

/// Заменить файлы новыми (А.13: конвертация «вместо исходных»): ссылки на каждый
/// `from` переходят на его `to`, исходные — в корзину. Новые файлы уже лежат на месте;
/// отмена уносит их в корзину и возвращает исходные.
pub(crate) fn replace_with(project: &Path, pairs: &[(PathBuf, PathBuf)]) -> Result<Done, String> {
    let refs = plan_retarget_with(project, |engine, target, dir| {
        if engine {
            return None;
        }
        let (_, to) = pairs.iter().find(|(from, _)| same(target, from))?;
        Some(relative(to, dir))
    });
    rewrite(&refs, true);
    let from: Vec<PathBuf> = pairs.iter().map(|(f, _)| f.clone()).collect();
    let gone = match trash(project, &from) {
        Ok(Done::Trashed(g)) => g,
        Ok(_) => unreachable!("trash возвращает Trashed"),
        Err(e) => {
            rewrite(&refs, false);
            return Err(e);
        }
    };
    Ok(Done::Swapped {
        what: "замена конвертированными",
        made: pairs.iter().map(|(_, t)| t.clone()).collect(),
        gone,
        refs,
    })
}

/// Скопировать файл «Движка» `base` в проект (в папку своего вида) и перевести ссылки
/// `engine:/…` на копию. Ответ — что сделано и где копия.
pub(crate) fn copy_from_base(project: &Path, base: &Path) -> Result<(Done, PathBuf), String> {
    let name = file_name(base);
    let dir = project.join(super::project::home_for(&name, false));
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не создать папку: {e}"))?;
    let copy = free_name(&dir, &name);
    std::fs::copy(base, &copy).map_err(|e| format!("Не скопировать «{name}»: {e}"))?;
    let refs = plan_base_swap(project, base, &copy, true);
    rewrite(&refs, true);
    let done = Done::Swapped {
        what: "копия из «Движка»",
        made: vec![copy.clone()],
        gone: Vec::new(),
        refs,
    };
    Ok((done, copy))
}

/// Файл «Движка», копией которого похож файл проекта `copy`: то же имя на полке.
pub(crate) fn base_of(copy: &Path) -> Option<PathBuf> {
    fn find(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
        let mut dirs = Vec::new();
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if file_name(&p).eq_ignore_ascii_case(name) {
                return Some(p);
            }
        }
        dirs.sort();
        (depth < 6)
            .then(|| dirs.iter().find_map(|d| find(d, name, depth + 1)))
            .flatten()
    }
    if !copy.is_file() || in_shelf(copy) {
        return None;
    }
    find(&shelf_root()?, &file_name(copy), 0).map(|p| normalize(&p))
}

/// Вернуть базовый: ссылки на копию `copy` снова ведут в «Движок», копия — в корзину.
pub(crate) fn back_to_base(project: &Path, copy: &Path) -> Result<(Done, PathBuf), String> {
    let base = base_of(copy).ok_or("В «Движке» нет файла с таким именем")?;
    let refs = plan_base_swap(project, &base, copy, false);
    rewrite(&refs, true);
    let gone = match trash(project, &[copy.to_path_buf()]) {
        Ok(Done::Trashed(g)) => g,
        Ok(_) => unreachable!("trash возвращает Trashed"),
        Err(e) => {
            rewrite(&refs, false);
            return Err(e);
        }
    };
    let done = Done::Swapped {
        what: "возврат к «Движку»",
        made: Vec::new(),
        gone,
        refs,
    };
    Ok((done, base))
}

/// Повторить отменённое; возвращает, что сделано (для новой отмены).
pub(crate) fn redo(project: &Path, redo: Redo) -> Result<Done, String> {
    match redo {
        Redo::Move(moves) => move_all(project, moves),
        Redo::Restore(gone) => restore(project, &gone).map(Done::Created),
        Redo::Trash(paths) => trash(project, &paths),
        Redo::Swap {
            what,
            restore: back,
            trash: away,
            refs,
        } => {
            let made = restore(project, &back)?;
            let gone = match trash(project, &away)? {
                Done::Trashed(g) => g,
                _ => unreachable!("trash возвращает Trashed"),
            };
            rewrite(&refs, true);
            Ok(Done::Swapped {
                what,
                made,
                gone,
                refs,
            })
        }
    }
}

/// Вернуть из корзины на старые места.
fn restore(project: &Path, gone: &[(PathBuf, PathBuf)]) -> Result<Vec<PathBuf>, String> {
    let mut back = Vec::new();
    for (from, at) in gone.iter().rev() {
        if from.exists() {
            return Err(format!("Не вернуть «{}»: имя уже занято", file_name(from)));
        }
        std::fs::rename(at, from).map_err(|e| format!("Не вернуть «{}»: {e}", file_name(from)))?;
        super::labels::follow(project, &[(at.clone(), from.clone())]);
        if let Some(slot) = at.parent() {
            drop_slot(slot);
        }
        back.push(from.clone());
    }
    back.reverse();
    Ok(back)
}

pub(crate) fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Новый ассет: что можно создать в папке и с каким текстом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewKind {
    Folder,
    Scene2D,
    Scene3D,
    Shape,
    Script,
    /// Тема экранов `.ruit`: переменные `var(имя)`.
    Theme,
    /// Файл стилей экранов `.ruis`.
    Styles,
    /// Звук по рецепту `.rsound` (Зф.4).
    Sound,
}

impl NewKind {
    pub(crate) const ALL: [NewKind; 8] = [
        NewKind::Folder,
        NewKind::Scene2D,
        NewKind::Scene3D,
        NewKind::Shape,
        NewKind::Script,
        NewKind::Theme,
        NewKind::Styles,
        NewKind::Sound,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            NewKind::Folder => "Папка",
            NewKind::Scene2D => "Сцена 2D",
            NewKind::Scene3D => "Сцена 3D",
            NewKind::Shape => "Модель",
            NewKind::Script => "Скрипт",
            NewKind::Theme => "Тема",
            NewKind::Styles => "Стили",
            NewKind::Sound => "Звук",
        }
    }

    pub(crate) fn file_name(self) -> &'static str {
        match self {
            NewKind::Folder => "Новая папка",
            NewKind::Scene2D => "новая сцена.rscene",
            NewKind::Scene3D => "новая сцена 3D.rspace",
            NewKind::Shape => "новая модель.rshape",
            NewKind::Script => "новый скрипт.luau",
            NewKind::Theme => "новая тема.ruit",
            NewKind::Styles => "новые стили.ruis",
            NewKind::Sound => "новый звук.rsound",
        }
    }

    /// Окончание имени файла этого вида.
    pub(crate) fn ext(self) -> &'static str {
        split_name(self.file_name()).1
    }

    /// Имя по умолчанию без окончания.
    pub(crate) fn stem(self) -> &'static str {
        split_name(self.file_name()).0
    }

    pub(crate) fn text(self) -> Option<&'static str> {
        match self {
            NewKind::Folder => None,
            NewKind::Scene2D => Some(super::files::NEW_SCENE),
            NewKind::Scene3D => Some(NEW_SPACE),
            NewKind::Shape => Some(NEW_SHAPE),
            NewKind::Script => Some(NEW_SCRIPT),
            NewKind::Theme => Some(NEW_THEME),
            NewKind::Styles => Some(NEW_STYLES),
            NewKind::Sound => Some(NEW_SOUND),
        }
    }
}

/// Новая тема экранов: два цвета, которые читают как `var(accent)`, `var(text)`.
pub(crate) const NEW_THEME: &str = "// Тема: переменные, которые стили и экраны читают как var(имя).\n\ntheme Main {\n    accent = #F5A54A\n    text   = #E8ECF2\n}\n";

/// Новый звук по рецепту: короткий «дзынь» — тон, скользящий вверх, и щелчок.
pub(crate) const NEW_SOUND: &str = r#"// Звук по рецепту: движок собирает его сам из волн. Ручки — справа в «Ассетах»,
// там же «Послушать». Слои звучат вместе.
(
    format: "reyvec-sound",
    version: 1,
    layers: [
        (wave: Sine, pitch: (660.0, 990.0), envelope: (attack: 0.003, hold: 0.0, release: 0.35), volume: 0.6),
        (wave: Noise, envelope: (attack: 0.0, hold: 0.0, release: 0.03), volume: 0.3, filter: (kind: High, hz: 3000.0, q: 0.7)),
    ],
)
"#;

/// Новый файл стилей экранов: только подсказка.
pub(crate) const NEW_STYLES: &str =
    "// Стили: style имя { .модификатор(…) } — блок с .class(имя) берёт их.\n";

/// Новая сцена 3D: пол, лампа и куб.
const NEW_SPACE: &str = r#"// Новая сцена 3D. Её можно править в редакторе («Ассеты» → двойной щелчок) или здесь.
(
    format: "reyvec-space",
    version: 1,
    camera: Some((eye: (3.0, 2.2, 4.0), look_at: (0.0, 0.5, 0.0))),
    materials: [
        (name: "пол", color: (0.18, 0.19, 0.21), grid: true),
        (name: "глина", color: (0.75, 0.55, 0.42)),
    ],
    lamps: [
        (at: (1.5, 2.5, 2.0), color: (1.0, 0.9, 0.75), power: 6.0, range: 8.0, bulb: 0.08),
    ],
    objects: [
        (name: "пол", material: "пол", at: (0.0, -0.05, 0.0), shape: Box(size: (8.0, 0.1, 8.0))),
        (name: "куб", material: "глина", at: (0.0, 0.4, 0.0), shape: Box(size: (0.8, 0.8, 0.8))),
    ],
)
"#;

/// Новая модель формы: один брусок.
const NEW_SHAPE: &str = r#"// Новая модель формы. Двойной щелчок в «Ассетах» открывает её на подставке.
(
    format: "reyvec-shape",
    version: 1,
    shape: Box(size: (0.5, 0.5, 0.5)),
)
"#;

/// Новый скрипт: пустой `update`.
const NEW_SCRIPT: &str = "-- Новый скрипт. Движок зовёт update каждый кадр.\n\
-- me — предмет со скриптом, hero — герой, dt — сколько секунд прошло.\n\
\n\
function update(me, hero, dt)\n\
end\n";

#[cfg(test)]
mod tests {
    use super::*;

    /// Временный проект: папки и файлы с текстом.
    struct Tmp(PathBuf);

    impl Tmp {
        fn new(files: &[(&str, &str)]) -> Self {
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let root =
                std::env::temp_dir().join(format!("reyvec-explorer-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for (path, text) in files {
                let p = root.join(path);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, text).unwrap();
            }
            std::fs::create_dir_all(root.join("assets")).unwrap();
            Tmp(root)
        }

        fn p(&self, rel: &str) -> PathBuf {
            self.0.join(rel)
        }

        fn read(&self, rel: &str) -> String {
            std::fs::read_to_string(self.p(rel)).unwrap()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn names_split_and_check() {
        assert_eq!(split_name("стеллаж.shape.ron"), ("стеллаж", ".shape.ron"));
        assert_eq!(split_name("стеллаж.rshape"), ("стеллаж", ".rshape"));
        assert_eq!(split_name("a.svg"), ("a", ".svg"));
        assert_eq!(split_name("Новая папка"), ("Новая папка", ""));
        assert!(check_name("ящик.svg").is_ok());
        assert!(check_name("").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("a?").is_err());
        assert!(check_name("con.txt").is_err());
        assert!(check_name("имя.").is_err());
        assert!(check_name(".скрытый").is_err());
        assert_eq!(
            relative(Path::new("/p/assets/svg/x.svg"), Path::new("/p/scenes")),
            "../assets/svg/x.svg"
        );
        assert_eq!(
            relative(Path::new("/p/s/m/завод/a"), Path::new("/p/s/m")),
            "завод/a"
        );
    }

    /// К.4в: перенос правит пути в сценах, а ссылки из скрипта и экрана называет.
    #[test]
    fn move_names_refs_it_does_not_fix() {
        let dir = std::env::temp_dir().join(format!("reyvec-unfixed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["scenes", "assets", "ui"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("assets/box.svg"), "<svg/>").unwrap();
        std::fs::write(
            dir.join("scenes/room.ron"),
            "(image: \"../assets/box.svg\")",
        )
        .unwrap();
        std::fs::write(
            dir.join("scenes/a.luau"),
            "-- звук\nlocal p = \"../assets/box.svg\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/m.rui"),
            "screen M {\n  Image(\"../assets/box.svg\")\n}\n",
        )
        .unwrap();
        let moves = vec![(dir.join("assets/box.svg"), dir.join("assets/crate.svg"))];
        let unfixed = unfixed_refs(&dir, &moves);
        assert_eq!(
            unfixed,
            vec![(dir.join("scenes/a.luau"), 2), (dir.join("ui/m.rui"), 2)]
        );
        move_all(&dir, moves).unwrap();
        let scene = std::fs::read_to_string(dir.join("scenes/room.ron")).unwrap();
        assert!(scene.contains("crate.svg"), "{scene}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn users_by_ext_matches_used_in_in_one_pass() {
        let t = Tmp::new(&[
            (
                "scenes/room.ron",
                "(script: \"../scripts/door.luau\", name: \"door.luau\", svg: \"../assets/svg/a.svg\")\n",
            ),
            (
                "scenes/sub/hall.ron",
                "(a: \"../../scripts/door.luau\", b: \"../../scripts/DOOR.luau\", c: \"../../scripts/lamp.luau\")\n",
            ),
            ("scenes/empty.ron", "(name: \"x\")\n"),
            ("scripts/door.luau", "-- дверь"),
            ("scripts/lamp.luau", "-- лампа"),
            ("scripts/unused.luau", "-- никто"),
            ("assets/svg/a.svg", "<svg/>"),
        ]);
        let users = users_by_ext(&t.0, "luau");
        for s in [
            "scripts/door.luau",
            "scripts/lamp.luau",
            "scripts/unused.luau",
        ] {
            let fast = users.get(&path_key(&t.p(s))).cloned().unwrap_or_default();
            let slow: Vec<PathBuf> = used_in(&t.0, &t.p(s)).into_iter().map(|(f, _)| f).collect();
            assert_eq!(fast, slow, "{s}");
        }
        assert_eq!(users[&path_key(&t.p("scripts/door.luau"))].len(), 2);
    }

    #[test]
    fn rename_svg_rewrites_scene_and_undo_restores() {
        let t = Tmp::new(&[
            (
                "scenes/room.ron",
                "// рисунок \"../assets/svg/a.svg\" в комментарии\n(svg: \"../assets/svg/a.svg\", name: \"a\")\n",
            ),
            ("assets/svg/a.svg", "<svg/>"),
        ]);
        let done = move_all(
            &t.0,
            vec![(t.p("assets/svg/a.svg"), t.p("assets/svg/b.svg"))],
        )
        .unwrap();
        assert!(t.p("assets/svg/b.svg").is_file());
        assert_eq!(
            t.read("scenes/room.ron"),
            "// рисунок \"../assets/svg/a.svg\" в комментарии\n(svg: \"../assets/svg/b.svg\", name: \"a\")\n"
        );
        assert_eq!(used_in(&t.0, &t.p("assets/svg/b.svg")).len(), 1);
        let (back, again) = undo(&t.0, done).unwrap();
        assert_eq!(back, vec![t.p("assets/svg/a.svg")]);
        assert!(
            t.read("scenes/room.ron")
                .contains("(svg: \"../assets/svg/a.svg\"")
        );
        assert!(t.p("assets/svg/a.svg").is_file());
        // Повтор переносит снова и снова чинит путь.
        redo(&t.0, again).unwrap();
        assert!(t.p("assets/svg/b.svg").is_file());
        assert!(
            t.read("scenes/room.ron")
                .contains("\"../assets/svg/b.svg\"")
        );
    }

    #[test]
    fn moving_model_folder_fixes_use_and_clay() {
        let t = Tmp::new(&[
            (
                "scenes/3d/f.ron",
                "(objects: [(material: \"завод\", shape: Use(model: \"завод/конвейер\"))])",
            ),
            (
                "scenes/3d/models/завод/конвейер.shape.ron",
                "(shape: Use(model: \"завод/ось\"))",
            ),
            (
                "scenes/3d/models/завод/ось.shape.ron",
                "(shape: Clay(file: \"завод/ось.clay\"))",
            ),
            ("scenes/3d/models/завод/ось.clay", "x"),
        ]);
        let moves = vec![(t.p("scenes/3d/models/завод"), t.p("scenes/3d/models/цех"))];
        move_all(&t.0, moves).unwrap();
        // Имя материала «завод» без «/» — не путь, его не трогаем.
        assert_eq!(
            t.read("scenes/3d/f.ron"),
            "(objects: [(material: \"завод\", shape: Use(model: \"цех/конвейер\"))])"
        );
        assert_eq!(
            t.read("scenes/3d/models/цех/конвейер.shape.ron"),
            "(shape: Use(model: \"цех/ось\"))"
        );
        assert_eq!(
            t.read("scenes/3d/models/цех/ось.shape.ron"),
            "(shape: Clay(file: \"цех/ось.clay\"))"
        );
    }

    #[test]
    fn moving_scene_keeps_its_own_links() {
        let t = Tmp::new(&[
            ("scenes/room.ron", "(script: \"scripts/coin.luau\")"),
            ("scenes/scripts/coin.luau", "--"),
        ]);
        std::fs::create_dir_all(t.p("scenes/старое")).unwrap();
        move_all(
            &t.0,
            vec![(t.p("scenes/room.ron"), t.p("scenes/старое/room.ron"))],
        )
        .unwrap();
        assert_eq!(
            t.read("scenes/старое/room.ron"),
            "(script: \"../scripts/coin.luau\")"
        );
    }

    #[test]
    fn copy_trash_undo_and_conflicts() {
        let t = Tmp::new(&[("assets/a.svg", "1"), ("assets/d/b.svg", "2")]);
        let made = copy_into(&t.0, &t.p("assets"), &[t.p("assets/a.svg")]).unwrap();
        assert!(t.p("assets/a - копия.svg").is_file());
        assert!(copy_into(&t.0, &t.p("assets/d"), &[t.p("assets")]).is_err());
        let (_, again) = undo(&t.0, made).unwrap();
        assert!(!t.p("assets/a - копия.svg").exists());
        redo(&t.0, again).unwrap();
        assert!(t.p("assets/a - копия.svg").is_file());
        let gone = trash(&t.0, &[t.p("assets/d")]).unwrap();
        assert!(!t.p("assets/d").exists());
        let (_, again) = undo(&t.0, gone).unwrap();
        assert_eq!(t.read("assets/d/b.svg"), "2");
        let gone = redo(&t.0, again).unwrap();
        assert!(!t.p("assets/d").exists());
        undo(&t.0, gone).unwrap();
        assert_eq!(t.read("assets/d/b.svg"), "2");
        assert!(move_all(&t.0, vec![(t.p("assets/d"), t.p("assets/d/x"))]).is_err());
        std::fs::write(t.p("assets/c.svg"), "3").unwrap();
        assert!(move_all(&t.0, vec![(t.p("assets/a.svg"), t.p("assets/c.svg"))]).is_err());
        let (_, p) = create(&t.p("assets"), "Новая папка", None).unwrap();
        let (_, p2) = create(&t.p("assets"), "Новая папка", None).unwrap();
        assert_eq!(file_name(&p), "Новая папка");
        assert_eq!(file_name(&p2), "Новая папка 2");
    }

    /// Корзина помнит, откуда удалили; возвращает на место, а если имя занято — рядом.
    #[test]
    fn trash_lists_restores_and_erases() {
        let t = Tmp::new(&[
            ("assets/svg/a.svg", "1"),
            ("assets/d/b.svg", "2"),
            ("scenes/c.ron", "3"),
        ]);
        trash(&t.0, &[t.p("assets/svg/a.svg")]).unwrap();
        trash(&t.0, &[t.p("assets/d"), t.p("scenes/c.ron")]).unwrap();
        let bin = trash_list(&t.0);
        assert_eq!(bin.len(), 3);
        let find = |name: &str| bin.iter().find(|b| file_name(&b.item) == name).unwrap();
        assert_eq!(
            find("a.svg").from.as_deref(),
            Some(t.p("assets/svg/a.svg").as_path())
        );
        assert!(find("d").folder);
        assert_eq!(find("d").size, 1);
        // На месте a.svg уже новый файл: возвращается рядом под другим именем.
        std::fs::write(t.p("assets/svg/a.svg"), "new").unwrap();
        let done = restore_binned(&t.0, &[find("a.svg").clone(), find("d").clone()]).unwrap();
        assert_eq!(t.read("assets/svg/a 2.svg"), "1");
        assert_eq!(t.read("assets/d/b.svg"), "2");
        assert_eq!(trash_list(&t.0).len(), 1);
        // Отмена возвращения уносит обратно в корзину.
        undo(&t.0, done).unwrap();
        assert!(!t.p("assets/d").exists());
        assert_eq!(trash_list(&t.0).len(), 3);
        // Стереть насовсем: в корзине пусто, пустых ячеек не остаётся.
        assert_eq!(erase(&trash_list(&t.0)).unwrap(), 3);
        assert!(trash_list(&t.0).is_empty());
        let left = std::fs::read_dir(t.p(TRASH)).unwrap().count();
        assert_eq!(left, 0);
    }

    #[test]
    fn new_asset_texts_parse() {
        reyvec_scene::SceneFile::parse(NewKind::Scene2D.text().unwrap()).unwrap();
        reyvec_app::for_editor::sound_recipe::Recipe::parse(NewKind::Sound.text().unwrap())
            .unwrap();
        reyvec_space::space_file::SpaceScene::parse(NEW_SPACE).unwrap();
        reyvec_sdf::shape_model::ModelFile::parse(NEW_SHAPE).unwrap();
    }
}
