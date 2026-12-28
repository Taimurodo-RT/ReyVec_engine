//! Тесты проводника.

use super::*;

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn project(files: &[(&str, &str)]) -> Tmp {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("reyvec-explorer-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    Tmp(root)
}

fn key(key: Key, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// Кадр проводника; время растёт, чтобы egui не путался.
fn frame(
    ctx: &egui::Context,
    ex: &mut Explorer,
    t: &mut f64,
    events: Vec<egui::Event>,
) -> Vec<Out> {
    *t += 0.05;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
        time: Some(*t),
        events,
        ..Default::default()
    };
    let mut outs = Vec::new();
    let mut out = ctx.run_ui(input, |ui| outs = ex.draw(ui, &Busy::default()));
    out.textures_delta.clear();
    outs
}

fn ctx() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_fonts(reyvec_app::for_editor::fonts());
    super::super::theme::apply(&ctx);
    ctx
}

/// Конвертация (Э.6): окно, Enter запускает, готовый файл рядом и выбран, Ctrl+Z
/// уносит его в корзину; у звука в свойствах — длительность и частота.
#[test]
fn convert_sound_and_undo() {
    let t = project(&[("assets/note.txt", "")]);
    let wav = t.0.join("assets/тон.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..16_000 {
        w.write_sample(((i as f32 * 0.3).sin() * 8000.0) as i16)
            .unwrap();
    }
    w.finalize().unwrap();
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    frame(&ctx, &mut ex, &mut time, vec![]);
    ex.selected = vec![wav.clone()];
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(
        ex.about.as_ref().and_then(|(_, a)| a.clone()).as_deref(),
        Some("0:02 · 8 000 Гц · моно")
    );
    ex.ask_convert();
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert!(ex.converting.is_some());
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    assert!(ex.converting.is_none());
    let ogg = t.0.join("assets/тон.ogg");
    for _ in 0..200 {
        frame(&ctx, &mut ex, &mut time, vec![]);
        if ex.converting_job.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(ex.converting_job.is_none(), "конвертация закончилась");
    assert!(std::fs::metadata(&ogg).unwrap().len() > 100);
    assert_eq!(ex.selected, vec![ogg.clone()]);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(!ogg.exists(), "Ctrl+Z убрал результат");
    assert!(wav.exists(), "исходный на месте");
}

/// Метки (Э.5): Ctrl+1 ставит и снимает, метка видна в списке «Метки» и едет с файлом
/// при переименовании, удалении в корзину, отмене и копировании.
#[test]
fn labels_follow_files() {
    let t = project(&[
        ("assets/a.svg", "<svg/>"),
        ("assets/d/b.svg", "<svg/>"),
        ("scenes/note.txt", ""),
    ]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    frame(&ctx, &mut ex, &mut time, vec![]);
    let a = t.0.join("assets/a.svg");
    ex.selected = vec![a.clone(), t.0.join("assets/d")];
    let ctrl = |k| key(k, Modifiers::COMMAND);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![ctrl(Key::Num1), ctrl(Key::Num4)],
    );
    assert_eq!(ex.marks(&a), vec![0, 3]);
    frame(&ctx, &mut ex, &mut time, vec![ctrl(Key::Num1)]);
    assert_eq!(ex.marks(&a), vec![3], "второй Ctrl+1 снимает");
    assert!(t.0.join(super::super::labels::FILE).is_file());

    // Список «Зелёная»: файл и папка из разных мест.
    ex.open_label(3);
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(ex.items.len(), 2);
    assert_eq!(ex.dir_title(), "Метка «Зелёная»");
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Backspace, Modifiers::NONE)],
    );
    assert!(ex.label_view.is_none(), "Backspace — назад к папке");

    // Переименовали — метка у нового имени; отмена вернула.
    let busy = Busy::default();
    ex.rename(a.clone(), "a2.svg".into(), &busy);
    let a2 = t.0.join("assets/a2.svg");
    assert_eq!(ex.marks(&a2), vec![3]);
    assert!(ex.marks(&a).is_empty());
    assert_eq!(
        ex.history().undo,
        Some("переименование «a.svg» → «a2.svg»"),
        "подпись шага для меню «Правка»"
    );
    ex.undo();
    assert_eq!(ex.marks(&a), vec![3]);
    assert_eq!(ex.history().redo, Some("переименование «a.svg» → «a2.svg»"));

    // В корзину и обратно.
    ex.delete_items(vec![a.clone()], &busy);
    assert!(ex.marks(&a).is_empty());
    assert_eq!(ex.labels.counts()[3], 1, "в корзине не считается");
    assert_eq!(ex.history().undo, Some("удаление «a.svg»"));
    ex.undo();
    assert_eq!(ex.marks(&a), vec![3]);

    // Копия с той же меткой; внутренность папки тоже переезжает.
    ex.clipboard = Some((vec![a.clone()], false));
    ex.paste_into(t.0.join("assets/d"), &busy);
    assert_eq!(ex.marks(&t.0.join("assets/d/a.svg")), vec![3]);
    ex.move_into(vec![t.0.join("assets/d")], &t.0.join("scenes"), &busy);
    assert_eq!(ex.marks(&t.0.join("scenes/d/a.svg")), vec![3]);
    assert_eq!(ex.marks(&t.0.join("scenes/d")), vec![3]);
}

/// Корзина: удалённое видно, Enter возвращает, Ctrl+Z уносит обратно, Delete и
/// «Стереть» стирают насовсем, Escape возвращает к папке.
#[test]
fn bin_restores_undoes_and_erases() {
    let t = project(&[("assets/a.svg", "<svg/>"), ("assets/b.svg", "<svg/>")]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    frame(&ctx, &mut ex, &mut time, vec![]);
    ex.selected = vec![t.0.join("assets/a.svg"), t.0.join("assets/b.svg")];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Delete, Modifiers::NONE)],
    );
    assert!(!t.0.join("assets/a.svg").exists());
    ex.open_bin();
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(ex.bin.len(), 2);
    let a_in_bin = ex
        .bin
        .iter()
        .find(|b| pf::file_name(&b.item) == "a.svg")
        .unwrap()
        .item
        .clone();
    ex.bin_picked = vec![a_in_bin];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    assert!(t.0.join("assets/a.svg").is_file(), "вернулся на место");
    assert_eq!(ex.bin.len(), 1);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(!t.0.join("assets/a.svg").exists(), "Ctrl+Z унёс обратно");
    assert!(ex.in_bin, "корзина осталась открытой");
    assert_eq!(ex.bin.len(), 2);
    // Delete спрашивает, «Стереть» стирает; Ctrl+Z потом не ломается.
    ex.bin_picked = ex.bin.iter().map(|b| b.item.clone()).collect();
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Delete, Modifiers::NONE)],
    );
    assert!(ex.erasing.is_some());
    let items = ex.erasing.take().unwrap();
    ex.erase_now(&items);
    assert!(ex.bin.is_empty());
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(!t.0.join("assets/a.svg").exists());
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Escape, Modifiers::NONE)],
    );
    assert!(!ex.in_bin);
    assert_eq!(ex.dir(), t.0.join("assets"));
}

#[test]
fn keys_rename_delete_undo_and_open() {
    let t = project(&[
        (
            "scenes/room.ron",
            "(format: \"reyvec-scene\", version: 1, nodes: [(svg: \"../assets/a.svg\")])",
        ),
        ("assets/a.svg", "<svg/>"),
        ("assets/m.rshape", "(format: \"reyvec-shape\")"),
        ("scenes/zal.ron", "(format: \"reyvec-space\", version: 1)"),
    ]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(ex.dir(), t.0.join("assets"));
    let names: Vec<_> = ex
        .items()
        .iter()
        .filter(|i| !i.folder)
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(names, ["a.svg", "m.rshape"]);
    // F2, «b», Enter: выделено имя без окончания, печать заменяет его.
    ex.selected = vec![t.0.join("assets/a.svg")];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::F2, Modifiers::NONE)],
    );
    frame(&ctx, &mut ex, &mut time, vec![]);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::Text("b".into())],
    );
    let outs = frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert!(t.0.join("assets/b.svg").is_file(), "{outs:?}");
    assert!(outs.contains(&Out::FilesChanged));
    let scene = std::fs::read_to_string(t.0.join("scenes/room.ron")).unwrap();
    assert!(scene.contains("\"../assets/b.svg\""), "{scene}");
    // Delete уносит в корзину, Ctrl+Z возвращает.
    assert_eq!(ex.selected, vec![t.0.join("assets/b.svg")]);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Delete, Modifiers::NONE)],
    );
    assert!(!t.0.join("assets/b.svg").exists());
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(t.0.join("assets/b.svg").is_file());
    // Enter на модели — открыть её в редакторе; на сцене 2D — в «Мире».
    ex.selected = vec![t.0.join("assets/m.rshape")];
    let outs = frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    assert!(
        outs.contains(&Out::Go(Link::file(t.0.join("assets/m.rshape")))),
        "{outs:?}"
    );
    ex.go(t.0.join("scenes"));
    frame(&ctx, &mut ex, &mut time, vec![]);
    ex.selected = vec![t.0.join("scenes/room.ron")];
    let outs = frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    assert!(
        outs.contains(&Out::Go(Link::file(t.0.join("scenes/room.ron")))),
        "{outs:?}"
    );
    // Сцена 3D — тоже уровень: во «Мир», а не в редактор моделей.
    ex.selected = vec![t.0.join("scenes/zal.ron")];
    let outs = frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    assert!(
        outs.contains(&Out::Go(Link::file(t.0.join("scenes/zal.ron")))),
        "{outs:?}"
    );
    // Назад — снова assets; новая папка сразу ждёт имя.
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::ArrowLeft, Modifiers::ALT)],
    );
    assert_eq!(ex.dir(), t.0.join("assets"));
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::N, Modifiers::COMMAND | Modifiers::SHIFT)],
    );
    // Окно «Создать»: имя выделено, печать заменяет его, Enter создаёт.
    assert_eq!(ex.creating.as_ref().map(|c| c.kind), Some(NewKind::Folder));
    frame(&ctx, &mut ex, &mut time, vec![]);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::Text("ящики".into())],
    );
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert!(t.0.join("assets/ящики").is_dir());
    assert!(ex.creating.is_none());
    // Модель с тем же именем через окно: вид меняется, окончание дописывается.
    ex.ask_create(t.0.join("assets"), NewKind::Shape);
    frame(&ctx, &mut ex, &mut time, vec![]);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::Text("m".into())],
    );
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    frame(&ctx, &mut ex, &mut time, vec![]);
    // «m.rshape» уже есть: окно остаётся и говорит почему.
    let c = ex.creating.as_ref().expect("окно открыто");
    assert!(
        c.error.as_deref().is_some_and(|e| e.contains("уже есть")),
        "{c:?}"
    );
    ex.creating = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    // Отмена убирает папку, повтор (Ctrl+Y) возвращает её.
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(!t.0.join("assets/ящики").exists(), "{:?}", ex.note);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Y, Modifiers::COMMAND)],
    );
    assert!(t.0.join("assets/ящики").is_dir());
    // Поиск находит во вложенных папках.
    ex.search = "room".into();
    ex.go(t.0.clone());
    ex.search = "room".into();
    ex.refresh();
    frame(&ctx, &mut ex, &mut time, vec![]);
    let names: Vec<_> = ex.items().iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["room.ron"]);
}

/// Рамка мышью с пустого места выбирает плитки, которых коснулась.
/// Таблица данных из папки `data` подписана «таблица» и открывается во «Данных» (Д.1).
#[test]
fn data_table_opens_in_data_tab() {
    let eda = reyvec_data::EXAMPLE
        .iter()
        .find(|(f, _)| *f == "eda.rtable")
        .unwrap()
        .1;
    let t = project(&[("data/eda.rtable", eda)]);
    let mut ex = Explorer::new(Some(&t.0));
    let item = Item::read(t.0.join("data/eda.rtable")).unwrap();
    assert_eq!(item.kind, "таблица");
    ex.open_item(&t.0.join("data/eda.rtable"));
    assert_eq!(
        ex.out,
        vec![Out::Go(Link::file(t.0.join("data/eda.rtable")))]
    );
}

#[test]
fn band_selects_tiles() {
    let t = project(&[
        ("assets/a.svg", ""),
        ("assets/b.svg", ""),
        ("assets/c.svg", ""),
    ]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    frame(&ctx, &mut ex, &mut time, vec![]);
    frame(&ctx, &mut ex, &mut time, vec![]);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let start = pos2(900.0, 600.0);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::PointerMoved(start)],
    );
    frame(&ctx, &mut ex, &mut time, vec![button(start, true)]);
    for p in [pos2(850.0, 500.0), pos2(500.0, 300.0), pos2(380.0, 150.0)] {
        frame(&ctx, &mut ex, &mut time, vec![egui::Event::PointerMoved(p)]);
    }
    // Рамка от (380, 150) до (900, 600) задевает вторую и третью плитки, но не первую.
    let mut got: Vec<_> = ex.selected.iter().map(|p| pf::file_name(p)).collect();
    got.sort();
    assert_eq!(got, ["b.svg", "c.svg"]);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![button(pos2(380.0, 150.0), false)],
    );
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert!(ex.band.is_none());
    assert_eq!(ex.selected.len(), 2);
}

#[test]
fn open_scene_cannot_move_and_root_is_fixed() {
    let t = project(&[("scenes/room.ron", "x"), ("assets/a.svg", "")]);
    let ex = Explorer::new(Some(&t.0));
    let scene = t.0.join("scenes/room.ron");
    let busy = Busy {
        scene: Some(&scene),
        scene_dirty: false,
    };
    assert!(ex.blocked(std::slice::from_ref(&scene), &busy).is_some());
    assert!(ex.blocked(&[t.0.join("scenes")], &busy).is_some());
    assert!(ex.blocked(&[t.0.join("assets/a.svg")], &busy).is_none());
}

#[test]
fn words_sizes_and_order() {
    assert_eq!(things_word(1), "1 элемент");
    assert_eq!(things_word(3), "3 элемента");
    assert_eq!(things_word(11), "11 элементов");
    assert_eq!(size_text(2048), "2.0 КБ");
    assert_eq!(civil(0), (1970, 1, 1));
    assert_eq!(civil(20_000), (2024, 10, 4));
    assert_eq!(natural("сцена 2", "сцена 10"), std::cmp::Ordering::Less);
    assert_eq!(natural("B", "a"), std::cmp::Ordering::Greater);
}

/// Быстрый просмотр (А.1): пробел открывает выбранный файл, стрелка ведёт просмотр к
/// соседнему, Esc закрывает, пробел ещё раз — тоже; Enter открывает файл и закрывает просмотр.
#[test]
fn space_looks_arrows_follow_and_esc_closes() {
    let t = project(&[("assets/b.luau", "-- скрипт\nprint(1)\n")]);
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255]))
        .save(t.0.join("assets/a.png"))
        .unwrap();
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    ex.go(t.0.join("assets"));
    frame(&ctx, &mut ex, &mut time, vec![]);
    let a = t.0.join("assets/a.png");
    let b = t.0.join("assets/b.luau");
    // Пробел без выбранного — ничего.
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Space, Modifiers::NONE)],
    );
    assert!(!ex.look.open);
    ex.selected = vec![a.clone()];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Space, Modifiers::NONE)],
    );
    assert!(ex.look.open);
    let wait = |ex: &mut Explorer, time: &mut f64, want: &str| {
        for _ in 0..200 {
            frame(&ctx, ex, time, vec![]);
            if ex.look.state() == want {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("просмотр так и не стал «{want}»: {}", ex.look.state());
    };
    assert_eq!(ex.look.shown(), Some(a.as_path()));
    wait(&mut ex, &mut time, "картинка");
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::ArrowRight, Modifiers::NONE)],
    );
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(ex.look.shown(), Some(b.as_path()));
    wait(&mut ex, &mut time, "текст");
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Escape, Modifiers::NONE)],
    );
    assert!(!ex.look.open);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Space, Modifiers::NONE)],
    );
    assert!(ex.look.open);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Space, Modifiers::NONE)],
    );
    assert!(!ex.look.open);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Space, Modifiers::NONE)],
    );
    let out = frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    assert!(!ex.look.open);
    assert!(out.iter().any(|o| matches!(o, Out::Go(_))), "{out:?}");
}

/// Брошенный файл, как его отдаёт egui-winit.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Файлы из Windows (А.3): брошенные в окно копируются в открытую папку и выбираются; MP3
/// сразу предлагается конвертировать; Ctrl+Z уносит копии. В корне «Проект» — в `assets`.
#[test]
fn files_dropped_from_windows_are_copied_and_mp3_offers_convert() {
    let t = project(&[("scenes/room.ron", "()")]);
    let outside = project(&[("note.txt", "привет")]);
    let mp3 = outside.0.join("тон.mp3");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/ton.mp3"),
        &mp3,
    )
    .unwrap();
    let txt = outside.0.join("note.txt");
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    ex.go(t.0.clone());
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert!(ex.is_root(&ex.dir.clone()), "открыт корень проекта");
    let drop = |ex: &mut Explorer, time: &mut f64, files: &[&PathBuf]| {
        *time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            time: Some(*time),
            dropped_files: files
                .iter()
                .map(|p| {
                    std::sync::Arc::new(Dropped((*p).clone()))
                        as std::sync::Arc<dyn egui::DroppedFile + Send + Sync>
                })
                .collect(),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ex.draw(ui, &Busy::default());
        });
        out.textures_delta.clear();
    };
    drop(&mut ex, &mut time, &[&mp3, &txt]);
    // Из корня каждый файл едет в папку своего вида: звук в assets/sounds, текст в assets.
    let assets = t.0.join("assets");
    let sounds = assets.join("sounds");
    assert_eq!(ex.dir, sounds, "открыта папка первого файла");
    assert!(sounds.join("тон.mp3").is_file() && assets.join("note.txt").is_file());
    assert!(mp3.is_file(), "исходник остался на месте");
    assert_eq!(ex.selected, vec![sounds.join("тон.mp3")]);
    assert!(ex.converting.is_some(), "MP3 — окно «Конвертировать…»");
    // Esc закрывает окно, файлы остаются как есть.
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Escape, Modifiers::NONE)],
    );
    assert!(ex.converting.is_none());
    // Ещё раз тот же текст из assets — копия рядом, без окна конвертации.
    ex.go(assets.clone());
    drop(&mut ex, &mut time, &[&txt]);
    assert!(assets.join("note - копия.txt").is_file());
    assert!(ex.converting.is_none());
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(!assets.join("note - копия.txt").exists());
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(!sounds.join("тон.mp3").exists() && !assets.join("note.txt").exists());
}

/// Стандартные папки (структура проекта): появляются в открытом проекте, их нельзя
/// переименовать или удалить, а созданное в корне уходит в папку своего вида.
#[test]
fn standard_folders_are_made_locked_and_used_for_new_files() {
    let t = project(&[("scenes/room.ron", "()"), ("assets/svg/a.svg", "")]);
    let mut ex = Explorer::new(Some(&t.0));
    for s in crate::editor::project::STANDARD {
        assert!(t.0.join(s).is_dir(), "есть {s}");
    }
    let busy = Busy::default();
    for s in ["assets/sounds", "scenes/scripts", "story", "ui"] {
        assert!(ex.blocked(&[t.0.join(s)], &busy).is_some(), "{s} закрыта");
    }
    assert!(
        ex.blocked(&[t.0.join("assets/svg")], &busy).is_none(),
        "своя папка — свободна"
    );
    ex.go(t.0.clone());
    ex.list(0.0);
    let top: Vec<_> = ex.items().iter().map(|i| i.name.as_str()).collect();
    assert_eq!(top, ["assets", "data", "scenes", "story", "ui"]);
    ex.create_named(&t.0.clone(), "ход", NewKind::Script)
        .unwrap();
    assert!(t.0.join("scenes/scripts/ход.luau").is_file());
    assert_eq!(ex.dir, t.0.join("scenes/scripts"));
}

/// Тема и стили экранов создаются со своими окончаниями `.ruit` и `.ruis` (Роман
/// 2026-12-11: «файлы темы и стилей не имеют расширений при создании») и из корня
/// проекта ложатся в `ui/themes` и `ui/styles`; экран их читает.
#[test]
fn theme_and_styles_are_created_with_their_endings() {
    let t = project(&[("ui/a.rui", "")]);
    let mut ex = Explorer::new(Some(&t.0));
    ex.create_named(&t.0.clone(), "лес", NewKind::Theme)
        .unwrap();
    ex.create_named(&t.0.clone(), "меню", NewKind::Styles)
        .unwrap();
    let theme = t.0.join("ui/themes/лес.ruit");
    let styles = t.0.join("ui/styles/меню.ruis");
    assert!(theme.is_file() && styles.is_file());
    std::fs::write(
        t.0.join("ui/a.rui"),
        "head { theme(\"themes/лес\") styles(\"styles/меню\") }\nscreen Main { Text(\"a\").color(var(accent)) }\n",
    )
    .unwrap();
    let screen = reyvec_ui::UiScreen::load(&t.0.join("ui"), "a.rui");
    assert!(screen.is_ok(), "{:?}", screen.err());
    assert_eq!(
        crate::editor::assets::kind_of("лес.ruit", false, false).0,
        "тема экранов"
    );
}

/// Фильтр (А.5): по виду — и во вложенных папках, папки не показываются; по метке; по
/// дате; снятый фильтр возвращает обычную папку.
#[test]
fn filter_by_kind_label_and_age_looks_into_subfolders() {
    let t = project(&[
        ("assets/a.png", ""),
        ("assets/b.wav", ""),
        ("assets/sounds/c.ogg", ""),
        ("assets/sounds/deep/d.mp3", ""),
        ("assets/e.luau", ""),
    ]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    ex.go(t.0.join("assets"));
    frame(&ctx, &mut ex, &mut time, vec![]);
    let names = |ex: &Explorer| {
        let mut v: Vec<String> = ex.items.iter().map(|i| i.name.clone()).collect();
        v.sort();
        v
    };
    assert_eq!(names(&ex), ["a.png", "b.wav", "e.luau", "sounds"]);
    ex.filter.groups = vec![filter::Group::Sounds];
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["b.wav", "c.ogg", "d.mp3"]);
    ex.filter.groups.push(filter::Group::Code);
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["b.wav", "c.ogg", "d.mp3", "e.luau"]);
    // Метка 2 только у c.ogg (метки читаются из файла проекта при перечитывании папки).
    let project = t.0.clone();
    ex.labels
        .set(&project, &[t.0.join("assets/sounds/c.ogg")], 2, true);
    ex.labels.save(&project).unwrap();
    ex.filter.label = Some(2);
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["c.ogg"]);
    // Файлы только что созданы: «за сутки» их оставляет.
    ex.filter = filter::Filter {
        age: filter::Age::Day,
        ..Default::default()
    };
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["a.png", "b.wav", "c.ogg", "d.mp3", "e.luau"]);
    ex.filter = filter::Filter::default();
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["a.png", "b.wav", "e.luau", "sounds"]);
}

/// Ступень готовности (Фб.6): ставится выбранным, едет с файлом при переименовании,
/// видна в фильтре «Готовность» (и «без отметки»), снимается.
#[test]
fn stages_mark_files_and_filter_them() {
    use crate::editor::labels::Stage;
    let t = project(&[
        ("models/дом.rshape", ""),
        ("models/ящик.glb", ""),
        ("models/old/камень.rrecipe", ""),
    ]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    ex.go(t.0.join("models"));
    frame(&ctx, &mut ex, &mut time, vec![]);
    let house = t.0.join("models/дом.rshape");
    let stone = t.0.join("models/old/камень.rrecipe");
    ex.selected = vec![house.clone(), stone.clone()];
    ex.set_stage(Some(Stage::Stub));
    ex.selected = vec![stone.clone()];
    ex.set_stage(Some(Stage::Done));
    assert_eq!(ex.stage(&house), Some(Stage::Stub));
    assert_eq!(ex.stage(&stone), Some(Stage::Done));
    let names = |ex: &Explorer| {
        let mut v: Vec<String> = ex.items.iter().map(|i| i.name.clone()).collect();
        v.sort();
        v
    };
    // Фильтр ищет и во вложенных папках.
    ex.filter.stage = Some(Some(Stage::Done));
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["камень.rrecipe"]);
    ex.filter.stage = Some(None);
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["ящик.glb"]);
    // Переименовали — ступень у нового имени.
    ex.filter = filter::Filter::default();
    let busy = Busy::default();
    ex.rename(house.clone(), "дом2.rshape".into(), &busy);
    let house2 = t.0.join("models/дом2.rshape");
    assert_eq!(ex.stage(&house2), Some(Stage::Stub));
    assert_eq!(ex.stage(&house), None);
    ex.selected = vec![house2.clone()];
    ex.set_stage(None);
    assert_eq!(ex.stage(&house2), None);
    assert_eq!(ex.labels.stage_counts(), [0, 0, 1]);
}

/// «Быстрый доступ» (А.6): открытый файл попадает в недавние, закреплённая папка
/// запоминается в `.dostup.ron`, переименование папки ведёт запись за ней.
#[test]
fn quick_access_remembers_pins_and_recent_and_follows_renames() {
    let t = project(&[("assets/zvuki/a.ogg", ""), ("assets/b.luau", "")]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    let sounds = t.0.join("assets/zvuki");
    let b = t.0.join("assets/b.luau");
    ex.go(t.0.join("assets"));
    frame(&ctx, &mut ex, &mut time, vec![]);
    ex.quick.set_pinned(&t.0.clone(), &sounds, true);
    ex.selected = vec![b.clone()];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    let saved = std::fs::read_to_string(t.0.join(quick::FILE)).unwrap();
    assert!(
        saved.contains("assets/zvuki") && saved.contains("assets/b.luau"),
        "{saved}"
    );
    assert!(ex.quick.is_pinned(&t.0, &sounds));
    // Переименование папки в проводнике — закрепление едет за ней.
    ex.selected = vec![sounds.clone()];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::F2, Modifiers::NONE)],
    );
    ex.renaming = Some((sounds.clone(), "audio".into(), false));
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    let audio = t.0.join("assets/audio");
    assert!(audio.is_dir(), "папка переименована");
    assert!(ex.quick.is_pinned(&t.0, &audio));
    // Новый проводник читает то же из файла.
    let again = Explorer::new(Some(&t.0));
    assert!(again.quick.is_pinned(&t.0, &audio));
}

/// Несколько файлов сразу (А.7): F2 при двух выбранных открывает окно, «Нумерация» и Enter
/// переименовывают оба одним шагом, Ctrl+Z возвращает оба имени.
#[test]
fn f2_with_several_selected_numbers_them_in_one_step() {
    let t = project(&[
        ("assets/b.svg", ""),
        ("assets/a.svg", ""),
        ("assets/c.svg", ""),
    ]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    let dir = t.0.join("assets");
    ex.go(dir.clone());
    frame(&ctx, &mut ex, &mut time, vec![]);
    ex.selected = vec![dir.join("b.svg"), dir.join("a.svg")];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::F2, Modifiers::NONE)],
    );
    let m = ex.many.as_mut().expect("окно открыто");
    // Порядок — как в папке (по имени), а не как выбирали.
    assert_eq!(m.files, [dir.join("a.svg"), dir.join("b.svg")]);
    m.mode = many::Mode::Number;
    m.base = "лист".into();
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    assert!(ex.many.is_none(), "окно закрылось");
    assert!(dir.join("лист 01.svg").is_file() && dir.join("лист 02.svg").is_file());
    assert!(!dir.join("a.svg").exists() && dir.join("c.svg").is_file());
    assert_eq!(ex.history().undo, Some("переименование: 2 элемента"));
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Z, Modifiers::COMMAND)],
    );
    assert!(dir.join("a.svg").is_file() && dir.join("b.svg").is_file());
}

/// «Не используются нигде» и «со ссылками на пропавшие» (А.4): по указателю ссылок.
#[test]
fn unused_assets_and_files_with_missing_links_are_found() {
    let t = project(&[
        (
            "scenes/room.ron",
            "(svg: \"../assets/svg/a.svg\", other: \"../assets/svg/нет.svg\")\n",
        ),
        ("scenes/hall.ron", "(svg: \"../assets/svg/a.svg\")\n"),
        ("assets/svg/a.svg", "<svg/>"),
        ("assets/svg/b.svg", "<svg/>"),
        ("assets/sounds/c.ogg", ""),
    ]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    let names = |ex: &Explorer| {
        let mut v: Vec<String> = ex.items.iter().map(|i| i.name.clone()).collect();
        v.sort();
        v
    };
    // В корне проекта — по всему проекту; сцены сюда не попадают.
    ex.go(t.0.clone());
    ex.filter.unused = true;
    // Указатель — одна служба на редактор: тесты окна рядом могут пересобрать его для
    // своего проекта, тогда собираем наш ещё раз.
    for _ in 0..50 {
        crate::editor::refs::rebuild_now(&t.0);
        ex.listed_at = None;
        frame(&ctx, &mut ex, &mut time, vec![]);
        if !ex.items.is_empty() {
            break;
        }
    }
    assert_eq!(names(&ex), ["b.svg", "c.ogg"]);
    ex.filter = filter::Filter {
        broken: true,
        ..Default::default()
    };
    ex.listed_at = None;
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(names(&ex), ["room.ron"]);
}

/// Поле нового имени не сдвигает плитки: те, что после переименуемой, остаются на местах
/// (раньше `ui.put` двигал раскладку, и хвост ряда съезжал вниз).
#[test]
fn rename_field_keeps_tiles_in_place() {
    let files: Vec<(String, &str)> = (0..7)
        .map(|i| (format!("assets/svg/f{i}.svg"), ""))
        .collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), *t)).collect();
    let t = project(&refs);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    ex.go(t.0.join("assets/svg"));
    for _ in 0..3 {
        frame(&ctx, &mut ex, &mut time, vec![]);
    }
    let before = ex.shown.clone();
    assert_eq!(before.len(), 7);
    let third = t.0.join("assets/svg/f3.svg");
    ex.selected = vec![third.clone()];
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::F2, Modifiers::NONE)],
    );
    assert!(ex.renaming.is_some(), "F2 начало переименование");
    for _ in 0..2 {
        frame(&ctx, &mut ex, &mut time, vec![]);
    }
    assert!(ex.renaming.is_some());
    assert_eq!(ex.shown, before, "плитки на тех же местах");
}

/// Удаление предупреждает о ссылках по общему указателю, не обходя проект заново;
/// ссылки изнутри удаляемой папки не считаются.
#[test]
fn delete_counts_outside_users_from_index() {
    let t = project(&[
        ("assets/pic.svg", "<svg/>"),
        ("assets/kit/a.svg", "<svg/>"),
        ("assets/kit/use.ron", "(pic: \"a.svg\")"),
        (
            "scenes/one.ron",
            "(pic: \"../assets/pic.svg\", k: \"../assets/kit/a.svg\")",
        ),
        ("scenes/two.ron", "(pic: \"../assets/pic.svg\")"),
    ]);
    let mut n = 0;
    for _ in 0..50 {
        crate::editor::refs::rebuild_now(&t.0);
        n = super::ops::refs_from_outside(&t.0, &[t.0.join("assets/pic.svg")]);
        if n == 2 {
            break;
        }
    }
    assert_eq!(n, 2, "две сцены ссылаются на картинку");
    let kit = super::ops::refs_from_outside(&t.0, &[t.0.join("assets/kit")]);
    assert_eq!(kit, 1, "только сцена снаружи папки");
}

/// «Движок» (Дв.3): полка видна отдельным корнем, внутри ничего не меняется, а
/// перетаскивание файла с полки на папку проекта — копия, полка остаётся как была.
#[test]
fn engine_shelf_is_read_only_and_drag_copies() {
    let t = project(&[("scenes/room.ron", "()")]);
    let shelf = project(&[("assets/fonts/main.ttf", "шрифт"), ("ui/empty.rui", "")]);
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    ex.shelf = Some(pf::normalize(&shelf.0));
    let s = ex.shelf.clone().unwrap();
    let font = s.join("assets/fonts/main.ttf");
    let mut time = 0.0;
    let root = ex.project.clone().unwrap();
    ex.go(s.join("assets/fonts"));
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert_eq!(ex.dir_title(), "fonts");
    // Перешли в «Движок»: он раскрыт, «Проект» свёрнут — и наоборот.
    assert!(ex.open.contains(&s) && ex.open.contains(&s.join("assets")));
    assert!(!ex.open.contains(&root), "«Проект» свернулся");
    ex.go(root.join("scenes"));
    assert!(ex.open.contains(&root) && !ex.open.contains(&s));
    ex.go(s.join("assets/fonts"));
    ex.go(s.clone());
    assert_eq!(ex.dir_title(), "Движок");
    let busy = Busy::default();
    assert!(ex.is_fixed(&font) && ex.is_fixed(&s));
    assert!(ex.blocked(std::slice::from_ref(&font), &busy).is_some());
    // Удалить, создать, вставить внутрь — нельзя.
    ex.delete_items(vec![font.clone()], &busy);
    assert!(font.is_file());
    ex.ask_create(s.join("ui"), NewKind::Script);
    assert!(ex.creating.is_none());
    ex.clipboard = Some((vec![t.0.join("scenes/room.ron")], false));
    ex.paste_into(s.join("ui"), &busy);
    assert!(!s.join("ui/room.ron").exists());
    // Перетащили шрифт на assets/fonts проекта — копия.
    let fonts = t.0.join("assets/fonts");
    ex.move_into(vec![font.clone()], &fonts, &busy);
    assert!(fonts.join("main.ttf").is_file(), "копия в проекте");
    assert!(font.is_file(), "на полке остался");
}

/// Значки проводника — из Lucide: у каждого есть имя в наборе.
#[test]
fn explorer_glyphs_are_lucide_icons() {
    use Glyph::*;
    for g in [
        Back, Forward, Up, Refresh, Search, Cut, Copy, Paste, Rename, Trash, Undo, Redo, Folder,
        Tiles, List, NewFile, Import, Close,
    ] {
        assert!(reyvec_icons::has(g.lucide()), "{g:?} → {}", g.lucide());
    }
    for n in ["chevron-down", "chevron-right", "folder-lock"] {
        assert!(reyvec_icons::has(n), "{n}");
    }
}

/// Дв.5: «Сделать копию в проекте» кладёт файл «Движка» в папку своего вида и переводит
/// ссылки `engine:/` на копию; «Вернуть базовый» — обратно; оба шага отменяются Ctrl+Z.
#[test]
fn engine_file_copies_into_project_and_back() {
    let t = project(&[
        (
            "ui/main.rui",
            "screen Main {\n  Text(\"А\").font(\"engine:/fonts/a.ttf\")\n}\n",
        ),
        (
            "scenes/room.rscene",
            "(font: \"engine:/fonts/a.ttf\", other: \"x\")",
        ),
    ]);
    let shelf = project(&[("fonts/a.ttf", "шрифт")]);
    pf::set_test_shelf(Some(shelf.0.clone()));
    let mut ex = Explorer::new(Some(&t.0));
    ex.shelf = Some(pf::normalize(&shelf.0));
    let root = ex.project.clone().unwrap();
    let base = pf::normalize(&shelf.0.join("fonts/a.ttf"));
    let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
    let copy = root.join("assets/fonts/a.ttf");

    ex.copy_from_base(&base);
    assert!(copy.is_file() && base.is_file());
    assert!(
        read("ui/main.rui").contains("\"../assets/fonts/a.ttf\""),
        "{}",
        read("ui/main.rui")
    );
    assert_eq!(
        read("scenes/room.rscene"),
        "(font: \"../assets/fonts/a.ttf\", other: \"x\")"
    );
    assert_eq!(pf::base_of(&copy), Some(base.clone()));

    ex.undo();
    assert!(!copy.exists());
    assert!(read("ui/main.rui").contains("\"engine:/fonts/a.ttf\""));
    ex.redo();
    assert!(copy.is_file());
    assert!(read("scenes/room.rscene").contains("../assets/fonts/a.ttf"));

    ex.back_to_base(&copy);
    assert!(!copy.exists(), "копия в корзине");
    assert_eq!(
        read("scenes/room.rscene"),
        "(font: \"engine:/fonts/a.ttf\", other: \"x\")"
    );
    assert!(read("ui/main.rui").contains("\"engine:/fonts/a.ttf\""));
    ex.undo();
    assert!(copy.is_file());
    assert!(read("ui/main.rui").contains("\"../assets/fonts/a.ttf\""));
    pf::set_test_shelf(None);
}

/// А.10: «Что использует» и копия в другой проект со всеми зависимостями по цепочке;
/// чужое не перезаписывается, файлы «Движка» не копируются.
#[test]
fn copy_to_other_project_takes_dependencies() {
    let t = project(&[
        ("project.ron", "()"),
        (
            "scenes/room.rscene",
            "(img: \"../assets/pictures/box.png\", script: \"scripts/door.luau\", font: \"engine:/fonts/a.ttf\")",
        ),
        ("scenes/scripts/door.luau", "-- \"../../ui/hud.rui\"\n"),
        (
            "ui/hud.rui",
            "screen Hud { Image(\"../assets/pictures/icon.png\") }",
        ),
        ("assets/pictures/box.png", "box"),
        ("assets/pictures/icon.png", "icon"),
        ("assets/pictures/unused.png", "x"),
    ]);
    let other = project(&[
        ("project.ron", "()"),
        ("assets/pictures/icon.png", "icon"),
        ("assets/pictures/box.png", "другой"),
    ]);
    let shelf = project(&[("fonts/a.ttf", "шрифт")]);
    pf::set_test_shelf(Some(shelf.0.clone()));
    let mut ex = Explorer::new(Some(&t.0));
    let root = ex.project.clone().unwrap();
    let room = root.join("scenes/room.rscene");
    let uses = migrate::uses_of(&root, &room);
    assert_eq!(uses.len(), 3, "{uses:?}");

    let plan = migrate::plan(&root, std::slice::from_ref(&room), &other.0).unwrap();
    let rel: Vec<String> = plan
        .copy
        .iter()
        .map(|(f, _)| {
            f.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        rel,
        [
            "scenes/room.rscene",
            "scenes/scripts/door.luau",
            "ui/hud.rui"
        ]
    );
    assert_eq!(plan.same, 1, "icon.png уже есть такой же");
    assert_eq!(plan.clash, ["assets/pictures/box.png"]);
    assert_eq!(plan.engine, 1);
    assert!(
        migrate::plan(&root, std::slice::from_ref(&room), &root).is_err(),
        "тот же проект"
    );
    assert_eq!(migrate::run(&plan), Ok(3));
    assert!(other.0.join("scenes/scripts/door.luau").is_file());
    assert_eq!(
        std::fs::read_to_string(other.0.join("assets/pictures/box.png")).unwrap(),
        "другой"
    );
    assert!(!other.0.join("assets/pictures/unused.png").exists());

    ex.selected = vec![room];
    ex.ask_migrate();
    assert!(ex.migrating.is_some());
    pf::set_test_shelf(None);
}

/// А.12: «Здоровье проекта» находит одинаковые файлы, тяжёлые и неиспользуемые; сведение
/// одинаковых переводит ссылки на оставшийся и отменяется одним Ctrl+Z.
#[test]
fn project_health_finds_same_and_unused_files() {
    let t = project(&[
        ("scenes/one.rscene", "(img: \"../assets/pictures/x.png\")"),
        ("scenes/two.rscene", "(img: \"../assets/pictures/y.png\")"),
        ("assets/pictures/x.png", "одна и та же картинка"),
        ("assets/pictures/y.png", "одна и та же картинка"),
        ("assets/sounds/lost.wav", "звук, который никто не зовёт"),
        ("assets/video/broken.mp4", "не ролик"),
    ]);
    let mut ex = Explorer::new(Some(&t.0));
    let root = ex.project.clone().unwrap();
    let index = crate::editor::refs::Index::build(&root);
    let r = health::scan(&root, &index);
    assert_eq!(r.same.len(), 1, "{:?}", r.same);
    let names: Vec<String> = r.same[0].iter().map(|e| pf::file_name(&e.path)).collect();
    assert_eq!(names, ["x.png", "y.png"]);
    let unused: Vec<String> = r.unused.iter().map(|e| pf::file_name(&e.path)).collect();
    assert_eq!(unused, ["lost.wav", "broken.mp4"]);
    assert_eq!(pf::file_name(&r.heavy[0].path), "lost.wav");
    // Вд.5: ролик, который игра не покажет, — в своём списке с причиной.
    assert_eq!(r.bad_video.len(), 1);
    assert_eq!(pf::file_name(&r.bad_video[0].0.path), "broken.mp4");

    let keep = r.same[0][0].path.clone();
    let dup = r.same[0][1].path.clone();
    let done = pf::merge_same(&root, &keep, std::slice::from_ref(&dup)).unwrap();
    ex.did(done);
    let two = || std::fs::read_to_string(root.join("scenes/two.rscene")).unwrap();
    assert_eq!(two(), "(img: \"../assets/pictures/x.png\")");
    assert!(!dup.exists());
    ex.undo();
    assert!(dup.is_file());
    assert_eq!(two(), "(img: \"../assets/pictures/y.png\")");
    ex.open_health();
    assert!(ex.health.is_some());
}

/// А.13: конвертация «вместо исходных» — ссылки переходят на новые файлы, исходные в
/// корзине; Ctrl+Z возвращает исходные и ссылки.
#[test]
fn convert_instead_of_originals_moves_links() {
    let t = project(&[(
        "scenes/room.rscene",
        "(a: \"../assets/sounds/a.wav\", b: \"../assets/sounds/b.wav\")",
    )]);
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut wavs = Vec::new();
    for name in ["a", "b"] {
        let path = t.0.join(format!("assets/sounds/{name}.wav"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..8000 {
            w.write_sample(((i as f32 * 0.2).sin() * 6000.0) as i16)
                .unwrap();
        }
        w.finalize().unwrap();
        wavs.push(path);
    }
    let ctx = ctx();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    frame(&ctx, &mut ex, &mut time, vec![]);
    ex.selected = wavs.clone();
    ex.ask_convert();
    ex.converting.as_mut().unwrap().replace = true;
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![key(Key::Enter, Modifiers::NONE)],
    );
    for _ in 0..200 {
        frame(&ctx, &mut ex, &mut time, vec![]);
        if ex.converting_job.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(ex.converting_job.is_none(), "конвертация закончилась");
    let room = || std::fs::read_to_string(t.0.join("scenes/room.rscene")).unwrap();
    assert_eq!(
        room(),
        "(a: \"../assets/sounds/a.ogg\", b: \"../assets/sounds/b.ogg\")"
    );
    assert!(wavs.iter().all(|w| !w.exists()), "исходные в корзине");
    assert!(t.0.join("assets/sounds/a.ogg").is_file());
    ex.undo();
    assert!(wavs.iter().all(|w| w.is_file()));
    assert!(!t.0.join("assets/sounds/a.ogg").exists());
    assert_eq!(
        room(),
        "(a: \"../assets/sounds/a.wav\", b: \"../assets/sounds/b.wav\")"
    );
}

/// А.14: настройки импорта картинки — записка `.rset` рядом; в плитках её не видно, она
/// едет с файлом при переименовании, удалении (и отмене) и копии; умолчания её убирают.
#[test]
fn import_note_travels_with_its_file() {
    use reyvec_files::import::{Filter, ImageSettings, ImportSettings};
    let t = project(&[("assets/pictures/hero.png", "png")]);
    let mut ex = Explorer::new(Some(&t.0));
    let root = ex.project.clone().unwrap();
    let png = root.join("assets/pictures/hero.png");
    let pixel = ImportSettings::Image(ImageSettings {
        filter: Filter::Pixel,
        max_side: Some(256),
        mipmaps: false,
    });
    settings::save(&png, &pixel).unwrap();
    let note = |p: &Path| reyvec_files::import::note_path(p);
    assert!(note(&png).is_file());
    assert_eq!(reyvec_files::import::settings_of(&png), Ok(Some(pixel)));
    let ctx = ctx();
    let mut time = 0.0;
    ex.go(root.join("assets/pictures"));
    frame(&ctx, &mut ex, &mut time, vec![]);
    let names: Vec<String> = ex.items().iter().map(|i| i.name.clone()).collect();
    assert_eq!(names, ["hero.png"], "записки не видно");

    let renamed = root.join("assets/pictures/герой.png");
    let done = pf::move_all(&root, vec![(png.clone(), renamed.clone())]).unwrap();
    ex.did(done);
    assert!(note(&renamed).is_file() && !note(&png).exists());
    ex.undo();
    assert!(note(&png).is_file());

    let done = pf::copy_into(&root, &root.join("assets"), std::slice::from_ref(&png)).unwrap();
    ex.did(done);
    assert!(
        note(&root.join("assets/hero.png")).is_file(),
        "копия с запиской"
    );

    let done = pf::trash(&root, std::slice::from_ref(&png)).unwrap();
    ex.did(done);
    assert!(!note(&png).exists(), "записка ушла в корзину с файлом");
    ex.undo();
    assert_eq!(reyvec_files::import::settings_of(&png), Ok(Some(pixel)));

    settings::save(&png, &ImportSettings::Image(ImageSettings::default())).unwrap();
    assert!(!note(&png).exists(), "умолчания — без записки");
}

/// Кадр проводника с деревом доступности: надписи всего, что видно (пункты меню тоже).
fn frame_labels(
    ctx: &egui::Context,
    ex: &mut Explorer,
    t: &mut f64,
    events: Vec<egui::Event>,
) -> Vec<(String, Rect)> {
    *t += 0.05;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
        time: Some(*t),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        ex.draw(ui, &Busy::default());
    });
    out.textures_delta.clear();
    out.platform_output
        .accesskit_update
        .map(|u| {
            u.nodes
                .iter()
                .filter_map(|(_, n)| {
                    let b = n.bounds()?;
                    let r = Rect::from_min_max(
                        pos2(b.x0 as f32, b.y0 as f32),
                        pos2(b.x1 as f32, b.y1 as f32),
                    );
                    Some((n.label()?.to_owned(), r))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// КМ.1: правый щелчок по краю строки файла (не по имени) выбирает этот файл и
/// открывает общее меню; меню не закрывается через кадр, «Переименовать» работает.
#[test]
fn right_click_anywhere_on_a_row_selects_and_opens_the_menu() {
    let t = project(&[("assets/a.svg", "<svg/>"), ("assets/b.svg", "<svg/>")]);
    let ctx = ctx();
    ctx.enable_accesskit();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    let a = t.0.join("assets/a.svg");
    let b = t.0.join("assets/b.svg");
    ex.go(t.0.join("assets"));
    for _ in 0..3 {
        frame(&ctx, &mut ex, &mut time, vec![]);
    }
    ex.selected = vec![a.clone()];
    frame(&ctx, &mut ex, &mut time, vec![]);
    let row = ex
        .shown
        .iter()
        .find(|(p, _)| *p == b)
        .map(|(_, r)| *r)
        .expect("строка b.svg видна");
    let at = pos2(row.right() - 4.0, row.center().y);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::PointerMoved(at)],
    );
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut ex,
            &mut time,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    let mut labels = Vec::new();
    for _ in 0..5 {
        labels = frame_labels(&ctx, &mut ex, &mut time, vec![]);
    }
    assert_eq!(ex.selected, vec![b.clone()], "правый щелчок выбрал b.svg");
    let rename = labels
        .iter()
        .find(|(l, _)| l.starts_with("Переименовать"))
        .unwrap_or_else(|| panic!("в меню нет «Переименовать»: {labels:?}"))
        .1;
    assert!(labels.iter().any(|(l, _)| l.starts_with("Удалить")));
    let at = rename.center();
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::PointerMoved(at)],
    );
    for pressed in [true, false] {
        frame(
            &ctx,
            &mut ex,
            &mut time,
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    assert_eq!(ex.renaming.as_ref().map(|r| r.0.clone()), Some(b));
}

/// Фб.1б: у выбранного рецепта в свойствах ручки генератора. «Другой» берёт следующее
/// число случайности, ползунок пишет файл, только когда его отпустили, комментарий в
/// начале файла остаётся.
#[test]
fn recipe_knobs_write_the_file_when_released() {
    let recipe = "// Забор для проверки.\n(\n    format: \"reyvec-recipe\",\n    version: 1,\n    \
                  generator: \"забор\",\n    generator_version: 1,\n    seed: 1,\n    \
                  params: { \"длина\": 4.0 },\n)\n";
    let t = project(&[("scenes/3d/models/забор.rrecipe", recipe)]);
    let ctx = ctx();
    ctx.enable_accesskit();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    let file = t.0.join("scenes/3d/models/забор.rrecipe");
    let read = || reyvec_sdf::recipe::RecipeFile::parse(&std::fs::read_to_string(&file).unwrap());
    ex.go(t.0.join("scenes/3d/models"));
    for _ in 0..3 {
        frame(&ctx, &mut ex, &mut time, vec![]);
    }
    ex.selected = vec![file.clone()];
    let mut labels = Vec::new();
    for _ in 0..3 {
        labels = frame_labels(&ctx, &mut ex, &mut time, vec![]);
    }
    let find = |labels: &[(String, Rect)], name: &str| {
        labels
            .iter()
            .find(|(l, _)| l == name)
            .unwrap_or_else(|| panic!("нет «{name}»: {labels:?}"))
            .1
    };
    assert!(labels.iter().any(|(l, _)| l == "Другой"), "{labels:?}");
    let click = |ctx: &egui::Context, ex: &mut Explorer, time: &mut f64, at: Pos2| {
        frame(ctx, ex, time, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(
                ctx,
                ex,
                time,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    };
    click(&ctx, &mut ex, &mut time, find(&labels, "Другой").center());
    assert_eq!(read().unwrap().seed, 2);
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .starts_with("// Забор для проверки.\n")
    );

    // Подписи ручек — простой текст без доступности, поэтому строку «длина» (первая
    // после числа случайности) ищем между «Другой» и «Ручки по умолчанию»: у забора
    // семь ручек, строки одной высоты.
    let labels = frame_labels(&ctx, &mut ex, &mut time, vec![]);
    let seed = find(&labels, "Другой");
    let reset = find(&labels, "Ручки по умолчанию");
    let step = (reset.center().y - seed.center().y) / 8.0;
    let start = pos2(reset.left() + 110.0 + 30.0, seed.center().y + step);
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::PointerMoved(start)],
    );
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
    );
    let end = start + vec2(60.0, 0.0);
    for k in 1..=4 {
        let at = start + vec2(15.0 * k as f32, 0.0);
        frame(
            &ctx,
            &mut ex,
            &mut time,
            vec![egui::Event::PointerMoved(at)],
        );
    }
    let length = |f: &reyvec_sdf::recipe::RecipeFile| match f.params.get("длина") {
        Some(reyvec_sdf::recipe::Value::Number(v)) => *v,
        other => panic!("{other:?}"),
    };
    assert_eq!(length(&read().unwrap()), 4.0, "пока тянут, файл прежний");
    assert!(ex.recipe_draft.is_some(), "правка в черновике");
    frame(
        &ctx,
        &mut ex,
        &mut time,
        vec![egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
    frame(&ctx, &mut ex, &mut time, vec![]);
    assert!(length(&read().unwrap()) > 4.0, "отпустили — записано");
    assert!(ex.recipe_draft.is_none());

    let labels = frame_labels(&ctx, &mut ex, &mut time, vec![]);
    click(
        &ctx,
        &mut ex,
        &mut time,
        find(&labels, "Ручки по умолчанию").center(),
    );
    let f = read().unwrap();
    assert!(f.params.is_empty());
    assert_eq!(f.seed, 2, "число случайности осталось");
}

/// Зф.4: у выбранного звука по рецепту справа ручки слоёв. «+ Слой» дописывает слой в
/// файл, «Убрать» убирает, комментарий в начале файла остаётся.
#[test]
fn sound_knobs_add_and_remove_layers() {
    use reyvec_app::for_editor::sound_recipe::Recipe;
    let sound = "// Дзынь для проверки.\n(format: \"reyvec-sound\", version: 1, layers: [(wave: Sine, pitch: 660.0)])\n";
    let t = project(&[("assets/sounds/дзынь.rsound", sound)]);
    let ctx = ctx();
    ctx.enable_accesskit();
    let mut ex = Explorer::new(Some(&t.0));
    let mut time = 0.0;
    let file = t.0.join("assets/sounds/дзынь.rsound");
    let read = || Recipe::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
    ex.go(t.0.join("assets/sounds"));
    for _ in 0..3 {
        frame(&ctx, &mut ex, &mut time, vec![]);
    }
    ex.selected = vec![file.clone()];
    let mut labels = Vec::new();
    for _ in 0..3 {
        labels = frame_labels(&ctx, &mut ex, &mut time, vec![]);
    }
    let find = |labels: &[(String, Rect)], name: &str| {
        labels
            .iter()
            .find(|(l, _)| l == name)
            .unwrap_or_else(|| panic!("нет «{name}»: {labels:?}"))
            .1
    };
    assert!(labels.iter().any(|(l, _)| l == "Послушать"), "{labels:?}");
    assert!(
        !labels.iter().any(|(l, _)| l == "Убрать"),
        "один слой не убрать"
    );
    let click = |ctx: &egui::Context, ex: &mut Explorer, time: &mut f64, at: Pos2| {
        frame(ctx, ex, time, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(
                ctx,
                ex,
                time,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    };
    click(&ctx, &mut ex, &mut time, find(&labels, "+ Слой").center());
    assert_eq!(read().layers.len(), 2);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("// Дзынь для проверки.\n"), "{text}");
    assert!(ex.sound_draft.is_none());
    let labels = frame_labels(&ctx, &mut ex, &mut time, vec![]);
    let remove = labels
        .iter()
        .filter(|(l, _)| l == "Убрать")
        .map(|(_, r)| *r)
        .next()
        .unwrap_or_else(|| panic!("нет «Убрать»: {labels:?}"));
    click(&ctx, &mut ex, &mut time, remove.center());
    let r = read();
    assert_eq!(r.layers.len(), 1);
    // Убран первый слой: остался новый, ровный тон 440 Гц.
    assert_eq!(
        r.layers[0].pitch,
        reyvec_app::for_editor::sound_recipe::Sweep::Fixed(440.0)
    );
}
