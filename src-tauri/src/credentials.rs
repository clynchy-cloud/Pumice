use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION};
use serde_json::Value;
#[cfg(windows)]
fn entry(url: &str) -> Result<keyring::Entry, String> {
    use sha2::{Digest, Sha256};
    let key = format!(
        "{:x}",
        Sha256::digest(format!("{}\n{}", crate::data().display(), url).as_bytes())
    );
    keyring::Entry::new("Pumice", &key)
        .map_err(|_| "Could not open Windows Credential Manager".into())
}
pub fn save(url: &str, key: &str, clear: bool) -> Result<(), String> {
    if key.is_empty() && !clear {
        return Ok(());
    }
    #[cfg(windows)]
    {
        let account = entry(url)?;
        if clear {
            return match account.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => Err("Could not clear credential".into()),
            };
        }
        HeaderValue::from_str(key).map_err(|_| "Invalid API key")?;
        account
            .set_password(key)
            .map_err(|_| "Could not store credential".into())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("Credential storage requires Windows".into())
    }
}
pub fn headers() -> Result<HeaderMap, String> {
    let config = crate::adapters::settings();
    if config["auth"] == Value::Bool(true) && crate::adapters::endpoint().is_some() {
        return bearer(config["url"].as_str().ok_or("Missing server URL")?, "");
    }
    Ok(HeaderMap::new())
}

pub fn bearer(scope: &str, temporary: &str) -> Result<HeaderMap, String> {
    let secret = if !temporary.is_empty() {
        temporary.to_owned()
    } else {
        #[cfg(windows)]
        {
            entry(scope)?
                .get_password()
                .map_err(|_| "Re-enter the saved API key in Settings")?
        }
        #[cfg(not(windows))]
        {
            let _ = scope;
            return Err("OS credential store unavailable".into());
        }
    };
    let mut value =
        HeaderValue::from_str(&format!("Bearer {secret}")).map_err(|_| "Invalid credential")?;
    value.set_sensitive(true);
    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, value);
    Ok(headers)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn disposable_credential() {
        let url = format!(
            "https://fixture.invalid/{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        save(&url, "temporary-fixture", false).unwrap();
        let result = entry(&url).unwrap().get_password();
        save(&url, "", true).unwrap();
        assert_eq!(result.unwrap(), "temporary-fixture");
        assert!(matches!(
            entry(&url).unwrap().get_password(),
            Err(keyring::Error::NoEntry)
        ));
    }
}
