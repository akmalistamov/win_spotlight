//! Окно поиска: прозрачное окно, которое целиком рисуется самой программой.

use crate::apps::{self, App};
use crate::gfx::{wide, Canvas};
use crate::input::Input;
use crate::settings::Settings;
use crate::web;
use std::{cell::RefCell, os::windows::process::CommandExt, process::Command, ptr::null_mut, time::Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WIDTH: f32 = 555.0;
const HEIGHT: f32 = 290.0;
const CARD_X: f32 = 8.0;
const CARD_W: f32 = WIDTH - 16.0;
const HEADER: f32 = 46.0;
const ROW_H: f32 = 33.0;
const ROW_STEP: f32 = 35.0;
const ROWS_TOP: f32 = CARD_X + HEADER + 7.0;
const TEXT_X: f32 = 49.0;
const MENU_W: f32 = 199.0;
const MENU_H: f32 = 90.0;
const MENU_ITEMS: [&str; 3] = ["Запустить от админа", "Открыть путь файла", "Скопировать путь"];
const ANIM_TIMER: usize = 1;
const CARET_TIMER: usize = 2;
const ANIM_MS: f32 = 240.0;
const CF_UNICODETEXT: u32 = 13;

#[derive(Default)]
struct State {
    visible: bool,
    close_on_blur: bool,
    apps: Vec<App>,
    results: Vec<App>,
    input: Input,
    selected: usize,
    menu: bool,
    menu_hover: Option<usize>,
    caret_on: bool,
    scroll: f32,
    height: f32,
    from: f32,
    started: Option<Instant>,
    canvas: Option<Canvas>,
    surrogate: u16,
    engine: usize,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Что сделать после изменения состояния. Функции Windows, которые сами шлют окну
/// сообщения, вызываются только когда состояние уже не занято.
enum Action {
    None,
    Hide,
    Launch(String, bool),
    Reveal(String),
    Copy(String),
    Quit,
}

fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

fn card_height(results: usize) -> f32 {
    if results == 0 {
        HEADER
    } else {
        HEADER + results as f32 * ROW_STEP + 12.0
    }
}

fn menu_top(selected: usize) -> f32 {
    let row = ROWS_TOP + selected as f32 * ROW_STEP;
    if row + 29.0 + MENU_H <= HEIGHT {
        row + 29.0
    } else {
        row + 4.0 - MENU_H
    }
}

const MENU_X: f32 = WIDTH - MENU_W - 21.0;

pub fn set_close_on_blur(value: bool) {
    STATE.with_borrow_mut(|s| s.close_on_blur = value);
}

pub fn toggle(hwnd: HWND) {
    if unsafe { IsWindowVisible(hwnd) } != 0 {
        hide(hwnd);
    } else {
        show(hwnd);
    }
}

pub fn show(hwnd: HWND) {
    let scale = scale();
    STATE.with_borrow_mut(|s| {
        s.apps = apps::scan();
        s.engine = Settings::load().engine;
        s.results.clear();
        s.input.clear();
        s.selected = 0;
        s.menu = false;
        s.scroll = 0.0;
        s.caret_on = true;
        s.height = 0.0;
        s.from = 0.0;
        s.started = Some(Instant::now());
        s.canvas = Canvas::new(WIDTH, HEIGHT, scale);
        s.visible = true;
    });
    unsafe {
        let x = ((GetSystemMetrics(SM_CXSCREEN) - (WIDTH * scale) as i32) / 2).max(0);
        let y = (GetSystemMetrics(SM_CYSCREEN) / 3).max(60);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            (WIDTH * scale).round() as i32,
            (HEIGHT * scale).round() as i32,
            SWP_NOACTIVATE,
        );
        render(hwnd);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetTimer(hwnd, ANIM_TIMER, 10, None);
        SetTimer(hwnd, CARET_TIMER, 500, None);
    }
}

pub fn hide(hwnd: HWND) {
    let was_visible = STATE.with_borrow_mut(|s| std::mem::replace(&mut s.visible, false));
    if !was_visible {
        return;
    }
    unsafe {
        KillTimer(hwnd, ANIM_TIMER);
        KillTimer(hwnd, CARET_TIMER);
        ShowWindow(hwnd, SW_HIDE);
    }
    // пока окно скрыто, картинку и список программ не держим в памяти
    STATE.with_borrow_mut(|s| {
        s.canvas = None;
        s.apps = Vec::new();
        s.results = Vec::new();
    });
}

fn render(hwnd: HWND) {
    STATE.with_borrow_mut(|s| {
        let Some(c) = s.canvas.take() else { return };
        draw(&c, s);
        c.flush();
        unsafe {
            let size = SIZE { cx: c.width, cy: c.height };
            let origin = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(hwnd, null_mut(), std::ptr::null(), &size, c.dc, &origin, 0, &blend, ULW_ALPHA);
        }
        s.canvas = Some(c);
    });
}

fn draw(c: &Canvas, s: &mut State) {
    c.clear(0);
    let h = s.height;
    if h < 1.0 {
        return;
    }
    let y = CARD_X;
    c.shadow(CARD_X, y, CARD_W, h, 9.0);
    c.fill(CARD_X, y, CARD_W, h, 9.0, 0xF81C_1C1E);
    c.stroke(CARD_X, y, CARD_W, h, 9.0, 0xFF34_3438);
    c.clip(CARD_X, y, CARD_W, h);

    // лупа
    let cy = y + HEADER / 2.0;
    c.ellipse(24.0, cy - 7.0, 9.5, 9.5, 1.5, 0xFF8E_8E93);
    c.line(32.0, cy + 1.0, 36.5, cy + 6.0, 1.5, 0xFF8E_8E93);

    // поле ввода
    let right = if s.results.is_empty() { CARD_X + CARD_W - 14.0 } else { 395.0 };
    let width = right - TEXT_X;
    let caret = c.measure(&s.input.prefix(s.input.cursor), 14.0, false);
    if caret - s.scroll > width - 2.0 {
        s.scroll = caret - width + 2.0;
    }
    if caret < s.scroll {
        s.scroll = caret;
    }
    if s.input.is_empty() {
        s.scroll = 0.0;
        c.text("Поиск программ...", TEXT_X + 2.0, y, width, HEADER, 14.0, false, 0xFF7C_7C80);
    }
    c.clip(TEXT_X, y, width, HEADER.min(h));
    let (a, b) = s.input.selection();
    if a != b {
        let from = c.measure(&s.input.prefix(a), 14.0, false);
        let to = c.measure(&s.input.prefix(b), 14.0, false);
        c.fill(TEXT_X + from - s.scroll, cy - 10.0, to - from, 20.0, 2.0, 0xFF3A_3A3C);
    }
    c.text(&s.input.text(), TEXT_X - s.scroll, y, 10_000.0, HEADER, 14.0, false, 0xFFF2_F2F7);
    if s.caret_on {
        c.fill(TEXT_X + caret - s.scroll, cy - 9.0, 1.2, 18.0, 0.0, 0xFFF2_F2F7);
    }
    c.clip(CARD_X, y, CARD_W, h);

    if s.results.get(s.selected).is_some_and(|a| a.web.is_none()) {
        c.text("От админа", 401.0, y, 80.0, HEADER, 11.0, false, 0xFF8E_8E93);
        c.fill(470.0, cy - 9.0, 65.0, 18.0, 4.0, 0xFF2C_2C2E);
        c.stroke(470.0, cy - 9.0, 65.0, 18.0, 4.0, 0xFF3A_3A3C);
        let w = c.measure("Alt+Enter", 10.0, false);
        c.text("Alt+Enter", 470.0 + (65.0 - w) / 2.0, cy - 9.0, w + 2.0, 18.0, 10.0, false, 0xFFD1_D1D6);
    }
    if !s.results.is_empty() {
        c.fill(CARD_X, y + HEADER, CARD_W, 1.0, 0.0, 0xFF2C_2C2E);
    }

    for (i, app) in s.results.iter().enumerate() {
        let top = ROWS_TOP + i as f32 * ROW_STEP;
        let (x, w) = (CARD_X + 6.0, CARD_W - 12.0);
        let selected = i == s.selected;
        if selected {
            c.fill(x, top, w, ROW_H, 6.0, 0xFF2C_2C2E);
        }
        c.fill(x + 11.0, top + 8.0, 17.0, 17.0, 4.0, 0xFF3A_3A3C);
        if app.web.is_some() {
            // глобус
            c.ellipse(x + 14.5, top + 11.5, 10.0, 10.0, 1.0, 0xFFFF_FFFF);
            c.ellipse(x + 17.5, top + 11.5, 4.0, 10.0, 1.0, 0xFFFF_FFFF);
            c.line(x + 14.5, top + 16.5, x + 24.5, top + 16.5, 1.0, 0xFFFF_FFFF);
        } else {
            c.triangle(x + 17.0, top + 12.5, 6.0, 8.0, 0xFFFF_FFFF);
        }

        let name_x = x + 37.0;
        // у строки интернета справа оставляем место для подписи
        let limit = w - 37.0 - if app.web.is_some() { 130.0 } else { 40.0 };
        let name_w = c.measure(&app.name, 13.0, true).min(limit);
        c.text(&app.name, name_x, top, name_w + 1.0, ROW_H, 13.0, true, 0xFFF2_F2F7);
        let rest = if app.web.is_some() { 120.0 } else { limit - name_w - 5.0 };
        c.text(app.web.unwrap_or("— Приложение"), name_x + name_w + 5.0, top, rest, ROW_H, 12.0, false, 0xFF8E_8E93);

        if selected && app.web.is_none() {
            let bx = x + w - 30.0;
            let color = if s.menu { 0xFF48_484A } else { 0xFF3A_3A3C };
            c.fill(bx, top + 6.0, 21.0, 21.0, 10.5, color);
            for dot in 0..3 {
                c.fill(bx + 4.5 + dot as f32 * 4.75, top + 15.25, 2.5, 2.5, 1.25, 0xFFFF_FFFF);
            }
        }
    }
    c.unclip();

    if s.menu && !s.results.is_empty() {
        let top = menu_top(s.selected);
        c.shadow(MENU_X, top, MENU_W, MENU_H, 8.0);
        c.fill(MENU_X, top, MENU_W, MENU_H, 8.0, 0xFF25_2528);
        c.stroke(MENU_X, top, MENU_W, MENU_H, 8.0, 0xFF3F_3F44);
        for (i, label) in MENU_ITEMS.iter().enumerate() {
            let iy = top + 4.0 + i as f32 * 28.0;
            if s.menu_hover == Some(i) {
                c.fill(MENU_X + 4.0, iy, MENU_W - 8.0, 26.0, 5.0, 0xFF3A_3A3E);
            }
            c.text(label, MENU_X + 13.0, iy, MENU_W - 20.0, 26.0, 11.0, false, 0xFFF2_F2F7);
        }
    }
}

/// Запускает анимацию высоты карточки к новому значению.
fn animate(hwnd: HWND, s: &mut State) {
    s.from = s.height;
    s.started = Some(Instant::now());
    unsafe { SetTimer(hwnd, ANIM_TIMER, 10, None) };
}

fn text_changed(hwnd: HWND, s: &mut State) {
    let old = card_height(s.results.len());
    let query = s.input.text();
    s.results = apps::search(&s.apps, &query);
    // последняя строка всегда ведёт в интернет
    if let Some((label, url, is_site)) = web::row(&query, s.engine) {
        s.results.truncate(5);
        let mut row = App::new(&label, &url);
        row.web = Some(if is_site { "— Сайт" } else { "— в интернете" });
        s.results.push(row);
    }
    s.selected = 0;
    s.menu = false;
    if card_height(s.results.len()) != old {
        animate(hwnd, s);
    }
}

fn run_selected(s: &State, item: usize) -> Action {
    match s.results.get(s.selected) {
        Some(app) => match item {
            0 => Action::Launch(app.path.clone(), true),
            1 => Action::Reveal(app.path.clone()),
            _ => Action::Copy(app.path.clone()),
        },
        None => Action::None,
    }
}

fn key_down(hwnd: HWND, s: &mut State, key: u16) -> Action {
    let ctrl = unsafe { GetKeyState(VK_CONTROL as i32) } < 0 && unsafe { GetKeyState(VK_MENU as i32) } >= 0;
    let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
    s.caret_on = true;
    match key {
        VK_ESCAPE => {
            if s.menu {
                s.menu = false;
            } else {
                return Action::Hide;
            }
        }
        VK_DOWN if !s.results.is_empty() => {
            s.menu = false;
            s.selected = (s.selected + 1).min(s.results.len() - 1);
        }
        VK_UP => {
            s.menu = false;
            s.selected = s.selected.saturating_sub(1);
        }
        VK_RETURN => {
            if let Some(app) = s.results.get(s.selected) {
                return Action::Launch(app.path.clone(), false);
            }
        }
        VK_LEFT => {
            let pos = s.input.cursor.saturating_sub(1);
            s.input.move_to(pos, shift);
        }
        VK_RIGHT => s.input.move_to(s.input.cursor + 1, shift),
        VK_HOME => s.input.move_to(0, shift),
        VK_END => s.input.move_to(s.input.len(), shift),
        VK_BACK => {
            s.input.backspace(ctrl);
            text_changed(hwnd, s);
        }
        VK_DELETE => {
            s.input.delete();
            text_changed(hwnd, s);
        }
        // по коду клавиши, поэтому работает и в русской раскладке
        k if ctrl && k == b'Q' as u16 => return Action::Quit,
        k if ctrl && k == b'A' as u16 => s.input.select_all(),
        k if ctrl && k == b'C' as u16 => copy_text(hwnd, &s.input.selected()),
        k if ctrl && k == b'X' as u16 => {
            if !s.input.selected().is_empty() {
                copy_text(hwnd, &s.input.selected());
                s.input.insert("");
                text_changed(hwnd, s);
            }
        }
        k if ctrl && k == b'V' as u16 => {
            if let Some(text) = paste_text(hwnd) {
                s.input.insert(&text);
                text_changed(hwnd, s);
            }
        }
        _ => {}
    }
    Action::None
}

fn typed(hwnd: HWND, s: &mut State, unit: u16) {
    if (0xD800..0xDC00).contains(&unit) {
        s.surrogate = unit;
        return;
    }
    let units = if (0xDC00..0xE000).contains(&unit) { vec![s.surrogate, unit] } else { vec![unit] };
    let text = String::from_utf16_lossy(&units);
    if text.chars().all(|c| !c.is_control()) {
        s.input.insert(&text);
        s.caret_on = true;
        text_changed(hwnd, s);
    }
}

fn row_at(s: &State, x: f32, y: f32) -> Option<usize> {
    if x < CARD_X + 6.0 || x > CARD_X + CARD_W - 6.0 || y < ROWS_TOP || y > CARD_X + s.height {
        return None;
    }
    let i = ((y - ROWS_TOP) / ROW_STEP) as usize;
    (i < s.results.len() && y - ROWS_TOP - i as f32 * ROW_STEP <= ROW_H).then_some(i)
}

fn menu_item_at(s: &State, x: f32, y: f32) -> Option<usize> {
    let top = menu_top(s.selected);
    if !s.menu || x < MENU_X || x > MENU_X + MENU_W || y < top + 4.0 || y >= top + MENU_H - 4.0 {
        return None;
    }
    Some((((y - top - 4.0) / 28.0) as usize).min(2))
}

/// Возвращает true, если что-то изменилось и окно надо перерисовать.
fn mouse_move(s: &mut State, x: f32, y: f32) -> bool {
    let top = menu_top(s.selected);
    let over_menu = s.menu && x >= MENU_X && x <= MENU_X + MENU_W && y >= top && y <= top + MENU_H;
    let hover = menu_item_at(s, x, y);
    let mut changed = std::mem::replace(&mut s.menu_hover, hover) != hover;
    if !over_menu {
        if let Some(i) = row_at(s, x, y) {
            if i != s.selected {
                s.selected = i;
                s.menu = false;
                changed = true;
            }
        }
    }
    changed
}

fn click(s: &mut State, x: f32, y: f32) -> Action {
    if s.menu {
        if let Some(item) = menu_item_at(s, x, y) {
            s.menu = false;
            return run_selected(s, item);
        }
    }
    if let Some(i) = row_at(s, x, y) {
        s.selected = i;
        if x >= CARD_X + CARD_W - 44.0 && s.results[i].web.is_none() {
            s.menu = !s.menu;
            return Action::None;
        }
        return Action::Launch(s.results[i].path.clone(), false);
    }
    let inside = x >= CARD_X && x <= CARD_X + CARD_W && y >= CARD_X && y <= CARD_X + s.height;
    s.menu = false;
    if !inside && s.close_on_blur {
        return Action::Hide;
    }
    Action::None
}

fn copy_text(hwnd: HWND, text: &str) {
    if text.is_empty() {
        return;
    }
    let data = wide(text);
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return;
        }
        EmptyClipboard();
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        if !memory.is_null() {
            let target = GlobalLock(memory) as *mut u16;
            if !target.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
                GlobalUnlock(memory);
                SetClipboardData(CF_UNICODETEXT, memory);
            }
        }
        CloseClipboard();
    }
}

fn paste_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut result = None;
        let memory = GetClipboardData(CF_UNICODETEXT);
        if !memory.is_null() {
            let source = GlobalLock(memory) as *const u16;
            if !source.is_null() {
                let max = GlobalSize(memory) / 2;
                let mut len = 0;
                while len < max.min(500) && *source.add(len) != 0 {
                    len += 1;
                }
                result = Some(String::from_utf16_lossy(std::slice::from_raw_parts(source, len)));
                GlobalUnlock(memory);
            }
        }
        CloseClipboard();
        result
    }
}

fn launch(path: &str, as_admin: bool) {
    let verb = wide(if as_admin { "runas" } else { "open" });
    let file = wide(path);
    // ShellExecuteW может работать долго, поэтому в отдельном потоке
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
        if com >= 0 {
            CoUninitialize();
        }
    });
}

fn perform(hwnd: HWND, action: Action) {
    match action {
        Action::None => {
            render(hwnd);
            return;
        }
        Action::Hide => {}
        Action::Launch(path, admin) => launch(&path, admin),
        Action::Reveal(path) => {
            let _ = Command::new("explorer").raw_arg(format!("/select,\"{path}\"")).spawn();
        }
        Action::Copy(path) => copy_text(hwnd, &path),
        Action::Quit => {
            unsafe { PostMessageW(crate::main_window(), WM_CLOSE, 0, 0) };
        }
    }
    hide(hwnd);
}

/// Обрабатывает сообщения окна поиска; None — отдать их Windows.
pub fn message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let scale = scale();
    let x = (lparam & 0xFFFF) as i16 as f32 / scale;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32 / scale;
    let visible = STATE.with(|s| s.try_borrow().map(|s| s.visible).unwrap_or(false));
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN if visible => {
            let key = wparam as u16;
            if msg == WM_SYSKEYDOWN && key != VK_RETURN {
                return None; // Alt+F4 и прочее
            }
            let action = STATE.with_borrow_mut(|s| {
                if msg == WM_SYSKEYDOWN {
                    s.results
                        .get(s.selected)
                        .map_or(Action::None, |a| Action::Launch(a.path.clone(), a.web.is_none()))
                } else {
                    key_down(hwnd, s, key)
                }
            });
            perform(hwnd, action);
        }
        WM_CHAR if visible => {
            STATE.with_borrow_mut(|s| typed(hwnd, s, wparam as u16));
            render(hwnd);
        }
        // без этого Alt открывает системное меню и пищит
        WM_SYSCHAR if wparam != VK_F4 as usize => {}
        WM_SYSCOMMAND if (wparam & 0xFFF0) == SC_KEYMENU as usize => {}
        WM_MOUSEMOVE if visible => {
            if STATE.with_borrow_mut(|s| mouse_move(s, x, y)) {
                render(hwnd);
            }
        }
        WM_LBUTTONDOWN if visible => {
            let action = STATE.with_borrow_mut(|s| click(s, x, y));
            perform(hwnd, action);
        }
        WM_ACTIVATE if (wparam & 0xFFFF) as u32 == WA_INACTIVE => {
            // клик мимо окна; опрашивать фокус по таймеру не нужно
            let close = STATE.with(|s| s.try_borrow().map(|s| s.visible && s.close_on_blur).unwrap_or(false));
            if close {
                hide(hwnd);
            }
        }
        WM_TIMER if wparam == ANIM_TIMER => {
            STATE.with_borrow_mut(|s| {
                let Some(started) = s.started else { return };
                let t = (started.elapsed().as_secs_f32() * 1000.0 / ANIM_MS).min(1.0);
                // с лёгким «перелётом», как раньше
                let u = t - 1.0;
                let eased = 1.0 + u * u * (2.2 * u + 1.2);
                let target = card_height(s.results.len());
                s.height = (s.from + (target - s.from) * eased).clamp(0.0, HEIGHT - 16.0);
                if t >= 1.0 {
                    s.started = None;
                    unsafe { KillTimer(hwnd, ANIM_TIMER) };
                }
            });
            render(hwnd);
        }
        WM_TIMER if wparam == CARET_TIMER => {
            STATE.with_borrow_mut(|s| s.caret_on = !s.caret_on);
            render(hwnd);
        }
        _ => return None,
    }
    Some(0)
}
