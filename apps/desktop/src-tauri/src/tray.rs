use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager,
};

use crate::{trigger_capture_with_mode, trigger_selection_translate};

pub(crate) fn open_main_view(app: &AppHandle, view: &str) {
    let _ = app.emit("main://navigate", view);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let i_img_trans =
        MenuItem::with_id(app, "capture_image_translate", "截图原图翻译 (Alt+I)", true, None::<&str>)?;
    let i_sel =
        MenuItem::with_id(app, "selection_translate", "划词悬浮翻译 (Alt+D)", true, None::<&str>)?;
    let i_capture =
        MenuItem::with_id(app, "capture_area", "截图标注 (Alt+1)", true, None::<&str>)?;
    let i_pin =
        MenuItem::with_id(app, "capture_pin", "屏幕贴图 (Alt+2)", true, None::<&str>)?;
    let i_ocr =
        MenuItem::with_id(app, "capture_ocr", "截图提取文字 (Alt+C)", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let i_text = MenuItem::with_id(app, "open_text", "文字翻译", true, None::<&str>)?;
    let i_settings = MenuItem::with_id(app, "open_settings", "设置（引擎与快捷键）", true, None::<&str>)?;
    let i_tutorial = MenuItem::with_id(app, "open_tutorial", "使用教程", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let i_quit = MenuItem::with_id(app, "quit", "退出 OnlyTrans", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &i_img_trans,
            &i_sel,
            &i_capture,
            &i_pin,
            &i_ocr,
            &sep1,
            &i_text,
            &i_settings,
            &i_tutorial,
            &sep2,
            &i_quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("onlytrans-tray")
        .menu(&menu)
        .tooltip("OnlyTrans — 按 Alt+I 截图原图翻译")
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "capture_image_translate" => {
                let _ = trigger_capture_with_mode(app, "image_translate");
            }
            "capture_area" => {
                let _ = trigger_capture_with_mode(app, "area");
            }
            "capture_pin" => {
                let _ = trigger_capture_with_mode(app, "pin");
            }
            "capture_ocr" => {
                let _ = trigger_capture_with_mode(app, "ocr");
            }
            "selection_translate" => {
                trigger_selection_translate(app);
            }
            "open_text" => {
                open_main_view(app, "text");
            }
            "open_settings" => {
                open_main_view(app, "settings");
            }
            "open_tutorial" => {
                open_main_view(app, "onboarding");
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}
