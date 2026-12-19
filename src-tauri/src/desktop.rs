use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}
fn emit(window: &WebviewWindow, event: &str) {
    let _ = window.eval(format!("window.dispatchEvent(new Event('{event}'))"));
}
// WebView2 keeps rendering and polling behind a hidden or minimized window unless told to stop.
pub fn set_active(window: &WebviewWindow, on: bool) {
    static ACTIVE: AtomicBool = AtomicBool::new(true);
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
fn toggle(app: &AppHandle) {
    let Some(w) = window(app) else { return };
    if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
        let _ = w.hide();
        set_active(&w, false);
    } else {
        show(app)
    }
}
fn show_and(app: &AppHandle, event: &str) {
    show(app);
    if let Some(w) = window(app) {
        emit(&w, event)
    }
}

pub fn tray(app: &tauri::App) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("toggle", "Show / hide Pumice")?,
            &item("new", "New chat")?,
            &item("mini", "Mini window")?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quit")?,
        ],
    )?;
    let tray = TrayIconBuilder::new()
        .tooltip("Pumice")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle" => toggle(app),
            "new" => show_and(app, "pumice-new"),
            "mini" => show_and(app, "pumice-mini"),
            "quit" => {
                // The normal close path decides whether to ask about the engine.
                if crate::engine::needs_prompt() {
                    show(app)
                }
                if let Some(w) = window(app) {
                    let _ = w.close();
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
                toggle(tray.app_handle())
            }
        });
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let icon = if scale >= 1.5 {
        tauri::include_image!("icons/pumice_icon_24px.png")
    } else {
        tauri::include_image!("icons/pumice_icon_16px.png")
    };
    tray.icon(icon).build(app)?;
    Ok(())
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
                    show_and(app, "pumice-new")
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
    fn shortcut_rules() {
        assert!(parse("").unwrap().is_none());
        for keys in ["Ctrl+Alt+P", "Ctrl+Alt+B", "Ctrl+Shift+Space", "Alt+F9", "Super+Alt+1", "Ctrl+ArrowUp", "Ctrl+Comma"] {
            assert!(parse(keys).unwrap().is_some(), "{keys}");
        }
        assert!(parse("Shift+A").is_err());
        assert!(parse("Ctrl+Nope").is_err());
    }
}
