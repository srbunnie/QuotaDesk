//! Says which tools exist on this computer, so the first run can suggest them.
//! Only looks for files and folders: opens none, starts nothing, uses no network.

use serde::Serialize;

#[derive(Debug, PartialEq, Serialize)]
pub struct LocalTool {
    id: &'static str,
    found: bool,
}

#[tauri::command]
pub async fn local_tools() -> Result<Vec<LocalTool>, String> {
    // The search touches the disk, which can be slow right after the computer starts.
    tauri::async_runtime::spawn_blocking(detect)
        .await
        .map_err(|_| "Não foi possível conferir as ferramentas deste computador".to_owned())
}

pub fn detect() -> Vec<LocalTool> {
    vec![
        LocalTool {
            id: "codex",
            found: crate::codex::is_installed(),
        },
        LocalTool {
            id: "claude",
            found: crate::claude::is_installed(),
        },
        LocalTool {
            id: "antigravity",
            found: crate::antigravity::is_installed(),
        },
    ]
}

impl LocalTool {
    pub fn describe(&self) -> String {
        let state = if self.found {
            "encontrado"
        } else {
            "não encontrado"
        };
        format!("{} {state}", self.id)
    }
}
