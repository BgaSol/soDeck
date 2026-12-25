use super::{api, tasks::Tasks, EditorHost, Views};
use sodeck_plugin_client::Client;
use std::{thread, time::Duration};

// The host starts a new view idle. A rebind can inherit a previous value.
pub struct Busy {
    confirmed: Option<bool>,
    desired: bool,
    sending: bool,
}

impl Busy {
    pub fn idle() -> Self {
        Self {
            confirmed: Some(false),
            desired: false,
            sending: false,
        }
    }

    pub fn rebind(&mut self) {
        self.confirmed = None;
    }
}

// Recompute under the same lock that serializes batch acceptance. The publisher
// never holds a view, editor or queue lock while waiting for the host.
pub fn sync(client: &Client, views: &Views, editors: &EditorHost, tasks: &Tasks, id: &str) {
    let mut all = views.lock().unwrap();
    let Some(view) = all.get_mut(id) else { return };
    if view.ended {
        return;
    }
    let state = &mut view.busy;
    state.desired = tasks.busy(id) || editors.view(id).is_ok_and(|editor| editor.busy);
    if state.sending || state.confirmed == Some(state.desired) {
        return;
    }
    state.sending = true;
    let (client, views, id) = (client.clone(), views.clone(), id.to_owned());
    if thread::Builder::new()
        .name("files-busy".into())
        .spawn(move || publish(client, views, id))
        .is_err()
    {
        state.sending = false;
    }
}

fn publish(client: Client, views: Views, id: String) {
    let mut failures = 0;
    loop {
        let (context, busy) = {
            let mut all = views.lock().unwrap();
            let Some(view) = all.get_mut(&id) else { return };
            if view.ended || view.busy.confirmed == Some(view.busy.desired) || client.is_closed() {
                view.busy.sending = false;
                return;
            }
            (view.context.clone(), view.busy.desired)
        };
        let result = client.request(api::call::UpdateView(api::UpdateView {
            view_id: id.clone(),
            metadata: api::ViewMetadata {
                busy: Some(busy),
                ..Default::default()
            },
        }));
        let mut all = views.lock().unwrap();
        let Some(view) = all.get_mut(&id) else { return };
        // A lost acknowledgement may have been applied, even if desired has
        // since reverted. Reassert the latest value before going idle.
        let delivered = view.context == context && result.is_ok_and(|r| r["accepted"] == true);
        view.busy.confirmed = delivered.then_some(busy);
        if delivered || busy != view.busy.desired || view.context != context {
            failures = 0;
            continue;
        }
        let Some(delay) = [100, 500].get(failures) else {
            view.busy.sending = false;
            return;
        };
        failures += 1;
        drop(all);
        thread::sleep(Duration::from_millis(*delay));
    }
}
