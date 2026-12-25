//! Что происходит в системе: раскладка, Caps Lock, микрофон, громкость, буфер, полный экран.

use crate::gfx::wide;
use std::ptr::{null, null_mut};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetKeyboardLayout, VK_CAPITAL};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const CF_UNICODETEXT: u32 = 13;

/// Код и название раскладки активного окна.
pub fn layout() -> (&'static str, &'static str) {
    let id = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        GetKeyboardLayout(thread) as usize & 0x3FF
    };
    match id {
        0x09 => ("EN", "English"),
        0x19 => ("RU", "Русский"),
        0x43 => ("UZ", "O‘zbekcha"),
        0x22 => ("UK", "Українська"),
        0x3F => ("KZ", "Қазақша"),
        0x1F => ("TR", "Türkçe"),
        0x07 => ("DE", "Deutsch"),
        0x0C => ("FR", "Français"),
        0x0A => ("ES", "Español"),
        0x12 => ("KO", "한국어"),
        0x11 => ("JA", "日本語"),
        0x04 => ("ZH", "中文"),
        _ => ("??", "Другой язык"),
    }
}

pub fn caps_lock() -> bool {
    unsafe { GetKeyState(VK_CAPITAL as i32) & 1 != 0 }
}

pub fn fullscreen() -> bool {
    let mut state = 0;
    unsafe {
        SHQueryUserNotificationState(&mut state) >= 0
            && [QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN].contains(&state)
    }
}

unsafe fn read_u64(key: HKEY, sub: &[u16], value: &str) -> Option<u64> {
    let mut data = 0u64;
    let mut size = 8u32;
    let ok = RegGetValueW(
        key,
        sub.as_ptr(),
        wide(value).as_ptr(),
        RRF_RT_REG_QWORD,
        null_mut(),
        (&mut data as *mut u64).cast(),
        &mut size,
    ) == 0;
    ok.then_some(data)
}

/// Windows отмечает в реестре программы, которые сейчас пользуются микрофоном.
unsafe fn any_recording(path: &str) -> bool {
    let mut key = null_mut();
    if RegOpenKeyExW(HKEY_CURRENT_USER, wide(path).as_ptr(), 0, KEY_READ, &mut key) != 0 {
        return false;
    }
    let mut found = false;
    for index in 0.. {
        let mut name = [0u16; 512];
        let mut len = name.len() as u32;
        if RegEnumKeyExW(key, index, name.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) != 0 {
            break;
        }
        if read_u64(key, &name, "LastUsedTimeStop") == Some(0)
            && read_u64(key, &name, "LastUsedTimeStart").is_some_and(|t| t != 0)
        {
            found = true;
            break;
        }
    }
    RegCloseKey(key);
    found
}

pub fn microphone_in_use() -> bool {
    const BASE: &str =
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    unsafe { any_recording(BASE) || any_recording(&format!(r"{BASE}\NonPackaged")) }
}

/// Громкость в процентах; 0, если звук выключен.
pub fn volume() -> Option<u32> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        if endpoint.GetMute().ok()?.as_bool() {
            return Some(0);
        }
        Some((endpoint.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32)
    }
}

pub fn read_clipboard(hwnd: *mut core::ffi::c_void) -> Option<String> {
    unsafe {
        // менеджеры паролей помечают то, что нельзя запоминать
        let secret = RegisterClipboardFormatW(wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr());
        if IsClipboardFormatAvailable(secret) != 0 || OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut result = None;
        let memory = GetClipboardData(CF_UNICODETEXT);
        if !memory.is_null() {
            let source = GlobalLock(memory) as *const u16;
            if !source.is_null() {
                let max = (GlobalSize(memory) / 2).min(100_000);
                let mut len = 0;
                while len < max && *source.add(len) != 0 {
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

pub fn write_clipboard(hwnd: *mut core::ffi::c_void, text: &str) {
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

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "dynamic_island";

pub fn autostart_enabled() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN_KEY).as_ptr(),
            wide(RUN_VALUE).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}

pub fn set_autostart(enabled: bool) {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        if !enabled {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr());
        } else if let Ok(exe) = std::env::current_exe() {
            let data = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                value.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            );
        }
    }
}
