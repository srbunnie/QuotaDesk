mod mcp;

use quotadesk_quota_reader::{IDENTIFIER, ReadError, Refresh, Selection, read_projection};
use serde_json::{Value, json};
use std::{env, path::PathBuf, process::ExitCode, time::Duration};
use time::OffsetDateTime;

/// Agents give up on a tool that takes a minute.
const REFRESH_LIMIT: Duration = Duration::from_secs(30);
const REFRESH_CHECK: Duration = Duration::from_millis(250);

fn directory() -> Option<PathBuf> {
    let root = if cfg!(windows) {
        PathBuf::from(env::var_os("LOCALAPPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(env::var_os("HOME")?).join("Library/Application Support")
    } else if let Some(path) = env::var_os("XDG_DATA_HOME") {
        PathBuf::from(path)
    } else {
        PathBuf::from(env::var_os("HOME")?).join(".local/share")
    };
    Some(root.join(IDENTIFIER).join("quota-reader"))
}

async fn quota(
    allow: Option<&[&str]>,
    compact: bool,
    refresh: bool,
) -> Result<(u8, Value), ReadError> {
    let directory = directory().ok_or(ReadError::LocalUnavailable)?;
    let selection = allow.map_or(Selection::All, Selection::Routes);
    let projection = if refresh {
        let mut refresh = Refresh::ask(&directory, selection, REFRESH_LIMIT)?;
        while !refresh.settled() {
            tokio::time::sleep(REFRESH_CHECK).await;
        }
        refresh.read()?
    } else {
        read_projection(&directory, selection, OffsetDateTime::now_utc())?
    };
    let code = projection.exit_code();
    let value = if compact {
        projection.compact()
    } else {
        serde_json::to_value(&projection).map_err(|_| ReadError::InvalidSnapshot)?
    };
    Ok((code, value))
}

fn error_response(error: ReadError) -> (u8, Value) {
    let (code, reason) = error.response();
    (code, json!({"v": 1, "error": reason}))
}

async fn run(args: &[String]) -> Result<(u8, Value), ReadError> {
    let (args, refresh) = match args {
        [args @ .., last] if last == "--refresh" => (args, true),
        _ => (args, false),
    };
    let (allow, format) = match args {
        [command, all, format] if command == "quota" && all == "--all" => (None, format),
        [command, flag, routes, format] if command == "quota" && flag == "--allow" => {
            (Some(routes.split(',').collect::<Vec<_>>()), format)
        }
        _ => return Err(ReadError::InvalidInput),
    };
    let compact = match format.as_str() {
        "--json" => false,
        "--compact" => true,
        _ => return Err(ReadError::InvalidInput),
    };
    quota(allow.as_deref(), compact, refresh).await
}

fn main() -> ExitCode {
    let args: Option<Vec<_>> = env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().ok())
        .collect();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let answer = match (&runtime, &args) {
        (Ok(runtime), Some(args)) if args == &["mcp", "--stdio"] => {
            return ExitCode::from(if runtime.block_on(mcp::serve()).is_ok() {
                0
            } else {
                5
            });
        }
        (Ok(runtime), Some(args)) => runtime.block_on(run(args)),
        (Err(_), _) => Err(ReadError::LocalUnavailable),
        (_, None) => Err(ReadError::InvalidInput),
    };
    let (code, value) = answer.unwrap_or_else(error_response);
    println!("{value}");
    ExitCode::from(code)
}
