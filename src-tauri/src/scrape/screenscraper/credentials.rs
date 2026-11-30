use std::sync::Mutex;

use serde::{Deserialize, Serialize};

static STORE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Credentials {
    pub(super) developer: Option<Login>,
    pub(super) account: Option<Login>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Login {
    pub(super) username: String,
    pub(super) password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CredentialUpdate {
    developer_id: Option<String>,
    developer_password: Option<String>,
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
        CredentialStatus {
            configured: self.developer.is_some(),
            username: self.account.as_ref().map(|login| login.username.clone()),
        }
    }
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
    let developer = updated_login(
        update.developer_id,
        update.developer_password,
        "Enter both the approved ScreenScraper developer ID and password.",
    )?;
    let account = updated_login(
        update.username,
        update.password,
        "Enter both your ScreenScraper username and password.",
    )?;
    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "ScreenScraper credential storage is unavailable.")?;
    let mut credentials = load()?;
    if developer.is_some() {
        credentials.developer = developer;
    }
    if account.is_some() {
        credentials.account = account;
    }
    if credentials.developer.is_none() {
        return Err("Enter the approved ScreenScraper developer credentials first.".into());
    }
    platform::write(&credentials)?;
    Ok(credentials.status())
}

pub(in crate::scrape) fn disconnect(clear_all: bool) -> Result<CredentialStatus, String> {
    let _guard = STORE_LOCK
        .lock()
        .map_err(|_| "ScreenScraper credential storage is unavailable.")?;
    if clear_all {
        platform::delete()?;
        return Ok(Credentials::default().status());
    }
    let mut credentials = load()?;
    if credentials.account.take().is_some() {
        if credentials.developer.is_some() {
            platform::write(&credentials)?;
        } else {
            platform::delete()?;
        }
    }
    Ok(credentials.status())
}

pub(super) fn load() -> Result<Credentials, String> {
    platform::read().map(Option::unwrap_or_default)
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

    use super::Credentials;

    const UNAVAILABLE: &str = "Windows Credential Manager is unavailable.";

    fn target() -> Vec<u16> {
        "local.romcurator.desktop/ScreenScraper/v1"
            .encode_utf16()
            .chain([0])
            .collect()
    }

    pub(super) fn read() -> Result<Option<Credentials>, String> {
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

    pub(super) fn write(credentials: &Credentials) -> Result<(), String> {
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
    use super::Credentials;

    pub(super) fn read() -> Result<Option<Credentials>, String> {
        Ok(None)
    }

    pub(super) fn write(_: &Credentials) -> Result<(), String> {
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
