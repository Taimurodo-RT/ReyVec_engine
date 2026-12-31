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
        section(ui, "Опыты и замеры 3D", false, |ui| {
            space_experiments(ui, info, actions)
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
    let mut compact = info.compact_scene;
    if ui
        .add_enabled(
            info.compact_supported,
            egui::Checkbox::new(&mut compact, "Компактный кадр сцены (P)"),
        )
        .changed()
    {
        actions.push(PanelAction::CompactScene(compact));
    }
    let mut edges = info.perceptual_edges;
    if ui
        .checkbox(&mut edges, "Края как в редакторах (G)")
        .changed()
    {
        actions.push(PanelAction::PerceptualEdges(edges));
    }
    ui.label("Заливка векторов (F)");
    ui.horizontal_wrapped(|ui| {
        for fill in [FillMode::PerShape, FillMode::Triangles, FillMode::Stencil] {
            if ui
                .selectable_label(info.fill_mode == fill, fill.label())
                .clicked()
            {
                actions.push(PanelAction::Fill(fill));
            }
        }
    });
    let mut zoom = info.zoom;
    if ui.checkbox(&mut zoom, "Лупа ×8 (Z)").changed() {
        actions.push(PanelAction::Zoom(zoom));
    }
    if info.scene_id.uses_field() {
        let mut field = info.light_field;
        if ui
            .checkbox(&mut field, "Свет: линии по полю из картинки")
            .on_hover_text(
                "Поле расстояний, построенное jump flooding в уменьшенном разрешении, \
             вместо точного расчёта. В поле попадают и векторные фигуры снизу, \
             кроме правой звезды: у неё нет отметки «отбрасывает тень»",
            )
            .changed()
        {
            actions.push(PanelAction::LightField(field));
        }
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
fn space(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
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
    let mut triangles = info.space_triangles;
    if ui
        .checkbox(&mut triangles, "Режим «треугольники»")
        .on_hover_text(
            "8.20: формы сцены из файла рисуются сетками треугольников (их строит \
         движок в фоне после открытия сцены, до того — лучами), тени солнца и двух \
         первых ламп — по картам теней, затенение в углах — по запечённому полю. \
         Быстрее на слабых видеокартах, детали тоньше 2,5 см могут пропасть. На \
         встроенной видеокарте включён сам, на отдельной выключен",
        )
        .changed()
    {
        actions.push(PanelAction::SpaceTriangles(triangles));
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

/// Опыты и замеры 3D: счётчики лучей, поле, края, лучевые ядра.
fn space_experiments(ui: &mut egui::Ui, info: &PanelInfo, actions: &mut Vec<PanelAction>) {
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
    let mut free = info.space_free;
    if ui
        .checkbox(&mut free, "Длинный шаг в пустоте")
        .on_hover_text(
            "Луч в пустоте шагает сразу до ближайшего предмета (до 2 м), а не по \
         клетке сетки отсева: меньше шагов у теней и грубого прохода. Картинка \
         может чуть отличаться в полутенях и затенении углов — выключите, чтобы \
         сравнить картинку и время",
        )
        .changed()
    {
        actions.push(PanelAction::SpaceFree(free));
    }
    let mut boxes = info.space_boxes;
    if ui
        .checkbox(&mut boxes, "Сетка отсева по коробкам")
        .on_hover_text(
            "Сетка, по которой луч узнаёт, какие предметы рядом, строится по плотным \
         коробкам предметов, а не по шарам вокруг них: длинная стена больше не \
         попадает в каждую клетку, и в сцене на тысячу предметов клетки мельче. \
         Выключите, чтобы сравнить время с тем, как было",
        )
        .changed()
    {
        actions.push(PanelAction::SpaceBoxes(boxes));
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
    let mut path_live = info.path_live;
    if ui
        .checkbox(&mut path_live, "Качество 3D: трассировка путей")
        .on_hover_text(
            "Путь ReSTIR, шаг 2: тот же честный свет, что у эталона, но каждый кадр \
         заново — по одному пути света на пиксель, без накопления. Края и первая \
         точка — как у быстрого режима, дальше путь: свет солнца и ламп с мягкими \
         тенями, отражения, отражённый свет. Пока картинка шумит: шум уберут \
         следующие шаги (ReSTIR и шумодав). Смотрите на время прохода «путь 3D»",
        )
        .changed()
    {
        actions.push(PanelAction::PathLive(path_live));
    }
    let mut path_restir = info.path_restir;
    if ui
        .add_enabled(
            info.path_live,
            egui::Checkbox::new(&mut path_restir, "ReSTIR DI (свет ламп и солнца)"),
        )
        .on_hover_text(
            "Путь ReSTIR, шаг 3: прямой свет первой точки выбирается умно. Каждый \
         пиксель пробует 8 случайных точек ламп и солнца, берёт лучшее из своего \
         места в прошлом кадре и у 4 соседей — и проверяет лучом тени только одну. \
         Ламп может быть много, а лучей тени — один на пиксель. Выключите, чтобы \
         сравнить шум: тогда к каждой лампе свой луч",
        )
        .changed()
    {
        actions.push(PanelAction::PathRestir(path_restir));
    }
    let mut path_gi = info.path_gi;
    if ui
        .add_enabled(
            info.path_live,
            egui::Checkbox::new(&mut path_gi, "ReSTIR GI (отражённый свет)"),
        )
        .on_hover_text(
            "Путь ReSTIR, шаг 4: свет, отражённый от других поверхностей, тоже \
         выбирается умно. Путь каждого пикселя после первого отскока находит \
         точку и её свет; пиксель берёт лучшую точку из своей, своего места в \
         прошлом кадре и 3 соседей и проверяет её одним лучом. Выключите, чтобы \
         сравнить шум отражённого света",
        )
        .changed()
    {
        actions.push(PanelAction::PathGi(path_gi));
    }
    let mut path_cache = info.path_cache;
    if ui
        .add_enabled(
            info.path_live,
            egui::Checkbox::new(&mut path_cache, "Кэш света (быстрее)"),
        )
        .on_hover_text(
            "Путь ReSTIR, шаг 5б: свет, отражённый точками мира, копится в \
         клетках (ближе к камере — мельче). Путь после первого отскока берёт \
         свет из клетки и обрывается — лучей втрое-вчетверо меньше. Клетки \
         наполняет каждый 16-й пиксель, свет догоняет за десятые доли секунды. \
         Выключите, чтобы сравнить скорость и вид",
        )
        .changed()
    {
        actions.push(PanelAction::PathCache(path_cache));
    }
    let mut path_gi_quarter = info.path_gi_quarter;
    if ui
        .add_enabled(
            info.path_live && info.path_gi,
            egui::Checkbox::new(&mut path_gi_quarter, "Отражённый свет: отскок у 1 из 4"),
        )
        .on_hover_text(
            "Новый отскок для отражённого света в каждом кадре ведёт один пиксель \
         квадрата 2×2 (по очереди), остальные берут свет из своего прошлого и у \
         соседей. Отскоков вчетверо меньше; после резкого поворота камеры свет \
         новых мест чуть шумнее первые кадры. Выключите, чтобы сравнить",
        )
        .changed()
    {
        actions.push(PanelAction::PathGiQuarter(path_gi_quarter));
    }
    let mut path_denoise = info.path_denoise;
    if ui
        .add_enabled(
            info.path_live,
            egui::Checkbox::new(&mut path_denoise, "Шумодав (память света + SVGF)"),
        )
        .on_hover_text(
            "Путь ReSTIR, шаг 5: свет каждой точки смешивается с этим же местом в \
         прошлых кадрах (до 24), потом размывается с оглядкой на края — тем \
         сильнее, чем больше шум. Чистится только свет: цвет поверхностей, сетка \
         пола и края остаются резкими, памяти у них нет. Зеркала не размываются. \
         Выключите, чтобы увидеть шум как есть",
        )
        .changed()
    {
        actions.push(PanelAction::PathDenoise(path_denoise));
    }
    if let Some(n) = info.path_samples {
        ui.label(format!("Эталон: накоплено кадров {n}"));
    }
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
    let mut model_rt = info.model_rt_shadows.unwrap_or(false);
    if ui
        .add_enabled(
            info.model_rt_shadows.is_some(),
            egui::Checkbox::new(&mut model_rt, "Тени моделей через RT-ядра (опыт)"),
        )
        .on_hover_text(
            "Тр.1б: тень модели из файла бросают её треугольники — RT-ядра видеокарты \
         ищут, есть ли треугольник на луче до солнца или лампы. Кирпичи-заменители не \
         нужны, поэтому тень есть и у открытых кусков (стены фасадов, крыши в один \
         слой). Тень резкая. Сравните вид и время «теней 3D» (вместе с «моделями RT») \
         с выключенной галочкой и с «Тенями моделей картами»",
        )
        .on_disabled_hover_text("Видеокарта не умеет ray query (RT-ядра из шейдера)")
        .changed()
    {
        actions.push(PanelAction::ModelRtShadows(model_rt));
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
    let (mut bench, mut size, tensor) = info.tensor_bench;
    let before = (bench, size);
    ui.checkbox(&mut bench, "Замер фильтра на тензорных ядрах (опыт)")
        .on_hover_text(
            "Опыт Р4: одно и то же размытие картинки шума (радиус 16 точек, по \
             строкам и столбцам) считают обычные ядра и тензорные, умножением матриц. \
             Картинку кадра это не меняет. Сравните время проходов «фильтр: обычные \
             ядра» и «фильтр: тензорные ядра»",
        );
    if bench {
        ui.horizontal(|ui| {
            ui.label("Картинка замера");
            egui::ComboBox::from_id_salt("tensor_bench_size")
                .selected_text(bench_size(size))
                .show_ui(ui, |ui| {
                    for k in 0..reyvec_gpu::BENCH_SIZES.len() {
                        ui.selectable_value(&mut size, k, bench_size(k));
                    }
                });
        });
    }
    if bench && !tensor {
        ui.label("Тензорных ядер нет: замер только обычных");
    }
    if (bench, size) != before {
        actions.push(PanelAction::TensorBench(bench, size));
    }
    if info.space_smooth.0 {
        let mut creases = info.edge_creases;
        if ui
            .checkbox(&mut creases, "Края: складки без доп. лучей")
            .on_hover_text(
                "8.2: на ребре, где сходятся две плоскости (угол коробки, стык передней \
             грани и бока), доп. лучи края не шагают по сцене, а пересекают эти две \
             плоскости. Так быстрее. Выключите, чтобы сравнить вид и время «края 3D» \
             с прежним способом",
            )
            .changed()
        {
            actions.push(PanelAction::EdgeCreases(creases));
        }
        let mut reuse = info.edge_shadow_reuse;
        if ui
            .checkbox(&mut reuse, "Края: точные тени только у границы тени")
            .on_hover_text(
                "8.2б: у края, где картинка теней ненадёжна, свои лучи тени пускаются \
             только для того света, у которого рядом проходит граница тени. \
             Остальное берётся из картинки теней. Выключите, чтобы сравнить вид и \
             время «края 3D» с прежним способом",
            )
            .changed()
        {
            actions.push(PanelAction::EdgeShadowReuse(reuse));
        }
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
        let mut bricks = info.brick_shadows;
        if ui
            .checkbox(&mut bricks, "Тени моделей: кирпич поля")
            .on_hover_text(
                "8.15: тень модели из файла бросает её запечённая сетка расстояний — \
             одно чтение картинки на шаг луча. Выключите, чтобы сравнить вид и \
             время «теней 3D» с прежними заменителями из плоскостей граней",
            )
            .changed()
        {
            actions.push(PanelAction::BrickShadows(bricks));
        }
        let mut maps = info.model_shadow_maps;
        if ui
            .checkbox(&mut maps, "Тени моделей картами")
            .on_hover_text(
                "Тр.1: в сцене только из моделей файлов (без форм SDF) тени солнца и ламп \
             вблизи берутся из карт теней по треугольникам моделей, а не лучами по \
             кирпичам поля. Сравните вид и время «теней 3D» и «краёв 3D: тени»",
            )
            .changed()
        {
            actions.push(PanelAction::ModelShadowMaps(maps));
        }
        let mut parts = info.part_bounds;
        if ui
            .checkbox(&mut parts, "Границы частей внутри моделей")
            .on_hover_text(
                "М.1: у модели из многих деталей шаг луча не считает детали, до \
             которых заведомо дальше, чем до уже найденной. Вид тот же. \
             Выключите, чтобы сравнить время «лучей 3D» с прежним, где каждый \
             шаг считал все детали",
            )
            .changed()
        {
            actions.push(PanelAction::PartBounds(parts));
        }
        let mut split = info.split_parts;
        if ui
            .checkbox(&mut split, "Детали моделей — отдельные предметы")
            .on_hover_text(
                "Модель из многих деталей (стеллаж склада) делится на детали, и \
             сетка отсева знает каждую деталь отдельно: шаг луча считает только \
             детали рядом. Вид тот же. Выключите, чтобы сравнить время «лучей 3D» \
             с прежним, где модель была одним предметом",
            )
            .changed()
        {
            actions.push(PanelAction::SplitParts(split));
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
        let mut object_boxes = info.object_boxes;
        if ui
            .checkbox(&mut object_boxes, "Коробки предметов в шаге луча")
            .on_hover_text(
                "Шаг луча пропускает предмет, если до него далеко, — раньше это \
             проверялось только по шару вокруг предмета. У длинной доски или балки \
             шар огромен, и её считали почти везде. Теперь ещё и по коробке. Вид \
             тот же. Выключите, чтобы сравнить время «лучей 3D»",
            )
            .changed()
        {
            actions.push(PanelAction::ObjectBoxes(object_boxes));
        }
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
        let (mut via_field, can) = info.space_extrude_field;
        if ui
            .add_enabled(
                can,
                egui::Checkbox::new(&mut via_field, "Выдавливание через поле (опыт)"),
            )
            .on_hover_text(
                "Выдавленные фигуры верхнего уровня (в vector.rspace — сердце и облако) \
         рисуются через примитив «поле слоя» (7.18б): их поле лежит в картинке, а \
         не в словах сцены. Картинка та же, время не хуже. Звезда и указатель \
         остаются формами: их выдавливание внутри вырезания и объединения",
            )
            .on_disabled_hover_text(
                "В кадре нет выдавленных фигур верхнего уровня (есть в \
         --space-file scenes\\3d\\vector.rspace)",
            )
            .changed()
        {
            actions.push(PanelAction::SpaceExtrudeField(via_field));
        }
    }
}
