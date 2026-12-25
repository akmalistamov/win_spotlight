//! Win Spotlight на чистом Win32: поиск программ по горячей клавише.
#![windows_subsystem = "windows"]

mod apps;
mod gfx;
mod input;
mod prefs;
mod search;
mod settings;
mod web;

use gfx::{wide, Canvas};
use settings::Settings;
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "win_spotlight_main";
const HOTKEY_ID: i32 = 1;
const TRAY_MESSAGE: u32 = WM_APP + 1;
const CMD_OPEN: usize = 1;
const CMD_SETTINGS: usize = 2;
const CMD_EXIT: usize = 3;

thread_local! {
    static MAIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static ICON: Cell<HICON> = const { Cell::new(null_mut()) };
    static HOTKEY: Cell<Option<usize>> = const { Cell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

pub fn main_window() -> HWND {
    MAIN.get()
}

pub fn active_hotkey() -> Option<usize> {
    HOTKEY.get()
}

fn register(hwnd: HWND, index: usize) -> bool {
    let (_, modifiers, key) = settings::HOTKEYS[index];
    unsafe { RegisterHotKey(hwnd, HOTKEY_ID, modifiers | MOD_NOREPEAT, key as u32) != 0 }
}

/// Переключает горячую клавишу; если новая занята, остаётся старая.
pub fn change_hotkey(index: usize) -> bool {
    let hwnd = main_window();
    let old = HOTKEY.get();
    if old == Some(index) {
        return true;
    }
    if old.is_some() {
        unsafe { UnregisterHotKey(hwnd, HOTKEY_ID) };
    }
    if register(hwnd, index) {
        HOTKEY.set(Some(index));
        return true;
    }
    HOTKEY.set(old.filter(|&i| register(hwnd, i)));
    false
}

fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) {
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY_MESSAGE;
        data.hIcon = ICON.get();
        for (target, c) in data.szTip.iter_mut().zip(wide("Win Spotlight запущен")) {
            *target = c;
        }
        Shell_NotifyIconW(action, &data);
    }
}

fn tray_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, CMD_OPEN, wide("Открыть поиск").as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_SETTINGS, wide("Настройки").as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_EXIT, wide("Выход").as_ptr());
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, std::ptr::null());
        DestroyMenu(menu);
        match command as usize {
            CMD_OPEN => search::show(hwnd),
            CMD_SETTINGS => prefs::open(ICON.get()),
            CMD_EXIT => {
                DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => search::toggle(hwnd),
        TRAY_MESSAGE => match lparam as u32 {
            WM_LBUTTONUP => search::show(hwnd),
            WM_RBUTTONUP => tray_menu(hwnd),
            _ => {}
        },
        WM_CLOSE => {
            DestroyWindow(hwnd);
        }
        WM_DESTROY => {
            tray(hwnd, NIM_DELETE);
            PostQuitMessage(0);
        }
        // проводник перезапустился: возвращаем значок
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => tray(hwnd, NIM_ADD),
        _ => {
            return search::message(hwnd, msg, wparam, lparam)
                .unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
        }
    }
    0
}

fn register_class(name: &str, procedure: WNDPROC) {
    unsafe {
        let name = wide(name);
        let mut class: WNDCLASSW = std::mem::zeroed();
        class.lpfnWndProc = procedure;
        class.hInstance = GetModuleHandleW(std::ptr::null());
        class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        class.lpszClassName = name.as_ptr();
        RegisterClassW(&class);
    }
}

fn main() {
    unsafe {
        // мьютекс с тем же именем, что и в прежней версии: две сразу не запустятся
        let name = wide("Local\\win_spotlight_single_instance");
        let mutex = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        gfx::startup();

        register_class(CLASS, Some(window_proc));
        register_class(prefs::CLASS, Some(prefs::window_proc));
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            wide(CLASS).as_ptr(),
            wide("Win Spotlight").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        MAIN.set(hwnd);
        ICON.set(Canvas::icon());
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        tray(hwnd, NIM_ADD);

        let saved = Settings::load();
        search::set_close_on_blur(saved.close_on_blur);
        HOTKEY.set([saved.hotkey, 0, 2].into_iter().find(|&i| register(hwnd, i)));
        // если программу переместили, обновляем путь в автозагрузке
        if settings::autostart_enabled() {
            settings::set_autostart(true);
        }
        if HOTKEY.get() != Some(saved.hotkey) {
            prefs::set_message("Выбранная клавиша занята\nдругой программой.");
        }
        if HOTKEY.get().is_none() {
            prefs::open(ICON.get());
        }

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
