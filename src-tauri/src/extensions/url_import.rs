use super::{parse_extension, MAX_BYTES};
use crate::tools;
use percent_encoding::percent_decode_str;
use reqwest::Url;
use serde_json::{json, Value};
use std::io::Read;

const FORMAT: &str = "Use a GitHub blob, raw GitHub or raw Gist URL ending in .md or .json.";

fn normalize(input: &str) -> Result<(String, String), String> {
    let input = input.trim();
    if input.len() > 4096 || input.contains('\\') || input.chars().any(char::is_control) {
        return Err(FORMAT.into());
    }
    let parsed = Url::parse(&tools::validate_public_url(input)?).map_err(|_| FORMAT)?;
    if parsed.scheme() != "https" || parsed.port().is_some() {
        return Err("Use HTTPS on the default port.".into());
    }
    // Only transfer path components. Drop browser fragments and query parameters.
    let parts: Vec<_> = parsed.path_segments().ok_or(FORMAT)?.collect();
    if parts.iter().any(|part| part.is_empty()) {
        return Err(FORMAT.into());
    }
    let mut filename = String::new();
    for part in &parts {
        let decoded = percent_decode_str(part).decode_utf8().map_err(|_| FORMAT)?;
        if decoded.contains(['/', '\\'])
            || decoded.chars().any(char::is_control)
            || matches!(decoded.as_ref(), "." | "..")
        {
            return Err(FORMAT.into());
        }
        filename = decoded.into_owned();
    }
    let lower = filename.to_ascii_lowercase();
    if !(lower.ends_with(".md") || lower.ends_with(".json"))
        || filename.len() > 255
        || filename.starts_with('.') && !filename[1..].contains('.')
    {
        return Err(FORMAT.into());
    }
    let raw = match (parsed.host_str(), parts.as_slice()) {
        (Some("github.com"), [owner, repo, "blob", reference, path @ ..]) if !path.is_empty() => {
            format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/{reference}/{}",
                path.join("/")
            )
        }
        (Some("raw.githubusercontent.com"), [_, _, _, _, ..]) => {
            format!("https://raw.githubusercontent.com{}", parsed.path())
        }
        (Some("gist.github.com" | "gist.githubusercontent.com"), [_, _, "raw", _, ..]) => {
            format!("https://gist.githubusercontent.com{}", parsed.path())
        }
        _ => return Err(FORMAT.into()),
    };
    Ok((raw, filename))
}

fn read_content(reader: impl Read, length: Option<u64>) -> Result<String, String> {
    const TOO_LARGE: &str = "Skill or plugin file exceeds 256 KiB.";
    if length.is_some_and(|len| len > MAX_BYTES as u64) {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::new();
    reader
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the complete extension.")?;
    if bytes.len() > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    if length.is_some_and(|n| n != bytes.len() as u64) {
        return Err("Incomplete extension download.".into());
    }
    let content = String::from_utf8(bytes).map_err(|_| "Expected a UTF-8 text file.")?;
    if content.contains('\0') {
        return Err("Binary files cannot be installed.".into());
    }
    Ok(content)
}

fn preview(url: &str, filename: &str, content: &str) -> Result<Value, String> {
    let record = parse_extension(filename, content)?;
    let prompts = record["prompts"].as_array().ok_or("Invalid prompts.")?;
    if prompts.iter().any(|p| {
        !p["name"].is_string()
            || !p["body"].is_string()
            || (!p["category"].is_null() && !p["category"].is_string())
    }) {
        return Err("Each plugin prompt must have a text name and body.".into());
    }
    Ok(
        json!({"url":url,"filename":filename,"content":content,"bytes":content.len(),
        "id":record["id"],"kind":record["kind"],"name":record["name"],
        "description":record["description"],"version":record["version"],"promptCount":prompts.len()}),
    )
}

pub(super) fn fetch(input: &str) -> Result<Value, String> {
    let (url, filename) = normalize(input)?;
    let response = tools::public_response(&url)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err("Expected a complete file download.".into());
    }
    let length = response.content_length();
    let content = read_content(response, length)?;
    preview(&url, &filename, &content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_named_github_and_gist_files() {
        let (url, name) =
            normalize("https://github.com/org/repo/blob/feature/docs/My%20Skill.md?plain=1#L2")
                .unwrap();
        assert_eq!(
            url,
            "https://raw.githubusercontent.com/org/repo/feature/docs/My%20Skill.md"
        );
        assert_eq!(name, "My Skill.md");
        assert_eq!(normalize(&url).unwrap().0, url);
        let gist = "https://gist.githubusercontent.com/author/abc/raw/def/tool.json";
        assert_eq!(normalize(gist).unwrap().0, gist);
        assert_eq!(
            normalize("https://gist.github.com/author/abc/raw/def/tool.json")
                .unwrap()
                .0,
            gist
        );
        assert_eq!(
            normalize("https://gist.githubusercontent.com/author/abc/raw/SKILL.md")
                .unwrap()
                .1,
            "SKILL.md"
        );
    }

    #[test]
    fn rejects_other_origins_credentials_and_invalid_paths() {
        for input in [
            "http://github.com/a/b/blob/main/tool.md",
            "https://github.com:444/a/b/blob/main/tool.md",
            "https://github.com.evil.invalid/a/b/blob/main/tool.md",
            "https://name@raw.githubusercontent.com/a/b/main/foo.md",
            "https://github.com/a/b/tree/main/foo.md",
            "https://github.com/a/b/blob/main",
            "https://gist.githubusercontent.com/a/b/file.json",
            "https://raw.githubusercontent.com/org/repo/main/file.exe",
            "https://raw.githubusercontent.com/org/repo/main/file%2fskill.md",
            "https://raw.githubusercontent.com/org/repo/main/file%00.md",
            "file:///example.md",
        ] {
            assert!(normalize(input).is_err(), "{input}");
        }
    }

    #[test]
    fn rejects_local_and_mixed_dns_destinations() {
        for host in [
            "localhost",
            "127.0.0.1",
            "10.0.0.2",
            "169.254.169.254",
            "[::1]",
            "[::ffff:127.0.0.1]",
        ] {
            let url = format!("https://{host}/a/b/blob/main/x.md");
            assert!(normalize(&url).is_err());
            assert!(tools::validate_public_url(&url).is_err());
        }
        let public = "8.8.8.8:443".parse().unwrap();
        assert!(tools::check_public_addresses(&[public]).is_ok());
        assert!(tools::check_public_addresses(&[]).is_err());
        assert!(
            tools::check_public_addresses(&[public, "192.168.1.2:443".parse().unwrap()]).is_err()
        );
    }

    #[test]
    fn limits_declared_and_streamed_bytes_without_truncating() {
        let size = MAX_BYTES as u64;
        let body = vec![b'x'; MAX_BYTES + 1];
        assert_eq!(
            read_content(&body[..MAX_BYTES], Some(size)).unwrap().len(),
            MAX_BYTES
        );
        assert!(read_content(&body[..], None).is_err());
        assert!(read_content(&body[..], Some(size)).is_err());
        assert!(read_content(&[][..], Some(size + 1))
            .unwrap_err()
            .contains("256 KiB"));
        assert!(read_content(&body[..10], Some(size)).is_err());
        assert!(read_content(&[0xff][..], None).is_err());
    }

    #[test]
    fn preview_uses_installer_metadata_and_rejects_invalid_manifests() {
        let text = "---\nname: Review\ndescription: Test\n---\nRead carefully.";
        let result = preview("source", "SKILL.md", text).unwrap();
        assert_eq!(result["name"], "Review");
        assert_eq!(result["description"], "Test");
        assert_eq!(result["content"], text);
        assert!(preview("source", "test.json", r#"{"name":"empty"}"#).is_err());
        assert!(preview("source", "test.json", r#"{"name":"bad","prompts":[null]}"#).is_err());
        let plugin = preview(
            "source",
            "test.json",
            r#"{"name":"QA","version":"2","prompts":[{"name":"Test","body":"Check"}]}"#,
        )
        .unwrap();
        assert_eq!(plugin["promptCount"], 1);
        assert_eq!(plugin["version"], "2");
    }
}
