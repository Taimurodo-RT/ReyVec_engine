//! Программа игрока (Дм.8а): та же песочница, но без окна консоли на Windows, без панели
//! счётчиков, консоли и служебных клавиш. Запускает игру из папки `game` рядом с собой
//! (архив `tools\sobrat-igru.bat`) или из `--project <папка>`.
#![windows_subsystem = "windows"]

#[allow(dead_code)]
#[path = "../main.rs"]
mod sandbox;

fn main() -> std::process::ExitCode {
    sandbox::run(true)
}
