//! Уровни из блоков с правилами подстановки (Кб.1, `docs/roadmap/bloki.md`).
//!
//! Уровень хранит только **замысел**: сетку клеток по этажам, в клетке — метка («пол»,
//! «стена», «лестница»…). Какая деталь и каким вариантом встанет в клетку, решают
//! правила **набора** ([`Kit`], файл `.rkit`). Правило смотрит на клетку и её соседей
//! (образец 3 × 3 на этом этаже, ниже и выше) и ставит одну или несколько деталей со
//! сдвигом и поворотом. Так стена сама становится углом, у края пола встают перила, а
//! смена набора перекрашивает тот же план в другой стиль.
//!
//! Крейт ничего не знает о формах и рисовании: деталь набора — что угодно, что умеет
//! читать serde (`P`), материалы — тоже (`M`). Сцена «3D» подставляет свои формы и
//! материалы и получает из [`layout`] список «какая деталь, где, с каким поворотом».
//!
//! Оси: x — столбец строки, z — номер строки (первая строка дальше всех, z растёт к
//! зрителю), y — этаж. Поворот — вокруг вертикали в градусах, как у предметов сцены
//! (`turn.1`): четверть оборота переводит направление −z («вперёд», первая строка
//! образца) в −x.

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

/// Шапка файла набора.
pub const KIT_FORMAT: &str = "reyvec-kit";

/// Метка клеток ниже нижнего этажа: там земля. Она не пустая (`_` её не берёт), поэтому
/// у края пола первого этажа перила сами не встают.
pub const GROUND: &str = "земля";

/// Окончание файла набора.
pub const KIT_EXTENSION: &str = ".rkit";

/// Файл с таким именем — набор (по нему следят за правками).
pub fn is_kit_file(name: &str) -> bool {
    name.to_lowercase().ends_with(KIT_EXTENSION)
}

/// Набор (`.rkit`): размер клетки, метки, детали и правила по порядку.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kit<P, M> {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub name: String,
    /// Размер клетки, м: ширина (x), высота этажа (y), глубина (z).
    #[serde(default = "cell")]
    pub cell: [f32; 3],
    /// Метки и буквы, которыми их пишут в строках этажей.
    pub labels: Vec<LabelEntry>,
    /// Группы меток (`"стенка": ["стена", "проём"]`): в образце группа берёт любую из них.
    #[serde(default)]
    pub groups: BTreeMap<String, Vec<String>>,
    /// Материалы деталей: сцена добавит те, которых у неё нет.
    #[serde(default = "Vec::new")]
    pub materials: Vec<M>,
    pub pieces: Vec<PieceEntry<P>>,
    pub rules: Vec<Rule>,
}

fn cell() -> [f32; 3] {
    [1.0, 3.0, 1.0]
}

/// Метка и её буква в строках этажей.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LabelEntry {
    pub name: String,
    pub char: String,
}

/// Деталь набора: имя, материал и форма (`P` — что даёт сцена).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PieceEntry<P> {
    pub name: String,
    #[serde(default)]
    pub material: String,
    pub shape: P,
    /// Форма для физики вместо `shape` (Кб.2): пандус у лестницы, одна коробка у
    /// резной стены. Нет — физика берёт саму деталь.
    #[serde(default = "none")]
    pub solid: Option<P>,
}

fn none<P>() -> Option<P> {
    None
}

/// Правило подстановки.
///
/// `near`, `below`, `above` — образец по три строки из трёх слов (этот этаж, этаж ниже,
/// этаж выше); пустой список — «что угодно». Первая строка — дальний ряд (−z), в
/// середине `near` — сама клетка (слово любое, принято `@`). Слова:
/// - `*` — что угодно;
/// - `_` — пусто;
/// - имя метки или группы — она;
/// - `!имя` — не она (`!_` — не пусто).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(default)]
    pub name: String,
    /// Метка (или группа) клетки, к которой правило относится.
    pub on: String,
    #[serde(default)]
    pub near: Vec<String>,
    #[serde(default)]
    pub below: Vec<String>,
    #[serde(default)]
    pub above: Vec<String>,
    /// Какие повороты образца пробовать.
    #[serde(default)]
    pub turns: Turns,
    /// Ставить детали в каждом подошедшем повороте, а не только в первом (перила по
    /// всем открытым краям пола).
    #[serde(default)]
    pub all_turns: bool,
    /// Подошло — всё равно проверять следующие правила (перила, а под ними ещё плита).
    #[serde(default)]
    pub keep_going: bool,
    /// Что поставить (один вариант).
    #[serde(default)]
    pub place: Vec<Place>,
    /// Несколько вариантов с весами: выбирается один, случайно, но всегда одинаково
    /// для этой клетки и числа случайности уровня. Если есть, `place` не нужен.
    #[serde(default)]
    pub variants: Vec<Variant>,
    /// Условия по месту клетки (Кб.7): этаж, каждая N-я клетка, край сетки.
    #[serde(default)]
    pub when: When,
    /// Ряд (Кб.7б): правило берёт сразу весь прямой ряд подходящих клеток вдоль x
    /// образца и ставит детали один раз, в его начале, длиной во весь ряд
    /// ([`Placed::length`]). Остальные клетки ряда считаются подошедшими, без деталей.
    #[serde(default)]
    pub run: bool,
    /// Правило по углам (двойная сетка, Кб.7в): образец — две строки по два слова,
    /// четыре клетки вокруг угла клетки (`["a b", "c d"]`: `a` — дальняя левая, `d` —
    /// ближняя правая). Детали ставятся в сам угол. Правило смотрит на угол, если хоть
    /// одна из четырёх клеток — метка `on`; `near`, `below`, `above` с ним не пишутся.
    #[serde(default)]
    pub corner: Vec<String>,
}

/// Условия правила по месту клетки (Кб.7). Заданные — все сразу; пустое — всегда.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    /// Этажи от и до, включительно: `levels: (1, 1)` — только первый.
    #[serde(default)]
    pub levels: Option<[i32; 2]>,
    /// Каждая N-я клетка, считая от начала сетки: `every: (n: 3, along: X)`.
    #[serde(default)]
    pub every: Option<Every>,
    /// `true` — только клетки на краю сетки (крайний ряд или столбец), `false` — только
    /// внутри.
    #[serde(default)]
    pub edge: Option<bool>,
}

/// «Каждая N-я клетка»: номер клетки вдоль оси минус `offset` делится на `n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Every {
    pub n: u32,
    #[serde(default)]
    pub along: Along,
    #[serde(default)]
    pub offset: i32,
}

/// Вдоль какой оси считать «каждую N-ю».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Along {
    /// По x (вправо).
    X,
    /// По z (вперёд).
    Z,
    /// По обеим: клетки сетки с шагом N в обе стороны.
    #[default]
    Both,
}

impl When {
    /// Пустое условие (поле не пишется в файл).
    pub fn is_empty(&self) -> bool {
        *self == When::default()
    }

    /// Подходит ли клетка; `edges` — крайние x и z сетки: (min x, max x, min z, max z).
    pub fn fits(&self, cell: [i32; 3], edges: [i32; 4]) -> bool {
        if let Some([lo, hi]) = self.levels
            && !(lo..=hi).contains(&cell[1])
        {
            return false;
        }
        if let Some(e) = self.every {
            let n = e.n.max(1) as i32;
            let ok = |v: i32| (v - e.offset).rem_euclid(n) == 0;
            let fit = match e.along {
                Along::X => ok(cell[0]),
                Along::Z => ok(cell[2]),
                Along::Both => ok(cell[0]) && ok(cell[2]),
            };
            if !fit {
                return false;
            }
        }
        if let Some(want) = self.edge {
            let [x0, x1, z0, z1] = edges;
            let on = cell[0] == x0 || cell[0] == x1 || cell[2] == z0 || cell[2] == z1;
            if on != want {
                return false;
            }
        }
        true
    }
}

/// Какие повороты образца пробует правило.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Turns {
    /// Только как написан.
    One,
    /// Четыре поворота по четверти оборота.
    #[default]
    Four,
    /// Четыре поворота и они же в зеркале (для деталей, одинаковых слева и справа).
    Mirror,
}

/// Деталь в правиле: имя, сдвиг от середины низа клетки (м, в осях образца) и поворот.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub piece: String,
    #[serde(default)]
    pub at: [f32; 3],
    #[serde(default)]
    pub turn: f32,
}

/// Вариант правила с весом.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    #[serde(default = "one")]
    pub weight: f32,
    pub place: Vec<Place>,
}

fn one() -> f32 {
    1.0
}

/// Сетка замысла в файле уровня (`blocks:` в сцене «3D»).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlocksEntry {
    /// Путь к набору от папки уровня.
    pub kit: String,
    /// Где угол сетки (дальний левый низ клетки (0, 0, 0)), м.
    #[serde(default)]
    pub at: [f32; 3],
    /// Число случайности: выбирает варианты деталей.
    #[serde(default)]
    pub seed: u64,
    /// Свои буквы поверх букв набора: `{"x": "стена"}`.
    #[serde(default)]
    pub legend: BTreeMap<String, String>,
    pub floors: Vec<FloorEntry>,
    /// Ручные исключения: эта клетка — эта деталь, правила её не трогают.
    #[serde(default)]
    pub pinned: Vec<Pin>,
}

/// Этаж сетки: номер и строки букв (пробел — пусто).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorEntry {
    #[serde(default)]
    pub level: i32,
    pub rows: Vec<String>,
}

/// Ручное исключение: клетка `(x, этаж, z)`, деталь (пустое имя — ничего) и поворот.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub cell: [i32; 3],
    #[serde(default)]
    pub piece: String,
    #[serde(default)]
    pub turn: f32,
}

/// Поставленная деталь.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// Номер детали в наборе.
    pub piece: usize,
    /// Место от угла сетки, м.
    pub at: [f32; 3],
    /// Поворот вокруг вертикали, градусы.
    pub turn: f32,
    /// Клетка `(x, этаж, z)`.
    pub cell: [i32; 3],
    /// Какое правило поставило (номер в наборе); `None` — ручное исключение.
    pub rule: Option<usize>,
    /// Длина в клетках вдоль x детали (Кб.7б, правило-ряд); обычно 1. `at` — середина
    /// ряда.
    pub length: u32,
}

/// Итог раскладки: детали и клетки, для которых не нашлось правила.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub placed: Vec<Placed>,
    /// Клетки с меткой, к которым не подошло ни одно правило (стенд покажет их красным).
    pub missing: Vec<[i32; 3]>,
    /// Сколько раз сработало каждое правило.
    pub hits: Vec<usize>,
}

/// Сетка замысла: метка в каждой занятой клетке.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    cells: HashMap<[i32; 3], u16>,
}

impl Grid {
    /// Метка клетки: номер в наборе или `None` (пусто).
    pub fn get(&self, cell: [i32; 3]) -> Option<u16> {
        self.cells.get(&cell).copied()
    }

    /// Поставить метку (или убрать — `None`).
    pub fn set(&mut self, cell: [i32; 3], label: Option<u16>) {
        match label {
            Some(l) => {
                self.cells.insert(cell, l);
            }
            None => {
                self.cells.remove(&cell);
            }
        }
    }

    /// Занятые клетки по порядку: этаж, строка, столбец.
    pub fn cells(&self) -> Vec<([i32; 3], u16)> {
        let mut v: Vec<_> = self.cells.iter().map(|(c, l)| (*c, *l)).collect();
        v.sort_by_key(|(c, _)| (c[1], c[2], c[0]));
        v
    }

    /// Сколько клеток занято.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

/// Слово образца после разбора.
#[derive(Clone, Debug, PartialEq)]
enum Token {
    Any,
    /// Одна из меток (`u16::MAX` — земля); пустое множество — «пусто».
    Is(Vec<u16>),
    Not(Vec<u16>),
}

/// Самый длинный ряд правила-ряда (Кб.7б), клеток.
const MAX_RUN: u32 = 256;

/// Номер метки «земля» в разобранных словах.
const GROUND_ID: u16 = u16::MAX;

/// Деталь варианта: номер детали, сдвиг от клетки, поворот в градусах.
type Put = (usize, [f32; 3], f32);

/// Правило, готовое к сверке: метки клетки, клетки образца, варианты деталей.
#[derive(Clone, Debug)]
struct Compiled {
    on: Vec<u16>,
    pattern: Vec<([i32; 3], Token)>,
    turns: Turns,
    all_turns: bool,
    keep_going: bool,
    variants: Vec<(f32, Vec<Put>)>,
    when: When,
    run: bool,
    /// Образец угла: сдвиг клетки от угла (−1 или 0 по x и z) и слово.
    corner: Option<Vec<([i32; 2], Token)>>,
}

/// Набор, разобранный для раскладки: имена меток и деталей, правила.
#[derive(Clone, Debug)]
pub struct Rules {
    pub cell: [f32; 3],
    pub labels: Vec<String>,
    chars: BTreeMap<char, u16>,
    pieces: Vec<String>,
    rules: Vec<Compiled>,
}

impl<P, M> Kit<P, M> {
    /// Проверяет набор и готовит правила. Ошибка — строка для человека: какое правило и
    /// что в нём не так.
    pub fn rules(&self) -> Result<Rules, String> {
        if self.format != KIT_FORMAT {
            return Err(format!(
                "format: \"{}\", а нужен \"{KIT_FORMAT}\"",
                self.format
            ));
        }
        if self.version != 1 {
            return Err(format!(
                "version: {}, а движок знает только 1",
                self.version
            ));
        }
        if self.cell.iter().any(|v| !(v.is_finite() && *v > 0.0)) {
            return Err("cell: размеры клетки должны быть больше нуля".into());
        }
        let mut labels = Vec::new();
        let mut chars = BTreeMap::new();
        for l in &self.labels {
            if l.name == GROUND || l.name == "_" || l.name == "*" || l.name.starts_with('!') {
                return Err(format!("метка «{}»: это имя занято", l.name));
            }
            if labels.contains(&l.name) {
                return Err(format!("метка «{}» записана дважды", l.name));
            }
            let mut it = l.char.chars();
            let (Some(c), None) = (it.next(), it.next()) else {
                return Err(format!("метка «{}»: буква должна быть одна", l.name));
            };
            if c == ' ' || chars.insert(c, labels.len() as u16).is_some() {
                return Err(format!("метка «{}»: буква «{c}» занята", l.name));
            }
            labels.push(l.name.clone());
        }
        let pieces: Vec<String> = self.pieces.iter().map(|p| p.name.clone()).collect();
        let resolve = |name: &str| -> Result<Vec<u16>, String> {
            if name == "_" {
                return Ok(Vec::new());
            }
            if name == GROUND {
                return Ok(vec![GROUND_ID]);
            }
            if let Some(i) = labels.iter().position(|l| l == name) {
                return Ok(vec![i as u16]);
            }
            if let Some(g) = self.groups.get(name) {
                let mut v = Vec::new();
                for m in g {
                    match labels.iter().position(|l| l == m) {
                        Some(i) => v.push(i as u16),
                        None if m == GROUND => v.push(GROUND_ID),
                        None => return Err(format!("группа «{name}»: нет метки «{m}»")),
                    }
                }
                return Ok(v);
            }
            Err(format!("нет метки или группы «{name}»"))
        };
        let token = |word: &str| -> Result<Token, String> {
            if word == "*" {
                Ok(Token::Any)
            } else if let Some(rest) = word.strip_prefix('!') {
                Ok(Token::Not(resolve(rest)?))
            } else {
                Ok(Token::Is(resolve(word)?))
            }
        };
        let mut rules = Vec::new();
        for (i, r) in self.rules.iter().enumerate() {
            let label = if r.name.is_empty() {
                format!("правило {}", i + 1)
            } else {
                format!("правило «{}»", r.name)
            };
            let on = resolve(&r.on).map_err(|e| format!("{label}: {e}"))?;
            let mut pattern = Vec::new();
            for (dy, rows, what) in [
                (0, &r.near, "near"),
                (-1, &r.below, "below"),
                (1, &r.above, "above"),
            ] {
                if rows.is_empty() {
                    continue;
                }
                if rows.len() != 3 {
                    return Err(format!("{label}: в {what} нужно три строки"));
                }
                for (row, line) in rows.iter().enumerate() {
                    let words: Vec<&str> = line.split_whitespace().collect();
                    if words.len() != 3 {
                        return Err(format!(
                            "{label}: строка {} в {what} — нужно три слова: «{line}»",
                            row + 1
                        ));
                    }
                    for (col, w) in words.iter().enumerate() {
                        let d = [col as i32 - 1, dy, row as i32 - 1];
                        if d == [0, 0, 0] {
                            continue;
                        }
                        let t = token(w).map_err(|e| format!("{label}: {what}: {e}"))?;
                        if t != Token::Any {
                            pattern.push((d, t));
                        }
                    }
                }
            }
            let corner = if r.corner.is_empty() {
                None
            } else {
                if !(r.near.is_empty() && r.below.is_empty() && r.above.is_empty()) {
                    return Err(format!("{label}: corner пишется без near, below и above"));
                }
                if r.corner.len() != 2 || r.run {
                    return Err(format!("{label}: в corner нужно две строки (и без run)"));
                }
                let mut c = Vec::new();
                for (row, line) in r.corner.iter().enumerate() {
                    let words: Vec<&str> = line.split_whitespace().collect();
                    if words.len() != 2 {
                        return Err(format!(
                            "{label}: строка {} в corner — нужно два слова: «{line}»",
                            row + 1
                        ));
                    }
                    for (col, w) in words.iter().enumerate() {
                        let t = token(w).map_err(|e| format!("{label}: corner: {e}"))?;
                        c.push(([col as i32 - 1, row as i32 - 1], t));
                    }
                }
                Some(c)
            };
            if r.when.every.is_some_and(|e| e.n == 0) {
                return Err(format!("{label}: every — n должно быть больше нуля"));
            }
            if let Some([lo, hi]) = r.when.levels
                && lo > hi
            {
                return Err(format!("{label}: levels — первый этаж выше второго"));
            }
            let variants_src: Vec<Variant> = if r.variants.is_empty() {
                vec![Variant {
                    weight: 1.0,
                    place: r.place.clone(),
                }]
            } else {
                r.variants.clone()
            };
            let mut variants = Vec::new();
            for v in &variants_src {
                if !(v.weight.is_finite() && v.weight >= 0.0) {
                    return Err(format!("{label}: вес варианта должен быть не меньше нуля"));
                }
                let mut places = Vec::new();
                for p in &v.place {
                    let Some(k) = pieces.iter().position(|n| *n == p.piece) else {
                        return Err(format!("{label}: в наборе нет детали «{}»", p.piece));
                    };
                    places.push((k, p.at, p.turn));
                }
                variants.push((v.weight, places));
            }
            rules.push(Compiled {
                on,
                pattern,
                turns: r.turns,
                all_turns: r.all_turns,
                keep_going: r.keep_going,
                variants,
                when: r.when.clone(),
                run: r.run,
                corner,
            });
        }
        Ok(Rules {
            cell: self.cell,
            labels,
            chars,
            pieces,
            rules,
        })
    }
}

impl Rules {
    /// Номер детали по имени.
    pub fn piece(&self, name: &str) -> Option<usize> {
        self.pieces.iter().position(|n| n == name)
    }

    /// Имена деталей по номерам.
    /// Номер метки по имени или по её букве (`"стена"` или `"#"`), для скриптов (Кб.8).
    pub fn label_index(&self, word: &str) -> Option<u16> {
        if let Some(i) = self.labels.iter().position(|l| l == word) {
            return Some(i as u16);
        }
        let mut it = word.chars();
        match (it.next(), it.next()) {
            (Some(c), None) => self.chars.get(&c).copied(),
            _ => None,
        }
    }

    /// Правило `rule` — по углам клетки (Кб.7в, `corner`): его детали встают в углы, а
    /// [`Placed::cell`] у них — номер угла (угол у меньших x и z клетки с тем же номером).
    pub fn corner_rule(&self, rule: usize) -> bool {
        self.rules.get(rule).is_some_and(|r| r.corner.is_some())
    }

    pub fn pieces(&self) -> &[String] {
        &self.pieces
    }

    /// Сколько правил.
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Сетка из строк этажей: буквы набора, поверх — свои буквы уровня.
    pub fn grid(&self, entry: &BlocksEntry) -> Result<Grid, String> {
        let mut chars = self.chars.clone();
        for (c, name) in &entry.legend {
            let mut it = c.chars();
            let (Some(ch), None) = (it.next(), it.next()) else {
                return Err(format!("legend: «{c}» — нужна одна буква"));
            };
            let Some(i) = self.labels.iter().position(|l| l == name) else {
                return Err(format!("legend: в наборе нет метки «{name}»"));
            };
            chars.insert(ch, i as u16);
        }
        let mut grid = Grid::default();
        for f in &entry.floors {
            for (z, row) in f.rows.iter().enumerate() {
                for (x, ch) in row.chars().enumerate() {
                    if ch == ' ' {
                        continue;
                    }
                    let Some(&l) = chars.get(&ch) else {
                        return Err(format!(
                            "этаж {}, строка {}: буква «{ch}» не значит ни одну метку",
                            f.level,
                            z + 1
                        ));
                    };
                    grid.set([x as i32, f.level, z as i32], Some(l));
                }
            }
        }
        Ok(grid)
    }

    /// Метка клетки для сверки: ниже нижнего этажа сетки — земля.
    fn label_at(grid: &Grid, low: i32, c: [i32; 3]) -> Option<u16> {
        grid.get(c)
            .or(if c[1] < low { Some(GROUND_ID) } else { None })
    }

    fn fits(t: &Token, l: Option<u16>) -> bool {
        match t {
            Token::Any => true,
            Token::Is(set) => match l {
                None => set.is_empty(),
                Some(l) => set.contains(&l),
            },
            Token::Not(set) => match l {
                None => !set.is_empty(),
                Some(l) => !set.contains(&l),
            },
        }
    }

    /// Раскладка: какие детали встают в клетки сетки. `pinned` — ручные исключения.
    pub fn layout(&self, grid: &Grid, seed: u64, pinned: &[Pin]) -> Result<Layout, String> {
        let mut out = Layout {
            hits: vec![0; self.rules.len()],
            ..Layout::default()
        };
        let low = grid.cells.keys().map(|c| c[1]).min().unwrap_or(0);
        let mut pins: HashMap<[i32; 3], &Pin> = HashMap::new();
        for p in pinned {
            pins.insert(p.cell, p);
        }
        let [cx, cy, cz] = self.cell;
        let keys = || grid.cells.keys();
        let edges = [
            keys().map(|c| c[0]).min().unwrap_or(0),
            keys().map(|c| c[0]).max().unwrap_or(0),
            keys().map(|c| c[2]).min().unwrap_or(0),
            keys().map(|c| c[2]).max().unwrap_or(0),
        ];
        for (cell, label) in grid.cells() {
            let base = [
                (cell[0] as f32 + 0.5) * cx,
                cell[1] as f32 * cy,
                (cell[2] as f32 + 0.5) * cz,
            ];
            if let Some(p) = pins.get(&cell) {
                if !p.piece.is_empty() {
                    let Some(k) = self.piece(&p.piece) else {
                        return Err(format!(
                            "pinned {:?}: в наборе нет детали «{}»",
                            cell, p.piece
                        ));
                    };
                    out.placed.push(Placed {
                        piece: k,
                        at: base,
                        turn: p.turn,
                        cell,
                        rule: None,
                        length: 1,
                    });
                }
                continue;
            }
            let mut matched = false;
            for (ri, r) in self.rules.iter().enumerate() {
                if r.corner.is_some() || !r.on.contains(&label) || !r.when.fits(cell, edges) {
                    continue;
                }
                let mirrors: &[bool] = if r.turns == Turns::Mirror {
                    &[false, true]
                } else {
                    &[false]
                };
                let quarters = if r.turns == Turns::One { 1 } else { 4 };
                // Подходит ли клетка `c` правилу в повороте (m, k).
                let fits_at = |c: [i32; 3], m: bool, k: u32| -> bool {
                    grid.get(c).is_some_and(|l| r.on.contains(&l))
                        && r.when.fits(c, edges)
                        && r.pattern.iter().all(|(d, t)| {
                            let [dx, dz] = turn_cells([if m { -d[0] } else { d[0] }, d[2]], k);
                            let q = [c[0] + dx, c[1] + d[1], c[2] + dz];
                            Self::fits(t, Self::label_at(grid, low, q))
                        })
                };
                let mut fits: Vec<(bool, u32)> = Vec::new();
                for &m in mirrors {
                    for k in 0..quarters {
                        if fits_at(cell, m, k) {
                            fits.push((m, k));
                        }
                    }
                }
                if fits.is_empty() {
                    continue;
                }
                // Что ставить: (поворот, длина ряда). Обычное правило — каждый
                // подошедший поворот (или первый), длина 1.
                let mut puts: Vec<(bool, u32, u32)> = Vec::new();
                if r.run {
                    // Ряд вдоль x образца: сколько подходящих клеток назад и вперёд.
                    let walk = |m: bool, k: u32, sign: i32| -> u32 {
                        let [dx, dz] = turn_cells([if m { -sign } else { sign }, 0], k);
                        let mut n = 0;
                        while n < MAX_RUN {
                            let i = n as i32 + 1;
                            if !fits_at([cell[0] + dx * i, cell[1], cell[2] + dz * i], m, k) {
                                break;
                            }
                            n += 1;
                        }
                        n
                    };
                    let runs: Vec<(bool, u32, u32, u32)> = fits
                        .iter()
                        .map(|&(m, k)| (m, k, walk(m, k, -1), walk(m, k, 1)))
                        .collect();
                    let chosen: Vec<(bool, u32, u32, u32)> = if r.all_turns {
                        runs
                    } else {
                        // Самый длинный ряд через клетку; при равных — первый поворот, у
                        // всех клеток ряда он один и тот же.
                        let best = runs.iter().map(|x| x.2 + x.3).max().unwrap_or(0);
                        runs.into_iter()
                            .filter(|x| x.2 + x.3 == best)
                            .take(1)
                            .collect()
                    };
                    for (m, k, back, fwd) in chosen {
                        if back == 0 {
                            puts.push((m, k, fwd + 1));
                        }
                    }
                } else if r.all_turns {
                    puts.extend(fits.iter().map(|&(m, k)| (m, k, 1)));
                } else {
                    puts.push((fits[0].0, fits[0].1, 1));
                }
                for (m, k, length) in puts {
                    out.hits[ri] += 1;
                    let v = pick(&r.variants, seed, cell, ri);
                    // Середина ряда: сдвиг вдоль x образца до поворота и зеркала.
                    let along = (length as f32 - 1.0) * 0.5 * cx;
                    for &(piece, at, turn) in &r.variants[v].1 {
                        let lx = at[0] + along;
                        let ax = if m { -lx } else { lx };
                        let [ox, oz] = turn_point([ax, at[2]], k);
                        out.placed.push(Placed {
                            piece,
                            at: [base[0] + ox, base[1] + at[1], base[2] + oz],
                            turn: (if m { -turn } else { turn }) + 90.0 * k as f32,
                            cell,
                            rule: Some(ri),
                            length,
                        });
                    }
                }
                matched = true;
                if !r.keep_going {
                    break;
                }
            }
            // Метку, которую ставят правила по углам, клеточным правилам дописывать не
            // нужно.
            let by_corners = self
                .rules
                .iter()
                .any(|r| r.corner.is_some() && r.on.contains(&label));
            if !matched && !by_corners {
                out.missing.push(cell);
            }
        }
        self.corner_layout(grid, seed, low, edges, &mut out);
        Ok(out)
    }

    /// Правила по углам (Кб.7в): каждый угол клеток, у которого рядом есть метка правила,
    /// сверяется с образцом 2 × 2 в поворотах; деталь встаёт в угол. В `Placed::cell` —
    /// номер угла: угол `(x, z)` — общий у клеток `x−1…x` и `z−1…z`.
    fn corner_layout(&self, grid: &Grid, seed: u64, low: i32, edges: [i32; 4], out: &mut Layout) {
        if !self.rules.iter().any(|r| r.corner.is_some()) {
            return;
        }
        let mut corners: Vec<[i32; 3]> = grid
            .cells
            .keys()
            .flat_map(|c| {
                [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[dx, dz]| [c[0] + dx, c[1], c[2] + dz])
            })
            .collect();
        corners.sort_unstable();
        corners.dedup();
        let [cx, cy, cz] = self.cell;
        for v in corners {
            let base = [v[0] as f32 * cx, v[1] as f32 * cy, v[2] as f32 * cz];
            for (ri, r) in self.rules.iter().enumerate() {
                let Some(pattern) = &r.corner else { continue };
                // Клетка вокруг угла: сдвиг d (−1 или 0) в повороте k и зеркале m.
                let around = |d: [i32; 2], m: bool, k: u32| -> [i32; 3] {
                    let x = if m {
                        -(d[0] as f32 + 0.5)
                    } else {
                        d[0] as f32 + 0.5
                    };
                    let [rx, rz] = turn_point([x, d[1] as f32 + 0.5], k);
                    [
                        v[0] + (rx - 0.5).round() as i32,
                        v[1],
                        v[2] + (rz - 0.5).round() as i32,
                    ]
                };
                let near_on = [[-1, -1], [0, -1], [-1, 0], [0, 0]].iter().any(|&d| {
                    grid.get(around(d, false, 0))
                        .is_some_and(|l| r.on.contains(&l))
                        && r.when.fits(around(d, false, 0), edges)
                });
                if !near_on {
                    continue;
                }
                let mirrors: &[bool] = if r.turns == Turns::Mirror {
                    &[false, true]
                } else {
                    &[false]
                };
                let quarters = if r.turns == Turns::One { 1 } else { 4 };
                let mut hit = false;
                'orient: for &m in mirrors {
                    for k in 0..quarters {
                        let ok = pattern.iter().all(|(d, t)| {
                            Self::fits(t, Self::label_at(grid, low, around(*d, m, k)))
                        });
                        if !ok {
                            continue;
                        }
                        hit = true;
                        out.hits[ri] += 1;
                        let pv = pick(&r.variants, seed, v, ri);
                        for &(piece, at, turn) in &r.variants[pv].1 {
                            let ax = if m { -at[0] } else { at[0] };
                            let [ox, oz] = turn_point([ax, at[2]], k);
                            out.placed.push(Placed {
                                piece,
                                at: [base[0] + ox, base[1] + at[1], base[2] + oz],
                                turn: (if m { -turn } else { turn }) + 90.0 * k as f32,
                                cell: v,
                                rule: Some(ri),
                                length: 1,
                            });
                        }
                        if !r.all_turns {
                            break 'orient;
                        }
                    }
                }
                if hit && !r.keep_going {
                    break;
                }
            }
        }
    }
}

/// Сдвиг клетки `(x, z)`, повёрнутый на `k` четвертей оборота: каждая четверть
/// переводит (x, z) в (z, −x) — так же поворачивает предмет `turn.1 = 90`.
pub fn turn_cells([mut x, mut z]: [i32; 2], k: u32) -> [i32; 2] {
    for _ in 0..k % 4 {
        (x, z) = (z, -x);
    }
    [x, z]
}

/// То же для точки в метрах.
pub fn turn_point([mut x, mut z]: [f32; 2], k: u32) -> [f32; 2] {
    for _ in 0..k % 4 {
        (x, z) = (z, -x);
    }
    [x, z]
}

/// Номер варианта по весам: случайно, но для клетки, правила и числа случайности всегда
/// один и тот же; правка соседней клетки его не меняет.
fn pick(variants: &[(f32, Vec<Put>)], seed: u64, cell: [i32; 3], rule: usize) -> usize {
    if variants.len() < 2 {
        return 0;
    }
    let total: f32 = variants.iter().map(|v| v.0).sum();
    if total <= 0.0 {
        return 0;
    }
    let mut h = seed ^ 0x9e37_79b9_7f4a_7c15;
    for v in [cell[0] as i64, cell[1] as i64, cell[2] as i64, rule as i64] {
        h = splitmix(h ^ v as u64);
    }
    let r = (h >> 40) as f32 / (1u64 << 24) as f32 * total;
    let mut acc = 0.0;
    for (i, v) in variants.iter().enumerate() {
        acc += v.0;
        if r < acc {
            return i;
        }
    }
    variants.len() - 1
}

/// SplitMix64: своя формула, чтобы варианты не менялись с обновлением библиотек.
fn splitmix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests;
