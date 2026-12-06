//! Слова и числа проводника: размеры, даты, падежи, сортировка, поиск файлов.

use super::*;

/// Файл — сцена 2D.
pub(super) fn is_scene_2d(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| t.contains("\"reyvec-scene\""))
}

pub(super) fn read_dir(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// Поиск по имени во всех вложенных папках.
pub(super) fn find(dir: &Path, q: &str, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 10 || out.len() >= SEARCH_LIMIT {
        return;
    }
    for p in read_dir(dir) {
        let name = pf::file_name(&p);
        if name.starts_with('.') {
            continue;
        }
        if name.to_lowercase().contains(q) {
            out.push(p.clone());
        }
        if p.is_dir() {
            find(&p, q, out, depth + 1);
        }
    }
}

/// Папки всегда первыми, дальше — как выбрано.
pub(crate) fn sort_items(items: &mut [Item], by: SortBy, desc: bool) {
    items.sort_by(|a, b| {
        let order = match by {
            SortBy::Name => natural(&a.name, &b.name),
            SortBy::Kind => a.kind.cmp(b.kind).then_with(|| natural(&a.name, &b.name)),
            SortBy::Date => a.modified.cmp(&b.modified),
            SortBy::Size => a.size.cmp(&b.size),
        };
        b.folder
            .cmp(&a.folder)
            .then(if desc { order.reverse() } else { order })
    });
}

/// Сравнение имён «по-человечески»: «сцена 2» раньше «сцена 10», регистр не важен.
pub(super) fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn parts(s: &str) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = Vec::new();
        for c in s.to_lowercase().chars() {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((d, t)) if *d == digit => t.push(c),
                _ => out.push((digit, c.to_string())),
            }
        }
        out
    }
    let (pa, pb) = (parts(a), parts(b));
    for ((da, ta), (db, tb)) in pa.iter().zip(&pb) {
        let o = if *da && *db {
            let (na, nb) = (ta.trim_start_matches('0'), tb.trim_start_matches('0'));
            na.len().cmp(&nb.len()).then_with(|| na.cmp(nb))
        } else {
            ta.cmp(tb)
        };
        if o != std::cmp::Ordering::Equal {
            return o;
        }
    }
    pa.len().cmp(&pb.len())
}

pub(crate) fn size_text(n: u64) -> String {
    let n = n as f64;
    if n < 1024.0 {
        format!("{n} Б")
    } else if n < 1024.0 * 1024.0 {
        format!("{:.1} КБ", n / 1024.0)
    } else {
        format!("{:.1} МБ", n / 1024.0 / 1024.0)
    }
}

/// Когда менялся: «только что», «5 мин назад», «вчера», «12.10.2026».
pub(crate) fn when_text(t: SystemTime) -> String {
    let Ok(ago) = SystemTime::now().duration_since(t) else {
        return "только что".into();
    };
    let s = ago.as_secs();
    match s {
        0..60 => "только что".into(),
        60..3600 => format!("{} мин назад", s / 60),
        3600..86_400 => format!("{} ч назад", s / 3600),
        86_400..172_800 => "вчера".into(),
        172_800..604_800 => format!("{} дн. назад", s / 86_400),
        _ => {
            // Дата по UTC: часовой пояс здесь не важен.
            let days = t
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() / 86_400) as i64;
            let (y, m, d) = civil(days);
            format!("{d:02}.{m:02}.{y}")
        }
    }
}

/// День от 1970-01-01 → (год, месяц, число).
pub(super) fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub(super) fn moved_note(n: usize, dir: &str, refs: usize) -> String {
    let mut s = format!("Перенесено в «{dir}»: {}", things_word(n));
    if refs > 0 {
        s.push_str(&format!(", ссылки исправлены в {}", files_word(refs)));
    }
    s
}

/// «1 элемент», «3 элемента», «5 элементов».
pub(crate) fn things_word(n: usize) -> String {
    format!("{n} {}", plural(n, "элемент", "элемента", "элементов"))
}

pub(super) fn files_word(n: usize) -> String {
    format!("{n} {}", plural(n, "файле", "файлах", "файлах"))
}

pub(super) fn plural(
    n: usize,
    one: &'static str,
    few: &'static str,
    many: &'static str,
) -> &'static str {
    let (d, h) = (n % 10, n % 100);
    if d == 1 && h != 11 {
        one
    } else if (2..=4).contains(&d) && !(12..=14).contains(&h) {
        few
    } else {
        many
    }
}

pub(super) fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Подпись шага отмены проводника: «переименование «a.svg» → «b.svg»», «перенос: 3 шт.».
pub(super) fn done_label(done: &Done) -> String {
    let name = |p: &Path| format!("«{}»", pf::file_name(p));
    match done {
        Done::Moved { moves, .. } => match moves.as_slice() {
            [(from, to)] if from.parent() == to.parent() => {
                format!("переименование {} → {}", name(from), name(to))
            }
            [(from, _)] => format!("перенос {}", name(from)),
            many => format!("перенос: {} шт.", many.len()),
        },
        Done::Created(paths) => match paths.as_slice() {
            [p] => format!("создание {}", name(p)),
            many => format!("создание: {} шт.", many.len()),
        },
        Done::Trashed(items) => match items.as_slice() {
            [(p, _)] => format!("удаление {}", name(p)),
            many => format!("удаление: {} шт.", many.len()),
        },
        Done::Swapped { made, gone, .. } => match (made.as_slice(), gone.as_slice()) {
            ([p], _) => format!("копия из «Движка» {}", name(p)),
            (_, [(p, _)]) => format!("возврат к базовому {}", name(p)),
            _ => "замена файлов «Движка»".to_owned(),
        },
    }
}
