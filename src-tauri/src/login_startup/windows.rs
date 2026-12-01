use super::{command_path, Status};
use std::{ffi::OsString, io, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA},
    System::Registry::RegQueryValueExW,
};
use winreg::{enums::*, types::FromRegValue, RegKey, RegValue};

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APPROVED: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
const VALUE: &str = "com.bgasol.sodeck";
const VALUE_LIMIT: usize = 65536;

fn optional<T>(value: io::Result<T>) -> io::Result<Option<T>> {
    match value {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// winreg's get_raw_value grows without a bound. Keep this one bounded read at the OS boundary.
fn query(hive: &RegKey, path: &str, name: &str) -> Result<Option<(u32, Vec<u8>)>, String> {
    let Some(key) = optional(hive.open_subkey_with_flags(path, KEY_QUERY_VALUE))
        .map_err(|e| format!("无法读取 Windows 启动设置：{e}"))?
    else {
        return Ok(None);
    };
    let name: Vec<u16> = std::ffi::OsStr::new(name)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut kind = 0;
    let mut data = vec![0u8; VALUE_LIMIT];
    let mut bytes = data.len() as u32;
    let result = unsafe {
        RegQueryValueExW(
            key.raw_handle(),
            name.as_ptr(),
            ptr::null_mut(),
            &mut kind,
            data.as_mut_ptr(),
            &mut bytes,
        )
    };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if result == ERROR_MORE_DATA {
        return Err("Windows 启动设置超过 64 KiB 或读取期间变化".into());
    }
    if result != 0 {
        return Err(format!(
            "无法确认 Windows 启动设置：{}",
            io::Error::from_raw_os_error(result as i32)
        ));
    }
    data.truncate(bytes as usize);
    Ok(Some((kind, data)))
}

fn string(kind: u32, bytes: &[u8]) -> Result<String, String> {
    if kind != REG_SZ as u32 || bytes.len() > VALUE_LIMIT || !bytes.len().is_multiple_of(2) {
        return Err("Windows 启动项格式无法识别".into());
    }
    let value = OsString::from_reg_value(&RegValue {
        vtype: REG_SZ,
        bytes: bytes.into(),
    })
    .map_err(|e| e.to_string())?
    .into_string()
    .map_err(|_| "Windows 启动项文字无法解析")?;
    if value.contains('\0') {
        return Err("Windows 启动项含内部 NUL".into());
    }
    Ok(value)
}

fn command(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("启动路径不是有效 Unicode")?;
    if path.contains(['"', '\0', '\n', '\r']) {
        return Err("启动路径包含无法登记的字符".into());
    }
    Ok(format!("\"{path}\" --login-start"))
}

fn classify(value: &str, expected: &str, approval: Option<&[u8]>) -> Status {
    if approval.is_some_and(|bytes| matches!(bytes.first(), Some(3 | 7))) {
        return Status {
            enabled: false,
            state: "blocked".into(),
            reason: Some("已被 Windows 禁用。请在系统设置 → 应用 → 启动中允许 SoDeck。".into()),
        };
    }
    if value != expected {
        return Status {
            enabled: true,
            state: "stale".into(),
            reason: Some("启动项指向旧程序位置。关闭后重新开启可登记当前位置。".into()),
        };
    }
    Status {
        enabled: true,
        state: "enabled".into(),
        reason: None,
    }
}

pub fn read() -> Result<Status, String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let Some((kind, bytes)) = query(&user, RUN, VALUE)? else {
        return Ok(Status::disabled());
    };
    let value = string(kind, &bytes)?;
    let approval = query(&user, APPROVED, VALUE)?;
    Ok(classify(
        &value,
        &command(&command_path()?)?,
        approval
            .as_ref()
            .filter(|(kind, _)| *kind == REG_BINARY as u32)
            .map(|(_, v)| v.as_slice()),
    ))
}

fn write(path: &str, name: &str, value: Option<&str>) -> Result<(), String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let result = if let Some(value) = value {
        user.create_subkey_with_flags(path, KEY_SET_VALUE)
            .and_then(|(key, _)| key.set_value(name, &value))
    } else {
        optional(user.open_subkey_with_flags(path, KEY_SET_VALUE)).and_then(|key| {
            if let Some(key) = key {
                optional(key.delete_value(name))?;
            }
            Ok(())
        })
    };
    result.map_err(|e| format!("无法修改 Windows 启动项：{e}"))
}

pub fn set(enabled: bool) -> Result<(), String> {
    let value = if enabled {
        Some(command(&command_path()?)?)
    } else {
        None
    };
    write(RUN, VALUE, value.as_deref())
}

pub fn installed(executable: &Path) -> Result<(), String> {
    let current = executable
        .parent()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .ok_or("无法确认正式安装位置")?;
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some((kind, bytes)) = query(
            &RegKey::predef(hive),
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\SoDeck",
            "InstallLocation",
        )? {
            let value = string(kind, &bytes)?;
            if std::fs::canonicalize(value.trim_matches('"')).is_ok_and(|p| p == current) {
                return Ok(());
            }
        }
    }
    Err("请先使用正式安装包安装 SoDeck，再开启登录启动。".into())
}

pub(super) fn verify(directory: &Path) -> Result<(), String> {
    let key = format!("Software\\SoDeck-Test\\Login-{}", std::process::id());
    let command = command(&directory.join("中文 space/sodeck.exe"))?;
    let result = (|| {
        write(&key, VALUE, Some(&command))?;
        let (kind, bytes) =
            query(&RegKey::predef(HKEY_CURRENT_USER), &key, VALUE)?.ok_or("测试登记缺失")?;
        if string(kind, &bytes)? != command {
            return Err("测试登记路径不一致".into());
        }
        write(&key, VALUE, None)?;
        if query(&RegKey::predef(HKEY_CURRENT_USER), &key, VALUE)?.is_some() {
            return Err("测试登记未移除".into());
        }
        Ok(())
    })();
    let cleanup =
        optional(RegKey::predef(HKEY_CURRENT_USER).delete_subkey(&key)).map_err(|e| e.to_string());
    result.and(cleanup.map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_disabled_is_never_reported_as_enabled() {
        let value = "\"C:\\中文 space\\sodeck.exe\" --login-start";
        assert_eq!(
            command(Path::new("C:\\中文 space\\sodeck.exe")).unwrap(),
            value
        );
        assert_eq!(classify(value, value, None).state, "enabled");
        assert_eq!(classify("old", value, None).state, "stale");
        let blocked = classify(value, value, Some(&[3, 0, 0, 0]));
        assert!(!blocked.enabled);
        assert_eq!(blocked.state, "blocked");
    }
    #[test]
    fn registry_roundtrip_uses_a_non_startup_test_key() {
        verify(&std::env::temp_dir()).unwrap();
    }

    #[test]
    fn bounded_queries_and_strict_values_preserve_registry_boundaries() {
        use winreg::types::ToRegValue;
        struct TestKey(String);
        impl Drop for TestKey {
            fn drop(&mut self) {
                let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(&self.0);
            }
        }
        let path = TestKey(format!(
            "Software\\SoDeck-Test\\Values-{}",
            std::process::id()
        ));
        let user = RegKey::predef(HKEY_CURRENT_USER);
        write(&path.0, "missing", None).unwrap();
        assert!(optional(user.open_subkey(&path.0)).unwrap().is_none());
        let (key, _) = user
            .create_subkey_with_flags(&path.0, KEY_SET_VALUE)
            .unwrap();
        assert!(query(&user, &path.0, VALUE).unwrap().is_none());
        let text = "\"C:\\中文 space\\sodeck.exe\" --login-start";
        for size in [0, 2049, VALUE_LIMIT] {
            key.set_raw_value(
                VALUE,
                &RegValue {
                    vtype: REG_BINARY,
                    bytes: vec![1; size].into(),
                },
            )
            .unwrap();
            assert_eq!(query(&user, &path.0, VALUE).unwrap().unwrap().1.len(), size);
        }
        key.set_raw_value(
            VALUE,
            &RegValue {
                vtype: REG_BINARY,
                bytes: vec![1; VALUE_LIMIT + 1].into(),
            },
        )
        .unwrap();
        assert!(query(&user, &path.0, VALUE).unwrap_err().contains("64 KiB"));
        for (kind, bytes) in [
            (REG_SZ, vec![0, 0xd8, 0, 0]),
            (REG_SZ, vec![65]),
            (REG_SZ, vec![65, 0, 0, 0, 66, 0]),
            (REG_EXPAND_SZ, text.to_reg_value().bytes.to_vec()),
            (REG_MULTI_SZ, vec![0, 0]),
            (REG_BINARY, vec![0, 0]),
        ] {
            key.set_raw_value(
                VALUE,
                &RegValue {
                    vtype: kind,
                    bytes: bytes.into(),
                },
            )
            .unwrap();
            let (kind, bytes) = query(&user, &path.0, VALUE).unwrap().unwrap();
            assert!(string(kind, &bytes).is_err());
        }
        write(&path.0, VALUE, Some(text)).unwrap();
        let (kind, bytes) = query(&user, &path.0, VALUE).unwrap().unwrap();
        assert_eq!(string(kind, &bytes).unwrap(), text);
        write(&path.0, VALUE, None).unwrap();
        write(&path.0, VALUE, None).unwrap();
        assert!(query(&user, &path.0, VALUE).unwrap().is_none());
        assert!(optional::<()>(Err(io::ErrorKind::PermissionDenied.into())).is_err());
    }
}
