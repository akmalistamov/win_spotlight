#![windows_subsystem = "windows"]

mod settings;

use arboard::Clipboard;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use slint::{ModelRc, PhysicalPosition, SharedString, Timer, TimerMode, VecModel};
use settings::{Settings, HOTKEYS};
use std::{
    cell::{Cell, RefCell},
    env,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::Duration,
};
use walkdir::WalkDir;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::{
    Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE},
    Threading::CreateMutexW,
};
use windows_sys::Win32::UI::{
    Shell::ShellExecuteW,
    WindowsAndMessaging::{
        GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, SetForegroundWindow,
        SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNORMAL,
    },
};

slint::include_modules!();

#[derive(Clone)]
struct InstalledApp {
    name: String,
    name_lower: String,
    path: String,
}

fn scan_apps() -> Vec<InstalledApp> {
    let mut paths = vec![PathBuf::from(
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
    )];
    if let Ok(appdata) = env::var("APPDATA") {
        paths.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    let mut apps = Vec::new();
    for root in paths {
        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("lnk") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    apps.push(InstalledApp {
                        name: stem.to_string(),
                        name_lower: stem.to_lowercase(),
                        path: path.to_string_lossy().to_string(),
                    });
                }
            }
        }
    }
    apps.sort_by(|a, b| a.name_lower.cmp(&b.name_lower));
    apps.dedup_by(|a, b| a.name_lower == b.name_lower);
    apps
}

/// Сначала названия, начинающиеся с запроса, затем совпадения с начала слова, затем остальные.
fn search_apps(apps: &[InstalledApp], q: &str) -> Vec<AppItem> {
    let mut found: Vec<(u8, &InstalledApp)> = apps
        .iter()
        .filter_map(|app| {
            let rank = if app.name_lower.starts_with(q) {
                0
            } else if app
                .name_lower
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word.starts_with(q))
            {
                1
            } else if app.name_lower.contains(q) {
                2
            } else {
                return None;
            };
            Some((rank, app))
        })
        .collect();
    // сортировка стабильная: внутри группы остаётся алфавитный порядок
    found.sort_by_key(|(rank, _)| *rank);

    found
        .into_iter()
        .take(6)
        .map(|(_, app)| AppItem {
            name: SharedString::from(&app.name),
            path: SharedString::from(&app.path),
        })
        .collect()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn launch(path: &str, as_admin: bool) {
    let verb = wide(if as_admin { "runas" } else { "open" });
    let file = wide(path);
    // ShellExecuteW может работать долго, поэтому не держим им окно
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if com >= 0 {
            CoUninitialize();
        }
    });
}

/// Принадлежит ли активное окно нашему процессу.
fn is_foreground() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

/// Именованный мьютекс есть, пока жив первый экземпляр программы.
fn already_running() -> bool {
    let name = wide("Local\\win_spotlight_single_instance");
    // дескриптор не закрываем: Windows освободит его при выходе
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    !handle.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS
}

/// Делает окно активным, чтобы можно было сразу печатать.
fn focus_window(ui: &AppWindow) {
    let handle = ui.window().window_handle();
    if let Ok(handle) = handle.window_handle() {
        if let RawWindowHandle::Win32(win32) = handle.as_raw() {
            unsafe { SetForegroundWindow(win32.hwnd.get() as _) };
        }
    }
    ui.invoke_focus_input();
}

fn center_window(ui: &AppWindow) {
    let scale = ui.window().scale_factor();
    let win_w = (555.0 * scale) as i32;
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };

    let x = ((screen_w - win_w) / 2).max(0);
    let y = (screen_h / 3).max(60);
    ui.window().set_position(PhysicalPosition::new(x, y));
}

fn hide_with_reset(ui: &AppWindow) {
    ui.set_menu_open(false);
    ui.set_is_opened(false);
    let _ = ui.hide();
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if already_running() {
        return Ok(());
    }

    let apps = Rc::new(RefCell::new(scan_apps()));
    let ui = AppWindow::new()?;
    center_window(&ui);

    let settings = Rc::new(Cell::new(Settings::load()));
    let hotkey_manager = Rc::new(GlobalHotKeyManager::new()?);
    // сохранённая клавиша, а если она занята — Alt+Space или Shift+Space
    let active_hotkey = Rc::new(Cell::new(
        [settings.get().hotkey, 0, 2]
            .into_iter()
            .find(|&i| hotkey_manager.register(settings::hotkey(i)).is_ok()),
    ));
    // если программу переместили, обновляем путь в автозагрузке
    if settings::autostart_enabled() {
        settings::set_autostart(true);
    }

    let ui_weak = ui.as_weak();
    let apps_clone = apps.clone();
    ui.on_search_changed(move |query| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            ui.set_results(ModelRc::default());
            return;
        }

        let filtered = search_apps(&apps_clone.borrow(), &q);

        ui.set_results(ModelRc::new(VecModel::from(filtered)));
    });

    let ui_weak = ui.as_weak();
    ui.on_launch_app(move |path, as_admin| {
        launch(path.as_str(), as_admin);
        if let Some(ui) = ui_weak.upgrade() {
            hide_with_reset(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_open_location(move |path| {
        let _ = Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path))
            .spawn();
        if let Some(ui) = ui_weak.upgrade() {
            hide_with_reset(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_copy_path(move |path| {
        if let Ok(mut clipboard) = Clipboard::new() {
            let _ = clipboard.set_text(path.as_str());
        }
        if let Some(ui) = ui_weak.upgrade() {
            hide_with_reset(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_hide_window(move || {
        if let Some(ui) = ui_weak.upgrade() {
            hide_with_reset(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    // таймер работает только пока окно открыто: следит, не ушёл ли фокус
    let focus_timer = Rc::new(Timer::default());
    let toggle_settings = settings.clone();
    ui.on_toggle_window(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        if ui.window().is_visible() {
            hide_with_reset(&ui);
            focus_timer.stop();
            return;
        }

        ui.set_query_text(SharedString::default());
        ui.set_results(ModelRc::default());
        ui.set_menu_open(false);
        ui.set_is_opened(false);
        // перечитываем список, чтобы видеть новые программы
        *apps.borrow_mut() = scan_apps();
        center_window(&ui);
        let _ = ui.show();
        center_window(&ui);
        focus_window(&ui);

        let ui_anim = ui.as_weak();
        Timer::single_shot(Duration::from_millis(50), move || {
            if let Some(ui) = ui_anim.upgrade() {
                ui.set_is_opened(true);
                // к этому моменту окно точно создано
                focus_window(&ui);
                ui.window().request_redraw();
            }
        });

        let ui_focus = ui.as_weak();
        let timer_weak = Rc::downgrade(&focus_timer);
        // окно уже получало фокус после открытия
        let mut had_focus = false;
        if !toggle_settings.get().close_on_blur {
            focus_timer.stop();
            return;
        }
        focus_timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            let Some(ui) = ui_focus.upgrade() else { return };
            if ui.window().is_visible() {
                if is_foreground() {
                    had_focus = true;
                    return;
                }
                if !had_focus {
                    return;
                }
                // клик мимо окна
                hide_with_reset(&ui);
            }
            if let Some(timer) = timer_weak.upgrade() {
                timer.stop();
            }
        });
    });

    // горячая клавиша будит программу сама, без постоянного опроса
    let ui_weak = ui.as_weak();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = ui_weak.upgrade_in_event_loop(|ui| ui.invoke_toggle_window());
        }
    }));

    ui.on_quit_app(|| {
        let _ = slint::quit_event_loop();
    });

    // значок в трее: по нему видно, что программа запущена
    let tray = Tray::new()?;
    let ui_weak = ui.as_weak();
    tray.on_open_search(move || {
        if let Some(ui) = ui_weak.upgrade() {
            if !ui.window().is_visible() {
                ui.invoke_toggle_window();
            }
        }
    });
    tray.on_exit_app(|| {
        let _ = slint::quit_event_loop();
    });

    let settings_window = SettingsWindow::new()?;
    let names: Vec<SharedString> = HOTKEYS.iter().map(|h| h.0.into()).collect();
    settings_window.set_hotkeys(ModelRc::new(VecModel::from(names)));
    settings_window.set_close_on_blur(settings.get().close_on_blur);
    settings_window.set_hotkey_index(active_hotkey.get().map_or(-1, |i| i as i32));
    if active_hotkey.get() != Some(settings.get().hotkey) {
        settings_window.set_message("Выбранная клавиша занята другой программой.".into());
    }

    let weak = settings_window.as_weak();
    let (manager, current, saved) = (hotkey_manager.clone(), active_hotkey.clone(), settings.clone());
    settings_window.on_choose_hotkey(move |index| {
        let Some(window) = weak.upgrade() else { return };
        let index = index as usize;
        if current.get() != Some(index) {
            if manager.register(settings::hotkey(index)).is_err() {
                window.set_message("Эта клавиша занята другой программой.".into());
                return;
            }
            if let Some(old) = current.replace(Some(index)) {
                let _ = manager.unregister(settings::hotkey(old));
            }
        }
        let mut new = saved.get();
        new.hotkey = index;
        saved.set(new);
        window.set_hotkey_index(index as i32);
        window.set_message(match new.save() {
            Ok(()) => SharedString::default(),
            Err(_) => "Не удалось сохранить настройки.".into(),
        });
    });

    let weak = settings_window.as_weak();
    settings_window.on_toggle_autostart(move || {
        let Some(window) = weak.upgrade() else { return };
        let ok = settings::set_autostart(!settings::autostart_enabled());
        window.set_autostart(settings::autostart_enabled());
        window.set_message(if ok {
            SharedString::default()
        } else {
            "Не удалось изменить автозагрузку.".into()
        });
    });

    let weak = settings_window.as_weak();
    let saved = settings.clone();
    settings_window.on_toggle_close_on_blur(move || {
        let Some(window) = weak.upgrade() else { return };
        let mut new = saved.get();
        new.close_on_blur = !new.close_on_blur;
        saved.set(new);
        window.set_close_on_blur(new.close_on_blur);
        window.set_message(match new.save() {
            Ok(()) => SharedString::default(),
            Err(_) => "Не удалось сохранить настройки.".into(),
        });
    });

    let weak = settings_window.as_weak();
    tray.on_open_settings(move || {
        if let Some(window) = weak.upgrade() {
            window.set_autostart(settings::autostart_enabled());
            let _ = window.show();
        }
    });
    // ни одну клавишу занять не удалось: сразу показываем настройки
    if active_hotkey.get().is_none() {
        settings_window.show()?;
    }

    // программа стартует скрытой и живёт, пока её не закроют через Ctrl+Q
    slint::run_event_loop_until_quit()?;
    Ok(())
}
