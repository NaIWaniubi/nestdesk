// SPDX-License-Identifier: MIT
// shell/wallpaper_picker.rs — 现代 Win32 图片文件选择对话框。

use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::core::PWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST,
    SIGDN_FILESYSPATH,
};

pub fn pick_image() -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog
            .SetOptions(FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST)
            .ok()?;
        let filter_name: Vec<u16> = "图片文件".encode_utf16().chain(Some(0)).collect();
        let filter_spec: Vec<u16> = "*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.tif;*.tiff"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let types = [COMDLG_FILTERSPEC {
            pszName: windows::core::PCWSTR(filter_name.as_ptr()),
            pszSpec: windows::core::PCWSTR(filter_spec.as_ptr()),
        }];
        dialog.SetFileTypes(&types).ok()?;
        dialog
            .SetTitle(&windows::core::HSTRING::from("选择壁纸图片"))
            .ok()?;
        if dialog.Show(HWND::default()).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let selected = path_to_file(path);
        CoTaskMemFree(Some(path.0 as *const std::ffi::c_void));
        selected
    }
}

unsafe fn path_to_file(path: PWSTR) -> Option<PathBuf> {
    if path.is_null() {
        return None;
    }
    let mut length = 0usize;
    while *path.0.add(length) != 0 {
        length += 1;
    }
    if length == 0 {
        return None;
    }
    let value = PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
        path.0, length,
    )));
    value
        .metadata()
        .ok()
        .filter(|meta| meta.is_file())
        .map(|_| value)
}

#[cfg(test)]
mod tests {
    use std::os::windows::ffi::OsStrExt;

    use windows::core::PWSTR;

    fn wide_null(path: &std::ffi::OsStr) -> Vec<u16> {
        path.encode_wide().chain(std::iter::once(0)).collect()
    }

    #[test]
    fn existing_file_path_is_returned() {
        let path = std::env::temp_dir().join(format!(
            "nestdesk-wallpaper-picker-{}.png",
            std::process::id()
        ));
        std::fs::write(&path, b"fixture").expect("write fixture");

        let mut wide = wide_null(path.as_os_str());
        let selected = unsafe { super::path_to_file(PWSTR(wide.as_mut_ptr())) };
        let remove_result = std::fs::remove_file(&path);

        remove_result.expect("remove fixture");
        assert_eq!(selected.as_ref(), Some(&path));
    }

    #[test]
    fn directory_and_missing_paths_are_rejected() {
        let directory = std::env::temp_dir();
        let mut directory_wide = wide_null(directory.as_os_str());
        assert!(unsafe { super::path_to_file(PWSTR(directory_wide.as_mut_ptr())) }.is_none());

        let missing = directory.join(format!(
            "nestdesk-wallpaper-picker-missing-{}.png",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&missing);
        let mut missing_wide = wide_null(missing.as_os_str());
        assert!(unsafe { super::path_to_file(PWSTR(missing_wide.as_mut_ptr())) }.is_none());
    }

    #[test]
    fn empty_wide_path_is_rejected() {
        let mut empty = [0u16];
        assert!(unsafe { super::path_to_file(PWSTR(empty.as_mut_ptr())) }.is_none());
    }
}
