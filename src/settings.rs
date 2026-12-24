//! Настройки программы: файл в %APPDATA% и автозагрузка через реестр.

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use std::{env, fs, io, path::PathBuf};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "win_spotlight";

/// Горячие клавиши, из которых можно выбрать.
pub const HOTKEYS: [(&str, Modifiers, Code); 6] = [
    ("Alt + Space", Modifiers::ALT, Code::Space),
    ("Ctrl + Space", Modifiers::CONTROL, Code::Space),
    ("Shift + Space", Modifiers::SHIFT, Code::Space),
    ("Ctrl + Alt + Space", Modifiers::CONTROL.union(Modifiers::ALT), Code::Space),
    ("Ctrl + Shift + Space", Modifiers::CONTROL.union(Modifiers::SHIFT), Code::Space),
    ("Alt + S", Modifiers::ALT, Code::KeyS),
];

pub fn hotkey(index: usize) -> HotKey {
    let (_, modifiers, code) = HOTKEYS[index];
    HotKey::new(Some(modifiers), code)
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub hotkey: usize,
    pub close_on_blur: bool,
}

fn file_path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join("win_spotlight").join("settings.txt"))
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = Settings { hotkey: 0, close_on_blur: true };
        let text = file_path().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("hotkey", name)) => {
                    if let Some(i) = HOTKEYS.iter().position(|h| h.0 == name) {
                        settings.hotkey = i;
                    }
                }
                Some(("close_on_blur", value)) => settings.close_on_blur = value != "false",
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
            format!("hotkey={}\nclose_on_blur={}\n", HOTKEYS[self.hotkey].0, self.close_on_blur),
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
