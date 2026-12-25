//! Состояние островка, его рисование и реакция на мышь.

use crate::gfx::Canvas;
use crate::media::{Command, Track};
use crate::store;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

pub const WIDTH: f32 = 560.0;
pub const HEIGHT: f32 = 340.0;
const CAP_W: f32 = 320.0;
const CAP_H: f32 = 34.0;
const CARD_W: f32 = 460.0;
const CARD_X: f32 = (WIDTH - CARD_W) / 2.0;
const HEADER: f32 = 44.0;
const ROW: f32 = 35.0;
pub const VISIBLE: usize = 6;

const BG: u32 = 0xFF1C_1C1E;
const BORDER: u32 = 0xFF34_3438;
const TEXT: u32 = 0xFFF2_F2F7;
const MUTED: u32 = 0xFF8E_8E93;
const CHIP: u32 = 0xFF3A_3A3C;
const HOVER: u32 = 0xFF2C_2C2E;
const BLUE: u32 = 0xFF0A_84FF;
const ORANGE: u32 = 0xFFFF_9F0A;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Music,
    Shelf,
    Clips,
}

#[derive(Clone, PartialEq)]
pub enum Toast {
    Layout(&'static str, &'static str),
    Caps(bool),
    Microphone,
    Volume(u32),
    Download(PathBuf),
    Copied,
}

pub struct FileRow {
    pub path: PathBuf,
    pub name: String,
    pub size: String,
    pub icon: HICON,
}

pub struct Island {
    pub open: bool,
    pub tab: Tab,
    pub toast: Option<(Toast, Instant)>,
    pub layout: (&'static str, &'static str),
    pub time: String,
    pub track: Option<Track>,
    pub mic: bool,
    pub clips: Vec<String>,
    pub files: Vec<FileRow>,
    pub scroll: usize,
    pub hover: Option<Hit>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Capsule,
    Tab(Tab),
    Media(u8),
    File(usize),
    Remove(usize),
    DragAll,
    Clear,
    Clip(usize),
    Toast,
    Card,
}

fn inside(x: f32, y: f32, left: f32, top: f32, w: f32, h: f32) -> bool {
    x >= left && x < left + w && y >= top && y < top + h
}

impl Island {
    pub fn new() -> Self {
        Island {
            open: false,
            tab: Tab::Music,
            toast: None,
            layout: ("EN", "English"),
            time: String::new(),
            track: None,
            mic: false,
            clips: Vec::new(),
            files: Vec::new(),
            scroll: 0,
            hover: None,
        }
    }

    pub fn show_toast(&mut self, toast: Toast) {
        let seconds = match toast {
            Toast::Download(_) => 4.0,
            _ => 1.6,
        };
        self.toast = Some((toast, Instant::now() + Duration::from_secs_f32(seconds)));
    }

    fn rows(&self) -> usize {
        match self.tab {
            Tab::Shelf => self.files.len().min(VISIBLE),
            Tab::Clips => self.clips.len().min(VISIBLE),
            Tab::Music => 0,
        }
    }

    fn card_height(&self) -> f32 {
        HEADER
            + match self.tab {
                Tab::Music => 100.0,
                Tab::Shelf => self.rows() as f32 * ROW + 48.0,
                Tab::Clips => (self.rows() as f32 * ROW).max(ROW) + 10.0,
            }
    }

    pub fn max_scroll(&self) -> usize {
        match self.tab {
            Tab::Shelf => self.files.len().saturating_sub(VISIBLE),
            Tab::Clips => self.clips.len().saturating_sub(VISIBLE),
            Tab::Music => 0,
        }
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if !self.open {
            let w = CAP_W;
            let left = (WIDTH - w) / 2.0;
            return inside(x, y, left, 0.0, w, CAP_H).then_some(match self.toast {
                Some((Toast::Download(_), _)) => Hit::Toast,
                _ => Hit::Capsule,
            });
        }
        if !inside(x, y, CARD_X, 0.0, CARD_W, self.card_height()) {
            return None;
        }
        if y < HEADER {
            for (i, tab) in [Tab::Music, Tab::Shelf, Tab::Clips].into_iter().enumerate() {
                if inside(x, y, CARD_X + 10.0 + i as f32 * 74.0, 10.0, 70.0, 25.0) {
                    return Some(Hit::Tab(tab));
                }
            }
            return Some(Hit::Card);
        }
        match self.tab {
            Tab::Music => {
                for i in 0..3u8 {
                    if inside(x, y, CARD_X + CARD_W - 130.0 + i as f32 * 38.0, HEADER + 22.0, 36.0, 36.0) {
                        return Some(Hit::Media(i));
                    }
                }
            }
            Tab::Shelf | Tab::Clips => {
                let row = ((y - HEADER - 5.0) / ROW) as usize;
                if y >= HEADER + 5.0 && row < self.rows() {
                    let index = row + self.scroll;
                    return Some(match self.tab {
                        Tab::Clips => Hit::Clip(index),
                        _ if x > CARD_X + CARD_W - 40.0 => Hit::Remove(index),
                        _ => Hit::File(index),
                    });
                }
                let bottom = HEADER + self.rows() as f32 * ROW + 10.0;
                if self.tab == Tab::Shelf && !self.files.is_empty() && y >= bottom {
                    return Some(if x > CARD_X + CARD_W - 110.0 { Hit::Clear } else { Hit::DragAll });
                }
            }
        }
        Some(Hit::Card)
    }

    pub fn media_command(index: u8) -> Command {
        match index {
            0 => Command::Previous,
            1 => Command::Toggle,
            _ => Command::Next,
        }
    }

    pub fn draw(&self, c: &Canvas) {
        c.clear(0);
        if self.open {
            self.draw_card(c);
        } else {
            self.draw_capsule(c);
        }
    }

    /// Карточка, прижатая к верху экрана: сверху углы прямые.
    fn panel(c: &Canvas, x: f32, w: f32, h: f32) {
        c.shadow(x, -12.0, w, h + 12.0, 12.0);
        c.fill(x, -12.0, w, h + 12.0, 12.0, BG);
        c.stroke(x, -12.0, w, h + 12.0, 12.0, BORDER);
    }

    fn chip(c: &Canvas, x: f32, y: f32, color: u32, label: &str) {
        c.fill(x, y, 17.0, 17.0, 4.0, color);
        let w = c.measure(label, 9.0, true);
        c.text(label, x + (17.0 - w) / 2.0, y, w + 2.0, 17.0, 9.0, true, TEXT);
    }

    fn mic_icon(c: &Canvas, x: f32, y: f32, color: u32) {
        c.fill(x + 4.5, y, 6.0, 10.0, 3.0, color);
        c.ellipse(x + 3.0, y + 3.0, 9.0, 9.0, 1.3, color);
        c.line(x + 7.5, y + 12.0, x + 7.5, y + 15.0, 1.3, color);
        c.line(x + 4.5, y + 15.0, x + 10.5, y + 15.0, 1.3, color);
    }

    fn play_icon(c: &Canvas, x: f32, y: f32, playing: bool, color: u32) {
        if playing {
            c.fill(x + 1.0, y, 3.0, 10.0, 1.0, color);
            c.fill(x + 6.0, y, 3.0, 10.0, 1.0, color);
        } else {
            c.triangle(x + 1.0, y, 9.0, 10.0, color);
        }
    }

    fn draw_capsule(&self, c: &Canvas) {
        let left = (WIDTH - CAP_W) / 2.0;
        Self::panel(c, left, CAP_W, CAP_H);
        let (x, y) = (left + 12.0, 8.0);
        let right = left + CAP_W - 12.0;
        let label = |text: &str, value: &str, color: u32| {
            c.text(text, x + 27.0, 0.0, 190.0, CAP_H, 12.0, true, TEXT);
            let w = c.measure(value, 12.0, false);
            c.text(value, right - w, 0.0, w + 2.0, CAP_H, 12.0, false, color);
        };
        match self.toast.as_ref().map(|t| &t.0) {
            Some(Toast::Layout(code, name)) => {
                Self::chip(c, x, y, CHIP, code);
                label(name, code, MUTED);
            }
            Some(Toast::Caps(on)) => {
                Self::chip(c, x, y, if *on { BLUE } else { CHIP }, if *on { "A" } else { "a" });
                label("Caps Lock", if *on { "ВКЛ" } else { "ВЫКЛ" }, if *on { BLUE } else { MUTED });
            }
            Some(Toast::Microphone) => {
                Self::mic_icon(c, x + 1.0, y + 1.0, ORANGE);
                label("Микрофон", "ВКЛ", ORANGE);
            }
            Some(Toast::Volume(v)) => {
                c.fill(x, 14.0, 5.0, 7.0, 1.0, TEXT);
                c.triangle(x + 11.0, 11.0, -7.0, 13.0, TEXT);
                c.fill(x + 24.0, 15.0, 215.0, 4.0, 2.0, CHIP);
                c.fill(x + 24.0, 15.0, 2.15 * *v as f32, 4.0, 2.0, BLUE);
                let value = format!("{v}%");
                let w = c.measure(&value, 12.0, false);
                c.text(&value, right - w, 0.0, w + 2.0, CAP_H, 12.0, false, TEXT);
            }
            Some(Toast::Download(path)) => {
                Self::chip(c, x, y, CHIP, "↓");
                c.text(&store::name(path), x + 27.0, 0.0, 180.0, CAP_H, 12.0, true, TEXT);
                let hint = "на полку";
                let w = c.measure(hint, 10.0, false);
                c.fill(right - w - 12.0, 8.0, w + 12.0, 18.0, 4.0, HOVER);
                c.text(hint, right - w - 6.0, 8.0, w + 2.0, 18.0, 10.0, false, TEXT);
            }
            Some(Toast::Copied) => {
                Self::chip(c, x, y, CHIP, "✓");
                label("Скопировано", "", MUTED);
            }
            None => {
                // раскладка справа, перед ней время, слева то, что играет
                let code = self.layout.0;
                let cw = c.measure(code, 10.0, true);
                let badge = right - cw - 12.0;
                c.fill(badge, 8.0, cw + 12.0, 18.0, 4.0, HOVER);
                c.stroke(badge, 8.0, cw + 12.0, 18.0, 4.0, CHIP);
                c.text(code, badge + 6.0, 8.0, cw + 2.0, 18.0, 10.0, true, TEXT);
                let tw = c.measure(&self.time, 12.0, true);
                let time_x = badge - tw - 10.0;
                c.text(&self.time, time_x, 0.0, tw + 2.0, CAP_H, 12.0, true, TEXT);
                if let Some(track) = &self.track {
                    c.fill(x, y, 17.0, 17.0, 4.0, CHIP);
                    Self::play_icon(c, x + 3.5, y + 3.5, track.playing, TEXT);
                    c.text(&track.title, x + 26.0, 0.0, time_x - x - 36.0, CAP_H, 12.0, false, TEXT);
                }
            }
        }
        // пока микрофон занят, рядом отдельный квадрат со значком
        if self.mic {
            let mx = left + CAP_W + 6.0;
            c.shadow(mx, 0.0, CAP_H, CAP_H, 10.0);
            c.fill(mx, 0.0, CAP_H, CAP_H, 10.0, BG);
            c.stroke(mx, 0.0, CAP_H, CAP_H, 10.0, BORDER);
            Self::mic_icon(c, mx + 9.5, 9.0, ORANGE);
        }
    }

    fn draw_card(&self, c: &Canvas) {
        let h = self.card_height();
        Self::panel(c, CARD_X, CARD_W, h);
        for (i, (tab, name)) in [(Tab::Music, "Музыка"), (Tab::Shelf, "Полка"), (Tab::Clips, "Буфер")].into_iter().enumerate() {
            let x = CARD_X + 10.0 + i as f32 * 74.0;
            if self.tab == tab {
                c.fill(x, 10.0, 70.0, 25.0, 6.0, HOVER);
            }
            let w = c.measure(name, 12.0, self.tab == tab);
            let color = if self.tab == tab { TEXT } else { MUTED };
            c.text(name, x + (70.0 - w) / 2.0, 10.0, w + 2.0, 25.0, 12.0, self.tab == tab, color);
        }
        let status = if self.mic { format!("● {} · {}", self.time, self.layout.0) } else { format!("{} · {}", self.time, self.layout.0) };
        let w = c.measure(&status, 11.0, false);
        let color = if self.mic { ORANGE } else { MUTED };
        c.text(&status, CARD_X + CARD_W - 12.0 - w, 0.0, w + 2.0, HEADER, 11.0, false, color);
        c.fill(CARD_X, HEADER, CARD_W, 1.0, 0.0, HOVER);

        match self.tab {
            Tab::Music => self.draw_music(c),
            Tab::Shelf => self.draw_shelf(c),
            Tab::Clips => self.draw_clips(c),
        }
    }

    fn draw_music(&self, c: &Canvas) {
        let y = HEADER + 14.0;
        let Some(track) = &self.track else {
            c.text("Сейчас ничего не играет", CARD_X + 16.0, HEADER, 300.0, 100.0, 12.0, false, MUTED);
            return;
        };
        c.fill(CARD_X + 14.0, y, 54.0, 54.0, 8.0, CHIP);
        c.triangle(CARD_X + 34.0, y + 18.0, 16.0, 18.0, MUTED);
        c.text(&track.title, CARD_X + 80.0, y + 6.0, 238.0, 22.0, 14.0, true, TEXT);
        c.text(&track.artist, CARD_X + 80.0, y + 30.0, 238.0, 20.0, 12.0, false, MUTED);
        for i in 0..3u8 {
            let x = CARD_X + CARD_W - 130.0 + i as f32 * 38.0;
            let top = HEADER + 22.0;
            if self.hover == Some(Hit::Media(i)) {
                c.fill(x, top, 36.0, 36.0, 8.0, HOVER);
            }
            match i {
                0 => {
                    c.fill(x + 11.0, top + 12.0, 2.5, 12.0, 1.0, TEXT);
                    c.triangle(x + 25.0, top + 12.0, -11.0, 12.0, TEXT);
                }
                1 => Self::play_icon(c, x + 13.0, top + 13.0, track.playing, TEXT),
                _ => {
                    c.triangle(x + 11.0, top + 12.0, 11.0, 12.0, TEXT);
                    c.fill(x + 22.5, top + 12.0, 2.5, 12.0, 1.0, TEXT);
                }
            }
        }
        c.fill(CARD_X + 14.0, y + 68.0, CARD_W - 28.0, 4.0, 2.0, CHIP);
        c.fill(CARD_X + 14.0, y + 68.0, (CARD_W - 28.0) * track.progress, 4.0, 2.0, BLUE);
    }

    fn draw_shelf(&self, c: &Canvas) {
        for (row, file) in self.files.iter().skip(self.scroll).take(VISIBLE).enumerate() {
            let index = row + self.scroll;
            let top = HEADER + 5.0 + row as f32 * ROW;
            let over = matches!(self.hover, Some(Hit::File(i) | Hit::Remove(i)) if i == index);
            if over {
                c.fill(CARD_X + 6.0, top, CARD_W - 12.0, 33.0, 6.0, HOVER);
            }
            c.draw_icon(file.icon, CARD_X + 16.0, top + 7.0, 19.0);
            c.text(&file.name, CARD_X + 45.0, top, 290.0, 33.0, 12.0, true, TEXT);
            c.text(&file.size, CARD_X + 345.0, top, 70.0, 33.0, 11.0, false, MUTED);
            if over {
                c.text("✕", CARD_X + CARD_W - 30.0, top, 16.0, 33.0, 12.0, false, MUTED);
            }
        }
        let y = HEADER + self.rows() as f32 * ROW + 10.0;
        c.stroke(CARD_X + 6.0, y, CARD_W - 12.0, 32.0, 6.0, 0xFF48_484A);
        let hint = if self.files.is_empty() { "Перетащите сюда файлы" } else { "Тяните отсюда все файлы сразу" };
        c.text(hint, CARD_X + 18.0, y, 300.0, 32.0, 11.0, false, MUTED);
        if !self.files.is_empty() {
            c.text("Очистить", CARD_X + CARD_W - 80.0, y, 70.0, 32.0, 11.0, false, TEXT);
        }
    }

    fn draw_clips(&self, c: &Canvas) {
        if self.clips.is_empty() {
            c.text("Скопируйте что-нибудь, и текст появится здесь", CARD_X + 16.0, HEADER + 5.0, 420.0, 33.0, 12.0, false, MUTED);
        }
        for (row, clip) in self.clips.iter().skip(self.scroll).take(VISIBLE).enumerate() {
            let top = HEADER + 5.0 + row as f32 * ROW;
            if self.hover == Some(Hit::Clip(row + self.scroll)) {
                c.fill(CARD_X + 6.0, top, CARD_W - 12.0, 33.0, 6.0, HOVER);
            }
            c.fill(CARD_X + 16.0, top + 8.0, 17.0, 17.0, 4.0, CHIP);
            for line in 0..3 {
                c.fill(CARD_X + 20.0, top + 12.0 + line as f32 * 4.0, 9.0, 1.2, 0.0, TEXT);
            }
            let text: String = clip.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
            c.text(&text, CARD_X + 45.0, top, CARD_W - 60.0, 33.0, 12.0, false, TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits() {
        let mut i = Island::new();
        assert_eq!(i.hit(280.0, 10.0), Some(Hit::Capsule));
        assert_eq!(i.hit(10.0, 10.0), None);
        i.open = true;
        assert_eq!(i.hit(CARD_X + 90.0, 20.0), Some(Hit::Tab(Tab::Shelf)));
        i.tab = Tab::Clips;
        i.clips = (0..9).map(|n| n.to_string()).collect();
        i.scroll = 2;
        assert_eq!(i.hit(280.0, HEADER + 6.0 + ROW), Some(Hit::Clip(3)));
        assert!(i.card_height() < HEIGHT - 12.0);
    }
}
