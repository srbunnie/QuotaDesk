// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(all(windows, not(debug_assertions), feature = "windows-autostart"))]
    if let Some(app_name) = std::env::args().skip(1).find_map(|argument| {
        argument
            .strip_prefix("--unregister-autostart=")
            .map(str::to_owned)
            .or_else(|| (argument == "--unregister-autostart").then(String::new))
    }) {
        let app_name = if app_name.is_empty() {
            "QuotaDesk Open Source Dev"
        } else {
            &app_name
        };
        if quotadesk_desktop_lib::unregister_startup_for_uninstall(app_name).is_err() {
            std::process::exit(1);
        }
        return;
    }
    quotadesk_desktop_lib::run()
}
