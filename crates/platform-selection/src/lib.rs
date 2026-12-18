use anyhow::{Context, Result};
use arboard::Clipboard;
use serde::{Deserialize, Serialize};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectionResult {
    pub text: String,
    pub source: SelectionSource,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SelectionSource {
    Accessibility,
    ClipboardFallback,
}

/// Read currently selected text from the frontmost application.
/// Uses OS accessibility first (macOS AX / Windows UIA), falling back to
/// safe clipboard snapshot -> simulated copy -> read -> restore.
pub fn get_selected_text() -> Result<SelectionResult> {
    if let Ok(Some(text)) = try_read_accessibility_selection() {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Ok(SelectionResult {
                text: trimmed.to_string(),
                source: SelectionSource::Accessibility,
            });
        }
    }

    let text = read_via_clipboard_fallback()?;
    Ok(SelectionResult {
        text,
        source: SelectionSource::ClipboardFallback,
    })
}

fn try_read_accessibility_selection() -> Result<Option<String>> {
    // Phase 1 Spike 2 hook:
    // - macOS: AXUIElementCopyAttributeValue(kAXSelectedTextAttribute)
    // - Windows: UI Automation TextPattern.GetSelection()
    // Returns None here to exercise the clipboard fallback safely across all apps.
    Ok(None)
}

fn read_via_clipboard_fallback() -> Result<String> {
    let mut clipboard = Clipboard::new().context("failed to access system clipboard")?;
    let prev_text = clipboard.get_text().ok();
    let sentinel = format!("__onlytrans_probe_{}__", std::process::id());
    let _ = clipboard.set_text(sentinel.clone());

    trigger_system_copy()?;

    let deadline = Instant::now() + Duration::from_millis(220);
    let mut captured = String::new();
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(15));
        if let Ok(current) = clipboard.get_text() {
            if current != sentinel && !current.trim().is_empty() {
                captured = current;
                break;
            }
        }
    }

    // Restore previous clipboard text so user's clipboard is not clobbered.
    if let Some(prev) = prev_text {
        thread::sleep(Duration::from_millis(30));
        let _ = clipboard.set_text(prev);
    }

    Ok(captured.trim().to_string())
}

#[cfg(target_os = "macos")]
fn trigger_system_copy() -> Result<()> {
    use std::process::Command;
    let status = Command::new("osascript")
        .args([
            "-e",
            "tell application \"System Events\" to keystroke \"c\" using command down",
        ])
        .status()
        .context("failed to invoke osascript for Cmd+C")?;
    if !status.success() {
        anyhow::bail!("osascript Cmd+C failed (check Accessibility permission)");
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn trigger_system_copy() -> Result<()> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
        VK_MENU, VK_SHIFT,
    };

    fn key_input(vk: u16, key_up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    // Release Alt/Shift in case user triggered selection via Alt+D, then send Ctrl+C.
    let inputs = [
        key_input(VK_MENU, true),
        key_input(VK_SHIFT, true),
        key_input(VK_CONTROL, false),
        key_input(b'C' as u16, false),
        key_input(b'C' as u16, true),
        key_input(VK_CONTROL, true),
    ];

    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent != inputs.len() as u32 {
        anyhow::bail!("SendInput Ctrl+C sent {sent}/{} events", inputs.len());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn trigger_system_copy() -> Result<()> {
    Ok(())
}

/// Write plain text to the system clipboard.
pub fn write_clipboard_text(text: &str) -> Result<()> {
    let mut clipboard = Clipboard::new().context("failed to open clipboard")?;
    clipboard
        .set_text(text.to_string())
        .context("failed to write text to clipboard")
}

/// Write RGBA image data to the system clipboard.
pub fn write_clipboard_rgba(width: usize, height: usize, bytes: &[u8]) -> Result<()> {
    let mut clipboard = Clipboard::new().context("failed to open clipboard")?;
    clipboard
        .set_image(arboard::ImageData {
            width,
            height,
            bytes: std::borrow::Cow::Borrowed(bytes),
        })
        .context("failed to write image to clipboard")
}
