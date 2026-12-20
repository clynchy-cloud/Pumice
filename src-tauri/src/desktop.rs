use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use serde_json::{json, Value};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, Wry,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}
// WebView2 keeps rendering and polling behind a hidden or minimized window unless told to stop.
static ACTIVE: AtomicBool = AtomicBool::new(true);
pub fn set_active(window: &WebviewWindow, on: bool) {
    if ACTIVE.swap(on, Ordering::Relaxed) != on {
        let view: &tauri::Webview = window.as_ref();
        let _ = if on { view.show() } else { view.hide() };
    }
}
pub fn show(app: &AppHandle) {
    if let Some(w) = window(app) {
        set_active(&w, true);
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
// Work that fails after the window was closed to the tray has to bring it back.
#[tauri::command]
pub fn show_window(app: AppHandle) {
    show(&app)
}
// The page saves chats first, so it handles closing and every tray action that can end the app.
// Returns false if there is no page to ask.
fn ask_page(app: &AppHandle, event: &str) -> bool {
    window(app).is_some_and(|w| w.eval(format!("window.dispatchEvent(new Event('{event}'))")).is_ok())
}
#[tauri::command]
pub fn hide_window(app: AppHandle) {
    if let Some(w) = window(&app) {
        let _ = w.hide();
        set_active(&w, false);
    }
}
// Returns true if the window must stay open for now. The page knows the chosen close behavior and
// answers later through `hide_window` or `quit`, so nothing here waits for the user.
pub fn close_requested(app: &AppHandle) -> bool {
    let held = crate::engine::holds_model();
    let asked = ask_page(app, close_event(held));
    if held && !asked {
        hide_window(app.clone());
    }
    held || asked
}
fn close_event(held: bool) -> &'static str {
    if held { "pumice-close" } else { "pumice-flush" }
}
fn show_and(app: &AppHandle, event: &str) {
    show(app);
    ask_page(app, event);
}

pub fn tray(app: &tauri::App) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let unload = MenuItem::with_id(app, "unload", "Unload Model", false, None::<&str>)?;
    let unload_quit = MenuItem::with_id(app, "unload-quit", "Unload Model && Quit", false, None::<&str>)?;
    let quit = item("quit", "Quit")?;
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Open Pumice")?,
            &item("new", "New chat")?,
            &item("mini", "Mini window")?,
            &PredefinedMenuItem::separator(app)?,
            &unload,
            &unload_quit,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("Pumice")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show(app),
            "new" => show_and(app, "pumice-new"),
            "mini" => show_and(app, "pumice-mini"),
            "unload" => {
                ask_page(app, "pumice-unload");
            }
            "unload-quit" => {
                ask_page(app, "pumice-quit-unload");
            }
            "quit" => {
                let event = if crate::engine::holds_model() { "pumice-quit-keep" } else { "pumice-flush" };
                if !ask_page(app, event) {
                    app.exit(0)
                }
            }
            _ => (),
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle())
            }
        });
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let icon = if scale >= 1.5 {
        tauri::include_image!("icons/pumice_icon_24px.png")
    } else {
        tauri::include_image!("icons/pumice_icon_16px.png")
    };
    let loaded_icon = badge(&icon);
    tray.icon(icon.clone()).build(app)?;
    app.manage(Tray { icon, loaded_icon, unload, unload_quit, quit, last: Mutex::new(None) });
    // The page stops polling while it is hidden, so the tray keeps itself current.
    let app = app.handle().clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        if !ACTIVE.load(Ordering::Relaxed) {
            if let Ok(status) = crate::engine::snapshot() {
                tray_status(&app, &status);
            }
        }
    });
    Ok(())
}

const TRAY: &str = "main";
struct Tray {
    icon: Image<'static>,
    loaded_icon: Image<'static>,
    unload: MenuItem<Wry>,
    unload_quit: MenuItem<Wry>,
    quit: MenuItem<Wry>,
    last: Mutex<Option<Look>>,
}
#[derive(PartialEq, Debug)]
struct Look {
    tooltip: String,
    // A model occupies the GPU, or is about to, or is on its way out.
    occupied: bool,
    can_unload: bool,
}
static UNLOADING: AtomicBool = AtomicBool::new(false);
fn look(status: &Value, unloading: bool) -> Look {
    let busy = status["busy"] == true;
    // Servers without an unload call manage their own memory.
    let held = !status["file"].is_null() && status["caps"]["unload"] != false;
    // The engine stopped but its memory never came back. Unloading again resumes the wait.
    let releasing = status["releasing"] == true;
    let text = if busy {
        if unloading { "Unloading…" } else { "Switching…" }.into()
    } else if releasing {
        "Waiting for GPU memory…".into()
    } else if status["file"].is_null() {
        "No model loaded".into()
    } else if let Some(id) = status["id"].as_str() {
        let id = if id.to_ascii_lowercase().ends_with(".gguf") {
            id[..id.len()-5].rsplit(['/', '\\']).next().unwrap_or_default()
        } else if id.contains('\\') || id.starts_with('/') {
            id.rsplit(['/', '\\']).next().unwrap_or_default()
        } else {
            id
        };
        // Windows cuts tooltips at 128 characters.
        let mut name: String = id.chars().take(60).collect();
        if name.len() < id.len() {
            name.push('…')
        }
        // The reading covers the whole card, like the one in the window.
        match status["vram"].as_f64() {
            Some(mib) => format!("{name} loaded (~{:.1} GB VRAM)", mib / 1024.0),
            None => format!("{name} loaded"),
        }
    } else {
        "Loading model…".into()
    };
    Look { tooltip: format!("Pumice — {text}"), occupied: busy || held || releasing, can_unload: (held || releasing) && !busy }
}
// Waits for the main thread. Call it from a worker, and never while holding an engine lock.
pub fn tray_status(app: &AppHandle, status: &Value) {
    let Some(state) = app.try_state::<Tray>() else { return };
    let next = look(status, UNLOADING.load(Ordering::Relaxed));
    let Ok(mut last) = state.last.lock() else { return };
    if last.as_ref() == Some(&next) {
        return;
    }
    if let Some(tray) = app.tray_by_id(TRAY) {
        let _ = tray.set_tooltip(Some(&next.tooltip));
        if last.as_ref().is_none_or(|l| l.occupied != next.occupied) {
            let icon = if next.occupied { &state.loaded_icon } else { &state.icon };
            let _ = tray.set_icon(Some(icon.clone()));
        }
    }
    let _ = state.unload.set_enabled(next.can_unload);
    let _ = state.unload_quit.set_enabled(next.can_unload);
    let _ = state.quit.set_text(if next.occupied { "Quit (Keep Model Warm)" } else { "Quit" });
    *last = Some(next);
}
pub fn tray_busy(app: &AppHandle, unloading: bool) {
    UNLOADING.store(unloading, Ordering::Relaxed);
    tray_status(app, &json!({"busy":true}));
}
// Draws a ringed orange dot in the lower right corner.
fn badge(icon: &Image) -> Image<'static> {
    let (width, height) = (icon.width(), icon.height());
    let mut pixels = icon.rgba().to_vec();
    let radius = width as f32 * 0.24;
    let (x, y) = (width as f32 - radius - 0.5, height as f32 - radius - 0.5);
    for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (px, py) = ((i as u32 % width) as f32, (i as u32 / width) as f32);
        let distance = (px - x).hypot(py - y);
        if distance <= radius {
            pixel.copy_from_slice(&[255, 122, 26, 255]);
        } else if distance <= radius + 1.2 {
            pixel.copy_from_slice(&[12, 12, 14, 255]);
        }
    }
    Image::new_owned(pixels, width, height)
}

fn parse(keys: &str) -> Result<Option<Shortcut>, String> {
    if keys.trim().is_empty() {
        return Ok(None);
    }
    let shortcut: Shortcut = keys.parse().map_err(|_| format!("Unsupported shortcut: {keys}"))?;
    if !shortcut.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) {
        return Err("Include Ctrl, Alt or Win in the shortcut.".into());
    }
    Ok(Some(shortcut))
}

fn open_quick_chat(app: &AppHandle) {
    // Create WebView2 off the shortcut callback thread.
    let app = app.clone();
    std::thread::spawn(move || {
        static OPENING: Mutex<()> = Mutex::new(());
        let Ok(_guard) = OPENING.lock() else { return };
        if let Some(w) = app.get_webview_window("quick") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let result = tauri::WebviewWindowBuilder::new(
            &app, "quick", tauri::WebviewUrl::App("quick.html".into()),
        )
        .title("Pumice · Quick Chat")
        .theme(Some(tauri::Theme::Dark))
        .inner_size(440.0, 520.0)
        .min_inner_size(320.0, 280.0)
        .always_on_top(true)
        .center()
        .build();
        if result.is_err() {
            show_and(&app, "pumice-quick-error");
        }
    });
}

static SHORTCUT: Mutex<Option<Shortcut>> = Mutex::new(None);
#[tauri::command]
pub async fn set_shortcut(app: AppHandle, keys: String) -> Result<(), String> {
    let next = parse(&keys)?;
    let mut current = SHORTCUT.lock().map_err(|e| e.to_string())?;
    if *current == next {
        return Ok(());
    }
    // Register first, so a conflict leaves the old shortcut working.
    if let Some(shortcut) = next {
        app.global_shortcut()
            .on_shortcut(shortcut, |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    open_quick_chat(app)
                }
            })
            .map_err(|_| format!("{keys} is already used by another app."))?;
    }
    if let Some(old) = current.take() {
        let _ = app.global_shortcut().unregister(old);
    }
    *current = next;
    Ok(())
}

type Placement = (PhysicalSize<u32>, PhysicalPosition<i32>, bool);
static BEFORE_MINI: Mutex<Option<Placement>> = Mutex::new(None);
#[tauri::command]
pub async fn set_mini(window: WebviewWindow, on: bool) -> Result<(), String> {
    let text = |e: tauri::Error| e.to_string();
    let mut before = BEFORE_MINI.lock().map_err(|e| e.to_string())?;
    if on && before.is_none() {
        let maximized = window.is_maximized().map_err(text)?;
        if maximized {
            window.unmaximize().map_err(text)?;
        }
        *before = Some((
            window.inner_size().map_err(text)?,
            window.outer_position().map_err(text)?,
            maximized,
        ));
        window.set_min_size(Some(LogicalSize::new(340.0, 380.0))).map_err(text)?;
        window.set_size(LogicalSize::new(420.0, 600.0)).map_err(text)?;
        window.set_always_on_top(true).map_err(text)?;
    } else if !on {
        if let Some((size, position, maximized)) = before.take() {
            window.set_always_on_top(false).map_err(text)?;
            window.set_min_size(Some(LogicalSize::new(760.0, 560.0))).map_err(text)?;
            window.set_size(size).map_err(text)?;
            window.set_position(position).map_err(text)?;
            if maximized {
                window.maximize().map_err(text)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_text() {
        let model = json!({"file":"a.basalt","id":"qwen","vram":10429,"caps":{"unload":true}});
        let l = look(&model, false);
        assert_eq!(l.tooltip, "Pumice — qwen loaded (~10.2 GB VRAM)");
        assert!(l.occupied && l.can_unload);
        let text = |s: Value, unloading| look(&s, unloading).tooltip;
        assert_eq!(text(json!({"file":"a","id":"qwen","vram":null}), false), "Pumice — qwen loaded");
        assert_eq!(text(json!({"file":"a","id":"qwen"}), false), "Pumice — qwen loaded");
        assert_eq!(text(json!({"file":"a","id":null}), false), "Pumice — Loading model…");
        assert_eq!(text(json!({"busy":true}), false), "Pumice — Switching…");
        assert_eq!(text(json!({"busy":true}), true), "Pumice — Unloading…");
        assert!(!look(&json!({"busy":true,"file":"a","id":"b"}), true).can_unload);
        let idle = look(&json!({"file":null,"id":null,"vram":900}), false);
        assert_eq!(idle.tooltip, "Pumice — No model loaded");
        assert!(!idle.occupied && !idle.can_unload);
        let stuck = look(&json!({"file":null,"releasing":true}), false);
        assert!(stuck.occupied && stuck.can_unload);
        // A server without an unload call never keeps Pumice in the tray.
        assert!(!look(&json!({"file":"a","id":"b","caps":{"unload":false}}), false).occupied);
        let long = text(json!({"file":"a","id":"é".repeat(300),"vram":99999}), false);
        assert!(long.encode_utf16().count() < 128, "{long}");
    }
    #[test]
    fn closing_asks_only_with_a_model() {
        assert_eq!(close_event(true), "pumice-close");
        assert_eq!(close_event(false), "pumice-flush");
    }
    #[test]
    fn badge_keeps_size_and_marks_corner() {
        let icon = tauri::include_image!("icons/pumice_icon_16px.png");
        let marked = badge(&icon);
        assert_eq!((marked.width(), marked.rgba().len()), (icon.width(), icon.rgba().len()));
        assert_eq!(marked.rgba()[..16], icon.rgba()[..16]);
        let at = (12 * 16 + 12) * 4;
        assert_eq!(marked.rgba()[at..at + 4], [255, 122, 26, 255]);
    }
    #[test]
    fn shortcut_rules() {
        assert!(parse("").unwrap().is_none());
        for keys in ["Ctrl+Alt+C", "Ctrl+Alt+P", "Ctrl+Alt+B", "Ctrl+Shift+Space", "Alt+F9", "Super+Alt+1", "Ctrl+ArrowUp", "Ctrl+Comma"] {
            assert!(parse(keys).unwrap().is_some(), "{keys}");
        }
        assert!(parse("Shift+A").is_err());
        assert!(parse("Ctrl+Nope").is_err());
    }
}
