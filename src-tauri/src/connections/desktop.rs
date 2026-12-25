use super::{Answer, DesktopConnectionView, DisconnectionRecord};
use crate::{desktop_shell::DesktopShell, windows::DesktopWindows, workspaces::Context};
use serde::Deserialize;
use tauri::{Manager, State, WebviewWindow};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Command {
    #[serde(rename_all = "camelCase")]
    Start {
        server_id: String,
        #[serde(default)]
        expected_context: Option<Context>,
    },
    #[serde(rename_all = "camelCase")]
    Join {
        server_id: String,
        attempt_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Cancel {
        attempt_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Answer {
        attempt_id: String,
        question_id: String,
        answer: Answer,
    },
    Disconnect {
        context: Context,
    },
    Focus {
        context: Context,
    },
    Snapshot,
}
#[tauri::command]
pub async fn connection(
    window: WebviewWindow,
    desktop: State<'_, DesktopWindows>,
    command: Command,
) -> Result<Vec<DesktopConnectionView>, String> {
    let core = desktop.core.clone();
    let label = window.label().to_owned();
    let focus = match command {
        Command::Start {
            server_id,
            expected_context,
        } => {
            if let Some(context) = expected_context {
                if context.server_id != server_id {
                    return Err("invalidContext".into());
                }
                core.reconnect_connection(&label, &context)?.context
            } else {
                core.start_connection(&label, &server_id)?.context
            }
        }
        Command::Join {
            server_id,
            attempt_id,
        } => {
            core.join_connection(&label, &server_id, &attempt_id)?;
            None
        }
        Command::Cancel { attempt_id } => {
            core.cancel_connection(&label, &attempt_id)?;
            None
        }
        Command::Answer {
            attempt_id,
            question_id,
            answer,
        } => {
            core.answer_connection(&label, &attempt_id, &question_id, answer)?;
            None
        }
        Command::Disconnect { context } => {
            core.disconnect_connection(&label, &context)?;
            None
        }
        Command::Focus { context } => Some(context),
        Command::Snapshot => None,
    };
    if let Some(context) = focus {
        let mut state = core.workspace_state();
        state.validate_identity(&context)?;
        let owner = state.owner(&context.workspace_id).ok_or_else(|| {
            super::localization::text(
                core.locale().language,
                "workspaceClosed",
                &serde_json::json!({}),
                "工作区已关闭",
            )
        })?;
        state.activate(&owner, Some(&context.workspace_id))?;
        drop(state);
        window
            .state::<DesktopShell>()
            .present(window.app_handle(), &owner, true)?;
        core.workspace_changed();
    }
    Ok(core.desktop_connection_views())
}

#[tauri::command]
pub async fn connection_disconnection(
    desktop: State<'_, DesktopWindows>,
    context: Context,
) -> Result<DisconnectionRecord, String> {
    desktop.core.connection_disconnection(&context)
}
