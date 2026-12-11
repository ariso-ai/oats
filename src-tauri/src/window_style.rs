use tauri::webview::{Color, WebviewWindowBuilder};
use tauri::{Manager, Runtime, WebviewUrl};
#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;

/// Native window background behind the webview, matching `--bg-window` for the
/// stored `theme` value ("macos", or its legacy name "classic", is #ececec; anything else is the default theme).
pub(crate) fn settings_background(theme: Option<&str>) -> Color {
    match theme {
        Some("macos") | Some("classic") => Color(236, 236, 236, 255),
        _ => Color(247, 246, 244, 255),
    }
}

/// Whether the Meetings window should be created with the native sidebar
/// vibrancy material (macOS theme only).
#[cfg(target_os = "macos")]
pub(crate) fn library_uses_sidebar_material(theme: Option<&str>) -> bool {
    matches!(theme, Some("macos") | Some("classic"))
}

pub(crate) fn stored_theme<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<String> {
    use tauri_plugin_store::StoreExt;
    app.store("settings.json")
        .ok()
        .and_then(|store| store.get("theme"))
        .and_then(|v| v.as_str().map(str::to_owned))
}

pub(crate) fn settings_window_builder<'a, R, M>(manager: &'a M) -> WebviewWindowBuilder<'a, R, M>
where
    R: Runtime,
    M: Manager<R>,
{
    let background = settings_background(stored_theme(manager.app_handle()).as_deref());
    let builder = WebviewWindowBuilder::new(
        manager,
        "settings",
        WebviewUrl::App("/#/settings".into()),
    )
    .title("Oats Settings");
    // Transparent title bars are an AppKit composition detail; retaining native
    // Windows chrome keeps this shared builder valid on every desktop target.
    #[cfg(target_os = "macos")]
    let builder = builder.title_bar_style(TitleBarStyle::Transparent);
    builder
        .background_color(background)
        // Taller, same width: the models list and the sections under it no
        // longer have to share 800px. 880 is a preference, not a fit: a 13"
        // laptop leaves ~850pt once the Dock is showing (956 minus menu bar
        // minus Dock), and a 1440x900 display overflows on the menu bar alone.
        // `prevent_overflow` clamps the initial size to the work area, which
        // `resizable(false)` would otherwise leave the user no way to correct;
        // `.settings` owns 100vh and scrolls internally, so the sections below
        // the fold stay reachable on the clamped window.
        .inner_size(450.0, 880.0)
        .prevent_overflow()
        .resizable(false)
        .center()
        .skip_taskbar(true)
}

/// Apply behavior owned by the Settings window rather than the application.
/// Windows otherwise inherits the app-wide File/Edit/View/Window menu, which is
/// useful in Meetings but consumes space and exposes unrelated actions here.
pub(crate) fn install_settings_window_behavior(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    // Keep Settings resident so every launcher can reuse the same webview and
    // its in-progress form state. Application shutdown still destroys it.
    let window_for_close = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window_for_close.hide();
            crate::activation::refresh(window_for_close.app_handle());
        }
    });

    #[cfg(target_os = "windows")]
    window.remove_menu()?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_theme_gets_macos_background() {
        assert_eq!(settings_background(Some("macos")), Color(236, 236, 236, 255));
        assert_eq!(settings_background(Some("classic")), Color(236, 236, 236, 255));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sidebar_material_only_for_macos_theme() {
        assert!(library_uses_sidebar_material(Some("macos")));
        assert!(library_uses_sidebar_material(Some("classic")));
        assert!(!library_uses_sidebar_material(None));
        assert!(!library_uses_sidebar_material(Some("default")));
    }

    #[test]
    fn unset_or_unknown_theme_gets_default_background() {
        assert_eq!(settings_background(None), Color(247, 246, 244, 255));
        assert_eq!(settings_background(Some("x")), Color(247, 246, 244, 255));
    }
}
