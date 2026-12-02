use super::{command_path, Status};
use crate::login_startup::{message, Language};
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
fn query(
    language: Language,
    hive: &RegKey,
    path: &str,
    name: &str,
) -> Result<Option<(u32, Vec<u8>)>, String> {
    let Some(key) = optional(hive.open_subkey_with_flags(path, KEY_QUERY_VALUE)).map_err(|e| {
        message(
            language,
            "login.unable.to.read.windows.startup.settings",
            serde_json::json!({"e":e.to_string()}),
            "无法读取 Windows 启动设置：{e}",
        )
    })?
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
        return Err(message(
            language,
            "login.windows.startup.settings.exceed.64.kib.or.changed.while.being.read",
            serde_json::json!({}),
            "Windows 启动设置超过 64 KiB 或读取期间变化",
        )
        .into());
    }
    if result != 0 {
        return Err(message(
            language,
            "login.unable.to.determine.windows.startup.settings",
            serde_json::json!({"reason":io::Error::from_raw_os_error(result as i32).to_string()}),
            "Unable to determine Windows startup settings: {reason}",
        ));
    }
    data.truncate(bytes as usize);
    Ok(Some((kind, data)))
}

fn string(language: Language, kind: u32, bytes: &[u8]) -> Result<String, String> {
    if kind != REG_SZ as u32 || bytes.len() > VALUE_LIMIT || !bytes.len().is_multiple_of(2) {
        return Err(message(
            language,
            "login.the.windows.startup.entry.format.is.not.recognized",
            serde_json::json!({}),
            "Windows 启动项格式无法识别",
        )
        .into());
    }
    let value = OsString::from_reg_value(&RegValue {
        vtype: REG_SZ,
        bytes: bytes.into(),
    })
    .map_err(|e| e.to_string())?
    .into_string()
    .map_err(|_| {
        message(
            language,
            "login.the.windows.startup.entry.text.could.not.be.decoded",
            serde_json::json!({}),
            "Windows 启动项文字无法解析",
        )
    })?;
    if value.contains('\0') {
        return Err(message(
            language,
            "login.the.windows.startup.entry.contains.an.embedded.nul",
            serde_json::json!({}),
            "Windows 启动项含内部 NUL",
        )
        .into());
    }
    Ok(value)
}

fn command(language: Language, path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or(message(
        language,
        "login.the.executable.path.is.not.valid.unicode",
        serde_json::json!({}),
        "启动路径不是有效 Unicode",
    ))?;
    if path.contains(['"', '\0', '\n', '\r']) {
        return Err(message(
            language,
            "login.the.executable.path.contains.characters.that.cannot.be.registered",
            serde_json::json!({}),
            "启动路径包含无法登记的字符",
        )
        .into());
    }
    Ok(format!("\"{path}\" --login-start"))
}

fn classify(language: Language, value: &str, expected: &str, approval: Option<&[u8]>) -> Status {
    if approval.is_some_and(|bytes| matches!(bytes.first(), Some(3 | 7))) {
        return Status {
            enabled: false,
            state: "blocked".into(),
            reason: Some(
                message(
                    language,
                    "login.windows.has.disabled.this.entry.allow.sodeck.in.settings.apps.startup",
                    serde_json::json!({}),
                    "已被 Windows 禁用。请在系统设置 → 应用 → 启动中允许 SoDeck。",
                )
                .into(),
            ),
        };
    }
    if value != expected {
        return Status {
            enabled: true,
            state: "stale".into(),
            reason: Some(message(language,"login.the.startup.entry.points.to.an.old.location.turn.it.off.and.on.to.register.the.current.lo",serde_json::json!({}),"启动项指向旧程序位置。关闭后重新开启可登记当前位置。").into()),
        };
    }
    Status {
        enabled: true,
        state: "enabled".into(),
        reason: None,
    }
}

pub fn read(language: Language) -> Result<Status, String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let Some((kind, bytes)) = query(language, &user, RUN, VALUE)? else {
        return Ok(Status::disabled());
    };
    let value = string(language, kind, &bytes)?;
    let approval = query(language, &user, APPROVED, VALUE)?;
    Ok(classify(
        language,
        &value,
        &command(language, &command_path(language)?)?,
        approval
            .as_ref()
            .filter(|(kind, _)| *kind == REG_BINARY as u32)
            .map(|(_, v)| v.as_slice()),
    ))
}

fn write(language: Language, path: &str, name: &str, value: Option<&str>) -> Result<(), String> {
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
    result.map_err(|e| {
        message(
            language,
            "login.unable.to.change.the.windows.startup.entry",
            serde_json::json!({"e":e.to_string()}),
            "无法修改 Windows 启动项：{e}",
        )
    })
}

pub fn set(language: Language, enabled: bool) -> Result<(), String> {
    let value = if enabled {
        Some(command(language, &command_path(language)?)?)
    } else {
        None
    };
    write(language, RUN, VALUE, value.as_deref())
}

pub fn installed(language: Language, executable: &Path) -> Result<(), String> {
    let current = executable
        .parent()
        .and_then(|p| std::fs::canonicalize(p).ok())
        .ok_or(message(
            language,
            "login.unable.to.confirm.the.installed.application.location",
            serde_json::json!({}),
            "无法确认正式安装位置",
        ))?;
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some((kind, bytes)) = query(
            language,
            &RegKey::predef(hive),
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\SoDeck",
            "InstallLocation",
        )? {
            let value = string(language, kind, &bytes)?;
            if std::fs::canonicalize(value.trim_matches('"')).is_ok_and(|p| p == current) {
                return Ok(());
            }
        }
    }
    Err(message(
        language,
        "login.install.sodeck.using.the.official.installer.before.enabling.startup.at.login",
        serde_json::json!({}),
        "请先使用正式安装包安装 SoDeck，再开启登录启动。",
    )
    .into())
}

pub(super) fn verify(directory: &Path) -> Result<(), String> {
    let language = Language::ZhCn;
    let key = format!("Software\\SoDeck-Test\\Login-{}", std::process::id());
    let command = command(language, &directory.join("中文 space/sodeck.exe"))?;
    let result = (|| {
        write(language, &key, VALUE, Some(&command))?;
        let (kind, bytes) = query(language, &RegKey::predef(HKEY_CURRENT_USER), &key, VALUE)?
            .ok_or("测试登记缺失")?;
        if string(language, kind, &bytes)? != command {
            return Err("测试登记路径不一致".into());
        }
        write(language, &key, VALUE, None)?;
        if query(language, &RegKey::predef(HKEY_CURRENT_USER), &key, VALUE)?.is_some() {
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
        let language = Language::ZhCn;
        let value = "\"C:\\中文 space\\sodeck.exe\" --login-start";
        assert_eq!(
            command(language, Path::new("C:\\中文 space\\sodeck.exe")).unwrap(),
            value
        );
        assert_eq!(classify(language, value, value, None).state, "enabled");
        assert_eq!(classify(language, "old", value, None).state, "stale");
        let blocked = classify(language, value, value, Some(&[3, 0, 0, 0]));
        assert!(!blocked.enabled);
        assert_eq!(blocked.state, "blocked");
    }

    #[test]
    fn localized_status_preserves_system_approval_and_registration_facts() {
        for (value, approval, state, enabled) in [
            ("current", Some(&[3u8][..]), "blocked", false),
            ("old", None, "stale", true),
        ] {
            let english = classify(Language::En, value, "current", approval);
            let chinese = classify(Language::ZhCn, value, "current", approval);
            assert_eq!((english.enabled, english.state.as_str()), (enabled, state));
            assert_eq!((chinese.enabled, chinese.state.as_str()), (enabled, state));
            assert!(english
                .reason
                .as_deref()
                .unwrap()
                .starts_with(if state == "blocked" {
                    "Windows has disabled"
                } else {
                    "The startup entry"
                }));
            assert_ne!(english.reason, chinese.reason);
        }
    }
    #[test]
    fn registry_roundtrip_uses_a_non_startup_test_key() {
        verify(&std::env::temp_dir()).unwrap();
    }

    #[test]
    fn bounded_queries_and_strict_values_preserve_registry_boundaries() {
        let language = Language::ZhCn;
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
        write(language, &path.0, "missing", None).unwrap();
        assert!(optional(user.open_subkey(&path.0)).unwrap().is_none());
        let (key, _) = user
            .create_subkey_with_flags(&path.0, KEY_SET_VALUE)
            .unwrap();
        assert!(query(language, &user, &path.0, VALUE).unwrap().is_none());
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
            assert_eq!(
                query(language, &user, &path.0, VALUE)
                    .unwrap()
                    .unwrap()
                    .1
                    .len(),
                size
            );
        }
        key.set_raw_value(
            VALUE,
            &RegValue {
                vtype: REG_BINARY,
                bytes: vec![1; VALUE_LIMIT + 1].into(),
            },
        )
        .unwrap();
        assert!(query(language, &user, &path.0, VALUE)
            .unwrap_err()
            .contains("64 KiB"));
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
            let (kind, bytes) = query(language, &user, &path.0, VALUE).unwrap().unwrap();
            assert!(string(language, kind, &bytes).is_err());
        }
        write(language, &path.0, VALUE, Some(text)).unwrap();
        let (kind, bytes) = query(language, &user, &path.0, VALUE).unwrap().unwrap();
        assert_eq!(string(language, kind, &bytes).unwrap(), text);
        write(language, &path.0, VALUE, None).unwrap();
        write(language, &path.0, VALUE, None).unwrap();
        assert!(query(language, &user, &path.0, VALUE).unwrap().is_none());
        assert!(optional::<()>(Err(io::ErrorKind::PermissionDenied.into())).is_err());
    }
}
