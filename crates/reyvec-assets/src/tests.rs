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
            path: PathBuf::new(),
            run,
        });
    }
    let order: Vec<u64> = std::iter::from_fn(|| heap.pop().map(|t| t.seq)).collect();
    assert_eq!(order, vec![2, 3, 1, 4]);
}
