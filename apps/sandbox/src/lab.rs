//! Опыты песочницы (шаг Д.7б): демо-сцены этапов 2–4 по клавишам и сравнение поля
//! расстояний (7.10). Хозяин окна (`reyvec-app`) спрашивает их через [`reyvec_app::Lab`];
//! игра без песочницы этих клавиш и замеров не знает.

use reyvec_app::{DemoScene, KeyCode, WindowRenderer};

use crate::field_bench::{FieldBench, Step};

/// Опыты песочницы.
#[derive(Default)]
pub struct SandboxLab {
    /// Идущее сравнение поля.
    bench: Option<FieldBench>,
    /// Итог последнего сравнения (для панели).
    report: Option<String>,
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
        self.bench.as_ref().map(|b| b.time)
    }

    fn bench_text(&self) -> Option<String> {
        self.bench
            .as_ref()
            .map(FieldBench::status)
            .or_else(|| self.report.clone())
    }

    fn bench_running(&self) -> bool {
        self.bench.is_some()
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
