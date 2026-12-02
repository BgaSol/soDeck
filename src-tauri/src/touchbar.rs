//! Window-local Touch Bar projection. Business actions return to the core host UI.
use crate::{tab_navigation::Target, workspaces::Context};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Mutex};
#[cfg(target_os = "macos")]
use tauri::{Emitter, Manager};

#[cfg(target_os = "macos")]
mod macos;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    Console,
    Connect,
    Workspace {
        context: Context,
    },
    Page {
        target: Target,
        #[serde(rename = "viewId")]
        view_id: String,
    },
    Create {
        target: Target,
        #[serde(rename = "actionKey")]
        action_key: String,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Item {
    id: String,
    title: String,
    detail: String,
    selected: bool,
    enabled: bool,
    action: Action,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Create {
    title: String,
    enabled: bool,
    reason: String,
    #[serde(default)]
    busy: bool,
    action: Action,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Projection {
    #[serde(default)]
    language: crate::localization::Language,
    enabled: bool,
    management: bool,
    context_key: String,
    workspace_title: String,
    servers: Vec<Item>,
    pages: Vec<Item>,
    create: Option<Create>,
    #[serde(default)]
    live_ids: Vec<String>,
}
#[derive(Clone, Default)]
struct Document {
    generation: u64,
    revision: u64,
    projection: Option<Projection>,
}
#[derive(Default)]
struct Registry {
    sequence: u64,
    documents: HashMap<String, Document>,
}
impl Registry {
    fn begin(&mut self, window: &str) -> u64 {
        self.sequence += 1;
        self.documents.insert(
            window.into(),
            Document {
                generation: self.sequence,
                ..Document::default()
            },
        );
        self.sequence
    }
    fn publish(
        &mut self,
        window: &str,
        generation: u64,
        revision: u64,
        projection: Projection,
    ) -> Result<(), String> {
        let text = |key: &str, fallback: &str| {
            crate::localization::text(projection.language, key, &serde_json::json!({}), fallback)
        };
        let document = self
            .documents
            .get_mut(window)
            .filter(|d| d.generation == generation)
            .ok_or_else(|| {
                text(
                    "native.touchbar.documentChanged",
                    "The Touch Bar document changed",
                )
            })?;
        if revision <= document.revision {
            return if revision == document.revision
                && document.projection.as_ref() == Some(&projection)
            {
                Ok(())
            } else {
                Err(text(
                    "native.touchbar.projectionChanged",
                    "The Touch Bar projection changed",
                ))
            };
        }
        document.revision = revision;
        document.projection = Some(projection);
        Ok(())
    }
}
#[derive(Default)]
pub struct TouchBar {
    registry: Mutex<Registry>,
}
impl TouchBar {
    #[cfg(target_os = "macos")]
    pub fn verify_native(handle: &tauri::AppHandle) -> Result<(), String> {
        let (send, receive) = std::sync::mpsc::channel();
        let native = handle.clone();
        handle
            .run_on_main_thread(move || {
                let _ = send.send(macos::verify(&native));
            })
            .map_err(|e| e.to_string())?;
        receive
            .recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|_| "Touch Bar 原生验收未返回".to_owned())?
    }
    pub fn page_started(&self, handle: &tauri::AppHandle, window: &str) {
        self.registry.lock().unwrap().begin(window);
        self.refresh(handle, window);
    }
    pub fn destroyed(&self, handle: &tauri::AppHandle, window: &str) {
        self.registry.lock().unwrap().documents.remove(window);
        self.refresh(handle, window);
    }
    #[cfg(target_os = "macos")]
    fn document(&self, window: &str) -> Option<Document> {
        self.registry.lock().unwrap().documents.get(window).cloned()
    }
    pub fn refresh(&self, handle: &tauri::AppHandle, window: &str) {
        #[cfg(target_os = "macos")]
        {
            let handle = handle.clone();
            let owner = handle.clone();
            let window = window.to_owned();
            let _ = owner.run_on_main_thread(move || macos::update(&handle, &window));
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (handle, window);
    }
    #[cfg(target_os = "macos")]
    fn emit_action(
        &self,
        handle: &tauri::AppHandle,
        window: &str,
        generation: u64,
        revision: u64,
        action: Action,
    ) -> Result<(), String> {
        let shell = handle.state::<crate::desktop_shell::DesktopShell>();
        let text = |key: &str, fallback: &str| shell.text(key, fallback);
        let document = self.document(window).ok_or_else(|| {
            text(
                "native.touchbar.windowClosed",
                "The Touch Bar window has closed",
            )
        })?;
        let projection = document
            .projection
            .as_ref()
            .filter(|p| p.enabled)
            .ok_or_else(|| {
                text(
                    "native.touchbar.unavailable",
                    "Touch Bar is not available right now",
                )
            })?;
        if document.generation != generation || document.revision != revision {
            return Err(text(
                "native.touchbar.clickExpired",
                "The Touch Bar action expired",
            ));
        }
        let valid = action == Action::Connect
            || projection
                .servers
                .iter()
                .chain(&projection.pages)
                .any(|i| i.enabled && i.action == action)
            || projection
                .create
                .as_ref()
                .is_some_and(|c| c.enabled && c.action == action);
        if !valid {
            return Err(text(
                "native.touchbar.actionChanged",
                "The Touch Bar action changed",
            ));
        }
        handle.emit_to(window,"touchbar-action",serde_json::json!({"documentGeneration":generation,"projectionRevision":revision,"action":action})).map_err(|e|e.to_string())
    }
}

#[tauri::command]
pub fn touchbar_state(window: tauri::WebviewWindow, state: tauri::State<TouchBar>) -> u64 {
    let mut registry = state.registry.lock().unwrap();
    registry
        .documents
        .get(window.label())
        .map(|d| d.generation)
        .unwrap_or_else(|| registry.begin(window.label()))
}
#[tauri::command]
pub fn touchbar_publish(
    handle: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: tauri::State<TouchBar>,
    document_generation: u64,
    projection_revision: u64,
    projection: Projection,
) -> Result<(), String> {
    if projection.servers.len() + projection.pages.len() > 16384
        || serde_json::to_vec(&projection)
            .map_err(|e| e.to_string())?
            .len()
            > 16 * 1024 * 1024
    {
        return Err(crate::localization::text(
            projection.language,
            "native.touchbar.limit",
            &serde_json::json!({}),
            "The Touch Bar projection exceeds its limit",
        ));
    }
    state.registry.lock().unwrap().publish(
        window.label(),
        document_generation,
        projection_revision,
        projection,
    )?;
    state.refresh(&handle, window.label());
    Ok(())
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq)]
enum ControlAction {
    Host(Action),
    Toggle,
    Previous,
    Next,
    None,
}
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Control {
    title: String,
    detail: String,
    enabled: bool,
    selected: bool,
    width: f64,
    action: ControlAction,
}
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct Presentation {
    servers: bool,
    offset: usize,
    context: String,
    selected: Vec<String>,
    numbers: HashMap<String, usize>,
    sequence: usize,
    reveal: bool,
}
#[cfg(any(target_os = "macos", test))]
impl Presentation {
    fn update(&mut self, p: &Projection) {
        let selected = p
            .servers
            .iter()
            .chain(&p.pages)
            .filter(|i| i.selected)
            .map(|i| i.id.clone())
            .collect::<Vec<_>>();
        if self.context != p.context_key {
            self.servers = p.management;
            self.offset = 0;
            self.context = p.context_key.clone();
            self.reveal = true;
        }
        if self.selected != selected {
            self.offset = 0;
            self.selected = selected;
            self.reveal = true;
        }
        self.numbers.retain(|id, _| {
            p.live_ids.contains(id) || p.servers.iter().chain(&p.pages).any(|i| i.id == *id)
        });
        for item in p.servers.iter().chain(&p.pages) {
            if !self.numbers.contains_key(&item.id) {
                self.sequence += 1;
                self.numbers.insert(item.id.clone(), self.sequence);
            }
        }
    }
    fn controls(&mut self, p: &Projection, width: f64) -> Vec<Control> {
        let t = |key: &str, fallback: &str| {
            crate::localization::text(p.language, key, &serde_json::json!({}), fallback)
        };
        let servers = self.servers || p.management;
        let items = if servers { &p.servers } else { &p.pages };
        let context_width = if width < 480.0 { 76.0 } else { 114.0 };
        let create_width = if width < 480.0 { 88.0 } else { 100.0 };
        let count =
            (((width - context_width - create_width - 18.0) / 96.0).floor() as usize).clamp(1, 4);
        let overflow = items.len() > count;
        let count = if overflow {
            (((width - context_width - create_width - 102.0) / 88.0).floor() as usize).clamp(1, 4)
        } else {
            count
        };
        if self.reveal {
            if let Some(index) = items.iter().position(|i| i.selected) {
                self.offset = index.saturating_sub(count - 1);
            }
            self.reveal = false;
        }
        self.offset = self.offset.min(items.len().saturating_sub(count));
        let label = if servers {
            if p.management {
                t("native.touchbar.servers", "Servers")
            } else {
                t("native.touchbar.return", "Back to pages")
            }
        } else {
            crate::localization::text(
                p.language,
                "native.touchbar.switch",
                &serde_json::json!({"name":shorten(&p.workspace_title,9)}),
                "Switch",
            )
        };
        let mut controls = vec![Control {
            title: label,
            detail: t(
                "native.touchbar.switchHint",
                "Switch server tabs or return to pages",
            ),
            enabled: p.enabled && !p.management,
            selected: false,
            width: context_width,
            action: ControlAction::Toggle,
        }];
        let pager_width = if overflow { 72.0 } else { 0.0 };
        let gaps = 6.0 * (count + if overflow { 3 } else { 1 }) as f64;
        let tab_width = ((width - context_width - create_width - pager_width - gaps)
            / count as f64)
            .clamp(44.0, 150.0);
        if items.is_empty() {
            controls.push(Control {
                title: t("native.touchbar.empty", "No tabs"),
                detail: String::new(),
                enabled: false,
                selected: false,
                width: tab_width,
                action: ControlAction::None,
            });
        }
        for item in items.iter().skip(self.offset).take(count) {
            let limit = ((tab_width - 18.0) / 12.0).floor().max(2.0) as usize;
            let base = shorten(&item.title, limit);
            let collision = items
                .iter()
                .filter(|i| shorten(&i.title, limit) == base)
                .count()
                > 1;
            let title = if collision {
                format!(
                    "{} · {}",
                    shorten(&item.title, limit.saturating_sub(3).max(1)),
                    self.numbers[&item.id]
                )
            } else {
                base
            };
            controls.push(Control {
                title,
                detail: format!("{} · {}", item.title, item.detail),
                enabled: p.enabled && item.enabled,
                selected: item.selected,
                width: tab_width,
                action: ControlAction::Host(item.action.clone()),
            });
        }
        if overflow {
            controls.push(Control {
                title: t("native.touchbar.previous", "Previous"),
                detail: t(
                    "native.touchbar.previousHint",
                    "Show the previous page of tabs without changing the content",
                ),
                enabled: p.enabled && self.offset > 0,
                selected: false,
                width: 36.0,
                action: ControlAction::Previous,
            });
            controls.push(Control {
                title: t("native.touchbar.next", "Next"),
                detail: t(
                    "native.touchbar.nextHint",
                    "Show the next page of tabs without changing the content",
                ),
                enabled: p.enabled && self.offset + count < items.len(),
                selected: false,
                width: 36.0,
                action: ControlAction::Next,
            });
        }
        let (title, detail, enabled, action) = if servers {
            (
                t("native.touchbar.connect", "+ Connect"),
                t("native.touchbar.connectHint", "Choose a server on screen"),
                p.enabled,
                Action::Connect,
            )
        } else if let Some(create) = &p.create {
            (
                if create.enabled {
                    t("native.touchbar.create", "+ New page")
                } else if create.busy {
                    t("native.touchbar.creating", "Creating…")
                } else {
                    t("native.touchbar.create", "+ New page")
                },
                format!("{} · {}", create.title, create.reason),
                p.enabled && create.enabled,
                create.action.clone(),
            )
        } else {
            (
                t("native.touchbar.create", "+ New page"),
                t(
                    "native.touchbar.noCreate",
                    "No default create action is available",
                ),
                false,
                Action::Connect,
            )
        };
        controls.push(Control {
            title,
            detail,
            enabled,
            selected: false,
            width: create_width,
            action: ControlAction::Host(action),
        });
        controls
    }
    fn activate(&mut self, action: &ControlAction) {
        match action {
            ControlAction::Toggle => {
                self.servers = !self.servers;
                self.offset = 0;
                self.reveal = true;
            }
            ControlAction::Previous => self.offset = self.offset.saturating_sub(1),
            ControlAction::Next => self.offset += 1,
            _ => {}
        }
    }
}
#[cfg(any(target_os = "macos", test))]
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.into()
    } else {
        s.chars()
            .take(max.saturating_sub(1))
            .chain(std::iter::once('…'))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn projection() -> Projection {
        Projection {
            language: crate::localization::Language::ZhCn,
            enabled: true,
            management: false,
            context_key: "work".into(),
            workspace_title: "生产 Web".into(),
            servers: vec![],
            pages: vec![],
            create: None,
            live_ids: vec![],
        }
    }
    #[test]
    fn document_and_revision_reject_old_publish() {
        let mut registry = Registry::default();
        let first = registry.begin("main");
        registry.publish("main", first, 2, projection()).unwrap();
        assert!(registry.publish("main", first, 1, projection()).is_err());
        let other = registry.begin("work");
        let next = registry.begin("main");
        assert_ne!(first, next);
        assert!(registry.publish("main", first, 3, projection()).is_err());
        registry.publish("work", other, 1, projection()).unwrap();
        registry.publish("main", next, 1, projection()).unwrap();
    }
    #[test]
    fn paging_keeps_selection_and_numbers_stable() {
        let mut p = projection();
        for i in 0..11 {
            p.pages.push(Item {
                id: format!("v{i}"),
                title: "终端".into(),
                detail: String::new(),
                selected: i == 0,
                enabled: true,
                action: Action::Console,
            });
        }
        let mut display = Presentation::default();
        display.update(&p);
        let number = display.numbers["v3"];
        let mut seen = std::collections::HashSet::new();
        for _ in 0..12 {
            for control in display.controls(&p, 640.0) {
                if matches!(control.action, ControlAction::Host(Action::Console)) {
                    seen.insert(control.title);
                }
            }
            display.activate(&ControlAction::Next);
        }
        assert_eq!(seen.len(), 11);
        assert!(p.pages[0].selected);
        p.pages.remove(1);
        display.update(&p);
        assert_eq!(display.numbers["v3"], number);
    }
    #[test]
    fn language_changes_labels_without_changing_targets_or_busy_state() {
        let mut p = projection();
        p.create = Some(Create {
            title: "操作 Save".into(),
            enabled: false,
            reason: "原始原因".into(),
            busy: true,
            action: Action::Console,
        });
        let mut display = Presentation::default();
        display.update(&p);
        let chinese = display.controls(&p, 640.0);
        p.language = crate::localization::Language::En;
        let english = display.controls(&p, 640.0);
        assert_eq!(chinese.last().unwrap().title, "正在新建");
        assert_eq!(english.last().unwrap().title, "Creating…");
        assert_eq!(english.last().unwrap().detail, "操作 Save · 原始原因");
        assert!(chinese
            .iter()
            .zip(&english)
            .all(|(a, b)| a.action == b.action && a.enabled == b.enabled));
    }
}
