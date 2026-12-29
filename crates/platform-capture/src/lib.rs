use anyhow::{Context, Result};
use image::{DynamicImage, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub id: u32,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u32,
    pub title: String,
    pub app_name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub frame_id: String,
    pub monitor: MonitorInfo,
    pub image: RgbaImage,
    pub png_bytes: Vec<u8>,
}

/// Capture the primary monitor and return both the decoded RGBA image and encoded PNG bytes.
pub fn capture_primary_monitor() -> Result<CapturedFrame> {
    capture_monitor_at(None)
}

/// Capture the monitor containing `cursor_pos` (if provided), falling back to the primary monitor.
/// Returns both the decoded RGBA image and encoded PNG bytes for zero-base64 custom protocol transfer.
pub fn capture_monitor_at(cursor_pos: Option<(i32, i32)>) -> Result<CapturedFrame> {
    let monitors = xcap::Monitor::all().context("failed to enumerate monitors")?;
    let monitor = if let Some((cx, cy)) = cursor_pos {
        monitors
            .iter()
            .position(|m| monitor_contains_point(m, cx, cy))
            .or_else(|| monitors.iter().position(|m| m.is_primary()))
            .or(if monitors.is_empty() { None } else { Some(0) })
            .map(|idx| monitors.into_iter().nth(idx).unwrap())
    } else {
        monitors
            .iter()
            .position(|m| m.is_primary())
            .or(if monitors.is_empty() { None } else { Some(0) })
            .map(|idx| monitors.into_iter().nth(idx).unwrap())
    }
    .context("no monitor found")?;

    let info = MonitorInfo {
        id: monitor.id(),
        name: monitor.name().to_string(),
        x: monitor.x(),
        y: monitor.y(),
        width: monitor.width(),
        height: monitor.height(),
        scale_factor: monitor.scale_factor(),
        is_primary: monitor.is_primary(),
    };

    let image = monitor
        .capture_image()
        .context("failed to capture monitor image (check macOS Screen Recording permission)")?;

    let mut png_bytes = Vec::new();
    DynamicImage::ImageRgba8(image.clone())
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .context("failed to encode captured frame as PNG")?;

    Ok(CapturedFrame {
        frame_id: Uuid::new_v4().to_string(),
        monitor: info,
        image,
        png_bytes,
    })
}

fn monitor_contains_point(m: &xcap::Monitor, cx: i32, cy: i32) -> bool {
    let x0 = m.x();
    let y0 = m.y();
    let x1 = x0.saturating_add(m.width() as i32);
    let y1 = y0.saturating_add(m.height() as i32);
    if cx >= x0 && cx < x1 && cy >= y0 && cy < y1 {
        return true;
    }
    let sf = m.scale_factor();
    if sf > 0.0 && (sf - 1.0).abs() > 0.01 {
        let lx = (cx as f32 / sf).round() as i32;
        let ly = (cy as f32 / sf).round() as i32;
        return lx >= x0 && lx < x1 && ly >= y0 && ly < y1;
    }
    false
}

/// List visible desktop windows for snap-to-window selection during capture.
pub fn list_visible_windows() -> Result<Vec<WindowInfo>> {
    let windows = xcap::Window::all().context("failed to enumerate windows")?;
    let mut out = Vec::new();
    for w in windows {
        if w.is_minimized() || w.width() < 20 || w.height() < 20 {
            continue;
        }
        out.push(WindowInfo {
            id: w.id(),
            title: w.title().to_string(),
            app_name: w.app_name().to_string(),
            x: w.x(),
            y: w.y(),
            width: w.width(),
            height: w.height(),
        });
    }
    Ok(out)
}
