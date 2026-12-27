//! Строки счётчиков панели: по функции на службу (физика, вода, земля, скрипты, звук,
//! частицы, герой, ввод, загрузка, память, отсев), шаг Д.7а.

#[allow(unused_imports)]
use super::*;

/// Строка «Физика»: тела, сочленения, мягкие тела и время шага Rapier.
pub(super) fn physics_text(p: &reyvec_scene::game::physics::PhysicsStats) -> String {
    format!(
        "Физика: тел {} (спят {}), сочленений {} (порвано {}), мягких {} (частиц {}), шаг {:.2} мс",
        p.bodies, p.sleeping, p.joints, p.broken, p.soft, p.particles, p.step_ms
    )
}

/// Строка «Вода» (10.5): водоёмы, клетки и сколько из них не спит, время шага.
pub(super) fn water_text(w: &reyvec_scene::WaterInfo) -> String {
    format!(
        "Вода: водоёмов {}, клеток {} (не спят {}), шаг {:.2} мс",
        w.bodies, w.cells, w.awake, w.step_ms
    )
}

/// Строка «Земля» (10.7): клетки, куски, перестройки после копания.
pub(super) fn earth_text(e: &reyvec_scene::EarthInfo) -> String {
    format!(
        "Земля: клеток {}, кусков {}, перестроено {} (последняя {:.2} мс)",
        e.cells, e.chunks, e.rebuilt, e.rebuild_ms
    )
}

/// Строка «Скрипты»: файлы, предметы, правки на лету.
pub(super) fn scripts_text(s: &reyvec_scene::ScriptInfo) -> String {
    format!(
        "Скрипты Luau: файлов {}, предметов {}, шаг {:.2} мс, перечитано после правки {}, память {:.1} МБ",
        s.files,
        s.actors,
        s.step_ms,
        s.reloads,
        s.memory as f64 / (1024.0 * 1024.0)
    )
}

/// Строка «Герой»: где стоит, скорость, идёт ли камера.
pub(super) fn audio_text(a: &reyvec_audio::AudioStats) -> String {
    match (&a.device, &a.error) {
        (Some(device), _) => {
            let loaded = match a.load_ms {
                Some(ms) => format!("звуки собраны за {ms:.0} мс"),
                None => "звуки собираются".into(),
            };
            let mut text = format!("Звук: {device}; {loaded}, сыграно {}", a.played);
            if a.files > 0 {
                text += &format!(", файлов {}", a.files);
            }
            // Музыка из файла (Зв.3): какой файл просит уровень.
            if let Some(m) = &a.music_file {
                let name = std::path::Path::new(m)
                    .file_name()
                    .map_or_else(|| m.clone(), |n| n.to_string_lossy().into_owned());
                text += &format!(", музыка {name}");
            }
            // Голос реплики (Зв.5): какой файл просит разговор.
            if let Some(v) = &a.voice_file {
                let name = std::path::Path::new(v)
                    .file_name()
                    .map_or_else(|| v.clone(), |n| n.to_string_lossy().into_owned());
                text += &format!(", голос {name}");
            }
            // Акустика места (Зф.1): видно, когда звуки не «как есть».
            let ac = a.acoustics;
            if !ac.is_dry() {
                text += &format!(
                    "; эхо {:.0}% (помещение {:.0} м, {:.1} с)",
                    ac.echo * 100.0,
                    ac.room,
                    ac.time
                );
                if ac.muffle > 0.0 {
                    text += &format!(", глухо {:.0}%", ac.muffle * 100.0);
                }
            }
            // Шины громкости (Зв.2): видно, когда хоть одна не на полную.
            if a.buses.iter().any(|v| *v < 1.0) {
                let [sfx, music, voice] = a.buses.map(|v| (v * 100.0).round());
                text += &format!("; громкость: звуки {sfx}%, музыка {music}%, голос {voice}%");
            }
            // Файл звука не прочитался (Зв.1): причина здесь же.
            if let Some(e) = &a.file_error {
                text += &format!("\nЗвук из файла: {e}");
            }
            text
        }
        (None, Some(e)) => format!("Звука нет: {e}"),
        (None, None) => "Звука нет".into(),
    }
}

pub(super) fn particles_text(p: &reyvec_gpu::ParticleStats) -> String {
    let mut text = format!("Частицы: {} в работе", p.live);
    if p.dropped > 0 {
        text.push_str(&format!(", не влезло {}", p.dropped));
    }
    if p.obstacles > 0 {
        text.push_str(&format!(", препятствий {}", p.obstacles));
    }
    if p.obstacles_dropped > 0 {
        text.push_str(&format!(" (не влезло {})", p.obstacles_dropped));
    }
    text
}

pub(super) fn player_text(p: &reyvec_scene::PlayerView, follow: bool) -> String {
    let state = if p.striking {
        "бьёт"
    } else if p.hanging {
        "висит на краю (вверх — забраться)"
    } else if p.on_ground {
        "на земле"
    } else {
        "в воздухе"
    };
    let speed = p.vel[0].hypot(p.vel[1]);
    let camera = if follow {
        "камера за героем"
    } else {
        "камера свободна (R — за героем)"
    };
    let anim = if p.anim.is_empty() {
        String::new()
    } else {
        format!(" ({})", p.anim)
    };
    format!(
        "Герой: {state}{anim}, здоровье {}/{}, x {:.2} y {:.2}, скорость {speed:.2}; {camera}; \
         твёрдых {}; ударов {}, попаданий {} (клавиши: Esc → Управление)",
        p.hp, p.max_hp, p.at[0], p.at[1], p.solids, p.swings, p.hits
    )
}

/// Строка «Ввод»: задержки от нажатия и геймпад (6.3).
pub(super) fn input_text(p: &reyvec_gpu::PlayerStats, gamepad: Option<&str>) -> String {
    let delays = match (p.input_ms, p.frame_ms) {
        (Some(logic), Some(frame)) => {
            format!("нажатие → логика {logic:.1} мс, → кадр {frame:.1} мс")
        }
        (Some(logic), None) => format!("нажатие → логика {logic:.1} мс"),
        _ => "нажми стрелку или пробел".to_string(),
    };
    let pad = gamepad.map_or_else(
        || "геймпада нет".to_string(),
        |name| format!("геймпад: {name}"),
    );
    format!("Ввод: {delays}; {pad}")
}

/// Строка «Загрузка» сцены «из файла».
pub(super) fn loading_text(stats: &reyvec_gpu::LoadStats) -> String {
    let mut text = if stats.background {
        "Загрузка: свой поток".to_string()
    } else {
        "Загрузка: в кадре".to_string()
    };
    if stats.pending > 0 {
        text += &format!(", в работе {}", stats.pending);
    }
    if let Some(last) = &stats.last {
        text += &format!(", последняя — {} ({} фигур): ", last.what, last.shapes);
        if last.background_ms > 0.0 {
            text += &format!(
                "в фоне {:.1} мс, в кадре {:.2} мс",
                last.background_ms, last.frame_ms
            );
        } else {
            text += &format!("в кадре {:.1} мс", last.frame_ms);
        }
    }
    text
}

/// Строка «Фигуры» сцены «из файла» (5.5б): сколько фигур живо и удалено, сколько места
/// на видеокарте и сколько из него дыры от удалённых.
pub(super) fn memory_text(m: &reyvec_gpu::ShapeMemory) -> String {
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    let mut text = format!(
        "Фигуры: в наборе {}, удалено {}; на видеокарте {:.1} МБ, из них дыры {:.1} МБ",
        m.live,
        m.removed,
        mb(m.gpu.used),
        mb(m.gpu.garbage)
    );
    if m.gpu.compacting {
        text += ", переписываю без дыр";
    }
    if m.gpu.compactions > 0 {
        text += &format!(" (переписано {} раз)", m.gpu.compactions);
    }
    text
}

/// Строка «Свет» (5.5в): сколько источников и SDF-объектов в сцене и сколько из них ушло
/// в кадр (остальные за экраном или не влезли в пределы видеокарты).
pub(super) fn cull_text(c: &reyvec_gpu::CullStats) -> String {
    let part = |total: usize, drawn: usize, over: usize| {
        let mut t = format!("в сцене {total}, в кадре {drawn}");
        if over > 0 {
            t += &format!(" (ещё {over} на экране не влезли)");
        }
        t
    };
    format!(
        "Свет: {}; SDF-объекты: {}",
        part(c.lights, c.lights_drawn, c.lights_over),
        part(c.objects, c.objects_drawn, c.objects_over)
    )
}

/// Приближение для панели: «2.5», «0.25», «128».
pub(super) fn zoom_text(zoom: f64) -> String {
    if zoom >= 10.0 {
        format!("{zoom:.0}")
    } else if zoom >= 1.0 {
        format!("{zoom:.1}")
    } else {
        format!("{zoom:.2}")
    }
}

/// Подпись размера картинки замера фильтра (опыт Р4).
pub(super) fn bench_size(k: usize) -> String {
    let (w, h) = reyvec_gpu::BENCH_SIZES[k.min(reyvec_gpu::BENCH_SIZES.len() - 1)];
    format!("{w}×{h}")
}

/// Строка сетки отсева и отсева по взгляду объёмного кадра (сцена «3D» и 2.5D-вид).
pub(super) fn grid_text(info: &PanelInfo) -> String {
    let grid = match (info.space_culling, info.space_grid) {
        (false, _) => "сетка отсева выключена (culling: false)".to_string(),
        (true, None) => "сетка отсева включена".to_string(),
        (true, Some(g)) => {
            let fine = g.fine.map_or(String::new(), |(cell, d)| {
                format!(
                    "; мелкая сетка в тесной части: клетка {cell:.2} м, {}×{}×{}",
                    d[0], d[1], d[2]
                )
            });
            format!(
                "сетка отсева: клетка {:.2} м, {}×{}×{}, в списке клетки в среднем {:.1}, \
                 не больше {}{fine}",
                g.cell, g.dims[0], g.dims[1], g.dims[2], g.mean_list, g.max_list
            )
        }
    };
    match info.space_in_view {
        Some((kept, total)) => format!("{grid}, в кадре {kept} из {total}"),
        None => format!("{grid}, отсев по взгляду выключен (view_culling: false)"),
    }
}

/// Строка поля уровня (7.18в); `None` — способ рисовать не «поле».
pub(super) fn level_field_text(status: LevelFieldStatus) -> Option<String> {
    Some(match status {
        LevelFieldStatus::Off => return None,
        LevelFieldStatus::Baking { reason } => {
            format!("Поле уровня: печётся ({reason}), пока кадр как у SDF")
        }
        LevelFieldStatus::Ready {
            size,
            cell,
            plates,
            solids,
            shapes,
            bake_ms,
            megabytes,
            patched,
            rebaking,
        } => {
            let mut text = format!(
                "Поле уровня: {}×{} по {:.0} см ({megabytes:.0} МБ), в нём плит {plates} и \
                 брусков {solids}, формами {shapes}; пеклось {bake_ms:.0} мс",
                size.0,
                size.1,
                cell * 100.0
            );
            if let Some(p) = patched {
                text += &format!(
                    "; перепечено на месте: кусков {}, точек {}, {:.2} мс",
                    p.pieces, p.points, p.ms
                );
            }
            if rebaking {
                text += "; печётся целиком заново в фоне";
            }
            text
        }
        LevelFieldStatus::Failed(reason) => format!("Поле уровня: нет ({reason}), кадр как у SDF"),
    })
}
