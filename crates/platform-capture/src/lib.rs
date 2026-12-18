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

/// Capture the primary monitor (or the monitor containing cursor) and return
/// both the decoded RGBA image and encoded PNG bytes for zero-base64 custom protocol transfer.
pub fn capture_primary_monitor() -> Result<CapturedFrame> {
    let monitors = xcap::Monitor::all().context("failed to enumerate monitors")?;
    let monitor = monitors
        .into_iter()
        .find(|m| m.is_primary())
        .or_else(|| xcap::Monitor::all().ok()?.into_iter().next())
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
