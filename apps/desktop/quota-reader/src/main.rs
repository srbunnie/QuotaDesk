use quotadesk_quota_reader::{Projection, ReadError, read_projection};
use std::{env, path::PathBuf, process::ExitCode};
use time::OffsetDateTime;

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
    Some(
        root.join("com.quotadesk.opensource.dev")
            .join("quota-reader"),
    )
}

fn run() -> Result<Projection, ReadError> {
    let mut args = env::args_os().skip(1);
    let (Some(command), Some(flag), Some(allow), Some(format), None) = (
        args.next(),
        args.next(),
        args.next(),
        args.next(),
        args.next(),
    ) else {
        return Err(ReadError::InvalidInput);
    };
    if command != "quota" || flag != "--allow" || format != "--json" {
        return Err(ReadError::InvalidInput);
    }
    let allow = allow.to_str().ok_or(ReadError::InvalidInput)?;
    let directory = directory().ok_or(ReadError::LocalUnavailable)?;
    read_projection(&directory, allow, OffsetDateTime::now_utc())
}

fn print_error(error: ReadError) -> ExitCode {
    let (code, reason) = error.response();
    println!("{}", serde_json::json!({"v": 1, "error": reason}));
    ExitCode::from(code)
}

fn main() -> ExitCode {
    match run() {
        Ok(result) => match serde_json::to_string(&result) {
            Ok(line) => {
                println!("{line}");
                ExitCode::from(result.exit_code())
            }
            Err(_) => print_error(ReadError::InvalidSnapshot),
        },
        Err(error) => print_error(error),
    }
}
