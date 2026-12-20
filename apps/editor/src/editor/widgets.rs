//! Общие элементы инструментов (крейт `reyvec-tool-theme`): списки, разделы, стрелки и
//! крестики. Прямо из egui их не берут: за этим следит тест ниже.

pub(crate) use reyvec_tool_theme::widgets::*;

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Что в редакторе берут из общих элементов, а не из egui и не знаком в тексте.
    const FORBIDDEN: [(&str, &str); 7] = [
        ("ComboBox::from_", "widgets::combo"),
        ("CollapsingHeader::new", "widgets::fold"),
        ("TextEdit::singleline", "widgets::line"),
        ("ui.collapsing(", "widgets::fold"),
        ("\u{25be}\"", "widgets::with_arrow или widgets::arrow"),
        ("\"\u{25b8}", "widgets::mini_icon"),
        ("small_button(", "widgets::mini или widgets::cross"),
    ];

    fn scan(dir: &Path, bad: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                scan(&p, bad);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("widgets.rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                for (i, line) in text.lines().enumerate() {
                    if line.trim_start().starts_with("//") {
                        continue;
                    }
                    for (what, instead) in FORBIDDEN {
                        if line.contains(what) {
                            bad.push(format!("{}:{}: нужен {instead}", p.display(), i + 1));
                        }
                    }
                }
            }
        }
    }

    /// Списки, стрелки и крестики одинаковы во всём редакторе: правка в общей теме меняет
    /// их сразу везде, только если никто не берёт их в обход.
    #[test]
    fn lists_arrows_and_crosses_come_from_the_shared_theme() {
        let mut bad = Vec::new();
        scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut bad);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
