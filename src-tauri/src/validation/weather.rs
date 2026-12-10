//! Isolated packaged-app verification; no public service requests or user data.
use crate::{weather::Kind, AppCore};
use std::{sync::Arc, time::Duration};
use tauri::{Listener, Manager};

pub fn verify(handle: &tauri::AppHandle, core: &Arc<AppCore>) -> Result<(), String> {
    const CHILD: &str = "workspace-weather-probe";
    let original = core.snapshot().preferences;
    core.workspace_state().register(CHILD)?;
    let (loaded_tx, loaded_rx) = std::sync::mpsc::channel();
    let child = tauri::WebviewWindowBuilder::new(
        handle,
        CHILD,
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("SoDeck")
    .visible(false)
    .focused(false)
    .inner_size(720., 480.)
    .on_page_load(move |_, payload| {
        if payload.event() == tauri::webview::PageLoadEvent::Finished {
            let _ = loaded_tx.send(());
        }
    })
    .build()
    .map_err(|e| e.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = handle.listen("weather-native-result", move |event| {
        let _ = tx.send(event.payload().to_owned());
    });
    let result = (|| {
        loaded_rx
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| "Weather probe window did not load")?;
        core.set_weather_ambience_enabled(true)?;
        let mut reports = Vec::new();
        let cases = [
            (Kind::Snow, "light"),
            (Kind::Rain, "light"),
            (Kind::Snow, "dark"),
            (Kind::Storm, "dark"),
            (Kind::Rain, "dopamine"),
            (Kind::Cloudy, "dopamine"),
            (Kind::Overcast, "dark"),
            (Kind::Fog, "light"),
            (Kind::Clear, "dark"),
        ];
        for (kind, theme) in cases {
            core.set_theme(theme)?;
            core.weather.verification_sample(kind, 3, false);
            core.event("core-changed", serde_json::Value::Null);
            for label in ["main", CHILD] {
                handle
                    .state::<crate::desktop_shell::DesktopShell>()
                    .present(handle, label, true)?;
                let prefix = format!(
                    "const probeKind={},probeTheme={},probeWindow={};\n",
                    serde_json::to_string(&kind).unwrap(),
                    serde_json::to_string(theme).unwrap(),
                    serde_json::to_string(label).unwrap()
                );
                handle
                    .get_webview_window(label)
                    .ok_or("Weather probe window disappeared")?
                    .eval(format!("{{{prefix}{}}}", include_str!("weather.js")))
                    .map_err(|e| e.to_string())?;
                let raw = rx
                    .recv_timeout(Duration::from_secs(14))
                    .map_err(|_| "Native weather probe timed out")?;
                let value: serde_json::Value =
                    serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                if value["ok"] != true
                    || value["window"] != label
                    || value["kind"] != serde_json::to_value(kind).unwrap()
                {
                    return Err(format!("Native weather failed: {value}"));
                }
                reports.push(value);
            }
        }
        let main = handle
            .get_webview_window("main")
            .ok_or("Main window disappeared")?;
        main.hide().map_err(|e| e.to_string())?;
        crate::desktop_shell::DesktopShell::changed(handle);
        if !core.weather.has_visible_window() {
            return Err("Visible independent window did not retain weather eligibility".into());
        }
        child.hide().map_err(|e| e.to_string())?;
        crate::desktop_shell::DesktopShell::changed(handle);
        if core.weather.has_visible_window() {
            return Err("All hidden windows retained weather eligibility".into());
        }
        Ok(reports)
    })();
    handle.unlisten(listener);
    let cleanup = child.destroy().map_err(|e| e.to_string());
    core.workspace_state().lost_window(CHILD);
    let restored = core
        .set_weather_ambience_enabled(original.weather_ambience_enabled)
        .and_then(|_| core.set_theme(&original.theme));
    let present = handle
        .state::<crate::desktop_shell::DesktopShell>()
        .present(handle, "main", true);
    cleanup?;
    restored?;
    present?;
    let reports = result?;
    std::fs::write(
        core.snapshot().data_directory.join("weather-native.json"),
        serde_json::to_vec_pretty(&reports).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
