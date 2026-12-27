//! Счётчики сцены «3D» на панели: лучи по проходам, края, время подготовки (Д.7а).

#[allow(unused_imports)]
use super::*;

/// Счётчики объёмного кадра (7.18б): пиксели края, время процессора, размер данных сцены;
/// у пределов — жёлтым с 75 %, красным при нарушении (раньше о нём писал только журнал).
/// Раздел «Лучи 3D (счётчики)»: таблица по проходам, пока включены счётчики (7.18д2).
pub(super) fn ray_count_section(ui: &mut egui::Ui, s: &reyvec_gpu::SpaceStats, counting: bool) {
    if s.rays.is_none() && !counting {
        return;
    }
    section(ui, "Лучи 3D (счётчики)", true, |ui| {
        match &s.rays {
            Some(rays) => {
                let lines = ray_count_lines(rays);
                let response = ui.label(mono(lines.join("\n")));
                response.on_hover_text(
                    "Лучей — сколько лучей пустил проход за кадр (у «грубо» — квадратов 8×8, у \
                     «углов» — точек). Шаг/луч — шагов на луч (у «углов» — проб на точку). \
                     Сцена/луч — вычислений сцены на луч, в скобках из них для нормали. \
                     Объект, форма, поле — на одно вычисление сцены: сколько объектов проверено \
                     по шару-границе, у скольких посчитана сама форма и сколько раз прочитано \
                     поле слоя. «Края: тени» — тени и затенение в углах пикселей края вместе",
                );
            }
            None if counting => {
                ui.label(mono("Лучи 3D: счётчики ждут кадра".to_string()));
            }
            None => {}
        }
        if let Some(k) = &s.edge_kinds {
            ui.label(mono(edge_kind_lines(k).join("\n"))).on_hover_text(
                "Почему пиксель попал в края (8.11а): у моделей расходятся образцы полигонов, \
                 у соседа небо, другой материал, резко другая нормаль (ребро коробки или \
                 силуэт) или разрыв по глубине (силуэт на фоне). «Почти не видно» — цвет \
                 пикселя и соседа за краем на экране отличается не больше чем на 2 или 8 \
                 ступеней из 255: сглаживание там глазу почти незаметно",
            );
        }
    });
}

/// Строки «Края 3D по причине» (8.11а): доли от всех пикселей края.
pub(super) fn edge_kind_lines(k: &reyvec_gpu::EdgeCounts) -> Vec<String> {
    let share = |n: u64| {
        if k.pixels == 0 {
            0.0
        } else {
            n as f64 * 100.0 / k.pixels as f64
        }
    };
    vec![
        format!("Края 3D по причине ({}):", amount(k.pixels)),
        format!(
            "  модели {:.0} %, небо {:.0} %, материал {:.0} %, нормаль {:.0} %, глубина {:.0} %",
            share(k.mesh),
            share(k.sky),
            share(k.material),
            share(k.normal),
            share(k.depth)
        ),
        format!(
            "  почти не видно: до 2/255 {:.0} %, до 8/255 {:.0} %",
            share(k.faint2),
            share(k.faint8)
        ),
    ]
}

pub(super) fn space_stats_lines(ui: &mut egui::Ui, s: &reyvec_gpu::SpaceStats) {
    let red = Color32::from_rgb(255, 90, 80);
    let edges = match s.edge_pixels {
        Some(n) => {
            let share = if s.pixels > 0 {
                f64::from(n) / f64::from(s.pixels) * 100.0
            } else {
                0.0
            };
            let tail = if n > reyvec_gpu::MAX_EDGE_PIXELS {
                format!(
                    ", в список вошло {}, остальные одним лучом",
                    reyvec_gpu::MAX_EDGE_PIXELS
                )
            } else {
                String::new()
            };
            let exact = s
                .edge_unreliable
                .map_or_else(String::new, |u| format!(", с точными тенями {u}"));
            let pairs = s
                .edge_pairs
                .filter(|&p| p > 0)
                .map_or_else(String::new, |p| format!(", с двумя лучами {p}"));
            format!("Края 3D: {n} пикселей ({share:.1} % кадра 3D){exact}{pairs}{tail}")
        }
        None => "Края 3D: число пикселей неизвестно (сглаживание выключено)".to_string(),
    };
    ui.label(mono(edges));
    let f = &s.frame;
    ui.label(mono(format!(
        "Кадр 3D до отсева: предметов {}, движется {}, моделей {} частей ({} граней), \
         заменителей для теней {}",
        f.shapes, s.moving, f.mesh_parts, f.triangles, f.proxies
    )));
    if let Some(c) = s.model_clusters {
        ui.label(mono(format!(
            "Кусочки моделей: нарисовано {} из {} проверенных ({:.0} %), треугольников {}",
            c.seen,
            c.checked,
            f64::from(c.seen) * 100.0 / f64::from(c.checked.max(1)),
            c.triangles
        )))
        .on_hover_text(format!(
            "Модели из файлов нарезаны на кусочки до 124 треугольников (всего у разных \
             моделей сцены {}). Видеокарта сама выбрасывает кусочки вне кадра и \
             повёрнутые к камере спиной; «проверенные» — кусочки мест, видимых хотя бы \
             краем",
            c.total
        ));
        if c.occlusion {
            ui.label(mono(format!(
                "  закрыто другими: {} ({:.0} % проверенных)",
                c.hidden,
                f64::from(c.hidden) * 100.0 / f64::from(c.checked.max(1))
            )))
            .on_hover_text(
                "Кусочки в кадре, но целиком за уже нарисованными моделями: их не \
                 рисовали (флажок «Отсев закрытых моделей»)",
            );
        }
    }
    if let Some((dirty, total)) = s.shadow_tiles {
        ui.label(mono(format!(
            "Тени из прошлого кадра: пересчитано квадратов {dirty} из {total} ({:.0} %)",
            f64::from(dirty) * 100.0 / f64::from(total.max(1))
        )));
    }
    if let Some((unique, triangles)) = s.shape_meshes {
        ui.label(mono(format!(
            "Сетки из форм (для режима «треугольники»): разных {unique}, треугольников {triangles}"
        )));
    }
    ui.label(
        mono(format!(
            "Процессор: сборка форм 3D {:.2} мс, отсев, упаковка и запись {:.2} мс \
             (бюджет {CPU_BUDGET_MS} мс)",
            s.build_ms, s.pack_ms
        ))
        .color(budget_color(s.build_ms + s.pack_ms, CPU_BUDGET_MS)),
    );
    let (max_objects, max_words) = (reyvec_gpu::MAX_SCENE_OBJECTS, reyvec_gpu::MAX_SCENE_WORDS);
    let share = (f64::from(s.objects) / max_objects as f64).max(s.words as f64 / max_words as f64);
    ui.label(
        mono(format!(
            "Данные сцены 3D: объектов {} из {max_objects}, слов {} из {max_words} ({:.2} МБ из 8)",
            s.objects,
            s.words,
            s.words as f64 * 4.0 / (1024.0 * 1024.0)
        ))
        .color(budget_color(share, 1.0)),
    );
    if s.dropped > 0 {
        ui.label(
            mono(format!(
                "Объектов больше предела {max_objects}: {} не рисуются",
                s.dropped
            ))
            .color(red),
        );
    }
    if let Some(needed) = s.overflow {
        ui.label(
            mono(format!(
                "Сцена 3D не поместилась в буфер: нужно {needed} слов из {max_words}, рисуется пустой"
            ))
            .color(red),
        );
    }
}

/// Число для таблицы счётчиков: «930», «32.4 тыс.», «2.07 млн».
pub(super) fn amount(n: u64) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    // Три значащие цифры; единица — по уже округлённому числу (999 600 — «1.00 млн»).
    let mut v = n as f64 / 1e3;
    for unit in ["тыс.", "млн", "млрд"] {
        let digits = if v >= 99.95 {
            0
        } else if v >= 9.995 {
            1
        } else {
            2
        };
        let rounded = format!("{v:.digits$}");
        if unit == "млрд" || rounded.parse::<f64>().unwrap_or(v) < 1000.0 {
            return format!("{rounded} {unit}");
        }
        v /= 1e3;
    }
    unreachable!("последняя единица возвращается всегда")
}

/// Таблица счётчиков лучей 3D по проходам (7.18д2).
pub(super) fn ray_count_lines(
    rays: &[reyvec_gpu::RayCounts; reyvec_gpu::RAY_PASSES],
) -> Vec<String> {
    let per = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 / b as f64 };
    let mut lines = vec![
        "Лучи 3D за кадр (счётчики)".to_string(),
        format!(
            "  {:<11}{:>11}{:>8}{:>15}{:>7}{:>6}{:>6}{:>6}",
            "проход", "лучей", "шаг/луч", "сцена/луч", "объект", "форма", "прим", "поле"
        ),
    ];
    for (name, c) in reyvec_gpu::RAY_PASS_NAMES.iter().zip(rays) {
        let scene = if c.normal > 0 {
            format!("{:.1} ({:.1})", per(c.scene, c.rays), per(c.normal, c.rays))
        } else {
            format!("{:.1}", per(c.scene, c.rays))
        };
        lines.push(format!(
            "  {name:<11}{:>11}{:>8.1}{scene:>15}{:>7.1}{:>6.1}{:>6.1}{:>6.2}",
            amount(c.rays),
            per(c.steps, c.rays),
            per(c.objects, c.scene),
            per(c.forms, c.scene),
            per(c.prims, c.scene),
            per(c.field, c.scene),
        ));
    }
    let total = |f: fn(&reyvec_gpu::RayCounts) -> u64| rays.iter().map(f).sum::<u64>();
    lines.push(format!(
        "  всего: сцена {}, форм {}, примитивов {}, поле {}, материал {}",
        amount(total(|c| c.scene)),
        amount(total(|c| c.forms)),
        amount(total(|c| c.prims)),
        amount(total(|c| c.field)),
        amount(total(|c| c.material)),
    ));
    lines
}
