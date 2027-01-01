use super::*;

/// Временная папка теста (удаляется в конце).
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("reyvec-assets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        // Время правки на некоторых дисках грубое: размер тоже входит в отметку, а
        // для одинакового размера тесты дописывают пробелы.
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Читатель для тестов: строка файла; строка `use: other.txt` подставляет другой файл.
#[derive(Default)]
struct Text;

static READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Loader for Text {
    type Out = String;
    fn load(&self, bytes: &[u8], cx: &mut LoadCx<'_>) -> Result<String, LoadError> {
        READS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let text =
            std::str::from_utf8(bytes).map_err(|e| LoadError::new(cx.path(), e.to_string()))?;
        let mut out = String::new();
        for (i, line) in text.lines().enumerate() {
            if let Some(name) = line.strip_prefix("use: ") {
                let path = cx.dir().join(name.trim());
                out.push_str(&cx.dep::<Text>(&path)?);
            } else if line.starts_with("bad") {
                return Err(LoadError::new(cx.path(), "плохая строка").at(i as u32 + 1, 1));
            } else {
                out.push_str(line);
            }
        }
        Ok(out)
    }
}

/// Тот же файл, прочитанный другим читателем: длина.
#[derive(Default)]
struct Len;

impl Loader for Len {
    type Out = usize;
    fn load(&self, bytes: &[u8], _: &mut LoadCx<'_>) -> Result<usize, LoadError> {
        Ok(bytes.len())
    }
}

#[test]
fn same_path_gives_same_id_whatever_the_slashes() {
    assert_eq!(
        AssetId::of_path(Path::new("models/stol.rshape")),
        AssetId::of_path(Path::new("./models\\stol.rshape"))
    );
    assert_ne!(
        AssetId::of_path(Path::new("models/stol.rshape")),
        AssetId::of_path(Path::new("models/stul.rshape"))
    );
    // Стабильно между запусками и машинами: FNV-1a от байтов пути.
    assert_eq!(stable_hash(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(stable_hash(b"a"), 0xaf63_dc4c_8601_ec8c);
}

#[test]
fn unchanged_file_is_read_once_and_change_reads_it_again() {
    let dir = Dir::new("once");
    let a = dir.write("a.txt", "один");
    let assets = Assets::with_workers(0);
    let first = assets.load_now::<Text>(&a).unwrap();
    let v1 = assets.version::<Text>(&a).unwrap();
    let again = assets.load_now::<Text>(&a).unwrap();
    assert!(
        Arc::ptr_eq(&first, &again),
        "второй раз — тот же готовый результат"
    );
    assert_eq!(assets.version::<Text>(&a), Some(v1));
    dir.write("a.txt", "один и два");
    let changed = assets.load_now::<Text>(&a).unwrap();
    assert_eq!(*changed, "один и два");
    assert!(assets.version::<Text>(&a).unwrap() > v1);
}

#[test]
fn change_of_a_dependency_rereads_the_file_that_uses_it() {
    let dir = Dir::new("deps");
    let leg = dir.write("leg.txt", "ножка");
    let table = dir.write("table.txt", "стол+\nuse: leg.txt");
    let assets = Assets::with_workers(0);
    assert_eq!(*assets.load_now::<Text>(&table).unwrap(), "стол+ножка");
    assert_eq!(
        assets.files_of::<Text>(&table),
        vec![table.clone(), leg.clone()]
    );
    dir.write("leg.txt", "ножка резная");
    assert_eq!(
        *assets.load_now::<Text>(&table).unwrap(),
        "стол+ножка резная"
    );
}

#[test]
fn invalidate_marks_the_file_and_everyone_who_uses_it() {
    let dir = Dir::new("invalidate");
    let leg = dir.write("leg.txt", "ножка");
    let table = dir.write("table.txt", "use: leg.txt");
    let other = dir.write("other.txt", "другое");
    let assets = Assets::with_workers(0);
    assets.load_now::<Text>(&table).unwrap();
    assets.load_now::<Text>(&other).unwrap();
    let marked = assets.invalidate(&leg);
    let mut want = vec![AssetId::of_path(&leg), AssetId::of_path(&table)];
    want.sort();
    assert_eq!(marked, want);
    let v = assets.version::<Text>(&other).unwrap();
    assets.load_now::<Text>(&other).unwrap();
    assert_eq!(
        assets.version::<Text>(&other),
        Some(v),
        "непричастный не перечитан"
    );
}

#[test]
fn errors_name_the_file_and_line_and_a_cycle_is_an_error() {
    let dir = Dir::new("errors");
    let bad = dir.write("bad.txt", "хорошо\nbad");
    let assets = Assets::with_workers(0);
    let e = assets.load_now::<Text>(&bad).unwrap_err();
    assert_eq!(e.line, Some(2));
    assert!(e.to_string().ends_with("bad.txt:2:1: плохая строка"), "{e}");
    let missing = assets.load_now::<Text>(&dir.0.join("нет.txt")).unwrap_err();
    assert!(missing.file.ends_with("нет.txt"));
    let a = dir.write("loop-a.txt", "use: loop-b.txt");
    dir.write("loop-b.txt", "use: loop-a.txt");
    let e = assets.load_now::<Text>(&a).unwrap_err();
    assert!(e.message.contains("по кругу"), "{e}");
}

#[test]
fn two_loaders_of_one_file_are_two_entries() {
    let dir = Dir::new("two");
    let a = dir.write("a.txt", "abc");
    let assets = Assets::with_workers(0);
    assert_eq!(*assets.load_now::<Text>(&a).unwrap(), "abc");
    assert_eq!(*assets.load_now::<Len>(&a).unwrap(), 3);
    assert_eq!(assets.len(), 2);
}

#[test]
fn background_requests_finish_and_are_reported_by_poll() {
    let dir = Dir::new("background");
    let assets = Assets::with_workers(3);
    let paths: Vec<PathBuf> = (0..20)
        .map(|i| dir.write(&format!("f{i}.txt"), &format!("файл {i}")))
        .collect();
    let handles: Vec<Handle<Text>> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| assets.request::<Text>(p, i as Priority))
        .collect();
    let mut seen = HashSet::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while seen.len() < handles.len() {
        seen.extend(assets.poll());
        assert!(std::time::Instant::now() < deadline, "фон не успел");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    for (i, h) in handles.iter().enumerate() {
        assert_eq!(*assets.get(h).unwrap().unwrap(), format!("файл {i}"));
    }
    // Свежий файл второй раз в очередь не встаёт.
    assets.request::<Text>(&paths[0], 0);
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(assets.poll().is_empty());
}

#[test]
fn higher_priority_goes_first() {
    let mut heap = BinaryHeap::new();
    let run: Run = |_, p| Err(LoadError::new(p, "-"));
    for (seq, priority) in [(1, 0), (2, 5), (3, 5), (4, -1)] {
        heap.push(Task {
            priority,
            seq,
            key: (AssetId(seq), TypeId::of::<Text>()),
            work: Work::File(PathBuf::new(), run),
        });
    }
    let order: Vec<u64> = std::iter::from_fn(|| heap.pop().map(|t| t.seq)).collect();
    assert_eq!(order, vec![2, 3, 1, 4]);
}

/// Производная для тестов: квадрат числа; 0 — «результата нет». Считает вызовы.
#[derive(Default)]
struct Square {
    calls: std::sync::atomic::AtomicUsize,
}

impl Derive for Square {
    type Input = u32;
    type Out = u64;
    fn key(&self, input: &u32) -> u64 {
        stable_hash_of(&("квадрат", *input))
    }
    fn derive(&self, input: &u32) -> Option<u64> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        (*input != 0).then(|| u64::from(*input) * u64::from(*input))
    }
}

fn calls(d: &Square) -> usize {
    d.calls.load(std::sync::atomic::Ordering::SeqCst)
}

#[test]
fn derive_many_counts_each_distinct_input_once_and_keeps_order() {
    let assets = Assets::with_workers(0);
    let d = Square::default();
    let inputs = [3, 5, 3, 0, 5, 7];
    let out = assets.derive_many(&d, &inputs);
    let values: Vec<Option<u64>> = out.iter().map(|o| o.as_deref().copied()).collect();
    assert_eq!(
        values,
        vec![Some(9), Some(25), Some(9), None, Some(25), Some(49)]
    );
    assert_eq!(calls(&d), 4, "3, 5, 0, 7 — по разу");
    assert!(Arc::ptr_eq(
        out[0].as_ref().unwrap(),
        out[2].as_ref().unwrap()
    ));
    // Второй раз (перезагрузка сцены) — всё готово, ничего не считается.
    assets.derive_many(&d, &inputs);
    assert_eq!(calls(&d), 4);
    assert_eq!(assets.derived_len::<Square>(), 4);
}

#[test]
fn forget_unused_drops_only_what_was_not_asked_since_last_time() {
    let assets = Assets::with_workers(0);
    let d = Square::default();
    assets.derive_many(&d, &[1, 2, 3]);
    assert_eq!(assets.forget_unused::<Square>(), 0, "всё просили");
    assets.derive_many(&d, &[2, 3, 4]);
    assert_eq!(assets.forget_unused::<Square>(), 1, "1 больше не нужна");
    assert!(!assets.has_derived::<Square>(d.key(&1)));
    assert!(assets.has_derived::<Square>(d.key(&4)));
}

#[test]
fn background_derived_respects_cancel_and_reports_by_poll() {
    let assets = Assets::with_workers(2);
    let d = Arc::new(Square::default());
    // Сначала снять, потом поставить — встаёт снова; снять до начала — не считается.
    let keys: Vec<u64> = (1..=50)
        .map(|i| assets.request_derived(d.clone(), i, i as Priority))
        .collect();
    let late = d.key(&1000);
    assets.cancel_derived::<Square>(&[late]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut seen = HashSet::new();
    while seen.len() < keys.len() {
        seen.extend(assets.poll_derived());
        assert!(std::time::Instant::now() < deadline, "фон не успел");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    for (i, k) in keys.iter().enumerate() {
        let n = i as u64 + 1;
        assert_eq!(
            assets.derived_by_key::<Square>(*k).as_deref(),
            Some(&(n * n))
        );
    }
    assert_eq!(calls(&d), 50);
}

#[test]
fn cancelled_task_is_skipped() {
    // Один поток занят долгой задачей, следующая снимается, пока ждёт.
    #[derive(Default)]
    struct Slow;
    impl Derive for Slow {
        type Input = u32;
        type Out = u32;
        fn key(&self, input: &u32) -> u64 {
            u64::from(*input)
        }
        fn derive(&self, input: &u32) -> Option<u32> {
            if *input == 1 {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Some(*input)
        }
    }
    let assets = Assets::with_workers(1);
    let d = Arc::new(Slow);
    assets.request_derived(d.clone(), 1, 10);
    std::thread::sleep(std::time::Duration::from_millis(50));
    let k2 = assets.request_derived(d.clone(), 2, 0);
    assets.cancel_derived::<Slow>(&[k2]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(assets.has_derived::<Slow>(1));
    assert!(
        !assets.has_derived::<Slow>(k2),
        "снятая задача не посчитана"
    );
}

#[test]
fn store_with_workers_is_dropped_and_its_threads_end() {
    let assets = Assets::with_workers(2);
    let weak = Arc::downgrade(&assets);
    let dir = Dir::new("drop");
    let a = dir.write("a.txt", "x");
    let h = assets.request::<Text>(&a, 0);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while assets.get(&h).is_none() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    drop(assets);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while weak.upgrade().is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "хранилище держат потоки"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn watch_marks_changed_files_and_reports_them() {
    let dir = Dir::new("watch");
    let leg = dir.write("leg.txt", "ножка");
    let table = dir.write("table.txt", "use: leg.txt");
    let assets = Assets::with_workers(0);
    assets.load_now::<Text>(&table).unwrap();
    let watch = assets.watch(&dir.0).unwrap();
    // Слежка на некоторых системах включается не мгновенно.
    std::thread::sleep(std::time::Duration::from_millis(200));
    std::fs::write(&leg, "ножка резная").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut changed = Vec::new();
    while !changed.iter().any(|p: &PathBuf| p.ends_with("leg.txt")) {
        changed.extend(watch.take_changes().into_iter().map(|c| c.path));
        assert!(
            std::time::Instant::now() < deadline,
            "слежка не сообщила о правке"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        assets.touched_by::<Text>(&table, &changed),
        "стол зависит от ножки"
    );
    assert!(!assets.touched_by::<Text>(&table, &[dir.0.join("other.txt")]));
    assert_eq!(*assets.load_now::<Text>(&table).unwrap(), "ножка резная");
}

/// Читатель с запиской рядом (`файл.note`), которой может и не быть (Ар.4г).
#[derive(Default)]
struct Noted;

impl Loader for Noted {
    type Out = bool;
    fn load(&self, _bytes: &[u8], cx: &mut LoadCx<'_>) -> Result<bool, LoadError> {
        let note = cx.path().with_extension("note");
        cx.depend(&note);
        Ok(note.exists())
    }
}

#[test]
fn a_note_that_appears_later_rereads_the_file() {
    let dir = Dir::new("noted");
    let model = dir.write("m.glb", "модель");
    let assets = Assets::with_workers(0);
    assert!(!*assets.load_now::<Noted>(&model).unwrap());
    dir.write("m.note", "up: z");
    assert!(
        *assets.load_now::<Noted>(&model).unwrap(),
        "записка появилась"
    );
    assert_eq!(assets.files_of::<Noted>(&model)[1], dir.0.join("m.note"));
}

#[test]
fn forget_unused_files_drops_what_the_new_scene_did_not_take() {
    let dir = Dir::new("forget-files");
    let a = dir.write("a.txt", "а");
    let b = dir.write("b.txt", "б");
    let assets = Assets::with_workers(0);
    let held = assets.load_now::<Text>(&a).unwrap();
    assets.load_now::<Text>(&b).unwrap();
    assets.load_now::<Noted>(&b).unwrap();
    // Первая сцена взяла обе: ничего не забыто, отметки сброшены.
    assert_eq!(assets.forget_unused_files::<Text>(), 0);
    // Новая сцена берёт только `a`: `b` забыт, другой читатель того же файла — нет.
    assets.load_now::<Text>(&a).unwrap();
    assert_eq!(assets.forget_unused_files::<Text>(), 1);
    assert_eq!(assets.files_len::<Text>(), 1);
    assert_eq!(assets.files_len::<Noted>(), 1);
    // Кто держал значение, держит его и дальше.
    assert_eq!(held.as_str(), "а");
}

#[test]
fn uses_file_knows_links_and_missing_files() {
    let dir = Dir::new("uses-file");
    let model = dir.write("m.glb", "модель");
    let assets = Assets::with_workers(0);
    assert!(!assets.uses_file(&model), "ещё не читали");
    assets.load_now::<Noted>(&model).unwrap();
    assert!(assets.uses_file(&model));
    // Записки нет, но её появление — правка модели.
    assert!(assets.uses_file(&dir.0.join("m.note")));
    assert!(!assets.uses_file(&dir.0.join("чужой.glb")));
    // Файла нет вовсе: запись с ошибкой тоже помнит путь (файл создадут — перечитать).
    let _ = assets.load_now::<Noted>(&dir.0.join("будет.glb"));
    assert!(assets.uses_file(&dir.0.join("будет.glb")));
}
