#![windows_subsystem = "windows"]

use arboard::Clipboard;
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use slint::{ModelRc, PhysicalPosition, SharedString, Timer, TimerMode, VecModel};
use std::{env, path::PathBuf, process::Command, rc::Rc, time::Duration};
use walkdir::WalkDir;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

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

fn center_window(ui: &AppWindow) {
    let scale = ui.window().scale_factor();
    let win_w = (740.0 * scale) as i32;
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
    let apps = Rc::new(scan_apps());
    let ui = AppWindow::new()?;
    center_window(&ui);

    let hotkey_manager = GlobalHotKeyManager::new()?;
    let hotkey = HotKey::new(Some(Modifiers::SHIFT), Code::Space);
    hotkey_manager.register(hotkey)?;

    let ui_weak = ui.as_weak();
    let apps_clone = apps.clone();
    ui.on_search_changed(move |query| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            ui.set_results(ModelRc::default());
            return;
        }

        let filtered: Vec<AppItem> = apps_clone
            .iter()
            .filter(|app| app.name_lower.contains(&q))
            .take(6)
            .map(|app| AppItem {
                name: SharedString::from(&app.name),
                path: SharedString::from(&app.path),
            })
            .collect();

        ui.set_results(ModelRc::new(VecModel::from(filtered)));
    });

    let ui_weak = ui.as_weak();
    ui.on_launch_app(move |path, as_admin| {
        if as_admin {
            let escaped = path.as_str().replace('\'', "''");
            let ps_cmd = format!("Start-Process -FilePath '{}' -Verb RunAs", escaped);
            let _ = Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_cmd])
                .spawn();
        } else {
            let _ = Command::new("cmd")
                .args(["/C", "start", "", path.as_str()])
                .spawn();
        }
        if let Some(ui) = ui_weak.upgrade() {
            hide_with_reset(&ui);
        }
    });

    let ui_weak = ui.as_weak();
    ui.on_open_location(move |path| {
        let _ = Command::new("explorer")
            .args(["/select,", path.as_str()])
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
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(25), move || {
        if let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state == HotKeyState::Pressed {
                if let Some(ui) = ui_weak.upgrade() {
                    if ui.window().is_visible() {
                        hide_with_reset(&ui);
                    } else {
                        ui.set_query_text(SharedString::default());
                        ui.set_results(ModelRc::default());
                        ui.set_menu_open(false);
                        ui.set_is_opened(false);
                        center_window(&ui);
                        let _ = ui.show();
                        ui.invoke_focus_input();

                        let ui_anim = ui.as_weak();
                        Timer::single_shot(Duration::from_millis(50), move || {
                            if let Some(ui) = ui_anim.upgrade() {
                                ui.set_is_opened(true);
                                ui.window().request_redraw();
                            }
                        });
                    }
                }
            }
        }
    });

    ui.run()?;
    Ok(())
}
