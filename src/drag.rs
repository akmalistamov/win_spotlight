//! Перетаскивание файлов с полки в другие программы средствами самой Windows.

use crate::gfx::wide;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK};

/// Возвращается, когда пользователь отпустил файлы.
pub fn drag_out(hwnd: *mut core::ffi::c_void, files: &[PathBuf]) {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
        for file in files {
            let path = wide(&file.to_string_lossy());
            let mut id = std::ptr::null_mut();
            if SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut id, 0, None).is_ok() {
                ids.push(id);
            }
        }
        if !ids.is_empty() {
            if let Ok(array) = SHCreateShellItemArrayFromIDLists(&ids) {
                if let Ok(data) = array.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) {
                    let _ = SHDoDragDrop(HWND(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_LINK);
                }
            }
        }
        for id in ids {
            ILFree(Some(id));
        }
    }
}
