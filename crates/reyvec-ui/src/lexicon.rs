//! Словарь языка `.rui` (Ст.6): старые слова, их новые имена и правка файла.
//!
//! Язык рос по просьбам, и часть слов стала значить разное. Ревизия (Ст.6) развела их:
//!
//! | старое | новое | почему |
//! |---|---|---|
//! | `.font(30)` | `.text_size(30)` | `.font` теперь только шрифт: `.font("Pixel")` |
//! | `.font(30, "Pixel")` | `.text_size(30).font("Pixel")` | то же |
//! | `layer Hud { }` | `overlay Hud { }` | «слой» внутри экрана — блок `Layer("Имя")` |
//! | `.layer(menu)` | `.tier(menu)` | ярус экрана в стопке игры, не слой |
//!
//! Старые слова работают: разбор переводит их в новые ещё до сборки экрана
//! (`syntax::renew`) и запоминает место в [`crate::syntax::Document::old_words`].
//! Игра пишет предупреждение, редактор переписывает файл сам ([`modernize`]).

use crate::syntax::Pos;

/// Что поменялось.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// `.font(30)` → `.text_size(30)` (шрифт, если был, — отдельным `.font("…")`).
    TextSize,
    /// `layer Имя { }` → `overlay Имя { }`.
    Overlay,
    /// `.layer(menu)` → `.tier(menu)`.
    Tier,
}

/// Старое слово в файле: от первой буквы (точки модификатора) до последней (скобки).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OldWord {
    pub from: Pos,
    pub to: Pos,
    pub change: Change,
}

impl OldWord {
    /// Предупреждение для игры и отладчика редактора.
    pub fn message(&self) -> String {
        let what = match self.change {
            Change::TextSize => {
                ".font(размер) теперь пишется .text_size(размер), а .font — только шрифт"
            }
            Change::Overlay => "layer Имя { } теперь пишется overlay Имя { }",
            Change::Tier => ".layer(…) у экрана теперь пишется .tier(…)",
        };
        format!(
            "строка {}: старое слово — {what}. Редактор перепишет файл сам",
            self.from.line
        )
    }
}

/// Текст файла с новыми словами вместо старых и сколько слов заменено. `None` — файл не
/// разбирается или старых слов нет. Остальной текст (отступы, комментарии) не трогается.
pub fn modernize(src: &str) -> Option<(String, usize)> {
    let doc = crate::syntax::parse(src).ok()?;
    if doc.old_words.is_empty() {
        return None;
    }
    let mut out = src.to_owned();
    let mut words = doc.old_words.clone();
    // С конца файла, чтобы места ещё не заменённых слов не съезжали.
    words.sort_by_key(|w| std::cmp::Reverse((w.from.line, w.from.column)));
    for w in &words {
        let from = crate::edit::offset(&out, w.from.line, w.from.column)?;
        let last = crate::edit::offset(&out, w.to.line, w.to.column)?;
        let end = last + out[last..].chars().next()?.len_utf8();
        let old = &out[from..end];
        let new = match w.change {
            Change::Overlay => "overlay".to_owned(),
            Change::Tier => old.replacen("layer", "tier", 1),
            Change::TextSize => {
                let open = old.find('(')?;
                let args = &old[open + 1..old.len() - 1];
                let (family, size): (Vec<_>, Vec<_>) = crate::edit::split_args(args)
                    .into_iter()
                    .map(|(name, v)| match name {
                        Some(n) => format!("{n}: {v}"),
                        None => v,
                    })
                    .partition(|v| v.starts_with('"'));
                let mut new = format!(".text_size({})", size.join(", "));
                if !family.is_empty() {
                    new.push_str(&format!(".font({})", family.join(", ")));
                }
                new
            }
        };
        out.replace_range(from..end, &new);
    }
    // Проверка: новый текст разбирается и старых слов в нём нет.
    let again = crate::syntax::parse(&out).ok()?;
    again
        .old_words
        .is_empty()
        .then_some((out, doc.old_words.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_words_are_rewritten_in_place() {
        let src = "// шапка\nlayer Hud {\n    Text(\"А\").font(30)\n    Text(\"Б\").font(24, \"Pixel\").color(#FFFFFF)\n    Text(\"В\").font(\"Pixel\")\n    Text(\"Г\").font(var(big))\n}.layer(hud)\nstyle title { .font(40) }\n";
        let (out, n) = modernize(src).expect("есть старые слова");
        assert_eq!(n, 6, "{out}");
        assert_eq!(
            out,
            "// шапка\noverlay Hud {\n    Text(\"А\").text_size(30)\n    Text(\"Б\").text_size(24).font(\"Pixel\").color(#FFFFFF)\n    Text(\"В\").font(\"Pixel\")\n    Text(\"Г\").text_size(var(big))\n}.tier(hud)\nstyle title { .text_size(40) }\n"
        );
        assert!(modernize(&out).is_none(), "второй раз менять нечего");
    }

    #[test]
    fn old_and_new_words_build_the_same_screen() {
        let old = "screen S {\n    Column {\n        Text(\"А\").font(30, \"Inter\")\n        Text(\"Б\").hover { .color(#FF0000) }\n    }.font(20)\n}.layer(menu)\n";
        let new = modernize(old).unwrap().0;
        let a = crate::UiScreen::parse(old).unwrap();
        let b = crate::UiScreen::parse(&new).unwrap();
        let looks = |ui: &crate::UiScreen| {
            let column = &ui.root().unwrap().children[0];
            column
                .children
                .iter()
                .map(|t| (t.font, t.family))
                .collect::<Vec<_>>()
        };
        assert_eq!(looks(&a), looks(&b));
        assert_eq!(looks(&a)[0].0, 30.0);
        assert_eq!(looks(&a)[1].0, 20.0, "размер от Column по наследству");
        assert_eq!(a.old_words().len(), 3);
        assert!(b.old_words().is_empty());
    }

    #[test]
    fn paths_and_calls_with_old_words_are_not_touched() {
        let src = "screen S {\n    Text(\"\\(game.font)\").when(game.layer) { .opacity(1) }\n    Button(\"А\") { game.layer() }\n}\n";
        assert!(modernize(src).is_none());
    }

    /// Файлы экранов, тем и стилей движка, примера, демо и заготовок редактора
    /// написаны новыми словами: старые остаются только для чужих файлов.
    #[test]
    fn engine_files_use_only_new_words() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(read) = std::fs::read_dir(dir) else {
                return;
            };
            for e in read.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p
                    .extension()
                    .is_some_and(|x| x == "rui" || x == "ruit" || x == "ruis")
                {
                    out.push(p);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for d in [
            "engine-content",
            "games",
            "ui",
            "crates/reyvec-ui/themes",
            "apps/editor/src",
        ] {
            walk(&root.join(d), &mut files);
        }
        assert!(files.len() > 20, "файлов: {}", files.len());
        let old: Vec<String> = files
            .iter()
            .filter_map(|f| {
                let src = std::fs::read_to_string(f).ok()?;
                let doc = crate::syntax::parse(&src).ok()?;
                let w = doc.old_words.first()?;
                Some(format!("{}: {}", f.display(), w.message()))
            })
            .collect();
        assert!(old.is_empty(), "{}", old.join("\n"));
    }

    /// Словарь `docs/rui-slovar.md` полный: в нём каждый модификатор и блок языка.
    #[test]
    fn every_word_of_the_language_is_in_the_dictionary() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/rui-slovar.md");
        let doc = std::fs::read_to_string(path).unwrap();
        let missing: Vec<String> = crate::model::MODIFIERS
            .iter()
            .map(|m| format!("`.{m}`"))
            .chain(crate::model::KINDS.iter().map(|k| format!("`{k}`")))
            .chain(
                [
                    "head", "theme", "styles", "screen", "overlay", "style", "vars", "piece",
                ]
                .iter()
                .map(|w| format!("`{w}`")),
            )
            .filter(|w| !doc.contains(w.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "нет в docs/rui-slovar.md: {}",
            missing.join(", ")
        );
    }
}
