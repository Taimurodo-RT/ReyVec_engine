//! `dlg-corpus [папка набора] [--sample файл]` — прогон русской основы (Рч.6г):
//! точность разбора по корпусу фраз, проверки всех реплик жителей и выборка для
//! отсмотра. По умолчанию — мир для грамматики «Слобода».

use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let mut content: Option<PathBuf> = None;
    let mut sample: Option<PathBuf> = None;
    while let Some(a) = args.next() {
        if a == "--sample" {
            sample = args.next().map(PathBuf::from);
        } else {
            content = Some(PathBuf::from(a));
        }
    }
    let content = content.unwrap_or_else(|| {
        dlg_testkit::default_content()
            .parent()
            .map(|p| p.join("ru-test"))
            .unwrap_or_default()
    });
    println!("Набор: {}", content.display());
    if content.ends_with("ru-test") {
        match dlg_testkit::corpus::run(&content, dlg_testkit::corpus::SLOBODA) {
            Ok(r) => {
                let mut lines = r.text.lines();
                println!("{}", lines.next().unwrap_or_default());
                for l in lines.take_while(|l| !l.starts_with("Промахи")) {
                    println!("{l}");
                }
            }
            Err(e) => {
                eprintln!("корпус: {e}");
                std::process::exit(1);
            }
        }
    }
    let s = match dlg_testkit::review::sweep(&content) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("прогон реплик: {e}");
            std::process::exit(1);
        }
    };
    print!("{}", dlg_testkit::review::summary(&s, 40));
    if let Some(path) = sample {
        let text = dlg_testkit::review::sample(&s, 300);
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("{}: {e}", path.display());
            std::process::exit(1);
        }
        println!("Выборка для отсмотра: {}", path.display());
    }
    if !s.lints.is_empty() {
        std::process::exit(2);
    }
}
