//! Current-user login startup registration. The operating system is the source of truth.

use crate::localization::Language;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
mod localization;
use localization::text as message;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub enabled: bool,
    pub state: String,
    pub reason: Option<String>,
}

impl Status {
    fn disabled() -> Self {
        Self {
            enabled: false,
            state: "disabled".into(),
            reason: None,
        }
    }
}

pub struct Service {
    mutation: Mutex<()>,
    available: bool,
    stopped: AtomicBool,
}

impl crate::AppCore {
    pub fn record_login_startup(&self, enabled: bool, result: &Result<Status, String>) {
        self.log(None,if result.is_ok(){"info"}else{"error"},&message(self.locale().language,"login.changeRecorded",serde_json::json!({}),"修改登录启动设置"),Some(serde_json::json!({"enabled":enabled,"result":result.as_ref().map(|s|s.state.clone()).map_err(|e|e.clone())})));
    }
}

impl Service {
    pub fn new(isolated: bool) -> Self {
        Self {
            mutation: Mutex::new(()),
            available: !isolated && !cfg!(debug_assertions),
            stopped: AtomicBool::new(false),
        }
    }

    pub fn refresh(&self, language: Language) -> Status {
        let _mutation = self.mutation.lock().unwrap();
        self.read(language)
    }

    fn read(&self, language: Language) -> Status {
        if !self.available {
            return Status {
                enabled: false,
                state: "unavailable".into(),
                reason: Some(
                    message(language,"login.development.and.isolated.verification.do.not.change.login.items.configure.this.in.the.ins",serde_json::json!({}),"开发和隔离验收模式不修改系统登录项；请在正式安装的应用中设置。").into(),
                ),
            };
        }
        platform::read(language).unwrap_or_else(|error| Status {
            enabled: false,
            state: "unknown".into(),
            reason: Some(error),
        })
    }

    pub fn set(&self, language: Language, enabled: bool) -> Result<Status, String> {
        if !self.available {
            return Err(message(
                language,
                "login.development.and.isolated.verification.cannot.change.login.items",
                serde_json::json!({}),
                "开发和隔离验收模式不能修改系统登录项",
            )
            .into());
        }
        let _mutation = self.mutation.lock().unwrap();
        if self.stopped.load(Ordering::Acquire) {
            return Err(message(
                language,
                "login.the.application.is.exiting.or.restarting",
                serde_json::json!({}),
                "应用正在退出或重启",
            )
            .into());
        }
        let result = if enabled {
            platform::installed(language, &command_path(language)?)
                .and_then(|_| platform::set(language, true))
        } else {
            platform::set(language, false)
        };
        let state = self.read(language);
        result.map(|_| state)
    }

    pub fn settle(&self) {
        let _mutation = self.mutation.lock().unwrap();
        self.stopped.store(true, Ordering::Release);
    }
}

fn command_path(language: Language) -> Result<std::path::PathBuf, String> {
    #[cfg(target_os = "linux")]
    if let Some(path) = std::env::var_os("APPIMAGE") {
        return Ok(path.into());
    }
    std::env::current_exe().map_err(|error| {
        message(
            language,
            "login.unable.to.determine.the.sodeck.executable.location",
            serde_json::json!({"error":error.to_string()}),
            "无法确定 SoDeck 启动位置：{error}",
        )
    })
}

#[cfg(target_os = "windows")]
#[path = "login_startup/windows.rs"]
mod platform;

#[cfg(target_os = "linux")]
#[path = "login_startup/linux.rs"]
mod platform;

#[cfg(target_os = "macos")]
#[path = "login_startup/macos.rs"]
mod platform;

/// Exercises isolated platform IO; macOS registration additionally requires an explicit clean-CI probe.
pub fn verify_native(directory: &std::path::Path) -> Result<(), String> {
    platform::verify(directory)
}

/// One-shot native event, read on the UI thread during application startup.
pub fn native_login_launch() -> bool {
    #[cfg(target_os = "macos")]
    {
        platform::launched_at_login()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod platform {
    use super::{message, Language, Status};
    pub fn read(language: Language) -> Result<Status, String> {
        Ok(Status {
            enabled: false,
            state: "unsupported".into(),
            reason: Some(
                message(
                    language,
                    "login.this.platform.does.not.support.startup.at.login",
                    serde_json::json!({}),
                    "当前平台不支持登录后自动启动",
                )
                .into(),
            ),
        })
    }
    pub fn installed(_: Language, _: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
    pub fn verify(_: &std::path::Path) -> Result<(), String> {
        Ok(())
    }
    pub fn set(language: Language, _: bool) -> Result<(), String> {
        Err(message(
            language,
            "login.this.platform.does.not.support.startup.at.login",
            serde_json::json!({}),
            "当前平台不支持登录后自动启动",
        )
        .into())
    }
}

#[cfg(test)]
mod tests {
    use super::Service;
    #[test]
    fn isolated_app_never_registers_the_real_user_login_item() {
        let service = Service::new(true);
        assert_eq!(
            service.refresh(crate::localization::Language::En).state,
            "unavailable"
        );
        assert!(service
            .set(crate::localization::Language::En, true)
            .is_err());
        assert!(service
            .set(crate::localization::Language::En, false)
            .is_err());
    }

    #[test]
    fn status_and_failures_use_the_requested_language_without_changing_state() {
        use crate::localization::Language::{En, ZhCn};
        let service = Service::new(true);
        let english = service.refresh(En);
        let chinese = service.refresh(ZhCn);
        assert_eq!(
            (english.enabled, english.state),
            (chinese.enabled, chinese.state)
        );
        assert!(english
            .reason
            .unwrap()
            .starts_with("Development and isolated"));
        assert!(chinese.reason.unwrap().starts_with("开发和隔离"));
        assert!(service
            .set(En, true)
            .unwrap_err()
            .starts_with("Development and isolated"));
        assert!(service
            .set(ZhCn, true)
            .unwrap_err()
            .starts_with("开发和隔离"));
    }
}
