#[cfg(all(windows, not(debug_assertions), feature = "windows-autostart"))]
const APP_NAME: &str = "QuotaDesk Open Source Dev";

#[cfg(all(windows, not(debug_assertions), feature = "windows-autostart"))]
fn manager(app_name: &str) -> Result<auto_launch::AutoLaunch, String> {
    use auto_launch::{AutoLaunch, WindowsEnableMode};

    let executable = std::env::current_exe()
        .map_err(|_| "Não foi possível localizar o executável do QuotaDesk".to_owned())?;
    let executable = executable.to_string_lossy();
    Ok(AutoLaunch::new(
        app_name,
        executable.as_ref(),
        WindowsEnableMode::CurrentUser,
        &["--open"],
    ))
}

#[cfg(all(windows, not(debug_assertions), feature = "windows-autostart"))]
pub fn unregister_for_uninstall(app_name: &str) -> Result<(), String> {
    set_enabled(&manager(app_name)?, app_name, false).map(|_| ())
}

#[cfg(all(windows, feature = "windows-autostart"))]
fn set_enabled(
    manager: &auto_launch::AutoLaunch,
    app_name: &str,
    enabled: bool,
) -> Result<bool, String> {
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|_| "Não foi possível atualizar a inicialização do usuário atual".to_owned())?;
    if !enabled {
        clear_startup_approval_entry(app_name)?;
    }
    Ok(enabled)
}

#[cfg(all(windows, feature = "windows-autostart"))]
fn clear_startup_approval_entry(app_name: &str) -> Result<(), String> {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
    };

    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let key = match current_user.open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        KEY_SET_VALUE,
    ) {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {
            return Err(
                "Não foi possível limpar a aprovação de inicialização do usuário atual".into(),
            );
        }
    };
    match key.delete_value(app_name) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => {
            Err("Não foi possível limpar a aprovação de inicialização do usuário atual".into())
        }
    }
}

#[tauri::command]
pub fn startup_is_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    #[cfg(all(windows, not(debug_assertions), feature = "windows-autostart"))]
    {
        let app_name = app.config().product_name.as_deref().unwrap_or(APP_NAME);
        return manager(app_name)?
            .is_enabled()
            .map_err(|_| "Não foi possível ler a inicialização do usuário atual".to_owned());
    }

    #[cfg(not(all(windows, not(debug_assertions), feature = "windows-autostart")))]
    {
        let _ = app;
        Err("A inicialização automática está disponível apenas no pacote Windows Release".into())
    }
}

#[tauri::command]
pub fn startup_set_enabled(enabled: bool, app: tauri::AppHandle) -> Result<bool, String> {
    #[cfg(all(windows, not(debug_assertions), feature = "windows-autostart"))]
    {
        let app_name = app.config().product_name.as_deref().unwrap_or(APP_NAME);
        let manager = manager(app_name)?;
        return set_enabled(&manager, app_name, enabled);
    }

    #[cfg(not(all(windows, not(debug_assertions), feature = "windows-autostart")))]
    {
        let _ = enabled;
        let _ = app;
        Err("A inicialização automática está disponível apenas no pacote Windows Release".into())
    }
}

#[cfg(all(test, windows, feature = "windows-autostart"))]
mod tests {
    use auto_launch::{AutoLaunch, WindowsEnableMode};

    use super::{clear_startup_approval_entry, set_enabled};

    struct RegistryCleanup {
        manager: AutoLaunch,
        app_name: String,
    }

    impl Drop for RegistryCleanup {
        fn drop(&mut self) {
            let _ = self.manager.disable();
            let _ = clear_startup_approval_entry(&self.app_name);
        }
    }

    #[test]
    fn current_user_autostart_round_trips_and_clears_startup_approval() {
        let app_name = format!("QuotaDesk Autostart Test {}", std::process::id());
        let manager = AutoLaunch::new(
            &app_name,
            r"C:\qdesk-autostart-test.exe",
            WindowsEnableMode::CurrentUser,
            &["--open"],
        );
        assert!(!manager.is_enabled().unwrap(), "test entry already exists");
        let _cleanup = RegistryCleanup {
            manager: AutoLaunch::new(
                &app_name,
                r"C:\qdesk-autostart-test.exe",
                WindowsEnableMode::CurrentUser,
                &["--open"],
            ),
            app_name: app_name.clone(),
        };

        assert!(set_enabled(&manager, &app_name, true).unwrap());
        assert!(manager.is_enabled().unwrap());
        assert!(!set_enabled(&manager, &app_name, false).unwrap());
        assert!(!manager.is_enabled().unwrap());

        use winreg::{
            RegKey,
            enums::{HKEY_CURRENT_USER, KEY_READ},
        };
        let current_user = RegKey::predef(HKEY_CURRENT_USER);
        match current_user.open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            KEY_READ,
        ) {
            Ok(approved) => assert_eq!(
                approved.get_raw_value(&app_name).unwrap_err().kind(),
                std::io::ErrorKind::NotFound
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => panic!("could not inspect the StartupApproved test value: {error}"),
        }
    }
}
