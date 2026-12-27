//! Слова логики уровня (шаг С.0, `docs/world-merge.md`): сигналы предметов и действия
//! проводов. Одни и те же в плоском уровне и в объёме; что из них умеет каждый, проверяет
//! чтение его файла.

use serde::Deserialize;

/// Сигнал предмета (9.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub enum Signal {
    /// Кнопку нажали.
    Pressed,
    /// Кнопку отпустили.
    Released,
    /// Герой начал касаться предмета (прямоугольник `touch` или фигур).
    Touched,
    /// Герой вошёл в зону предмета.
    Entered,
    /// Герой вышел из зоны.
    Left,
    /// Враг разбит.
    Broken,
    /// Сработал таймер.
    Timer,
    /// Платформа по пути доехала до точки (9.11).
    Arrived,
    /// Герой коснулся контрольной точки, и она стала текущей (9.11).
    Reached,
    /// Счётчик набрал сколько нужно (9.11).
    Unlocked,
    /// Счётчик снова меньше нужного (9.11).
    Locked,
    /// Дверь открылась до конца (9.14).
    Opened,
    /// Дверь закрылась до конца (9.14).
    Closed,
    /// Герой поднял предмет или взялся его тянуть (9.14).
    Taken,
    /// Датчик залило водой (10.12).
    Flooded,
    /// Вода с датчика ушла (10.12).
    Drained,
    /// Герой сделал действие «Места» (Жн.5): подошёл и нажал «взять».
    Used,
    /// На датчик света упало достаточно света (Жн.18).
    Lit,
    /// Датчик света в тени (Жн.18).
    Dark,
    /// Предмет с материалом загорелся (Тв.2).
    Ignited,
    /// Предмет с материалом сгорел и пропал (Тв.2).
    Burnt,
    /// Предмет с материалом растаял и пропал (Тв.2).
    Melted,
    /// Предмет с материалом замёрз (Тв.2).
    Frozen,
    /// Предмет с материалом намок (Тв.2).
    Soaked,
    /// По предмету с материалом пошёл ток (Тв.3).
    Powered,
    /// Ток по предмету с материалом пропал (Тв.3).
    Unpowered,
}

impl Signal {
    pub const ALL: [Signal; 26] = [
        Self::Pressed,
        Self::Released,
        Self::Touched,
        Self::Entered,
        Self::Left,
        Self::Broken,
        Self::Timer,
        Self::Arrived,
        Self::Reached,
        Self::Unlocked,
        Self::Locked,
        Self::Opened,
        Self::Closed,
        Self::Taken,
        Self::Flooded,
        Self::Drained,
        Self::Used,
        Self::Lit,
        Self::Dark,
        Self::Ignited,
        Self::Burnt,
        Self::Melted,
        Self::Frozen,
        Self::Soaked,
        Self::Powered,
        Self::Unpowered,
    ];

    /// Имя, как в файле сцены и в сюжете (`Pressed`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Pressed => "Pressed",
            Self::Released => "Released",
            Self::Touched => "Touched",
            Self::Entered => "Entered",
            Self::Left => "Left",
            Self::Broken => "Broken",
            Self::Timer => "Timer",
            Self::Arrived => "Arrived",
            Self::Reached => "Reached",
            Self::Unlocked => "Unlocked",
            Self::Locked => "Locked",
            Self::Opened => "Opened",
            Self::Closed => "Closed",
            Self::Taken => "Taken",
            Self::Flooded => "Flooded",
            Self::Drained => "Drained",
            Self::Used => "Used",
            Self::Lit => "Lit",
            Self::Dark => "Dark",
            Self::Ignited => "Ignited",
            Self::Burnt => "Burnt",
            Self::Melted => "Melted",
            Self::Frozen => "Frozen",
            Self::Soaked => "Soaked",
            Self::Powered => "Powered",
            Self::Unpowered => "Unpowered",
        }
    }

    pub fn parse(name: &str) -> Option<Signal> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// Что провод делает с предметом (9.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum WireAction {
    /// Открыть дверь.
    Open,
    /// Закрыть дверь.
    Close,
    /// Открыть закрытую, закрыть открытую.
    Toggle,
    /// Показать предмет (и его твёрдое).
    Show,
    /// Спрятать предмет: не виден и не твёрдый.
    Hide,
    /// Сказать скрипту предмета (9.10): его `on_signal(me, сигнал, от кого)`.
    Signal,
    /// Платформа по пути поехала (9.11).
    Start,
    /// Платформа по пути встала, где была (9.11).
    Stop,
    /// Счётчику плюс один (9.11).
    Count,
    /// Счётчику минус один (9.11).
    Uncount,
    /// Счётчик снова с начального числа (9.11).
    Reset,
    /// Начать разговор предмета (Л.4): его диалог из `talk`.
    Talk,
    /// Герой входит (С.7г): появляется у предмета-цели. Цель на другом листе уровня
    /// (`to: "лист/вход"`) — игра переходит на тот лист.
    Enter,
    /// Перейти на другой уровень (Пр.2): цель — предмет с выходом (`exit`), игра
    /// открывает его уровень, как если бы герой вошёл в выход.
    Travel,
    /// Сыграть звук предмета (Зв.4): файл из его поля `sound`, из его места.
    Play,
}

impl WireAction {
    /// Действие только для двери.
    pub fn needs_door(self) -> bool {
        matches!(self, Self::Open | Self::Close | Self::Toggle)
    }

    /// Чего это действие требует у цели: имя поля в файле, если что-то нужно.
    pub fn needs(self) -> Option<&'static str> {
        match self {
            Self::Open | Self::Close | Self::Toggle => Some("door"),
            Self::Signal => Some("script"),
            // Платформа по пути или насос (10.12).
            Self::Start | Self::Stop => Some("path"),
            Self::Count | Self::Uncount | Self::Reset => Some("counter"),
            Self::Talk => Some("talk"),
            Self::Travel => Some("exit"),
            Self::Play => Some("sound"),
            Self::Show | Self::Hide | Self::Enter => None,
        }
    }
}

/// Значение свойства предмета (9.8): да/нет, число или текст. Одно для листа и объёма
/// (С.2в).
#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(untagged)]
pub enum Prop {
    Flag(bool),
    Number(f64),
    Text(String),
}

impl Prop {
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn flag(&self) -> Option<bool> {
        match self {
            Self::Flag(b) => Some(*b),
            _ => None,
        }
    }
}

/// Поведение предмета (ЛА.2): скрипт и значения его параметров в уровне.
/// `behaviours: [(file: "scripts/trap.luau", params: {"delay": 0.5})]`. Одно для листа и
/// объёма. Старое `script: "x.luau"` читается как список из одного поведения.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Behaviour {
    /// Путь к `.luau` от папки сцены.
    pub file: String,
    /// Значения параметров, объявленных в `params { }` скрипта; чего нет — по умолчанию.
    #[serde(default)]
    pub params: std::collections::BTreeMap<String, Prop>,
    /// Взять параметры из строки таблицы «Данных» (`"enemies.zhuk"`). Имя занято на
    /// будущее: пока не поддерживается, чтение уровня скажет об этом.
    #[serde(default)]
    pub params_from: Option<String>,
}

/// Поведения предмета из старого `script` и нового `behaviours` (ЛА.2): одно из двух.
pub fn behaviours_of(
    script: Option<&String>,
    behaviours: &[Behaviour],
) -> Result<Vec<Behaviour>, String> {
    match (script, behaviours) {
        (Some(_), [_, ..]) => Err(
            "у предмета и script, и behaviours: оставьте behaviours (script — старая запись)"
                .into(),
        ),
        (Some(file), []) => Ok(vec![Behaviour {
            file: file.clone(),
            params: Default::default(),
            params_from: None,
        }]),
        (None, list) => {
            if let Some(b) = list.iter().find(|b| b.params_from.is_some()) {
                return Err(format!(
                    "поведение {}: params_from пока не поддерживается",
                    b.file
                ));
            }
            Ok(list.to_vec())
        }
    }
}

/// Связь предмета с сюжетом (9.14): условие сюжета `when` стало верным — с предметом
/// делается `do`, снова неверным — `else` (если есть). `(when: "quest.dver.state ==
/// 'done'", do: Show)`. Одна запись для листа и объёма (С.2в); что из действий умеет
/// предмет, проверяет чтение его файла.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoryLink {
    pub when: String,
    #[serde(rename = "do")]
    pub action: WireAction,
    #[serde(default, rename = "else")]
    pub otherwise: Option<WireAction>,
}

/// Как нажимается кнопка (С.2): одни слова для листа и объёма. Значение по умолчанию у
/// каждого файла своё (как было до слияния): на листе — плита, в объёме — нажатие.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub enum ButtonMode {
    /// Нажимная плита: `Pressed`, пока на ней стоит герой или лежит тело, `Released`,
    /// когда ушли. Рукой (ударом, клавишей) не нажимается.
    Plate,
    /// Переключатель: от удара героя (лист) или клавиши E (объём) по очереди `Pressed` и
    /// `Released`.
    Switch,
    /// Кнопка-нажатие: от удара героя (лист) или клавиши E (объём) каждый раз `Pressed`.
    Push,
}

impl ButtonMode {
    pub const ALL: [ButtonMode; 3] = [Self::Plate, Self::Switch, Self::Push];

    /// Имя, как в файле сцены (`Plate`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Plate => "Plate",
            Self::Switch => "Switch",
            Self::Push => "Push",
        }
    }
}

/// Имя объёма в проводах с листа (С.2): `объём/ворота` — предмет `ворота` объёма. Лист
/// так назвать нельзя.
pub const SPACE_NAME: &str = "объём";

/// Имя предмета через границу листа и объёма (С.0): `лист/имя` — предмет `имя` листа
/// `лист`, `объём/имя` ([`SPACE_NAME`]) — предмет объёма; без косой черты — предмет там
/// же, где его спросили. `./имя` — свой вложенный предмет, а не другой лист.
pub fn split_name(name: &str) -> (Option<&str>, &str) {
    match name.split_once('/') {
        Some((sheet, rest)) if !sheet.is_empty() && sheet != "." && !rest.is_empty() => {
            (Some(sheet), rest)
        }
        _ => (None, name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_mode_names_differ() {
        for (i, a) in ButtonMode::ALL.iter().enumerate() {
            for b in &ButtonMode::ALL[i + 1..] {
                assert_ne!(a.name(), b.name());
            }
        }
    }

    #[test]
    fn every_signal_parses_from_its_name() {
        for s in Signal::ALL {
            assert_eq!(Signal::parse(s.name()), Some(s));
        }
        assert_eq!(Signal::parse("Нет"), None);
    }

    #[test]
    fn a_name_with_a_slash_points_into_a_sheet() {
        assert_eq!(split_name("цех/дверь"), (Some("цех"), "дверь"));
        assert_eq!(split_name("дверь"), (None, "дверь"));
        assert_eq!(split_name("/дверь"), (None, "/дверь"));
        assert_eq!(split_name("./огонь"), (None, "./огонь"));
        assert_eq!(split_name("объём/ворота"), (Some(SPACE_NAME), "ворота"));
    }
}
