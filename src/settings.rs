//! Настройки программы: файл в %APPDATA% и автозагрузка через реестр.

use crate::web::ENGINES;
use std::{env, fs, io, path::PathBuf};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_SHIFT, VK_SPACE,
};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "win_spotlight";

const S: u16 = b'S' as u16;

/// Горячие клавиши, из которых можно выбрать: название, модификаторы, клавиша.
pub const HOTKEYS: [(&str, HOT_KEY_MODIFIERS, u16); 6] = [
    ("Alt + Space", MOD_ALT, VK_SPACE),
    ("Ctrl + Space", MOD_CONTROL, VK_SPACE),
    ("Shift + Space", MOD_SHIFT, VK_SPACE),
    ("Ctrl + Alt + Space", MOD_CONTROL | MOD_ALT, VK_SPACE),
    ("Ctrl + Shift + Space", MOD_CONTROL | MOD_SHIFT, VK_SPACE),
    ("Alt + S", MOD_ALT, S),
];

#[derive(Clone, Copy)]
pub struct Settings {
    pub hotkey: usize,
    pub close_on_blur: bool,
    pub engine: usize,
}

fn file_path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join("win_spotlight").join("settings.txt"))
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Settings { hotkey: 0, close_on_blur: true, engine: 0 };
        let text = file_path().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("hotkey", name)) => {
                    if let Some(i) = HOTKEYS.iter().position(|h| h.0 == name) {
                        settings.hotkey = i;
                    }
                }
                Some(("close_on_blur", value)) => settings.close_on_blur = value != "false",
                Some(("engine", name)) => {
                    if let Some(i) = ENGINES.iter().position(|e| e.0 == name) {
                        settings.engine = i;
                    }
                }
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) -> io::Result<()> {
        let path = file_path().ok_or(io::ErrorKind::NotFound)?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(
            path,
            format!(
                "hotkey={}\nclose_on_blur={}\nengine={}\n",
                HOTKEYS[self.hotkey].0, self.close_on_blur, ENGINES[self.engine].0
            ),
        )
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn autostart_enabled() -> bool {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) == 0
    }
}

/// Добавляет или убирает программу из автозагрузки текущего пользователя.
pub fn set_autostart(enabled: bool) -> bool {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    if !enabled {
        return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) == 0 };
    }
    let Ok(exe) = env::current_exe() else { return false };
    let data = wide(&format!("\"{}\"", exe.display()));
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        ) == 0
    }
}
