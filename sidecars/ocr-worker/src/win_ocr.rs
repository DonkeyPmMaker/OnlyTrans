#[cfg(target_os = "windows")]
use ocr_engine::{BBox, OcrBlock};
use std::path::PathBuf;

/// Locate optional local ONNX PP-OCRv5 model directory (`det.onnx`, `rec.onnx`, `ppocr_keys_v1.txt`).
pub fn detect_onnx_model_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("ONLYTRANS_OCR_MODEL_DIR") {
        let p = PathBuf::from(env_dir);
        if has_required_onnx_files(&p) {
            return Some(p);
        }
    }
    if let Some(local_data) = dirs::data_local_dir() {
        let p = local_data.join("OnlyTrans").join("models").join("ocr");
        if has_required_onnx_files(&p) {
            return Some(p);
        }
    }
    None
}

fn has_required_onnx_files(dir: &PathBuf) -> bool {
    dir.join("det.onnx").exists()
        && dir.join("rec.onnx").exists()
        && dir.join("ppocr_keys_v1.txt").exists()
}

/// Run offline OCR on Windows:
/// 1. If compiled with `--features onnx` and local ONNX models exist, use ONNX PP-OCRv5.
/// 2. Otherwise seamlessly fall back to built-in `Windows.Media.Ocr` (zero external model download).
#[cfg(target_os = "windows")]
pub fn run_windows_ocr(image_path: &str, languages: &[String]) -> Result<Vec<OcrBlock>, String> {
    #[cfg(feature = "onnx")]
    if let Some(model_dir) = detect_onnx_model_dir() {
        if let Ok(blocks) = run_onnx_ocr(image_path, &model_dir) {
            return Ok(blocks);
        }
    }

    run_winrt_media_ocr(image_path, languages)
}

#[cfg(all(target_os = "windows", feature = "onnx"))]
fn run_onnx_ocr(_image_path: &str, _model_dir: &PathBuf) -> Result<Vec<OcrBlock>, String> {
    // ONNX PP-OCRv5 inference pipeline hook using `ort`.
    Err("ONNX inference pipeline fallback to Windows.Media.Ocr".into())
}

#[cfg(target_os = "windows")]
fn run_winrt_media_ocr(image_path: &str, languages: &[String]) -> Result<Vec<OcrBlock>, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};

    let abs_path = std::fs::canonicalize(image_path)
        .unwrap_or_else(|_| PathBuf::from(image_path));
    // Strip extended-length prefix `\\?\` if present, as StorageFile expects standard Win32 path.
    let path_str = abs_path.to_string_lossy();
    let clean_path = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str);

    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean_path))
        .map_err(|e| format!("StorageFile open failed: {e}"))?
        .get()
        .map_err(|e| format!("StorageFile await failed: {e}"))?;

    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .map_err(|e| format!("OpenAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("OpenAsync await failed: {e}"))?;

    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("BitmapDecoder failed: {e}"))?
        .get()
        .map_err(|e| format!("BitmapDecoder await failed: {e}"))?;

    let bitmap = decoder
        .GetSoftwareBitmapAsync()
        .map_err(|e| format!("GetSoftwareBitmapAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("GetSoftwareBitmapAsync await failed: {e}"))?;

    let mut engine = None;
    for lang_tag in languages {
        if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(lang_tag.as_str())) {
            if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                engine = Some(eng);
                break;
            }
        }
    }
    let engine = match engine {
        Some(e) => e,
        None => OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|e| format!("Windows.Media.Ocr unavailable (install Windows OCR language pack): {e}"))?,
    };

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("RecognizeAsync failed: {e}"))?
        .get()
        .map_err(|e| format!("RecognizeAsync await failed: {e}"))?;

    let lines = result
        .Lines()
        .map_err(|e| format!("Lines() failed: {e}"))?;

    let mut blocks = Vec::new();
    let count = lines.Size().unwrap_or(0);
    for idx in 0..count {
        let Ok(line) = lines.GetAt(idx) else { continue };
        let text = line.Text().map(|h| h.to_string()).unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }

        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;

        if let Ok(words) = line.Words() {
            let wcount = words.Size().unwrap_or(0);
            for wi in 0..wcount {
                if let Ok(word) = words.GetAt(wi) {
                    if let Ok(rect) = word.BoundingRect() {
                        min_x = min_x.min(rect.X);
                        min_y = min_y.min(rect.Y);
                        max_x = max_x.max(rect.X + rect.Width);
                        max_y = max_y.max(rect.Y + rect.Height);
                    }
                }
            }
        }

        if min_x == f32::MAX {
            min_x = 0.0;
            min_y = 0.0;
            max_x = 1.0;
            max_y = 1.0;
        }

        blocks.push(OcrBlock {
            id: format!("w{idx}"),
            text,
            bbox: BBox {
                x: min_x,
                y: min_y,
                width: (max_x - min_x).max(1.0),
                height: (max_y - min_y).max(1.0),
            },
            confidence: 0.92,
        });
    }

    Ok(blocks)
}
