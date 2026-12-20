use std::{
    fs,
    path::{Component, Path, PathBuf},
};
fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}
pub fn skip(path: &Path) -> bool {
    fs::symlink_metadata(path).map_or(true, |m| link(&m))
}
pub fn inside(root: &Path, rel: &Path) -> Result<PathBuf, String> {
    let mut part = root.to_path_buf();
    for component in rel.components() {
        let Component::Normal(name) = component else {
            return Err("Invalid path component".into());
        };
        let s = name.to_string_lossy();
        if s.contains(':') || s.ends_with(['.', ' ']) || s.chars().any(char::is_control) {
            return Err("Invalid workspace filename".into());
        }
        part.push(name);
        match fs::symlink_metadata(&part) {
            Ok(m) => {
                if link(&m)
                    || !fs::canonicalize(&part)
                        .map_err(|e| e.to_string())?
                        .starts_with(root)
                {
                    return Err("Workspace links and junctions are blocked".into());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(part)
}
pub fn replace(root: &Path, full: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let rel = full.strip_prefix(root).map_err(|_| "Outside workspace")?;
    inside(root, rel)?;
    let parent = full.parent().ok_or("Missing parent")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    inside(root, rel)?;
    let temp = parent.join(format!(
        ".pumice-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let mut f = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = (|| {
        f.write_all(bytes).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
        drop(f);
        inside(root, rel)?;
        fs::rename(&temp, full).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_escapes() {
        let dir = std::env::temp_dir().join(format!("boundary-{}", std::process::id()));
        fs::create_dir_all(dir.join("root")).unwrap();
        let root = dir.join("root").canonicalize().unwrap();
        for p in ["../x", "a:stream", "../new/x", "x./bad"] {
            assert!(inside(&root, Path::new(p)).is_err())
        }
        let shortcut = root.join("link");
        #[cfg(windows)]
        assert!(
            std::process::Command::new(crate::connection::windows_tool("cmd.exe"))
                .args(["/d", "/c", "mklink", "/J"])
                .arg(dir.join("root").join("link"))
                .arg(&dir)
                .status()
                .unwrap()
                .success()
        );
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(&dir, &shortcut).unwrap();
        assert!(inside(&root, Path::new("link/new/file.txt")).is_err());
        #[cfg(windows)]
        fs::remove_dir(shortcut).unwrap();
        #[cfg(not(windows))]
        fs::remove_file(shortcut).unwrap();
        fs::remove_dir(root).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
