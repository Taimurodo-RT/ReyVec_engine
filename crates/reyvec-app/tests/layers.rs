//! Карта слоёв движка (шаг Д.0, `docs/engine-modules.md`): кто от кого может зависеть.
//!
//! Тест читает раздел `[dependencies]` каждого крейта репозитория и сверяет связи
//! `reyvec-*` с таблицей ниже. Новая связь, которой нет в таблице, — красный тест:
//! значит, части движка начинают спутываться. Если связь нужна по делу, её добавляют
//! в таблицу в том же PR и объясняют в описании PR.
//!
//! Слои: 0 — основа, 1 — службы (графика, физика, звук, скрипты, земля, вода, интерфейс,
//! сюжет), 2 — мир игры, 3 — хозяин (окно и цикл кадра), 4 — программы. Слой зависит
//! только от слоёв ниже; служба не зависит от мира.
//!
//! [`TEMPORARY`] — связи, которые нарушают правило сейчас и уходят в названном шаге.
//! Когда связь ушла, её строку надо удалить: тест напомнит.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Крейт, его слой и от каких крейтов движка ему можно зависеть.
const LAYERS: &[(&str, u8, &[&str])] = &[
    // 0. Основа.
    ("reyvec-vector", 0, &[]),
    ("reyvec-data", 0, &[]),
    // Где лежит файл, названный в другом файле: один поиск пути для всех (Дв.1а).
    ("reyvec-files", 0, &[]),
    // Хранилище файлов игры (Ар.4): номер файла, связи, кэш, фоновая очередь. Видов
    // файлов не знает: читатели живут рядом со своими форматами.
    ("reyvec-assets", 0, &[]),
    // Чужие форматы моделей в .glb (С.9в): движка не знает, даёт готовый файл.
    ("reyvec-mesh-import", 0, &[]),
    // Значки (И.14в): Lucide и позже Phosphor — данные и SVG по имени, без зависимостей.
    ("reyvec-icons", 0, &[]),
    // Плавности (кривые easings.net): один набор и одни имена для интерфейса, скриптов,
    // постановок, камеры и эффектов. Без зависимостей.
    ("reyvec-ease", 0, &[]),
    // Фейковые интерьеры за окнами (проба): комната, запекание снимков и расчёт точки
    // окна на процессоре (эталон шейдера). Без зависимостей.
    ("reyvec-interior", 0, &[]),
    // Договор между миром и службами: снимок кадра, события, счётчики (Д.2).
    ("reyvec-frame", 0, &["reyvec-vector"]),
    // Шапка файла эффекта (Ар.5б): её разбирают те, кто читает сцены и экраны, а графика
    // получает готовое `reyvec_frame::EffectLook`.
    ("reyvec-fx", 0, &["reyvec-frame", "reyvec-vector"]),
    // Диалоговая система (Рч, решение 0027): отдельный модуль `dlg-*`, движка не знает.
    // Её крейты не зависят от `reyvec-*`; с игрой она говорит через свой `WorldView`.
    ("dlg-types", 0, &[]),
    ("dlg-lang", 0, &[]),
    ("dlg-lang-ru", 0, &[]),
    ("dlg-lang-en", 0, &[]),
    ("dlg-core", 1, &[]),
    ("dlg-build", 1, &[]),
    ("dlg-testkit", 1, &[]),
    ("dlg-studio", 1, &[]),
    // 1. Службы и материалы, из которых их собирают.
    ("reyvec-text", 1, &["reyvec-vector"]),
    ("reyvec-svg", 1, &["reyvec-vector"]),
    ("reyvec-motif", 1, &["reyvec-vector"]),
    (
        "reyvec-ui",
        1,
        // Значки `Icon("…")` (И.14в2) — из библиотеки значков; плавности `ease:` — общие.
        &[
            "reyvec-ease",
            "reyvec-files",
            "reyvec-icons",
            "reyvec-text",
            "reyvec-vector",
            // Ар.5б: шапка эффекта живых фонов — общая с эффектами сцен.
            "reyvec-fx",
            // Ар.5г: что рисует экран (`paint`) — договор с графикой.
            "reyvec-frame",
        ],
    ),
    // Дизайн-система инструментов (редактор, IsoClay): тема egui и значки по имени.
    (
        "reyvec-tool-theme",
        1,
        &["reyvec-files", "reyvec-icons", "reyvec-ui"],
    ),
    ("reyvec-audio", 1, &[]),
    // Видео (Вд.1): ролики AV1 — файл, распаковка, цвет. Ни от чего в движке не зависит.
    ("reyvec-video", 1, &[]),
    ("reyvec-water", 1, &[]),
    // Слова раздела земли — договор с графикой (`TERRAIN_FLOW_WORD`, Ар.5г).
    ("reyvec-terrain", 1, &["reyvec-frame"]),
    // Уровни из блоков (Кб.1): сетка замысла, набор и правила подстановки по соседям.
    // Форм не знает: деталь набора — то, что подставит сцена.
    ("reyvec-blocks", 1, &[]),
    // Физика: твёрдые тела и столкновения на Rapier (Д.5).
    ("reyvec-physics", 1, &["reyvec-frame"]),
    // Игровые системы поверх физики: герой, бой, анимация, ввод.
    ("reyvec-game", 1, &["reyvec-frame", "reyvec-physics"]),
    ("reyvec-story", 1, &["reyvec-data", "reyvec-ease"]),
    // Хозяин диалоговой системы в движке (Рч.2): пакет, мир разговоров, живой разговор.
    ("reyvec-dialog", 1, &["reyvec-files"]),
    (
        "reyvec-script",
        1,
        &["reyvec-data", "reyvec-ease", "reyvec-story"],
    ),
    // Читатель `.rshape` для хранилища (Ар.4а).
    ("reyvec-sdf", 1, &["reyvec-assets"]),
    // Документ модели для IsoClay (С.1б): стопка правок, команды, отмена, запись файла.
    // Только формы; окно редактора — отдельная программа поверх него.
    ("reyvec-shape-doc", 1, &["reyvec-sdf"]),
    // Кукер моделей IsoClay (С.3в): файл модели → готовая модель .rmodel и отчёт.
    ("reyvec-cook", 1, &["reyvec-sdf"]),
    // Кадр сцены «3D» для рисования (Ар.5д): формы, модели, экраны, эффекты, земля
    // простыми данными. Собирает сцена, читает графика; файла сцены не знает. Земля для
    // лучей (`TerrainRays`) — готовые слова раздела из reyvec-terrain.
    (
        "reyvec-space-draw",
        1,
        &[
            "reyvec-sdf",
            "reyvec-frame",
            "reyvec-interior",
            "reyvec-terrain",
        ],
    ),
    // Сцена «3D»: файл сцены и кадр из форм и земли (Д.7в).
    (
        "reyvec-space",
        1,
        &[
            // Ар.5д: кадр для рисования — отдельный крейт, сцена его собирает.
            "reyvec-space-draw",
            "reyvec-files",
            "reyvec-sdf",
            "reyvec-terrain",
            "reyvec-frame",
            // Кб.1: `blocks:` в файле сцены раскладывается в предметы при чтении.
            "reyvec-blocks",
            // Ар.4а: модели `.rshape` берутся из хранилища файлов.
            "reyvec-assets",
            // Ар.5б: эффект в сцене разбирается при чтении, графика получает готовое.
            "reyvec-fx",
            // ФИ.2: комната за окном из файла сцены снимается и сжимается
            // (`reyvec_interior::Scene`, `pack::bake_room`), графика получает готовые снимки.
            "reyvec-interior",
        ],
    ),
    (
        "reyvec-gpu",
        1,
        &[
            "reyvec-vector",
            "reyvec-svg",
            "reyvec-motif",
            "reyvec-text",
            "reyvec-sdf",
            // Ар.5д: кадр сцены «3D» — простые данные; файл сцены (reyvec-space) графика не
            // знает, он нужен ей только в тестах.
            "reyvec-space-draw",
            "reyvec-frame",
            // Ар.4в: сетки форм сцены 3D — производные хранилища файлов.
            "reyvec-assets",
            // Фейковые интерьеры (проба): снимки комнат запекает reyvec-interior.
            "reyvec-interior",
        ],
    ),
    // Хозяин экрана (ЛЭ.2): экран интерфейса и его скрипт логики, без мира игры. С миром
    // он говорит командами, которые отдаёт игре, и данными `game.*`, которые она кладёт.
    ("reyvec-screen", 2, &["reyvec-script", "reyvec-ui"]),
    // 2. Мир игры: собирает службы, но не графику и не звук.
    (
        "reyvec-scene",
        2,
        &[
            "reyvec-files",
            "reyvec-frame",
            "reyvec-vector",
            "reyvec-svg",
            "reyvec-motif",
            "reyvec-data",
            "reyvec-game",
            "reyvec-script",
            "reyvec-story",
            // Живые разговоры с жителями диалоговой системы (Рч.2): предмет со `speak`.
            "reyvec-dialog",
            "reyvec-sdf",
            "reyvec-space",
            // Правила подстановки для тайлов 2D (Кб.10): набор `.rkit`, как у блоков 3D.
            "reyvec-blocks",
            "reyvec-water",
            "reyvec-terrain",
            // Ар.4а: игра 3D держит хранилище файлов и читает сцену через него.
            "reyvec-assets",
            // Ар.5б: эффекты сцены 2D разбираются при чтении.
            "reyvec-fx",
        ],
    ),
    // 3. Хозяин: окно, кнопки, цикл кадра.
    (
        "reyvec-app",
        3,
        &[
            "reyvec-audio",
            // Проект игры (Пр.1): хозяин открывает `project.ron` и отдаёт его программам.
            "reyvec-files",
            // Договор мира и служб: программа читает события игры для звука (Д.6).
            "reyvec-frame",
            "reyvec-gpu",
            "reyvec-scene",
            // Хозяин экрана (ЛЭ.3): экраны игры идут со своими скриптами логики.
            "reyvec-screen",
            "reyvec-script",
            "reyvec-story",
            "reyvec-sdf",
            "reyvec-space",
            "reyvec-text",
            "reyvec-ui",
            "reyvec-vector",
            // Ролики (Вд.1): программы проверяют распаковку через хозяина, позже он их показывает.
            "reyvec-video",
        ],
    ),
    // Стенд графики (Ар.5а): только тесты. Кадры без окна на сценах из файлов — сцены
    // разбирают `reyvec-space`, `reyvec-scene`, `reyvec-ui`, графика получает готовое.
    // Все связи — в `[dev-dependencies]`, поэтому в карте их нет.
    ("reyvec-gpu-lab", 3, &[]),
    // 4. Программы. Редактор берёт из `reyvec-app` только `for_editor` (решение 0021).
    ("reyvec-sandbox", 4, &["reyvec-app"]),
    // IsoClay (С.1в): редактор моделей — окно движка, формы и документ модели; звук —
    // отклик лепки (С.2ж).
    (
        "isoclay",
        4,
        &[
            "reyvec-app",
            "reyvec-audio",
            // Настройки импорта треугольных моделей (С.9а).
            "reyvec-files",
            "reyvec-gpu",
            // Чужие форматы моделей: .fbx, .obj, паки Unity (С.9в).
            "reyvec-mesh-import",
            "reyvec-sdf",
            "reyvec-shape-doc",
            // Дизайн-система редактора: те же цвета, размеры и значки (С.2и).
            "reyvec-tool-theme",
        ],
    ),
    (
        "reyvec-editor",
        4,
        &[
            // Вкладка «Речь» (Рч.3) рисует ответы сервисов редактора диалоговой системы.
            "dlg-studio",
            "reyvec-app",
            // Режим «стройка» (Кб.3) читает буквы и набор уровня из блоков.
            "reyvec-blocks",
            "reyvec-data",
            // Выбор плавности с картинкой в «Интерфейсе»: общие кривые движка.
            "reyvec-ease",
            // Полка движка `engine:/` в проводнике и ссылках (Дв.4): та же папка, что у движка.
            "reyvec-files",
            "reyvec-gpu",
            // Значки редактора берутся из библиотеки, а не рисуются кодом (И.14в).
            "reyvec-icons",
            // Модели рабочей папки пака из IsoClay — в проект (С.9и).
            "reyvec-mesh-import",
            "reyvec-scene",
            // «Симуляция» экрана запускает его скрипт тем же хозяином логики, что игра (ЛЭ.4).
            "reyvec-screen",
            "reyvec-script",
            "reyvec-sdf",
            "reyvec-space",
            "reyvec-story",
            "reyvec-text",
            // Тема и значки — общие с IsoClay.
            "reyvec-tool-theme",
            "reyvec-ui",
            "reyvec-vector",
        ],
    ),
];

/// Связи, которые нарушают карту сейчас: (кто, от кого, в каком шаге уходит).
const TEMPORARY: &[(&str, &str, &str)] = &[];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Имя пакета и его зависимости `reyvec-*` из раздела `[dependencies]`.
fn read_manifest(path: &Path) -> (String, BTreeSet<String>) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut name = String::new();
    let mut deps = BTreeSet::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line.to_string();
            continue;
        }
        if section == "[package]"
            && let Some(rest) = line.strip_prefix("name")
            && let Some(v) = rest.trim_start().strip_prefix('=')
        {
            name = v.trim().trim_matches('"').to_string();
        }
        if section == "[dependencies]" && line.starts_with("reyvec-") {
            let dep: String = line
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            deps.insert(dep);
        }
        // Вид `[dependencies.reyvec-x]` тоже считается связью.
        if let Some(dep) = line
            .strip_prefix("[dependencies.")
            .and_then(|s| s.strip_suffix(']'))
            .filter(|d| d.starts_with("reyvec-"))
        {
            deps.insert(dep.to_string());
        }
    }
    assert!(!name.is_empty(), "{}: нет имени пакета", path.display());
    (name, deps)
}

fn manifests() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in ["crates", "apps"] {
        let entries = std::fs::read_dir(root().join(dir)).expect("папка крейтов");
        for entry in entries {
            let path = entry.expect("запись папки").path().join("Cargo.toml");
            if path.is_file() {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn every_crate_is_on_the_map_and_keeps_its_layer() {
    let mut problems = Vec::new();
    let mut seen = BTreeSet::new();
    let mut used_temporary = BTreeSet::new();
    for path in manifests() {
        let (name, deps) = read_manifest(&path);
        seen.insert(name.clone());
        let Some((_, layer, allowed)) = LAYERS.iter().find(|(n, ..)| *n == name) else {
            problems.push(format!(
                "{name}: крейта нет на карте слоёв — добавь строку в LAYERS (tests/layers.rs)"
            ));
            continue;
        };
        for dep in &deps {
            if allowed.contains(&dep.as_str()) {
                if let Some((_, dep_layer, _)) = LAYERS.iter().find(|(n, ..)| n == dep)
                    && dep_layer > layer
                {
                    problems.push(format!(
                        "{name} (слой {layer}) зависит от {dep} (слой {dep_layer}) — вверх нельзя"
                    ));
                }
                continue;
            }
            if TEMPORARY.iter().any(|(a, b, _)| *a == name && b == dep) {
                used_temporary.insert((name.clone(), dep.clone()));
                continue;
            }
            problems.push(format!(
                "{name} → {dep}: этой связи нет на карте слоёв (docs/engine-modules.md)"
            ));
        }
    }
    for (name, ..) in LAYERS {
        if !seen.contains(*name) {
            problems.push(format!(
                "{name}: на карте есть, а крейта нет — убери строку"
            ));
        }
    }
    for (a, b, step) in TEMPORARY {
        if !used_temporary.contains(&(a.to_string(), b.to_string())) {
            problems.push(format!(
                "{a} → {b} больше не нужна ({step}) — убери её из TEMPORARY"
            ));
        }
    }
    assert!(problems.is_empty(), "Карта слоёв:\n{}", problems.join("\n"));
}

#[test]
fn a_service_never_depends_on_the_world_or_the_host() {
    // Отдельно от таблицы: даже если кто-то впишет связь в LAYERS, служба (слой 1)
    // не должна знать о мире игры, звуке-хозяине или окне. Исключения — только TEMPORARY.
    for (name, layer, allowed) in LAYERS {
        if *layer != 1 {
            continue;
        }
        for dep in *allowed {
            let dep_layer = LAYERS.iter().find(|(n, ..)| n == dep).map(|l| l.1);
            assert!(
                dep_layer.is_some_and(|l| l <= 1),
                "служба {name} не может зависеть от {dep}"
            );
        }
    }
}
