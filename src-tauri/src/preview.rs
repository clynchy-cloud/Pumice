use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};
use tauri::http::{Request, Response};
static PAGE: Mutex<Option<(String, String)>> = Mutex::new(None);
#[tauri::command]
pub fn stage_preview(html: String) -> Result<String, String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if html.len() > 16 * 1024 * 1024 {
        return Err("Preview exceeds 16 MiB".into());
    }
    let path = format!("/page/{}", SEQ.fetch_add(1, Ordering::Relaxed));
    *PAGE.lock().map_err(|_| "Preview unavailable")? = Some((path.clone(), html));
    let origin = if cfg!(windows) {
        "http://preview.localhost"
    } else {
        "preview://localhost"
    };
    Ok(format!("{origin}{path}"))
}
// Pages may import the bundled Three.js copy, the only scripts they can load.
pub const CSP: &str = "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline' http://preview.localhost/lib/ preview://localhost/lib/; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
fn library(path: &str) -> Option<Response<Vec<u8>>> {
    let name = path.strip_prefix("/lib/")?;
    let (_, body) = crate::three_files::FILES.iter().find(|(f, _)| *f == name)?;
    Some(Response::builder()
        .header("Content-Type", "text/javascript; charset=utf-8")
        // The sandboxed page has an opaque origin, so module imports are cross-origin.
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "max-age=31536000, immutable")
        .body(body.to_vec())
        .unwrap())
}
pub fn serve(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    if request.method() == "GET" {
        if let Some(res) = library(request.uri().path()) {
            return res;
        }
    }
    let mut page = PAGE.lock().unwrap();
    let valid = request.method() == "GET"
        && page
            .as_ref()
            .is_some_and(|(p, _)| request.uri().path() == p)
        && request
            .headers()
            .get("sec-fetch-dest")
            .is_none_or(|d| d == "iframe");
    let body = if valid {
        page.take().unwrap().1
    } else {
        String::new()
    };
    Response::builder().status(if valid{200}else{404})
      .header("Content-Type","text/html; charset=utf-8")
      .header("Cache-Control","no-store")
      .header("Referrer-Policy","no-referrer")
      .header("Content-Security-Policy",CSP)
      .body(body.into_bytes()).unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_preview() {
        let url = stage_preview("test".into()).unwrap();
        let get = || {
            Request::builder()
                .uri(&url)
                .header("sec-fetch-dest", "iframe")
                .body(vec![])
                .unwrap()
        };
        let res = serve(get());
        assert_eq!(res.body(), b"test");
        assert!(res.headers()["Content-Security-Policy"]
            .to_str()
            .unwrap()
            .contains("sandbox allow-scripts;"));
        assert_eq!(serve(get()).status(), 404);
    }
    #[test]
    fn serves_bundled_three() {
        let get = |path: &str| serve(Request::builder().uri(format!("http://preview.localhost{path}")).header("sec-fetch-dest", "script").body(vec![]).unwrap());
        let three = get("/lib/three.js");
        assert_eq!(three.status(), 200);
        assert_eq!(three.headers()["Access-Control-Allow-Origin"], "*");
        assert!(String::from_utf8_lossy(three.body()).contains("WebGLRenderer"));
        assert_eq!(get("/lib/addons/controls/OrbitControls.js").status(), 200);
        assert_eq!(get("/lib/../three.js").status(), 404);
        assert_eq!(get("/lib/missing.js").status(), 404);
    }
}
