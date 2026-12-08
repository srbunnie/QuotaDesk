use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/srbunnie/QuotaDesk/releases/latest";
const LATEST_RELEASE_PAGE: &str = "https://github.com/srbunnie/QuotaDesk/releases/latest";
const MAX_RELEASE_BYTES: usize = 512 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

#[derive(Serialize)]
pub(crate) struct AppUpdate {
    latest_version: String,
    available: bool,
}

#[tauri::command]
pub(crate) async fn check_app_update() -> Result<AppUpdate, String> {
    let unavailable = || "Não foi possível consultar a versão publicada no GitHub.".to_owned();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("QuotaDesk")
        .build()
        .map_err(|_| unavailable())?;
    let mut response = client
        .get(LATEST_RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| unavailable())?;

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if body.len().saturating_add(chunk.len()) > MAX_RELEASE_BYTES {
            return Err(unavailable());
        }
        body.extend_from_slice(&chunk);
    }
    let release: Release = serde_json::from_slice(&body).map_err(|_| unavailable())?;
    let version = Version::parse(release.tag_name.trim_start_matches('v'))
        .map_err(|_| "O GitHub retornou uma versão inválida.".to_owned())?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))
        .map_err(|_| "Não foi possível identificar a versão instalada.".to_owned())?;
    Ok(AppUpdate {
        available: version.cmp_precedence(&current).is_gt(),
        latest_version: version.to_string(),
    })
}

#[tauri::command]
pub(crate) fn open_app_releases() -> Result<(), String> {
    crate::mcp::open_external_url(LATEST_RELEASE_PAGE)
}

#[tauri::command]
pub(crate) fn open_provider_update_guide(provider: String) -> Result<(), String> {
    let url = match provider.as_str() {
        "codex" => "https://developers.openai.com/codex/cli/",
        "claude" => "https://code.claude.com/docs/en/setup",
        "antigravity" => "https://antigravity.google/download",
        "opencode" => "https://opencode.ai/docs/",
        _ => return Err("Este provedor não tem um guia de atualização cadastrado.".into()),
    };
    crate::mcp::open_external_url(url)
}
