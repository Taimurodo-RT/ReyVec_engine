//! Опыты песочницы (шаг Д.7б, `docs/engine-modules.md`): то, что нужно только для
//! проверок этапов движка, а не игре. Хозяин (окно, цикл кадра, игра) спрашивает опыты
//! через [`Lab`]; сами опыты живут в программе песочницы (`apps/sandbox`). Окно без
//! опытов ([`crate::run`]) — это игра: клавиши демо-сцен и замеры в нём не работают.

use reyvec_gpu::{DemoScene, WindowRenderer};
use winit::keyboard::KeyCode;

/// Опыты песочницы.
pub trait Lab {
    /// Демо-сцена песочницы по клавише (цифры и буквы этапов 2–4). Сцены игры — «из
    /// файла» (N) и «3D» (I) — переключает сам хозяин.
    fn scene_for_key(&self, key: KeyCode) -> Option<DemoScene>;
    /// Кнопка «Сравнить поле» на панели (7.10): начать замер. `time` — время сцены.
    fn start_bench(&mut self, renderer: &mut WindowRenderer, time: f32);
    /// Кадр показан: замер берёт времена видеокарты и переключает положения.
    fn frame_shown(&mut self, renderer: &mut WindowRenderer);
    /// Пока идёт замер, время сцены стоит на этом месте.
    fn frozen_time(&self) -> Option<f32>;
    /// Строка замера для панели: идёт или итог последнего.
    fn bench_text(&self) -> Option<String>;
    /// Замер идёт (кнопка на панели недоступна).
    fn bench_running(&self) -> bool;
    /// Замер, начатый из командной строки, кончился: закрыть окно (замер IsoClay, С.0).
    fn wants_close(&self) -> bool {
        false
    }
}
