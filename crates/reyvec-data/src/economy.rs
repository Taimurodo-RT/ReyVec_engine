//! Прогон экономики (Иг.5, `docs/roadmap/posle-fabriki.md`): рынок без графики на N
//! игровых дней по двум таблицам «Данных».
//!
//! Таблица [`GOODS`] (`tovary`): товар, начальная цена `cena`, запас на рынке `zapas`.
//! Таблица [`TRADERS`] (`uchastniki`): кто торгует — сколько их (`kolvo`), деньги на
//! каждого (`dengi`), доход со стороны в день (`dohod`, жалованье жителей), что делает
//! (`delaet`, `skolko` штук в день на каждого) и из чего (`iz`, `na_shtuku` на штуку),
//! что ест или тратит сам (`est`, `v_den` в день на каждого).
//!
//! День: доход; делатели покупают сырьё на рынке, делают, сколько хватило, и продают
//! рынку; едоки покупают, сколько хватает денег и запаса; потом цена каждого товара
//! сдвигается к спросу: хотели больше, чем было, — дороже, меньше — дешевле (не больше
//! чем на 5 % за день). Это правило, не настоящая экономика: оно отвечает на вопрос
//! «не уходит ли цена хлеба в ноль за сто дней», а не моделирует город.

use crate::{Data, Value};

/// Имя таблицы товаров.
pub const GOODS: &str = "tovary";
/// Имя таблицы участников рынка.
pub const TRADERS: &str = "uchastniki";

#[derive(Clone, Debug, PartialEq)]
pub struct Good {
    pub id: String,
    pub name: String,
    pub price: f64,
    pub stock: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trader {
    pub id: String,
    pub name: String,
    pub count: f64,
    pub money: f64,
    pub income: f64,
    pub makes: String,
    pub per_day: f64,
    pub from: String,
    pub per_unit: f64,
    pub eats: String,
    pub eats_per_day: f64,
}

/// Рынок: товары и участники из таблиц.
#[derive(Clone, Debug, PartialEq)]
pub struct Market {
    pub goods: Vec<Good>,
    pub traders: Vec<Trader>,
}

/// День одного товара.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GoodDay {
    pub price: f64,
    pub stock: f64,
    /// Сколько хотели купить и сколько не досталось.
    pub wanted: f64,
    pub short: f64,
}

/// Итог прогона: по дням для каждого товара и деньги каждого участника в конце.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub days: Vec<Vec<GoodDay>>,
    pub goods: Vec<Good>,
    pub traders: Vec<Trader>,
    /// Дни, когда у участника не хватило денег на то, что он ест или на сырьё.
    pub broke_days: Vec<u32>,
}

/// Рынок из таблиц `tovary` и `uchastniki`; нет таблицы товаров — `None`. Ошибки строк
/// (товар, которого нет) — словами в списке.
pub fn market(data: &Data) -> Option<(Market, Vec<String>)> {
    let goods_table = data.tables.get(GOODS)?;
    let num = |v: &std::collections::BTreeMap<String, Value>, k: &str, d: f64| {
        v.get(k)
            .and_then(Value::as_number)
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(d)
    };
    let text = |v: &std::collections::BTreeMap<String, Value>, k: &str| {
        v.get(k)
            .and_then(Value::as_text)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let goods: Vec<Good> = goods_table
        .rows
        .iter()
        .map(|row| {
            let v = goods_table.resolved(row);
            let name = text(&v, "name");
            Good {
                id: row.id.clone(),
                name: if name.is_empty() {
                    row.id.clone()
                } else {
                    name
                },
                price: num(&v, "cena", 1.0).max(0.01),
                stock: num(&v, "zapas", 0.0),
            }
        })
        .collect();
    let mut problems = Vec::new();
    let traders: Vec<Trader> = data
        .tables
        .get(TRADERS)
        .map(|t| {
            t.rows
                .iter()
                .map(|row| {
                    let v = t.resolved(row);
                    let name = text(&v, "name");
                    Trader {
                        id: row.id.clone(),
                        name: if name.is_empty() {
                            row.id.clone()
                        } else {
                            name
                        },
                        count: num(&v, "kolvo", 1.0),
                        money: num(&v, "dengi", 0.0),
                        income: num(&v, "dohod", 0.0),
                        makes: text(&v, "delaet"),
                        per_day: num(&v, "skolko", 0.0),
                        from: text(&v, "iz"),
                        per_unit: num(&v, "na_shtuku", 0.0),
                        eats: text(&v, "est"),
                        eats_per_day: num(&v, "v_den", 0.0),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    for t in &traders {
        for (col, g) in [("delaet", &t.makes), ("iz", &t.from), ("est", &t.eats)] {
            if !g.is_empty() && !goods.iter().any(|x| x.id == *g) {
                problems.push(format!(
                    "{}: {col} «{g}» — такого товара нет в таблице {GOODS}",
                    t.name
                ));
            }
        }
    }
    Some((Market { goods, traders }, problems))
}

/// Рынок из папки `data` проекта: ошибки чтения таблиц и сам рынок (если есть товары).
pub fn load(dir: &std::path::Path) -> (Vec<String>, Option<(Market, Vec<String>)>) {
    let (data, problems) = Data::load_dir(dir);
    // Находки самого рынка (`check`) отчёт и так скажет — без повторов.
    let own = check(&data);
    let problems = problems
        .iter()
        .filter(|p| !own.contains(p))
        .map(|p| format!("{} {}: {}", p.file, p.place, p.text))
        .collect();
    (problems, market(&data))
}

impl Market {
    fn good(&self, id: &str) -> Option<usize> {
        self.goods.iter().position(|g| g.id == id)
    }

    /// Прогон на `days` дней.
    pub fn run(&self, days: u32) -> Run {
        let mut goods = self.goods.clone();
        let mut traders = self.traders.clone();
        // Деньги — на всех участников строки сразу.
        let mut money: Vec<f64> = traders.iter().map(|t| t.money * t.count).collect();
        let mut broke = vec![0u32; traders.len()];
        let mut out = Vec::with_capacity(days as usize);
        for _ in 0..days {
            let mut poor = vec![false; traders.len()];
            let n = goods.len();
            let (mut wanted, mut offered, mut short) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
            for (i, t) in traders.iter().enumerate() {
                money[i] += t.income * t.count;
            }
            // Делатели: сырьё, работа, продажа.
            for (i, t) in traders.iter().enumerate() {
                let Some(out_g) = self.good(&t.makes) else {
                    continue;
                };
                let mut can = t.per_day * t.count;
                if let Some(src) = self.good(&t.from).filter(|_| t.per_unit > 0.0) {
                    let need = can * t.per_unit;
                    wanted[src] += need;
                    let price = goods[src].price;
                    let buy = need.min(goods[src].stock).min(money[i] / price);
                    if buy + 1e-9 < need {
                        short[src] += (need - goods[src].stock).max(0.0);
                        poor[i] |= money[i] / price < need;
                    }
                    goods[src].stock -= buy;
                    money[i] -= buy * price;
                    can = buy / t.per_unit;
                }
                goods[out_g].stock += can;
                offered[out_g] += can;
                money[i] += can * goods[out_g].price;
            }
            // Едоки.
            for (i, t) in traders.iter().enumerate() {
                let Some(g) = self.good(&t.eats) else {
                    continue;
                };
                let need = t.eats_per_day * t.count;
                wanted[g] += need;
                let price = goods[g].price;
                let buy = need.min(goods[g].stock).min(money[i] / price);
                if buy + 1e-9 < need {
                    short[g] += (need - goods[g].stock).max(0.0);
                    poor[i] |= money[i] / price < need;
                }
                goods[g].stock -= buy;
                money[i] -= buy * price;
            }
            for (b, p) in broke.iter_mut().zip(&poor) {
                *b += u32::from(*p);
            }
            // Цены к спросу: спрос против того, что было на рынке за день.
            let mut day = Vec::with_capacity(n);
            for (k, g) in goods.iter_mut().enumerate() {
                // Запас сверх начального тянет цену вниз, нехватка — вверх.
                let extra = g.stock - self.goods[k].stock;
                let pull =
                    (wanted[k] - offered[k] - 0.1 * extra) / offered[k].max(wanted[k]).max(1.0);
                g.price = (g.price * (1.0 + 0.1 * pull).clamp(0.95, 1.05)).max(0.01);
                day.push(GoodDay {
                    price: g.price,
                    stock: g.stock,
                    wanted: wanted[k],
                    short: short[k],
                });
            }
            out.push(day);
        }
        for (t, m) in traders.iter_mut().zip(&money) {
            t.money = if t.count > 0.0 { m / t.count } else { *m };
        }
        Run {
            days: out,
            goods,
            traders,
            broke_days: broke,
        }
    }
}

impl Run {
    /// Отчёт словами: строка на товар (цена в начале и в конце, разброс, запас, дни
    /// нехватки), строка на участника (деньги в конце, дни без денег) и предупреждения.
    pub fn report(&self, start: &Market) -> String {
        let days = self.days.len();
        let mut lines = vec![format!("Рынок за {days} дн.:")];
        let mut warn = Vec::new();
        for (k, g) in self.goods.iter().enumerate() {
            let first = start.goods[k].price;
            let prices: Vec<f64> = self.days.iter().map(|d| d[k].price).collect();
            let lo = prices.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = prices.iter().copied().fold(0.0, f64::max);
            let short_days = self.days.iter().filter(|d| d[k].short > 1e-6).count();
            lines.push(format!(
                "{}: цена {:.2} → {:.2} (от {:.2} до {:.2}), запас в конце {:.0}, дней нехватки {short_days}",
                g.name, first, g.price, lo, hi, g.stock
            ));
            if g.price < first * 0.1 && short_days * 5 <= days {
                warn.push(format!(
                    "«{}» почти ничего не стоит: делают больше, чем покупают. Уменьши «сколько в день» у тех, кто делает, или добавь едоков.",
                    g.name
                ));
            } else if g.price > first * 5.0 {
                warn.push(format!(
                    "«{}» подорожал в {:.0} раз: делают меньше, чем нужно.",
                    g.name,
                    g.price / first
                ));
            }
            if days > 0 && short_days * 5 > days {
                warn.push(format!(
                    "«{}» не хватает {short_days} дней из {days}.",
                    g.name
                ));
            }
            if days > 0 && g.stock > 50.0 * self.days[0][k].stock.max(1.0) {
                warn.push(format!(
                    "«{}» копится на складе: {:.0} штук.",
                    g.name, g.stock
                ));
            }
        }
        for (i, t) in self.traders.iter().enumerate() {
            lines.push(format!(
                "{} ({:.0}): денег у каждого в конце {:.1}, дней без денег {}",
                t.name, t.count, t.money, self.broke_days[i]
            ));
            if days > 0 && self.broke_days[i] as usize * 5 > days {
                warn.push(format!(
                    "{}: денег не хватает {} дней из {days} — разоряются.",
                    t.name, self.broke_days[i]
                ));
            }
        }
        if warn.is_empty() {
            lines.push(CALM.into());
        } else {
            lines.extend(warn);
        }
        lines.join("\n")
    }

    /// График цен в тексте: строка на товар, `width` столбиков (дни по порядку, если
    /// дней больше — средняя цена куска), высота столбика — цена от наименьшей до
    /// наибольшей у этого товара.
    pub fn chart(&self, start: &Market, width: usize) -> String {
        const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        let days = self.days.len();
        if days == 0 || width == 0 {
            return String::new();
        }
        let cols = width.min(days);
        let pad = start
            .goods
            .iter()
            .map(|g| g.name.chars().count())
            .max()
            .unwrap_or(0);
        let mut lines = vec![format!("Цены по дням (слева день 1, справа день {days}):")];
        for (k, g) in start.goods.iter().enumerate() {
            let points: Vec<f64> = (0..cols)
                .map(|c| {
                    let (a, b) = (
                        c * days / cols,
                        ((c + 1) * days / cols).max(c * days / cols + 1),
                    );
                    let part = &self.days[a..b.min(days)];
                    part.iter().map(|d| d[k].price).sum::<f64>() / part.len() as f64
                })
                .collect();
            let lo = points.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = points.iter().copied().fold(0.0, f64::max);
            let flat = hi - lo <= 1e-6 * hi.max(1.0);
            let bars: String = points
                .iter()
                .map(|p| {
                    if flat {
                        BARS[3]
                    } else {
                        BARS[(((p - lo) / (hi - lo)) * 7.0).round().clamp(0.0, 7.0) as usize]
                    }
                })
                .collect();
            let name = format!("{:<pad$}", g.name);
            lines.push(if flat {
                format!("{name} {bars} ровно {lo:.2}")
            } else {
                format!("{name} {bars} {lo:.2}…{hi:.2}")
            });
        }
        lines.join("\n")
    }

    /// График цен картинкой SVG: линия на товар, цена к начальной (1 = как в начале).
    pub fn svg(&self, start: &Market) -> String {
        const COLORS: [&str; 6] = [
            "#d9483b", "#3b82d9", "#2fa36b", "#c89b2a", "#8a4fd0", "#4a4a4a",
        ];
        let (w, h, left, top) = (800.0, 360.0, 50.0, 20.0);
        let days = self.days.len().max(2);
        let rel: Vec<Vec<f64>> = start
            .goods
            .iter()
            .enumerate()
            .map(|(k, g)| {
                self.days
                    .iter()
                    .map(|d| d[k].price / g.price.max(1e-9))
                    .collect()
            })
            .collect();
        let hi = rel.iter().flatten().copied().fold(1.0, f64::max).min(20.0) * 1.05;
        let x = |i: usize| left + (w - left - 20.0) * i as f64 / (days - 1) as f64;
        let y = |v: f64| top + (h - top - 40.0) * (1.0 - v.min(hi) / hi);
        let mut out = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" font-family="sans-serif" font-size="12"><rect width="100%" height="100%" fill="#ffffff"/>"##
        );
        out += &format!(
            r##"<line x1="{left}" y1="{y1:.1}" x2="{x2:.1}" y2="{y1:.1}" stroke="#bbbbbb" stroke-dasharray="4 4"/><text x="{left}" y="{yt:.1}" fill="#888888">как было в начале</text>"##,
            y1 = y(1.0),
            yt = y(1.0) - 4.0,
            x2 = w - 20.0
        );
        out += &format!(
            r##"<text x="{left}" y="{yb:.1}">день 1</text><text x="{xr:.1}" y="{yb:.1}" text-anchor="end">день {n}</text>"##,
            yb = h - 20.0,
            xr = w - 20.0,
            n = self.days.len()
        );
        for (k, line) in rel.iter().enumerate() {
            let color = COLORS[k % COLORS.len()];
            let pts: Vec<String> = line
                .iter()
                .enumerate()
                .map(|(i, v)| format!("{:.1},{:.1}", x(i), y(*v)))
                .collect();
            out += &format!(
                r##"<polyline fill="none" stroke="{color}" stroke-width="2" points="{}"/>"##,
                pts.join(" ")
            );
            let name = start.goods[k]
                .name
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            out += &format!(
                r##"<text x="{:.1}" y="{:.1}" fill="{color}">{name}</text>"##,
                left + 10.0 + 110.0 * k as f64,
                h - 4.0
            );
        }
        out + "</svg>"
    }

    /// Только предупреждения отчёта (без строк товаров и участников).
    pub fn warnings(&self, start: &Market) -> Vec<String> {
        let text = self.report(start);
        let skip = 1 + self.goods.len() + self.traders.len();
        text.lines()
            .skip(skip)
            .filter(|l| *l != CALM)
            .map(str::to_owned)
            .collect()
    }
}

/// Последняя строка отчёта, когда всё спокойно.
const CALM: &str = "Цены держатся, нехватки нет.";

/// Сколько игровых дней считает «Проверить проект».
pub const CHECK_DAYS: u32 = 100;

/// Проверка рынка для «Проверить проект»: товар, которого нет, — ошибка; предупреждения
/// прогона на [`CHECK_DAYS`] дней — предупреждения.
pub fn check(data: &Data) -> Vec<crate::Problem> {
    let Some((m, problems)) = market(data) else {
        return Vec::new();
    };
    let file = data.file(TRADERS);
    let mut out: Vec<crate::Problem> = problems
        .into_iter()
        .map(|p| crate::Problem::error(&file, "", p))
        .collect();
    if m.traders.is_empty() {
        return out;
    }
    for w in m.run(CHECK_DAYS).warnings(&m) {
        out.push(crate::Problem::warning(
            &file,
            "",
            format!("прогон экономики на {CHECK_DAYS} дней: {w}"),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(goods: &str, traders: &str) -> Data {
        let g = format!(
            r#"(format: "reyvec-table", version: 1, title: "Товары",
            columns: [(id: "name", title: "Название", kind: Text), (id: "cena", title: "Цена", kind: Float(min: 0)), (id: "zapas", title: "Запас", kind: Float(min: 0))],
            rows: [{goods}])"#
        );
        let t = format!(
            r#"(format: "reyvec-table", version: 1, title: "Участники",
            columns: [(id: "name", title: "Название", kind: Text), (id: "kolvo", title: "Сколько", kind: Float(min: 0)),
                (id: "dengi", title: "Деньги", kind: Float(min: 0)), (id: "dohod", title: "Доход", kind: Float(min: 0)),
                (id: "delaet", title: "Делает", kind: Text), (id: "skolko", title: "В день", kind: Float(min: 0)),
                (id: "iz", title: "Из", kind: Text), (id: "na_shtuku", title: "На штуку", kind: Float(min: 0)),
                (id: "est", title: "Ест", kind: Text), (id: "v_den", title: "Ест в день", kind: Float(min: 0))],
            rows: [{traders}])"#
        );
        let (d, p) = Data::from_texts(&[("tovary.rtable", &g), ("uchastniki.rtable", &t)]);
        // Свои находки рынка (проверка `check`) тут ждём, чужих — нет.
        let other: Vec<_> = p
            .iter()
            .filter(|p| !p.text.contains("прогон экономики") && !p.text.contains("такого товара"))
            .collect();
        assert!(other.is_empty(), "{other:?}");
        d
    }

    /// Пекари пекут втрое больше, чем едят жители: цена хлеба падает почти в ноль, и
    /// отчёт об этом говорит. Пекут столько, сколько едят, — цена держится.
    #[test]
    fn too_much_bread_drives_the_price_to_zero() {
        let goods = r#"(id: "hleb", values: {"name": "Хлеб", "cena": 3.0, "zapas": 10.0})"#;
        let over = data(
            goods,
            r#"(id: "pekar", values: {"name": "Пекарь", "kolvo": 1.0, "delaet": "hleb", "skolko": 30.0}),
               (id: "zhiteli", values: {"name": "Жители", "kolvo": 10.0, "dengi": 10.0, "dohod": 4.0, "est": "hleb", "v_den": 1.0})"#,
        );
        let (m, problems) = market(&over).unwrap();
        assert!(problems.is_empty());
        let run = m.run(100);
        assert!(run.goods[0].price < 0.3, "{:?}", run.goods[0]);
        let text = run.report(&m);
        assert!(text.contains("«Хлеб» почти ничего не стоит"), "{text}");
        let run = m.run(100);
        let chart = run.chart(&m, 40);
        let bread = chart.lines().find(|l| l.starts_with("Хлеб")).unwrap();
        assert!(bread.contains('█') && bread.contains('▁'), "{chart}");

        let even = data(
            goods,
            r#"(id: "pekar", values: {"name": "Пекарь", "kolvo": 1.0, "delaet": "hleb", "skolko": 10.0}),
               (id: "zhiteli", values: {"name": "Жители", "kolvo": 10.0, "dengi": 10.0, "dohod": 4.0, "est": "hleb", "v_den": 1.0})"#,
        );
        let (m, _) = market(&even).unwrap();
        let run = m.run(100);
        let p = run.goods[0].price;
        assert!(
            (1.0..9.0).contains(&p),
            "цена держится около начальной: {p}"
        );
    }

    /// Мельник без зерна стоит: муки нет, хлеба нет, отчёт говорит о нехватке. Товар,
    /// которого нет в таблице, — ошибка словами.
    #[test]
    fn a_broken_chain_shows_shortages_and_unknown_goods_are_named() {
        let goods = r#"(id: "zerno", values: {"name": "Зерно", "cena": 1.0}),
                       (id: "muka", values: {"name": "Мука", "cena": 2.0})"#;
        let d = data(
            goods,
            r#"(id: "melnik", values: {"name": "Мельник", "kolvo": 1.0, "dengi": 50.0, "delaet": "muka", "skolko": 5.0, "iz": "zerno", "na_shtuku": 2.0}),
               (id: "pekar", values: {"name": "Пекарь", "kolvo": 1.0, "est": "drova", "v_den": 1.0})"#,
        );
        let (m, problems) = market(&d).unwrap();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("«drova»"), "{problems:?}");
        let run = m.run(30);
        assert_eq!(run.goods[1].stock, 0.0, "муки нет");
        let text = run.report(&m);
        assert!(text.contains("«Зерно» не хватает 30 дней из 30"), "{text}");
        // «Проверить проект» видит то же: ошибка товара и предупреждения прогона.
        let found = check(&d);
        assert!(
            found
                .iter()
                .any(|p| !p.warning && p.text.contains("«drova»")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|p| p.warning
                && p.text.contains("прогон экономики")
                && p.text.contains("не хватает")),
            "{found:?}"
        );
    }
}

#[cfg(test)]
mod demo {
    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../games/demo/data");

    fn demo(change: Option<(&str, &str)>) -> super::Market {
        let read = |f: &str| std::fs::read_to_string(format!("{DIR}/{f}")).unwrap();
        let mut traders = read("uchastniki.rtable");
        if let Some((a, b)) = change {
            assert!(traders.contains(a));
            traders = traders.replace(a, b);
        }
        let goods = read("tovary.rtable");
        let (data, problems) = crate::Data::from_texts(&[
            ("tovary.rtable", goods.as_str()),
            ("uchastniki.rtable", traders.as_str()),
        ]);
        assert!(problems.iter().all(|p| p.warning), "{problems:?}");
        let (m, problems) = super::market(&data).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        m
    }

    /// Рынок демо держится сто дней. Жителей вместо 25 стало 10 — хлеба пекут больше,
    /// чем едят, он дешевеет почти в ноль, и отчёт об этом говорит. Пекарь печёт вдвое
    /// больше — муки не хватает (проверки на ПК в `docs/proverki-na-pk.md`).
    #[test]
    fn the_demo_market_holds_and_too_much_bread_is_reported() {
        let m = demo(None);
        let text = m.run(100).report(&m);
        assert!(text.ends_with("Цены держатся, нехватки нет."), "{text}");
        assert!(m.run(100).warnings(&m).is_empty());
        let run = m.run(100);
        let chart = run.chart(&m, 40);
        assert!(
            chart.contains("Хлеб") && chart.contains("ровно 3.00"),
            "{chart}"
        );
        assert!(run.svg(&m).contains("<polyline"));
        let m = demo(Some((r#""kolvo": 25.0"#, r#""kolvo": 10.0"#)));
        let text = m.run(100).report(&m);
        assert!(text.contains("«Хлеб» почти ничего не стоит"), "{text}");
        let m = demo(Some((
            r#""skolko": 30.0, "iz": "muka""#,
            r#""skolko": 60.0, "iz": "muka""#,
        )));
        let text = m.run(100).report(&m);
        assert!(text.contains("«Мука» не хватает"), "{text}");
    }
}
