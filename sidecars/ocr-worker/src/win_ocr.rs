#[cfg(target_os = "windows")]
use ocr_engine::{BBox, OcrBlock};
use std::path::{Path, PathBuf};

/// Locate local ONNX PP-OCRv4 model directory (`det.onnx`, `rec.onnx`, `ppocr_keys_v1.txt`).
/// Priority:
/// 1. `ONLYTRANS_OCR_MODEL_DIR` env override
/// 2. Bundled installation directories next to the executable
/// 3. User local data directory (`%LOCALAPPDATA%\OnlyTrans\models\ocr`)
pub fn detect_onnx_model_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("ONLYTRANS_OCR_MODEL_DIR") {
        let p = PathBuf::from(env_dir);
        if has_required_onnx_files(&p) {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let mut candidates = vec![
                dir.join("ocr-models"),
                dir.join("resources").join("ocr-models"),
            ];
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("ocr-models"));
                candidates.push(parent.join("resources").join("ocr-models"));
            }
            for p in candidates {
                if has_required_onnx_files(&p) {
                    return Some(p);
                }
            }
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

fn has_required_onnx_files(dir: &Path) -> bool {
    dir.join("det.onnx").exists()
        && dir.join("rec.onnx").exists()
        && dir.join("ppocr_keys_v1.txt").exists()
}

fn is_cjk_or_punct(c: char) -> bool {
    matches!(
        c as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
            | 0xFF00..=0xFFEF
    )
}

/// Remove spurious ASCII spaces inserted between adjacent CJK characters / CJK punctuation
/// by `Windows.Media.Ocr`, while keeping spaces around Latin words and numbers.
pub fn clean_cjk_spaces(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for i in 0..chars.len() {
        let c = chars[i];
        if c == ' ' {
            let prev = if i > 0 { Some(chars[i - 1]) } else { None };
            let next = chars.get(i + 1).copied();
            if let (Some(p), Some(n)) = (prev, next) {
                if is_cjk_or_punct(p) && is_cjk_or_punct(n) {
                    continue;
                }
            }
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Greedy CTC decoder for PP-OCR recognition logits `[1, seq_len, num_classes]`.
#[allow(dead_code)]
fn ctc_decode(data: &[f32], seq_len: usize, num_classes: usize, dict: &[String]) -> (String, f32) {
    let mut text = String::new();
    let mut prev_idx: usize = 0;
    let mut score_sum: f32 = 0.0;
    let mut count: usize = 0;

    for t in 0..seq_len {
        let row = &data[t * num_classes..(t + 1) * num_classes];
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (c, &v) in row.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_idx = c;
            }
        }

        if best_idx != 0 && best_idx != prev_idx {
            if let Some(ch) = dict.get(best_idx) {
                text.push_str(ch);
                score_sum += best_val;
                count += 1;
            }
        }
        prev_idx = best_idx;
    }

    let avg_conf = if count > 0 {
        score_sum / count as f32
    } else {
        0.0
    };
    (text.trim().to_string(), avg_conf)
}

/// Run offline OCR on Windows:
/// 1. If compiled with `--features onnx` and local ONNX models exist, use ONNX PP-OCRv4.
/// 2. Otherwise seamlessly fall back to upgraded `Windows.Media.Ocr` (auto dark-mode inversion,
///    upscaling, and CJK space cleanup).
#[cfg(target_os = "windows")]
pub fn run_windows_ocr(image_path: &str, languages: &[String]) -> Result<Vec<OcrBlock>, String> {
    #[cfg(feature = "onnx")]
    if let Some(model_dir) = detect_onnx_model_dir() {
        match onnx_impl::run_onnx_ocr(image_path, &model_dir) {
            Ok(blocks) => return Ok(blocks),
            Err(e) => {
                eprintln!("[ocr-worker] ONNX PP-OCRv4 failed, falling back to Windows.Media.Ocr: {e}");
            }
        }
    }

    run_winrt_media_ocr(image_path, languages)
}

#[cfg(all(target_os = "windows", feature = "onnx"))]
mod onnx_impl {
    use super::ctc_decode;
    use image::{imageops::FilterType, Rgb, RgbImage};
    use ocr_engine::{BBox, OcrBlock};
    use ort::{
        environment::Environment,
        session::{builder::GraphOptimizationLevel, Session},
        value::Tensor,
    };
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};

    struct OnnxOcrEngine {
        _env: Environment,
        det_session: Session,
        rec_session: Session,
        dict: Vec<String>,
    }

    static ONNX_ENGINE: OnceLock<Mutex<Option<(PathBuf, OnnxOcrEngine)>>> = OnceLock::new();

    impl OnnxOcrEngine {
        fn load(model_dir: &Path) -> Result<Self, String> {
            let det_path = model_dir.join("det.onnx");
            let rec_path = model_dir.join("rec.onnx");
            let dict_path = model_dir.join("ppocr_keys_v1.txt");

            eprintln!(
                "[ocr-worker] loading PP-OCRv4 ONNX models from {}",
                model_dir.display()
            );

            let env = ort::init()
                .build()
                .map_err(|e| format!("ort init failed: {e}"))?;

            let det_session = Session::builder(&env)
                .map_err(|e| format!("det session builder failed: {e}"))?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(|e| format!("det opt level failed: {e}"))?
                .with_intra_threads(4)
                .map_err(|e| format!("det threads failed: {e}"))?
                .commit_from_file(&det_path)
                .map_err(|e| format!("failed to load {}: {e}", det_path.display()))?;

            let rec_session = Session::builder(&env)
                .map_err(|e| format!("rec session builder failed: {e}"))?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(|e| format!("rec opt level failed: {e}"))?
                .with_intra_threads(4)
                .map_err(|e| format!("rec threads failed: {e}"))?
                .commit_from_file(&rec_path)
                .map_err(|e| format!("failed to load {}: {e}", rec_path.display()))?;

            let raw_dict = std::fs::read_to_string(&dict_path)
                .map_err(|e| format!("failed to read {}: {e}", dict_path.display()))?;

            let mut dict = Vec::with_capacity(6700);
            dict.push(String::new()); // index 0: CTC blank
            for line in raw_dict.lines() {
                dict.push(line.trim_end_matches(&['\r', '\n'][..]).to_string());
            }
            dict.push(" ".to_string()); // use_space_char = true

            eprintln!(
                "[ocr-worker] PP-OCRv4 ONNX ready (dict_len={})",
                dict.len()
            );

            Ok(Self {
                _env: env,
                det_session,
                rec_session,
                dict,
            })
        }

        fn recognize(&mut self, image_path: &str) -> Result<Vec<OcrBlock>, String> {
            let orig = image::open(image_path)
                .map_err(|e| format!("failed to open image {image_path}: {e}"))?
                .to_rgb8();
            let orig_w = orig.width();
            let orig_h = orig.height();
            if orig_w == 0 || orig_h == 0 {
                return Ok(Vec::new());
            }

            let pad: u32 = 16;
            let border_color = median_border_rgb(&orig);
            let padded_w = orig_w + pad * 2;
            let padded_h = orig_h + pad * 2;
            let mut padded = RgbImage::from_pixel(padded_w, padded_h, border_color);
            image::imageops::overlay(&mut padded, &orig, pad as i64, pad as i64);

            // 1. Detection
            let mut boxes = self.detect_boxes(&padded, pad, orig_w, orig_h)?;
            sort_f32_boxes_reading_order(&mut boxes);

            // 2. Recognition
            let mut blocks = Vec::new();
            for (idx, (bx0, by0, bx1, by1)) in boxes.into_iter().enumerate() {
                let cx0 = (bx0.floor().max(0.0) as u32).min(padded_w.saturating_sub(1));
                let cy0 = (by0.floor().max(0.0) as u32).min(padded_h.saturating_sub(1));
                let cx1 = (bx1.ceil().max(cx0 as f32 + 1.0) as u32).min(padded_w);
                let cy1 = (by1.ceil().max(cy0 as f32 + 1.0) as u32).min(padded_h);
                let cw = cx1.saturating_sub(cx0);
                let ch = cy1.saturating_sub(cy0);
                if cw < 2 || ch < 2 {
                    continue;
                }

                let crop = image::imageops::crop_imm(&padded, cx0, cy0, cw, ch).to_image();
                let (text, conf) = self.recognize_crop(&crop)?;
                if text.is_empty() || conf < 0.35 {
                    continue;
                }

                // Map back to original unpadded coordinates
                let ox0 = (bx0 - pad as f32).clamp(0.0, orig_w as f32);
                let oy0 = (by0 - pad as f32).clamp(0.0, orig_h as f32);
                let ox1 = (bx1 - pad as f32).clamp(ox0 + 1.0, orig_w as f32);
                let oy1 = (by1 - pad as f32).clamp(oy0 + 1.0, orig_h as f32);

                blocks.push(OcrBlock {
                    id: format!("onnx{idx}"),
                    text,
                    bbox: BBox {
                        x: ox0,
                        y: oy0,
                        width: (ox1 - ox0).max(1.0),
                        height: (oy1 - oy0).max(1.0),
                    },
                    confidence: conf.clamp(0.0, 1.0),
                });
            }

            Ok(blocks)
        }

        fn detect_boxes(
            &mut self,
            padded: &RgbImage,
            pad: u32,
            orig_w: u32,
            orig_h: u32,
        ) -> Result<Vec<(f32, f32, f32, f32)>, String> {
            let pw = padded.width();
            let ph = padded.height();
            let max_side = 1280.0f32;
            let cur_max = pw.max(ph) as f32;
            let scale = if cur_max > max_side {
                max_side / cur_max
            } else {
                1.0
            };

            let det_w = (((pw as f32 * scale) as u32 + 31) / 32 * 32).max(32);
            let det_h = (((ph as f32 * scale) as u32 + 31) / 32 * 32).max(32);

            let resized = if det_w == pw && det_h == ph {
                padded.clone()
            } else {
                image::imageops::resize(padded, det_w, det_h, FilterType::Triangle)
            };

            let hw = (det_w * det_h) as usize;
            let mut input = vec![0.0f32; 3 * hw];
            for y in 0..det_h {
                for x in 0..det_w {
                    let p = resized.get_pixel(x, y).0;
                    let idx = (y * det_w + x) as usize;
                    // BGR order with ImageNet normalization
                    input[idx] = (p[2] as f32 / 255.0 - 0.485) / 0.229;
                    input[hw + idx] = (p[1] as f32 / 255.0 - 0.456) / 0.224;
                    input[2 * hw + idx] = (p[0] as f32 / 255.0 - 0.406) / 0.225;
                }
            }

            let tensor = Tensor::from_array(([1usize, 3, det_h as usize, det_w as usize], input))
                .map_err(|e| format!("det input tensor failed: {e}"))?;
            let outputs = self
                .det_session
                .run(ort::inputs![tensor])
                .map_err(|e| format!("det inference failed: {e}"))?;
            let (shape, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("det output extract failed: {e}"))?;

            if shape.len() != 4 {
                return Err(format!("unexpected det output shape: {shape:?}"));
            }
            let out_h = shape[2] as usize;
            let out_w = shape[3] as usize;

            let boxes = extract_boxes_bfs(data, out_w, out_h, pw as f32, ph as f32);
            if boxes.is_empty() {
                Ok(vec![(
                    pad as f32,
                    pad as f32,
                    (pad + orig_w) as f32,
                    (pad + orig_h) as f32,
                )])
            } else {
                Ok(boxes)
            }
        }

        fn recognize_crop(&mut self, crop: &RgbImage) -> Result<(String, f32), String> {
            let cw = crop.width().max(1);
            let ch = crop.height().max(1);
            let rec_h: u32 = 48;
            let rec_w: u32 = ((cw as f32 / ch as f32) * rec_h as f32)
                .ceil()
                .clamp(16.0, 2048.0) as u32;

            let resized = image::imageops::resize(crop, rec_w, rec_h, FilterType::CatmullRom);
            let hw = (rec_w * rec_h) as usize;
            let mut input = vec![0.0f32; 3 * hw];
            for y in 0..rec_h {
                for x in 0..rec_w {
                    let p = resized.get_pixel(x, y).0;
                    let idx = (y * rec_w + x) as usize;
                    // BGR order normalized to [-1.0, 1.0]
                    input[idx] = (p[2] as f32 / 255.0 - 0.5) / 0.5;
                    input[hw + idx] = (p[1] as f32 / 255.0 - 0.5) / 0.5;
                    input[2 * hw + idx] = (p[0] as f32 / 255.0 - 0.5) / 0.5;
                }
            }

            let tensor = Tensor::from_array(([1usize, 3, rec_h as usize, rec_w as usize], input))
                .map_err(|e| format!("rec input tensor failed: {e}"))?;
            let outputs = self
                .rec_session
                .run(ort::inputs![tensor])
                .map_err(|e| format!("rec inference failed: {e}"))?;
            let (shape, data) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| format!("rec output extract failed: {e}"))?;

            if shape.len() != 3 {
                return Err(format!("unexpected rec output shape: {shape:?}"));
            }
            let seq_len = shape[1] as usize;
            let num_classes = shape[2] as usize;
            Ok(ctc_decode(data, seq_len, num_classes, &self.dict))
        }
    }

    pub fn run_onnx_ocr(image_path: &str, model_dir: &Path) -> Result<Vec<OcrBlock>, String> {
        let mutex = ONNX_ENGINE.get_or_init(|| Mutex::new(None));
        let mut guard = mutex
            .lock()
            .map_err(|_| "ONNX engine mutex poisoned".to_string())?;

        let needs_reload = match guard.as_ref() {
            Some((cached_dir, _)) => cached_dir != model_dir,
            None => true,
        };
        if needs_reload {
            let engine = OnnxOcrEngine::load(model_dir)?;
            *guard = Some((model_dir.to_path_buf(), engine));
        }

        guard
            .as_mut()
            .unwrap()
            .1
            .recognize(image_path)
    }

    fn median_border_rgb(img: &RgbImage) -> Rgb<u8> {
        let w = img.width();
        let h = img.height();
        let mut rs = Vec::new();
        let mut gs = Vec::new();
        let mut bs = Vec::new();
        let step_x = (w / 64).max(1);
        let step_y = (h / 64).max(1);

        let mut x = 0;
        while x < w {
            for y in [0, h - 1] {
                let p = img.get_pixel(x, y).0;
                rs.push(p[0]);
                gs.push(p[1]);
                bs.push(p[2]);
            }
            x += step_x;
        }
        let mut y = 0;
        while y < h {
            for x in [0, w - 1] {
                let p = img.get_pixel(x, y).0;
                rs.push(p[0]);
                gs.push(p[1]);
                bs.push(p[2]);
            }
            y += step_y;
        }

        if rs.is_empty() {
            return Rgb([255, 255, 255]);
        }
        rs.sort_unstable();
        gs.sort_unstable();
        bs.sort_unstable();
        let mid = rs.len() / 2;
        Rgb([rs[mid], gs[mid], bs[mid]])
    }

    fn extract_boxes_bfs(
        prob_map: &[f32],
        out_w: usize,
        out_h: usize,
        padded_w: f32,
        padded_h: f32,
    ) -> Vec<(f32, f32, f32, f32)> {
        const THRESH: f32 = 0.3;
        const BOX_SCORE_THRESH: f32 = 0.5;
        const UNCLIP_RATIO: f32 = 1.6;

        let total = out_w * out_h;
        let mut visited = vec![false; total];
        let mut queue = VecDeque::new();
        let mut boxes = Vec::new();

        let scale_x = padded_w / out_w as f32;
        let scale_y = padded_h / out_h as f32;

        for sy in 0..out_h {
            for sx in 0..out_w {
                let sidx = sy * out_w + sx;
                if visited[sidx] || prob_map[sidx] <= THRESH {
                    continue;
                }
                visited[sidx] = true;
                queue.push_back((sx, sy));

                let mut min_x = sx;
                let mut max_x = sx;
                let mut min_y = sy;
                let mut max_y = sy;
                let mut score_sum = 0.0f32;
                let mut count = 0usize;

                while let Some((cx, cy)) = queue.pop_front() {
                    let cidx = cy * out_w + cx;
                    score_sum += prob_map[cidx];
                    count += 1;

                    min_x = min_x.min(cx);
                    max_x = max_x.max(cx);
                    min_y = min_y.min(cy);
                    max_y = max_y.max(cy);

                    let y0 = cy.saturating_sub(1);
                    let y1 = (cy + 1).min(out_h - 1);
                    let x0 = cx.saturating_sub(1);
                    let x1 = (cx + 1).min(out_w - 1);
                    for ny in y0..=y1 {
                        for nx in x0..=x1 {
                            let nidx = ny * out_w + nx;
                            if !visited[nidx] && prob_map[nidx] > THRESH {
                                visited[nidx] = true;
                                queue.push_back((nx, ny));
                            }
                        }
                    }
                }

                let w = (max_x - min_x + 1) as f32;
                let h = (max_y - min_y + 1) as f32;
                let mean_score = if count > 0 {
                    score_sum / count as f32
                } else {
                    0.0
                };
                if w < 3.0 || h < 3.0 || mean_score < BOX_SCORE_THRESH {
                    continue;
                }

                let expand = (w * h * UNCLIP_RATIO) / (2.0 * (w + h));
                let ex_x = expand.max(3.0);
                let ex_y = expand.max(2.0);

                let bx0 = ((min_x as f32 - ex_x).max(0.0)) * scale_x;
                let by0 = ((min_y as f32 - ex_y).max(0.0)) * scale_y;
                let bx1 = (((max_x + 1) as f32 + ex_x).min(out_w as f32)) * scale_x;
                let by1 = (((max_y + 1) as f32 + ex_y).min(out_h as f32)) * scale_y;
                boxes.push((bx0, by0, bx1, by1));
            }
        }

        boxes
    }

    fn sort_f32_boxes_reading_order(boxes: &mut Vec<(f32, f32, f32, f32)>) {
        if boxes.len() <= 1 {
            return;
        }
        boxes.sort_by(|a, b| {
            let cy_a = (a.1 + a.3) * 0.5;
            let cy_b = (b.1 + b.3) * 0.5;
            cy_a.partial_cmp(&cy_b)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        });

        let mut rows: Vec<(f32, f32, Vec<(f32, f32, f32, f32)>)> = Vec::new();
        for b in boxes.drain(..) {
            let b_cy = (b.1 + b.3) * 0.5;
            let b_h = (b.3 - b.1).max(1.0);
            let mut best_row: Option<(usize, f32)> = None;
            for (idx, (row_cy, row_h, members)) in rows.iter().enumerate() {
                let min_h = row_h.min(b_h).max(1.0);
                let row_top = members.iter().map(|m| m.1).fold(f32::MAX, f32::min);
                let row_bot = members.iter().map(|m| m.3).fold(f32::MIN, f32::max);
                let overlap_y = (row_bot.min(b.3) - row_top.max(b.1)).max(0.0);
                let dist = (row_cy - b_cy).abs();
                if overlap_y >= 0.45 * min_h || dist <= 0.45 * min_h {
                    if best_row.map(|(_, d)| dist < d).unwrap_or(true) {
                        best_row = Some((idx, dist));
                    }
                }
            }
            if let Some((idx, _)) = best_row {
                let (row_cy, row_h, members) = &mut rows[idx];
                let n = members.len() as f32;
                *row_cy = (*row_cy * n + b_cy) / (n + 1.0);
                *row_h = (*row_h * n + b_h) / (n + 1.0);
                members.push(b);
            } else {
                rows.push((b_cy, b_h, vec![b]));
            }
        }

        rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        for (_, _, mut members) in rows {
            members.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            boxes.extend(members);
        }
    }
}

#[cfg(target_os = "windows")]
fn preprocess_for_winrt_ocr(image_path: &str) -> Option<(PathBuf, f32, f32, u32, u32)> {
    use image::{imageops::FilterType, Rgb, RgbImage};

    let img = image::open(image_path).ok()?.to_rgb8();
    let orig_w = img.width();
    let orig_h = img.height();
    if orig_w == 0 || orig_h == 0 {
        return None;
    }

    let mut lum_sum = 0.0f64;
    let total_px = (orig_w as f64) * (orig_h as f64);
    for p in img.pixels() {
        lum_sum += 0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64;
    }
    let avg_lum = lum_sum / total_px;
    let invert = avg_lum < 110.0;
    let scale: u32 = if orig_w.max(orig_h) < 1600 { 2 } else { 1 };

    if !invert && scale == 1 {
        return None;
    }

    let mut work = img;
    if invert {
        for p in work.pixels_mut() {
            p.0 = [255 - p.0[0], 255 - p.0[1], 255 - p.0[2]];
        }
    }
    if scale > 1 {
        work = image::imageops::resize(
            &work,
            orig_w * scale,
            orig_h * scale,
            FilterType::CatmullRom,
        );
    }

    let pad: u32 = 20;
    let bg = if invert {
        Rgb([255, 255, 255])
    } else {
        *work.get_pixel(0, 0)
    };
    let mut canvas = RgbImage::from_pixel(work.width() + pad * 2, work.height() + pad * 2, bg);
    image::imageops::overlay(&mut canvas, &work, pad as i64, pad as i64);

    let tmp_path = std::env::temp_dir().join(format!(
        "onlytrans_winrt_prep_{}.bmp",
        uuid::Uuid::new_v4()
    ));
    canvas.save(&tmp_path).ok()?;
    Some((tmp_path, scale as f32, pad as f32, orig_w, orig_h))
}

#[cfg(target_os = "windows")]
fn run_winrt_media_ocr(image_path: &str, languages: &[String]) -> Result<Vec<OcrBlock>, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};

    let prep = preprocess_for_winrt_ocr(image_path);
    let (target_path, scale, pad, orig_dims) = match &prep {
        Some((p, s, pd, ow, oh)) => (p.to_string_lossy().to_string(), *s, *pd, Some((*ow, *oh))),
        None => (image_path.to_string(), 1.0, 0.0, None),
    };

    let result = (|| -> Result<Vec<OcrBlock>, String> {
        let abs_path = std::fs::canonicalize(&target_path)
            .unwrap_or_else(|_| PathBuf::from(&target_path));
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
            None => OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
                format!("Windows.Media.Ocr unavailable (install Windows OCR language pack): {e}")
            })?,
        };

        let result = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("RecognizeAsync failed: {e}"))?
            .get()
            .map_err(|e| format!("RecognizeAsync await failed: {e}"))?;

        let lines = result.Lines().map_err(|e| format!("Lines() failed: {e}"))?;

        let mut blocks = Vec::new();
        let count = lines.Size().unwrap_or(0);
        for idx in 0..count {
            let Ok(line) = lines.GetAt(idx) else { continue };
            let raw_text = line.Text().map(|h| h.to_string()).unwrap_or_default();
            let text = clean_cjk_spaces(&raw_text);
            if text.is_empty() {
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

            let mut x = (min_x - pad) / scale;
            let mut y = (min_y - pad) / scale;
            let mut w = (max_x - min_x) / scale;
            let mut h = (max_y - min_y) / scale;
            if let Some((ow, oh)) = orig_dims {
                x = x.clamp(0.0, ow as f32);
                y = y.clamp(0.0, oh as f32);
                w = w.clamp(1.0, (ow as f32 - x).max(1.0));
                h = h.clamp(1.0, (oh as f32 - y).max(1.0));
            } else {
                w = w.max(1.0);
                h = h.max(1.0);
            }

            blocks.push(OcrBlock {
                id: format!("w{idx}"),
                text,
                bbox: BBox {
                    x,
                    y,
                    width: w,
                    height: h,
                },
                confidence: 0.92,
            });
        }

        Ok(blocks)
    })();

    if let Some((tmp_path, _, _, _, _)) = prep {
        let _ = std::fs::remove_file(tmp_path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_spaces_between_cjk_but_keeps_latin_spaces() {
        assert_eq!(
            clean_cjk_spaces("刚 才 沙 盒 内 导 致 Cargo 卡 住 ， 已 切 换"),
            "刚才沙盒内导致 Cargo 卡住，已切换"
        );
        assert_eq!(
            clean_cjk_spaces("Hello world 测 试 ocr-worker 模 型"),
            "Hello world 测试 ocr-worker 模型"
        );
    }

    #[test]
    fn ctc_decodes_blanks_and_duplicates() {
        let dict = vec![
            "".into(),
            "你".into(),
            "好".into(),
            "A".into(),
            " ".into(),
        ];
        // Sequence indices: [1, 1, 0, 2, 0, 3, 3, 0, 3] -> "你好AA"
        let num_classes = dict.len();
        let seq = [1, 1, 0, 2, 0, 3, 3, 0, 3];
        let mut data = vec![0.0f32; seq.len() * num_classes];
        for (t, &idx) in seq.iter().enumerate() {
            data[t * num_classes + idx] = 0.9;
        }
        let (text, conf) = ctc_decode(&data, seq.len(), num_classes, &dict);
        assert_eq!(text, "你好AA");
        assert!((conf - 0.9).abs() < 1e-5);
    }
}
