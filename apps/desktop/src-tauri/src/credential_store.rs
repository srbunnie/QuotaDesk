use std::sync::Arc;

/// Cross-platform abstraction for protecting and unprotecting local connection secrets.
///
/// Implementations bind ciphertext or keyring entries to a connection `binding_id`
/// (Windows DPAPI, macOS Keychain, Linux Secret Service).
pub trait SecretStore: Send + Sync {
    fn protect(&self, binding_id: &str, plaintext: &[u8]) -> Result<Vec<u8>, String>;
    fn unprotect(&self, binding_id: &str, encrypted: &[u8]) -> Result<Vec<u8>, String>;
}

/// Returns the default OS-backed [`SecretStore`] for the current platform.
pub fn platform_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(windows)]
    {
        Arc::new(WindowsDpapiSecretStore)
    }
    #[cfg(target_os = "macos")]
    {
        Arc::new(MacOsKeychainSecretStore)
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(LinuxSecretServiceStore)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        Arc::new(UnsupportedSecretStore)
    }
}

#[cfg(windows)]
pub struct WindowsDpapiSecretStore;

#[cfg(windows)]
impl SecretStore for WindowsDpapiSecretStore {
    fn protect(&self, binding_id: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        use std::{ffi::c_void, ptr};

        #[repr(C)]
        struct DataBlob {
            size: u32,
            data: *mut u8,
        }
        #[link(name = "Crypt32")]
        unsafe extern "system" {
            fn CryptProtectData(
                input: *const DataBlob,
                description: *const u16,
                entropy: *const DataBlob,
                reserved: *const c_void,
                prompt: *const c_void,
                flags: u32,
                output: *mut DataBlob,
            ) -> i32;
        }
        #[link(name = "Kernel32")]
        unsafe extern "system" {
            fn LocalFree(memory: *mut c_void) -> *mut c_void;
        }

        let mut entropy =
            format!("QuotaDesk.Tauri.OpenSourceDev.Connection.v1:{binding_id}").into_bytes();
        let input = DataBlob {
            size: plaintext.len() as u32,
            data: plaintext.as_ptr() as *mut u8,
        };
        let entropy_blob = DataBlob {
            size: entropy.len() as u32,
            data: entropy.as_mut_ptr(),
        };
        let mut output = DataBlob {
            size: 0,
            data: ptr::null_mut(),
        };
        // DPAPI binds this credential to the Windows user; app and connection entropy prevents cross-edition or row swaps.
        let success = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy_blob,
                ptr::null(),
                ptr::null(),
                1,
                &mut output,
            )
        };
        entropy.fill(0);
        if success == 0 || output.data.is_null() {
            return Err("O Windows não conseguiu proteger a credencial".into());
        }
        let encrypted =
            unsafe { std::slice::from_raw_parts(output.data, output.size as usize).to_vec() };
        unsafe {
            LocalFree(output.data.cast());
        }
        Ok(encrypted)
    }

    fn unprotect(&self, binding_id: &str, encrypted: &[u8]) -> Result<Vec<u8>, String> {
        use std::{ffi::c_void, ptr};

        #[repr(C)]
        struct DataBlob {
            size: u32,
            data: *mut u8,
        }
        #[link(name = "Crypt32")]
        unsafe extern "system" {
            fn CryptUnprotectData(
                input: *const DataBlob,
                description: *mut *mut u16,
                entropy: *const DataBlob,
                reserved: *const c_void,
                prompt: *const c_void,
                flags: u32,
                output: *mut DataBlob,
            ) -> i32;
        }
        #[link(name = "Kernel32")]
        unsafe extern "system" {
            fn LocalFree(memory: *mut c_void) -> *mut c_void;
        }

        let mut entropy =
            format!("QuotaDesk.Tauri.OpenSourceDev.Connection.v1:{binding_id}").into_bytes();
        let input = DataBlob {
            size: encrypted.len() as u32,
            data: encrypted.as_ptr() as *mut u8,
        };
        let entropy_blob = DataBlob {
            size: entropy.len() as u32,
            data: entropy.as_mut_ptr(),
        };
        let mut output = DataBlob {
            size: 0,
            data: ptr::null_mut(),
        };
        let success = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy_blob,
                ptr::null(),
                ptr::null(),
                1,
                &mut output,
            )
        };
        entropy.fill(0);
        if success == 0 || output.data.is_null() {
            return Err("O Windows não conseguiu abrir a credencial deste perfil".into());
        }
        let plaintext =
            unsafe { std::slice::from_raw_parts(output.data, output.size as usize).to_vec() };
        unsafe {
            LocalFree(output.data.cast());
        }
        Ok(plaintext)
    }
}

#[cfg(target_os = "macos")]
pub struct MacOsKeychainSecretStore;

#[cfg(target_os = "macos")]
impl SecretStore for MacOsKeychainSecretStore {
    fn protect(&self, binding_id: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        use std::process::{Command, Stdio};
        use zeroize::Zeroizing;

        let encoded = Zeroizing::new(STANDARD.encode(plaintext));
        let status = Command::new("/usr/bin/security")
            .args([
                "add-generic-password",
                "-U",
                "-a",
                binding_id,
                "-s",
                "com.quotadesk.opensource.dev",
                "-w",
                &encoded,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|_| "Não foi possível acessar o Keychain do macOS".to_owned())?;
        if !status.success() {
            return Err("O Keychain do macOS recusou o salvamento da credencial".into());
        }
        Ok(b"macos-keychain:v1".to_vec())
    }

    fn unprotect(&self, binding_id: &str, encrypted: &[u8]) -> Result<Vec<u8>, String> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        use std::process::{Command, Stdio};
        use zeroize::Zeroizing;

        if encrypted != b"macos-keychain:v1" {
            return Err("Formato de referência do Keychain inválido".into());
        }
        let output = Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-a",
                binding_id,
                "-s",
                "com.quotadesk.opensource.dev",
                "-w",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map_err(|_| "Não foi possível consultar o Keychain do macOS".to_owned())?;
        if !output.status.success() {
            return Err("O Keychain do macOS não liberou a credencial deste perfil".into());
        }
        let encoded = Zeroizing::new(String::from_utf8_lossy(&output.stdout).trim().to_owned());
        STANDARD
            .decode(encoded.as_bytes())
            .map_err(|_| "Credencial corrompida no Keychain do macOS".to_owned())
    }
}

#[cfg(target_os = "linux")]
pub struct LinuxSecretServiceStore;

#[cfg(target_os = "linux")]
impl SecretStore for LinuxSecretServiceStore {
    fn protect(&self, binding_id: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        use zeroize::Zeroizing;

        let encoded = Zeroizing::new(STANDARD.encode(plaintext));
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label=QuotaDesk Connection",
                "service",
                "quotadesk-opensource-dev",
                "account",
                binding_id,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| {
                "secret-tool não encontrado para proteger a credencial no Linux".to_owned()
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(encoded.as_bytes())
                .map_err(|_| "Falha ao enviar a credencial para o Secret Service".to_owned())?;
        }
        let status = child
            .wait()
            .map_err(|_| "Falha ao aguardar o Secret Service do Linux".to_owned())?;
        if !status.success() {
            return Err("O Secret Service do Linux não armazenou a credencial".into());
        }
        Ok(b"linux-secret-service:v1".to_vec())
    }

    fn unprotect(&self, binding_id: &str, encrypted: &[u8]) -> Result<Vec<u8>, String> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        use std::process::{Command, Stdio};
        use zeroize::Zeroizing;

        if encrypted != b"linux-secret-service:v1" {
            return Err("Formato de referência do Secret Service inválido".into());
        }
        let output = Command::new("secret-tool")
            .args([
                "lookup",
                "service",
                "quotadesk-opensource-dev",
                "account",
                binding_id,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map_err(|_| "secret-tool não encontrado para ler a credencial no Linux".to_owned())?;
        if !output.status.success() {
            return Err("O Secret Service do Linux não liberou a credencial deste perfil".into());
        }
        let encoded = Zeroizing::new(String::from_utf8_lossy(&output.stdout).trim().to_owned());
        STANDARD
            .decode(encoded.as_bytes())
            .map_err(|_| "Credencial corrompida no Secret Service do Linux".to_owned())
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub struct UnsupportedSecretStore;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
impl SecretStore for UnsupportedSecretStore {
    fn protect(&self, _binding_id: &str, _plaintext: &[u8]) -> Result<Vec<u8>, String> {
        Err(
            "O armazenamento protegido de credenciais ainda não foi portado para este sistema"
                .into(),
        )
    }

    fn unprotect(&self, _binding_id: &str, _encrypted: &[u8]) -> Result<Vec<u8>, String> {
        Err(
            "O armazenamento protegido de credenciais ainda não foi portado para este sistema"
                .into(),
        )
    }
}

#[cfg(test)]
pub struct TestXorSecretStore;

#[cfg(test)]
impl SecretStore for TestXorSecretStore {
    fn protect(&self, binding_id: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let key = binding_id.as_bytes();
        let mut out = Vec::with_capacity(key.len() + 1 + plaintext.len());
        out.extend_from_slice(key);
        out.push(0);
        for (idx, byte) in plaintext.iter().enumerate() {
            let mask = key.get(idx % key.len().max(1)).copied().unwrap_or(0x5A);
            out.push(byte ^ mask);
        }
        Ok(out)
    }

    fn unprotect(&self, binding_id: &str, encrypted: &[u8]) -> Result<Vec<u8>, String> {
        let key = binding_id.as_bytes();
        let Some(rest) = encrypted
            .strip_prefix(key)
            .and_then(|tail| tail.strip_prefix(&[0]))
        else {
            return Err("Credencial vinculada a outra conexão".into());
        };
        let plain = rest
            .iter()
            .enumerate()
            .map(|(idx, byte)| {
                let mask = key.get(idx % key.len().max(1)).copied().unwrap_or(0x5A);
                byte ^ mask
            })
            .collect();
        Ok(plain)
    }
}
