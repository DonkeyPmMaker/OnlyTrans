use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use uuid::Uuid;

/// Normalized pixel bounding box: [x, y, width, height].
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrBlock {
    pub id: String,
    pub text: String,
    pub bbox: BBox,
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrResult {
    pub full_text: String,
    pub blocks: Vec<OcrBlock>,
    pub merged_blocks: Vec<OcrBlock>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkerRequest {
    pub id: String,
    pub image_path: String,
    pub languages: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkerResponse {
    pub id: String,
    pub ok: bool,
    pub error: Option<String>,
    pub blocks: Vec<OcrBlock>,
}

/// Group OCR blocks into visual horizontal rows and sort rows top-to-bottom,
/// with blocks inside each row sorted left-to-right.
pub fn sort_blocks_reading_order(lines: Vec<OcrBlock>) -> Vec<OcrBlock> {
    let rows = group_blocks_into_rows(lines);
    rows.into_iter().flatten().collect()
}

fn group_blocks_into_rows(mut lines: Vec<OcrBlock>) -> Vec<Vec<OcrBlock>> {
    if lines.is_empty() {
        return Vec::new();
    }

    lines.sort_by(|a, b| {
        let cy_a = a.bbox.y + a.bbox.height * 0.5;
        let cy_b = b.bbox.y + b.bbox.height * 0.5;
        cy_a.partial_cmp(&cy_b)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.bbox
                    .x
                    .partial_cmp(&b.bbox.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    let mut rows: Vec<(f32, f32, Vec<OcrBlock>)> = Vec::new();
    for block in lines {
        let b_top = block.bbox.y;
        let b_bot = block.bbox.y + block.bbox.height;
        let b_cy = block.bbox.y + block.bbox.height * 0.5;
        let b_h = block.bbox.height.max(1.0);

        let mut best_row: Option<(usize, f32)> = None;
        for (idx, (row_cy, row_h, members)) in rows.iter().enumerate() {
            let min_h = row_h.min(b_h).max(1.0);
            let row_top = members
                .iter()
                .map(|m| m.bbox.y)
                .fold(f32::MAX, f32::min);
            let row_bot = members
                .iter()
                .map(|m| m.bbox.y + m.bbox.height)
                .fold(f32::MIN, f32::max);
            let overlap_y = (row_bot.min(b_bot) - row_top.max(b_top)).max(0.0);
            let center_dist = (row_cy - b_cy).abs();

            if overlap_y >= 0.45 * min_h || center_dist <= 0.45 * min_h {
                if best_row.map(|(_, d)| center_dist < d).unwrap_or(true) {
                    best_row = Some((idx, center_dist));
                }
            }
        }

        if let Some((idx, _)) = best_row {
            let (row_cy, row_h, members) = &mut rows[idx];
            let n = members.len() as f32;
            *row_cy = (*row_cy * n + b_cy) / (n + 1.0);
            *row_h = (*row_h * n + b_h) / (n + 1.0);
            members.push(block);
        } else {
            rows.push((b_cy, b_h, vec![block]));
        }
    }

    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    rows.into_iter()
        .map(|(_, _, mut members)| {
            members.sort_by(|a, b| {
                a.bbox
                    .x
                    .partial_cmp(&b.bbox.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            members
        })
        .collect()
}

/// Merge horizontal fragments that belong to the SAME visual line (e.g. inline code badges,
/// bold spans, or highlighted tokens split by OCR) into a single coherent line block.
/// Preserves separate table columns when horizontal gap is wide (> 3.0 * line_height)
/// and keeps line breaks between distinct visual rows.
pub fn merge_same_line_blocks(lines: Vec<OcrBlock>) -> Vec<OcrBlock> {
    if lines.is_empty() {
        return Vec::new();
    }

    let rows = group_blocks_into_rows(lines);
    let mut row_lines: Vec<OcrBlock> = Vec::new();

    for row in rows {
        let mut iter = row.into_iter();
        let Some(mut cur) = iter.next() else { continue };
        for next in iter {
            let line_h = cur.bbox.height.max(next.bbox.height).max(12.0);
            let gap = next.bbox.x - (cur.bbox.x + cur.bbox.width);
            if gap >= -line_h * 0.6 && gap <= line_h * 3.0 {
                let joiner = if ends_with_cjk_or_punct(&cur.text)
                    && starts_with_cjk_or_punct(&next.text)
                {
                    ""
                } else {
                    " "
                };
                cur.text = format!("{}{}{}", cur.text.trim_end(), joiner, next.text.trim_start());
                let x0 = cur.bbox.x.min(next.bbox.x);
                let y0 = cur.bbox.y.min(next.bbox.y);
                let x1 = (cur.bbox.x + cur.bbox.width).max(next.bbox.x + next.bbox.width);
                let y1 = (cur.bbox.y + cur.bbox.height).max(next.bbox.y + next.bbox.height);
                cur.bbox = BBox {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                };
                cur.confidence = (cur.confidence + next.confidence) / 2.0;
            } else {
                row_lines.push(cur);
                cur = next;
            }
        }
        row_lines.push(cur);
    }

    row_lines
}

/// Merge adjacent OCR lines into coherent paragraph blocks for both
/// smart line-break removal and Original Image Translation.
pub fn merge_text_blocks(lines: Vec<OcrBlock>) -> Vec<OcrBlock> {
    if lines.is_empty() {
        return Vec::new();
    }

    // Step 1: merge horizontally adjacent fragments on the same visual row.
    let row_lines = merge_same_line_blocks(lines);

    // Step 2: smart vertical paragraph merging across line blocks.
    if row_lines.is_empty() {
        return Vec::new();
    }
    let max_right = row_lines
        .iter()
        .map(|b| b.bbox.x + b.bbox.width)
        .fold(f32::MIN, f32::max);
    let max_line_w = row_lines
        .iter()
        .map(|b| b.bbox.width)
        .fold(f32::MIN, f32::max);
    let min_pos_gap: Option<f32> = if row_lines.len() >= 3 {
        row_lines
            .windows(2)
            .map(|w| w[1].bbox.y - (w[0].bbox.y + w[0].bbox.height))
            .filter(|g| *g > 0.0)
            .fold(None, |acc: Option<f32>, g| Some(acc.map_or(g, |a| a.min(g))))
    } else {
        None
    };

    struct ParaMeta {
        last_w: f32,
        last_right: f32,
        line_count: usize,
    }

    let mut merged: Vec<(OcrBlock, ParaMeta)> = Vec::new();
    for line in row_lines {
        if let Some((prev, meta)) = merged.last_mut() {
            let line_h = prev.bbox.height.max(line.bbox.height).max(1.0);
            // Use the height of the last single line, not the accumulated paragraph height.
            let line_h = if meta.line_count > 1 {
                line.bbox.height.max(1.0)
            } else {
                line_h
            };
            let vertical_gap = line.bbox.y - (prev.bbox.y + prev.bbox.height);
            let horiz_overlap = (prev.bbox.x + prev.bbox.width).min(line.bbox.x + line.bbox.width)
                - prev.bbox.x.max(line.bbox.x);
            let min_w = prev.bbox.width.min(line.bbox.width).max(1.0);
            let dx = prev.bbox.x - line.bbox.x;
            let aligned = horiz_overlap / min_w > 0.35
                || dx.abs() <= line_h * 1.5
                || (meta.line_count == 1 && dx > 0.0 && dx <= line_h * 2.5);
            let right_gap = max_right - meta.last_right;

            let gap_ok = vertical_gap >= -line_h * 0.3 && vertical_gap <= line_h * 0.55;
            let rhythm_ok = match min_pos_gap {
                Some(m) => !(vertical_gap > m * 1.8 && vertical_gap > line_h * 0.42),
                None => true,
            };
            let finished_para = ends_with_sentence_punct(&prev.text)
                && (vertical_gap > line_h * 0.42 || right_gap > line_h * 3.0);
            let short_line = right_gap > line_h * 6.0 && meta.last_w < max_line_w * 0.72;

            if gap_ok
                && rhythm_ok
                && aligned
                && !starts_with_list_marker(&line.text)
                && !finished_para
                && !short_line
            {
                let prev_trim = prev.text.trim_end();
                let joiner = if (ends_with_cjk_or_punct(prev_trim) || prev_trim.ends_with(','))
                    && starts_with_cjk_or_punct(&line.text)
                {
                    ""
                } else {
                    " "
                };
                prev.text = format!("{}{}{}", prev_trim, joiner, line.text.trim_start());
                let x0 = prev.bbox.x.min(line.bbox.x);
                let y0 = prev.bbox.y.min(line.bbox.y);
                let x1 = (prev.bbox.x + prev.bbox.width).max(line.bbox.x + line.bbox.width);
                let y1 = (prev.bbox.y + prev.bbox.height).max(line.bbox.y + line.bbox.height);
                prev.bbox = BBox {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                };
                prev.confidence = (prev.confidence + line.confidence) / 2.0;
                meta.last_w = line.bbox.width;
                meta.last_right = line.bbox.x + line.bbox.width;
                meta.line_count += 1;
                continue;
            }
        }
        let meta = ParaMeta {
            last_w: line.bbox.width,
            last_right: line.bbox.x + line.bbox.width,
            line_count: 1,
        };
        merged.push((line, meta));
    }

    merged.into_iter().map(|(b, _)| b).collect()
}

fn ends_with_sentence_punct(s: &str) -> bool {
    matches!(
        s.trim_end().chars().last(),
        Some('。' | '！' | '？' | '.' | '!' | '?' | '：' | ':' | '；' | ';')
    )
}

fn is_cn_numeral(c: char) -> bool {
    matches!(c, '一' | '二' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十')
}

/// Detect list items / headings that must start a new line: `1.`, `2)`, `10、`, `(1)`, `（一）`,
/// `- `, `* `, `+ `, bullets, markdown `#` headings and Chinese numerals like `一、`.
fn starts_with_list_marker(s: &str) -> bool {
    let chars: Vec<char> = s.trim_start().chars().collect();
    let Some(&first) = chars.first() else {
        return false;
    };

    if matches!(
        first,
        '•' | '·' | '▪' | '▸' | '►' | '‣' | '○' | '●' | '◆' | '◇' | '■' | '□' | '✓' | '✔' | '✕'
            | '✗' | '➤' | '➢'
    ) {
        return true;
    }
    if matches!(first, '-' | '*' | '+') {
        return chars.get(1).map_or(false, |c| c.is_whitespace());
    }
    if first == '#' {
        let hashes = chars.iter().take_while(|c| **c == '#').count();
        return hashes <= 6 && chars.get(hashes).map_or(false, |c| c.is_whitespace());
    }
    if first.is_ascii_digit() {
        let digits = chars.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 3 {
            return false;
        }
        return match chars.get(digits) {
            Some('.') => !chars.get(digits + 1).map_or(false, |c| c.is_ascii_digit()),
            Some(')' | '、' | '）' | ']') => true,
            _ => false,
        };
    }
    if matches!(first, '(' | '（' | '[') {
        let mut i = 1;
        if chars.get(i).map_or(false, |c| c.is_ascii_digit()) {
            while chars.get(i).map_or(false, |c| c.is_ascii_digit()) {
                i += 1;
            }
        } else if chars.get(i).map_or(false, |c| is_cn_numeral(*c)) {
            while chars.get(i).map_or(false, |c| is_cn_numeral(*c)) {
                i += 1;
            }
        } else {
            return false;
        }
        return matches!(chars.get(i), Some(')' | '）' | ']'));
    }
    if is_cn_numeral(first) {
        let n = chars.iter().take_while(|c| is_cn_numeral(**c)).count();
        return chars.get(n) == Some(&'、');
    }
    false
}

fn ends_with_cjk_or_punct(s: &str) -> bool {
    s.trim_end().chars().last().map(is_cjk_or_punct).unwrap_or(false)
}

fn starts_with_cjk_or_punct(s: &str) -> bool {
    s.trim_start().chars().next().map(is_cjk_or_punct).unwrap_or(false)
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

/// Persistent sidecar client communicating over newline-delimited JSON.
pub struct OcrWorkerClient {
    bin_path: PathBuf,
    child: Option<(Child, ChildStdin, BufReader<ChildStdout>)>,
}

impl OcrWorkerClient {
    pub fn new(bin_path: impl AsRef<Path>) -> Self {
        Self {
            bin_path: bin_path.as_ref().to_path_buf(),
            child: None,
        }
    }

    fn ensure_started(&mut self) -> Result<()> {
        if let Some((child, _, _)) = &mut self.child {
            if child.try_wait()?.is_none() {
                return Ok(());
            }
            self.child = None;
        }

        let mut cmd = Command::new(&self.bin_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn ocr-worker at {}", self.bin_path.display()))?;

        let stdin = child.stdin.take().context("missing ocr-worker stdin")?;
        let stdout = child.stdout.take().context("missing ocr-worker stdout")?;
        self.child = Some((child, stdin, BufReader::new(stdout)));
        Ok(())
    }

    pub fn recognize(&mut self, image_path: &Path, languages: Vec<String>) -> Result<OcrResult> {
        self.ensure_started()?;
        let (_, stdin, stdout) = self.child.as_mut().context("ocr-worker not started")?;

        let req = WorkerRequest {
            id: Uuid::new_v4().to_string(),
            image_path: image_path.to_string_lossy().to_string(),
            languages,
        };
        let mut line = serde_json::to_string(&req)?;
        line.push('\n');
        stdin.write_all(line.as_bytes())?;
        stdin.flush()?;

        let mut resp_line = String::new();
        stdout.read_line(&mut resp_line)?;
        if resp_line.trim().is_empty() {
            self.child = None;
            anyhow::bail!("ocr-worker exited unexpectedly");
        }

        let resp: WorkerResponse =
            serde_json::from_str(&resp_line).context("invalid JSON response from ocr-worker")?;
        if !resp.ok {
            anyhow::bail!(
                "ocr-worker failed: {}",
                resp.error.unwrap_or_else(|| "unknown error".into())
            );
        }

        let sorted_blocks = sort_blocks_reading_order(resp.blocks);
        let merged_blocks = merge_text_blocks(sorted_blocks.clone());
        let full_text = merged_blocks
            .iter()
            .map(|b| b.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        Ok(OcrResult {
            full_text,
            blocks: sorted_blocks,
            merged_blocks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_adjacent_english_and_cjk_lines() {
        let lines = vec![
            OcrBlock {
                id: "1".into(),
                text: "Hello".into(),
                bbox: BBox { x: 10.0, y: 10.0, width: 80.0, height: 20.0 },
                confidence: 0.99,
            },
            OcrBlock {
                id: "2".into(),
                text: "world".into(),
                bbox: BBox { x: 10.0, y: 34.0, width: 75.0, height: 20.0 },
                confidence: 0.95,
            },
        ];
        let merged = merge_text_blocks(lines);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].text, "Hello world");
        assert_eq!(merged[0].bbox.height, 44.0);
    }

    #[test]
    fn merges_same_line_inline_fragments_but_keeps_far_columns() {
        let blocks = vec![
            OcrBlock {
                id: "1".into(),
                text: "因为刚开启了".into(),
                bbox: BBox { x: 10.0, y: 20.0, width: 120.0, height: 20.0 },
                confidence: 0.95,
            },
            OcrBlock {
                id: "2".into(),
                text: "opt-level = 3".into(),
                bbox: BBox { x: 142.0, y: 20.0, width: 95.0, height: 20.0 },
                confidence: 0.95,
            },
            OcrBlock {
                id: "3".into(),
                text: "右侧独立表格列".into(),
                bbox: BBox { x: 380.0, y: 20.0, width: 110.0, height: 20.0 },
                confidence: 0.95,
            },
        ];
        let out = merge_same_line_blocks(blocks);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, "因为刚开启了 opt-level = 3");
        assert_eq!(out[1].text, "右侧独立表格列");
    }

    #[test]
    fn keeps_offset_inline_code_badges_on_same_row_in_order() {
        let blocks = vec![
            OcrBlock {
                id: "b1".into(),
                text: "ocr-worker".into(),
                bbox: BBox { x: 78.0, y: 12.0, width: 90.0, height: 20.0 },
                confidence: 0.95,
            },
            OcrBlock {
                id: "b2".into(),
                text: "已启动".into(),
                bbox: BBox { x: 10.0, y: 10.0, width: 60.0, height: 20.0 },
                confidence: 0.95,
            },
            OcrBlock {
                id: "b3".into(),
                text: "构建中".into(),
                bbox: BBox { x: 176.0, y: 10.0, width: 60.0, height: 20.0 },
                confidence: 0.95,
            },
            OcrBlock {
                id: "b4".into(),
                text: "第二行".into(),
                bbox: BBox { x: 10.0, y: 58.0, width: 60.0, height: 20.0 },
                confidence: 0.95,
            },
        ];

        let sorted = sort_blocks_reading_order(blocks.clone());
        let order: Vec<&str> = sorted.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(order, vec!["b2", "b1", "b3", "b4"]);

        let merged = merge_text_blocks(blocks);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].text, "已启动 ocr-worker 构建中");
        assert_eq!(merged[1].text, "第二行");
    }

    fn blk(id: &str, text: &str, x: f32, y: f32, w: f32, h: f32) -> OcrBlock {
        OcrBlock {
            id: id.into(),
            text: text.into(),
            bbox: BBox { x, y, width: w, height: h },
            confidence: 0.97,
        }
    }

    #[test]
    fn smart_merge_keeps_numbered_and_bullet_lists_separate() {
        let lines = vec![
            blk("a", "1. lib.rs: 同步命令 capture_start →已改为 async fn + spawn_blocking", 20.6, 21.6, 643.8, 24.1),
            blk("b", "2.  hotkeys.rs：全局快捷键回调→已改为 std::thread::spawn 异步触发", 19.9, 48.1, 619.3, 26.5),
            blk("c", "3.  tray.rs：托盘菜单回调→已改为 std::thread:: spawn 异步触发", 19.2, 75.5, 570.8, 28.9),
            blk("d", "4. lib.rs : 贴图同步命令 pin_png_base64 →已改为 async fn + spawn_blocking", 19.9, 106.2, 690.5, 26.6),
        ];
        let merged = merge_text_blocks(lines);
        assert_eq!(merged.len(), 4);
    }

    #[test]
    fn smart_merge_joins_wrapped_paragraph_but_separates_paragraphs() {
        let lines = vec![
            blk("a", "我没有用你的截图重新跑一遍OCR，换行效果请你按 Alt+C 截一次看看。", 29.8, 11.5, 569.4, 21.3),
            blk("b", "前面核对出的识别误差这次没改：多认了一个「异」字，Rust 图标被认成 @，std::少一个冒号。如果你想继续处理,", 30.7, 50.9, 917.0, 21.4),
            blk("c", "可以让我过滤行首图标这类杂字符。", 31.2, 78.9, 268.9, 23.3),
        ];
        let merged = merge_text_blocks(lines);
        assert_eq!(merged.len(), 2);
        assert!(merged[1].text.ends_with("如果你想继续处理,可以让我过滤行首图标这类杂字符。"));
    }

    #[test]
    fn smart_merge_keeps_two_full_width_paragraphs_with_medium_gap_separate() {
        let lines = vec![
            blk("a", "刚才沙盒内无法访问代理导致 Cargo 卡在拉取索引，依赖正在快速下载中。", 18.1, 18.1, 929.9, 22.7),
            blk("b", "ocr-worker Sidecar 已构建并复制到 apps/desktop/src-tauri/binaries/ ， 接下来预编译 Tauri Rust 后端。", 21.2, 55.4, 859.2, 25.2),
        ];
        let merged = merge_text_blocks(lines);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn merge_same_line_blocks_preserves_tight_list_line_breaks() {
        let blocks = vec![
            OcrBlock {
                id: "1".into(),
                text: "1. lib.rs：同步命令".into(),
                bbox: BBox { x: 10.0, y: 10.0, width: 200.0, height: 20.0 },
                confidence: 0.98,
            },
            OcrBlock {
                id: "2".into(),
                text: "2. hotkeys.rs：快捷键".into(),
                bbox: BBox { x: 10.0, y: 34.0, width: 210.0, height: 20.0 },
                confidence: 0.98,
            },
            OcrBlock {
                id: "3".into(),
                text: "3. tray.rs：托盘菜单".into(),
                bbox: BBox { x: 10.0, y: 58.0, width: 205.0, height: 20.0 },
                confidence: 0.98,
            },
        ];

        let rows = merge_same_line_blocks(blocks);
        assert_eq!(rows.len(), 3);
        let joined = rows.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n");
        assert_eq!(
            joined,
            "1. lib.rs：同步命令\n2. hotkeys.rs：快捷键\n3. tray.rs：托盘菜单"
        );
    }
}
