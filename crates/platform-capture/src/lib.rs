use anyhow::{Context, Result};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Zero-clone top-down 32-bit BGRA BMP encoder (~3ms for 2560x1440).
fn encode_rgba_bmp_fast(img: &RgbaImage) -> Vec<u8> {
    let w = img.width();
    let h = img.height();
    let raw = img.as_raw();
    let pixel_bytes = raw.len();
    let file_size = 54u32.saturating_add(pixel_bytes as u32);
    let mut buf = Vec::with_capacity(54 + pixel_bytes);

    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());

    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(w as i32).to_le_bytes());
    buf.extend_from_slice(&(-(h as i32)).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    for px in raw.chunks_exact(4) {
        buf.push(px[2]);
        buf.push(px[1]);
        buf.push(px[0]);
        buf.push(px[3]);
    }
    buf
}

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

    let bmp_bytes = encode_rgba_bmp_fast(&image);

    Ok(CapturedFrame {
        frame_id: Uuid::new_v4().to_string(),
        monitor: info,
        image,
        png_bytes: bmp_bytes,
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

/// Capture ALL connected monitors so the user can freely select on any screen.
pub fn capture_all_monitors() -> Result<Vec<CapturedFrame>> {
    let monitors = xcap::Monitor::all().context("failed to enumerate monitors")?;
    if monitors.is_empty() {
        anyhow::bail!("no monitor found");
    }

    let mut frames = Vec::with_capacity(monitors.len());
    for monitor in monitors {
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

        let Ok(image) = monitor.capture_image() else {
            continue;
        };

        let bmp_bytes = encode_rgba_bmp_fast(&image);

        frames.push(CapturedFrame {
            frame_id: Uuid::new_v4().to_string(),
            monitor: info,
            image,
            png_bytes: bmp_bytes,
        });
    }

    if frames.is_empty() {
        anyhow::bail!("failed to capture any monitor");
    }
    Ok(frames)
}

/// List metadata of all connected monitors (used at startup to pre-warm per-monitor overlays).
pub fn list_monitors() -> Result<Vec<MonitorInfo>> {
    let monitors = xcap::Monitor::all().context("failed to enumerate monitors")?;
    Ok(monitors
        .into_iter()
        .map(|m| MonitorInfo {
            id: m.id(),
            name: m.name().to_string(),
            x: m.x(),
            y: m.y(),
            width: m.width(),
            height: m.height(),
            scale_factor: m.scale_factor(),
            is_primary: m.is_primary(),
        })
        .collect())
}

/// Return metadata of the monitor containing `cursor_pos`, falling back to the primary monitor.
pub fn monitor_at_point(cursor_pos: Option<(i32, i32)>) -> Result<MonitorInfo> {
    let monitors = xcap::Monitor::all().context("failed to enumerate monitors")?;
    let idx = cursor_pos
        .and_then(|(cx, cy)| monitors.iter().position(|m| monitor_contains_point(m, cx, cy)))
        .or_else(|| monitors.iter().position(|m| m.is_primary()))
        .or(if monitors.is_empty() { None } else { Some(0) })
        .context("no monitor found")?;
    let m = &monitors[idx];
    Ok(MonitorInfo {
        id: m.id(),
        name: m.name().to_string(),
        x: m.x(),
        y: m.y(),
        width: m.width(),
        height: m.height(),
        scale_factor: m.scale_factor(),
        is_primary: m.is_primary(),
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
