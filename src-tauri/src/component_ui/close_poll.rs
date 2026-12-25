use super::*;
impl AppCore {
    pub fn ui_close_poll(&self, window: &str, token: &str, save: bool) -> Result<Value, String> {
        self.component_close_owner(window, token)?;
        let views = {
            let ui = self.ui_state();
            let plan = ui.lifecycle.operations.get(token).ok_or_else(|| {
                self.text(
                    "component.feedback.close.confirmation.expired",
                    &json!({}),
                    "关闭确认已失效",
                )
            })?;
            plan.views
                .iter()
                .map(|id| ui.view(id).cloned())
                .collect::<Result<Vec<_>, _>>()?
        };
        let mut waiting = Vec::new();
        for view in views {
            let file_pending = if save {
                false
            } else {
                self.files.cancel_pending(&view.id)
            };
            let reply = self.ui_close_call(
                &view,
                "ui.beforeClose",
                if save {
                    Value::Null
                } else {
                    json!({"cancelTasks":true})
                },
                std::time::Duration::from_secs(5),
            );
            let reply = match reply {
                Ok(reply) => reply,
                Err(error) if save => return Err(error.to_string()),
                Err(_) => {
                    let fallback = json!({"metadata":{"busy":false}});
                    self.ui_state().apply_metadata(
                        &view.id,
                        &fallback["metadata"],
                        MetadataSource::Reply(&view),
                    )?;
                    fallback
                }
            };
            if file_pending
                || reply["metadata"]["busy"] == true
                || (save && reply["metadata"]["dirty"] == true)
            {
                waiting.push(json!({"id":view.id,"title":view.title,"busy":reply["metadata"]["busy"],"dirty":reply["metadata"]["dirty"]}));
            }
        }
        Ok(json!({"waiting":waiting}))
    }
}
