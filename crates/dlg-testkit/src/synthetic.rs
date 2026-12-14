//! Синтетический мир для замеров: N жителей в нескольких поселениях, у каждого
//! факты, мнения и знакомые. Пишется настоящими слоями RON поверх демо, так что
//! замер проходит через тот же сборщик и то же ядро, что и игра.

use std::fmt::Write as _;
use std::path::Path;

use dlg_types::rng::Pcg32;

const ROOTS: [&str; 12] = [
    "Рат", "Вел", "Мил", "Бор", "Яр", "Свят", "Добр", "Гор", "Луч", "Твер", "Рад", "Жд",
];
const ENDS: [&str; 10] = [
    "ибор",
    "омир",
    "ослав",
    "ан",
    "ен",
    "ор",
    "емир",
    "ивой",
    "огост",
    "ислав",
];
const PLACES: [&str; 12] = [
    "Берез",
    "Ольш",
    "Сосн",
    "Липн",
    "Дубр",
    "Рябин",
    "Кален",
    "Мохн",
    "Тополь",
    "Ивань",
    "Клён",
    "Вишн",
];

pub struct Synthetic {
    pub npcs: usize,
    pub settlements: usize,
}

fn name(i: usize) -> String {
    let r = ROOTS[i % ROOTS.len()];
    let e = ENDS[(i / ROOTS.len()) % ENDS.len()];
    let tier = i / (ROOTS.len() * ENDS.len());
    // Больше 120 имён — добавляем прозвище спереди (склоняется только имя).
    if tier == 0 {
        format!("{r}{e}")
    } else {
        format!(
            "{} {r}{e}",
            ["Старый", "Младший", "Рыжий", "Лысый", "Хромой"][tier % 5]
        )
    }
}

/// Записать полный каталог содержимого (демо + слой `bench`) и `fixture.ron`.
pub fn generate(out: &Path, s: &Synthetic) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(out);
    copy_dir(&crate::default_content(), out).map_err(|e| e.to_string())?;
    std::fs::write(
        out.join("layers.ron"),
        "[\"core\", \"fantasy\", \"demo\", \"bench\"]",
    )
    .map_err(|e| e.to_string())?;
    let dir = out.join("bench");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(
        dir.join("layer.ron"),
        "(name: \"bench\", version: 1, level: 2, requires: [\"core@1\", \"fantasy@1\", \"demo@1\"])",
    )
    .map_err(|e| e.to_string())?;
    let mut rng = Pcg32::new(12345, 7);
    let mut w = String::from("(\n    concepts: [\n");
    for k in 0..s.settlements {
        let _ = writeln!(
            w,
            "        (key: \"bench.s{k}\", kind: Place, name: \"{}овка\", index: \"ж 3*a\"),",
            PLACES[k % PLACES.len()]
        );
    }
    for i in 0..s.npcs {
        let n = name(i);
        let (head, last) = match n.rsplit_once(' ') {
            Some((a, b)) => (format!("{a} "), b.to_string()),
            None => (String::new(), n.clone()),
        };
        // Составные: склоняется последнее слово; «Старый» не склоняем — для замера неважно.
        let _ = writeln!(
            w,
            "        (key: \"bench.p{i}\", kind: Person, name: \"житель\", index: \"мо 2a\", names: [(text: \"{head}{last}\", index: \"мо 1a\")]),"
        );
    }
    w += "    ],\n    settlements: [\n";
    let things = ["fantasy.sword", "demo.cloth", "demo.herbs", "demo.amulet"];
    for k in 0..s.settlements {
        let _ = writeln!(w, "        (id: \"bench.s{k}\", rumor_delay: 240, facts: [");
        for i in (k..s.npcs).step_by(s.settlements) {
            let boss = rng.below(s.npcs as u32);
            let place = rng.below(s.settlements as u32);
            let thing = things[rng.below(things.len() as u32) as usize];
            let _ = writeln!(
                w,
                "            (\"bench.p{i}\", \"core.lives\", \"bench.s{k}\"),"
            );
            let _ = writeln!(
                w,
                "            (\"bench.p{i}\", \"core.serves\", \"bench.p{boss}\"),"
            );
            let _ = writeln!(
                w,
                "            (s: \"bench.p{i}\", r: \"core.located\", o: \"bench.s{place}\", ago: {}),",
                rng.below(20)
            );
            let _ = writeln!(
                w,
                "            (\"bench.p{i}\", \"core.sells\", \"{thing}\"),"
            );
        }
        w += "        ]),\n";
    }
    w += "    ],\n    personas: [\n";
    for i in 0..s.npcs {
        let a = rng.below(s.npcs as u32);
        let b = rng.below(s.npcs as u32);
        let _ = writeln!(
            w,
            "        (who: \"bench.p{i}\", settlement: \"bench.s{}\", opinions: [(\"bench.p{a}\", {}), (\"bench.p{b}\", {})]),",
            i % s.settlements,
            rng.below(100) as i32 - 50,
            rng.below(100) as i32 - 50
        );
    }
    w += "    ],\n)\n";
    std::fs::write(dir.join("world.ron"), w).map_err(|e| e.to_string())?;

    // Тестовый мир: демо-жители + синтетические, у каждого 5 знакомых в своём поселении.
    let demo = std::fs::read_to_string(crate::default_content().join("fixture.ron"))
        .map_err(|e| e.to_string())?;
    let mut chars = String::new();
    for i in 0..s.npcs {
        let k = i % s.settlements;
        let per = s.npcs.div_ceil(s.settlements) as u32;
        let acq: Vec<String> = (0..5)
            .map(|_| {
                let j = (rng.below(per) as usize * s.settlements + k).min(s.npcs - 1);
                format!("\"bench.p{j}\"")
            })
            .collect();
        let _ = writeln!(
            chars,
            "        (id: \"bench.p{i}\", settlement: \"bench.s{k}\", traits: (sociability: {}, intelligence: {}, honesty: {}), acquaintances: [{}]),",
            30 + rng.below(70),
            30 + rng.below(70),
            20 + rng.below(80),
            acq.join(", ")
        );
    }
    let fixture = demo.replacen(
        "    characters: [\n",
        &format!("    characters: [\n{chars}"),
        1,
    );
    std::fs::write(out.join("fixture.ron"), fixture).map_err(|e| e.to_string())?;
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let p = e?.path();
        let dst = to.join(p.file_name().unwrap_or_default());
        if p.is_dir() {
            copy_dir(&p, &dst)?;
        } else {
            std::fs::copy(&p, &dst)?;
        }
    }
    Ok(())
}
