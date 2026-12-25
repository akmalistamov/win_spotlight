//! Окно настроек. Создаётся только когда нужно и уничтожается при закрытии.

use crate::gfx::{wide, Canvas};
use crate::settings::{self, Settings, HOTKEYS};
use crate::web::ENGINES;
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "win_spotlight_settings";
const WIDTH: f32 = 340.0;
const HEIGHT: f32 = 428.0;
const KEYS_TOP: f32 = 42.0;
const STEP: f32 = 34.0;
const AUTOSTART_TOP: f32 = 254.0;
const BLUR_TOP: f32 = 288.0;
const ENGINE_TOP: f32 = 346.0;
const ITEMS: usize = 8 + ENGINES.len();

thread_local! {
    static WINDOW: Cell<HWND> = const { Cell::new(null_mut()) };
    static MESSAGE: Cell<&'static str> = const { Cell::new("") };
    static HOVER: Cell<i32> = const { Cell::new(-1) };
}

pub fn set_message(text: &'static str) {
    MESSAGE.set(text);
}

pub fn open(icon: HICON) {
    unsafe {
        let mut window = WINDOW.get();
        if window.is_null() || IsWindow(window) == 0 {
            let dpi = GetDpiForSystem();
            let scale = dpi as f32 / 96.0;
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
            let mut rect = RECT { left: 0, top: 0, right: (WIDTH * scale) as i32, bottom: (HEIGHT * scale) as i32 };
            AdjustWindowRectExForDpi(&mut rect, style, 0, 0, dpi);
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            window = CreateWindowExW(
                0,
                wide(CLASS).as_ptr(),
                wide("Win Spotlight — настройки").as_ptr(),
                style,
                (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
                (GetSystemMetrics(SM_CYSCREEN) - h) / 2,
                w,
                h,
                null_mut(),
                null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            SendMessageW(window, WM_SETICON, ICON_SMALL as usize, icon as isize);
            WINDOW.set(window);
        }
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
    }
}

/// Номер под мышью: 0..5 — клавиши, 6 — автозагрузка, 7 — клик мимо, 8..10 — поисковики.
fn item_at(x: f32, y: f32) -> i32 {
    for i in 0..ITEMS {
        let (left, top, width) = item_rect(i);
        if x >= left && x < left + width && y >= top && y < top + 30.0 {
            return i as i32;
        }
    }
    -1
}

/// Левый край, верх и ширина элемента.
fn item_rect(i: usize) -> (f32, f32, f32) {
    let full = WIDTH - 24.0;
    match i {
        0..=5 => (12.0, KEYS_TOP + i as f32 * STEP, full),
        6 => (12.0, AUTOSTART_TOP, full),
        7 => (12.0, BLUR_TOP, full),
        _ => (12.0 + (i - 8) as f32 * full / 3.0, ENGINE_TOP, full / 3.0),
    }
}

fn paint(hwnd: HWND) {
    let scale = unsafe { GetDpiForSystem() as f32 / 96.0 };
    let Some(c) = Canvas::new(WIDTH, HEIGHT, scale) else { return };
    let current = Settings::load();
    let active = crate::active_hotkey();
    c.clear(0xFF1C_1C1E);
    c.text("Горячая клавиша", 16.0, 14.0, 300.0, 22.0, 14.0, true, 0xFFF2_F2F7);
    c.text("Поиск в интернете", 16.0, 323.0, 300.0, 20.0, 14.0, true, 0xFFF2_F2F7);
    for i in 0..ITEMS {
        let (left, top, width) = item_rect(i);
        if HOVER.get() == i as i32 {
            c.fill(left, top, width, 30.0, 6.0, 0xFF2C_2C2E);
        }
        let (label, checked) = match i {
            6 => ("Запускать вместе с Windows", settings::autostart_enabled()),
            7 => ("Закрывать поиск по клику мимо", current.close_on_blur),
            0..=5 => (HOTKEYS[i].0, active == Some(i)),
            _ => (ENGINES[i - 8].0, current.engine == i - 8),
        };
        if checked {
            c.fill(left + 12.0, top + 8.0, 14.0, 14.0, 4.0, 0xFF0A_84FF);
        }
        c.stroke(left + 12.0, top + 8.0, 14.0, 14.0, 4.0, 0xFF6C_6C70);
        c.text(label, left + 36.0, top, width - 38.0, 30.0, 13.0, false, 0xFFF2_F2F7);
    }
    c.fill(16.0, 249.0, WIDTH - 32.0, 1.0, 0.0, 0xFF3A_3A3C);
    // сообщение в две строки
    let message = MESSAGE.get();
    let (first, second) = message.split_once('\n').unwrap_or((message, ""));
    c.text(first, 16.0, 384.0, WIDTH - 24.0, 18.0, 12.0, false, 0xFFFF_9F0A);
    c.text(second, 16.0, 402.0, WIDTH - 24.0, 18.0, 12.0, false, 0xFFFF_9F0A);
    c.flush();
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        BitBlt(dc, 0, 0, c.width, c.height, c.dc, 0, 0, SRCCOPY);
        EndPaint(hwnd, &ps);
    }
}

fn click(item: i32) {
    let mut new = Settings::load();
    MESSAGE.set("");
    match item {
        0..=5 => {
            if !crate::change_hotkey(item as usize) {
                MESSAGE.set("Эта клавиша занята\nдругой программой.");
                return;
            }
            new.hotkey = item as usize;
        }
        6 => {
            if !settings::set_autostart(!settings::autostart_enabled()) {
                MESSAGE.set("Не удалось изменить\nавтозагрузку.");
            }
            return;
        }
        7 => {
            new.close_on_blur = !new.close_on_blur;
            crate::search::set_close_on_blur(new.close_on_blur);
        }
        8..=10 => new.engine = item as usize - 8,
        _ => return,
    }
    if new.save().is_err() {
        MESSAGE.set("Не удалось сохранить настройки.");
    }
}

pub unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let scale = GetDpiForSystem() as f32 / 96.0;
    let x = (lparam & 0xFFFF) as i16 as f32 / scale;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32 / scale;
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            let item = item_at(x, y);
            if HOVER.replace(item) != item {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
        WM_LBUTTONUP => {
            click(item_at(x, y));
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    0
}
