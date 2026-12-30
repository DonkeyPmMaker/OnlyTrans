use platform_capture::monitor_at_point;
use tauri::{
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};

pub(crate) fn open_main_view(app: &AppHandle, view: &str) {
    let _ = app.emit_to("main", "main://navigate", view);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub(crate) fn toggle_tray_popover(app: &AppHandle, click_x: f64, click_y: f64) {
    let Some(win) = app.get_webview_window("tray-menu") else {
        open_main_view(app, "settings");
        return;
    };

    if win.is_visible().unwrap_or(false) {
        let _ = win.hide();
        return;
    }

    let _ = app.emit_to("tray-menu", "tray://refresh", ());

    let cx = click_x.round() as i32;
    let cy = click_y.round() as i32;

    #[cfg(target_os = "windows")]
    {
        let mon = monitor_at_point(Some((cx, cy))).ok();
        let scale: f64 = mon
            .as_ref()
            .map(|m| if m.scale_factor > 0.0 { m.scale_factor as f64 } else { 1.0 })
            .unwrap_or(1.0);
        let pop_w = (324.0 * scale).round() as i32;
        let pop_h = (420.0 * scale).round() as i32;
        let taskbar_margin = (48.0 * scale).round() as i32;
        let edge_pad = (6.0 * scale).round() as i32;

        let (x, y) = if let Some(m) = mon {
            let min_x = m.x + edge_pad;
            let max_x = (m.x + m.width as i32 - pop_w - edge_pad).max(min_x);
            let min_y = m.y + edge_pad;
            let max_y = (m.y + m.height as i32 - taskbar_margin - pop_h).max(min_y);
            let desired_x = (cx - pop_w + (36.0 * scale).round() as i32).clamp(min_x, max_x);
            let desired_y = (cy - pop_h - (12.0 * scale).round() as i32).clamp(min_y, max_y);
            (desired_x, desired_y)
        } else {
            (cx.saturating_sub(pop_w - 24), cy.saturating_sub(pop_h + 12))
        };

        let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
        let _ = win.set_size(tauri::PhysicalSize::new(pop_w as u32, pop_h as u32));
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = win.set_position(tauri::LogicalPosition::new(
            (click_x - 280.0).max(8.0),
            (click_y + 8.0).max(8.0),
        ));
    }

    let _ = win.show();
    let _ = win.set_focus();
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id("onlytrans-tray")
        .tooltip("OnlyTrans — 左键打开设置 · 右键快捷菜单 · Alt+I 截图原图翻译")
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event
            {
                let app_handle = tray.app_handle();
                match button {
                    MouseButton::Left => {
                        if let Some(pop) = app_handle.get_webview_window("tray-menu") {
                            let _ = pop.hide();
                        }
                        open_main_view(app_handle, "settings");
                    }
                    MouseButton::Right => {
                        toggle_tray_popover(app_handle, position.x, position.y);
                    }
                    _ => {}
                }
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}
