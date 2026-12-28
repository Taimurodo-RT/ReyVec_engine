//! Эффекты прямо в мире 3D в тексте файла (Пд.11, после Эф.3): список `effects` сцены —
//! огонь, дым, портал из библиотеки эффектов без экрана интерфейса. Как и остальные правки
//! сцены (`space_edit`), меняется только нужное место текста.

use reyvec_space::effects::{EffectArg, EffectEntry, EffectFace};

use super::ron_edit::{
    EditError, fields, insert_item, items, num, remove_item, set_item_field, skip_ws, value_end,
};
use super::shape_edit::{quoted, triple};

/// Эффект новой записи: огонь с полки движка.
pub(crate) const NEW_FX: &str = "engine:/fx/ogon.slang";
/// Ширина и высота нового эффекта, м.
pub(crate) const NEW_SIZE: [f32; 2] = [1.0, 1.2];

fn read(t: &str) -> Option<EffectEntry> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(t)
        .ok()
}

/// Эффекты сцены по порядку (`None` — запись не читается).
pub(crate) fn effects(text: &str) -> Vec<Option<EffectEntry>> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let Some(f) = fields(s, root).and_then(|f| f.into_iter().find(|f| f.name == "effects")) else {
        return Vec::new();
    };
    let open = f.value.start;
    if s.get(open) != Some(&b'[') {
        return Vec::new();
    }
    items(s, open)
        .unwrap_or_default()
        .into_iter()
        .map(|it| read(&text[it..value_end(s, it)?]))
        .collect()
}

/// Новый огонь серединой в `at`. Ответ — текст и номер эффекта.
pub(crate) fn add_effect(text: &str, at: [f64; 3]) -> Result<(String, usize), EditError> {
    let n = effects(text).len();
    let item = format!(
        "(name: {}, fx: {}, at: {}, size: ({}, {}), fade: 0.2)",
        quoted(&format!("эффект {}", n + 1)),
        quoted(NEW_FX),
        triple(at),
        num(f64::from(NEW_SIZE[0])),
        num(f64::from(NEW_SIZE[1]))
    );
    Ok((insert_item(text, &[], "effects", usize::MAX, &item)?, n))
}

/// Поле `field` эффекта `i` (значение уже текстом RON).
pub(crate) fn set_effect(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    set_item_field(text, &[], "effects", i, field, value)
}

pub(crate) fn move_effect(text: &str, i: usize, at: [f64; 3]) -> Result<String, EditError> {
    set_effect(text, i, "at", &triple(at))
}

/// Ширина и высота (каждая не меньше 5 см).
pub(crate) fn resize_effect(text: &str, i: usize, size: [f64; 2]) -> Result<String, EditError> {
    let [w, h] = size.map(|v| v.max(0.05));
    set_effect(text, i, "size", &format!("({}, {})", num(w), num(h)))
}

/// Другой файл эффекта: свои настройки старого эффекта к новому не подходят — убираются.
pub(crate) fn set_fx(text: &str, i: usize, fx: &str) -> Result<String, EditError> {
    let t = set_effect(text, i, "fx", &quoted(fx))?;
    set_effect(&t, i, "args", "{}")
}

pub(crate) fn set_face(text: &str, i: usize, face: EffectFace) -> Result<String, EditError> {
    set_effect(text, i, "face", face_word(face))
}

pub(crate) fn face_word(face: EffectFace) -> &'static str {
    match face {
        EffectFace::Upright => "Upright",
        EffectFace::Camera => "Camera",
        EffectFace::Fixed => "Fixed",
    }
}

/// Повернуть эффект `i` с серединой `at` лицом к точке `eye` (поворот только вокруг
/// вертикали): лицо без поворота смотрит на +Z.
pub(crate) fn face_towards(
    text: &str,
    i: usize,
    at: [f32; 3],
    eye: [f64; 3],
) -> Result<String, EditError> {
    let dx = eye[0] - f64::from(at[0]);
    let dz = eye[2] - f64::from(at[2]);
    let yaw = if dx == 0.0 && dz == 0.0 {
        0.0
    } else {
        (dx.atan2(dz).to_degrees() * 10.0).round() / 10.0
    };
    set_effect(text, i, "turn", &triple([0.0, yaw, 0.0]))
}

/// Подпись, куда смотрит эффект.
pub(crate) fn face_label(face: EffectFace) -> &'static str {
    match face {
        EffectFace::Upright => "стоит, к камере",
        EffectFace::Camera => "всегда к камере",
        EffectFace::Fixed => "как поставлен",
    }
}

pub(crate) const FACES: [EffectFace; 3] =
    [EffectFace::Upright, EffectFace::Camera, EffectFace::Fixed];

/// Настройки текстом, как в живом фоне экрана (`height: 1.2`, `tint: #FF8000`,
/// `shape: "Круг"`): так их показывают те же ползунки, что в «Интерфейсе».
pub(crate) fn args_as_call(e: &EffectEntry) -> Vec<(String, String)> {
    e.args
        .iter()
        .map(|(k, v)| {
            let v = match v {
                EffectArg::Number(x) => num(f64::from(*x)),
                EffectArg::Text(t) if t.starts_with('#') => t.clone(),
                EffectArg::Text(t) => quoted(t),
            };
            (k.clone(), v)
        })
        .collect()
}

/// Обратно: настройки из ползунков в запись `args` файла сцены (`{"height": 1.2}`).
pub(crate) fn args_text(args: &[(String, String)]) -> String {
    let body: Vec<String> = args
        .iter()
        .map(|(k, v)| {
            let v = v.trim();
            let value = if v.parse::<f64>().is_ok() || v.starts_with('"') {
                v.to_owned()
            } else {
                quoted(v)
            };
            format!("{}: {value}", quoted(k))
        })
        .collect();
    format!("{{{}}}", body.join(", "))
}

pub(crate) fn set_args(
    text: &str,
    i: usize,
    args: &[(String, String)],
) -> Result<String, EditError> {
    set_effect(text, i, "args", &args_text(args))
}

pub(crate) fn remove_effect(text: &str, i: usize) -> Result<String, EditError> {
    remove_item(text, &[], "effects", i)
}

/// Подпись в списках: имя, иначе «Эффект 2».
pub(crate) fn effect_label(i: usize, e: Option<&EffectEntry>) -> String {
    match e {
        Some(e) if !e.name.is_empty() => e.name.clone(),
        Some(_) => format!("Эффект {}", i + 1),
        None => format!("Эффект {} (не читается)", i + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"м\", color: \"#808080\")],\n    objects: [],\n)\n";

    /// Пд.11: эффект ставится, двигается, меняет размер, файл, лицо и настройки; файл
    /// после правок читает движок, и в нём именно то, что выбрали мышью.
    #[test]
    fn world_effects_are_edited_in_place() {
        let (t, i) = add_effect(SCENE, [1.0, 0.6, 0.0]).unwrap();
        assert_eq!(i, 0);
        let (t, j) = add_effect(&t, [-2.0, 0.6, 0.0]).unwrap();
        assert_eq!(j, 1);
        let t = move_effect(&t, 1, [-3.0, 1.3, -1.5]).unwrap();
        let t = resize_effect(&t, 1, [2.2, 0.0]).unwrap();
        let t = set_fx(&t, 1, "engine:/fx/portal.slang").unwrap();
        let t = set_face(&t, 1, EffectFace::Fixed).unwrap();
        // Окно смотрит со стороны −Z: лицо (без поворота на +Z) поворачивается к нему.
        let t = face_towards(&t, 1, [-3.0, 1.3, -1.5], [-3.0, 1.6, -8.0]).unwrap();
        assert_eq!(effects(&t)[1].as_ref().unwrap().turn, [0.0, 180.0, 0.0]);
        let t = face_towards(&t, 1, [-3.0, 1.3, -1.5], [2.0, 1.6, -1.5]).unwrap();
        assert_eq!(effects(&t)[1].as_ref().unwrap().turn, [0.0, 90.0, 0.0]);
        let args = vec![
            ("radius".to_owned(), "0.34".to_owned()),
            ("tint".to_owned(), "#FF8000".to_owned()),
            ("shape".to_owned(), "\"Круг\"".to_owned()),
        ];
        let t = set_args(&t, 1, &args).unwrap();
        let e = effects(&t);
        assert_eq!(e.len(), 2);
        let p = e[1].clone().unwrap();
        assert_eq!(p.fx, "engine:/fx/portal.slang");
        assert_eq!(p.at, [-3.0, 1.3, -1.5]);
        assert_eq!(p.size, [2.2, 0.05]);
        assert_eq!(p.face, EffectFace::Fixed);
        assert_eq!(p.args.get("radius"), Some(&EffectArg::Number(0.34)));
        assert_eq!(p.args.get("tint"), Some(&EffectArg::Text("#FF8000".into())));
        assert_eq!(p.args.get("shape"), Some(&EffectArg::Text("Круг".into())));
        let mut back = args_as_call(&p);
        back.sort();
        let mut want = args.clone();
        want.sort();
        assert_eq!(back, want, "ползунки видят то же, что записали");
        // Файл целиком читает движок.
        let file: reyvec_space::space_file::SpaceFile = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(&t)
            .unwrap();
        assert_eq!(file.effects.len(), 2);
        let t = remove_effect(&t, 0).unwrap();
        assert_eq!(effects(&t).len(), 1);
        assert_eq!(effect_label(0, effects(&t)[0].as_ref()), "эффект 2");
    }
}
