//! `reyvec-cook`: собрать готовые модели `.rmodel` из файлов моделей.
//!
//! ```text
//! reyvec-cook scenes\3d\models            все модели папки, готовые — рядом с исходниками
//! reyvec-cook models\кузница\ведро.rshape одна модель
//! reyvec-cook --check scenes\3d\models    только проверить, что готовые модели свежие
//! ```
//!
//! Код выхода 0 — всё собралось (или всё свежее), 1 — что-то не собралось или устарело.

use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "reyvec-cook — собирает готовые модели .rmodel (IsoClay С.3в)

  reyvec-cook <папка или файл модели>...   собрать, готовое — рядом с исходником
  reyvec-cook --check <папка или файл>...  проверить, что готовые модели свежие
  reyvec-cook --help                       эта справка";

fn main() -> ExitCode {
    let mut check = false;
    let mut inputs = Vec::new();
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--check" => check = true,
            "--help" | "-h" => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            _ if a.starts_with("--") => {
                eprintln!("Не знаю флаг {a}\n\n{HELP}");
                return ExitCode::FAILURE;
            }
            _ => inputs.push(PathBuf::from(a)),
        }
    }
    if inputs.is_empty() {
        eprintln!("{HELP}");
        return ExitCode::FAILURE;
    }
    let mut files = Vec::new();
    for i in &inputs {
        if i.is_dir() {
            files.extend(reyvec_cook::models_in(i));
        } else {
            files.push(i.clone());
        }
    }
    let mut bad = 0;
    for f in &files {
        if check {
            match reyvec_cook::is_fresh(f) {
                Ok(true) => println!("свежая: {}", f.display()),
                Ok(false) => {
                    println!("УСТАРЕЛА: {}", f.display());
                    bad += 1;
                }
                Err(e) => {
                    println!("ОШИБКА: {e}");
                    bad += 1;
                }
            }
            continue;
        }
        match reyvec_cook::cook(f) {
            Ok(c) => {
                let out = reyvec_cook::output_path(f);
                match std::fs::write(&out, c.model.to_bytes()) {
                    Ok(()) => println!("{}", c.report.line()),
                    Err(e) => {
                        println!("ОШИБКА: не записать {}: {e}", out.display());
                        bad += 1;
                    }
                }
            }
            Err(e) => {
                println!("ОШИБКА: {e}");
                bad += 1;
            }
        }
    }
    println!(
        "Моделей {}, {} {bad}",
        files.len(),
        if check {
            "устарело или с ошибкой"
        } else {
            "не собралось"
        }
    );
    if bad == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
