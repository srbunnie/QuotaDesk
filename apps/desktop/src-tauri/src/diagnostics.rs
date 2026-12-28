//! What went wrong inside the app, kept on this computer. The user copies it when asking for
//! help; nothing is sent. No account names, balances, credentials, or folders of the user.

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};
use tauri::Manager;

const FAILURE_NAME: &str = "last-failure.json";
static FAILURE_PATH: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Deserialize, PartialEq, Serialize)]
struct Failure {
    at: String,
    version: String,
    /// Source file name and line. The failure's own message may quote data, so it is left out.
    place: String,
}

/// Records where an internal failure happened, before the usual handling.
pub fn record_failures_in(data_dir: &Path) {
    if FAILURE_PATH.set(data_dir.join(FAILURE_NAME)).is_err() {
        return;
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let (Some(path), Some(location)) = (FAILURE_PATH.get(), info.location()) {
            write_failure(path, &failure_at(location.file(), location.line()));
        }
        usual(info);
    }));
}

fn failure_at(file: &str, line: u32) -> Failure {
    let name = file.rsplit(['/', '\\']).next().unwrap_or_default();
    Failure {
        at: time::OffsetDateTime::now_utc()
            .replace_nanosecond(0)
            .ok()
            .and_then(|now| {
                now.format(&time::format_description::well_known::Rfc3339)
                    .ok()
            })
            .unwrap_or_default(),
        version: env!("CARGO_PKG_VERSION").into(),
        place: format!("{name}:{line}"),
    }
}

fn write_failure(path: &Path, failure: &Failure) {
    if let Ok(bytes) = serde_json::to_vec(failure) {
        let _ = std::fs::write(path, bytes);
    }
}

fn read_failure(path: &Path) -> Option<Failure> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[tauri::command]
pub async fn app_diagnostics(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let build = crate::app_build_info();
        let connections = app
            .state::<crate::connections::LocalDatabase>()
            .list()
            .map(|items| {
                items
                    .iter()
                    .map(|item| {
                        (
                            item.provider_id.clone(),
                            item.option_id.clone(),
                            item.enabled,
                        )
                    })
                    .collect()
            });
        report(
            &format!(
                "QuotaDesk {} {} · {}",
                build.version,
                build.commit.unwrap_or("sem identificação de build"),
                build.target
            ),
            tauri::webview_version().ok().as_deref(),
            &crate::local_tools::detect()
                .iter()
                .map(crate::local_tools::LocalTool::describe)
                .collect::<Vec<_>>(),
            connections,
            app.state::<crate::panel_watch::PanelWatch>().reloads(),
            FAILURE_PATH.get().and_then(|path| read_failure(path)),
        )
    })
    .await
    .map_err(|_| "Não foi possível reunir o diagnóstico".to_owned())
}

fn report(
    build: &str,
    webview: Option<&str>,
    tools: &[String],
    connections: Result<Vec<(String, String, bool)>, String>,
    reloads: u64,
    failure: Option<Failure>,
) -> String {
    let connections = match connections {
        Ok(items) if items.is_empty() => "nenhuma".to_owned(),
        Ok(items) => items
            .iter()
            .map(|(provider, option, enabled)| {
                let state = if *enabled { "ativa" } else { "desativada" };
                format!("{provider}/{option} {state}")
            })
            .collect::<Vec<_>>()
            .join(", "),
        Err(_) => "o banco local não respondeu".to_owned(),
    };
    let failure = failure.map_or_else(
        || "nenhuma registrada".to_owned(),
        |failure| {
            format!(
                "{} em {} (versão {})",
                failure.at, failure.place, failure.version
            )
        },
    );
    [
        build.to_owned(),
        format!("WebView2: {}", webview.unwrap_or("não identificado")),
        format!("Ferramentas: {}", tools.join(", ")),
        format!("Contas: {connections}"),
        format!("Painel recarregado desde a abertura: {reloads}"),
        format!("Última falha interna: {failure}"),
    ]
    .join("\n")
}

/// The app cannot start and has no window yet to say why.
pub fn explain_failed_start(reason: &str) {
    let text = format!(
        "O QuotaDesk não conseguiu abrir os dados deste computador.\n\n{reason}\n\nNada foi apagado. Confira se há espaço livre no disco, reinicie o computador e tente de novo."
    );
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(
                owner: *mut std::ffi::c_void,
                text: *const u16,
                caption: *const u16,
                kind: u32,
            ) -> i32;
        }
        const ERROR_ICON_IN_FRONT: u32 = 0x10 | 0x1_0000;
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, caption) = (wide(&text), wide("QuotaDesk"));
        // SAFETY: both strings end in NUL and outlive the call; no owner window is needed.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                ERROR_ICON_IN_FRONT,
            );
        }
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_keeps_the_place_without_the_folder_it_was_built_in() {
        for file in [
            r"D:\work\someone\.cargo\registry\src\rmcp\client.rs",
            "/work/someone/src/client.rs",
        ] {
            assert_eq!(failure_at(file, 42).place, "client.rs:42");
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FAILURE_NAME);
        assert_eq!(read_failure(&path), None);
        let failure = failure_at("mcp.rs", 7);
        write_failure(&path, &failure);
        assert_eq!(read_failure(&path), Some(failure));
        std::fs::write(&path, b"{\"at\": ").unwrap();
        assert_eq!(read_failure(&path), None);
    }

    #[test]
    fn the_report_names_connections_by_type_only() {
        let text = report(
            "QuotaDesk 1.2.3 abc · Windows x64",
            None,
            &["codex encontrado".into()],
            Ok(vec![
                ("claude".into(), "subscription".into(), true),
                ("openrouter".into(), "credits".into(), false),
            ]),
            2,
            None,
        );
        assert!(text.contains("Contas: claude/subscription ativa, openrouter/credits desativada"));
        assert!(text.contains("Painel recarregado desde a abertura: 2"));
        assert!(text.contains("Última falha interna: nenhuma registrada"));
        let broken = report("", None, &[], Err("D:\\work\\someone".into()), 0, None);
        assert!(!broken.contains("someone"));
    }
}
