mod win_ocr;

use ocr_engine::{OcrBlock, WorkerRequest, WorkerResponse};
#[cfg(target_os = "macos")]
use serde::Deserialize;
use std::io::{self, BufRead, Write};

#[cfg(target_os = "macos")]
extern "C" {
    fn onlytrans_vision_ocr(image_path: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    fn onlytrans_free_str(ptr: *mut std::ffi::c_char);
}

#[cfg(target_os = "macos")]
#[derive(Debug, Deserialize)]
struct NativeVisionOutput {
    blocks: Option<Vec<OcrBlock>>,
    error: Option<String>,
}

#[cfg(target_os = "macos")]
fn run_ocr(image_path: &str, _languages: &[String]) -> Result<Vec<OcrBlock>, String> {
    let c_path = std::ffi::CString::new(image_path).map_err(|e| e.to_string())?;
    let raw_ptr = unsafe { onlytrans_vision_ocr(c_path.as_ptr()) };
    if raw_ptr.is_null() {
        return Err("Vision OCR returned null".into());
    }
    let json_str = unsafe {
        let s = std::ffi::CStr::from_ptr(raw_ptr)
            .to_string_lossy()
            .into_owned();
        onlytrans_free_str(raw_ptr);
        s
    };

    let parsed: NativeVisionOutput =
        serde_json::from_str(&json_str).map_err(|e| format!("invalid Vision JSON: {e}"))?;
    if let Some(err) = parsed.error {
        return Err(err);
    }
    Ok(parsed.blocks.unwrap_or_default())
}

#[cfg(target_os = "windows")]
fn run_ocr(image_path: &str, languages: &[String]) -> Result<Vec<OcrBlock>, String> {
    win_ocr::run_windows_ocr(image_path, languages)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn run_ocr(_image_path: &str, _languages: &[String]) -> Result<Vec<OcrBlock>, String> {
    let _ = win_ocr::detect_onnx_model_dir();
    Err("OCR backend is currently supported on macOS and Windows".into())
}

fn main() {
    let _ = win_ocr::detect_onnx_model_dir();
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: WorkerRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = WorkerResponse {
                    id: String::new(),
                    ok: false,
                    error: Some(format!("invalid request: {e}")),
                    blocks: Vec::new(),
                };
                let _ = writeln!(stdout, "{}", serde_json::to_string(&resp).unwrap());
                let _ = stdout.flush();
                continue;
            }
        };

        let resp = match run_ocr(&req.image_path, &req.languages) {
            Ok(blocks) => WorkerResponse {
                id: req.id,
                ok: true,
                error: None,
                blocks,
            },
            Err(e) => WorkerResponse {
                id: req.id,
                ok: false,
                error: Some(e),
                blocks: Vec::new(),
            },
        };

        let _ = writeln!(stdout, "{}", serde_json::to_string(&resp).unwrap());
        let _ = stdout.flush();
    }
}
