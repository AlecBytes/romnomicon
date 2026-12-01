use std::{fs, path::PathBuf, sync::Mutex};

use serde::{Deserialize, Serialize};

static STORE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub(super) struct Credentials {
    pub(super) developer: Option<Login>,
    pub(super) account: Option<Login>,
}

#[derive(Default, Deserialize, Serialize)]
struct StoredAccount {
    account: Option<Login>,
    // Recognize old entries so they can be rewritten without their developer data.
    #[serde(default, rename = "developer", skip_serializing)]
    legacy_developer: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Login {
    pub(super) username: String,
    pub(super) password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CredentialUpdate {
    username: Option<String>,
    password: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CredentialStatus {
    configured: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    username: Option<String>,
}

impl Credentials {
    pub(super) fn status(&self) -> CredentialStatus {
        credential_status(self.developer.is_some(), self.account.as_ref())
    }
}

fn credential_status(configured: bool, account: Option<&Login>) -> CredentialStatus {
    CredentialStatus {
        configured,
        username: account.map(|login| login.username.clone()),
    }
}

fn developer_login() -> Option<Login> {
    let file = if cfg!(debug_assertions) {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent()?.join(".env")
    } else {
        std::env::current_exe().ok()?.with_file_name(".env")
    };
    parse_developer_login(&fs::read_to_string(file).ok()?)
}

pub(in crate::scrape) fn developer_configured() -> bool {
    developer_login().is_some()
}

fn parse_developer_login(contents: &str) -> Option<Login> {
    let mut username = None;
    let mut password = None;
    for line in contents.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let destination = match key.trim() {
            "SCREENSCRAPER_DEV_ID" => &mut username,
            "SCREENSCRAPER_DEV_PASSWORD" => &mut password,
            _ => continue,
        };
        let value = value.trim();
        let value = match value.as_bytes().first() {
            Some(b'\'' | b'"') => value.get(1..)?.strip_suffix(&value[..1])?,
            _ => value,
        };
        *destination = Some(value.to_owned());
    }
    let login = updated_login(username, password, "Invalid ScreenScraper app credentials").ok()??;
    (!login.password.trim().is_empty()).then_some(login)
}

fn updated_login(
    username: Option<String>,
    password: Option<String>,
    message: &str,
) -> Result<Option<Login>, String> {
    let username = username.filter(|value| !value.trim().is_empty());
    let password = password.filter(|value| !value.is_empty());
    match (username, password) {
        (None, None) => Ok(None),
        (Some(username), Some(password))
            if username.len() <= 256
                && password.len() <= 256
                && !username.chars().any(char::is_control)
                && !password.chars().any(char::is_control) =>
        {
            Ok(Some(Login {
                username: username.trim().to_owned(),
                password,
            }))
        }
        _ => Err(message.to_owned()),
    }
}

pub(in crate::scrape) fn status() -> Result<CredentialStatus, String> {
    Ok(load()?.status())
}

pub(in crate::scrape) fn save(update: CredentialUpdate) -> Result<CredentialStatus, String> {
    let account = updated_login(
        update.username,
        update.password,
        "Enter both your ScreenScraper username and password.",
    )?;
    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "ScreenScraper credential storage is unavailable.")?;
    let account = if let Some(account) = account {
        let stored = StoredAccount {
            account: Some(account),
            ..Default::default()
        };
        platform::write(&stored)?;
        stored.account
    } else {
        read_personal_account()?
    };
    Ok(credential_status(developer_login().is_some(), account.as_ref()))
}

pub(in crate::scrape) fn disconnect() -> Result<CredentialStatus, String> {
    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "ScreenScraper credential storage is unavailable.")?;
    platform::delete()?;
    Ok(credential_status(developer_login().is_some(), None))
}

pub(super) fn load() -> Result<Credentials, String> {
    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "ScreenScraper credential storage is unavailable.")?;
    Ok(Credentials {
        developer: developer_login(),
        account: read_personal_account()?,
    })
}

// Call with STORE_LOCK held so migration cannot overwrite a concurrently saved login.
fn read_personal_account() -> Result<Option<Login>, String> {
    let stored = platform::read()?.unwrap_or_default();
    if stored.legacy_developer.is_some() {
        if stored.account.is_some() {
            platform::write(&stored)?;
        } else {
            platform::delete()?;
        }
    }
    Ok(stored.account)
}

#[cfg(windows)]
mod platform {
    use std::{io, ptr, slice};

    use windows_sys::Win32::{
        Foundation::ERROR_NOT_FOUND,
        Security::Credentials::{
            CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW,
            CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
        },
    };

    use super::StoredAccount;

    const UNAVAILABLE: &str = "Windows Credential Manager is unavailable.";

    fn target() -> Vec<u16> {
        "local.romcurator.desktop/ScreenScraper/v1"
            .encode_utf16()
            .chain([0])
            .collect()
    }

    pub(super) fn read() -> Result<Option<StoredAccount>, String> {
        let target = target();
        let mut credential = ptr::null_mut();
        // Success returns a Windows-owned buffer which must be released with CredFree.
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 {
            return if not_found() {
                Ok(None)
            } else {
                Err(UNAVAILABLE.into())
            };
        }
        let result = unsafe {
            let blob = &*credential;
            let result = if blob.CredentialBlob.is_null()
                || blob.CredentialBlobSize == 0
                || blob.CredentialBlobSize > CRED_MAX_CREDENTIAL_BLOB_SIZE
            {
                Err("The ScreenScraper credential entry is unreadable.".to_owned())
            } else {
                let bytes =
                    slice::from_raw_parts(blob.CredentialBlob, blob.CredentialBlobSize as usize);
                serde_json::from_slice(bytes)
                    .map(Some)
                    .map_err(|_| "The ScreenScraper credential entry is unreadable.".to_owned())
            };
            CredFree(credential.cast());
            result
        };
        result
    }

    pub(super) fn write(credentials: &StoredAccount) -> Result<(), String> {
        let mut bytes = serde_json::to_vec(credentials)
            .map_err(|_| "Could not encode the ScreenScraper credentials.".to_owned())?;
        let mut target = target();
        let mut label: Vec<u16> = "ROMnomicon ScreenScraper credentials"
            .encode_utf16()
            .chain([0])
            .collect();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: label.as_mut_ptr(),
            ..Default::default()
        };
        if credential.CredentialBlobSize > CRED_MAX_CREDENTIAL_BLOB_SIZE {
            return Err("The ScreenScraper credential entry is too large.".into());
        }
        // CredWriteW copies the credential while all referenced buffers are in scope.
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            return Err(UNAVAILABLE.into());
        }
        Ok(())
    }

    pub(super) fn delete() -> Result<(), String> {
        let target = target();
        if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 && !not_found() {
            return Err(UNAVAILABLE.into());
        }
        Ok(())
    }

    fn not_found() -> bool {
        io::Error::last_os_error().raw_os_error() == Some(ERROR_NOT_FOUND as i32)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::StoredAccount;

    pub(super) fn read() -> Result<Option<StoredAccount>, String> {
        Ok(None)
    }

    pub(super) fn write(_: &StoredAccount) -> Result<(), String> {
        Err("ScreenScraper credential storage requires Windows Credential Manager.".into())
    }

    pub(super) fn delete() -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_accepts_a_complete_pair_and_preserves_literal_password_characters() {
        let login = parse_developer_login(
            "\u{feff}# Example\r\nSCREENSCRAPER_DEV_ID = test-app\r\nSCREENSCRAPER_DEV_PASSWORD='value=#&$'\r\n",
        )
        .unwrap();
        assert_eq!(login.username, "test-app");
        assert_eq!(login.password, "value=#&$");
        assert!(parse_developer_login(include_str!("../../../../.env.example")).is_none());
        assert!(parse_developer_login("SCREENSCRAPER_DEV_ID=test-app").is_none());
        assert!(parse_developer_login(
            "SCREENSCRAPER_DEV_ID=test-app\nSCREENSCRAPER_DEV_PASSWORD=\"unclosed"
        )
        .is_none());
    }

    #[test]
    fn legacy_storage_keeps_the_personal_account_and_drops_developer_data() {
        let stored: StoredAccount = serde_json::from_value(serde_json::json!({
            "developer": {"username": "old-app", "password": "old-app-password"},
            "account": {"username": "owner", "password": "test-personal"}
        }))
        .unwrap();
        assert!(stored.legacy_developer.is_some());
        assert_eq!(
            serde_json::to_value(&stored).unwrap(),
            serde_json::json!({"account": {"username": "owner", "password": "test-personal"}})
        );
    }

    #[test]
    fn settings_status_never_includes_passwords_or_developer_id() {
        let credentials = Credentials {
            developer: updated_login(Some("dev".into()), Some("developer-secret".into()), "pair")
                .unwrap(),
            account: updated_login(Some("owner".into()), Some("personal-secret".into()), "pair")
                .unwrap(),
        };
        assert_eq!(
            serde_json::to_value(credentials.status()).unwrap(),
            serde_json::json!({"configured": true, "username": "owner"})
        );
        assert!(updated_login(None, Some("personal-secret".into()), "pair").is_err());
    }

    #[test]
    fn blank_credential_pairs_preserve_the_existing_login() {
        assert!(updated_login(None, None, "pair").unwrap().is_none());
        assert!(updated_login(Some(" ".into()), Some(String::new()), "pair")
            .unwrap()
            .is_none());
        assert!(updated_login(Some("owner".into()), Some(String::new()), "pair").is_err());
    }
}
