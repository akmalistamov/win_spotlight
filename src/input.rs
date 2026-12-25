//! Однострочное поле ввода: текст, курсор и выделение.

#[derive(Default)]
pub struct Input {
    chars: Vec<char>,
    pub cursor: usize,
    pub anchor: usize,
}

impl Input {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn prefix(&self, end: usize) -> String {
        self.chars[..end].iter().collect()
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn clear(&mut self) {
        *self = Input::default();
    }

    pub fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    pub fn selected(&self) -> String {
        let (a, b) = self.selection();
        self.chars[a..b].iter().collect()
    }

    /// Заменяет выделение (или вставляет в позицию курсора).
    pub fn insert(&mut self, text: &str) {
        let (a, b) = self.selection();
        let new: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        let end = a + new.len();
        self.chars.splice(a..b, new);
        self.cursor = end;
        self.anchor = end;
    }

    fn word_left(&self) -> usize {
        let mut i = self.cursor;
        while i > 0 && !self.chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && self.chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        i
    }

    pub fn backspace(&mut self, word: bool) {
        if self.cursor == self.anchor && self.cursor > 0 {
            self.anchor = if word { self.word_left() } else { self.cursor - 1 };
        }
        self.insert("");
    }

    pub fn delete(&mut self) {
        if self.cursor == self.anchor && self.cursor < self.chars.len() {
            self.anchor = self.cursor + 1;
        }
        self.insert("");
    }

    pub fn move_to(&mut self, pos: usize, select: bool) {
        self.cursor = pos.min(self.chars.len());
        if !select {
            self.anchor = self.cursor;
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.chars.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing() {
        let mut i = Input::default();
        i.insert("привет мир");
        i.backspace(false);
        assert_eq!(i.text(), "привет ми");
        i.backspace(true);
        assert_eq!(i.text(), "привет ");
        i.move_to(0, false);
        i.delete();
        assert_eq!(i.text(), "ривет ");
        i.select_all();
        i.insert("discord\r\n");
        assert_eq!(i.text(), "discord");
        i.move_to(3, false);
        i.move_to(7, true);
        assert_eq!(i.selected(), "cord");
    }
}
