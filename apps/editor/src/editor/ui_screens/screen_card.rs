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

/// Заготовка нового скрипта экрана `file` с первым экраном `first`.
fn new_script_text(file: &str, first: &str) -> String {
    format!(
        "-- Скрипт экрана {file}.\n\
         -- Блок с .id(имя) шлёт события: ui.on_click(\"имя\", function(row) … end).\n\
         -- Данные экрана: screen.имя = значение, а в .rui — \\(screen.имя).\n\
         -- Клавиши: ui.on_key(\"enter\", function() … end).\n\
         \n\
         ui.on_open(\"{first}\", function()\n\
         end)\n"
    )
}

impl UiScreens {
    /// Ссылки, которые открыть: их отдаёт `Tool::draw` каркасу.
    pub(crate) fn take_go(&mut self) -> Vec<Link> {
        std::mem::take(&mut self.go)
    }

    /// «Создать» у скрипта экрана (витрина UI): файл `<имя файла>.luau` рядом с
    /// открытым `.rui`, с заготовкой; уже есть — берётся как есть. Ответ — путь для
    /// `script(…)` от папки проекта. Файл открывается в редакторе кода.
    pub(super) fn new_screen_script(&mut self) -> Option<String> {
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
        let file = open.dir.join(format!("{stem}.luau"));
        let Ok(rel) = file.strip_prefix(&project) else {
            self.said
                .push((BAD, "скрипт не создан: экран вне папки проекта".to_owned()));
            return None;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if !file.exists() {
            let first = open
                .screen
                .as_ref()
                .map_or_else(|| "Main".to_owned(), |s| s.current().to_owned());
            let text = new_script_text(&open.file, &first);
            if let Err(e) = crate::editor::disk::write(&file, text) {
                self.said.push((BAD, format!("скрипт не создан: {e}")));
                return None;
            }
            self.said
                .push((TEXT_DIM, format!("создан скрипт экрана {rel}")));
        }
        self.go.push(Link::file(file));
        Some(rel)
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
    egui::ComboBox::from_id_salt(id)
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

impl Card<'_> {
    /// Строки экрана в разделе «Холст»: роль, слой, скрипт экрана. `true` — нажата
    /// «Создать» у скрипта.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn screen_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
        script: Option<&str>,
    ) -> bool {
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
        let mut create = false;
        ui.horizontal(|ui| {
            Card::label(ui, "Скрипт");
            let now = script.unwrap_or_default();
            // Витрина UI: скрипт с заготовкой рядом с экраном одним щелчком.
            if script.is_none()
                && ui
                    .button("Создать")
                    .on_hover_text(
                        "Новый файл .luau рядом с экраном с заготовкой ui.on_open; \
                         он сразу откроется в редакторе кода",
                    )
                    .clicked()
            {
                create = true;
            }
            if let Some(t) = typed(
                ui,
                typing,
                path,
                "script",
                now,
                "scenes/scripts/ekrany/menu.rlogic",
                "Скрипт экрана",
                190.0,
            ) {
                self.edits
                    .push((Edit::Head("script", (!t.is_empty()).then_some(t)), true));
            }
        });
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
                    if ui
                        .small_button("×")
                        .on_hover_text(format!("Убрать свою {k}: будет как в теме"))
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
                    let r = ui.add_enabled(!w.has_else, egui::Button::new("Убрать").small());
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
