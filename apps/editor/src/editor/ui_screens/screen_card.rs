//! Свойства экрана и цвета темы блока мышью (СВ.5): роль экрана для сюжета, слой,
//! скрипт экрана в `head`; свой тон и свои переменные темы у любого блока.

use super::args_card::{Typing, typed};
use super::style_card::Card;
use super::*;

/// Роли экрана для сюжета: слово и подпись. Своя роль — любым словом в поле.
const ROLES: [(&str, &str); 7] = [
    ("", "Нет"),
    ("say", "Окно разговора"),
    ("choice", "Варианты ответа"),
    ("history", "История"),
    ("bubble", "Над головой"),
    ("voiceover", "Голос за кадром"),
    ("nvl", "Текст на весь экран"),
];

/// Слои экрана: слово и подпись, сверху вниз (как `reyvec_ui::model::LAYERS`).
const LAYERS: [(&str, &str); 10] = [
    ("", "По роли"),
    ("system", "Системный — над всем"),
    ("popup", "Всплывающее"),
    ("toast", "Уведомление"),
    ("dialog", "Окно"),
    ("menu", "Меню"),
    ("panel", "Панель"),
    ("story", "Сюжет"),
    ("hud", "Полоса игры (HUD)"),
    ("world", "В мире, над предметами"),
];

/// Свои тона темы (`.tone(x)`): роль и подпись; нет в списке — полем.
const TONES: [(&str, &str); 5] = [
    ("", "Как в теме"),
    ("secondary", "Второй цвет"),
    ("tertiary", "Третий цвет"),
    ("error", "Ошибка"),
    ("primary", "Главный"),
];

impl UiScreens {
    /// Ссылки, которые открыть: их отдаёт `Tool::draw` каркасу.
    pub(crate) fn take_go(&mut self) -> Vec<Link> {
        std::mem::take(&mut self.go)
    }

    /// «Создать скрипт» / «Создать граф» у скрипта экрана (витрина UI): файл
    /// `<имя файла>.luau` или `.rlogic` рядом с открытым `.rui`, с заготовкой; уже есть —
    /// берётся как есть. Ответ — путь для `script(…)` от папки проекта. Файл открывается
    /// в редакторе кода или узлов.
    pub(super) fn new_screen_script(&mut self, kind: ScriptKind) -> Option<String> {
        let (file, rel) = self.make_screen_script(kind)?;
        self.go.push(Link::file(file));
        Some(rel)
    }

    /// Файл `<имя файла>.luau` (или `.rlogic`) рядом с открытым `.rui`: нет — пишется
    /// заготовка ([`script_help::starter`], Вт.6, или [`script_help::graph_starter`])
    /// со всем, что экран уже ждёт. Ответ — файл и путь от папки проекта.
    fn make_screen_script(&mut self, kind: ScriptKind) -> Option<(PathBuf, String)> {
        let open = self.open.as_ref()?;
        let Some(project) = self.project.clone() else {
            self.said
                .push((BAD, "скрипт не создан: экран вне проекта".to_owned()));
            return None;
        };
        let stem = Path::new(&open.file)
            .file_stem()?
            .to_string_lossy()
            .into_owned();
        let ext = match kind {
            ScriptKind::Code => "luau",
            ScriptKind::Graph => "rlogic",
        };
        let file = open.dir.join(format!("{stem}.{ext}"));
        let Ok(rel) = file.strip_prefix(&project) else {
            self.said
                .push((BAD, "скрипт не создан: экран вне папки проекта".to_owned()));
            return None;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if !file.exists() {
            let wants = open
                .screen
                .as_ref()
                .map_or_else(script_help::Wants::default, |s| {
                    script_help::Wants::of(s, &open.src)
                });
            let text = match kind {
                ScriptKind::Code => script_help::starter(&open.file, &wants),
                ScriptKind::Graph => {
                    script_help::graph_starter(&wants, &script_help::list_reads(&open.src))
                }
            };
            if let Err(e) = crate::editor::disk::write(&file, text) {
                self.said.push((BAD, format!("скрипт не создан: {e}")));
                return None;
            }
            self.said
                .push((TEXT_DIM, format!("создан скрипт экрана {rel}")));
        }
        Some((file, rel))
    }

    /// Файл скрипта экрана из `script(…)` в `head`; `None` — скрипта нет.
    pub(super) fn screen_script_path(&self) -> Option<PathBuf> {
        let open = self.open.as_ref()?;
        let rel = open.screen.as_ref()?.script()?;
        Some(
            self.project
                .clone()
                .unwrap_or_else(|| open.dir.clone())
                .join(rel),
        )
    }

    /// Обработчики, которые уже есть в скрипте экрана: (вид, имя).
    pub(super) fn script_handlers_now(&self) -> std::rc::Rc<Vec<(String, String)>> {
        self.screen_script_path()
            .filter(|p| p.exists())
            .map(|p| super::panels::script_handlers(&p))
            .unwrap_or_default()
    }

    /// Поправить скрипт экрана помощником (Вт.6) и открыть его на нужной строке.
    /// Скрипта нет — он создаётся рядом с экраном; ответ тогда — путь для `script(…)` в
    /// `head`. Скрипт узлами (`.rlogic`) текстом не правится: только открывается.
    pub(super) fn help_script(
        &mut self,
        what: &str,
        change: impl FnOnce(&str) -> (String, usize),
    ) -> Option<String> {
        let (file, head) = match self.screen_script_path() {
            Some(f) => (f, None),
            None => {
                let (f, rel) = self.make_screen_script(ScriptKind::Code)?;
                (f, Some(rel))
            }
        };
        if file.extension().is_some_and(|e| e == "rlogic") {
            self.said.push((
                MUTED,
                format!("скрипт экрана узлами: {what} — добавьте узлом"),
            ));
            self.go.push(Link::file(file));
            return head;
        }
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let (new, line) = change(&text);
        if new != text {
            if let Err(e) = crate::editor::disk::write(&file, new) {
                self.said.push((BAD, format!("скрипт не записан: {e}")));
                return head;
            }
            self.said
                .push((TEXT_DIM, format!("в скрипт дописано: {what}")));
        }
        self.go.push(Link::line(file, line));
        head
    }
}

/// Значение своего модификатора без скобок: `.role(say)` → `say`.
fn own_word<'a>(mods: &'a [(String, String)], name: &str) -> &'a str {
    mods.iter()
        .rev()
        .find(|(n, _)| n == name)
        .map_or("", |(_, a)| a.trim())
}

/// Список выбора одного слова модификатора: пустое слово — убрать.
fn word_combo(
    card: &mut Card<'_>,
    ui: &mut Ui,
    id: &str,
    name: &'static str,
    now: &str,
    list: &[(&str, &str)],
    hint: &str,
) {
    let shown = list
        .iter()
        .find(|(w, _)| *w == now)
        .map_or(now, |(_, l)| *l)
        .to_owned();
    crate::editor::widgets::combo(id)
        .selected_text(shown)
        .width(170.0)
        .show_ui(ui, |ui| {
            for (w, l) in list {
                if ui.selectable_label(*w == now, *l).clicked() && *w != now {
                    card.edits.push((
                        if w.is_empty() {
                            Edit::Remove(name)
                        } else {
                            Edit::Set(name, (*w).to_owned())
                        },
                        true,
                    ));
                }
            }
        })
        .response
        .on_hover_text(hint);
}

/// Какой скрипт экрана создать: текстом (`.luau`) или узлами (`.rlogic`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScriptKind {
    Code,
    Graph,
}

/// Поле «Скрипт» экрана с подсказками: пока его набирают, под ним до пяти скриптов
/// проекта, подходящих к набранному; щелчок по подсказке — сразу она, не дожидаясь
/// конца ввода. Как [`typed`]: `Some(текст)`, когда из поля ушли и текст другой.
fn script_field(
    ui: &mut Ui,
    typing: &mut Typing,
    path: &[usize],
    now: &str,
    scripts: &[String],
) -> Option<String> {
    const KEY: &str = "script";
    let mine = typing
        .as_ref()
        .is_some_and(|(p, k, _)| p.as_slice() == path && *k == KEY);
    let mut out = None;
    ui.vertical(|ui| {
        if !mine {
            let r = ui.add(
                crate::editor::widgets::line(&mut now.to_owned())
                    .hint_text("ui/menu.luau")
                    .desired_width(190.0),
            );
            if r.gained_focus() && typing.is_none() {
                *typing = Some((path.to_vec(), KEY, now.to_owned()));
            }
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Скрипт экрана")
            });
            return;
        }
        let Some((_, _, text)) = typing.as_mut() else {
            return;
        };
        let r = ui.add(
            crate::editor::widgets::line(text)
                .hint_text("ui/menu.luau")
                .desired_width(190.0),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Скрипт экрана"));
        let typed_now = text.clone();
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut picked = None;
        let mut over = false;
        for s in script_help::script_matches(scripts, &typed_now) {
            let b = ui.add(
                egui::Button::new(RichText::new(s).small())
                    .frame(false)
                    .min_size(egui::vec2(190.0, 0.0)),
            );
            let b = b.on_hover_text("Взять этот скрипт");
            // Нажатие мимо поля снимает с него фокус раньше, чем кнопка поймает щелчок:
            // мышь над подсказкой в этот миг — значит, выбрали её.
            over |= b.contains_pointer();
            if b.clicked() || (b.contains_pointer() && r.lost_focus() && !enter) {
                picked = Some(s.to_owned());
            }
        }
        if let Some(p) = picked {
            *typing = None;
            out = (p != now).then_some(p);
        } else if r.lost_focus() && (!over || enter) {
            let (_, _, t) = typing.take().unwrap_or_default();
            let t = t.trim().to_owned();
            out = (t != now).then_some(t);
        } else if !r.has_focus() && !over {
            *typing = None;
        }
    });
    out
}

impl Card<'_> {
    /// Строки экрана в разделе «Холст»: роль, слой, скрипт экрана. Ответ — нажата
    /// «Создать скрипт» или «Создать граф». `scripts` — скрипты проекта для подсказок.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn screen_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
        script: Option<&str>,
        scripts: &[String],
    ) -> Option<ScriptKind> {
        let role = own_word(mods, "role");
        ui.horizontal(|ui| {
            Card::label(ui, "Роль");
            word_combo(
                self,
                ui,
                "ui-screen-role",
                "role",
                role,
                &ROLES,
                "Какие реплики сюжета показывает этот экран",
            );
        });
        ui.horizontal(|ui| {
            Card::label(ui, "Своя роль");
            if let Some(t) = typed(
                ui,
                typing,
                path,
                "role",
                if ROLES.iter().any(|(w, _)| *w == role) {
                    ""
                } else {
                    role
                },
                "phone",
                "Своя роль экрана",
                120.0,
            ) {
                self.edits.push((
                    if t.is_empty() {
                        Edit::Remove("role")
                    } else {
                        Edit::Set("role", t)
                    },
                    true,
                ));
            }
        });
        ui.horizontal(|ui| {
            Card::label(ui, "Ярус");
            word_combo(
                self,
                ui,
                "ui-screen-layer",
                "tier",
                own_word(mods, "tier"),
                &LAYERS,
                "Что поверх чего: верхний слой забирает клавиши первым; окно, меню и панель останавливают ввод ниже",
            );
        });
        let mut create = None;
        ui.horizontal(|ui| {
            Card::label(ui, "Скрипт");
            if let Some(t) = script_field(ui, typing, path, script.unwrap_or_default(), scripts) {
                self.edits
                    .push((Edit::Head("script", (!t.is_empty()).then_some(t)), true));
            }
        });
        // Витрина UI: скрипт с заготовкой рядом с экраном одним щелчком.
        if script.is_none() {
            ui.horizontal(|ui| {
                Card::label(ui, "");
                if ui
                    .button("Создать скрипт")
                    .on_hover_text(
                        "Новый файл .luau рядом с экраном: ui.on_open и события блоков \
                         с именем; он сразу откроется в редакторе кода",
                    )
                    .clicked()
                {
                    create = Some(ScriptKind::Code);
                }
                if ui
                    .button("Создать граф")
                    .on_hover_text(
                        "Новый файл узлов .rlogic рядом с экраном: «Экран открыли» и \
                         события блоков с именем; он сразу откроется в «Логике»",
                    )
                    .clicked()
                {
                    create = Some(ScriptKind::Graph);
                }
            });
        }
        ui.label(
            RichText::new("Скрипт — один на файл: события кнопок с именем, ui.on_click(…)")
                .small()
                .color(MUTED),
        );
        create
    }

    /// Раздел «Цвета темы»: свой тон и свои переменные темы у блока.
    pub(super) fn theme_section(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
    ) {
        Card::section(ui, "Цвета темы", |ui| {
            let tone = own_word(mods, "tone");
            ui.horizontal(|ui| {
                Card::label(ui, "Тон");
                word_combo(
                    self,
                    ui,
                    "ui-block-tone",
                    "tone",
                    tone,
                    &TONES,
                    "Блок и всё внутри берут другой цвет темы вместо главного: красная кнопка «Удалить»",
                );
                self.chip(ui, "tone");
            });
            // Свои переменные: `.var(accent: #6BB8F5, gap: 8)`.
            let vars: Vec<(String, String)> = mods
                .iter()
                .filter(|(n, _)| n == "var")
                .flat_map(|(_, a)| reyvec_ui::edit::split_args(a))
                .filter_map(|(k, v)| Some((k?, v)))
                .collect();
            let join = |list: &[(String, String)]| {
                list.iter()
                    .map(|(k, v)| format!("{k}: {v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let mut new = vars.clone();
            let mut changed = false;
            for (i, (k, v)) in vars.iter().enumerate() {
                ui.horizontal(|ui| {
                    Card::label(ui, k);
                    if let Some(t) = typed(
                        ui,
                        typing,
                        path,
                        "var_value",
                        v,
                        "#6BB8F5",
                        &format!("Переменная {k}"),
                        120.0,
                    ) && !t.is_empty()
                    {
                        new[i].1 = t;
                        changed = true;
                    }
                    if crate::editor::widgets::cross(
                        ui,
                        true,
                        &format!("Убрать свою {k}: будет как в теме"),
                    )
                    .clicked()
                    {
                        new.retain(|(n, _)| n != k);
                        changed = true;
                    }
                });
            }
            ui.horizontal(|ui| {
                Card::label(ui, "Своя");
                if let Some(t) = typed(
                    ui,
                    typing,
                    path,
                    "var_new",
                    "",
                    "accent: #6BB8F5",
                    "Новая переменная",
                    150.0,
                ) && let Some((k, v)) = t.split_once(':')
                {
                    let (k, v) = (k.trim().to_owned(), v.trim().to_owned());
                    if !k.is_empty() && !v.is_empty() {
                        new.retain(|(n, _)| *n != k);
                        new.push((k, v));
                        changed = true;
                    }
                }
            });
            ui.label(
                RichText::new("Переменная темы только у этого блока и внутри: имя: значение")
                    .small()
                    .color(MUTED),
            );
            if changed {
                self.edits.push((
                    if new.is_empty() {
                        Edit::Remove("var")
                    } else {
                        Edit::Set("var", join(&new))
                    },
                    true,
                ));
            }
        });
    }
}

impl Card<'_> {
    /// Раздел «Показ и повтор» (СВ.6): условия `if` и повторы `for` вокруг блока —
    /// правятся полем и убираются; «+ Если…» и «+ Повтор…» оборачивают блок.
    pub(super) fn wraps_section(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        wraps: &[reyvec_ui::edit::Wrap],
    ) {
        const KEYS: [&str; 4] = ["wrap0", "wrap1", "wrap2", "wrap3"];
        Card::section(ui, "Показ и повтор", |ui| {
            for (i, w) in wraps.iter().enumerate() {
                ui.horizontal(|ui| {
                    let repeat = w.kind == "for";
                    Card::label(
                        ui,
                        if repeat {
                            "Для каждого"
                        } else {
                            "Если"
                        },
                    );
                    if let Some(t) = typed(
                        ui,
                        typing,
                        path,
                        KEYS[i.min(3)],
                        &w.head,
                        if repeat {
                            "item in game.bag.items"
                        } else {
                            "game.hero.hp < 2"
                        },
                        if repeat {
                            "Повтор вокруг блока"
                        } else {
                            "Условие вокруг блока"
                        },
                        170.0,
                    ) && !t.is_empty()
                    {
                        self.edits.push((Edit::WrapHead(i, t), true));
                    }
                    let r = ui.add_enabled(!w.has_else, crate::editor::widgets::mini("Убрать"));
                    let r = if w.has_else {
                        r.on_disabled_hover_text("У условия есть else: правится в файле")
                    } else {
                        r.on_hover_text(if repeat {
                            "Блок будет один, без повтора"
                        } else {
                            "Блок будет виден всегда"
                        })
                    };
                    let what = if repeat {
                        "Убрать повтор"
                    } else {
                        "Убрать условие"
                    };
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, !w.has_else, what)
                    });
                    if r.clicked() {
                        self.edits.push((Edit::Unwrap(i), true));
                    }
                });
            }
            if wraps.iter().any(|w| w.kind == "for") {
                ui.label(
                    RichText::new("В повторе: имя.index — номер с 0, имя.поле — поле элемента")
                        .small()
                        .color(MUTED),
                );
            }
            ui.horizontal(|ui| {
                Card::label(ui, "");
                if ui
                    .button("+ Если…")
                    .on_hover_text("Блок есть в игре, только когда условие верно: if … { блок }")
                    .clicked()
                {
                    self.edits
                        .push((Edit::Wrap("if game.hero.hp < 2".into()), true));
                }
                if ui
                    .button("+ Повтор…")
                    .on_hover_text(
                        "Блок повторяется для каждого элемента списка или столько раз, сколько в числе: for … { блок }",
                    )
                    .clicked()
                {
                    self.edits
                        .push((Edit::Wrap("for item in 3".into()), true));
                }
            });
        });
    }
}
