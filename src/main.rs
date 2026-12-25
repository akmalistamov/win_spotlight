//! Dynamic Island для Windows: маленький островок вверху экрана.
#![windows_subsystem = "windows"]

mod drag;
mod gfx;
mod island;
mod media;
mod store;
mod system;

use gfx::{wide, Canvas};
use island::{FileRow, Hit, Island, Tab, Toast, HEIGHT, WIDTH};
use std::{cell::RefCell, collections::HashSet, path::PathBuf, ptr::null_mut, time::Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows_sys::Win32::System::DataExchange::AddClipboardFormatListener;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "dynamic_island_main";
const TRAY_MESSAGE: u32 = WM_APP + 1;
const TICK: usize = 1;
const CMD_AUTOSTART: usize = 1;
const CMD_EXIT: usize = 2;
const WM_DROP: u32 = 0x0233; // WM_DROPFILES

struct App {
    island: Island,
    media: media::Media,
    canvas: Canvas,
    scale: f32,
    ticks: u32,
    caps: bool,
    volume: Option<u32>,
    /// Где нажали кнопку мыши на файле: если увести дальше, начнётся перетаскивание.
    press: Option<(Hit, i32, i32)>,
    left_at: Option<Instant>,
    downloads: Option<PathBuf>,
    seen: HashSet<PathBuf>,
    growing: Vec<(PathBuf, u64)>,
    hidden: bool,
    dirty: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static ICON: std::cell::Cell<HICON> = const { std::cell::Cell::new(null_mut()) };
    static TASKBAR: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Выполняет действие над состоянием, если оно сейчас не занято.
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn file_row(path: PathBuf) -> FileRow {
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    unsafe {
        SHGetFileInfoW(
            wide(&path.to_string_lossy()).as_ptr(),
            FILE_ATTRIBUTE_NORMAL,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
    }
    let size = match std::fs::metadata(&path) {
        Ok(m) if m.is_dir() => "папка".into(),
        Ok(m) => store::size(m.len()),
        Err(_) => String::new(),
    };
    FileRow { name: store::name(&path), size, icon: info.hIcon, path }
}

fn drop_row(row: FileRow) {
    if !row.icon.is_null() {
        unsafe { DestroyIcon(row.icon) };
    }
}

impl App {
    fn add_file(&mut self, path: PathBuf) {
        if let Some(i) = self.island.files.iter().position(|f| f.path == path) {
            drop_row(self.island.files.remove(i));
        }
        self.island.files.insert(0, file_row(path));
        while self.island.files.len() > store::SHELF {
            if let Some(row) = self.island.files.pop() {
                drop_row(row);
            }
        }
        self.island.scroll = 0;
        self.dirty = true;
    }

    fn scan_downloads(&mut self, first: bool) {
        let Some(folder) = &self.downloads else { return };
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        let mut growing = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || store::is_partial(&store::name(&path)) || self.seen.contains(&path) {
                continue;
            }
            if first {
                self.seen.insert(path);
            } else if self.growing.iter().any(|(p, s)| *p == path && *s == meta.len() && *s > 0) {
                // размер перестал меняться: файл скачан
                self.seen.insert(path.clone());
                self.island.show_toast(Toast::Download(path));
                self.dirty = true;
            } else {
                growing.push((path, meta.len()));
            }
        }
        self.growing = growing;
    }

    /// Вызывается несколько раз в секунду: замечает изменения и решает, что показать.
    fn tick(&mut self, hwnd: HWND) {
        self.ticks = self.ticks.wrapping_add(1);

        let layout = system::layout();
        if layout != self.island.layout && layout.0 != "??" {
            self.island.layout = layout;
            self.island.show_toast(Toast::Layout(layout.0, layout.1));
            self.dirty = true;
        }
        let caps = system::caps_lock();
        if caps != self.caps {
            self.caps = caps;
            self.island.show_toast(Toast::Caps(caps));
            self.dirty = true;
        }
        let volume = system::volume();
        if volume != self.volume {
            if let (Some(_), Some(v)) = (self.volume, volume) {
                self.island.show_toast(Toast::Volume(v));
                self.dirty = true;
            }
            self.volume = volume;
        }
        if self.ticks % 6 == 0 {
            let mic = system::microphone_in_use();
            if mic != self.island.mic {
                self.island.mic = mic;
                if mic {
                    self.island.show_toast(Toast::Microphone);
                }
                self.dirty = true;
            }
            let mut now: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
            unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now) };
            let time = format!("{:02}:{:02}", now.wHour, now.wMinute);
            if time != self.island.time {
                self.island.time = time;
                self.dirty = true;
            }
            let hidden = system::fullscreen();
            if hidden != self.hidden {
                self.hidden = hidden;
                unsafe { ShowWindow(hwnd, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE }) };
            }
        }
        if self.ticks % 20 == 0 {
            self.scan_downloads(false);
        }
        let track = self.media.track();
        if track != self.island.track {
            self.island.track = track;
            self.dirty = true;
        }
        if self.island.toast.as_ref().is_some_and(|t| Instant::now() >= t.1) {
            self.island.toast = None;
            self.dirty = true;
        }
        self.follow_mouse(hwnd);
    }

    fn cursor(&self, hwnd: HWND) -> (f32, f32) {
        let mut p = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut p);
            ScreenToClient(hwnd, &mut p);
        }
        (p.x as f32 / self.scale, p.y as f32 / self.scale)
    }

    fn follow_mouse(&mut self, hwnd: HWND) {
        let (x, y) = self.cursor(hwnd);
        let hit = self.island.hit(x, y);
        let button = unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0;
        if hit != self.island.hover {
            self.island.hover = hit;
            self.dirty = true;
        }
        match hit {
            Some(Hit::Toast) => {}
            Some(Hit::Capsule) => {
                self.island.open = true;
                self.island.toast = None;
                self.island.scroll = 0;
                // несут файл мышью — сразу открываем полку
                self.island.tab = if button {
                    Tab::Shelf
                } else if self.island.track.as_ref().is_some_and(|t| t.playing) {
                    Tab::Music
                } else {
                    Tab::Shelf
                };
                self.left_at = None;
                self.dirty = true;
            }
            Some(_) => self.left_at = None,
            None if self.island.open && self.press.is_none() => {
                let since = *self.left_at.get_or_insert_with(Instant::now);
                if since.elapsed().as_millis() > 500 {
                    self.island.open = false;
                    self.left_at = None;
                    self.dirty = true;
                }
            }
            None => {}
        }
    }

    fn render(&mut self, hwnd: HWND) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        self.island.draw(&self.canvas);
        self.canvas.flush();
        unsafe {
            let size = SIZE { cx: self.canvas.width, cy: self.canvas.height };
            let origin = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(hwnd, null_mut(), std::ptr::null(), &size, self.canvas.dc, &origin, 0, &blend, ULW_ALPHA);
        }
    }
}



/// Нажатие уже не занято состоянием: перетаскивание само крутит цикл сообщений.
fn start_drag(hwnd: HWND, files: Vec<PathBuf>) {
    drag::drag_out(hwnd, &files);
    with(|a| {
        a.press = None;
        a.dirty = true;
    });
}

fn mouse_down(x: i32, y: i32) {
    with(|a| {
        let Some(hit) = a.island.hit(x as f32 / a.scale, y as f32 / a.scale) else { return };
        a.press = Some((hit, x, y));
    });
}

fn mouse_move(hwnd: HWND, x: i32, y: i32) {
    let files = with(|a| {
        let (hit, px, py) = a.press?;
        if (x - px).abs() + (y - py).abs() < 6 {
            return None;
        }
        match hit {
            Hit::File(i) => a.island.files.get(i).map(|f| vec![f.path.clone()]),
            Hit::DragAll => Some(a.island.files.iter().map(|f| f.path.clone()).collect()),
            _ => None,
        }
    })
    .flatten();
    if let Some(files) = files {
        start_drag(hwnd, files);
    }
}

fn mouse_up(hwnd: HWND) {
    let copy = with(|a| {
        let (hit, ..) = a.press.take()?;
        let mut copy = None;
        match hit {
            Hit::Tab(tab) => {
                a.island.tab = tab;
                a.island.scroll = 0;
            }
            Hit::Media(i) => a.media.send(Island::media_command(i)),
            Hit::Remove(i) if i < a.island.files.len() => drop_row(a.island.files.remove(i)),
            Hit::Clear => a.island.files.drain(..).for_each(drop_row),
            Hit::Clip(i) => {
                copy = a.island.clips.get(i).cloned();
                a.island.open = false;
                a.island.show_toast(Toast::Copied);
            }
            Hit::Toast => {
                if let Some((Toast::Download(path), _)) = a.island.toast.take() {
                    a.add_file(path);
                    a.island.open = true;
                    a.island.tab = Tab::Shelf;
                }
            }
            _ => {}
        }
        a.island.scroll = a.island.scroll.min(a.island.max_scroll());
        a.dirty = true;
        copy
    })
    .flatten();
    if let Some(text) = copy {
        system::write_clipboard(hwnd, &text);
    }
}

fn dropped(drop: HDROP) {
    let mut files = Vec::new();
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0).min(store::SHELF as u32);
        for i in 0..count {
            let mut buffer = [0u16; 1024];
            let len = DragQueryFileW(drop, i, buffer.as_mut_ptr(), buffer.len() as u32);
            files.push(PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize])));
        }
        DragFinish(drop);
    }
    with(|a| {
        // свой же файл, отпущенный обратно, порядок не меняет
        for path in files.into_iter().rev() {
            if !a.island.files.iter().any(|f| f.path == path) {
                a.add_file(path);
            }
        }
        a.island.open = true;
        a.island.tab = Tab::Shelf;
        a.dirty = true;
    });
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
        for (target, c) in data.szTip.iter_mut().zip(wide("Dynamic Island")) {
            *target = c;
        }
        Shell_NotifyIconW(action, &data);
    }
}

fn tray_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        let auto = system::autostart_enabled();
        AppendMenuW(menu, MF_STRING | if auto { MF_CHECKED } else { 0 }, CMD_AUTOSTART, wide("Запускать вместе с Windows").as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_EXIT, wide("Выход").as_ptr());
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, std::ptr::null());
        DestroyMenu(menu);
        match command as usize {
            CMD_AUTOSTART => system::set_autostart(!auto),
            CMD_EXIT => {
                DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = (lparam & 0xFFFF) as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_TIMER => {
            with(|a| {
                a.tick(hwnd);
                a.render(hwnd);
            });
            return 0;
        }
        WM_LBUTTONDOWN => mouse_down(x, y),
        WM_MOUSEMOVE if wparam & 1 != 0 => mouse_move(hwnd, x, y),
        WM_LBUTTONUP => mouse_up(hwnd),
        WM_MOUSEWHEEL => {
            let up = (wparam >> 16) as u16 as i16 > 0;
            with(|a| {
                let max = a.island.max_scroll();
                a.island.scroll = if up { a.island.scroll.saturating_sub(1) } else { (a.island.scroll + 1).min(max) };
                a.dirty = true;
            });
        }
        WM_DROP => dropped(wparam as HDROP),
        WM_CLIPBOARDUPDATE => {
            if let Some(text) = system::read_clipboard(hwnd) {
                with(|a| {
                    if store::push_clip(&mut a.island.clips, text) {
                        a.dirty = true;
                    }
                });
            }
        }
        // островок не забирает фокус у программы, в которой вы печатаете
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        TRAY_MESSAGE => {
            if matches!(lparam as u32, WM_RBUTTONUP | WM_LBUTTONUP) {
                tray_menu(hwnd);
            }
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
        }
        WM_DESTROY => {
            tray(hwnd, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ if msg != 0 && msg == TASKBAR.get() => tray(hwnd, NIM_ADD),
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    with(|a| a.render(hwnd));
    0
}

fn main() {
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, wide("Local\\dynamic_island_single_instance").as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        gfx::startup();

        let name = wide(CLASS);
        let mut class: WNDCLASSW = std::mem::zeroed();
        class.lpfnWndProc = Some(window_proc);
        class.hInstance = GetModuleHandleW(std::ptr::null());
        class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        class.lpszClassName = name.as_ptr();
        RegisterClassW(&class);

        let scale = GetDpiForSystem() as f32 / 96.0;
        let Some(canvas) = Canvas::new(WIDTH, HEIGHT, scale) else { return };
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_ACCEPTFILES,
            name.as_ptr(),
            wide("Dynamic Island").as_ptr(),
            WS_POPUP,
            (GetSystemMetrics(SM_CXSCREEN) - canvas.width) / 2,
            0,
            canvas.width,
            canvas.height,
            null_mut(),
            null_mut(),
            class.hInstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        ICON.set(Canvas::icon());
        TASKBAR.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));

        let mut app = App {
            island: Island::new(),
            media: media::Media::start(),
            canvas,
            scale,
            ticks: 5,
            caps: system::caps_lock(),
            volume: system::volume(),
            press: None,
            left_at: None,
            downloads: std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")),
            seen: HashSet::new(),
            growing: Vec::new(),
            hidden: false,
            dirty: true,
        };
        app.island.layout = system::layout();
        app.scan_downloads(true);
        app.tick(hwnd);
        app.island.toast = None;
        app.dirty = true;
        APP.set(Some(app));

        AddClipboardFormatListener(hwnd);
        tray(hwnd, NIM_ADD);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        with(|a| a.render(hwnd));
        SetTimer(hwnd, TICK, 100, None);
        if system::autostart_enabled() {
            system::set_autostart(true);
        }

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
