//! Геймпады (6.3): кнопки и левый стик превращаются в действия игрока.
//!
//! Раскладка как в большинстве платформеров: левый стик или крестовина — бег (и «вниз»
//! для спрыгивания с платформы), нижняя кнопка (A у Xbox, крест у PlayStation) —
//! прыжок, левая (X, квадрат) или правый курок — рывок. События геймпада читаются в
//! начале каждого кадра окна.
//!
//! Меню (И.12): стик и крестовина выбирают кнопку (зажатые — повторяют, как клавиша),
//! A нажимает, B — назад, Start открывает и закрывает меню.

use std::time::{Duration, Instant};

use gilrs::{Axis, Button, EventType, Gilrs};
use reyvec_scene::game::Action;

/// Кнопка геймпада для меню (И.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PadMenu {
    Left,
    Right,
    Up,
    Down,
    Confirm,
    Back,
    Start,
}

/// Стрелки меню по порядку стика: влево, вправо, вверх, вниз.
const DIRS: [PadMenu; 4] = [PadMenu::Left, PadMenu::Right, PadMenu::Up, PadMenu::Down];
/// Зажатый стик выбирает следующую кнопку через столько, дальше — чаще.
const REPEAT_FIRST: Duration = Duration::from_millis(400);
const REPEAT_NEXT: Duration = Duration::from_millis(120);

/// Насколько наклонить стик, чтобы считалось нажатием.
const STICK: f32 = 0.5;
/// Правый стик (Жн.14) — прицел, когда наклонён больше этого.
const AIM_DEAD: f32 = 0.35;

pub(crate) struct Gamepads {
    gilrs: Option<Gilrs>,
    /// Имя последнего подключённого геймпада (для панели).
    name: Option<String>,
    /// Стик сейчас наклонён: влево, вправо, вверх, вниз.
    stick: [bool; 4],
    /// То же у крестовины.
    dpad: [bool; 4],
    /// Зажатая стрелка меню и когда повторить её.
    repeat: Option<(usize, Instant)>,
    /// Правый стик: x и y (вверх — плюс).
    right: [f32; 2],
}

impl Gamepads {
    pub(crate) fn new() -> Self {
        let gilrs = match Gilrs::new() {
            Ok(g) => Some(g),
            Err(e) => {
                tracing::warn!("Геймпады недоступны: {e}");
                None
            }
        };
        let name = gilrs.as_ref().and_then(|g| {
            g.gamepads()
                .find(|(_, p)| p.is_connected())
                .map(|(_, p)| p.name().to_string())
        });
        if let Some(n) = &name {
            tracing::info!("Геймпад: {n}");
        }
        Self {
            gilrs,
            name,
            stick: [false; 4],
            dpad: [false; 4],
            repeat: None,
            right: [0.0; 2],
        }
    }

    /// Куда наклонён правый стик (Жн.14), если наклонён заметно.
    pub(crate) fn aim(&self) -> Option<[f32; 2]> {
        aim_of(self.right)
    }

    pub(crate) fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Забирает события геймпадов и отдаёт действия в `act` (нажато или отпущено), а
    /// кнопки меню — в `menu` (с повтором зажатой стрелки к мигу `now`).
    pub(crate) fn poll(
        &mut self,
        mut act: impl FnMut(Action, bool),
        menu: &mut Vec<PadMenu>,
        now: Instant,
    ) {
        let Some(gilrs) = self.gilrs.as_mut() else {
            return;
        };
        let held = |stick: &[bool; 4], dpad: &[bool; 4]| -> [bool; 4] {
            std::array::from_fn(|i| stick[i] || dpad[i])
        };
        let before = held(&self.stick, &self.dpad);
        while let Some(ev) = gilrs.next_event() {
            match ev.event {
                EventType::ButtonPressed(b, _) => {
                    if let Some(a) = button_action(b) {
                        act(a, true);
                    }
                    if let Some(i) = dpad_index(b) {
                        self.dpad[i] = true;
                    }
                    match b {
                        Button::South => menu.push(PadMenu::Confirm),
                        Button::East => menu.push(PadMenu::Back),
                        Button::Start => menu.push(PadMenu::Start),
                        _ => {}
                    }
                }
                EventType::ButtonReleased(b, _) => {
                    if let Some(a) = button_action(b) {
                        act(a, false);
                    }
                    if let Some(i) = dpad_index(b) {
                        self.dpad[i] = false;
                    }
                }
                EventType::AxisChanged(Axis::RightStickX, v, _) => self.right[0] = v,
                EventType::AxisChanged(Axis::RightStickY, v, _) => self.right[1] = v,
                EventType::AxisChanged(axis, v, _) => {
                    let (neg, pos, a_neg, a_pos) = match axis {
                        Axis::LeftStickX => (0, 1, Action::Left, Action::Right),
                        // У стика вверх — плюс.
                        Axis::LeftStickY => (3, 2, Action::Down, Action::Up),
                        _ => continue,
                    };
                    for (i, a, on) in [(neg, a_neg, v < -STICK), (pos, a_pos, v > STICK)] {
                        if self.stick[i] != on {
                            self.stick[i] = on;
                            act(a, on);
                        }
                    }
                }
                EventType::Connected => {
                    let name = gilrs.gamepad(ev.id).name().to_string();
                    tracing::info!("Геймпад подключён: {name}");
                    self.name = Some(name);
                }
                EventType::Disconnected => {
                    tracing::info!("Геймпад отключён");
                    self.name = gilrs
                        .gamepads()
                        .find(|(_, p)| p.is_connected())
                        .map(|(_, p)| p.name().to_string());
                    for a in Action::ALL {
                        act(a, false);
                    }
                    self.stick = [false; 4];
                    self.dpad = [false; 4];
                    self.right = [0.0; 2];
                }
                _ => {}
            }
        }
        let after = held(&self.stick, &self.dpad);
        self.repeat = repeat(before, after, self.repeat, now, menu);
    }
}

/// Прицел правым стиком: направление, если стик наклонён дальше мёртвой зоны.
fn aim_of(right: [f32; 2]) -> Option<[f32; 2]> {
    (right[0].hypot(right[1]) > AIM_DEAD).then_some(right)
}

/// Стрелки меню: только что наклонённая — сразу, зажатая — повтором.
fn repeat(
    before: [bool; 4],
    after: [bool; 4],
    was: Option<(usize, Instant)>,
    now: Instant,
    menu: &mut Vec<PadMenu>,
) -> Option<(usize, Instant)> {
    if let Some(i) = (0..4).find(|&i| after[i] && !before[i]) {
        menu.push(DIRS[i]);
        return Some((i, now + REPEAT_FIRST));
    }
    match was {
        Some((i, at)) if after[i] => {
            if now >= at {
                menu.push(DIRS[i]);
                Some((i, now + REPEAT_NEXT))
            } else {
                Some((i, at))
            }
        }
        _ => None,
    }
}

/// Номер стрелки крестовины в порядке [`DIRS`].
fn dpad_index(b: Button) -> Option<usize> {
    match b {
        Button::DPadLeft => Some(0),
        Button::DPadRight => Some(1),
        Button::DPadUp => Some(2),
        Button::DPadDown => Some(3),
        _ => None,
    }
}

/// Действие кнопки геймпада.
fn button_action(b: Button) -> Option<Action> {
    match b {
        Button::South => Some(Action::Jump),
        Button::West | Button::RightTrigger | Button::RightTrigger2 => Some(Action::Dash),
        Button::North => Some(Action::Attack),
        Button::East => Some(Action::Grab),
        Button::Select => Some(Action::Switch),
        Button::DPadLeft => Some(Action::Left),
        Button::DPadRight => Some(Action::Right),
        Button::DPadUp => Some(Action::Up),
        Button::DPadDown => Some(Action::Down),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_stick_aims_past_the_dead_zone() {
        assert_eq!(aim_of([0.1, 0.2]), None);
        assert_eq!(aim_of([0.0, -0.9]), Some([0.0, -0.9]));
    }

    #[test]
    fn buttons_map_to_actions() {
        assert_eq!(button_action(Button::South), Some(Action::Jump));
        assert_eq!(button_action(Button::West), Some(Action::Dash));
        assert_eq!(button_action(Button::North), Some(Action::Attack));
        assert_eq!(button_action(Button::DPadDown), Some(Action::Down));
        assert_eq!(button_action(Button::Start), None);
    }

    #[test]
    fn held_stick_repeats_menu_steps() {
        let t = Instant::now();
        let mut menu = Vec::new();
        let down = [false, false, false, true];
        // Наклонили — шаг сразу; держат — следующий через 0.4 с, дальше каждые 0.12 с.
        let r = repeat([false; 4], down, None, t, &mut menu);
        assert_eq!(menu, [PadMenu::Down]);
        let r = repeat(down, down, r, t + Duration::from_millis(300), &mut menu);
        assert_eq!(menu.len(), 1);
        let r = repeat(down, down, r, t + Duration::from_millis(400), &mut menu);
        let r = repeat(down, down, r, t + Duration::from_millis(450), &mut menu);
        let r = repeat(down, down, r, t + Duration::from_millis(520), &mut menu);
        assert_eq!(menu, [PadMenu::Down; 3]);
        // Отпустили — повтора нет.
        assert_eq!(repeat(down, [false; 4], r, t, &mut menu), None);
    }
}
