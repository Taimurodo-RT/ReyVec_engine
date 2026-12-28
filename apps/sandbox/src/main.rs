//! Песочница ReyVec: программа, которую запускают для проверки каждого этапа.
//!
//! Окно с тестовыми сценами (клавиши 0–9): треугольник и спрайты с текстурами
//! (этап 2), векторные фигуры, перетекание, слои, маски, SVG, фигуры Motif, поток новых фигур,
//! текст и стресс-тест на 10 000 фигур (этап 3). Камера векторных сцен: колесо мыши
//! приближает, перетаскивание левой кнопкой двигает, R возвращает. FPS в заголовке, панель счётчиков (F1 прячет).
//! Шейдеры можно править на ходу: после сохранения файла картинка обновится.
//!
//! Флаги:
//! - `--list-gpus`: показать видеокарты и выйти;
//! - `--repeat-check`: проверка повтора мира без окна (Дт.1) и выход;
//! - `--replay <файл или папка>`: проиграть запись игры без окна (Дт.2) и сверить итог —
//!   тест из записи (Дт.7) — и выйти;
//! - `--video <файл>`: проверить ролик AV1 без окна (Вд.1): сведения, скорость распаковки,
//!   кадр из середины в PNG — и выйти;
//! - `--gpu <номер или часть названия>`: выбрать видеокарту, например `--gpu radeon`;
//! - `--no-vsync`: без вертикальной синхронизации (показывает предельный FPS);
//! - `--no-hot-reload`: не следить за файлами шейдеров;
//! - `--no-tracy`: не ждать подключения программы Tracy;
//! - `--scene gpu|vector|morph|layers|masks|svg|motif|stream|text|stress|stress-morph|light|lamps|blobs|lab|file|3d`: с какой сцены начать (по умолчанию `vector`);
//! - `--project <папка>`: проект игры (Пр.1): папка с файлом `project.ron`. Игра берёт из него
//!   имя для заголовка окна и первую сцену и начинает с главного меню `ui/menu.rui` (Пр.4);
//! - `--no-menu`: с проектом — сразу в первую сцену, без главного меню;
//! - без флагов, если рядом с программой есть папка `game` с файлом `project.ron` (архив
//!   игры, Дм.7), — то же, что `--project game`: двойной щелчок по программе открывает игру;
//! - `--scene-file <файл.ron>`: свой файл сцены для сцены «из файла» (клавиша N); без него
//!   берётся `scenes/first-room.rscene` из папки проекта. После сохранения файла сцена обновляется;
//!   в этой сцене N ещё раз — следующий файл из той же папки (например, полигон физики
//!   `scenes/physics-polygon.rscene`), Q (держать) тащит тела к курсору, Y — взрыв у курсора,
//!   F5 — сохранить, F9 — загрузить (9.12, `settings/saves/<сцена>.ron` рядом с программой),
//!   Tab — сменить героя, если их в сцене несколько (9.13б, сцена `scenes/two-heroes.rscene`);
//! - `--world-file <файл.ron>`: файл уровня (С.1, С.4): с объёмом и листом начинает со
//!   сцены «из файла» — лист в кадре объёма, F2 меняет плоский вид на объёмный и
//!   обратно; I — тот же мир облётом;
//! - `--space-file <файл.ron>`: свой файл объёмной сцены «3D» (клавиша I); без него берётся
//!   `scenes/3d/space.rspace` из папки проекта. После сохранения файла сцена обновляется;
//! - `--msaa off|2|4|8`: сглаживание сцены (по умолчанию 2 на встроенной видеокарте, 4 на остальных);
//! - `--editor-edges`: сводить края MSAA «как в редакторах» (своим проходом, дороже);
//! - `--fill shape|triangles|stencil`: как рисовать заливки векторных фигур (по умолчанию
//!   у каждой фигуры свой способ, остальные варианты для сравнения);
//! - `--svg <файл>`: свой рисунок SVG в сцене «SVG»;
//! - `--motif <файл>`: свои перетекающие фигуры (`*.reyvec.json`) или клипы персонажа
//!   (`*.reyvec-clips.json`) от Motif в сцене «Motif»;
//! - `--zoom`: лупа векторной сцены (увеличение в 8 раз у края сердца);
//! - `--validation`: включить слои валидации Vulkan (нужен Vulkan SDK);
//! - `--frames <N>`: закрыть окно после N кадров;
//! - `--seconds <S>`: закрыть окно через S секунд;
//! - `--scenario <файл>`: игра играет сама по шагам из файла (меню, клавиши, снимки,
//!   проверки героя, замеры), итоги — в папку `--out <папка>`; шаги описаны в
//!   `crates/reyvec-app/src/scenario.rs`;
//! - `--fixed-fps <N>`: ровный шаг (Бп.1): каждый кадр — ровно 1/N секунды игры, логика
//!   идёт с кадрами шаг в шаг;
//! - `--fast`: быстрый прогон (Бп.1): ровный шаг 60, без vsync и без звука — игра идёт
//!   так быстро, как рисует видеокарта;
//! - `--hidden`: окно не показывается (Бп.2), игра рисуется и проходит сценарий как обычно;
//! - `--movie <файл.avi|.mp4|.webm>`: записать каждый кадр в ролик (Рл.1); включает ровный
//!   шаг 60 (или `--fixed-fps`), выключает vsync; звук игры идёт в ролик, а не в колонки;
//!   `.mp4`/`.webm` после прогона пережимает ffmpeg (Рл.3), без него остаётся `.avi`;
//! - `--snapshot <файл.png>`: нарисовать кадр без окна и сохранить его в файл
//!   (`--time <S>`: момент сцены, `--size <ШxВ>`: размер, по умолчанию 1280x720;
//!   `--level-view sdf|field|triangles`: сцена из файла в 2.5D-виде, рисуется так);
//! - `--model-views <модель>`: снять модель (`.rshape`, `.rrecipe`, `.clay` из папки
//!   `models`) с четырёх сторон без окна и сложить листом 2×2 (Фб.3; `--out <папка>`,
//!   `--size` — размер одного вида, по умолчанию 960x540);
//! - `--sprites <модель|сцена.rspace> [сторон]`: спрайты по кругу без окна (Сп.1) —
//!   модель или каждый предмет-ссылка сцены с 8 (или N) сторон на прозрачном фоне, кадры
//!   и лист `лист.png` с описанием `лист.ron` (`--out`, `--size`, по умолчанию 256x256);
//! - `--version`: показать версию.

use std::process::ExitCode;

mod field_bench;
mod isoclay_bench;
mod lab;
mod video_check;

const GIT_COMMIT: &str = env!("REYVEC_GIT_COMMIT");

const HELP: &str = "\
Песочница ReyVec

Запуск: reyvec-sandbox [флаги]

  --list-gpus            показать видеокарты и выйти
  --repeat-check         без окна: 8 сцен по 10 секунд игры дважды, совпадает ли мир
                         до бита и с эталоном (проверка повтора), и выйти
  --replay <файл|папка>  без окна: проиграть запись игры (.rreplay, консоль «запись»),
                         проходится ли она (тот же выход, герой жив) и совпал ли мир
                         до бита; папка — все записи в ней (games\\demo\\tests\\replays)
  --bots <сцена> [N]     без окна: бот проходит уровень N раз (по умолчанию 100), каждый
                         раз со своим зерном, и пишет отчёт: сколько прошли, за сколько
                         секунд, сколько раз погибал герой, какие награды брал
                         (пример: --bots scenes\\vitrina\\arena-1.rscene 200); после N —
                         привычка бота: агрессор, исследователь, собиратель, спидраннер,
                         ломатель или «все» — строка отчёта на каждую и где застревал
  --economy <проект> [дни]  без окна: прогон экономики — рынок по таблицам «Товары» и
                         «Участники рынка» на столько игровых дней (по умолчанию 100):
                         цены, запасы, нехватки, кто разоряется (пример: --economy games\\demo)
  --residents <проект> [сколько] [число]  без окна: фабрика жителей — по таблицам
                         «Профессии» и «Имена» столько жителей (по умолчанию 200) из числа
                         случайности (по умолчанию 1), семьями; пишет таблицу data/zhiteli
                         и сводку (пример: --residents games\\demo 200)
  --town <проект> [дни] [число]  без окна: город без игрока — жители фабрики (200, то же
                         число случайности) живут столько дней (по умолчанию 30): доход,
                         еда, смена работы, переезды, ссоры, драки; журнал и итог, потом
                         слухи: сколько жителей знает о каждой новости и что рассказывают
                         (пример: --town games\\demo 30)
  --town-day <проект> [число]  без окна: сутки города — где 200 жителей фабрики в каждый
                         час: сколько спят, сколько людей в каждом районе, кто на работе
                         в 10:00 (пример: --town-day games\\demo)
  --factions <проект> [дни] [число]  без окна: фракции города по таблице «Фракции» —
                         ход раз в день: сила от районов, стычки врагов, кто какой район
                         отбил; карта в начале и в конце, журнал (пример: --factions
                         games\\demo 30)
  --levels <проект> [опыт]  без окна: кривая уровней героя (таблица «Уровни героя»):
                         опыт, шаг, награды и сколько врагов разбить, если за врага
                         столько опыта (по умолчанию 5); пример: --levels games\\demo
  --save <проект|файл> [запись=значение …]  без окна: сохранение игры таблицей — уровень,
                         монеты, герой, память игры с названиями предметов; правки
                         hp=5, coins=40, item.mech=1, item.mech= (убрать) пишут файл
                         (старый остаётся рядом .bak); пример: --save games\\demo
  --lore <проект> [имя]  без окна: энциклопедия мира — персонажи, места, задания, вещи,
                         события и где каждый упомянут (диалоги, описания, сцены); с именем —
                         одна карточка; весь список пишется в settings/entsiklopediya.md
                         (пример: --lore games\\demo мастер)
  --talk <проект> <диалог> [имя=значение …] [vs имя=значение …]  без окна: проиграть
                         разговор с такими переменными; с vs — два раза, ответы столбцами,
                         разница помечена ≠; выбор=2,1 — какие варианты выбирать
                         (пример: --talk games\\demo master.proshchanie vs master.vybor=net)
  --timeline <проект>    без окна: сутки мира по распорядкам персонажей — кто куда идёт по
                         часам, кто с кем встречается и может поговорить, какие сцены в каком
                         месте (пример: --timeline .)
  --decisions <проект>   без окна: следы решений — у каждой переменной сюжета, где её
                         ставят (выбор в диалоге, награда, скрипт) и где читают
                         (пример: --decisions .)
  --craft <проект>       без окна: цепочки крафта — дерево рецептов до сырья, сколько
                         сырья на штуку, круги и где цепочка рвётся (пример: --craft games\\demo)
  --balance <сцена> [N]  без окна: лаборатория баланса — бот проходит уровень с каждым
                         оружием таблицы «Предметы» N раз (по умолчанию 50): строка на
                         оружие и какое лучше (пример: --balance scenes\\vitrina\\arena-1.rscene)
  --video <файл>         без окна: проверить ролик AV1 (.webm, .mp4): размер, длина,
                         успевает ли процессор распаковывать вживую, кадр из середины
                         в snapshots (пример: --video assets\\video\\proba-1080.webm), и выйти
  --gpu <номер|имя>      выбрать видеокарту, например --gpu radeon или --gpu 1
  --no-vsync             без вертикальной синхронизации
  --no-hot-reload        не перезагружать шейдеры после сохранения файлов
  --no-tracy             не включать замеры для программы Tracy
  --scene <имя>          с какой сцены начать: gpu (этап 2), vector (векторы, по умолчанию),
                         morph (перетекание), layers (слои), masks (маски), svg (рисунки SVG)
                         motif (фигуры и персонаж из Motif), stream (новые фигуры
                         во время работы), text (текст), stress (10 000 движущихся
                         фигур), stress-morph (10 000 перетекающих фигур),
                         light (свет на SDF, этап 4; клавиша L), lamps (лампы
                         и мягкие тени; клавиша K), blobs (слизь, капли и магия
                         из SDF; клавиша J), lab (демо-сцена «лаборатория мага»;
                         клавиша H), file (сцена из файла, этап 5; клавиша N)
                         или 3d (объёмный мир, этап 7; клавиша I)
  --project <папка>      проект игры: папка с файлом project.ron. Имя игры идёт в заголовок
                         окна, игра начинает с первой сцены проекта (пример: --project .)
                         и с главного меню (ui/menu.rui)
  --no-menu              с проектом: сразу в первую сцену, без главного меню
                         (без флагов и с папкой game рядом с программой — сразу эта игра)
  --scene-file <файл.ron>  свой файл сцены для сцены «из файла» (с неё и начнёт); без него
                         берётся scenes\\first-room.rscene из папки проекта. Правка файла
                         видна в окне сразу после сохранения. В этой сцене N ещё раз —
                         следующий файл из той же папки (scenes\\physics-polygon.rscene —
                         полигон физики): Q (держать) тащит тела к курсору, Y — взрыв,
                         F5 — сохранить, F9 — загрузить, Tab — сменить героя
  --world-file <файл.ron>  файл уровня: лист в объёме (пример:
                         scenes\\worlds\\door-room.rlevel). F2 — плоский или объёмный вид,
                         I — тот же мир облётом
  --space-file <файл.ron>  свой файл объёмной сцены «3D» (с неё и начнёт); без него
                         берётся scenes\\3d\\space.rspace из папки проекта. Правка файла
                         видна в окне сразу после сохранения
  --svg <файл.svg>       показать свой рисунок SVG в сцене «SVG» (клавиша 6, с неё и начнёт)
  --motif <файл.reyvec.json>  показать свои фигуры (.reyvec.json) или клипы персонажа
                              (.reyvec-clips.json) от Motif в сцене «Motif»
                         (клавиша 7, с неё и начнёт)
  --msaa <off|2|4|8>     сглаживание краёв (по умолчанию 2 на встроенной, 4 на остальных)
  --editor-edges         края «как в редакторах» (дороже, особенно на встроенной видеокарте)
  --fill <shape|triangles|stencil>  заливки векторов: у каждой фигуры свой способ (по умолчанию),
                         все треугольниками или все трафаретом
  --zoom                 лупа векторной сцены: увеличение в 8 раз у края сердца
  --validation           слои валидации Vulkan (нужен Vulkan SDK)
  --frames <N>           закрыть окно после N кадров
  --seconds <S>          закрыть окно через S секунд
  --maximized            открыть окно развёрнутым на весь экран
  --report <файл.txt>    при закрытии дописать в файл строку замера: сцена, видеокарта,
                         средний FPS, обычный, 1 % худших и худший кадр (так работает tools\\zamer.bat)
  --isoclay-bench <файл.txt>  замер стенда IsoClay (этап С.0) вместе с --space-file
                         scenes\\3d\\modeller-bench.rspace: камера сама обходит модели,
                         таблица дописывается в файл, окно закрывается (так работает
                         tools\\zamer-isoclay.bat)
  --scenario <файл>      игра играет сама по шагам из файла: нажимает кнопки меню, держит
                         клавиши, снимает кадры, проверяет героя, меряет скорость
  --out <папка>          для --scenario: куда сложить снимки и result.json
                         (по умолчанию snapshots\\scenario)
  --fixed-fps <N>        ровный шаг: каждый кадр — ровно 1/N секунды игры, сколько бы он
                         ни рисовался (логика идёт с кадрами шаг в шаг)
  --fast                 быстрый прогон: ровный шаг 60, без vsync и без звука — игра идёт
                         так быстро, как рисует видеокарта (пример: --scenario
                         scenarios\\demo.txt --fast); в result.json — во сколько раз быстрее
  --hidden               окно не показывается: игра рисуется и проходит сценарий как обычно,
                         но не мешает за компьютером
  --fx-lab [имя]         сразу открыть окно «Эффекты экрана»: без имени — все эффекты
                         плитками, с именем файла (ogon, gradient…) — он на всё окно
  --movie <файл>         записать каждый кадр в ролик со звуком игры; ровный шаг 60 (или
                         --fixed-fps), без vsync. .avi — большой, кадр — картинка JPEG;
                         .mp4 (H.264) и .webm (AV1) — сжатые, их после прогона делает
                         ffmpeg (нет ffmpeg — останется .avi)
  --snapshot <файл.png>  без окна: нарисовать кадр и сохранить в PNG
  --time <S>             для --snapshot: момент сцены в секундах (по умолчанию 0)
  --size <ШxВ>           для --snapshot: размер картинки (по умолчанию 1280x720)
  --level-view <как>     для --snapshot: сцена из файла в 2.5D-виде, рисуется sdf,
                         field (неподвижное запечено в поле) или triangles
  --model-views <модель> без окна: снять модель (.rshape, .rrecipe, .clay из папки
                         models) спереди, сбоку, сверху и вблизи, плюс лист 2×2
                         (в папку --out, по умолчанию snapshots\\модели\\<имя>;
                         --size — размер одного вида, по умолчанию 960x540)
  --sprites <файл> [N]   без окна: спрайты модели или всех предметов Use сцены .rspace
                         с N сторон (по умолчанию 8) на прозрачном фоне и лист кадров
                         (в папку --out, по умолчанию snapshots\\спрайты\\<имя>;
                         --size — кадр, по умолчанию 256x256)
  --icons <файл>         без окна: значок 128x128 каждой модели (или предмета Use сцены)
                         на три четверти, на прозрачном фоне (snapshots\\значки\\<имя>)
  --version, -V          версия
  --help, -h             эта справка

В окне: Esc закрывает окно, 1–8 переключают сцену, M переключает сглаживание, G вид краёв, F1 прячет и показывает панель счётчиков,
F12 сохраняет снимок кадра в папку snapshots рядом с программой.";

#[derive(Debug, Default, PartialEq)]
struct Args {
    help: bool,
    version: bool,
    list_gpus: bool,
    repeat_check: bool,
    replay: Option<String>,
    /// Сцена, сколько забегов и привычка бота (пусто — обычный, «все» — каждая).
    bots: Option<(String, u64, String)>,
    /// Лаборатория баланса (Пв.3): сцена и сколько забегов на оружие.
    balance: Option<(String, u64)>,
    /// Прогон экономики (Иг.5): папка проекта и сколько игровых дней.
    economy: Option<(String, u32)>,
    residents: Option<(String, usize, u64)>,
    /// `--sprites <файл> [сторон]` (Сп.1).
    sprites: Option<(String, usize)>,
    /// `--icons <файл>` (Сп.4).
    icons: Option<String>,
    town: Option<(String, u32, u64)>,
    town_day: Option<(String, u64)>,
    factions: Option<(String, u32, u64)>,
    /// `--craft <проект>`: цепочки крафта без окна (Иг.4).
    craft: Option<String>,
    /// `--talk <проект> <диалог> [правки] [vs правки]` (Сц.7).
    talk: Option<(String, String, Vec<String>)>,
    /// `--timeline <проект>`: сутки мира без окна (Сц.2).
    timeline: Option<String>,
    /// `--decisions <проект>`: следы решений без окна (Сц.3).
    decisions: Option<String>,
    /// `--lore <проект> [имя]`: энциклопедия мира без окна (Сц.1).
    lore: Option<(String, Option<String>)>,
    /// `--levels <проект> [опыт]`: кривая уровней героя без окна (Иг.6).
    levels: Option<(String, f64)>,
    /// `--save <проект|файл> [правки]`: редактор сохранений без окна (Пв.4).
    save: Option<(String, Vec<String>)>,
    video: Option<String>,
    gpu: Option<String>,
    no_vsync: bool,
    no_hot_reload: bool,
    no_tracy: bool,
    no_menu: bool,
    validation: bool,
    report: Option<String>,
    isoclay_bench: Option<String>,
    maximized: bool,
    frames: Option<u64>,
    seconds: Option<f64>,
    scenario: Option<String>,
    out: Option<String>,
    fixed_fps: Option<u32>,
    fast: bool,
    hidden: bool,
    fx_lab: Option<String>,
    movie: Option<String>,
    snapshot: Option<String>,
    model_views: Option<String>,
    time: Option<f32>,
    size: Option<(u32, u32)>,
    scene: Option<reyvec_app::DemoScene>,
    msaa: Option<reyvec_app::Msaa>,
    editor_edges: bool,
    fill: Option<reyvec_app::FillMode>,
    zoom: bool,
    svg: Option<String>,
    motif: Option<String>,
    project: Option<String>,
    scene_file: Option<String>,
    space_file: Option<String>,
    world_file: Option<String>,
    level_view: Option<reyvec_app::LevelRender>,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.into_iter().peekable();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--version" | "-V" => out.version = true,
            "--list-gpus" => out.list_gpus = true,
            "--repeat-check" => out.repeat_check = true,
            "--replay" => {
                out.replay = Some(it.next().ok_or("после --replay нужен файл записи")?);
            }
            "--bots" => {
                let scene = it.next().ok_or("после --bots нужен файл сцены")?;
                let n = it
                    .next_if(|x| x.parse::<u64>().is_ok())
                    .and_then(|x| x.parse::<u64>().ok())
                    .map_or(100, |n| n.clamp(1, 100_000));
                let habit = it
                    .next_if(|x| {
                        x == "все" || x == "all" || reyvec_app::bots::Habit::parse(x).is_some()
                    })
                    .unwrap_or_default();
                out.bots = Some((scene, n, habit));
            }
            "--economy" => {
                let dir = it.next().ok_or("после --economy нужна папка проекта")?;
                let days = it
                    .next_if(|x| x.parse::<u32>().is_ok())
                    .and_then(|x| x.parse::<u32>().ok())
                    .map_or(100, |n| n.clamp(1, 100_000));
                out.economy = Some((dir, days));
            }
            "--residents" => {
                let dir = it.next().ok_or("после --residents нужна папка проекта")?;
                let n = it
                    .next_if(|x| x.parse::<usize>().is_ok())
                    .and_then(|x| x.parse::<usize>().ok())
                    .map_or(200, |n| n.clamp(1, reyvec_app::residents::MAX_RESIDENTS));
                let seed = it
                    .next_if(|x| x.parse::<u64>().is_ok())
                    .and_then(|x| x.parse::<u64>().ok())
                    .unwrap_or(1);
                out.residents = Some((dir, n, seed));
            }
            "--factions" => {
                let dir = it.next().ok_or("после --factions нужна папка проекта")?;
                let days = it
                    .next_if(|x| x.parse::<u32>().is_ok())
                    .and_then(|x| x.parse::<u32>().ok())
                    .map_or(30, |n| n.clamp(1, 3650));
                let seed = it
                    .next_if(|x| x.parse::<u64>().is_ok())
                    .and_then(|x| x.parse::<u64>().ok())
                    .unwrap_or(1);
                out.factions = Some((dir, days, seed));
            }
            "--town-day" => {
                let dir = it.next().ok_or("после --town-day нужна папка проекта")?;
                let seed = it
                    .next_if(|x| x.parse::<u64>().is_ok())
                    .and_then(|x| x.parse::<u64>().ok())
                    .unwrap_or(1);
                out.town_day = Some((dir, seed));
            }
            "--town" => {
                let dir = it.next().ok_or("после --town нужна папка проекта")?;
                let days = it
                    .next_if(|x| x.parse::<u32>().is_ok())
                    .and_then(|x| x.parse::<u32>().ok())
                    .map_or(30, |n| n.clamp(1, 3650));
                let seed = it
                    .next_if(|x| x.parse::<u64>().is_ok())
                    .and_then(|x| x.parse::<u64>().ok())
                    .unwrap_or(1);
                out.town = Some((dir, days, seed));
            }
            "--levels" => {
                let dir = it.next().ok_or("после --levels нужна папка проекта")?;
                let xp = it
                    .next_if(|x| x.parse::<f64>().is_ok())
                    .and_then(|x| x.parse::<f64>().ok())
                    .filter(|x| x.is_finite() && *x > 0.0)
                    .unwrap_or(5.0);
                out.levels = Some((dir, xp));
            }
            "--save" => {
                let target = it
                    .next()
                    .ok_or("после --save нужна папка проекта или файл")?;
                let mut edits = Vec::new();
                while let Some(e) = it.next_if(|a| !a.starts_with("--")) {
                    edits.push(e);
                }
                out.save = Some((target, edits));
            }
            "--talk" => {
                let dir = it.next().ok_or("после --talk нужна папка проекта")?;
                let dialog = it.next().ok_or("после --talk <проект> нужно имя диалога")?;
                let mut rest = Vec::new();
                while let Some(w) = it.next_if(|a| !a.starts_with("--")) {
                    rest.push(w);
                }
                out.talk = Some((dir, dialog, rest));
            }
            "--timeline" => {
                out.timeline = Some(it.next().ok_or("после --timeline нужна папка проекта")?);
            }
            "--decisions" => {
                out.decisions = Some(it.next().ok_or("после --decisions нужна папка проекта")?);
            }
            "--lore" => {
                let dir = it.next().ok_or("после --lore нужна папка проекта")?;
                let mut name = Vec::new();
                while let Some(w) = it.next_if(|a| !a.starts_with("--")) {
                    name.push(w);
                }
                out.lore = Some((dir, (!name.is_empty()).then(|| name.join(" "))));
            }
            "--craft" => {
                out.craft = Some(it.next().ok_or("после --craft нужна папка проекта")?);
            }
            "--balance" => {
                let scene = it.next().ok_or("после --balance нужен файл сцены")?;
                let n = it
                    .next_if(|x| x.parse::<u64>().is_ok())
                    .and_then(|x| x.parse::<u64>().ok())
                    .map_or(50, |n| n.clamp(1, 100_000));
                out.balance = Some((scene, n));
            }
            "--video" => {
                out.video = Some(it.next().ok_or("после --video нужен файл ролика")?);
            }
            "--no-vsync" => out.no_vsync = true,
            "--no-hot-reload" => out.no_hot_reload = true,
            "--no-tracy" => out.no_tracy = true,
            "--no-menu" => out.no_menu = true,
            "--validation" => out.validation = true,
            "--maximized" => out.maximized = true,
            "--editor-edges" => out.editor_edges = true,
            "--gpu" => {
                out.gpu = Some(it.next().ok_or("после --gpu нужен номер или название")?);
            }
            "--frames" => {
                let n = it.next().ok_or("после --frames нужно число")?;
                out.frames = Some(n.parse().map_err(|_| format!("--frames: «{n}» не число"))?);
            }
            "--scenario" => {
                out.scenario = Some(it.next().ok_or("после --scenario нужен файл с шагами")?);
            }
            "--out" => out.out = Some(it.next().ok_or("после --out нужна папка")?),
            "--fast" => out.fast = true,
            "--hidden" => out.hidden = true,
            "--fx-lab" => {
                out.fx_lab = Some(
                    it.next_if(|x| !x.starts_with("--"))
                        .unwrap_or_else(|| "all".into()),
                );
            }
            "--movie" => {
                let file = it.next().ok_or("после --movie нужен файл ролика")?;
                let lower = file.to_lowercase();
                if ![".avi", ".mp4", ".webm"].iter().any(|e| lower.ends_with(e)) {
                    return Err(format!(
                        "--movie: «{file}» — ролик бывает .avi, .mp4 или .webm"
                    ));
                }
                out.movie = Some(file);
            }
            "--fixed-fps" => {
                let n = it.next().ok_or("после --fixed-fps нужно число кадров")?;
                out.fixed_fps = Some(
                    n.parse()
                        .ok()
                        .filter(|n: &u32| (1..=1000).contains(n))
                        .ok_or_else(|| format!("--fixed-fps: «{n}» не число от 1 до 1000"))?,
                );
            }
            "--seconds" => {
                let n = it.next().ok_or("после --seconds нужно число")?;
                out.seconds = Some(
                    n.parse()
                        .ok()
                        .filter(|s: &f64| s.is_finite() && *s >= 0.0)
                        .ok_or_else(|| format!("--seconds: «{n}» не число"))?,
                );
            }
            "--scene" => {
                let n = it.next().ok_or(
                    "после --scene нужно gpu, vector, morph, layers, masks, svg, motif, stream, text, stress, stress-morph, light, lamps, blobs, lab, file или 3d",
                )?;
                out.scene = Some(reyvec_app::DemoScene::from_name(&n).ok_or_else(|| {
                    format!(
                        "--scene: «{n}», а нужно gpu, vector, morph, layers, masks, svg, motif, stream, text, stress, stress-morph, light, lamps, blobs, lab, file или 3d"
                    )
                })?);
            }
            "--msaa" => {
                let n = it.next().ok_or("после --msaa нужно off, 2, 4 или 8")?;
                out.msaa = Some(
                    reyvec_app::Msaa::from_name(&n)
                        .ok_or_else(|| format!("--msaa: «{n}», а нужно off, 2, 4 или 8"))?,
                );
            }
            "--fill" => {
                let n = it
                    .next()
                    .ok_or("после --fill нужно shape, triangles или stencil")?;
                out.fill = Some(reyvec_app::FillMode::from_name(&n).ok_or_else(|| {
                    format!("--fill: «{n}», а нужно shape, triangles или stencil")
                })?);
            }
            "--zoom" => out.zoom = true,
            "--svg" => {
                out.svg = Some(it.next().ok_or("после --svg нужен путь к файлу SVG")?);
            }
            "--motif" => {
                out.motif = Some(
                    it.next()
                        .ok_or("после --motif нужен путь к файлу *.reyvec.json")?,
                );
            }
            "--project" => {
                out.project = Some(it.next().ok_or("после --project нужна папка проекта")?);
            }
            "--report" => {
                out.report = Some(it.next().ok_or("после --report нужен путь к файлу")?);
            }
            "--isoclay-bench" => {
                out.isoclay_bench = Some(
                    it.next()
                        .ok_or("после --isoclay-bench нужен путь к файлу")?,
                );
            }
            "--scene-file" => {
                out.scene_file = Some(
                    it.next()
                        .ok_or("после --scene-file нужен путь к файлу сцены (.rscene или .ron)")?,
                );
            }
            "--space-file" => {
                out.space_file =
                    Some(it.next().ok_or(
                        "после --space-file нужен путь к файлу сцены 3D (.rspace или .ron)",
                    )?);
            }
            "--world-file" => {
                out.world_file = Some(
                    it.next()
                        .ok_or("после --world-file нужен путь к файлу уровня (.rlevel или .ron)")?,
                );
            }
            "--level-view" => {
                let n = it
                    .next()
                    .ok_or("после --level-view нужно sdf, field или triangles")?;
                out.level_view = Some(reyvec_app::LevelRender::from_name(&n).ok_or_else(|| {
                    format!("--level-view: «{n}», а нужно sdf, field или triangles")
                })?);
            }
            "--snapshot" => {
                out.snapshot = Some(it.next().ok_or("после --snapshot нужно имя файла")?);
            }
            "--sprites" => {
                let file = it
                    .next()
                    .ok_or("после --sprites нужен файл модели или сцены")?;
                let sides = it
                    .next_if(|x| x.parse::<usize>().is_ok())
                    .and_then(|x| x.parse::<usize>().ok())
                    .unwrap_or(8);
                out.sprites = Some((file, sides));
            }
            "--icons" => {
                out.icons = Some(
                    it.next()
                        .ok_or("после --icons нужен файл модели или сцены")?,
                );
            }
            "--model-views" => {
                out.model_views = Some(it.next().ok_or("после --model-views нужен файл модели")?);
            }
            "--time" => {
                let n = it.next().ok_or("после --time нужно число")?;
                out.time = Some(
                    n.parse()
                        .ok()
                        .filter(|t: &f32| t.is_finite() && *t >= 0.0)
                        .ok_or_else(|| format!("--time: «{n}» не число"))?,
                );
            }
            "--size" => {
                let n = it
                    .next()
                    .ok_or("после --size нужен размер, например 1280x720")?;
                out.size =
                    Some(parse_size(&n).ok_or_else(|| {
                        format!("--size: «{n}» не размер (нужно вроде 1280x720)")
                    })?);
            }
            other => return Err(format!("неизвестный флаг «{other}». Справка: --help")),
        }
    }
    Ok(out)
}

/// «1280x720» (или с русской «х», или «×») в ширину и высоту, от 1 до 8192.
fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X', 'х', 'Х', '×'])?;
    let ok = |v: u32| (1..=8192).contains(&v).then_some(v);
    Some((ok(w.trim().parse().ok()?)?, ok(h.trim().parse().ok()?)?))
}

/// Пример в папке проекта (`name` вроде `scenes/first-room.rscene`): рядом с `dist` (где
/// лежит собранная песочница) или там, где проект собирали.
fn project_file(name: &str) -> Option<std::path::PathBuf> {
    let near_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join(name)));
    let built_here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(name);
    near_exe
        .into_iter()
        .chain([built_here])
        .find(|p| p.is_file())
}

/// Файл сцены и его текст: свой (`own`, из флага) или пример `example` из папки проекта.
/// Если примера нет рядом, сцена берёт встроенную копию и за файлом не следит.
#[allow(clippy::type_complexity)]
/// Читает файл уровня (`--world-file`); пути его частей считаются от его папки.
fn read_world(path: &str) -> Result<reyvec_app::WorldFile, String> {
    let path = std::path::Path::new(path);
    let text = std::fs::read_to_string(path).map_err(|e| format!("не прочитать: {e}"))?;
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    let world = reyvec_app::WorldFile::parse_in(&text, dir).map_err(|e| e.to_string())?;
    tracing::info!(
        "Файл уровня: {} (объём: {}, листов: {})",
        path.display(),
        world.space.as_deref().unwrap_or("нет"),
        world.sheets.len()
    );
    Ok(world)
}

/// Пустой лист за экраном приложения (витрина UI).
const EMPTY_SHEET: &str = "(format: \"reyvec-scene\", version: 1, nodes: [])";

fn user_file(
    own: &Option<String>,
    example: &str,
) -> Result<(Option<std::path::PathBuf>, Option<std::sync::Arc<str>>), ExitCode> {
    let path = match own {
        Some(p) => std::path::PathBuf::from(p),
        None => match project_file(example) {
            Some(p) => p,
            None => {
                tracing::info!("Файл сцены {example} не найден, беру встроенный пример");
                return Ok((None, None));
            }
        },
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            tracing::info!("Файл сцены: {}", path.display());
            Ok((Some(path), Some(text.into())))
        }
        Err(e) => {
            tracing::error!("Не прочитать файл сцены «{}»: {e}", path.display());
            if own.is_some() {
                Err(ExitCode::FAILURE)
            } else {
                Ok((None, None))
            }
        }
    }
}

/// Прогон экономики (Иг.5): рынок по таблицам `tovary` и `uchastniki` папки `data`
/// проекта на `days` игровых дней, отчёт в консоль.
/// Папка проекта с папкой `data`: как дали или найденная по `project.ron`.
fn data_root(dir: &str) -> Option<std::path::PathBuf> {
    let given = std::path::PathBuf::from(dir);
    if given.join("data").is_dir() {
        Some(given)
    } else {
        project_file(&format!("{dir}/project.ron"))
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
    }
}

/// Энциклопедия мира (Сц.1): сводка или одна карточка; весь список — в Markdown.
/// Разговор при разных состояниях (Сц.7): один или два прогона, столбцами.
fn talk_sides(dir: &str, dialog: &str, rest: &[String]) -> ExitCode {
    let Some(root) = story_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой story.");
        return ExitCode::FAILURE;
    };
    let (mut story, _) = reyvec_app::Story::load_dir(&root.join("story"));
    let mut sides: Vec<Vec<&str>> = vec![Vec::new()];
    for w in rest {
        if w == "vs" || w == "против" {
            sides.push(Vec::new());
        } else if let Some(last) = sides.last_mut() {
            last.push(w);
        }
    }
    let mut runs = Vec::new();
    for words in &sides {
        let mut sets = Vec::new();
        let mut picks = Vec::new();
        for w in words {
            if let Some(list) = w.strip_prefix("выбор=").or_else(|| w.strip_prefix("pick=")) {
                picks = list
                    .split(',')
                    .filter_map(|n| n.trim().parse().ok())
                    .collect();
                continue;
            }
            match reyvec_app::sides::parse_set(&story, w) {
                Ok(s) => sets.push(s),
                Err(e) => {
                    println!("{e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        match reyvec_app::sides::play(&mut story, dialog, &sets, &picks) {
            Ok(lines) => runs.push((words.join(" "), lines)),
            Err(e) => {
                let mut names: Vec<&str> = story.dialogs.keys().map(String::as_str).collect();
                names.truncate(20);
                println!("{e}. Диалоги: {}", names.join(", "));
                return ExitCode::FAILURE;
            }
        }
    }
    let title = |w: &str| {
        if w.is_empty() {
            "как в начале игры".to_owned()
        } else {
            w.to_owned()
        }
    };
    match runs.as_slice() {
        [(w, lines)] => {
            println!("Разговор {dialog} ({}):", title(w));
            for l in lines {
                println!("{l}");
            }
        }
        [(wa, a), (wb, b), ..] => {
            println!(
                "Разговор {dialog}: слева {}, справа {}",
                title(wa),
                title(wb)
            );
            println!("{}", reyvec_app::sides::side_by_side(a, b, 56));
        }
        [] => {}
    }
    ExitCode::SUCCESS
}

/// Папка проекта с `story/`: сама папка или та, где лежит `project.ron`.
fn story_root(dir: &str) -> Option<std::path::PathBuf> {
    let given = std::path::PathBuf::from(dir);
    if given.join("story").is_dir() {
        Some(given)
    } else {
        project_file(&format!("{dir}/project.ron"))
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
    }
}

fn lore(dir: &str, name: Option<&str>) -> ExitCode {
    let Some(root) = story_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой story (пример: --lore games\\demo).");
        return ExitCode::FAILURE;
    };
    let lore = reyvec_app::lore::project(&root);
    if let Some(name) = name {
        return match lore.find(name) {
            Ok(card) => {
                println!("{}", lore.card_text(card));
                ExitCode::SUCCESS
            }
            Err(near) if near.is_empty() => {
                println!("Нет карточки «{name}».");
                ExitCode::FAILURE
            }
            Err(near) => {
                let names: Vec<&str> = near.iter().map(|c| c.name.as_str()).collect();
                println!("«{name}» — несколько карточек: {}", names.join(", "));
                ExitCode::FAILURE
            }
        };
    }
    println!("Энциклопедия мира: {} карточек.", lore.cards.len());
    println!("{}", lore.summary());
    let file = std::path::Path::new("settings").join("entsiklopediya.md");
    match std::fs::create_dir_all("settings").and_then(|_| std::fs::write(&file, lore.markdown())) {
        Ok(()) => println!("Весь список с обратными ссылками: {}", file.display()),
        Err(e) => println!("Не записался {}: {e}", file.display()),
    }
    ExitCode::SUCCESS
}

/// Цепочки крафта (Иг.4): дерево рецептов, ошибки таблицы рецептов и где цепочка
/// рвётся (сырья нет на уровнях).
fn craft(dir: &str) -> ExitCode {
    let Some(root) = data_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой data (пример: --craft games\\demo).");
        return ExitCode::FAILURE;
    };
    let data = reyvec_app::crafting::load(&root.join("data"));
    println!("Цепочки крафта:");
    println!("{}", reyvec_app::crafting::chains(&data));
    let mut calm = true;
    for p in reyvec_app::crafting::check(&data) {
        calm = false;
        println!("Ошибка: {} {}: {}", p.file, p.place, p.text);
    }
    for n in reyvec_app::passage::check(&root) {
        if n.text.starts_with("цепочка рвётся") {
            calm = false;
            println!("{}: {}", n.file, n.text);
        }
    }
    if calm {
        println!("Цепочки целы: всё сырьё лежит на уровнях.");
    }
    ExitCode::SUCCESS
}

/// Редактор сохранений (Пв.4): сохранение игры таблицей и правки «запись=значение».
fn save_tool(target: &str, edits: &[String]) -> ExitCode {
    let given = std::path::Path::new(target);
    let (path, data) = if given.is_dir() {
        let project = match reyvec_app::Project::open(given) {
            Ok(p) => p,
            Err(e) => {
                println!("Папка {target}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let data = data_root(target).map(|r| reyvec_app::crafting::load(&r.join("data")));
        (reyvec_app::game_save_file(Some(&project.name)), data)
    } else {
        (given.to_path_buf(), None)
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            println!(
                "Сохранения {} нет ({e}): сначала сохранись в игре (F5 или меню паузы).",
                path.display()
            );
            return ExitCode::FAILURE;
        }
    };
    let mut save = match reyvec_app::GameSave::parse(&text) {
        Ok(s) => s,
        Err(e) => {
            println!("Сохранение {} не читается: {e}", path.display());
            return ExitCode::FAILURE;
        }
    };
    println!("Сохранение: {}", path.display());
    if !edits.is_empty() {
        match reyvec_app::save_edit::apply(&mut save, edits) {
            Ok(said) => {
                let backup = path.with_extension("ron.bak");
                if let Err(e) = std::fs::copy(&path, &backup)
                    .and_then(|_| std::fs::write(&path, save.to_text()))
                {
                    println!("Не записалось: {e}");
                    return ExitCode::FAILURE;
                }
                println!(
                    "Поменял: {}. Старое — в {}.",
                    said.join(", "),
                    backup.display()
                );
                println!("В игре «Продолжить» начнёт с исправленного места.");
            }
            Err(e) => {
                println!("Правка не подошла, файл не тронут: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    print!("{}", reyvec_app::save_edit::describe(&save, data.as_ref()));
    ExitCode::SUCCESS
}

/// Кривая уровней героя (Иг.6) и ошибки таблицы уровней.
fn hero_levels(dir: &str, xp: f64) -> ExitCode {
    let Some(root) = data_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой data (пример: --levels games\\demo).");
        return ExitCode::FAILURE;
    };
    let data = reyvec_app::crafting::load(&root.join("data"));
    println!("{}", reyvec_app::progression::curve(&data, xp));
    println!("(за врага {xp} опыта)");
    let found = reyvec_app::progression::check(&data);
    for p in &found {
        let kind = if p.warning {
            "Внимание"
        } else {
            "Ошибка"
        };
        println!("{kind}: {} {}: {}", p.file, p.place, p.text);
    }
    if found.is_empty() {
        println!("Кривая ровная: резких скачков нет.");
    }
    ExitCode::SUCCESS
}

/// Фабрика жителей (Жм.1): таблица `zhiteli` в папке data проекта и сводка.
fn residents(dir: &str, n: usize, seed: u64) -> ExitCode {
    use reyvec_app::residents as rs;
    let Some(root) = data_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой data (пример: --residents games\\demo).");
        return ExitCode::FAILURE;
    };
    let data_dir = root.join("data");
    let Some((rules, problems)) = rs::load(&data_dir) else {
        println!("В папке data проекта нет таблицы {} (профессии).", rs::JOBS);
        return ExitCode::FAILURE;
    };
    for p in &problems {
        println!("Ошибка: {p}");
    }
    let town = rules.town(n, seed);
    println!("Число случайности: {seed}");
    println!("{}", town.report(&rules));
    let file = data_dir.join(format!("{}.rtable", rs::RESIDENTS));
    let text = town.table_text(&rules);
    match std::fs::write(&file, text) {
        Ok(()) => println!("Таблица «Жители» записана: {}", file.display()),
        Err(e) => {
            println!("Не записать {}: {e}", file.display());
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// Фракции (Жм.4): ход раз в день на `days` дней.
fn factions(dir: &str, days: u32, seed: u64) -> ExitCode {
    use reyvec_app::factions as fs;
    let Some(root) = data_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой data (пример: --factions games\\demo).");
        return ExitCode::FAILURE;
    };
    let Some((world, problems)) = fs::load(&root.join("data")) else {
        println!(
            "В папке data проекта нет таблицы {} (фракции).",
            fs::FACTIONS
        );
        return ExitCode::FAILURE;
    };
    for p in &problems {
        println!("Ошибка: {p}");
    }
    println!("Число случайности: {seed}");
    println!("{}", world.run(days, seed).report(60));
    ExitCode::SUCCESS
}

/// Сутки города (Жм.2): где жители в каждый час.
fn town_day(dir: &str, seed: u64) -> ExitCode {
    use reyvec_app::{residents as rs, town_day};
    let Some(root) = data_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой data (пример: --town-day games\\demo).");
        return ExitCode::FAILURE;
    };
    let Some((rules, problems)) = rs::load(&root.join("data")) else {
        println!("В папке data проекта нет таблицы {} (профессии).", rs::JOBS);
        return ExitCode::FAILURE;
    };
    for p in &problems {
        println!("Ошибка: {p}");
    }
    let town = rules.town(200, seed);
    println!("Число случайности: {seed}. Сколько людей вне дома по районам, по часам:");
    println!("{}", town_day::day(&rules, &town, seed).report(&rules));
    ExitCode::SUCCESS
}

/// Город без игрока (Жм.3): жители фабрики живут `days` дней, отчёт и журнал.
fn town(dir: &str, days: u32, seed: u64) -> ExitCode {
    use reyvec_app::{residents as rs, town_life};
    let Some(root) = data_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой data (пример: --town games\\demo).");
        return ExitCode::FAILURE;
    };
    let Some((rules, problems)) = rs::load(&root.join("data")) else {
        println!("В папке data проекта нет таблицы {} (профессии).", rs::JOBS);
        return ExitCode::FAILURE;
    };
    for p in &problems {
        println!("Ошибка: {p}");
    }
    let start = rules.town(200, seed);
    println!("Число случайности: {seed}, жителей: {}", start.people.len());
    let life = town_life::live(&rules, start, days, seed);
    println!("{}", life.report(&rules, 60));
    // Жм.5: как новости разошлись по жителям.
    let rumors = reyvec_app::town_talk::spread(&life, seed);
    println!("{}", rumors.report(&life, 5));
    ExitCode::SUCCESS
}

fn economy(dir: &str, days: u32) -> ExitCode {
    let Some(root) = data_root(dir) else {
        println!("Не нашлась папка проекта {dir} с папкой data (пример: --economy games\\demo).");
        return ExitCode::FAILURE;
    };
    let (read, market) = reyvec_app::economy::load(&root.join("data"));
    for p in &read {
        println!("Данные: {p}");
    }
    let Some((market, problems)) = market else {
        println!(
            "В папке data проекта нет таблицы {} (товары).",
            reyvec_app::economy::GOODS
        );
        return ExitCode::FAILURE;
    };
    for p in &problems {
        println!("Ошибка: {p}");
    }
    let run = market.run(days);
    println!("{}", run.report(&market));
    println!();
    println!("{}", run.chart(&market, 60));
    // Картинка графика — во временной папке, путь печатается (открыть в браузере).
    let svg = std::env::temp_dir().join("reyvec-ekonomika.svg");
    if std::fs::write(&svg, run.svg(&market)).is_ok() {
        println!();
        println!("График картинкой (открыть в браузере): {}", svg.display());
    }
    ExitCode::SUCCESS
}

/// Лаборатория баланса (Пв.3): бот проходит уровень с каждым оружием таблицы предметов
/// по `n` раз, отчёт — строка на оружие и какое лучше.
fn balance(scene: &str, n: u64) -> ExitCode {
    let given = std::path::PathBuf::from(scene);
    let Some(path) = given
        .is_file()
        .then_some(given)
        .or_else(|| project_file(scene))
        .or_else(|| project_file(&format!("games/demo/{scene}")))
    else {
        println!("Не нашлась сцена {scene} (путь от папки движка или от games\\demo).");
        return ExitCode::FAILURE;
    };
    let file = match reyvec_app::bots::read_scene(&path) {
        Ok(f) => f,
        Err(e) => {
            println!("{e}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "Лаборатория баланса: {} — каждое оружие {n} раз…",
        path.display()
    );
    let started = std::time::Instant::now();
    let groups = match reyvec_app::bots::balance(&file, scene, n, 180.0) {
        Ok(g) => g,
        Err(e) => {
            println!("Забег не удался: {e}");
            return ExitCode::FAILURE;
        }
    };
    if groups.is_empty() {
        println!("В таблице «Предметы» проекта нет оружия (вид oruzhie или урон uron).");
        return ExitCode::FAILURE;
    }
    println!("{}", reyvec_app::bots::balance_report(&groups));
    println!("Посчитано за {:.1} с.", started.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

/// Массовый прогон ботом (Жн.20): `n` забегов без окна, отчёт в консоль. Привычка
/// (Пв.2): пусто — обычный бот, «все» — каждая привычка по `n` забегов и строка на каждую.
fn bots(scene: &str, n: u64, habit: &str) -> ExitCode {
    use reyvec_app::bots::Habit;
    let given = std::path::PathBuf::from(scene);
    let Some(path) = given
        .is_file()
        .then_some(given)
        .or_else(|| project_file(scene))
        .or_else(|| project_file(&format!("games/demo/{scene}")))
    else {
        println!("Не нашлась сцена {scene} (путь от папки движка или от games\\demo).");
        return ExitCode::FAILURE;
    };
    let file = match reyvec_app::bots::read_scene(&path) {
        Ok(f) => f,
        Err(e) => {
            println!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let habits: Vec<Habit> = match habit {
        "" => vec![Habit::Usual],
        "все" | "all" => Habit::ALL.to_vec(),
        h => Habit::parse(h).into_iter().collect(),
    };
    let started = std::time::Instant::now();
    let mut groups = Vec::new();
    for h in &habits {
        println!("Бот «{}» проходит {} {n} раз…", h.name(), path.display());
        match reyvec_app::bots::many_habit(&file, scene, n, 180.0, *h) {
            Ok(r) => groups.push((*h, r)),
            Err(e) => {
                println!("Забег не удался: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    if let [(_, runs)] = groups.as_slice() {
        println!("{}", reyvec_app::bots::report(runs));
    }
    println!("{}", reyvec_app::bots::habits_report(&groups));
    println!("Посмотреть забег в окне: открыть уровень, консоль ~ и «бот <привычка> <зерно>».");
    println!("Посчитано за {:.1} с.", started.elapsed().as_secs_f64());
    ExitCode::SUCCESS
}

/// Запись игры (Дт.2) и тест из записи (Дт.7): проигрывает файл без окна и сверяет итог —
/// куда герой ушёл и жив ли он, — и мир до бита. Папка — все записи `.rreplay` в ней.
fn replay(path: &std::path::Path) -> ExitCode {
    let Some(dir) = project_file("scenes/first-room.rscene")
        .as_deref()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf)
    else {
        println!("Папка scenes не найдена: запусти из папки движка (run.bat --replay файл).");
        return ExitCode::FAILURE;
    };
    let files = if path.is_dir() {
        reyvec_app::replay::replays_in(path)
    } else {
        vec![path.to_path_buf()]
    };
    if files.is_empty() {
        println!("В папке {} нет записей .rreplay.", path.display());
        return ExitCode::FAILURE;
    }
    let mut failed = 0;
    for file in &files {
        println!("Проигрываю запись {} …", file.display());
        match reyvec_app::replay::play_file(file, &dir) {
            Ok(p) => {
                let end = match &p.outcome.travel {
                    Some(t) => format!("герой дошёл: {}", t.title()),
                    None => "герой остался на уровне".to_owned(),
                };
                let life = if p.outcome.alive {
                    "жив"
                } else {
                    "погиб"
                };
                let bits = if p.matches {
                    "мир совпал до бита"
                } else {
                    "мир не до бита (другой ПК или поменялся уровень)"
                };
                println!(
                    "  {} шагов ({:.0} с игры): {end}, {life}; {bits}.",
                    p.steps,
                    p.steps as f64 / 60.0
                );
                if p.passed() {
                    println!("  Итог: проходит.");
                } else {
                    failed += 1;
                    for problem in &p.problems {
                        println!("  НЕ ПРОХОДИТ: {problem}");
                    }
                }
            }
            Err(e) => {
                failed += 1;
                println!("  Ошибка: {e}");
            }
        }
    }
    if failed == 0 {
        println!("Все записи проходятся ({}).", files.len());
        ExitCode::SUCCESS
    } else {
        println!(
            "Не проходятся: {failed} из {}. Пришли этот текст и файлы записей Claude.",
            files.len()
        );
        ExitCode::FAILURE
    }
}

/// Проверка повтора (Дт.1): сцены из `scenes/` шагают без окна по одному сценарию
/// нажатий дважды; отпечаток мира сравнивается с эталоном этой системы.
fn repeat_check() -> ExitCode {
    use reyvec_app::repeat;
    let Some(dir) = project_file("scenes/first-room.rscene")
        .as_deref()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf)
    else {
        println!("Папка scenes не найдена: запусти из папки движка (run.bat --repeat-check).");
        return ExitCode::FAILURE;
    };
    let os = std::env::consts::OS;
    println!(
        "Проверка повтора: {} сцен по {} шагов (10 секунд игры), каждая дважды. Эталон: {os}.",
        repeat::REPEAT_SCENES.len(),
        repeat::REPEAT_STEPS
    );
    let mut ok = true;
    for scene in repeat::REPEAT_SCENES {
        let run = || repeat::fingerprint_file(&dir, scene, repeat::REPEAT_STEPS);
        let (a, b) = match (run(), run()) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => {
                println!("  {scene}: ошибка: {e}");
                ok = false;
                continue;
            }
        };
        let twice = if a == b {
            "повторяется"
        } else {
            ok = false;
            "НЕ повторяется"
        };
        let reference = match repeat::expected(os, scene) {
            Some(e) if e == a => "совпал с эталоном".to_owned(),
            Some(e) => {
                ok = false;
                format!("НЕ совпал с эталоном ({a:016x}, а эталон {e:016x})")
            }
            None => format!("эталона нет ({a:016x})"),
        };
        println!("  {scene}: {twice}, {reference}");
    }
    if ok {
        println!("Итог: всё совпало до бита.");
        ExitCode::SUCCESS
    } else {
        println!("Итог: есть расхождения — пришли этот текст Claude.");
        ExitCode::FAILURE
    }
}

/// Снимает модель с четырёх сторон без окна (Фб.3) и кладёт кадры и лист 2×2 в папку.
fn model_views_headless(model: &str, args: &Args, validation: bool) -> ExitCode {
    let (width, height) = args.size.unwrap_or((960, 540));
    let aspect = width as f32 / height.max(1) as f32;
    let plan = match reyvec_app::model_views::plan(std::path::Path::new(model), aspect) {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("Модель не снять: {e}");
            return ExitCode::FAILURE;
        }
    };
    let dir = args.out.as_ref().map_or_else(
        || {
            reyvec_app::snapshot::snapshot_dir()
                .join("модели")
                .join(plan.name.replace('/', "-"))
        },
        std::path::PathBuf::from,
    );
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::error!("Папка {} не создана: {e}", dir.display());
        return ExitCode::FAILURE;
    }
    let options = reyvec_app::GpuOptions {
        validation,
        gpu: args.gpu.clone(),
    };
    let mut images = Vec::new();
    for (view, text) in reyvec_app::model_views::VIEWS.iter().zip(&plan.scenes) {
        let scene = reyvec_app::HeadlessScene {
            width,
            height,
            time: args.time.unwrap_or(1.0),
            shader_error: false,
            scene: reyvec_app::DemoScene::Space,
            msaa: args.msaa.unwrap_or_default(),
            perceptual_edges: args.editor_edges,
            fill: args.fill.unwrap_or_default(),
            zoom: false,
            files: reyvec_app::UserFiles {
                space: Some(text.as_str().into()),
                space_dir: Some(plan.space_dir.clone()),
                ..Default::default()
            },
        };
        let image = match reyvec_app::render_headless_world(&options, &scene, None, None) {
            Ok(img) => img.image,
            Err(e) => {
                tracing::error!("Вид «{view}» не нарисован: {e}");
                return ExitCode::FAILURE;
            }
        };
        let path = dir.join(format!("{view}.png"));
        if let Err(e) = reyvec_app::snapshot::save_png(&path, &image) {
            tracing::error!("Снимок не сохранён: {e}");
            return ExitCode::FAILURE;
        }
        images.push(image);
    }
    let sheet = match reyvec_app::model_views::sheet(&images) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("Лист не собран: {e}");
            return ExitCode::FAILURE;
        }
    };
    let path = dir.join("лист.png");
    if let Err(e) = reyvec_app::snapshot::save_png(&path, &sheet) {
        tracing::error!("Лист не сохранён: {e}");
        return ExitCode::FAILURE;
    }
    let (lo, hi) = plan.bounds;
    tracing::info!(
        "Модель «{}» ({:.2}×{:.2}×{:.2} м) снята с четырёх сторон: {}",
        plan.name,
        hi.x - lo.x,
        hi.y - lo.y,
        hi.z - lo.z,
        path.display()
    );
    ExitCode::SUCCESS
}

/// Спрайты по кругу без окна (Сп.1): каждый предмет с `sides` сторон на прозрачном фоне,
/// кадры по папкам предметов и общий лист (ряд — предмет) с описанием. `icons` (Сп.4) —
/// по значку на предмет (`<имя>.png`), все на три четверти, лист — в ряд по 8.
fn sprites_headless(
    file: &str,
    sides: usize,
    args: &Args,
    validation: bool,
    icons: bool,
) -> ExitCode {
    use reyvec_app::sprites;
    let (width, height) = args
        .size
        .unwrap_or(if icons { (128, 128) } else { (256, 256) });
    let source = std::path::Path::new(file);
    let plan = if icons {
        sprites::icons(source)
    } else {
        sprites::plan(source, sides)
    };
    let plan = match plan {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("Спрайты не снять: {e}");
            return ExitCode::FAILURE;
        }
    };
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "спрайты".into());
    let dir = args.out.as_ref().map_or_else(
        || {
            reyvec_app::snapshot::snapshot_dir()
                .join(if icons {
                    "значки"
                } else {
                    "спрайты"
                })
                .join(&stem)
        },
        std::path::PathBuf::from,
    );
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    let options = reyvec_app::GpuOptions {
        validation,
        gpu: args.gpu.clone(),
    };
    let render = |text: &str| {
        let scene = reyvec_app::HeadlessScene {
            width,
            height,
            time: args.time.unwrap_or(1.0),
            shader_error: false,
            scene: reyvec_app::DemoScene::Space,
            msaa: args.msaa.unwrap_or_default(),
            perceptual_edges: args.editor_edges,
            fill: args.fill.unwrap_or_default(),
            zoom: false,
            files: reyvec_app::UserFiles {
                space: Some(text.into()),
                space_dir: Some(plan.space_dir.clone()),
                ..Default::default()
            },
        };
        reyvec_app::render_headless_world(&options, &scene, None, None)
            .map(|i| i.image)
            .map_err(|e| e.to_string())
    };
    let mut all = Vec::new();
    for item in &plan.items {
        for (side, (with, empty)) in item.scenes.iter().zip(&item.empty).enumerate() {
            let frame = render(with).and_then(|a| {
                let b = render(empty)?;
                sprites::cut_out(&a, &b)
            });
            let frame = match frame {
                Ok(f) => f,
                Err(e) => {
                    tracing::error!("«{}», сторона {side}: {e}", item.name);
                    return ExitCode::FAILURE;
                }
            };
            let path = if icons {
                dir.join(format!("{}.png", item.name))
            } else {
                dir.join(&item.name).join(format!("{side}.png"))
            };
            if let Err(e) = reyvec_app::snapshot::save_png(&path, &frame) {
                tracing::error!("Кадр не сохранён: {e}");
                return ExitCode::FAILURE;
            }
            all.push(frame);
        }
    }
    let sheet = match sprites::grid(&all, if icons { 8 } else { plan.sides }) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("Лист не собран: {e}");
            return ExitCode::FAILURE;
        }
    };
    let path = dir.join("лист.png");
    if let Err(e) = reyvec_app::snapshot::save_png(&path, &sheet) {
        tracing::error!("Лист не сохранён: {e}");
        return ExitCode::FAILURE;
    }
    if !icons {
        let note = sprites::sheet_note(&plan, (width, height));
        if let Err(e) = std::fs::write(dir.join("лист.ron"), note) {
            tracing::error!("Описание листа не записано: {e}");
            return ExitCode::FAILURE;
        }
    }
    tracing::info!(
        "Спрайты: {} предм. × {} сторон, кадр {width}×{height} — {}",
        plan.items.len(),
        plan.sides,
        path.display()
    );
    ExitCode::SUCCESS
}

/// Рисует кадр без окна и сохраняет его в `path`.
fn snapshot_headless(
    path: &str,
    args: &Args,
    validation: bool,
    files: reyvec_app::UserFiles,
    world: Option<reyvec_app::WorldFile>,
) -> ExitCode {
    let (width, height) = args.size.unwrap_or((1280, 720));
    let scene = reyvec_app::HeadlessScene {
        width,
        height,
        time: args.time.unwrap_or(0.0),
        shader_error: false,
        scene: args.scene.unwrap_or(if args.level_view.is_some() {
            reyvec_app::DemoScene::File
        } else {
            reyvec_app::DemoScene::default()
        }),
        msaa: args.msaa.unwrap_or_default(),
        perceptual_edges: args.editor_edges,
        fill: args.fill.unwrap_or_default(),
        zoom: args.zoom,
        files,
    };
    let options = reyvec_app::GpuOptions {
        validation,
        gpu: args.gpu.clone(),
    };
    // 2.5D-вид (7.9): сцена из файла, сыгранная до момента --time, рисуется объёмом.
    let play = args.level_view.map(|render| reyvec_app::HeadlessPlay {
        level: Some(render),
        ..Default::default()
    });
    let image = match reyvec_app::render_headless_world(&options, &scene, play.as_ref(), world) {
        Ok(img) => img,
        Err(e) => {
            tracing::error!("Не удалось нарисовать кадр без окна: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Относительный путь считается от текущей папки; в логе пишем полный, чтобы файл было легко найти.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    if let Err(e) = reyvec_app::snapshot::save_png(&path, &image.image) {
        tracing::error!("Снимок не сохранён: {e}");
        return ExitCode::FAILURE;
    }
    tracing::info!(
        "Кадр {width}×{height} (момент {:.2} с) нарисован без окна на «{}» и сохранён: {}",
        scene.time,
        image.adapter.name,
        path.display()
    );
    if let Some(t) = &image.gpu_timings {
        tracing::info!("Видеокарта на кадр: {}", t.describe());
    }
    if args.level_view.is_some() {
        tracing::info!("Поле уровня: {:?}", image.level_field);
    }
    let errors = reyvec_app::validation_error_count();
    if errors > 0 {
        tracing::error!("Слои валидации нашли ошибок: {errors}. Пришлите reyvec.log");
        return ExitCode::FAILURE;
    }
    if validation {
        tracing::info!("Ошибок валидации Vulkan: 0");
    }
    ExitCode::SUCCESS
}

/// Папка игры в архиве (Дм.7): `game` рядом с программой, если в ней есть `project.ron`.
fn bundled_game(exe_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let dir = exe_dir.join(GAME_FOLDER);
    dir.join("project.ron").is_file().then_some(dir)
}

/// Как называется папка игры рядом с программой в архиве (`scripts/sobrat-igru.ps1`).
const GAME_FOLDER: &str = "game";

fn main() -> ExitCode {
    run(false)
}

/// Запуск песочницы; `player` — программа игрока `reyvec-igra` (Дм.8а): игра из папки
/// `game` рядом (или `--project`), без служебных клавиш, панели и консоли.
pub(crate) fn run(player: bool) -> ExitCode {
    let given = std::env::args().len() > 1;
    let mut args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Ошибка: {e}");
            return ExitCode::from(2);
        }
    };
    // Архив игры: программу запустили двойным щелчком — открыть игру рядом с ней.
    if !given
        && let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|exe| bundled_game(exe.parent()?))
    {
        args.project = Some(dir.to_string_lossy().into_owned());
        // У игрока нет ни Tracy, ни исходников шейдеров.
        args.no_tracy = true;
        args.no_hot_reload = true;
    }
    if player {
        args.no_tracy = true;
        args.no_hot_reload = true;
    }
    if args.help {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args.version {
        println!("{} ({GIT_COMMIT})", reyvec_app::engine_title());
        return ExitCode::SUCCESS;
    }

    let log = reyvec_app::init_logging();
    tracing::info!(
        "{} запущен, коммит {GIT_COMMIT}",
        reyvec_app::engine_title()
    );
    if let Some(path) = &log.path {
        tracing::info!("Лог пишется в {}", path.display());
    }

    if args.list_gpus {
        return match reyvec_app::list_adapters(args.validation) {
            Ok(list) => {
                println!("Видеокарты:");
                for a in &list {
                    println!("  {a}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                tracing::error!("{e}");
                ExitCode::FAILURE
            }
        };
    }

    if args.repeat_check {
        return repeat_check();
    }
    if let Some(file) = &args.replay {
        return replay(std::path::Path::new(file));
    }
    if let Some((scene, n, habit)) = &args.bots {
        return bots(scene, *n, habit);
    }
    if let Some((dir, xp)) = &args.levels {
        return hero_levels(dir, *xp);
    }
    if let Some((target, edits)) = &args.save {
        return save_tool(target, edits);
    }
    if let Some((dir, dialog, rest)) = &args.talk {
        return talk_sides(dir, dialog, rest);
    }
    if let Some(dir) = &args.timeline {
        let Some(root) = story_root(dir) else {
            println!("Не нашлась папка проекта {dir} с папкой story (пример: --timeline .).");
            return ExitCode::FAILURE;
        };
        let (story, _) = reyvec_app::Story::load_dir(&root.join("story"));
        println!("{}", reyvec_app::timeline::report(&story));
        return ExitCode::SUCCESS;
    }
    if let Some(dir) = &args.decisions {
        let root = story_root(dir);
        let Some(root) = root else {
            println!("Не нашлась папка проекта {dir} с папкой story (пример: --decisions .).");
            return ExitCode::FAILURE;
        };
        println!("Следы решений:\n{}", reyvec_app::traces::project(&root));
        return ExitCode::SUCCESS;
    }
    if let Some((dir, name)) = &args.lore {
        return lore(dir, name.as_deref());
    }
    if let Some(dir) = &args.craft {
        return craft(dir);
    }
    if let Some((dir, days)) = &args.economy {
        return economy(dir, *days);
    }
    if let Some((dir, n, seed)) = &args.residents {
        return residents(dir, *n, *seed);
    }
    if let Some((dir, days, seed)) = &args.factions {
        return factions(dir, *days, *seed);
    }
    if let Some((dir, seed)) = &args.town_day {
        return town_day(dir, *seed);
    }
    if let Some((dir, days, seed)) = &args.town {
        return town(dir, *days, *seed);
    }
    if let Some((scene, n)) = &args.balance {
        return balance(scene, *n);
    }
    if let Some(file) = &args.video {
        // Путь от текущей папки, а если там нет — от папки движка (как у примеров сцен).
        let path = std::path::PathBuf::from(file);
        let path = if path.is_file() {
            Some(path)
        } else {
            project_file(file)
        };
        return match path {
            Some(path) => video_check::run(&path),
            None => {
                println!("Ролик не найден: {file}");
                ExitCode::FAILURE
            }
        };
    }

    // В отладочной сборке валидация включена всегда: так ошибки ловятся сразу.
    let validation = args.validation || cfg!(debug_assertions);
    let read = |what: &str, path: &Option<String>| match path {
        None => Ok(None),
        Some(path) => match std::fs::read(path) {
            Ok(data) => {
                tracing::info!("Свой {what}: {path}");
                Ok(Some(std::sync::Arc::<[u8]>::from(data)))
            }
            Err(e) => {
                tracing::error!("Не прочитать {what} «{path}»: {e}");
                Err(ExitCode::FAILURE)
            }
        },
    };
    // Проект игры (Пр.1): его первая сцена открывается как свой файл, если флагами не
    // назвали другой; имя игры идёт в заголовок окна.
    let mut menu_scene = None;
    let mut first_scene = None;
    let project = match &args.project {
        None => None,
        Some(dir) => match reyvec_app::Project::open(std::path::Path::new(dir)) {
            Ok(project) => {
                match (&project.first, &project.app) {
                    (Some((path, _)), _) => {
                        tracing::info!(
                            "Проект «{}»: первая сцена {}",
                            project.name,
                            path.display()
                        );
                    }
                    (None, Some(app)) => {
                        tracing::info!(
                            "Проект «{}»: приложение, экран ui/{}",
                            project.name,
                            app.screen
                        );
                    }
                    (None, None) => {}
                }
                let own = args.scene_file.is_none()
                    && args.space_file.is_none()
                    && args.world_file.is_none();
                // Уровень-меню (Кам.3): игра начинает с него, первая сцена — по «Новой
                // игре». Первая сцена уровнем (`.rlevel`) так не начинается: меню над ней.
                let menu = project.menu.as_ref().filter(|_| {
                    own && !args.no_menu
                        && project
                            .first
                            .as_ref()
                            .is_some_and(|(_, k)| *k != reyvec_app::SceneKind::Level)
                });
                if let Some((path, kind)) = menu {
                    tracing::info!("Проект «{}»: уровень-меню {}", project.name, path.display());
                    let file = Some(path.to_string_lossy().into_owned());
                    match kind {
                        reyvec_app::SceneKind::Volume => args.space_file = file,
                        _ => args.scene_file = file,
                    }
                    menu_scene = Some(path.clone());
                    first_scene = project.first.as_ref().map(|(p, _)| p.clone());
                    // Лист первой сцены под объёмом-меню: мир 2D готов к «Новой игре».
                    if let Some((p, reyvec_app::SceneKind::Sheet)) = &project.first
                        && args.scene_file.is_none()
                    {
                        args.scene_file = Some(p.to_string_lossy().into_owned());
                    }
                } else if let Some((path, kind)) = &project.first
                    && own
                {
                    let file = Some(path.to_string_lossy().into_owned());
                    match kind {
                        reyvec_app::SceneKind::Sheet => args.scene_file = file,
                        reyvec_app::SceneKind::Volume => args.space_file = file,
                        reyvec_app::SceneKind::Level => args.world_file = file,
                    }
                }
                Some(project)
            }
            Err(e) => {
                tracing::error!("Проект не открыт: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    // Файл уровня (С.1): его объём и лист открываются как свои файлы сцен.
    let world = match &args.world_file {
        None => None,
        Some(path) => match read_world(path) {
            Ok(world) => {
                if args.space_file.is_none() {
                    args.space_file = world.space_path().map(|p| p.to_string_lossy().into_owned());
                }
                if args.scene_file.is_none() {
                    args.scene_file = world
                        .sheets
                        .first()
                        .map(|s| world.path_of(&s.file).to_string_lossy().into_owned());
                }
                Some(world)
            }
            Err(e) => {
                tracing::error!("Файл уровня «{path}»: {e}");
                return ExitCode::FAILURE;
            }
        },
    };
    // Приложение (витрина UI): мира нет, за экраном — пустой лист.
    let app = project.as_ref().and_then(|p| p.app.clone());
    let (scene_file, scene_text) = if app.is_some() && args.scene_file.is_none() {
        (None, Some(std::sync::Arc::from(EMPTY_SHEET)))
    } else {
        match user_file(&args.scene_file, "scenes/first-room.rscene") {
            Ok(found) => found,
            Err(code) => return code,
        }
    };
    let (space_file, space_text) = match user_file(&args.space_file, "scenes/3d/space.rspace") {
        Ok(found) => found,
        Err(code) => return code,
    };
    let files = match (read("SVG", &args.svg), read("файл Motif", &args.motif)) {
        (Ok(svg), Ok(motif)) => reyvec_app::UserFiles {
            svg,
            motif,
            scene: scene_text,
            scene_dir: scene_file
                .as_deref()
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_path_buf),
            space_dir: space_file
                .as_deref()
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_path_buf),
            space: space_text,
        },
        (Err(code), _) | (_, Err(code)) => return code,
    };
    // Со своим файлом песочница начинает с его сцены. Мир с объёмом и листом (С.4) — со
    // сцены «из файла»: лист в кадре объёма.
    let world_view = world
        .as_ref()
        .is_some_and(|w| w.space.is_some() && !w.sheets.is_empty());
    if args.scene.is_none() {
        if world_view {
            args.scene = Some(reyvec_app::DemoScene::File);
        } else if args.space_file.is_some() {
            args.scene = Some(reyvec_app::DemoScene::Space);
        } else if args.scene_file.is_some() || app.is_some() {
            args.scene = Some(reyvec_app::DemoScene::File);
        } else if files.motif.is_some() {
            args.scene = Some(reyvec_app::DemoScene::Motif);
        } else if files.svg.is_some() {
            args.scene = Some(reyvec_app::DemoScene::Svg);
        }
    }
    if let Some(path) = &args.snapshot {
        return snapshot_headless(path, &args, validation, files, world);
    }
    if let Some(model) = &args.model_views {
        return model_views_headless(model, &args, validation);
    }
    if let Some((file, sides)) = &args.sprites {
        return sprites_headless(file, *sides, &args, validation, false);
    }
    if let Some(file) = &args.icons {
        return sprites_headless(file, 1, &args, validation, true);
    }
    // Для строки замера (Дм.0): что именно мерили.
    let report = args.report.clone();
    let report_name = match (&args.scene_file, &args.space_file, args.scene) {
        (Some(file), _, Some(reyvec_app::DemoScene::File)) | (Some(file), _, None) => file.clone(),
        (_, Some(file), Some(reyvec_app::DemoScene::Space)) => file.clone(),
        (_, _, Some(scene)) => format!("{scene:?}"),
        _ => "первая сцена".into(),
    };
    if player && project.is_none() {
        tracing::error!(
            "Игра не найдена: рядом с программой нет папки {GAME_FOLDER} с project.ron"
        );
        return ExitCode::FAILURE;
    }
    let config = reyvec_app::AppConfig {
        title: match &project {
            Some(project) if player => project.name.clone(),
            Some(project) => format!("{} | {}", project.name, reyvec_app::engine_title()),
            None => reyvec_app::engine_title(),
        },
        gpu: reyvec_app::GpuOptions {
            validation,
            gpu: args.gpu,
        },
        vsync: !args.no_vsync && !args.fast && args.movie.is_none(),
        hot_reload: !args.no_hot_reload,
        tracy: !args.no_tracy,
        scene: args.scene.unwrap_or_default(),
        msaa: args.msaa,
        perceptual_edges: args.editor_edges,
        fill: args.fill.unwrap_or_default(),
        zoom: args.zoom,
        files,
        world,
        scene_file,
        space_file,
        // Главное меню (Пр.4): у игры с проектом и сценой 2D; `--no-menu` — сразу в сцену.
        // У приложения вместо меню свой экран.
        main_menu: project
            .as_ref()
            .filter(|p| {
                p.app.is_none()
                    && !args.no_menu
                    && (args.scene_file.is_some() || menu_scene.is_some())
            })
            .map(|p| p.name.clone()),
        menu_scene,
        first_scene,
        project_dir: project.as_ref().map(|p| p.dir.clone()),
        game_name: project.as_ref().map(|p| p.name.clone()),
        max_frames: args.frames,
        max_seconds: args.seconds,
        maximized: args.maximized,
        player,
        talk_pauses_world: project.as_ref().is_some_and(|p| p.talk_pauses_world),
        novel: project.as_ref().and_then(|p| p.novel.clone()),
        app,
        scenario: args.scenario.as_ref().map(|file| {
            let out = args.out.as_deref().unwrap_or("snapshots/scenario");
            (file.into(), out.into())
        }),
        fixed_fps: args.fixed_fps.or(args.fast.then_some(60)),
        mute: args.fast,
        hidden: args.hidden,
        fx_lab: args.fx_lab.clone(),
        movie: args.movie.as_ref().map(Into::into),
    };

    if args.isoclay_bench.is_some() && args.space_file.is_none() {
        tracing::error!(
            "--isoclay-bench меряет стенд: нужен ещё --space-file scenes\\3d\\modeller-bench.rspace"
        );
        return ExitCode::FAILURE;
    }
    let lab = match args.isoclay_bench.clone() {
        Some(path) => lab::SandboxLab::with_isoclay_bench(path),
        None => lab::SandboxLab::default(),
    };
    let scenario = config.scenario.is_some();
    let result = reyvec_app::run_with(config, Some(Box::new(lab)));
    let errors = reyvec_app::validation_error_count();
    match result {
        Ok(summary) => {
            tracing::info!(
                "Готово: {} кадров на «{}», в среднем {:.0} FPS",
                summary.frames,
                summary.adapter,
                summary.average_fps
            );
            if let Some(gpu) = &summary.gpu {
                tracing::info!("Видеокарта на кадр в среднем: {}", gpu.describe());
            }
            if let Some(pace) = &summary.pace {
                tracing::info!("Ровность: {}", pace.describe());
            }
            if let Some(path) = &report {
                let line = report_line(&report_name, &summary);
                if let Err(e) = append_line(std::path::Path::new(path), &line) {
                    tracing::error!("Не удалось дописать замер в «{path}»: {e}");
                }
            }
            if errors > 0 {
                tracing::error!("Слои валидации нашли ошибок: {errors}. Пришлите reyvec.log");
                return ExitCode::FAILURE;
            }
            if validation {
                tracing::info!("Ошибок валидации Vulkan: 0");
            }
            if scenario && summary.scenario != Some(true) {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("Не удалось запустить: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Строка замера для `--report` (Дм.0): поля через « | », чтобы читать глазами и таблицей.
fn report_line(name: &str, summary: &reyvec_app::RunSummary) -> String {
    let gpu = summary
        .gpu
        .as_ref()
        .map_or("нет".to_string(), |g| format!("{:.2} мс", g.total_ms));
    let pace = summary
        .pace
        .as_ref()
        .map_or("мало кадров".to_string(), reyvec_app::PaceSummary::describe);
    format!(
        "{name} | {} | {:.0} FPS | видеокарта на кадр {gpu} | {pace}",
        summary.adapter, summary.average_fps
    )
}

/// Дописать строку в конец файла (папку создать, если её нет).
fn append_line(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Args, String> {
        parse_args(s.split_whitespace().map(String::from))
    }

    #[test]
    fn empty_args() {
        assert_eq!(parse(""), Ok(Args::default()));
    }

    #[test]
    fn isoclay_bench_flag() {
        let a = parse("--isoclay-bench dist/iso.txt --space-file scenes/3d/modeller-bench.rspace")
            .unwrap();
        assert_eq!(a.isoclay_bench.as_deref(), Some("dist/iso.txt"));
        assert!(parse("--isoclay-bench").is_err());
    }

    #[test]
    fn report_flag_and_line() {
        let a = parse("--report dist/zamer.txt --maximized").unwrap();
        assert_eq!(a.report.as_deref(), Some("dist/zamer.txt"));
        assert!(a.maximized);
        let summary = reyvec_app::RunSummary {
            frames: 600,
            adapter: "AMD Radeon(TM) Graphics".into(),
            average_fps: 61.4,
            gpu: None,
            pace: None,
            scenario: None,
        };
        let line = report_line("scenes/first-room.rscene", &summary);
        assert_eq!(
            line,
            "scenes/first-room.rscene | AMD Radeon(TM) Graphics | 61 FPS | видеокарта на кадр нет | мало кадров"
        );
        let dir = std::env::temp_dir().join(format!("reyvec-report-{}", std::process::id()));
        let file = dir.join("z").join("zamer.txt");
        append_line(&file, "раз").unwrap();
        append_line(&file, "два").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "раз\nдва\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn all_flags() {
        let a = parse(
            "--gpu radeon --no-vsync --no-hot-reload --no-tracy --validation --frames 120 --seconds 2.5",
        )
        .unwrap();
        assert!(a.no_tracy);
        assert_eq!(a.seconds, Some(2.5));
        assert_eq!(a.gpu.as_deref(), Some("radeon"));
        assert!(a.no_vsync && a.no_hot_reload && a.validation);
        assert_eq!(a.frames, Some(120));
    }

    #[test]
    fn fast_run_flags() {
        let a = parse("--scenario s.txt --fast").unwrap();
        assert!(a.fast);
        assert_eq!(a.fixed_fps, None);
        let a = parse("--fixed-fps 30").unwrap();
        assert_eq!(a.fixed_fps, Some(30));
        assert!(parse("--fixed-fps 0").is_err());
        let a = parse("--movie прогон.avi --hidden").unwrap();
        assert_eq!(a.movie.as_deref(), Some("прогон.avi"));
        assert!(a.hidden);
        assert!(parse("--movie прогон.mp4").is_ok());
        assert!(parse("--movie прогон.webm").is_ok());
        assert!(parse("--movie прогон.mkv").is_err());
        assert!(parse("--fixed-fps").is_err());
    }

    #[test]
    fn scenario_flags() {
        let a = parse("--scenario шаги.txt --out итог").unwrap();
        assert_eq!(a.scenario.as_deref(), Some("шаги.txt"));
        assert_eq!(a.out.as_deref(), Some("итог"));
        assert!(parse("--scenario").is_err());
    }

    #[test]
    fn repeat_check_flag() {
        assert!(parse("--repeat-check").unwrap().repeat_check);
    }

    #[test]
    fn video_flag() {
        let a = parse("--video ролик.webm").unwrap();
        assert_eq!(a.video.as_deref(), Some("ролик.webm"));
        assert!(parse("--video").is_err());
    }

    #[test]
    fn bots_flag() {
        let a = parse("--bots арена.rscene 20").unwrap();
        assert_eq!(a.bots, Some(("арена.rscene".into(), 20, String::new())));
        let a = parse("--bots арена.rscene --no-vsync").unwrap();
        assert_eq!(a.bots, Some(("арена.rscene".into(), 100, String::new())));
        assert!(a.no_vsync);
        let a = parse("--bots арена.rscene 20 все").unwrap();
        assert_eq!(a.bots, Some(("арена.rscene".into(), 20, "все".into())));
        let a = parse("--bots арена.rscene ломатель").unwrap();
        assert_eq!(
            a.bots,
            Some(("арена.rscene".into(), 100, "ломатель".into()))
        );
        assert!(parse("--bots").is_err());
    }

    #[test]
    fn factions_flag() {
        let a = parse("--factions games/demo 90 2").unwrap();
        assert_eq!(a.factions, Some(("games/demo".into(), 90, 2)));
        assert!(parse("--factions").is_err());
    }

    #[test]
    fn town_day_flag() {
        let a = parse("--town-day games/demo 4").unwrap();
        assert_eq!(a.town_day, Some(("games/demo".into(), 4)));
        assert!(parse("--town-day").is_err());
    }

    #[test]
    fn town_flag() {
        let a = parse("--town games/demo 60 3").unwrap();
        assert_eq!(a.town, Some(("games/demo".into(), 60, 3)));
        let a = parse("--town games/demo").unwrap();
        assert_eq!(a.town, Some(("games/demo".into(), 30, 1)));
        assert!(parse("--town").is_err());
    }

    #[test]
    fn residents_flag() {
        let a = parse("--residents games/demo 50 7").unwrap();
        assert_eq!(a.residents, Some(("games/demo".into(), 50, 7)));
        let a = parse("--residents games/demo").unwrap();
        assert_eq!(a.residents, Some(("games/demo".into(), 200, 1)));
        assert!(parse("--residents").is_err());
    }

    #[test]
    fn sprites_flag() {
        let a = parse("--sprites scenes/3d/states.rspace 4").unwrap();
        assert_eq!(a.sprites, Some(("scenes/3d/states.rspace".into(), 4)));
        let a = parse("--sprites a.rshape").unwrap();
        assert_eq!(a.sprites, Some(("a.rshape".into(), 8)));
        assert_eq!(
            parse("--icons a.rspace").unwrap().icons,
            Some("a.rspace".into())
        );
        assert!(parse("--sprites").is_err());
    }

    #[test]
    fn economy_flag() {
        let a = parse("--economy games/demo 30").unwrap();
        assert_eq!(a.economy, Some(("games/demo".into(), 30)));
        let a = parse("--economy games/demo").unwrap();
        assert_eq!(a.economy, Some(("games/demo".into(), 100)));
        assert!(parse("--economy").is_err());
    }

    #[test]
    fn levels_flag() {
        let a = parse("--levels games/demo 10").unwrap();
        assert_eq!(a.levels, Some(("games/demo".into(), 10.0)));
        let a = parse("--levels games/demo").unwrap();
        assert_eq!(a.levels, Some(("games/demo".into(), 5.0)));
        assert!(parse("--levels").is_err());
    }

    #[test]
    fn save_flag() {
        let a = parse("--save games/demo hp=5 item.mech=1").unwrap();
        assert_eq!(
            a.save,
            Some((
                "games/demo".into(),
                vec!["hp=5".to_string(), "item.mech=1".to_string()]
            ))
        );
        let a = parse("--save games/demo --no-menu").unwrap();
        assert_eq!(a.save, Some(("games/demo".into(), Vec::new())));
        assert!(parse("--save").is_err());
    }

    #[test]
    fn lore_flag() {
        let a = parse("--lore games/demo старый мастер").unwrap();
        assert_eq!(
            a.lore,
            Some(("games/demo".into(), Some("старый мастер".into())))
        );
        assert_eq!(parse("--lore .").unwrap().lore, Some((".".into(), None)));
        assert!(parse("--lore").is_err());
        assert_eq!(parse("--decisions .").unwrap().decisions, Some(".".into()));
        assert!(parse("--decisions").is_err());
        let t = parse("--talk . kuznec.privet a=1 vs a=2")
            .unwrap()
            .talk
            .unwrap();
        assert_eq!((t.0.as_str(), t.1.as_str()), (".", "kuznec.privet"));
        assert_eq!(t.2, ["a=1", "vs", "a=2"]);
        assert!(parse("--talk .").is_err());
        assert_eq!(parse("--timeline .").unwrap().timeline, Some(".".into()));
    }

    #[test]
    fn craft_flag() {
        let a = parse("--craft games/demo").unwrap();
        assert_eq!(a.craft, Some("games/demo".into()));
        assert!(parse("--craft").is_err());
    }

    #[test]
    fn balance_flag() {
        let a = parse("--balance арена.rscene 30").unwrap();
        assert_eq!(a.balance, Some(("арена.rscene".into(), 30)));
        let a = parse("--balance арена.rscene").unwrap();
        assert_eq!(a.balance, Some(("арена.rscene".into(), 50)));
        assert!(parse("--balance").is_err());
    }

    #[test]
    fn replay_flag() {
        let a = parse("--replay запись.rreplay").unwrap();
        assert_eq!(a.replay.as_deref(), Some("запись.rreplay"));
        assert!(parse("--replay").is_err());
    }

    #[test]
    fn snapshot_args() {
        let a = parse("--snapshot out/кадр.png --time 2.5 --size 640x360").unwrap();
        assert_eq!(a.snapshot.as_deref(), Some("out/кадр.png"));
        assert_eq!(a.time, Some(2.5));
        assert_eq!(a.size, Some((640, 360)));
        assert_eq!(parse_size("1920х1080"), Some((1920, 1080)));
        assert_eq!(parse_size("0x10"), None);
        assert!(parse("--size big").is_err());
        assert!(parse("--time -1").is_err());
        assert_eq!(
            parse("--level-view field").unwrap().level_view,
            Some(reyvec_app::LevelRender::Field)
        );
        assert!(parse("--level-view 3d").is_err());
        let a = parse("--model-views scenes/3d/models/фабрика/дуб.rrecipe --out листы").unwrap();
        assert_eq!(
            a.model_views.as_deref(),
            Some("scenes/3d/models/фабрика/дуб.rrecipe")
        );
        assert!(parse("--model-views").is_err());
    }

    #[test]
    fn scene_arg() {
        assert_eq!(parse("").unwrap().scene, None);
        assert_eq!(
            parse("--scene gpu").unwrap().scene,
            Some(reyvec_app::DemoScene::Gpu)
        );
        assert_eq!(
            parse("--scene vector").unwrap().scene,
            Some(reyvec_app::DemoScene::Vector)
        );
        assert_eq!(
            parse("--scene light").unwrap().scene,
            Some(reyvec_app::DemoScene::Light)
        );
        assert_eq!(
            parse("--scene lamps").unwrap().scene,
            Some(reyvec_app::DemoScene::Lamps)
        );
        assert_eq!(
            parse("--scene blobs").unwrap().scene,
            Some(reyvec_app::DemoScene::Blobs)
        );
        assert_eq!(
            parse("--scene lab").unwrap().scene,
            Some(reyvec_app::DemoScene::Lab)
        );
        assert_eq!(
            parse("--scene morph").unwrap().scene,
            Some(reyvec_app::DemoScene::Morph)
        );
        assert_eq!(
            parse("--scene layers").unwrap().scene,
            Some(reyvec_app::DemoScene::Layers)
        );
        assert_eq!(
            parse("--scene masks").unwrap().scene,
            Some(reyvec_app::DemoScene::Masks)
        );
        assert_eq!(
            parse("--scene svg").unwrap().scene,
            Some(reyvec_app::DemoScene::Svg)
        );
        assert_eq!(parse("--svg a.svg").unwrap().svg.as_deref(), Some("a.svg"));
        assert_eq!(
            parse("--scene file").unwrap().scene,
            Some(reyvec_app::DemoScene::File)
        );
        assert_eq!(
            parse("--scene-file my.ron").unwrap().scene_file.as_deref(),
            Some("my.ron")
        );
        assert!(parse("--scene-file").is_err());
        assert_eq!(
            parse("--space-file my3d.ron")
                .unwrap()
                .space_file
                .as_deref(),
            Some("my3d.ron")
        );
        assert!(parse("--space-file").is_err());
        assert_eq!(
            parse("--world-file w.ron").unwrap().world_file.as_deref(),
            Some("w.ron")
        );
        assert!(parse("--world-file").is_err());
        assert!(parse("--svg").is_err());
        assert_eq!(
            parse("--scene motif").unwrap().scene,
            Some(reyvec_app::DemoScene::Motif)
        );
        assert_eq!(
            parse("--scene text").unwrap().scene,
            Some(reyvec_app::DemoScene::Text)
        );
        assert_eq!(
            parse("--scene stress-morph").unwrap().scene,
            Some(reyvec_app::DemoScene::StressMorph)
        );
        assert_eq!(
            parse("--motif a.reyvec.json").unwrap().motif.as_deref(),
            Some("a.reyvec.json")
        );
        assert!(parse("--motif").is_err());
        assert_eq!(
            parse("--scene stream").unwrap().scene,
            Some(reyvec_app::DemoScene::Stream)
        );
        assert_eq!(
            parse("--fill shape").unwrap().fill,
            Some(reyvec_app::FillMode::PerShape)
        );
        assert!(parse("--fill quads").is_err());
        assert_eq!(
            parse("--scene 3d").unwrap().scene,
            Some(reyvec_app::DemoScene::Space)
        );
        assert!(parse("--scene 4d").is_err());
        assert_eq!(parse("--msaa 8").unwrap().msaa, Some(reyvec_app::Msaa::X8));
        assert_eq!(
            parse("--msaa off").unwrap().msaa,
            Some(reyvec_app::Msaa::Off)
        );
        assert_eq!(parse("--msaa 2").unwrap().msaa, Some(reyvec_app::Msaa::X2));
        assert!(parse("--msaa 3").is_err());
        assert!(parse("--scene").is_err());
    }

    #[test]
    fn project_flag_takes_a_folder() {
        assert_eq!(
            parse("--project игра").unwrap().project.as_deref(),
            Some("игра")
        );
        assert!(parse("--project").is_err());
        // Архив игры (Дм.7): папка game с project.ron рядом с программой.
        let dir = std::env::temp_dir().join(format!("reyvec-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(GAME_FOLDER)).unwrap();
        assert_eq!(bundled_game(&dir), None, "без project.ron — не игра");
        std::fs::write(dir.join(GAME_FOLDER).join("project.ron"), "()").unwrap();
        assert_eq!(bundled_game(&dir), Some(dir.join(GAME_FOLDER)));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!parse("--project игра").unwrap().no_menu);
        assert!(parse("--project игра --no-menu").unwrap().no_menu);
    }

    #[test]
    fn bad_args() {
        assert!(parse("--gpu").is_err());
        assert!(parse("--report").is_err());
        assert!(parse("--frames ten").is_err());
        assert!(parse("--seconds -1").is_err());
        assert!(parse("--fullscreen").is_err());
    }
}
