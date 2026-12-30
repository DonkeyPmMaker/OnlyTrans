#!/usr/bin/env node
/**
 * Download lightweight RapidOCR / PP-OCRv4 ONNX models into OnlyTrans local data dir
 * for optional high-accuracy Windows/Linux offline OCR.
 *
 * Usage:
 *   node scripts/download-ocr-models.mjs [--dir <custom_dir>]
 */
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const MODELS = [
  {
    name: "det.onnx",
    urls: [
      "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_det_infer.onnx",
      "https://hf-mirror.com/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_det_infer.onnx",
    ],
  },
  {
    name: "rec.onnx",
    urls: [
      "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx",
      "https://hf-mirror.com/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx",
    ],
  },
  {
    name: "ppocr_keys_v1.txt",
    urls: [
      "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/release/2.7/ppocr/utils/ppocr_keys_v1.txt",
    ],
  },
];

function defaultModelDir() {
  if (process.platform === "win32") {
    const localAppData = process.env.LOCALAPPDATA || path.join(os.homedir(), "AppData", "Local");
    return path.join(localAppData, "OnlyTrans", "models", "ocr");
  }
  if (process.platform === "darwin") {
    return path.join(os.homedir(), "Library", "Application Support", "OnlyTrans", "models", "ocr");
  }
  return path.join(os.homedir(), ".local", "share", "OnlyTrans", "models", "ocr");
}

const args = process.argv.slice(2);
const dirIdx = args.indexOf("--dir");
const outDir = dirIdx >= 0 && args[dirIdx + 1] ? path.resolve(args[dirIdx + 1]) : defaultModelDir();

fs.mkdirSync(outDir, { recursive: true });
console.log(`[download-ocr-models] target directory: ${outDir}`);

for (const item of MODELS) {
  const dest = path.join(outDir, item.name);
  if (fs.existsSync(dest) && fs.statSync(dest).size > 0) {
    console.log(`[download-ocr-models] already exists, skipping: ${item.name}`);
    continue;
  }
  let downloaded = false;
  let lastErr = null;
  for (const url of item.urls) {
    try {
      console.log(`[download-ocr-models] downloading ${item.name} from ${url} ...`);
      const resp = await fetch(url);
      if (!resp.ok) {
        throw new Error(`HTTP ${resp.status}`);
      }
      const buf = Buffer.from(await resp.arrayBuffer());
      fs.writeFileSync(dest, buf);
      console.log(`[download-ocr-models] saved ${item.name} (${(buf.length / 1024 / 1024).toFixed(2)} MB)`);
      downloaded = true;
      break;
    } catch (err) {
      lastErr = err;
      console.warn(`[download-ocr-models] failed from ${url}: ${err.message}`);
    }
  }
  if (!downloaded) {
    throw new Error(`Failed to download ${item.name}: ${lastErr?.message ?? "unknown error"}`);
  }
}

console.log("[download-ocr-models] done.");
