use std::collections::HashMap;
use storage::AppSettings;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::{trigger_capture_with_mode, trigger_selection_translate};

pub fn unregister_all_hotkeys(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
}

/// Register (or re-register) all global hotkeys from AppSettings.
/// Returns a list of non-fatal registration warnings (e.g. shortcut conflict with another app).
pub fn register_hotkeys(app: &AppHandle, settings: &AppSettings) -> Vec<String> {
    let mut warnings = Vec::new();
    let manager = app.global_shortcut();
    let _ = manager.unregister_all();

    let bindings: [(&str, &str, &str); 5] = [
        (&settings.hotkey_capture, "area", "截图标注"),
        (&settings.hotkey_pin, "pin", "屏幕贴图"),
        (&settings.hotkey_image_translate, "image_translate", "截图原图翻译"),
        (&settings.hotkey_silent_ocr, "ocr", "静默提取文字"),
        (&settings.hotkey_selection_translate, "selection_translate", "划词悬浮翻译"),
    ];

    let mut seen: HashMap<String, &str> = HashMap::new();

    for (accel, action, label) in bindings {
        let trimmed = accel.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Shortcut = match trimmed.parse() {
            Ok(s) => s,
            Err(e) => {
                warnings.push(format!("「{label}」快捷键 `{trimmed}` 格式无效: {e}"));
                continue;
            }
        };

        let norm = trimmed.to_ascii_lowercase();
        if let Some(prev_label) = seen.insert(norm, label) {
            warnings.push(format!("「{label}」与「{prev_label}」使用了相同的快捷键 `{trimmed}`"));
            continue;
        }

        let action_owned = action.to_string();
        if let Err(e) = manager.on_shortcut(parsed, move |app_handle, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            match action_owned.as_str() {
                "selection_translate" => trigger_selection_translate(app_handle),
                mode => {
                    let app_bg = app_handle.clone();
                    let mode_bg = mode.to_string();
                    std::thread::spawn(move || {
                        if let Err(e) = trigger_capture_with_mode(&app_bg, &mode_bg) {
                            eprintln!("[onlytrans][capture] hotkey `{mode_bg}` failed: {e}");
                        }
                    });
                }
            }
        }) {
            warnings.push(format!("「{label}」快捷键 `{trimmed}` 注册失败（可能被其他软件占用）: {e}"));
        }
    }

    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_recorded_shortcuts() {
        for combo in [
            "Alt+I",
            "Alt+1",
            "Ctrl+Shift+1",
            "Ctrl+Alt+A",
            "F4",
            "Ctrl+Space",
            "Alt+Backquote",
        ] {
            assert!(combo.parse::<Shortcut>().is_ok(), "failed to parse {combo}");
        }
    }
}
