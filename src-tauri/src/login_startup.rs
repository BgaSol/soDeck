//! Current-user login startup registration. The operating system is the source of truth.

use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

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
        self.log(None,if result.is_ok(){"info"}else{"error"},"修改登录启动设置",Some(serde_json::json!({"enabled":enabled,"result":result.as_ref().map(|s|s.state.clone()).map_err(|e|e.clone())})));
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

    pub fn refresh(&self) -> Status {
        let _mutation = self.mutation.lock().unwrap();
        self.read()
    }

    fn read(&self) -> Status {
        if !self.available {
            return Status {
                enabled: false,
                state: "unavailable".into(),
                reason: Some(
                    "开发和隔离验收模式不修改系统登录项；请在正式安装的应用中设置。".into(),
                ),
            };
        }
        platform::read().unwrap_or_else(|error| Status {
            enabled: false,
            state: "unknown".into(),
            reason: Some(error),
        })
    }

    pub fn set(&self, enabled: bool) -> Result<Status, String> {
        if !self.available {
            return Err("开发和隔离验收模式不能修改系统登录项".into());
        }
        let _mutation = self.mutation.lock().unwrap();
        if self.stopped.load(Ordering::Acquire) {
            return Err("应用正在退出或重启".into());
        }
        let result = if enabled {
            platform::installed(&command_path()?).and_then(|_| platform::set(true))
        } else {
            platform::set(false)
        };
        let state = self.read();
        result.map(|_| state)
    }

    pub fn settle(&self) {
        let _mutation = self.mutation.lock().unwrap();
        self.stopped.store(true, Ordering::Release);
    }
}

fn command_path() -> Result<std::path::PathBuf, String> {
    #[cfg(target_os = "linux")]
    if let Some(path) = std::env::var_os("APPIMAGE") {
        return Ok(path.into());
    }
    std::env::current_exe().map_err(|error| format!("无法确定 SoDeck 启动位置：{error}"))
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
    use super::Status;
    pub fn read() -> Result<Status, String> {
        Ok(Status {
            enabled: false,
            state: "unsupported".into(),
            reason: Some("当前平台不支持登录后自动启动".into()),
        })
    }
    pub fn set(_: bool) -> Result<(), String> {
        Err("当前平台不支持登录后自动启动".into())
    }
}

#[cfg(test)]
mod tests {
    use super::Service;
    #[test]
    fn isolated_app_never_registers_the_real_user_login_item() {
        let service = Service::new(true);
        assert_eq!(service.refresh().state, "unavailable");
        assert!(service.set(true).is_err());
        assert!(service.set(false).is_err());
    }
}
