use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

use crate::{trigger_capture_with_mode, trigger_selection_translate};

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let i_capture = MenuItem::with_id(app, "capture_area", "区域截图 / 标注", true, None::<&str>)?;
    let i_img_trans =
        MenuItem::with_id(app, "capture_image_translate", "原图覆盖翻译", true, None::<&str>)?;
    let i_ocr = MenuItem::with_id(app, "capture_ocr", "静默截图 OCR", true, None::<&str>)?;
    let i_sel = MenuItem::with_id(app, "selection_translate", "划词翻译", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let i_show = MenuItem::with_id(app, "show_main", "打开主窗口", true, None::<&str>)?;
    let i_quit = MenuItem::with_id(app, "quit", "退出 OnlyTrans", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &i_capture,
            &i_img_trans,
            &i_ocr,
            &i_sel,
            &sep1,
            &i_show,
            &i_quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("onlytrans-tray")
        .menu(&menu)
        .tooltip("OnlyTrans — 截图 / 贴图 / 原图翻译")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "capture_area" => {
                let _ = trigger_capture_with_mode(app, "area");
            }
            "capture_image_translate" => {
                let _ = trigger_capture_with_mode(app, "image_translate");
            }
            "capture_ocr" => {
                let _ = trigger_capture_with_mode(app, "ocr");
            }
            "selection_translate" => {
                trigger_selection_translate(app);
            }
            "show_main" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}
