//! Logical mounts run independently of browser surfaces, with two bounded workers.
use super::*;
use std::{
    sync::{atomic::Ordering, mpsc, Arc},
    time::{Duration, Instant},
};

const WORKERS: usize = 2;
type MountKey = (String, String, u64);

fn mount_key(view: &View) -> MountKey {
    (
        view.plugin_instance_id.clone(),
        view.id.clone(),
        view.context.generation,
    )
}

#[derive(Default)]
struct Mounts {
    // Only the monitor assigns slots and takes them back from the completion queue.
    active: usize,
    entries: HashMap<MountKey, (u8, Option<Instant>)>,
}

impl Mounts {
    fn complete(&mut self, key: MountKey, ok: bool, now: Instant) {
        self.active -= 1;
        if let Some((attempt, retry)) = self.entries.get_mut(&key) {
            *retry = if ok || *attempt >= 3 {
                None
            } else {
                Some(now + Duration::from_secs(if *attempt == 1 { 1 } else { 5 }))
            };
        }
    }

    fn plan(&mut self, ui: &Runtime, now: Instant, closing: bool) -> (Vec<View>, Option<Instant>) {
        let mut live = HashSet::new();
        let mut jobs = Vec::new();
        let mut next = None;
        for (workspace, w) in &ui.workspaces {
            let frozen = closing || ui.frozen(workspace);
            for view in &w.views {
                let Some(definition) = ui.definitions.get(&view.definition_key) else {
                    continue;
                };
                if !definition.definition.background_on_workspace
                    || definition.plugin_instance_id != view.plugin_instance_id
                {
                    continue;
                }
                let key = mount_key(view);
                // A cancelled close must not recreate a mount or reset its retry budget.
                live.insert(key.clone());
                if frozen || !definition.available || self.active >= WORKERS {
                    continue;
                }
                let (attempt, retry) = self.entries.entry(key).or_insert((0, Some(now)));
                let Some(at) = *retry else { continue };
                if at > now {
                    next = Some(next.map_or(at, |d: Instant| d.min(at)));
                    continue;
                }
                *attempt += 1;
                *retry = None;
                self.active += 1;
                jobs.push(view.clone());
            }
        }
        self.entries.retain(|k, _| live.contains(k));
        // While saturated, only completion can make a retry runnable.
        (jobs, if self.active < WORKERS { next } else { None })
    }
}

pub(crate) fn start_background(core: &Arc<AppCore>) {
    let (tx, rx) = mpsc::sync_channel(1);
    *core.background_wake.lock().unwrap() = Some(tx);
    let weak = Arc::downgrade(core);
    std::thread::spawn(move || {
        let (done, completed) = mpsc::sync_channel(WORKERS);
        let mut mounts = Mounts::default();
        let mut background = None;
        while let Some(core) = weak.upgrade() {
            let now = Instant::now();
            if core.background_dirty.swap(false, Ordering::AcqRel)
                || background.is_some_and(|at| at <= now)
            {
                for (key, ok) in completed.try_iter() {
                    mounts.complete(key, ok, now);
                }
                core.expire_close_inputs(now);
                let executions = core.executions.reap(now);
                let (jobs, retry, close) = {
                    let ui = core.ui_state();
                    let (jobs, retry) = mounts.plan(&ui, now, core.is_closing());
                    let close = ui
                        .lifecycle
                        .next_deadline(crate::core::now(), Instant::now());
                    (jobs, retry, close)
                };
                for view in jobs {
                    let done = done.clone();
                    let weak = weak.clone();
                    std::thread::spawn(move || {
                        let Some(core) = weak.upgrade() else { return };
                        let ok = mount(&core, &view);
                        let _ = done.send((mount_key(&view), ok));
                        core.wake_background();
                    });
                }
                background = [executions, retry, close].into_iter().flatten().min();
            }
            let changes = core.deliver_view_changes(Instant::now());
            let console = core.deliver_console_changes(Instant::now());
            // The only wake sender belongs to the core. Drop the strong reference
            // before sleeping so shutdown can disconnect even without a deadline.
            drop(core);
            match background.into_iter().chain(changes).chain(console).min() {
                Some(deadline) => {
                    let _ = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
                }
                None => {
                    if rx.recv().is_err() {
                        break;
                    }
                }
            }
        }
    });
}

fn mount(core: &AppCore, view: &View) -> bool {
    let response = core
        .ui_create_view(view)
        .and_then(|_| core.ui_plugin_call(view, "ui.getView", Value::Null));
    let mut ui = core.ui_state();
    let Some(current) = ui
        .workspaces
        .get_mut(&view.context.workspace_id)
        .and_then(|w| w.views.iter_mut().find(|v| v.id == view.id))
    else {
        return false;
    };
    if !current.same_binding(view) {
        return false;
    }
    match response {
        Ok(data) => {
            current.error = None;
            ui.apply_metadata(&view.id, &data["metadata"], MetadataSource::Reply(view))
                .is_ok()
        }
        Err(error) => {
            current.error = Some(error.to_string());
            false
        }
    }
}

impl AppCore {
    pub(crate) fn wake_background(&self) {
        // Remember background work even if a console wake is already queued.
        self.background_dirty.store(true, Ordering::Release);
        self.wake_monitor();
    }

    pub(crate) fn wake_monitor(&self) {
        if let Some(tx) = self.background_wake.lock().unwrap().as_ref() {
            let _ = tx.try_send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(count: usize) -> Runtime {
        let mut ui = Runtime::open(&std::env::temp_dir().join("sodeck-background-test")).unwrap();
        let key = "plugin:status".to_owned();
        ui.definitions.insert(
            key.clone(),
            Registered {
                definition: serde_json::from_value(json!({
                    "id":"status", "title":"Status", "icon":"activity", "container":"sidebar",
                    "instancePolicy":"perWorkspace", "backgroundOnWorkspace":true
                }))
                .unwrap(),
                key: key.clone(),
                plugin_id: "plugin".into(),
                plugin_name: "Plugin".into(),
                plugin_instance_id: "instance".into(),
                entry: "index.html".into(),
                available: true,
                icon_url: None,
                view_changes: true,
            },
        );
        for i in 0..count {
            let workspace = format!("workspace-{i}");
            ui.workspaces
                .entry(workspace.clone())
                .or_default()
                .views
                .push(View {
                    id: format!("view-{i}"),
                    calls: Default::default(),
                    creation: Default::default(),
                    busy_updates: Default::default(),
                    attaching: Default::default(),
                    definition_key: key.clone(),
                    plugin_id: "plugin".into(),
                    plugin_instance_id: "instance".into(),
                    context: Context {
                        workspace_id: workspace,
                        server_id: "server".into(),
                        connection_id: "connection".into(),
                        generation: 1,
                    },
                    resource_key: None,
                    parent_view_id: None,
                    params: Value::Null,
                    title: "Status".into(),
                    dirty: false,
                    title_message: None,
                    busy: false,
                    error: None,
                    last_used: 0,
                    ui_requested: false,
                    ended_target: None,
                });
        }
        ui
    }

    #[test]
    fn console_deadlines_run_without_a_store_snapshot_even_when_closing() {
        let root = std::env::temp_dir().join(format!("sodeck-mount-wake-{}", std::process::id()));
        let core = AppCore::open(root.clone(), "test".into()).unwrap();
        let (tx, rx) = mpsc::channel();
        core.set_listener(Arc::new(move |event, value| {
            if event == "console-changed" {
                let _ = tx.send(value);
            }
        }));
        core.register_console("main", "test".into());
        // Hold the store across delivery. A monitor that still takes a full
        // snapshot would stall here until the test times out.
        let store = core.store.lock().unwrap();
        for (sequence, closing) in [(1, false), (2, true)] {
            core.set_closing(closing);
            core.application_changed();
            let message = rx.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(message["sequence"], sequence);
            assert_eq!(message["domains"], json!(["application"]));
            core.console_ack("main", "test", sequence);
        }
        drop(store);
        // The console and the mount monitor share a thread, not a deadline.
        // A console-only wake must not try to scan workspaces or their views.
        let ui = core.ui_state();
        core.application_changed();
        let delivered = rx.recv_timeout(Duration::from_secs(2));
        drop(ui);
        assert_eq!(delivered.unwrap()["sequence"], 3);
        core.set_closing(false);
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn frozen_workspaces_retain_their_existing_mounts_without_scheduling_retries() {
        use crate::lifecycle::{Action, Phase, Target};
        let root = std::env::temp_dir().join(format!("sodeck-mount-close-{}", std::process::id()));
        let core = AppCore::open(root.clone(), "test".into()).unwrap();
        core.register_close_host("main").unwrap();
        let mut op = core
            .close_prepare(
                "main",
                "mount-close",
                Target::Application {
                    action: Action::Exit,
                },
            )
            .unwrap();
        let mut ui = fixture(2);
        let mut mounts = Mounts::default();
        let now = Instant::now();
        let (jobs, _) = mounts.plan(&ui, now, false);
        op.ending_workspaces = ui.workspaces.keys().cloned().collect();
        ui.lifecycle.operations.insert(op.id.clone(), op.clone());
        let (frozen, deadline) = mounts.plan(&ui, now, false);
        assert!(frozen.is_empty() && deadline.is_none());
        mounts.complete(mount_key(&jobs[0]), true, now);
        mounts.complete(mount_key(&jobs[1]), false, now);
        let later = now + Duration::from_secs(3);
        let (frozen, deadline) = mounts.plan(&ui, later, false);
        assert!(frozen.is_empty() && deadline.is_none());
        ui.lifecycle.operations.get_mut(&op.id).unwrap().phase = Phase::Aborted;
        let (resumed, _) = mounts.plan(&ui, later, false);
        assert_eq!(resumed.len(), 1);
        assert_eq!(resumed[0].id, jobs[1].id);
        core.close_abort(&op.id);
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn retries_are_bounded_and_suspended_while_closing() {
        let mut mounts = Mounts::default();
        let ui = fixture(1);
        let start = Instant::now();
        for (at, retry) in [(0, Some(1)), (1, Some(6)), (6, None)] {
            let now = start + Duration::from_secs(at);
            let (jobs, deadline) = mounts.plan(&ui, now, false);
            assert_eq!(jobs.len(), 1);
            assert_eq!(deadline, None);
            mounts.complete(mount_key(&jobs[0]), false, now);
            let (jobs, deadline) = mounts.plan(&ui, now, false);
            assert!(jobs.is_empty());
            assert_eq!(deadline, retry.map(|s| start + Duration::from_secs(s)));
            let (jobs, deadline) = mounts.plan(&ui, now + Duration::from_secs(20), true);
            assert!(jobs.is_empty());
            assert_eq!(deadline, None);
        }
    }

    #[test]
    fn completion_releases_capacity_and_replaced_views_ignore_late_results() {
        let mut mounts = Mounts::default();
        let mut ui = fixture(3);
        let now = Instant::now();
        let (first, deadline) = mounts.plan(&ui, now, false);
        assert_eq!(first.len(), 2);
        assert_eq!(deadline, None);
        mounts.complete(mount_key(&first[0]), false, now);
        let (second, deadline) = mounts.plan(&ui, now, false);
        assert_eq!(second.len(), 1);
        assert_eq!(deadline, None, "worker completion wakes a saturated queue");
        let later = now + Duration::from_secs(2);
        assert_eq!(mounts.plan(&ui, later, false).1, None);
        mounts.complete(mount_key(&second[0]), true, later);
        let (retry, _) = mounts.plan(&ui, later, false);
        assert_eq!(retry[0].id, first[0].id);
        let mut context = first[1].context.clone();
        context.generation += 1;
        ui.rebind_context(&context);
        mounts.plan(&ui, later, false);
        mounts.complete(mount_key(&first[1]), true, later);
        let (replaced, _) = mounts.plan(&ui, later, false);
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].context, context);
        ui.workspaces.clear();
        mounts.complete(mount_key(&retry[0]), false, later);
        mounts.complete(mount_key(&replaced[0]), true, later);
        let (jobs, deadline) = mounts.plan(&ui, later, false);
        assert!(jobs.is_empty() && deadline.is_none());
        assert!(mounts.entries.is_empty());
    }
}
