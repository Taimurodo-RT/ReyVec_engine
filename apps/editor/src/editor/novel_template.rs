//! Заготовка проекта «Визуальная новелла» (Нв.2, Нв.6): без героя и уровня. «Новая
//! игра» начинает главу (строка `novel` в `project.ron`), а когда глава кончилась,
//! снова открывается главное меню. Кадр (фон и персонажи) задают карточки
//! «Сцена» в «Сюжете», рисует его стандартный экран разговора движка.
//!
//! Картинки заготовки рисуются здесь же: фон — опушка леса, персонажи — силуэты своего
//! цвета. Автор заменяет их своими файлами с теми же именами.

use std::path::Path;

/// Первая сцена: пустой тёмный лист. Главу начинает сама игра (Нв.6: `novel` в
/// `project.ron`), когда игрок нажал «Новая игра»; кончилась — снова главное меню.
pub(crate) const SCENE: &str = r##"(
    // Сцена новеллы. Героя и уровня нет: главу из «Сюжета» начинает «Новая игра»
    // (строка novel в project.ron). Кадр рисуют карточки «Сцена» в диалоге; фоном
    // может быть и другая сцена (.rscene) — тогда за кадром идёт живой мир.
    format: "reyvec-scene",
    version: 1,
    ambient: "#101014",
    nodes: [],
)
"##;

/// Первая глава новеллы: её начинает «Новая игра».
pub(crate) const FIRST_DIALOG: &str = "glava1";

/// Переменные сюжета.
const VARS: &str = r#"// Переменные новеллы: что история помнит о выборах игрока.
(
    format: "reyvec-story-vars",
    version: 1,
    vars: {
        "tropa": "",
    },
)
"#;

/// Персонажи: id, имя, цвет, о ком.
const CHARACTERS: [(&str, &str, &str, &str); 2] = [
    (
        "lesnik",
        "Лесник",
        "#7FA86A",
        "Старый лесник. Знает обе тропы из леса.",
    ),
    (
        "geroinya",
        "Ася",
        "#6A9AD0",
        "Заблудилась в лесу, ищет дорогу в деревню.",
    ),
];

/// Первая глава: два кадра, выбор и две концовки.
const DIALOG: &str = r#"// Первая глава новеллы. Карточки «Сцена» задают кадр: фон и кто где стоит.
// Портреты — story/characters/<кто>/<настроение>.png, фон — assets/pictures.
(
    format: "reyvec-dialog",
    version: 1,
    id: "glava1",
    title: "Глава 1. Опушка",
    with: ["lesnik", "geroinya"],
    about: "Ася встречает лесника и выбирает тропу",
    nodes: [
        Scene(id: "kadr1", at: (0, 0), shot: (background: "assets/pictures/opushka.png", left: (who: "lesnik")), next: "tishe"),
        Line(id: "tishe", at: (390, 0), who: "lesnik", text: "Тише. Слышишь, как лес дышит?", next: "kadr2"),
        Scene(id: "kadr2", at: (780, 0), shot: (background: "assets/pictures/opushka.png", left: (who: "lesnik"), right: (who: "geroinya")), next: "zabludilas"),
        Line(id: "zabludilas", at: (1170, 0), who: "geroinya", text: "Я заблудилась. Где тропа к деревне?", next: "dve"),
        Line(id: "dve", at: (1560, 0), who: "lesnik", text: "Троп две. Одна вдоль ручья, другая через старый бор.", choices: [
            (text: "Пойду у ручья.", next: "ruchey"),
            (text: "Через бор.", next: "bor"),
        ]),
        Set(id: "ruchey", at: (1950, -150), changes: [(var: "tropa", to: "ruchey")], next: "voda"),
        Line(id: "voda", at: (2340, -150), who: "lesnik", text: "Вода выведет к мельнице. Ступай, не сворачивай.", next: "konec_ruchey"),
        End(id: "konec_ruchey", at: (2730, -150), ending: "Ручей"),
        Set(id: "bor", at: (1950, 150), changes: [(var: "tropa", to: "bor")], next: "fonar"),
        Line(id: "fonar", at: (2340, 150), who: "lesnik", text: "В бору темно, но ты смелая. Держи фонарь.", next: "konec_bor"),
        End(id: "konec_bor", at: (2730, 150), ending: "Бор"),
    ],
)
"#;

/// Пишет сюжет и картинки новеллы в новый проект `dir` (папки `story` и `assets`
/// уже есть).
pub(crate) fn write(dir: &Path) -> std::io::Result<()> {
    let write = |rel: &str, text: &str| {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::editor::disk::write(path, text)
    };
    write("story/vars.rvars", VARS)?;
    write("story/dialogs/glava1.rdlg", DIALOG)?;
    for (id, name, color, about) in CHARACTERS {
        write(
            &format!("story/characters/{id}.rchar"),
            &format!(
                "(\n    format: \"reyvec-character\",\n    version: 1,\n    id: \"{id}\",\n    name: \"{name}\",\n    color: \"{color}\",\n    about: \"{about}\",\n)\n"
            ),
        )?;
        let faces = dir.join("story/characters").join(id);
        std::fs::create_dir_all(&faces)?;
        // Живой портрет (Нв.7): рядом картинки «глаза закрыты» и «рот открыт».
        for (file, face) in [
            ("obychno.png", Face::Usual),
            ("obychno.glaza.png", Face::Blink),
            ("obychno.rot.png", Face::Talk),
        ] {
            crate::editor::disk::write(faces.join(file), png(&figure(rgb(color), face)))?;
        }
    }
    crate::editor::disk::write(dir.join("assets/pictures/opushka.png"), png(&forest()))?;
    Ok(())
}

/// Картинка RGBA.
struct Picture {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

impl Picture {
    fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            px: vec![0; (w * h * 4) as usize],
        }
    }

    fn put(&mut self, x: u32, y: u32, c: [u8; 4]) {
        let i = ((y * self.w + x) * 4) as usize;
        self.px[i..i + 4].copy_from_slice(&c);
    }

    /// Закрасить всё, что внутри `inside(x, y)`.
    fn fill(&mut self, c: [u8; 4], inside: impl Fn(f32, f32) -> bool) {
        for y in 0..self.h {
            for x in 0..self.w {
                if inside(x as f32 + 0.5, y as f32 + 0.5) {
                    self.put(x, y, c);
                }
            }
        }
    }
}

/// Цвет `#RRGGBB` в три числа; не тот текст — серый.
fn rgb(hex: &str) -> [u8; 3] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x808080);
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

/// Опушка: небо, ряды ёлок и трава, 960×540.
fn forest() -> Picture {
    let mut p = Picture::new(960, 540);
    for y in 0..p.h {
        let t = y as f32 / p.h as f32;
        let sky = [
            (40.0 + 50.0 * t) as u8,
            (60.0 + 70.0 * t) as u8,
            (80.0 + 40.0 * t) as u8,
            255,
        ];
        for x in 0..p.w {
            p.put(x, y, sky);
        }
    }
    // Два ряда ёлок: дальний светлее и меньше.
    for (row, base, height, color) in [
        (0, 400.0, 220.0, [46, 84, 64, 255]),
        (1, 470.0, 300.0, [28, 60, 42, 255]),
    ] {
        let step = if row == 0 { 70.0 } else { 110.0 };
        let shift = if row == 0 { 20.0 } else { 0.0 };
        p.fill(color, |x, y| {
            let k = ((x + shift) / step).fract() - 0.5;
            let top = base - height * (1.0 - 2.0 * k.abs());
            y >= top && y <= base + 10.0
        });
    }
    p.fill([52, 88, 46, 255], |_, y| y > 470.0);
    p
}

/// Силуэт персонажа в рост цвета `c` на прозрачном, 300×600.
/// Какой портрет рисовать: обычный, с закрытыми глазами или с открытым ртом.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Usual,
    Blink,
    Talk,
}

fn figure(c: [u8; 3], face: Face) -> Picture {
    let mut p = Picture::new(300, 600);
    let body = [c[0], c[1], c[2], 255];
    let dark = [c[0] / 2, c[1] / 2, c[2] / 2, 255];
    let skin = [224, 186, 150, 255];
    p.fill(body, |x, y| {
        // Тело — трапеция от плеч к низу.
        let t = (y - 230.0) / 370.0;
        (0.0..=1.0).contains(&t) && (x - 150.0).abs() < 70.0 + 40.0 * t
    });
    p.fill(dark, |x, y| y > 560.0 && (x - 150.0).abs() < 110.0);
    p.fill(skin, |x, y| {
        (x - 150.0).powi(2) + (y - 150.0).powi(2) < 72.0 * 72.0
    });
    if face == Face::Blink {
        // Закрытые глаза — две черты.
        p.fill(dark, |x, y| {
            (y - 152.0).abs() < 2.5 && ((x - 128.0).abs() < 9.0 || (x - 172.0).abs() < 9.0)
        });
    } else {
        p.fill(dark, |x, y| {
            (x - 128.0).powi(2) + (y - 150.0).powi(2) < 49.0
                || (x - 172.0).powi(2) + (y - 150.0).powi(2) < 49.0
        });
    }
    if face == Face::Talk {
        // Открытый рот — тёмный овал под глазами.
        p.fill(dark, |x, y| {
            ((x - 150.0) / 14.0).powi(2) + ((y - 188.0) / 9.0).powi(2) < 1.0
        });
    }
    p
}

/// PNG из картинки.
fn png(p: &Picture) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, p.w, p.h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().expect("заголовок PNG в память");
        w.write_image_data(&p.px).expect("PNG в память");
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_novel_story_reads_without_problems() {
        let mut files = vec![
            ("vars.rvars".to_owned(), VARS.to_owned()),
            ("dialogs/glava1.rdlg".to_owned(), DIALOG.to_owned()),
        ];
        for (id, name, color, about) in CHARACTERS {
            files.push((
                format!("characters/{id}.rchar"),
                format!(
                    "(format: \"reyvec-character\", version: 1, id: \"{id}\", name: \"{name}\", color: \"{color}\", about: \"{about}\")"
                ),
            ));
        }
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (story, problems) = reyvec_story::Story::from_texts(&refs);
        assert!(problems.is_empty(), "{problems:?}");
        assert!(story.dialogs.contains_key("glava1"));
    }

    #[test]
    fn pictures_are_png_of_their_size() {
        let forest = png(&forest());
        let face = png(&figure(rgb("#7FA86A"), Face::Usual));
        let size = |b: &[u8]| {
            let d = png::Decoder::new(std::io::Cursor::new(b.to_vec()));
            let r = d.read_info().unwrap();
            (r.info().width, r.info().height)
        };
        assert_eq!(size(&forest), (960, 540));
        assert_eq!(size(&face), (300, 600));
        // У силуэта прозрачный угол и непрозрачная середина.
        let f = figure([0, 0, 0], Face::Usual);
        assert_eq!(f.px[3], 0);
        let mid = ((300 * 400 + 150) * 4 + 3) as usize;
        assert_eq!(f.px[mid], 255);
    }
}
