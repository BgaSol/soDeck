use super::*;
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::{
    System::{
        DataExchange::{
            CloseClipboard, GetClipboardData, GetClipboardSequenceNumber,
            IsClipboardFormatAvailable, OpenClipboard,
        },
        Ole::CF_HDROP,
    },
    UI::Shell::DragQueryFileW,
};
pub(super) fn read(files: bool) -> Result<Clipboard, SourceText> {
    let revision = unsafe { GetClipboardSequenceNumber() }.to_string();
    let has_files = unsafe { IsClipboardFormatAvailable(CF_HDROP.into()) } != 0;
    if revision != unsafe { GetClipboardSequenceNumber() }.to_string() {
        return Err(source(
            "desktop.files.changedRetry",
            "系统文件剪贴板在读取期间变化，请重试",
        ));
    }
    if !files {
        return Ok(Clipboard {
            paths: vec![],
            revision,
            has_files,
        });
    }
    if unsafe { IsClipboardFormatAvailable(CF_HDROP.into()) } == 0 {
        return Ok(Clipboard {
            paths: vec![],
            revision,
            has_files: false,
        });
    }
    let mut opened = false;
    for _ in 0..5 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !opened {
        return Err(source("desktop.files.busyRetry", "系统剪贴板正忙，请重试"));
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }
    let _guard = Guard;
    let start = unsafe { GetClipboardSequenceNumber() };
    let handle = unsafe { GetClipboardData(CF_HDROP.into()) };
    if handle.is_null() {
        return Err(source("desktop.files.readSystem", "无法读取系统文件剪贴板"));
    }
    let count = unsafe { DragQueryFileW(handle, u32::MAX, std::ptr::null_mut(), 0) };
    if count > 4096 {
        return Err(source("desktop.files.itemLimit", "复制条目超过 4096 项"));
    }
    let mut paths = Vec::new();
    for index in 0..count {
        let length = unsafe { DragQueryFileW(handle, index, std::ptr::null_mut(), 0) };
        if length == 0 || length > 32768 {
            return Err(source(
                "desktop.files.pathLength",
                "系统文件剪贴板路径长度无效",
            ));
        }
        let mut buffer = vec![0u16; length as usize + 1];
        let actual =
            unsafe { DragQueryFileW(handle, index, buffer.as_mut_ptr(), buffer.len() as u32) };
        if actual != length {
            return Err(source(
                "desktop.files.changed",
                "系统文件剪贴板在读取期间变化",
            ));
        }
        paths.push(PathBuf::from(std::ffi::OsString::from_wide(
            &buffer[..length as usize],
        )));
    }
    let end = unsafe { GetClipboardSequenceNumber() };
    if start != end {
        return Err(source(
            "desktop.files.changedRetry",
            "系统文件剪贴板在读取期间变化，请重试",
        ));
    }
    Ok(Clipboard {
        has_files: !paths.is_empty(),
        paths,
        revision: end.to_string(),
    })
}
