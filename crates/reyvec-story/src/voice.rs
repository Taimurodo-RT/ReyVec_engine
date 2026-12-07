//! Озвучка сюжета (Сю.22): какие реплики озвучиваются, где их звук и таблица для актёров.
//!
//! Озвучивается реплика и запасной текст живой реплики; варианты ответа говорит игрок
//! про себя, их нет. Звук реплики — `voice` в её настройках (путь от папки проекта).
//! Таблица для актёров — CSV, как у переводов ([`crate::translate`]): ключ, кто, текст,
//! файл, есть ли звук. Её выгружают ([`to_csv`]), записывают голоса, вписывают имена
//! файлов и загружают обратно ([`from_csv`], [`apply`]): строки находятся по ключу.

use std::path::Path;

use crate::Story;
use crate::format::Node;

/// Папка, куда предлагается класть голоса: `assets/sounds/voice/<кто>/<ключ>.ogg`.
pub const VOICE_DIR: &str = "assets/sounds/voice";

/// Реплика, которую озвучивают.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub key: String,
    pub dialog: String,
    pub node: String,
    pub who: String,
    pub text: String,
    /// Звук из настроек реплики (путь от папки проекта), пусто — нет.
    pub file: String,
    /// Файл звука есть на диске.
    pub exists: bool,
}

/// Куда положить голос реплики, если файла ещё нет.
pub fn suggested_file(who: &str, key: &str) -> String {
    format!("{VOICE_DIR}/{who}/{key}.ogg")
}

/// Все озвучиваемые реплики: диалоги по имени, внутри — по порядку карточек. `project` —
/// папка проекта: по ней видно, есть ли файл; `None` — не проверять (`exists` = false).
pub fn lines(story: &Story, project: Option<&Path>) -> Vec<Line> {
    let mut out = Vec::new();
    for d in story.dialogs.values() {
        for n in &d.nodes {
            let (id, who, text, settings, key) = match n {
                Node::Line {
                    id,
                    who,
                    text,
                    settings,
                    key,
                    ..
                } => (id, who, text, settings, key),
                Node::Generate {
                    id,
                    who,
                    fallback,
                    settings,
                    key,
                    ..
                } => (id, who, fallback, settings, key),
                _ => continue,
            };
            let key = if key.is_empty() {
                format!("{}.{id}", d.id)
            } else {
                key.clone()
            };
            let file = settings.voice.clone().unwrap_or_default();
            let exists = !file.is_empty() && project.is_some_and(|p| p.join(&file).is_file());
            out.push(Line {
                key,
                dialog: d.id.clone(),
                node: id.clone(),
                who: who.clone(),
                text: text.clone(),
                file,
                exists,
            });
        }
    }
    out
}

/// Сколько реплик со звуком на диске из всех.
pub fn progress(lines: &[Line]) -> (usize, usize) {
    (lines.iter().filter(|l| l.exists).count(), lines.len())
}

/// Таблица для актёров. Начинается с метки UTF-8 (BOM), разделитель — `;`, как у
/// таблицы переводов. В столбце «файл» у реплики без звука — где его ждут.
pub fn to_csv(story: &Story, lines: &[Line]) -> String {
    use crate::translate::quote;
    let mut out = String::from("\u{feff}");
    let mut row = |cells: &[&str]| {
        let line: Vec<String> = cells.iter().map(|c| quote(c)).collect();
        out.push_str(&line.join(";"));
        out.push_str("\r\n");
    };
    row(&["ключ", "кто", "текст", "файл", "есть звук"]);
    for l in lines {
        let who = story
            .characters
            .get(&l.who)
            .map_or(l.who.as_str(), |c| c.name.as_str());
        let file = if l.file.is_empty() {
            suggested_file(&l.who, &l.key)
        } else {
            l.file.clone()
        };
        row(&[
            &l.key,
            who,
            &l.text,
            &file,
            if l.exists { "да" } else { "нет" },
        ]);
    }
    out
}

/// Строка таблицы актёров: ключ и файл.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    pub file: String,
}

/// Прочитать таблицу. Разделитель узнаётся по заголовку (`;`, `,` или табуляция).
pub fn from_csv(text: &str) -> Result<Vec<Row>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let sep = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| first.matches(*c).count())
        .filter(|c| first.contains(*c))
        .ok_or("в первой строке нет столбцов: ожидается «ключ;кто;текст;файл»")?;
    let rows = crate::translate::parse(text, sep)?;
    let mut out = Vec::new();
    for (i, cells) in rows.into_iter().enumerate().skip(1) {
        if cells.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if cells.len() < 4 {
            return Err(format!(
                "строка {}: {} столбца вместо четырёх (ключ, кто, текст, файл)",
                i + 1,
                cells.len()
            ));
        }
        out.push(Row {
            key: cells[0].trim().to_string(),
            file: cells[3].trim().replace('\\', "/"),
        });
    }
    Ok(out)
}

/// Что сделала загрузка таблицы.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Сколько реплик получили новый файл.
    pub updated: usize,
    /// Диалоги, которые поменялись (их надо сохранить).
    pub dialogs: Vec<String>,
    /// Ключи, которых нет в сюжете.
    pub unknown: Vec<String>,
}

/// Записать файлы из таблицы в настройки реплик. Пустая ячейка ничего не стирает;
/// файл, совпадающий с предложенным, пишется, только если такой файл уже есть на диске
/// (`project`), чтобы выгрузка-загрузка без записи голосов ничего не меняла.
pub fn apply(story: &mut Story, rows: &[Row], project: Option<&Path>) -> Report {
    let mut report = Report::default();
    let known = lines(story, None);
    for row in rows {
        if row.file.is_empty() {
            continue;
        }
        let Some(line) = known.iter().find(|l| l.key == row.key) else {
            report.unknown.push(row.key.clone());
            continue;
        };
        if line.file == row.file {
            continue;
        }
        if line.file.is_empty()
            && row.file == suggested_file(&line.who, &line.key)
            && !project.is_some_and(|p| p.join(&row.file).is_file())
        {
            continue;
        }
        let Some(d) = story.dialogs.get_mut(&line.dialog) else {
            continue;
        };
        for n in &mut d.nodes {
            match n {
                Node::Line { id, settings, .. } | Node::Generate { id, settings, .. }
                    if *id == line.node =>
                {
                    settings.voice = Some(row.file.clone());
                    report.updated += 1;
                    if !report.dialogs.contains(&line.dialog) {
                        report.dialogs.push(line.dialog.clone());
                    }
                }
                _ => {}
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn story() -> Story {
        Story::from_texts(crate::EXAMPLE).0
    }

    #[test]
    fn lines_skip_answers_and_keep_order() {
        let s = story();
        let all = lines(&s, None);
        assert!(!all.is_empty());
        assert!(
            all.iter().all(|l| l.who != "hero"),
            "варианты не озвучиваются"
        );
        let first = &all[0];
        assert_eq!(first.key, format!("{}.{}", first.dialog, first.node));
        assert_eq!(progress(&all).0, 0, "без папки проекта звук не ищется");
    }

    #[test]
    fn table_out_and_back() {
        let mut s = story();
        let all = lines(&s, None);
        let csv = to_csv(&s, &all);
        assert!(csv.starts_with('\u{feff}'));
        let rows = from_csv(&csv).unwrap();
        assert_eq!(rows.len(), all.len());
        // Выгрузили и загрузили без записи голосов — ничего не поменялось.
        let r = apply(&mut s, &rows, None);
        assert_eq!(r.updated, 0, "{r:?}");
        // Актёр вписал свой файл — реплика его получила.
        let mut rows = rows;
        rows[0].file = "assets/sounds/boris/privet.ogg".into();
        rows.push(Row {
            key: "net.takogo".into(),
            file: "x.ogg".into(),
        });
        let r = apply(&mut s, &rows, None);
        assert_eq!(r.updated, 1);
        assert_eq!(r.unknown, vec!["net.takogo".to_string()]);
        assert_eq!(r.dialogs, vec![all[0].dialog.clone()]);
        let again = lines(&s, None);
        assert_eq!(again[0].file, "assets/sounds/boris/privet.ogg");
    }

    #[test]
    fn existing_file_is_seen_and_suggested_file_is_taken() {
        let mut s = story();
        let dir = std::env::temp_dir().join(format!("reyvec-voice-{}", std::process::id()));
        let all = lines(&s, Some(&dir));
        let l = &all[0];
        let want = suggested_file(&l.who, &l.key);
        std::fs::create_dir_all(dir.join(&want).parent().unwrap()).unwrap();
        std::fs::write(dir.join(&want), b"ogg").unwrap();
        let rows = from_csv(&to_csv(&s, &all)).unwrap();
        let r = apply(&mut s, &rows, Some(&dir));
        assert_eq!(
            r.updated, 1,
            "записанный голос по предложенному пути подхвачен"
        );
        let again = lines(&s, Some(&dir));
        assert!(again[0].exists);
        assert_eq!(progress(&again).0, 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
