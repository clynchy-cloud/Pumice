use serde_json::{json, Value};

#[cfg(windows)]
use tauri_plugin_updater::{Update, UpdaterExt};

#[cfg(windows)]
static PENDING: std::sync::Mutex<Option<Update>> = std::sync::Mutex::new(None);

#[cfg(any(windows, test))]
fn repository(config: &Value) -> Result<&str, String> {
    const MISSING: &str = "Updates are not configured for this build.";
    let endpoints = config["endpoints"].as_array().ok_or(MISSING)?;
    if endpoints.len() != 1
        || config["pubkey"].as_str().unwrap_or("").trim().is_empty()
        || config["requireSignedVersion"] != true
        || config["allowDowngrades"] == true
    {
        return Err(MISSING.into());
    }
    let repo = endpoints[0]
        .as_str()
        .and_then(|s| s.strip_prefix("https://github.com/"))
        .and_then(|s| s.strip_suffix("/releases/latest/download/latest.json"))
        .ok_or(MISSING)?;
    if repo.split('/').count() != 2
        || repo.split('/').any(|s| {
            s.is_empty()
                || s == "."
                || s == ".."
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
        })
    {
        return Err(MISSING.into());
    }
    Ok(repo)
}

#[cfg(any(windows, test))]
fn expected_asset(repo: &str, version: &str) -> String {
    format!("https://github.com/{repo}/releases/download/v{version}/Pumice-v{version}-windows-x64-setup.exe")
}

#[tauri::command]
pub async fn check_update(app: tauri::AppHandle) -> Result<Value, String> {
    #[cfg(not(windows))]
    {
        let _ = app;
        Err("Updates require Windows x64.".into())
    }
    #[cfg(windows)]
    {
        let config = app
            .config()
            .plugins
            .0
            .get("updater")
            .ok_or("Missing updater settings.")?;
        let repo = repository(config)?;
        *PENDING.lock().map_err(|_| "Update state unavailable.")? = None;
        let updater = app
            .updater_builder()
            .timeout(std::time::Duration::from_secs(15))
            .restart_after_install(true)
            .build()
            .map_err(|e| e.to_string())?;
        let Some(mut update) = updater
            .check()
            .await
            .map_err(|e| format!("Update check failed. {e}"))?
        else {
            return Ok(Value::Null);
        };
        if update.download_url.as_str() != expected_asset(repo, &update.version)
            || update.signature.trim().is_empty()
        {
            return Err("Unexpected update source or missing signature.".into());
        }
        update.timeout = Some(std::time::Duration::from_secs(180));
        let portable = crate::portable_id().is_some();
        let info = json!({"version":update.version,"notes":update.body,"portable":portable});
        if !portable {
            *PENDING.lock().map_err(|_| "Update state unavailable.")? = Some(update);
        }
        Ok(info)
    }
}

#[tauri::command]
pub async fn install_update(version: String) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = version;
        Err("Updates require Windows x64.".into())
    }
    #[cfg(windows)]
    {
        // Only the Rust-side object returned by the check may supply a URL or signature.
        let update = PENDING
            .lock()
            .map_err(|_| "Update state unavailable.")?
            .take()
            .filter(|u| u.version == version)
            .ok_or("Check for updates again.")?;
        let bytes = update
            .download(|_, _| {}, || {})
            .await
            .map_err(|e| format!("Download or signature check failed. {e}"))?;
        crate::engine::retain_for_update()?;
        update
            .install(bytes)
            .map_err(|e| format!("Could not start the installer. {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updater_requires_signed_github_release_configuration() {
        assert!(repository(&json!({"pubkey":"","endpoints":[]})).is_err());
        let mut cfg = json!({"pubkey":"test","requireSignedVersion":true,"endpoints":["https://github.com/acme/client/releases/latest/download/latest.json"]});
        let repo = repository(&cfg).unwrap();
        assert_eq!(expected_asset(repo,"1.2.3"),"https://github.com/acme/client/releases/download/v1.2.3/Pumice-v1.2.3-windows-x64-setup.exe");
        cfg["requireSignedVersion"] = json!(false);
        assert!(repository(&cfg).is_err());
        cfg["requireSignedVersion"] = json!(true);
        for source in [
            "http://github.com/acme/client",
            "https://example.org/acme/client",
            "https://github.com/acme/../other",
            "https://github.com/user/repo?token=x",
        ] {
            cfg["endpoints"][0] = json!(format!("{source}/releases/latest/download/latest.json"));
            assert!(repository(&cfg).is_err());
        }
    }
}
