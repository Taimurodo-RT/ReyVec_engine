//! Ручки звука по рецепту (Зф.4, `docs/roadmap/zvuk-i-proekt.md`): у выбранного файла
//! `.rsound` справа — общая громкость и длина, у каждого слоя волна, высота (можно
//! скольжением «от и до»), вступление, нарастание и затухание, громкость, фильтр и
//! перегруз; «+ Слой», «Убрать» у слоя и «Послушать».
//!
//! Как у ручек рецепта модели (`recipe.rs`): пока ползунок тянут, правка живёт в
//! черновике (`Explorer::sound_draft`); отпустили — файл пишется (комментарии в начале
//! остаются) и звук сразу играет заново, чтобы правку было слышно. Игра, которая уже
//! идёт, берёт новый звук со следующего раза (движок сверяет время изменения файла).

use std::sync::Arc;

use reyvec_app::for_editor::sound_recipe::{
    self, Envelope, Filter, FilterKind, Layer, Recipe, Sweep, Wave,
};

use super::*;
use crate::editor::convert::Pcm;

/// Ширина подписи ручки: как у строк свойств (`fact`).
const LABEL: f32 = 110.0;
/// Частота, с которой редактор собирает звук для прослушивания.
pub(super) const RATE: u32 = 48_000;

/// Это файл звука по рецепту.
pub(super) fn is_sound_recipe(name: &str) -> bool {
    sound_recipe::is_recipe(Path::new(name))
}

/// Отсчёты рецепта для прослушивания и картинки звука.
pub(super) fn pcm_of(r: &Recipe) -> Pcm {
    Pcm {
        rate: RATE,
        channels: 1,
        data: r.render(RATE),
    }
}

impl Explorer {
    /// Ручки выбранного звука по рецепту.
    pub(super) fn sound_knobs(&mut self, ui: &mut Ui, item: &Item) {
        if item.folder || !is_sound_recipe(&item.name) {
            return;
        }
        ui.add_space(GAP_M);
        ui.label(RichText::new("Звук по рецепту").color(TEXT).strong());
        let text = match std::fs::read_to_string(&item.path) {
            Ok(t) => t,
            Err(e) => {
                ui.label(RichText::new(format!("Файл не читается: {e}")).color(WARN));
                return;
            }
        };
        let saved = match Recipe::parse(&text) {
            Ok(r) => r,
            Err(e) => {
                ui.label(
                    RichText::new(format!(
                        "Рецепт не читается: {e}. Исправьте файл в Блокноте."
                    ))
                    .color(WARN),
                );
                return;
            }
        };
        let mut r = match &self.sound_draft {
            Some((p, r)) if p == &item.path => r.clone(),
            _ => saved.clone(),
        };
        let mut knob = Knob::default();
        let mut listen = false;
        ui.horizontal(|ui| {
            if ui
                .button("Послушать")
                .on_hover_text("Собрать звук и сыграть")
                .clicked()
            {
                listen = true;
            }
            ui.label(RichText::new(format!("{:.2} с", r.seconds())).color(MUTED));
        });
        row(
            ui,
            "Громкость",
            "Громкость всего звука",
            |ui| {
                knob.take(ui.add(egui::Slider::new(&mut r.volume, 0.0..=2.0)));
            },
        );
        row(
            ui,
            "Длина",
            "Без флажка — пока не затихнет последний слой",
            |ui| {
                let mut fixed = r.length.is_some();
                if knob.take(ui.checkbox(&mut fixed, "")) {
                    r.length = fixed.then(|| r.seconds().max(0.05));
                }
                if let Some(l) = &mut r.length {
                    knob.take(
                        ui.add(egui::Slider::new(l, 0.05..=sound_recipe::MAX_SECONDS).suffix(" с")),
                    );
                }
            },
        );
        let mut remove = None;
        let many = r.layers.len() > 1;
        for (i, layer) in r.layers.iter_mut().enumerate() {
            ui.add_space(GAP_S);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Слой {}", i + 1)).color(TEXT));
                if many
                    && ui
                        .button("Убрать")
                        .on_hover_text("Убрать этот слой")
                        .clicked()
                {
                    remove = Some(i);
                }
            });
            layer_knobs(ui, i, layer, &mut knob);
        }
        if let Some(i) = remove {
            r.layers.remove(i);
            knob.commit = true;
        }
        if ui
            .button("+ Слой")
            .on_hover_text("Добавить ещё одну волну: слои звучат вместе")
            .clicked()
        {
            r.layers.push(Layer::new(Wave::Sine));
            knob.commit = true;
        }
        if listen {
            self.play_recipe(&r);
        }
        if r == saved {
            self.sound_draft = None;
            return;
        }
        if !knob.commit {
            self.sound_draft = Some((item.path.clone(), r));
            return;
        }
        self.sound_draft = None;
        if let Err(e) = r.checked() {
            self.say(format!("Звук не записан: {e}"), true);
            return;
        }
        match crate::editor::disk::write(&item.path, r.text(&text)) {
            Ok(()) => {
                self.play_recipe(&r);
                self.out.push(Out::FilesChanged);
            }
            Err(e) => self.say(format!("Звук не записан: {e}"), true),
        }
    }

    /// Собрать рецепт и сыграть с начала.
    fn play_recipe(&mut self, r: &Recipe) {
        if r.checked().is_ok() {
            self.look.player.play(Arc::new(pcm_of(r)), 0.0);
        }
    }
}

/// Ручки одного слоя.
fn layer_knobs(ui: &mut Ui, i: usize, l: &mut Layer, knob: &mut Knob) {
    row(
        ui,
        "Волна",
        "Тон, пила, квадрат — звук с высотой; шумы — без",
        |ui| {
            let before = l.wave;
            crate::editor::widgets::combo(("звук-волна", i))
                .selected_text(l.wave.label())
                .show_ui(ui, |ui| {
                    for w in Wave::ALL {
                        ui.selectable_value(&mut l.wave, w, w.label());
                    }
                });
            if l.wave != before {
                knob.commit = true;
            }
        },
    );
    if l.wave.tuned() {
        let (mut a, mut b) = l.pitch.ends();
        row(
            ui,
            "Высота",
            "Гц: от и до за время слоя (одинаковые — ровно)",
            |ui| {
                let c1 = knob.take(ui.add(hz(&mut a)));
                ui.label("→");
                let c2 = knob.take(ui.add(hz(&mut b)));
                if c1 && !c2 && l.pitch.ends().0 == l.pitch.ends().1 {
                    // Ровный тон: тянут одно число — двигается весь.
                    b = a;
                }
            },
        );
        l.pitch = Sweep::between(a, b);
    }
    row(
        ui,
        "Вступает",
        "С какой секунды слой звучит",
        |ui| {
            knob.take(ui.add(seconds(&mut l.start, 5.0)));
        },
    );
    let e: &mut Envelope = &mut l.envelope;
    row(
        ui,
        "Нарастает",
        "За сколько секунд слой набирает громкость",
        |ui| {
            knob.take(ui.add(seconds(&mut e.attack, 2.0)));
        },
    );
    row(
        ui,
        "Держится",
        "Сколько секунд в полную силу",
        |ui| {
            knob.take(ui.add(seconds(&mut e.hold, 10.0)));
        },
    );
    row(
        ui,
        "Гаснет",
        "За сколько секунд слой затихает",
        |ui| {
            knob.take(ui.add(seconds(&mut e.release, 10.0)));
        },
    );
    row(
        ui,
        "Громкость",
        "Громкость слоя",
        |ui| {
            knob.take(ui.add(egui::Slider::new(&mut l.volume, 0.0..=2.0)));
        },
    );
    row(
        ui,
        "Фильтр",
        "Убрать часть частот: глуше, звонче или «в трубу»",
        |ui| {
            let before = l.filter.map(|f| f.kind);
            let mut kind = before;
            crate::editor::widgets::combo(("звук-фильтр", i))
                .selected_text(kind.map_or("нет", FilterKind::label))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut kind, None, "нет");
                    for k in FilterKind::ALL {
                        ui.selectable_value(&mut kind, Some(k), k.label());
                    }
                });
            if kind != before {
                l.filter = kind.map(|kind| Filter {
                    kind,
                    hz: l.filter.map_or(Sweep::Fixed(1000.0), |f| f.hz),
                    q: l.filter.map_or(0.7, |f| f.q),
                });
                knob.commit = true;
            }
        },
    );
    if let Some(f) = &mut l.filter {
        let (mut a, mut b) = f.hz.ends();
        row(
            ui,
            "Срез",
            "Гц: где фильтр режет, от и до за время слоя",
            |ui| {
                knob.take(ui.add(hz(&mut a)));
                ui.label("→");
                knob.take(ui.add(hz(&mut b)));
            },
        );
        f.hz = Sweep::between(a, b);
        row(
            ui,
            "Острота",
            "Чем больше, тем сильнее звенит на срезе",
            |ui| {
                knob.take(ui.add(egui::Slider::new(&mut f.q, 0.1..=10.0).logarithmic(true)));
            },
        );
    }
    row(
        ui,
        "Перегруз",
        "Грязнее и громче",
        |ui| {
            knob.take(ui.add(egui::Slider::new(&mut l.drive, 0.0..=1.0)));
        },
    );
}

fn hz(v: &mut f32) -> egui::DragValue<'_> {
    egui::DragValue::new(v)
        .range(20.0..=20_000.0)
        .speed(5.0)
        .suffix(" Гц")
}

fn seconds(v: &mut f32, max: f32) -> egui::DragValue<'_> {
    egui::DragValue::new(v)
        .range(0.0..=max)
        .speed(0.005)
        .max_decimals(3)
        .suffix(" с")
}

/// Что сделали с ручками в этом кадре.
#[derive(Default)]
struct Knob {
    /// Записать файл: ползунок отпустили, щёлкнули флажок или выбрали вариант.
    commit: bool,
}

impl Knob {
    /// Учитывает ответ поля; `true` — значение поменялось.
    fn take(&mut self, r: egui::Response) -> bool {
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            self.commit = true;
        }
        r.changed()
    }
}

/// Строка ручки: подпись (с подсказкой) и поле.
fn row(ui: &mut Ui, name: &str, hint: &str, field: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(LABEL, 18.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(LABEL);
                ui.label(RichText::new(name).color(MUTED))
                    .on_hover_text(hint);
            },
        );
        field(ui);
    });
}
