//! Поле «Акустика» (Зф.4): у сцены и у зоны предмета — заготовка списком (комната, зал,
//! пещера, под водой) и доля эха числом. Записывается тем же текстом, что читает файл
//! сцены (`AcousticsDesc::text`): `"cave"` или `(like: "hall", echo: 0.5)`.

use egui::Ui;
use reyvec_scene::{AcousticsDesc, AcousticsFields};

/// Заготовки акустики и их названия.
pub(crate) const PLACES: [(&str, &str); 5] = [
    ("open", "открыто"),
    ("room", "комната"),
    ("hall", "зал"),
    ("cave", "пещера"),
    ("underwater", "под водой"),
];

/// Имя заготовки, на которой стоит описание.
pub(crate) fn place_of(d: &AcousticsDesc) -> &str {
    let name = match d {
        AcousticsDesc::Preset(n) => n.as_str(),
        AcousticsDesc::Custom(f) => f.like.as_deref().unwrap_or("open"),
    };
    // Имя могли написать по-русски: показываем по заготовке, которой оно равно.
    PLACES
        .iter()
        .find(|(id, label)| *id == name || *label == name)
        .map_or(name, |(id, _)| id)
}

fn label_of(place: &str) -> &str {
    PLACES
        .iter()
        .find(|(id, _)| *id == place)
        .map_or(place, |(_, l)| l)
}

/// Другая заготовка: свои числа (эхо и прочие) остаются.
pub(crate) fn with_place(d: Option<&AcousticsDesc>, place: &str) -> AcousticsDesc {
    match d {
        Some(AcousticsDesc::Custom(f)) => AcousticsDesc::Custom(AcousticsFields {
            like: Some(place.into()),
            ..f.clone()
        }),
        _ => AcousticsDesc::Preset(place.into()),
    }
}

/// Своя доля эха поверх заготовки.
pub(crate) fn with_echo(d: &AcousticsDesc, echo: f32) -> AcousticsDesc {
    let mut f = match d {
        AcousticsDesc::Custom(f) => f.clone(),
        AcousticsDesc::Preset(n) => AcousticsFields {
            like: Some(n.clone()),
            ..Default::default()
        },
    };
    f.echo = Some(echo.clamp(0.0, 1.0));
    AcousticsDesc::Custom(f)
}

/// Что поменяли в поле.
pub(crate) enum Picked {
    /// Новое описание; `commit` — правка готова (ползунок отпустили).
    Set(AcousticsDesc, bool),
    /// «Как у уровня» (только у зоны): поле убрать.
    Clear,
}

/// Список заготовок и ползунок эха. `none` — подпись пустого значения: у зоны «как у
/// уровня» (его можно выбрать), у сцены `None` (пусто значит «открыто»).
pub(crate) fn field(
    ui: &mut Ui,
    id: &str,
    now: Option<&AcousticsDesc>,
    none: Option<&str>,
    editing: bool,
) -> Option<Picked> {
    let mut out = None;
    ui.add_enabled_ui(editing, |ui| {
        ui.horizontal(|ui| {
            let shown = match (now, none) {
                (Some(d), _) => label_of(place_of(d)).to_owned(),
                (None, Some(n)) => n.to_owned(),
                (None, None) => label_of("open").to_owned(),
            };
            crate::editor::widgets::combo(("акустика", id))
                .selected_text(shown)
                .width(130.0)
                .show_ui(ui, |ui| {
                    if let Some(n) = none
                        && ui.selectable_label(now.is_none(), n).clicked()
                        && now.is_some()
                    {
                        out = Some(Picked::Clear);
                    }
                    for (place, label) in PLACES {
                        let on = now.is_some_and(|d| place_of(d) == place);
                        if ui.selectable_label(on, label).clicked() && !on {
                            out = Some(Picked::Set(with_place(now, place), true));
                        }
                    }
                });
            if let Some(d) = now
                && let Ok(a) = d.resolve()
            {
                let mut echo = a.echo;
                let r = ui
                    .add(egui::Slider::new(&mut echo, 0.0..=1.0).text("эхо"))
                    .on_hover_text("Сколько эха слышно: 0 — сухо, 1 — одно эхо");
                if r.changed() || r.drag_stopped() {
                    let commit = r.drag_stopped() || !r.dragged();
                    out = Some(Picked::Set(with_echo(d, echo), commit));
                }
            }
        });
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_echo_keep_the_rest() {
        let cave = AcousticsDesc::Preset("пещера".into());
        assert_eq!(place_of(&cave), "cave");
        let d = with_echo(&with_place(Some(&cave), "hall"), 0.7);
        assert_eq!(d.text(), r#"(like: "hall", echo: 0.7)"#);
        let back = with_place(Some(&d), "room");
        assert_eq!(back.text(), r#"(like: "room", echo: 0.7)"#);
        assert!((back.resolve().unwrap().echo - 0.7).abs() < 1e-6);
        assert_eq!(with_place(None, "cave").text(), "\"cave\"");
    }
}
