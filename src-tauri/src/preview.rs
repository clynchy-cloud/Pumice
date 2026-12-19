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
pub fn serve(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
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
      .header("Content-Security-Policy","sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'")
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
}
