//! Панель справа: выбор сцены и настройки мышкой, по разделу на службу (Д.7а).

#[allow(unused_imports)]
use super::*;

/// Кнопки файлов сцен «3D» папки (I — сцена «3D» с текущим файлом).
pub(super) fn space_file_buttons(
    ui: &mut egui::Ui,
    info: &PanelInfo,
    actions: &mut Vec<PanelAction>,
) {
    for (i, name) in info.space_files.iter().enumerate() {
        let on = info.scene_id == DemoScene::Space && info.space_file_now == Some(i);
        let text = if info.space_file_now == Some(i) {
            format!("{name} (I)")
        } else {
            name.clone()
        };
        if ui.selectable_label(on, text).clicked() {
            actions.push(PanelAction::SpaceFile(i));
        }
    }
}

/// Панель справа: выбор сцены и настройки мышкой. Нажатое попадает в `actions`.
pub(super) fn controls(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    egui::CollapsingHeader::new(
        RichText::new(format!("Сцена: {}", info.scene_id.title())).strong(),
    )
    .id_salt("сцены")
    .default_open(true)
    .show(ui, |ui| {
        for (stage, scenes) in SCENES {
            ui.label(RichText::new(*stage).weak());
            // Сцены этапа в строку с переносом: список вдвое короче.
            ui.horizontal_wrapped(|ui| {
                for (scene, key) in *scenes {
                    // Сцена «3D» с файлами — кнопкой на каждый файл ниже.
                    if *scene == DemoScene::Space && !info.space_files.is_empty() {
                        continue;
                    }
                    let text = format!("{} ({key})", scene.title());
                    if ui.selectable_label(info.scene_id == *scene, text).clicked() {
                        actions.push(PanelAction::Scene(*scene));
                    }
                }
                if scenes.iter().any(|(scene, _)| *scene == DemoScene::Space) {
                    space_file_buttons(ui, info, actions);
                }
            });
        }
    });
    section(ui, "Картинка", true, |ui| {
        picture(ui, info, actions)
    });
    if info.scene_id == DemoScene::File || info.audio.is_some() || info.particles.is_some() {
        section(ui, "Уровень, звук, частицы", true, |ui| {
            level_sound(ui, info, actions)
        });
    }
    let volume = info.scene_id == DemoScene::Space || info.level_view;
    if volume {
        section(ui, "3D", true, |ui| space(ui, info, actions));
        section(ui, "Опыты 3D", false, |ui| {
            space_experiments(ui, info, actions)
        });
        section(ui, "Замеры 3D", false, |ui| {
            space_measures(ui, info, actions)
        });
    }
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Камера в начало (R)").clicked() {
            actions.push(PanelAction::ResetCamera);
        }
        if ui.button("Снимок (F12)").clicked() {
            actions.push(PanelAction::Snapshot);
        }
    });
}

/// Картинка: сглаживание, заливка, свечение и прочее для 2D.
fn picture(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    ui.label("Сглаживание (M)");
    ui.horizontal(|ui| {
        for m in info.msaa_options {
            if ui
                .selectable_label(info.msaa_now == *m, m.title())
                .clicked()
            {
                actions.push(PanelAction::Msaa(*m));
            }
        }
    });
    let mut zoom = info.zoom;
    if ui.checkbox(&mut zoom, "Лупа ×8 (Z)").changed() {
        actions.push(PanelAction::Zoom(zoom));
    }
    // Свечение есть и у сцены «3D» (8.16): светящиеся материалы, блики, шарики ламп.
    if info.scene_id.uses_lights() || info.scene_id == DemoScene::Space {
        let mut glow = info.glow;
        if ui
            .checkbox(&mut glow, "Свечение и мягкие пересветы (B)")
            .on_hover_text(
                "Яркие места мягко светятся вокруг, а свет ярче белого плавно переходит \
             в белый, а не обрезается пятнами",
            )
            .changed()
        {
            actions.push(PanelAction::Glow(glow));
        }
    }
    if ui
        .button("Эффекты экрана…")
        .on_hover_text(
            "Библиотека живых фонов (огонь, дым, портал, небо, градиент…) с ползунками: \
             все сразу или один на всё окно, и строка для экрана .rui",
        )
        .clicked()
    {
        actions.push(PanelAction::FxLab);
    }
    let mut dither = info.dither;
    if ui
        .checkbox(&mut dither, "Шум против полос (D)")
        .on_hover_text(
            "Незаметный шум в одну ступень яркости: плавные тёмные переходы \
         не распадаются на полосы",
        )
        .changed()
    {
        actions.push(PanelAction::Dither(dither));
    }
}

/// Уровень, звук и частицы сцены из файла.
fn level_sound(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    if let Some(a) = &info.audio {
        let mut music = a.music;
        if ui
            .add_enabled(
                a.device.is_some(),
                egui::Checkbox::new(&mut music, "Музыка (O)"),
            )
            .changed()
        {
            actions.push(PanelAction::Music(music));
        }
    }
    if let Some(stats) = info.particles {
        let mut fountain = stats.fountain;
        if ui
            .checkbox(&mut fountain, "Фонтан частиц для замера (V)")
            .on_hover_text(
                "Около 100 000 частиц сразу: время прохода «частицы» в счётчиках \
         видеокарты показывает, сколько стоит их расчёт и рисование",
            )
            .changed()
        {
            actions.push(PanelAction::Fountain(fountain));
        }
    }
    if info.scene_id == DemoScene::File {
        let mut level = info.level_view;
        if ui
            .checkbox(&mut level, "2.5D-вид уровня (F2)")
            .on_hover_text(
                "Тот же уровень объёмом: стены и полы — блоки, фигуры — плитки с \
         толщиной, свет и тени как в сцене «3D». Камера сбоку с небольшим \
         наклоном сверху идёт за героем. Игра та же, переключать можно на ходу",
            )
            .changed()
        {
            actions.push(PanelAction::LevelView(level));
        }
        if info.level_view {
            ui.label("2.5D рисуется").on_hover_text(
                "Честные тени (поле) — всё неподвижное заранее запечено в одно поле \
         (печётся в фоне доли секунды после загрузки уровня, до тех пор кадр как \
         у SDF), подвижное (герой, лифт, монеты) — формами: точные мягкие тени и \
         затенение в углах, по умолчанию на отдельной видеокарте. Быстро \
         (треугольники) — плитки и бруски обычными треугольниками, тени от них \
         картами теней двух ближних ламп, формы SDF только у мягких предметов: \
         по умолчанию на встроенной. SDF (сравнение) — всё формами без поля: \
         картинка как у поля, но дороже; оставлен, чтобы сравнивать",
            );
            ui.horizontal_wrapped(|ui| {
                for render in LevelRender::ALL {
                    if ui
                        .selectable_label(info.level_render == render, render.title())
                        .clicked()
                    {
                        actions.push(PanelAction::LevelRender(render));
                    }
                }
            });
        }
    }
    if info.scene_id == DemoScene::File {
        ui.horizontal(|ui| {
            if ui
                .button("Картина в фоне (U)")
                .on_hover_text(
                    "Новая тяжёлая картина на стене: несколько тысяч фигур режутся \
             в потоке загрузки, кадр только забирает готовое",
                )
                .clicked()
            {
                actions.push(PanelAction::LoadPicture(true));
            }
            if ui
                .button("в кадре (Shift+U)")
                .on_hover_text(
                    "То же по-старому, прямо в кадре: для сравнения, на графике \
             времени кадра будет пик",
                )
                .clicked()
            {
                actions.push(PanelAction::LoadPicture(false));
            }
        });
    }
}

/// Основные настройки 3D: режим, сглаживание, отражения, разрешение.
/// Основные настройки 3D: способ рисования, тени моделей, отражения, материалы,
/// сглаживание, разрешение.
fn space(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    ui.label("Как рисовать 3D").on_hover_text(
        "Лучи — формы считаются лучами (SDF), честные мягкие тени и края. \
         Треугольники (8.20) — формы сцены рисуются сетками треугольников (их строит \
         движок в фоне после открытия сцены, до того — лучами), тени солнца и двух \
         первых ламп — по картам теней. Быстрее, детали тоньше 2,5 см могут \
         пропасть. По предметам (Тр.4) — треугольники, но предмет с `draw: Rays` в файле \
         сцены остаётся лучам. Меняющиеся во времени формы всегда рисуют лучи. На \
         встроенной видеокарте треугольники включены сами",
    );
    ui.horizontal(|ui| {
        let now = (
            info.space_triangles,
            info.space_triangles && info.space_by_object,
        );
        for (mode, title) in [
            ((false, false), "Лучи"),
            ((true, false), "Треугольники"),
            ((true, true), "По предметам"),
        ] {
            if ui.selectable_label(now == mode, title).clicked() && now != mode {
                if mode.0 {
                    actions.push(PanelAction::SpaceByObject(mode.1));
                }
                if info.space_triangles != mode.0 {
                    actions.push(PanelAction::SpaceTriangles(mode.0));
                }
            }
        }
    });
    if info.space_triangles
        && let Some((triangles, rays)) = info.space_draw_split
    {
        ui.label(format!("Форм треугольниками: {triangles}, лучами: {rays}"));
    }
    ui.label("Тени моделей из файлов").on_hover_text(
        "Тени солнца и ламп от моделей из файлов (glTF). Ядрами — RT-ядра видеокарты ищут \
         треугольник модели на луче до солнца или лампы: тень резкая и верная у открытых \
         кусков (фасады, крыши в один слой), обычный режим (выбор Романа, 2027-01-01). \
         Картами — карты теней из треугольников: тоже верно у открытых кусков, тень мягче, \
         мелкие дальние тени могут пропасть; только в сценах из одних моделей (без форм \
         SDF), в остальных — как «Лучами». Сами включаются, если у видеокарты нет RT-ядер. \
         Лучами — лучи по кирпичам-заменителям моделей: открытые куски тени не бросают. \
         Сравните вид и время «теней 3D» и «краёв 3D: тени». Выключить тени совсем \
         нельзя: это часть освещения",
    );
    ui.horizontal(|ui| {
        let rt = info.model_rt_shadows;
        let current = if rt == Some(true) {
            2
        } else if info.model_shadow_maps {
            1
        } else {
            0
        };
        for (mode, title) in [(0, "Лучами"), (1, "Картами"), (2, "Ядрами")] {
            let enabled = mode != 2 || rt.is_some();
            let clicked = ui
                .add_enabled(enabled, egui::Button::selectable(current == mode, title))
                .on_disabled_hover_text("Видеокарта не умеет ray query (RT-ядра из шейдера)")
                .clicked();
            if clicked && current != mode {
                if mode == 2 {
                    actions.push(PanelAction::ModelRtShadows(true));
                } else {
                    if rt == Some(true) {
                        actions.push(PanelAction::ModelRtShadows(false));
                    }
                    if info.model_shadow_maps != (mode == 1) {
                        actions.push(PanelAction::ModelShadowMaps(mode == 1));
                    }
                }
            }
        }
    });
    ui.label("Земля из карты высот").on_hover_text(
        "Тр.3б: как рисовать землю сцен с картой высот (холмы, местность, копаемая земля). \
         Лучами — луч ищет землю по карте высот, как раньше. Треугольниками — земля режется \
         на куски сетки: у камеры мелкие, вдали крупные; куски строятся в фоне на всех \
         ядрах, после копания перестраиваются только задетые. Тени, вода и почвы остаются \
         теми же. Сравните вид и время «лучей 3D» и «полигонов 3D». Пока первые куски \
         строятся, земля рисуется лучами",
    );
    ui.horizontal(|ui| {
        for (on, title) in [(false, "Лучами"), (true, "Треугольниками")] {
            if ui
                .selectable_label(info.terrain_triangles == on, title)
                .clicked()
                && info.terrain_triangles != on
            {
                actions.push(PanelAction::TerrainTriangles(on));
            }
        }
    });
    ui.label("Окна с интерьером").on_hover_text(
        "Комнаты за окнами без комнат в сцене (строки interiors: в файле сцены, пример — \
         interery.rspace, два дома через улицу). Комната — обычная сцена из папки \
         scenes/3d/rooms, движок сам снимает её при загрузке. Как в сцене — у каждого окна \
         свой способ (обычно: снимки ближе 40 м, коробка дальше 55 м, между ними плавно). \
         Коробка — луч упирается в стены воображаемой комнаты, мебель нарисована на стенах \
         (почти бесплатно). Снимки — 25 снимков комнаты с глубиной: мебель объёмная, видна \
         сбоку. Время — проход «интерьеры 3D»",
    );
    ui.horizontal(|ui| {
        use reyvec_gpu::InteriorMode as M;
        for (mode, title) in [
            (None, "Выкл"),
            (Some(M::Mixed), "Как в сцене"),
            (Some(M::Box), "Коробка"),
            (Some(M::Views), "Снимки"),
        ] {
            if ui
                .selectable_label(info.interiors.0 == mode, title)
                .clicked()
                && info.interiors.0 != mode
            {
                actions.push(PanelAction::Interiors(mode));
            }
        }
    });
    if let (Some(_), Some((bytes, rooms))) = info.interiors {
        ui.label(format!(
            "Снимки: комнат {rooms}, {:.1} МиБ на видеокарте",
            bytes as f64 / (1024.0 * 1024.0)
        ));
    }
    let mut reflections = info.reflections;
    if ui
        .checkbox(&mut reflections, "Отражения 3D")
        .on_hover_text(
            "Л1: блестящие материалы (у материала в файле сцены «shine» больше 0) \
         отражают сцену: из каждой блестящей точки идёт луч в зеркальную сторону, \
         и то, что он встретил, освещается как обычно, с тенями солнца и двух \
         первых ламп. Вскользь отражение сильнее. Выключите, чтобы сравнить вид и \
         время прохода «отражения 3D». Пример — сцена «зеркала»",
        )
        .changed()
    {
        actions.push(PanelAction::Reflections(reflections));
    }
    let mut glossy = info.glossy;
    if ui
        .add_enabled(
            info.reflections,
            egui::Checkbox::new(&mut glossy, "Размытые отражения 3D"),
        )
        .on_hover_text(
            "Л2: у шероховатого блеска (у материала «rough» больше 0) отражение \
         размыто — как у полированного металла или лака. Луч отражения идёт из \
         одного пикселя квадрата 2×2, потом картинка отражений размывается с \
         оглядкой на края (проходы «отражения 3D: размытие»): дальнее в отражении \
         мягче ближнего. Выключите, чтобы сравнить: тогда отражения везде резкие",
        )
        .changed()
    {
        actions.push(PanelAction::Glossy(glossy));
    }
    let mut solids = info.solid_materials;
    if ui
        .checkbox(&mut solids, "Материалы Matsynth")
        .on_hover_text(
            "Решение 0028: у материалов с полем `solid` цвет, мелкий рельеф и блеск \
         считаются формулами Matsynth по точке внутри предмета — дерево, кирпич, \
         бетон, металл, с обугливанием и намоканием. Выключите, чтобы увидеть \
         простой цвет `color` и сравнить время «освещения 3D» и «краёв 3D». \
         В режиме «треугольники» пока не работает",
        )
        .changed()
    {
        actions.push(PanelAction::SolidMaterials(solids));
    }
    let (mut smooth, can) = info.space_smooth;
    if ui
        .add_enabled(
            can,
            egui::Checkbox::new(
                &mut smooth,
                // В сцене из файла X — рывок героя.
                if info.level_view {
                    "Сглаживание 3D"
                } else {
                    "Сглаживание 3D (X)"
                },
            ),
        )
        .on_hover_text(
            "На краях форм в пиксель идут четыре луча вместо одного: меньше лесенок. \
         Время — строки «края 3D» в счётчиках",
        )
        .on_disabled_hover_text(
            "Видеокарта не умеет писать в картинки через общий список (см. журнал)",
        )
        .changed()
    {
        actions.push(PanelAction::SpaceSmooth(smooth));
    }
    let mut post = info.post_aa;
    if ui
        .add_enabled(
            can && smooth,
            egui::Checkbox::new(&mut post, "Сглаживание 3D по картинке (быстро)"),
        )
        .on_hover_text(
            "8.12а: вместо доп. лучей на краях — один проход по готовой картинке \
         кадра: находит ступеньки по перепаду яркости и смягчает их. Только этот \
         кадр, без прошлых. Намного дешевле лучей, но края мягче и менее точные. \
         Для слабых видеокарт; сравните вид и время «сглаживание 3D» с «краями 3D»",
        )
        .changed()
    {
        actions.push(PanelAction::PostAa(post));
    }
    ui.label("Разрешение 3D").on_hover_text(
        "В какой доле кадра по каждой стороне идут лучи, тени, края и освещение. \
         Меньше — быстрее, картинка растягивается на весь экран (по одному кадру, \
         без сглаживания по времени), но мягче. На встроенной видеокарте по \
         умолчанию 50 %, на отдельной 100 %",
    );
    ui.horizontal(|ui| {
        for scale in SpaceScale::ALL {
            if ui
                .selectable_label(info.space_scale == scale, scale.title())
                .clicked()
            {
                actions.push(PanelAction::SpaceScale(scale));
            }
        }
    });
    let mut fsr = info.space_fsr1;
    if ui
        .add_enabled(
            info.space_scale != SpaceScale::Full,
            egui::Checkbox::new(&mut fsr, "Растяжение FSR 1"),
        )
        .on_hover_text(
            "Как растягивать уменьшенную картинку 3D: способом AMD FSR 1 (следит за \
             направлением перепадов, края резче и без лесенки) вместо прежней \
             кривой. Тоже по одному кадру, без сглаживания по времени. Работает, \
             когда разрешение 3D меньше 100 %",
        )
        .changed()
    {
        actions.push(PanelAction::SpaceFsr1(fsr));
    }
    let mut rcas = info.space_rcas;
    if ui
        .add_enabled(
            info.space_fsr1 && info.space_scale != SpaceScale::Full,
            egui::Checkbox::new(&mut rcas, "Резкость FSR 1 (RCAS)"),
        )
        .on_hover_text(
            "После растяжения FSR 1 ещё чуть поднять резкость, как задумано в AMD FSR 1 \
             (тоже по одному кадру). Выключите, чтобы сравнить: без неё мягче",
        )
        .changed()
    {
        actions.push(PanelAction::SpaceRcas(rcas));
    }
}

/// Опыты 3D, которые ещё ждут решения (замер на 5080 или выбор Романа). Решённые
/// сравнения с панели убраны: их переключатели остались в коде для тестов.
fn space_experiments(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    ui.label(
        RichText::new(
            "Каждый опыт можно включить и сравнить вид и время. По умолчанию — как в обычной игре",
        )
        .weak(),
    );
    let mut rt = info.space_rt.unwrap_or(false);
    let rt_box = ui.add_enabled(
        info.space_rt.is_some(),
        egui::Checkbox::new(&mut rt, "Тени через RT-ядра (опыт)"),
    );
    if rt_box
        .on_hover_text(
            "Опыт Р1: лучи тени не спрашивают сетку отсева, а ищут предметы RT-ядрами \
         видеокарты в дереве коробок и шагают только по формам этих предметов. \
         Картинка почти та же. Включите и сравните время «теней 3D» (вместе с \
         «коробками RT»). Неактивно, если видеокарта не умеет ray query",
        )
        .on_disabled_hover_text("Видеокарта не умеет ray query (RT-ядра из шейдера)")
        .changed()
    {
        actions.push(PanelAction::SpaceRt(rt));
    }
    let mut sun = info.sun_cache.unwrap_or(false);
    if ui
        .add_enabled(
            info.sun_cache.is_some(),
            egui::Checkbox::new(&mut sun, "Кэш солнца неподвижного (опыт)"),
        )
        .on_hover_text(
            "Опыт Р2, как свет у Quake: тень солнца от неподвижных предметов \
         печётся один раз в большую карту, а лучи тени каждый кадр шагают только \
         по движущимся. Включите, подождите полсекунды (карта печётся) и сравните \
         время «теней 3D» и картинку. В режиме «треугольники» не действует",
        )
        .changed()
    {
        actions.push(PanelAction::SunCache(sun));
    }
    let mut reuse = info.shadow_reuse;
    if ui
        .checkbox(
            &mut reuse,
            "Тени из прошлого кадра, пока камера стоит (опыт)",
        )
        .on_hover_text(
            "Опыт Р3, как у Commander Keen: если камера, лампы и неподвижное те же, \
         «тени 3D» пересчитываются только в квадратах экрана, где видны движущиеся \
         предметы и их тени; остальное берётся из прошлого кадра. Картинка та же. \
         Включите, не трогайте камеру и сравните время «теней 3D»; строка \
         «Тени из прошлого кадра» ниже показывает, сколько квадратов пересчитано",
        )
        .changed()
    {
        actions.push(PanelAction::ShadowReuse(reuse));
    }
    if info.space_smooth.0 {
        let mut far = info.edge_far;
        if ui
            .checkbox(&mut far, "Края: два луча вдали (опыт)")
            .on_hover_text(
                "8.11б: на краях, где пиксель накрывает больше 4 см сцены (дальние \
             предметы), пускаются два доп. луча вместо четырёх. Края там чуть \
             грубее (три ступени вместо пяти), зато «края 3D» дешевле. Включите и \
             сравните вид и время «края 3D»",
            )
            .changed()
        {
            actions.push(PanelAction::EdgeFar(far));
        }
    }
    let mut bricks = info.brick_lists;
    if ui
        .checkbox(&mut bricks, "Модели кирпичами со списками (опыт)")
        .on_hover_text(
            "Тяжёлая неподвижная модель делится на кубики по 5,5 см, и каждый \
         кубик помнит только правки рядом с собой: шаг луча считает их, а не \
         всю модель. Вид тот же. Сравните время «лучей 3D» с выключенным \
         (С.0ж, docs/roadmap/isoclay.md)",
        )
        .changed()
    {
        actions.push(PanelAction::BrickLists(bricks));
    }
    let mut clusters = info.model_clusters;
    if ui
        .checkbox(&mut clusters, "Модели кусочками")
        .on_hover_text(
            "Модели из файлов нарезаны на кусочки до 124 треугольников, и видеокарта \
         сама выбрасывает кусочки вне кадра и повёрнутые к камере спиной. Вид тот \
         же. Выключите, чтобы сравнить время «полигонов 3D»; строка «Кусочки \
         моделей» в счётчиках показывает, сколько нарисовано",
        )
        .changed()
    {
        actions.push(PanelAction::ModelClusters(clusters));
    }
    let mut auto = info.model_clusters_auto;
    if ui
        .add_enabled(
            info.model_clusters,
            egui::Checkbox::new(&mut auto, "Кусочки только в больших сценах"),
        )
        .on_hover_text(
            "Кусочки включаются сами, когда в кадре много моделей (от 400 мест) или \
         треугольников (от миллиона): в небольших сценах части целиком видеокарта \
         рисует быстрее. Выключите, чтобы кусочки были всегда",
        )
        .changed()
    {
        actions.push(PanelAction::ModelClustersAuto(auto));
    }
    let mut occlusion = info.model_occlusion;
    if ui
        .add_enabled(
            info.model_clusters,
            egui::Checkbox::new(&mut occlusion, "Отсев закрытых моделей"),
        )
        .on_hover_text(
            "Кусочки моделей, закрытые другими моделями (деревья за деревьями), не \
         рисуются. Видеокарта проверяет их по глубине уже нарисованного, в два \
         прохода, как в Nanite: сначала по прошлому кадру, потом заново по этому, \
         поэтому ничего не пропадает. Вид тот же. Выключите, чтобы сравнить время \
         «полигонов 3D»",
        )
        .changed()
    {
        actions.push(PanelAction::ModelOcclusion(occlusion));
    }
    let mut path_ref = info.path_ref;
    if ui
        .checkbox(&mut path_ref, "Эталон 3D: трассировка путей")
        .on_hover_text(
            "Путь ReSTIR, шаг 1: честный свет без упрощений. Каждый кадр — по одному \
         пути света на пиксель (до 4 отскоков: прямой свет солнца и ламп с мягкими \
         тенями, отражения, свет, отражённый от стен и пола), и кадры складываются. \
         Пока камера стоит, картинка из шумной становится чистой — это и есть \
         правильный ответ, с ним сравниваются быстрые режимы. Время сцены на это \
         время замирает. Пошевелите камерой — накопление начнётся заново. \
         Модели из треугольников он пока не видит",
        )
        .changed()
    {
        actions.push(PanelAction::PathRef(path_ref));
    }
    if let Some(n) = info.path_samples {
        ui.label(format!("Эталон: накоплено кадров {n}"));
    }
}

/// Замеры 3D: счётчики, разбор «краёв 3D», тензорные ядра, запечённое поле.
fn space_measures(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
    let (mut counters, can) = info.space_counters;
    if ui
        .add_enabled(can, egui::Checkbox::new(&mut counters, "Счётчики лучей 3D"))
        .on_hover_text(
            "Сколько лучей пускает каждый проход, сколько шагов делает луч и сколько \
         раз считается сцена — по ним видно, что дала очередная правка. Пока \
         включено, шейдеры считают, и время кадра чуть больше: время замеряйте с \
         выключенными",
        )
        .on_disabled_hover_text(
            "Видеокарта не умеет складывать счётчики в пиксельном шейдере (см. журнал)",
        )
        .changed()
    {
        actions.push(PanelAction::SpaceCounters(counters));
    }
    if info.space_smooth.0 {
        ui.label("Замер краёв 3D").on_hover_text(
            "Только для замера (8.1): проход «края 3D» пропускает одну часть работы. \
         По разнице времени строки «края 3D» с «как обычно» видно, сколько стоит \
         эта часть. Края при этом рисуются неверно — после замера верните \
         «как обычно»",
        );
        ui.horizontal_wrapped(|ui| {
            for probe in EdgeProbe::ALL {
                if ui
                    .selectable_label(info.edge_probe == probe, probe.title())
                    .clicked()
                {
                    actions.push(PanelAction::EdgeProbe(probe));
                }
            }
        });
    }
    if info.scene_id == DemoScene::Space {
        let (mut field, can) = info.space_field;
        if ui
            .add_enabled(can, egui::Checkbox::new(&mut field, "Поле расстояний"))
            .on_hover_text(
                "Запечённое поле расстояний вокруг камеры (7.10): тени и затенение в углах \
         не считают формы там, где поле уже говорит, что рядом пусто. Картинка та же; \
         время поля — строка «поле» в счётчиках. Выключено по умолчанию: рядом с \
         движущимися предметами поле пересчитывается каждый кадр и стоит дороже, \
         чем экономит",
            )
            .changed()
        {
            actions.push(PanelAction::SpaceField(field));
        }
        let (mut ao, can) = info.space_ao_field;
        if ui
            .add_enabled(can, egui::Checkbox::new(&mut ao, "Углы из поля"))
            .on_hover_text(
                "Затенение в углах берёт дальние пробы прямо из поля расстояний (7.10г): \
         быстрее, но у тонких краёв (тоньше 3 см) углы чуть другие",
            )
            .on_disabled_hover_text("Нужно включённое поле расстояний")
            .changed()
        {
            actions.push(PanelAction::SpaceAoField(ao));
        }
        let (_, can_field) = info.space_field;
        if ui
            .add_enabled(
                can_field && !info.field_bench_running,
                egui::Button::new("Сравнить поле"),
            )
            .on_hover_text(
                "Время сцены замирает, и по 240 кадров меряются три положения: без поля, \
         с полем, с полем и «углами из поля». Около 15 секунд; камеру не трогать. \
         Итог — здесь и в журнале. Пока время стоит, поле не пересчитывается: цена \
         пересчёта у движущихся предметов в этот замер не входит",
            )
            .clicked()
        {
            actions.push(PanelAction::FieldBench);
        }
        if let Some(text) = info.field_bench {
            ui.label(egui::RichText::new(text).small());
        }
    }
}
