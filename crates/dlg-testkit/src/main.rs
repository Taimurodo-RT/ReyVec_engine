//! Консоль `dlg`: поговорить с персонажами демо-деревни, посмотреть, почему
//! персонаж ответил именно так, прокрутить время и проверить слухи.
//!
//! Запуск: `cargo run -p dlg-testkit --bin dlg -- [папка content] [зерно]`.
//! Команды читаются построчно со стандартного ввода, так что сценарий можно
//! подать файлом: `dlg < script.txt`.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use dlg_testkit::{Bench, build_content, default_content};
use dlg_types::*;

const HELP: &str = "\
Команды:
  :talk <кто>            начать разговор (ключ или имя: стражник, Бран, demo.merchant)
  <текст>                сказать персонажу
  :t <тема>              выбрать тему кнопкой
  :c <номер>             выбрать вариант сцены
  :bye                   попрощаться
  :trace                 включить/выключить трассировку «почему»
  :trust <кто> <число>   доверие персонажа к герою
  :state <кто> <ключ> [значение]   состояние персонажа (mood зол, drunk пьян, alarm тревога)
  :var <ключ> <число>    сюжетная переменная
  :hours <n>             прокрутить время на n часов (слухи, микросюжеты)
  :event <s> <r> <o> [свидетели...]  в мире что-то случилось
  :npc <a> <b>           разговор двух персонажей (герой подслушивает)
  :know <кто>            что персонаж знает
  :hero                  журнал героя
  :complete <начало>     автодополнение по известным герою темам
  :unknown               непонятые фразы и подсказки синонимов
  :who                   персонажи и доверие
  :save <файл> / :load <файл>   сохранение
  :reload                пересобрать содержимое и подменить пакет на лету
  :help, :quit";

struct Console {
    bench: Bench,
    conv: Option<ConvId>,
    hints: InputHints,
}

impl Console {
    fn show(&mut self, t: &Turn) {
        for l in &t.lines {
            let mut marks = String::new();
            if l.marks.rumor {
                marks += " [слух]";
            }
            if let Some(f) = l.marks.lie {
                marks += &format!(" [ЛОЖЬ; правда: {}]", self.bench.sys.show_fact(&f));
            }
            println!("{}: {}{marks}", self.bench.world.name(l.speaker), l.text);
        }
        if let Some(tr) = &t.trace {
            for (sec, s) in &tr.entries {
                println!("    · {sec}: {s}");
            }
        }
        for e in &t.effects {
            if e.owner() == EffectOwner::Engine {
                println!("    ⇒ эффект для игры: {}", self.effect(e));
            }
        }
        if !t.hints.choices.is_empty() {
            let list: Vec<String> = t
                .hints
                .choices
                .iter()
                .enumerate()
                .map(|(i, (_, l))| format!("{}) {l}", i + 1))
                .collect();
            println!("    варианты: {}", list.join("  "));
        }
        if !t.hints.topics.is_empty() {
            let list: Vec<&str> = t.hints.topics.iter().map(|(_, l)| l.as_str()).collect();
            println!("    темы: {}", list.join(", "));
        }
        self.hints = t.hints.clone();
        if t.ended {
            println!("    (разговор окончен)");
            self.conv = None;
        }
    }

    fn effect(&self, e: &Effect) -> String {
        let w = &self.bench.world;
        match e {
            Effect::TrustChanged {
                from,
                to,
                delta,
                reason,
            } => format!(
                "доверие {} к {}: {delta:+} ({reason:?}), теперь {}",
                w.name(*from),
                w.name(*to),
                w.trust_of(*from, *to)
            ),
            Effect::SetVar { key, value } => format!("переменная {key} = {value}"),
            Effect::HeroLearnedFact { fact } => {
                format!("герой узнал: {}", self.bench.sys.show_fact(fact))
            }
            Effect::Commitment { who, what, .. } => {
                format!(
                    "{} обещал(а): {}",
                    w.name(*who),
                    w.pack().concept(*what).key
                )
            }
            Effect::Urge(u) => format!(
                "побуждение {}: {:?} о {}, сила {}",
                w.name(u.who),
                u.kind,
                self.topic(&u.about),
                u.strength
            ),
            Effect::CallForHelp { who } => format!("{} зовёт на помощь", w.name(*who)),
            other => format!("{other:?}"),
        }
    }

    fn topic(&self, t: &Topic) -> String {
        match t {
            Topic::Fact(f) => self.bench.sys.show_fact(f),
            Topic::Concept(c) => self.bench.world.pack().concept(*c).key.clone(),
        }
    }

    fn who(&self, word: &str) -> Option<ConceptId> {
        let r = self.bench.world.find(word);
        if r.is_none() {
            println!("не знаю, кто это: {word}");
        }
        r
    }

    fn command(&mut self, line: &str) -> bool {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let Some(&cmd) = parts.first() else {
            return true;
        };
        let arg = |i: usize| parts.get(i).copied().unwrap_or("");
        match cmd {
            ":quit" | ":q" => return false,
            ":help" | ":h" => println!("{HELP}"),
            ":talk" => {
                if let Some(c) = self.conv.take() {
                    let t = self.bench.send(c, PlayerInput::Bye);
                    self.show(&t);
                }
                if let Some(who) = self.who(arg(1)) {
                    let hero = self.bench.world.hero;
                    let (c, t) =
                        self.bench
                            .sys
                            .begin(&self.bench.world, who, hero, ConvMode::Spoken);
                    self.bench.world.apply(&t.effects);
                    self.conv = Some(c);
                    self.show(&t);
                }
            }
            ":t" => {
                let Some(c) = self.conv else {
                    println!("сначала :talk");
                    return true;
                };
                let rest = parts[1..].join(" ");
                let topic = self
                    .hints
                    .topics
                    .iter()
                    .find(|(_, l)| l.to_lowercase() == rest.to_lowercase())
                    .map(|(id, _)| *id)
                    .or_else(|| self.who(&rest));
                if let Some(id) = topic {
                    let t = self.bench.send(c, PlayerInput::Topic(id));
                    self.show(&t);
                }
            }
            ":c" => {
                let Some(c) = self.conv else {
                    println!("сначала :talk");
                    return true;
                };
                let n: usize = arg(1).parse().unwrap_or(0);
                match self.hints.choices.get(n.wrapping_sub(1)) {
                    Some((id, _)) => {
                        let t = self.bench.send(c, PlayerInput::Choice(*id));
                        self.show(&t);
                    }
                    None => println!("нет такого варианта"),
                }
            }
            ":bye" => {
                if let Some(c) = self.conv.take() {
                    let t = self.bench.send(c, PlayerInput::Bye);
                    self.show(&t);
                }
            }
            ":trace" => {
                self.bench.sys.trace = !self.bench.sys.trace;
                println!(
                    "трассировка {}",
                    if self.bench.sys.trace {
                        "включена"
                    } else {
                        "выключена"
                    }
                );
            }
            ":trust" => {
                if let Some(who) = self.who(arg(1)) {
                    let v: i32 = arg(2).parse().unwrap_or(0);
                    let hero = self.bench.world.hero;
                    self.bench.world.set_trust(who, hero, v);
                    println!("доверие {} к герою: {v}", self.bench.world.name(who));
                }
            }
            ":state" => {
                if let Some(who) = self.who(arg(1)) {
                    let value = if parts.len() > 3 {
                        Some(parts[3..].join(" "))
                    } else {
                        None
                    };
                    self.bench.world.set_state(who, arg(2), value.as_deref());
                    println!("готово");
                }
            }
            ":var" => {
                let v: i32 = arg(2).parse().unwrap_or(0);
                self.bench.world.vars.insert(arg(1).to_string(), v);
                println!("{} = {v}", arg(1));
            }
            ":hours" => {
                let n: u64 = arg(1).parse().unwrap_or(1);
                let before = self.bench.world.log.urges.len();
                self.bench.hours(n);
                println!(
                    "прошло часов: {n}. День {}, {:02}:{:02}",
                    self.bench.world.now.day(),
                    self.bench.world.now.0 % GameTime::DAY / 60,
                    self.bench.world.now.0 % 60
                );
                for u in &self.bench.world.log.urges[before..] {
                    println!(
                        "    ⇒ побуждение {}: {:?} о {}",
                        self.bench.world.name(u.who),
                        u.kind,
                        self.topic(&u.about)
                    );
                }
            }
            ":event" => {
                let p = self.bench.world.pack();
                let (Some(s), Some(r), Some(o)) = (
                    self.bench.world.find(arg(1)),
                    p.relation_by_key(arg(2)),
                    self.bench.world.find(arg(3)),
                ) else {
                    println!("формат: :event <s> <отношение core.x> <o> [свидетели]");
                    return true;
                };
                let witnesses: Vec<CharId> = parts[4.min(parts.len())..]
                    .iter()
                    .filter_map(|w| self.who(w))
                    .collect();
                let now = self.bench.world.now;
                let fact = Fact {
                    subject: s,
                    relation: r,
                    object: o,
                    when: now,
                    learned: now,
                    source: None,
                    certainty: 100,
                };
                // Истина мира меняется в игре; модуль получает событие.
                let functional = p.relation(r).functional;
                self.bench
                    .world
                    .truth
                    .retain(|f| !(functional && f.subject == s && f.relation == r));
                self.bench.world.truth.push(fact);
                let settlement = witnesses
                    .first()
                    .and_then(|w| self.bench.world.chars.get(w))
                    .and_then(|c| c.snap.settlement);
                self.bench.sys.on_event(
                    &self.bench.world,
                    WorldEvent::FactHappened {
                        fact,
                        witnesses,
                        settlement,
                    },
                );
                println!("событие: {}", self.bench.sys.show_fact(&fact));
            }
            ":npc" => {
                if let (Some(a), Some(b)) = (self.who(arg(1)), self.who(arg(2))) {
                    let t = self
                        .bench
                        .sys
                        .converse(&self.bench.world, a, b, ConvMode::Spoken);
                    self.bench.world.apply(&t.effects);
                    self.show(&t);
                }
            }
            ":know" => {
                if let Some(who) = self.who(arg(1)) {
                    for f in self.bench.sys.knowledge_of(who) {
                        println!("  {}", self.bench.sys.show_fact(&f));
                    }
                }
            }
            ":complete" => {
                let rest = parts[1..].join(" ");
                println!("{}", self.bench.sys.complete(&rest).join(", "));
            }
            ":unknown" => {
                let list = self.bench.sys.unrecognized_report();
                if list.is_empty() {
                    println!("непонятых фраз нет");
                }
                for (text, hints) in list {
                    println!("  «{text}»");
                    for h in hints {
                        println!("      подсказка: {h}");
                    }
                }
            }
            ":hero" => {
                let st = self.bench.sys.state();
                let topics: Vec<String> = st
                    .hero
                    .topics
                    .iter()
                    .map(|c| self.bench.world.pack().concept(*c).key.clone())
                    .collect();
                println!("темы: {}", topics.join(", "));
                for f in &st.hero.facts {
                    println!("  {}", self.bench.sys.show_fact(f));
                }
            }
            ":who" => {
                let hero = self.bench.world.hero;
                for id in self.bench.world.chars.keys().copied().collect::<Vec<_>>() {
                    if id == hero {
                        continue;
                    }
                    let w = &self.bench.world;
                    println!(
                        "  {:<10} {:<16} доверие {}",
                        w.name(id),
                        w.pack().concept(id).key,
                        w.trust_of(id, hero)
                    );
                }
            }
            ":save" => {
                let bytes = self.bench.sys.save();
                match std::fs::write(arg(1), &bytes) {
                    Ok(()) => println!("сохранено: {} байт", bytes.len()),
                    Err(e) => println!("ошибка: {e}"),
                }
            }
            ":load" => match std::fs::read(arg(1)) {
                Ok(b) => match self.bench.sys.restore(&b) {
                    Ok(r) => {
                        println!(
                            "загружено{}",
                            if r.remapped {
                                " (пакет изменился, id пересчитаны)"
                            } else {
                                ""
                            }
                        );
                        for d in r.dropped {
                            println!("  {d}");
                        }
                    }
                    Err(e) => println!("ошибка: {e}"),
                },
                Err(e) => println!("ошибка: {e}"),
            },
            ":reload" => match build_content(&self.bench.content) {
                Ok((pack, report)) => {
                    for w in &report.warnings {
                        println!("  предупреждение: {w}");
                    }
                    self.bench.world.set_pack(pack.clone());
                    match self.bench.sys.swap_pack(pack) {
                        Ok(()) => {
                            println!("пакет подменён, состояние перенесено");
                            for n in self.bench.sys.last_notes.drain(..) {
                                println!("  {n}");
                            }
                        }
                        Err(e) => println!("ошибка: {e}"),
                    }
                }
                Err(e) => println!("сборка не удалась:\n{e}"),
            },
            _ if cmd.starts_with(':') => println!("неизвестная команда, см. :help"),
            _ => {
                let Some(c) = self.conv else {
                    println!("сначала начни разговор: :talk стражник");
                    return true;
                };
                let t = self.bench.say(c, line);
                self.show(&t);
            }
        }
        true
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let content = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(default_content);
    let seed: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(42);
    let bench = match Bench::new(&content, seed) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("не удалось собрать содержимое:\n{e}");
            std::process::exit(1);
        }
    };
    println!("Диалоговая система — консоль. Зерно {seed}. :help — команды, :who — кто есть.");
    let mut con = Console {
        bench,
        conv: None,
        hints: InputHints::default(),
    };
    let stdin = std::io::stdin();
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if !atty_like() {
            println!("{line}");
        }
        if !con.command(line) {
            break;
        }
    }
}

/// Эхо команд при чтении из файла, чтобы протокол читался как диалог.
fn atty_like() -> bool {
    std::env::var("DLG_NO_ECHO").is_ok()
}
