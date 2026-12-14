//! Общий интерфейс языка.
//!
//! Ядро и сборщик видят язык только через трейт [`Language`]: формы слов,
//! согласование, числительные, варианты предлогов и местоимения. Русская часть
//! реализована полностью (`dlg-lang-ru`), английская — заготовка (`dlg-lang-en`).

use serde::{Deserialize, Serialize};

/// Падеж. Для языков без падежей используется только `Nom` и `Acc`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Case {
    Nom,
    Gen,
    Dat,
    Acc,
    Ins,
    Prep,
    /// Второй предложный (местный): «в лесу», «на мосту». Вне `ALL`: у большинства
    /// слов совпадает с предложным, отдельная форма — только по помете `П2`.
    Loc,
}

impl Case {
    pub const ALL: [Case; 6] = [
        Case::Nom,
        Case::Gen,
        Case::Dat,
        Case::Acc,
        Case::Ins,
        Case::Prep,
    ];

    /// Номер в таблице форм (местный падеж читается из места предложного).
    pub fn index(self) -> usize {
        match self {
            Case::Loc => 5,
            c => c as usize,
        }
    }

    /// Метка падежа в шаблонах: `им`, `род`, `дат`, `вин`, `тв`, `пр`, `мест`
    /// (или латиницей для нерусских слоёв: `nom`, `gen`, `dat`, `acc`, `ins`, `prep`, `loc`).
    pub fn from_tag(tag: &str) -> Option<Case> {
        Some(match tag {
            "им" | "nom" => Case::Nom,
            "род" | "gen" => Case::Gen,
            "дат" | "dat" => Case::Dat,
            "вин" | "acc" => Case::Acc,
            "тв" | "ins" => Case::Ins,
            "пр" | "prep" => Case::Prep,
            "мест" | "loc" => Case::Loc,
            _ => return None,
        })
    }

    pub fn tag(self) -> &'static str {
        match self {
            Case::Nom => "им",
            Case::Gen => "род",
            Case::Dat => "дат",
            Case::Acc => "вин",
            Case::Ins => "тв",
            Case::Prep => "пр",
            Case::Loc => "мест",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Number {
    Sg,
    Pl,
}

/// Род. `Plural` — слова только множественного числа (ворота, люди как группа).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Gender {
    M,
    F,
    N,
    Plural,
}

impl Gender {
    pub fn number(self) -> Number {
        if self == Gender::Plural {
            Number::Pl
        } else {
            Number::Sg
        }
    }
}

/// Все формы существительного: 6 падежей × 2 числа.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NounParadigm {
    pub gender: Gender,
    pub animate: bool,
    /// Индекс = число * 6 + падеж; 13-я форма (если есть) — второй предложный ед.
    pub forms: Vec<String>,
}

impl NounParadigm {
    pub fn form(&self, case: Case, number: Number) -> &str {
        let n = match (self.gender, number) {
            (Gender::Plural, _) => 1,
            (_, Number::Sg) => 0,
            (_, Number::Pl) => 1,
        };
        if case == Case::Loc
            && n == 0
            && let Some(f) = self.forms.get(12)
        {
            return f;
        }
        &self.forms[n * 6 + case.index()]
    }

    pub fn lemma(&self) -> &str {
        self.form(Case::Nom, self.gender.number())
    }
}

/// Формы прилагательного: м, ж, с, мн × 6 падежей. Винительный для одушевлённых
/// (м и мн) совпадает с родительным и выбирается в [`AdjParadigm::form`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjParadigm {
    /// Индекс = род(0..4) * 6 + падеж.
    pub forms: Vec<String>,
}

impl AdjParadigm {
    pub fn form(&self, gender: Gender, number: Number, case: Case, animate: bool) -> &str {
        let g = match (number, gender) {
            (Number::Pl, _) | (_, Gender::Plural) => 3,
            (_, Gender::M) => 0,
            (_, Gender::F) => 1,
            (_, Gender::N) => 2,
        };
        let case = if case == Case::Acc && animate && (g == 0 || g == 3) {
            Case::Gen
        } else {
            case
        };
        &self.forms[g * 6 + case.index()]
    }
}

/// Опорные формы глагола. Прошедшее: м, ж, с, мн. Настоящее/будущее 3-го лица: ед, мн.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerbForms {
    pub infinitive: String,
    pub past: Vec<String>,
    pub present: Vec<String>,
}

impl VerbForms {
    pub fn past(&self, gender: Gender, number: Number) -> &str {
        let i = match (number, gender) {
            (Number::Pl, _) | (_, Gender::Plural) => 3,
            (_, Gender::M) => 0,
            (_, Gender::F) => 1,
            (_, Gender::N) => 2,
        };
        &self.past[i]
    }

    pub fn present(&self, number: Number) -> &str {
        let i = if number == Number::Pl { 1 } else { 0 };
        self.present.get(i).map_or(&self.infinitive, |s| s)
    }
}

/// Что известно о глаголе из словаря: инфинитив и необязательные опорные формы.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerbSpec {
    pub infinitive: String,
    /// Явное прошедшее (м, ж, с, мн), если правило не подходит: «идти» → «шёл».
    #[serde(default)]
    pub past: Vec<String>,
    /// Настоящее 3-го лица (ед, мн): «сидит», «сидят».
    #[serde(default)]
    pub present: Vec<String>,
    /// Класс спряжения по Зализняку (`1a`, `4b`, `5a`…): по нему строится
    /// настоящее время, если `present` не задан.
    #[serde(default)]
    pub class: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LangError(pub String);

impl std::fmt::Display for LangError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LangError {}

/// Интерфейс языка. Всё, что ядро делает с грамматикой, идёт через него.
pub trait Language: Send + Sync {
    /// Код языка: `ru`, `en`.
    fn code(&self) -> &'static str;

    /// Построить все формы существительного по лемме и индексу словаря.
    /// Для русского индекс — запись по Зализняку: `мо 1a`, `ж 3*a`, `м 1*b`.
    fn noun(&self, lemma: &str, index: &str) -> Result<NounParadigm, LangError>;

    /// Построить формы прилагательного (или притяжательного слова).
    fn adjective(&self, lemma: &str, index: &str) -> Result<AdjParadigm, LangError>;

    /// Построить опорные формы глагола.
    fn verb(&self, spec: &VerbSpec) -> Result<VerbForms, LangError>;

    /// Форма существительного после числа: 1 стражник, 2 стражника, 5 стражников.
    fn count_form(&self, n: u64) -> (Case, Number);

    /// Вариант предлога перед словом: о/об/обо, в/во, с/со, к/ко.
    fn preposition(&self, base: &str, next_word: &str) -> String;

    /// Личное местоимение 3-го лица. `after_prep` — после предлога (него, ней).
    fn pronoun(&self, gender: Gender, number: Number, case: Case, after_prep: bool) -> String;

    /// Местоимение 1-го (`1`) или 2-го (`2`) лица: я/меня, ты/тебя.
    fn personal(&self, person: u8, case: Case) -> String;

    /// Нормализация ввода для поиска: нижний регистр, ё → е и т. п.
    fn normalize(&self, text: &str) -> String;

    /// Предлог места по метке шаблона и виду места: `{где}` → «в»/«на»,
    /// `{at}` → «in»/«at». `on` — место «с поверхностью» (на мельнице, at the market).
    /// None — метка не местная, это обычный предлог.
    fn place_preposition(&self, _token: &str, _on: bool) -> Option<&'static str> {
        None
    }
}
