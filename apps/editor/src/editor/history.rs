//! Общая отмена (К.3, `docs/editor-growth.md`): шаги истории с подписью действия.
//!
//! Почти всё, что правит редактор, — текстовые файлы, поэтому шаг — это прошлое состояние
//! (текст, таблица) и подпись, что сделали: «сдвиг «Ящик»», «удаление строки «Меч»».
//! Подпись видна в меню «Правка»: «Отменить: сдвиг «Ящик»». Склейку частых мелких правок
//! (тянут ручку, крутят число) делает тот, кто правит: он просто не кладёт новый шаг.

/// История одной вещи (сцены, таблицы…): что вернуть по Ctrl+Z и по Ctrl+Y.
#[derive(Debug)]
pub(crate) struct Steps<T> {
    undo: Vec<(String, T)>,
    redo: Vec<(String, T)>,
    limit: usize,
}

impl<T> Steps<T> {
    /// История не длиннее `limit` шагов: самые старые забываются.
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Новая правка: `before` — как было до неё. Повтор отменённого после неё невозможен.
    pub(crate) fn push(&mut self, label: impl Into<String>, before: T) {
        self.keep(label.into(), before);
        self.redo.clear();
    }

    fn keep(&mut self, label: String, before: T) {
        if self.undo.len() == self.limit {
            self.undo.remove(0);
        }
        self.undo.push((label, before));
    }

    /// Отменить: `now` становится прошлым состоянием. Ответ — подпись отменённого.
    pub(crate) fn undo(&mut self, now: &mut T) -> Option<String> {
        let (label, prev) = self.undo.pop()?;
        let cur = std::mem::replace(now, prev);
        self.redo.push((label.clone(), cur));
        Some(label)
    }

    /// Вернуть отменённое. Ответ — подпись возвращённого.
    pub(crate) fn redo(&mut self, now: &mut T) -> Option<String> {
        let (label, next) = self.redo.pop()?;
        let cur = std::mem::replace(now, next);
        self.keep(label.clone(), cur);
        Some(label)
    }

    /// Взять шаг отмены, чтобы вернуть его самому: для истории, где «как вернуть» знает
    /// сам шаг (модель: текст или глина, проводник: перенос файлов). Обратный шаг —
    /// в [`Self::put_redo`].
    pub(crate) fn take_undo(&mut self) -> Option<(String, T)> {
        self.undo.pop()
    }

    /// Взять отменённый шаг, чтобы повторить его самому; обратный — в [`Self::put_undo`].
    pub(crate) fn take_redo(&mut self) -> Option<(String, T)> {
        self.redo.pop()
    }

    /// Положить шаг в отмену, не стирая повтор (после повтора или неудачной отмены).
    pub(crate) fn put_undo(&mut self, label: String, step: T) {
        self.keep(label, step);
    }

    /// Положить шаг в повтор (после отмены).
    pub(crate) fn put_redo(&mut self, label: String, step: T) {
        self.redo.push((label, step));
    }

    /// Забыть всю историю (открыли другой файл).
    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Что отменит Ctrl+Z.
    pub(crate) fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|(l, _)| l.as_str())
    }

    /// Что вернёт Ctrl+Y.
    pub(crate) fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|(l, _)| l.as_str())
    }

    /// Подписи всей истории для окна «История правок» (Ур.14): отменяемое от старого к
    /// новому и отменённое от ближайшего к дальнему.
    pub(crate) fn labels(&self) -> (Vec<&str>, Vec<&str>) {
        (
            self.undo.iter().map(|(l, _)| l.as_str()).collect(),
            self.redo.iter().rev().map(|(l, _)| l.as_str()).collect(),
        )
    }

    /// Сколько шагов можно отменить.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.undo.len()
    }
}

/// Подпись пункта меню «Правка»: «Отменить: сдвиг «Ящик»» или просто «Отменить».
pub(crate) fn menu_text(verb: &str, label: Option<&str>) -> String {
    match label.filter(|l| !l.is_empty()) {
        Some(l) => format!("{verb}: {l}"),
        None => verb.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_keep_labels_and_limit() {
        let mut s = Steps::new(2);
        let mut now = 0;
        s.push("один", now);
        now = 1;
        s.push("два", now);
        now = 2;
        s.push("три", now);
        now = 3;
        assert_eq!(s.len(), 2, "самый старый шаг забыт");
        assert_eq!(s.undo_label(), Some("три"));
        assert_eq!(s.undo(&mut now).as_deref(), Some("три"));
        assert_eq!(now, 2);
        assert_eq!(s.redo_label(), Some("три"));
        assert_eq!(s.undo(&mut now).as_deref(), Some("два"));
        assert_eq!(now, 1);
        assert_eq!(s.undo(&mut now), None, "дальше истории нет");
        assert_eq!(s.redo(&mut now).as_deref(), Some("два"));
        assert_eq!(now, 2);
        s.push("четыре", now);
        assert!(!s.can_redo(), "новая правка стирает повтор");
        assert_eq!(menu_text("Отменить", s.undo_label()), "Отменить: четыре");
        assert_eq!(menu_text("Повторить", s.redo_label()), "Повторить");
    }

    /// Шаг, который возвращает себя сам (модель, проводник): взять, вернуть, положить
    /// обратный шаг с той же подписью.
    #[test]
    fn steps_taken_out_keep_their_labels() {
        let mut s: Steps<&str> = Steps::new(10);
        s.push("лепка глины", "до");
        let (label, step) = s.take_undo().unwrap();
        assert_eq!(step, "до");
        s.put_redo(label, "после");
        assert_eq!(s.redo_label(), Some("лепка глины"));
        let (label, step) = s.take_redo().unwrap();
        assert_eq!(step, "после");
        s.put_undo(label, "до");
        assert_eq!(s.undo_label(), Some("лепка глины"));
        s.clear();
        assert!(!s.can_undo() && !s.can_redo());
    }
}
