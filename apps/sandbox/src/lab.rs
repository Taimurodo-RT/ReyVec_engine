//! Опыты песочницы (шаг Д.7б): демо-сцены этапов 2–4 по клавишам и сравнение поля
//! расстояний (7.10). Хозяин окна (`reyvec-app`) спрашивает их через [`reyvec_app::Lab`];
//! игра без песочницы этих клавиш и замеров не знает.

use reyvec_app::{DemoScene, KeyCode, WindowRenderer};

use super::field_bench::{FieldBench, Step};
use super::isoclay_bench::{self as iso, IsoclayBench, Mode};

/// Опыты песочницы.
#[derive(Default)]
pub struct SandboxLab {
    /// Идущее сравнение поля.
    bench: Option<FieldBench>,
    /// Итог последнего сравнения (для панели).
    report: Option<String>,
    /// Замер стенда IsoClay из командной строки (`--isoclay-bench`).
    isoclay: Option<IsoclayRun>,
}

/// Замер стенда IsoClay: ждёт сцену «3D», меряет, пишет отчёт и просит закрыть окно.
struct IsoclayRun {
    /// Файл, куда дописать отчёт.
    path: String,
    /// Кадров сцены «3D» до начала: сцена читает модели и собирает программы.
    wait: u32,
    bench: Option<IsoclayBench>,
    /// Режим до замера: вернуть после.
    saved: Option<Mode>,
    done: bool,
}

/// Кадров сцены «3D» перед замером.
const ISOCLAY_WAIT: u32 = 60;

impl SandboxLab {
    /// Идёт замер IsoClay (или ждёт сцену).
    fn isoclay_running(&self) -> bool {
        self.isoclay.as_ref().is_some_and(|r| !r.done)
    }

    /// Опыты с замером стенда IsoClay в конце: отчёт дописывается в `path`.
    pub fn with_isoclay_bench(path: String) -> Self {
        SandboxLab {
            isoclay: Some(IsoclayRun {
                path,
                wait: ISOCLAY_WAIT,
                bench: None,
                saved: None,
                done: false,
            }),
            ..SandboxLab::default()
        }
    }
}

/// Поставить режим рисования замера; `station` — у какой подставки пересчитывать поле.
fn apply_mode(renderer: &mut WindowRenderer, mode: Mode, station: Option<usize>) {
    use std::sync::atomic::Ordering::Relaxed;
    reyvec_app::PART_BOUNDS.store(mode.part_bounds, Relaxed);
    reyvec_app::SPLIT_PARTS.store(mode.split_parts, Relaxed);
    renderer.settings_mut().space_triangles = mode.triangles;
    renderer.settings_mut().space_field = mode.field;
    renderer.set_space_field_stress(
        station
            .filter(|_| mode.field)
            .map(|s| (iso::station_center(s), iso::FIELD_STRESS_RADIUS)),
    );
}

/// Режим рисования сейчас (чтобы вернуть его после замера).
fn current_mode(renderer: &mut WindowRenderer) -> Mode {
    use std::sync::atomic::Ordering::Relaxed;
    Mode {
        label: "до замера",
        part_bounds: reyvec_app::PART_BOUNDS.load(Relaxed),
        split_parts: reyvec_app::SPLIT_PARTS.load(Relaxed),
        triangles: renderer.settings_mut().space_triangles,
        field: renderer.settings_mut().space_field,
    }
}

impl IsoclayRun {
    fn frame_shown(&mut self, renderer: &mut WindowRenderer) {
        if self.done || renderer.scene() != DemoScene::Space {
            return;
        }
        let Some(bench) = self.bench.as_mut() else {
            self.wait = self.wait.saturating_sub(1);
            if self.wait == 0 {
                self.saved = Some(current_mode(renderer));
                let (mode, station, camera) = IsoclayBench::first();
                apply_mode(renderer, mode, Some(station));
                renderer.set_space_camera(camera);
                self.bench = Some(IsoclayBench::new());
                tracing::info!("Замер IsoClay: начат");
            }
            return;
        };
        if bench.mode().triangles && !renderer.space_meshes_ready() {
            bench.hold();
            return;
        }
        match bench.add(renderer.gpu_timings(), renderer.space_field_bricks()) {
            iso::Step::Continue => {}
            iso::Step::Set(mode, station, camera) => {
                apply_mode(renderer, mode, Some(station));
                renderer.set_space_camera(camera);
            }
            iso::Step::Done(report) => {
                if let Some(saved) = self.saved {
                    apply_mode(renderer, saved, None);
                }
                tracing::info!("{report}");
                if let Err(e) = append(&self.path, &report) {
                    tracing::error!("Не удалось дописать замер в «{}»: {e}", self.path);
                }
                self.bench = None;
                self.done = true;
            }
        }
    }
}

/// Дописать текст в конец файла (папку создать, если её нет).
fn append(path: &str, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let path = std::path::Path::new(path);
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{text}")
}

impl reyvec_app::Lab for SandboxLab {
    /// Клавиши по месту на клавиатуре, поэтому раскладка не важна. Ранних опытов,
    /// убранных из списка панели, здесь тоже нет.
    fn scene_for_key(&self, key: KeyCode) -> Option<DemoScene> {
        match key {
            KeyCode::Digit1 | KeyCode::Numpad1 => Some(DemoScene::Vector),
            KeyCode::Digit2 | KeyCode::Numpad2 => Some(DemoScene::Svg),
            KeyCode::Digit3 | KeyCode::Numpad3 => Some(DemoScene::Motif),
            KeyCode::Digit4 | KeyCode::Numpad4 => Some(DemoScene::Text),
            KeyCode::Digit5 | KeyCode::Numpad5 => Some(DemoScene::Stress),
            // Сцены этапа 4 и дальше — буквами: цифры заняты сценами этапов 2–3.
            KeyCode::KeyK => Some(DemoScene::Lamps),
            KeyCode::KeyJ => Some(DemoScene::Blobs),
            KeyCode::KeyH => Some(DemoScene::Lab),
            _ => None,
        }
    }

    fn start_bench(&mut self, renderer: &mut WindowRenderer, time: f32) {
        if self.bench.is_some() {
            return;
        }
        let saved = (renderer.space_field().0, renderer.space_ao_field().0);
        let (field, ao) = FieldBench::first_mode();
        renderer.settings_mut().space_field = field;
        renderer.settings_mut().space_ao_field = ao;
        self.bench = Some(FieldBench::new(time, saved));
        self.report = None;
        tracing::info!("Сравнение поля расстояний: начато");
    }

    fn frame_shown(&mut self, renderer: &mut WindowRenderer) {
        if let Some(run) = self.isoclay.as_mut() {
            run.frame_shown(renderer);
        }
        let Some(bench) = self.bench.as_mut() else {
            return;
        };
        match bench.add(renderer.gpu_timings()) {
            Step::Continue => {}
            Step::Switch((field, ao)) => {
                renderer.settings_mut().space_field = field;
                renderer.settings_mut().space_ao_field = ao;
            }
            Step::Done(report) => {
                let (field, ao) = bench.saved;
                renderer.settings_mut().space_field = field;
                renderer.settings_mut().space_ao_field = ao;
                tracing::info!("{report}");
                self.report = Some(report);
                // Время сцены идёт дальше с того места, где замерло.
                self.bench = None;
            }
        }
    }

    fn frozen_time(&self) -> Option<f32> {
        if self.isoclay_running() {
            return Some(0.0);
        }
        self.bench.as_ref().map(|b| b.time)
    }

    fn bench_text(&self) -> Option<String> {
        if let Some(b) = self.isoclay.as_ref().and_then(|r| r.bench.as_ref()) {
            return Some(b.status());
        }
        self.bench
            .as_ref()
            .map(FieldBench::status)
            .or_else(|| self.report.clone())
    }

    fn bench_running(&self) -> bool {
        self.bench.is_some() || self.isoclay_running()
    }

    fn wants_close(&self) -> bool {
        self.isoclay.as_ref().is_some_and(|r| r.done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_app::Lab;

    #[test]
    fn demo_scenes_by_keys_and_game_scenes_left_to_the_host() {
        let lab = SandboxLab::default();
        assert_eq!(lab.scene_for_key(KeyCode::Digit1), Some(DemoScene::Vector));
        assert_eq!(lab.scene_for_key(KeyCode::KeyH), Some(DemoScene::Lab));
        // «Из файла» и «3D» — сцены игры: их клавиши у хозяина.
        assert_eq!(lab.scene_for_key(KeyCode::KeyN), None);
        assert_eq!(lab.scene_for_key(KeyCode::KeyI), None);
        assert!(!lab.bench_running());
        assert_eq!(lab.bench_text(), None);
    }
}
