//! Заготовка английского языка: тот же интерфейс, минимальное наполнение.
//! Нужна, чтобы проверить, что шаблоны и лексикон не привязаны к русской грамматике.

use dlg_lang::{
    AdjParadigm, Case, Gender, LangError, Language, NounParadigm, Number, VerbForms, VerbSpec,
};

pub struct English;

fn plural(word: &str) -> String {
    if word.ends_with('s') || word.ends_with("sh") || word.ends_with("ch") || word.ends_with('x') {
        format!("{word}es")
    } else if word.ends_with('y') && !word.ends_with("ay") && !word.ends_with("ey") {
        format!("{}ies", &word[..word.len() - 1])
    } else {
        format!("{word}s")
    }
}

impl Language for English {
    fn code(&self) -> &'static str {
        "en"
    }

    /// Индекс: `m`, `f`, `n` (род для местоимений), `+` — одушевлённое,
    /// `the` — нарицательное с определённым артиклем во всех формах («the guard»),
    /// `pl=<form>` — неправильное множественное.
    fn noun(&self, lemma: &str, index: &str) -> Result<NounParadigm, LangError> {
        let mut gender = Gender::N;
        let mut animate = false;
        let mut pl = None;
        let mut article = "";
        for t in index.split_whitespace() {
            match t {
                "the" => article = "the ",
                "m" => gender = Gender::M,
                "f" => gender = Gender::F,
                "n" => gender = Gender::N,
                "pl" => gender = Gender::Plural,
                "+" => animate = true,
                _ if t.starts_with("pl=") => pl = Some(t[3..].to_string()),
                _ => return Err(LangError(format!("unknown index part «{t}»"))),
            }
        }
        let p = pl.unwrap_or_else(|| plural(lemma));
        let mut forms = Vec::with_capacity(12);
        for c in Case::ALL {
            forms.push(if c == Case::Gen {
                format!("{article}{lemma}'s")
            } else {
                format!("{article}{lemma}")
            });
        }
        for c in Case::ALL {
            forms.push(if c == Case::Gen {
                format!("{article}{p}'")
            } else {
                format!("{article}{p}")
            });
        }
        Ok(NounParadigm {
            gender,
            animate,
            forms,
        })
    }

    fn adjective(&self, lemma: &str, _index: &str) -> Result<AdjParadigm, LangError> {
        Ok(AdjParadigm {
            forms: vec![lemma.to_string(); 24],
        })
    }

    fn verb(&self, spec: &VerbSpec) -> Result<VerbForms, LangError> {
        let inf = spec.infinitive.trim().to_string();
        let past = if spec.past.is_empty() {
            let p = if inf.ends_with('e') {
                format!("{inf}d")
            } else {
                format!("{inf}ed")
            };
            vec![p; 4]
        } else {
            vec![spec.past[0].clone(); 4]
        };
        let present = if spec.present.is_empty() {
            vec![format!("{inf}s"), inf.clone()]
        } else {
            spec.present.clone()
        };
        Ok(VerbForms {
            infinitive: inf,
            past,
            present,
        })
    }

    fn count_form(&self, n: u64) -> (Case, Number) {
        (Case::Nom, if n == 1 { Number::Sg } else { Number::Pl })
    }

    /// `{at}` — где (in / at), `{to}` — куда (to), `{from}` — откуда (from).
    fn place_preposition(&self, token: &str, on: bool) -> Option<&'static str> {
        Some(match (token, on) {
            ("at", false) => "in",
            ("at", true) => "at",
            ("to", _) => "to",
            ("from", _) => "from",
            _ => return None,
        })
    }

    fn preposition(&self, base: &str, next_word: &str) -> String {
        if base == "a"
            && next_word
                .chars()
                .next()
                .is_some_and(|c| "aeiouAEIOU".contains(c))
        {
            "an".into()
        } else {
            base.into()
        }
    }

    fn pronoun(&self, gender: Gender, number: Number, case: Case, _after_prep: bool) -> String {
        let obj = !matches!(case, Case::Nom);
        let s = match (number, gender, obj) {
            (Number::Pl, _, false) | (_, Gender::Plural, false) => "they",
            (Number::Pl, _, true) | (_, Gender::Plural, true) => "them",
            (_, Gender::M, false) => "he",
            (_, Gender::M, true) => "him",
            (_, Gender::F, false) => "she",
            (_, Gender::F, true) => "her",
            (_, Gender::N, _) => "it",
        };
        s.into()
    }

    fn personal(&self, person: u8, case: Case) -> String {
        match (person, case) {
            (1, Case::Nom) => "I".into(),
            (1, _) => "me".into(),
            _ => "you".into(),
        }
    }

    fn normalize(&self, text: &str) -> String {
        let mut out = String::new();
        let mut space = true;
        for c in text.chars().flat_map(char::to_lowercase) {
            if c.is_alphanumeric() || c == '-' || c == '\'' {
                out.push(c);
                space = false;
            } else if !space {
                out.push(' ');
                space = true;
            }
        }
        out.trim_end().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        let p = English.noun("guard", "m +").unwrap();
        assert_eq!(p.form(Case::Nom, Number::Pl), "guards");
        let (c, n) = English.count_form(3);
        assert_eq!(p.form(c, n), "guards");
        assert_eq!(
            English.pronoun(Gender::F, Number::Sg, Case::Acc, false),
            "her"
        );
    }

    #[test]
    fn article_and_place_prepositions() {
        let p = English.noun("castle", "n the").unwrap();
        assert_eq!(p.form(Case::Nom, Number::Sg), "the castle");
        assert_eq!(p.form(Case::Gen, Number::Pl), "the castles'");
        assert_eq!(English.place_preposition("at", false), Some("in"));
        assert_eq!(English.place_preposition("at", true), Some("at"));
        assert_eq!(English.place_preposition("to", true), Some("to"));
        assert_eq!(English.place_preposition("with", false), None);
    }
}
