//! Read the user's preferred UI languages. Never change the process or system locale.
#[cfg(windows)]
pub fn preferred_languages() -> Result<Vec<String>, String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut count = 0;
    let mut length = 0;
    unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            std::ptr::null_mut(),
            &mut length,
        );
    }
    if length == 0 || length > 65536 {
        return Err("Unable to read preferred UI languages".into());
    }
    let mut buffer = vec![0u16; length as usize];
    if unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            buffer.as_mut_ptr(),
            &mut length,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }
    buffer[..length as usize]
        .split(|c| *c == 0)
        .filter(|v| !v.is_empty())
        .map(|v| String::from_utf16(v).map_err(|e| e.to_string()))
        .collect()
}
#[cfg(target_os = "macos")]
pub fn preferred_languages() -> Result<Vec<String>, String> {
    use objc2_foundation::NSLocale;
    Ok(NSLocale::preferredLanguages()
        .iter()
        .map(|s| s.to_string())
        .collect())
}
#[cfg(target_os = "linux")]
pub fn preferred_languages() -> Result<Vec<String>, String> {
    Ok(glib::language_names()
        .iter()
        .map(|s| s.to_string())
        .collect())
}
