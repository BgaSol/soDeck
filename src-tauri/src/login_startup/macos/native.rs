use crate::login_startup::{message, Language};
use objc2::{msg_send, rc::autoreleasepool, rc::Retained, runtime::AnyClass, runtime::AnyObject};
use objc2_foundation::{NSAppleEventManager, NSBundle, NSError, NSString, NSURL};
use std::path::{Path, PathBuf};

#[link(name = "ServiceManagement", kind = "framework")]
extern "C" {}
#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    fn LSRegisterURL(url: *const std::ffi::c_void, update: u8) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    NotRegistered,
    Enabled,
    RequiresApproval,
    NotFound,
}

fn state(language: Language, value: usize) -> Result<State, String> {
    match value {
        0 => Ok(State::NotRegistered),
        1 => Ok(State::Enabled),
        2 => Ok(State::RequiresApproval),
        3 => Ok(State::NotFound),
        _ => Err(message(
            language,
            "login.macos.returned.an.unknown.login.item.status",
            serde_json::json!({"value":value.to_string()}),
            "macOS 返回未知登录项状态：{value}",
        )),
    }
}

pub fn available() -> bool {
    AnyClass::get(c"SMAppService").is_some()
}

fn service(language: Language) -> Result<Retained<AnyObject>, String> {
    let class = AnyClass::get(c"SMAppService").ok_or(message(
        language,
        "login.this.system.does.not.support.main.application.login.items",
        serde_json::json!({}),
        "当前系统不支持主应用登录项",
    ))?;
    // Class lookup keeps macOS 11/12 from linking a symbol introduced in macOS 13.
    let object: Retained<AnyObject> = unsafe { msg_send![class, mainAppService] };
    Ok(object)
}

pub fn status(language: Language) -> Result<State, String> {
    autoreleasepool(|_| {
        let service = service(language)?;
        state(language, unsafe { msg_send![&*service, status] })
    })
}

pub fn legacy_status(language: Language, path: &Path) -> Result<State, String> {
    autoreleasepool(|_| {
        let class = AnyClass::get(c"SMAppService").ok_or(message(
            language,
            "login.this.system.does.not.support.querying.login.item.approval",
            serde_json::json!({}),
            "当前系统不支持登录项授权查询",
        ))?;
        let path = NSString::from_str(path.to_str().ok_or(message(
            language,
            "login.the.login.item.path.is.not.valid.unicode",
            serde_json::json!({}),
            "登录项路径不是有效 Unicode",
        ))?);
        let url = NSURL::fileURLWithPath(&path);
        state(language, unsafe {
            msg_send![class, statusForLegacyURL: &*url]
        })
    })
}

pub fn set(language: Language, enabled: bool) -> Result<(), String> {
    autoreleasepool(|_| {
        let service = service(language)?;
        let mut error: *mut NSError = std::ptr::null_mut();
        let success: bool = unsafe {
            if enabled {
                msg_send![&*service, registerAndReturnError: &mut error]
            } else {
                msg_send![&*service, unregisterAndReturnError: &mut error]
            }
        };
        if success {
            return Ok(());
        }
        let reason = unsafe { error.as_ref() }
            .map(|e| format!("{}（{}）", e.localizedDescription(), e.code()))
            .unwrap_or_else(|| {
                message(
                    language,
                    "login.the.system.did.not.provide.a.reason",
                    serde_json::json!({}),
                    "系统未提供具体原因",
                )
                .into()
            });
        Err(message(
            language,
            "login.the.macos.login.item.change.did.not.finish",
            serde_json::json!({"reason":reason.to_string()}),
            "macOS 登录项修改未完成：{reason}",
        ))
    })
}

pub struct Bundle {
    pub path: PathBuf,
    pub executable: PathBuf,
}

pub fn bundle(language: Language, executable: &Path, installed: bool) -> Result<Bundle, String> {
    autoreleasepool(|_| {
        let main = NSBundle::mainBundle();
        let path = PathBuf::from(main.bundlePath().to_string());
        let binary = PathBuf::from(
            main.executablePath()
                .ok_or(message(
                    language,
                    "login.the.application.bundle.has.no.executable",
                    serde_json::json!({}),
                    "应用 bundle 缺少可执行文件",
                ))?
                .to_string(),
        );
        if main
            .bundleIdentifier()
            .as_deref()
            .map(ToString::to_string)
            .as_deref()
            != Some("com.bgasol.sodeck")
            || path.extension().is_none_or(|x| x != "app")
            || binary != path.join("Contents/MacOS/sodeck")
            || std::fs::canonicalize(&binary).map_err(|e| e.to_string())?
                != std::fs::canonicalize(executable).map_err(|e| e.to_string())?
        {
            return Err(message(
                language,
                "login.this.program.is.not.a.complete.sodeck.app.and.cannot.change.login.items",
                serde_json::json!({}),
                "当前程序不是完整的 SoDeck.app，无法修改登录项",
            )
            .into());
        }
        let icon = main
            .objectForInfoDictionaryKey(&NSString::from_str("CFBundleIconFile"))
            .and_then(|value| value.downcast::<NSString>().ok())
            .ok_or(message(
                language,
                "login.the.application.bundle.has.no.icon.declaration",
                serde_json::json!({}),
                "应用 bundle 缺少图标声明",
            ))?
            .to_string();
        if icon != "icon.icns" || !path.join("Contents/Resources").join(&icon).is_file() {
            return Err(message(
                language,
                "login.the.application.bundle.icon.is.incomplete.reinstall.sodeck",
                serde_json::json!({}),
                "应用 bundle 图标资源不完整，请重新安装 SoDeck",
            )
            .into());
        }
        if installed {
            let real = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
            if real.starts_with("/Volumes")
                || real.starts_with("/private/var/folders")
                || real.starts_with("/private/tmp")
                || real.starts_with(std::env::temp_dir())
                || real
                    .components()
                    .any(|x| x.as_os_str() == "AppTranslocation")
            {
                return Err(message(language,"login.move.sodeck.app.out.of.the.disk.image.or.temporary.directory.before.enabling.startup.at.l",serde_json::json!({}),"请先将 SoDeck.app 移出磁盘映像或临时目录，再开启登录启动。").into());
            }
        }
        Ok(Bundle {
            path,
            executable: binary,
        })
    })
}

pub fn register_bundle(language: Language, bundle: &Bundle) -> Result<(), String> {
    autoreleasepool(|_| {
        let path = NSString::from_str(bundle.path.to_str().ok_or(message(
            language,
            "login.the.application.path.is.not.valid.unicode",
            serde_json::json!({}),
            "应用路径不是有效 Unicode",
        ))?);
        let url = NSURL::fileURLWithPath(&path);
        // NSURL and CFURL are toll-free bridged. Only update this application's registration.
        let result = unsafe { LSRegisterURL(Retained::as_ptr(&url).cast(), 1) };
        if result == 0 {
            Ok(())
        } else {
            Err(message(
                language,
                "login.unable.to.register.the.sodeck.application.identity",
                serde_json::json!({"result":result.to_string()}),
                "无法登记 SoDeck 应用身份：{result}",
            ))
        }
    })
}

/// Read synchronously during Tauri setup, inside applicationDidFinishLaunching.
pub fn launched_at_login() -> bool {
    autoreleasepool(|_| {
        NSAppleEventManager::sharedAppleEventManager()
            .currentAppleEvent()
            .is_some_and(|event| {
                let class: u32 = unsafe { msg_send![&*event, eventClass] };
                let id: u32 = unsafe { msg_send![&*event, eventID] };
                let property: Option<Retained<AnyObject>> = unsafe {
                    msg_send![&*event, paramDescriptorForKeyword: u32::from_be_bytes(*b"prdt")]
                };
                class == u32::from_be_bytes(*b"aevt")
                    && id == u32::from_be_bytes(*b"oapp")
                    && property.is_some_and(|value| {
                        let code: u32 = unsafe { msg_send![&*value, enumCodeValue] };
                        code == u32::from_be_bytes(*b"lgit")
                    })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_status_reads_native_api_without_registering_a_login_item() {
        let language = Language::ZhCn;
        if !available() {
            return; // SMAppService is only available on macOS 13+.
        }
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy login item.plist");
        std::fs::write(
            &path,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>com.bgasol.sodeck.login-regression</string>
<key>ProgramArguments</key><array><string>/usr/bin/true</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>"#,
        )
        .unwrap();
        assert!(legacy_status(language, &path).is_ok());
    }
}
