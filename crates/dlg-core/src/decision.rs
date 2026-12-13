//! Числовая модель решения. Чистые функции без побочных действий: на входе
//! величины и черты, на выходе исход и список слагаемых для трассировки.
//! Только целые числа: веса в сотых, деление выполняется последним.

use dlg_types::Traits;
use dlg_types::pack::{Gate, Outcome, Params};

/// Слагаемые расчёта для трассировки.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Terms(pub Vec<(&'static str, i32)>);

impl Terms {
    pub fn show(&self) -> String {
        self.0
            .iter()
            .map(|(k, v)| format!("{k} {v:+}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Входные величины готовности.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadyInput {
    pub trust: i32,
    pub benefit: i32,
    pub risk: i32,
    pub cost: i32,
    pub secret_cost: i32,
    pub mood: i32,
}

/// готовность = доверие + выгода × (50 + жадность)/100 − риск × (50 + осторожность)/100
///            − цена − цена тайны + настроение
pub fn readiness(i: ReadyInput, t: &Traits) -> (i32, Terms) {
    let benefit_w = 50 + i32::from(t.greed);
    let risk_w = 50 + i32::from(t.caution);
    let benefit = i.benefit * benefit_w;
    let risk = i.risk * risk_w;
    let total100 =
        i.trust * 100 + benefit - risk - i.cost * 100 - i.secret_cost * 100 + i.mood * 100;
    let total = total100.div_euclid(100);
    let terms = Terms(vec![
        ("доверие", i.trust),
        ("выгода", benefit.div_euclid(100)),
        ("риск", -risk.div_euclid(100)),
        ("цена", -i.cost),
        ("цена тайны", -i.secret_cost),
        ("настроение", i.mood),
    ]);
    (total, terms)
}

pub fn outcome(ready: i32, p: &Params) -> Outcome {
    if ready >= p.ready_answer {
        Outcome::Answer
    } else if ready >= p.ready_partial {
        Outcome::Partial
    } else {
        Outcome::Refuse
    }
}

/// Причина отказа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Distrust,
    Fear,
    NoBenefit,
    Busy,
}

impl Reason {
    pub fn phrase(self) -> &'static str {
        match self {
            Reason::Distrust => "refuse_trust",
            Reason::Fear => "refuse_fear",
            Reason::NoBenefit => "refuse_benefit",
            Reason::Busy => "refuse_busy",
        }
    }
}

/// При доверии ниже порога — недоверие. Иначе самое большое вычитаемое:
/// риск даёт страх, цена — «а мне с этого что?».
pub fn refuse_reason(i: ReadyInput, t: &Traits, p: &Params, busy: bool) -> Reason {
    if busy {
        return Reason::Busy;
    }
    if i.trust < p.refuse_distrust_below {
        return Reason::Distrust;
    }
    let risk = (i.risk * (50 + i32::from(t.caution))).div_euclid(100) + i.secret_cost;
    if risk >= i.cost {
        Reason::Fear
    } else {
        Reason::NoBenefit
    }
}

/// Уровень откровенности выводится из доверия.
pub fn openness(trust: i32, p: &Params) -> u8 {
    let [a, b, c] = p.openness;
    if trust >= c {
        3
    } else if trust >= b {
        2
    } else if trust >= a {
        1
    } else {
        0
    }
}

/// Входные величины веры сообщённому.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BeliefInput {
    pub trust: i32,
    pub plausibility: i32,
    pub credulity: i32,
    pub stubbornness: i32,
    pub insight: i32,
}

/// вера = доверие/2 + правдоподобие + (доверчивость − 50)/2 − упрямство − чутьё
pub fn belief(i: BeliefInput) -> (i32, Terms) {
    let total2 =
        i.trust + 2 * i.plausibility + (i.credulity - 50) - 2 * i.stubbornness - 2 * i.insight;
    let terms = Terms(vec![
        ("доверие/2", i.trust.div_euclid(2)),
        ("правдоподобие", i.plausibility),
        ("доверчивость", (i.credulity - 50).div_euclid(2)),
        ("упрямство", -i.stubbornness),
        ("чутьё", -i.insight),
    ]);
    (total2.div_euclid(2), terms)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeliefOutcome {
    Believe,
    Doubt,
    Reject,
}

pub fn belief_outcome(v: i32, p: &Params) -> BeliefOutcome {
    if v >= p.believe_at {
        BeliefOutcome::Believe
    } else if v >= p.doubt_at {
        BeliefOutcome::Doubt
    } else {
        BeliefOutcome::Reject
    }
}

/// Упрямство: (100 − мудрость)/2, когда услышанное противоречит его мнению.
pub fn stubbornness(wisdom: u8) -> i32 {
    (100 - i32::from(wisdom)).div_euclid(2)
}

/// Чутьё: (мудрость − навык обмана собеседника)/2, не меньше нуля.
pub fn insight(wisdom: u8, deception: u8) -> i32 {
    ((i32::from(wisdom) - i32::from(deception)).div_euclid(2)).max(0)
}

/// уступка = давление − гордость/2 − защита
pub fn concession(pressure: u8, pride: u8, protection: u8) -> (i32, Terms) {
    let v = i32::from(pressure) * 2 - i32::from(pride) - i32::from(protection) * 2;
    (
        v.div_euclid(2),
        Terms(vec![
            ("давление", i32::from(pressure)),
            ("гордость/2", -i32::from(pride).div_euclid(2)),
            ("защита", -i32::from(protection)),
        ]),
    )
}

/// Свежесть: 100 в день события, вдвое меньше каждые `halflife` дней
/// (между удвоениями — линейно). Целочисленно и одинаково на любой машине.
pub fn freshness(days: u64, halflife: u32) -> i32 {
    let h = u64::from(halflife.max(1));
    let steps = days / h;
    if steps >= 7 {
        return 0;
    }
    let base = 100i64 >> steps;
    let within = (days % h) as i64;
    let v = base - (base / 2) * within / h as i64;
    v as i32
}

/// значимость = свежесть × важность × близость × новизна, приведено к 0..=100.
pub fn significance(freshness: i32, importance: i32, closeness: i32, novelty: i32) -> i32 {
    let p =
        i64::from(freshness) * i64::from(importance) * i64::from(closeness) * i64::from(novelty);
    (p / 1_000_000) as i32
}

/// Уровень показателя: низкий до порога среднего, средний, высокий.
pub fn gate_level(score: u8, p: &Params) -> Gate {
    if score >= p.gate_high {
        Gate::High
    } else if score >= p.gate_middle {
        Gate::Middle
    } else {
        Gate::All
    }
}

/// Открыты ли врата: требование не выше уровня показателя.
pub fn gate_open(required: Gate, score: u8, p: &Params) -> bool {
    required <= gate_level(score, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пример из дизайн-дока: стражник, доверие 55, риск 40, осторожность 50, настроение −5.
    #[test]
    fn design_doc_example() {
        let t = Traits::default();
        let p = Params::default();
        let (v, terms) = readiness(
            ReadyInput {
                trust: 55,
                risk: 40,
                mood: -5,
                ..Default::default()
            },
            &t,
        );
        assert_eq!(v, 10, "{}", terms.show());
        assert_eq!(outcome(v, &p), Outcome::Answer);
        assert_eq!(openness(55, &p), 2);
        let low = ReadyInput {
            trust: 5,
            risk: 40,
            mood: -5,
            ..Default::default()
        };
        let (v, _) = readiness(low, &t);
        assert_eq!(v, -40);
        assert_eq!(outcome(v, &p), Outcome::Refuse);
        assert_eq!(refuse_reason(low, &t, &p, false), Reason::Distrust);
    }

    #[test]
    fn refusal_reason_by_largest_term() {
        let t = Traits::default();
        let p = Params::default();
        let fear = ReadyInput {
            trust: 20,
            risk: 80,
            ..Default::default()
        };
        assert_eq!(refuse_reason(fear, &t, &p, false), Reason::Fear);
        let cost = ReadyInput {
            trust: 20,
            cost: 70,
            ..Default::default()
        };
        assert_eq!(refuse_reason(cost, &t, &p, false), Reason::NoBenefit);
    }

    #[test]
    fn belief_thresholds() {
        let p = Params::default();
        let (v, _) = belief(BeliefInput {
            trust: 40,
            plausibility: 50,
            credulity: 50,
            ..Default::default()
        });
        assert_eq!(v, 70);
        assert_eq!(belief_outcome(v, &p), BeliefOutcome::Believe);
        let (v, _) = belief(BeliefInput {
            trust: 10,
            plausibility: -70,
            credulity: 50,
            stubbornness: 25,
            ..Default::default()
        });
        assert_eq!(belief_outcome(v, &p), BeliefOutcome::Reject);
    }

    #[test]
    fn freshness_halves_weekly() {
        assert_eq!(freshness(0, 7), 100);
        assert_eq!(freshness(7, 7), 50);
        assert_eq!(freshness(14, 7), 25);
        assert!(freshness(3, 7) < 100 && freshness(3, 7) > 50);
        assert_eq!(freshness(100, 7), 0);
    }

    #[test]
    fn significance_scale() {
        assert_eq!(significance(100, 100, 100, 100), 100);
        assert_eq!(significance(50, 80, 40, 100), 16);
        assert_eq!(significance(100, 100, 100, 0), 0);
    }

    #[test]
    fn concession_and_gates() {
        let (v, _) = concession(80, 40, 20);
        assert_eq!(v, 40);
        let p = Params::default();
        assert!(gate_open(Gate::Middle, 40, &p));
        assert!(!gate_open(Gate::High, 40, &p));
        assert!(gate_open(Gate::All, 0, &p));
    }
}
