use storage::AppSettings;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::{trigger_capture_with_mode, trigger_selection_translate};

/// Register (or re-register) all global hotkeys from AppSettings.
/// Returns a list of non-fatal registration warnings (e.g. shortcut conflict with another app).
pub fn register_hotkeys(app: &AppHandle, settings: &AppSettings) -> Vec<String> {
    let mut warnings = Vec::new();
    let manager = app.global_shortcut();
    let _ = manager.unregister_all();

    let bindings: [(&str, &str); 5] = [
        (&settings.hotkey_capture, "area"),
        (&settings.hotkey_pin, "pin"),
        (&settings.hotkey_image_translate, "image_translate"),
        (&settings.hotkey_silent_ocr, "ocr"),
        (&settings.hotkey_selection_translate, "selection_translate"),
    ];

    for (accel, action) in bindings {
        let trimmed = accel.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Shortcut = match trimmed.parse() {
            Ok(s) => s,
            Err(e) => {
                warnings.push(format!("快捷键 `{trimmed}` 格式无效: {e}"));
                continue;
            }
        };

        let action_owned = action.to_string();
        if let Err(e) = manager.on_shortcut(parsed, move |app_handle, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            match action_owned.as_str() {
                "selection_translate" => trigger_selection_translate(app_handle),
                mode => {
                    let _ = trigger_capture_with_mode(app_handle, mode);
                }
            }
        }) {
            warnings.push(format!("快捷键 `{trimmed}` 注册失败（可能被其他软件占用）: {e}"));
        }
    }

    warnings
}
