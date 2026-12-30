#!/usr/bin/env node
/**
 * Download lightweight RapidOCR / PP-OCRv4 ONNX models into OnlyTrans local data dir
 * for optional high-accuracy Windows/Linux offline OCR.
 *
 * Usage:
 *   node scripts/download-ocr-models.mjs [--dir <custom_dir>]
 */
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const MODELS = [
  {
    name: "det.onnx",
    sha256: "d2a7720d45a54257208b1e13e36a8479894cb74155a5efe29462512d42f49da9",
    urls: [
      "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_det_infer.onnx",
      "https://hf-mirror.com/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_det_infer.onnx",
    ],
  },
  {
    name: "rec.onnx",
    sha256: "48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b",
    urls: [
      "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx",
      "https://hf-mirror.com/SWHL/RapidOCR/resolve/main/PP-OCRv4/ch_PP-OCRv4_rec_infer.onnx",
    ],
  },
  {
    name: "ppocr_keys_v1.txt",
    sha256: "28b2362ad4ab2dc38769aa72feb535e3a9ddb3fd2a7585a05920e6393b1dc7f7",
    urls: [
      "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/release/2.7/ppocr/utils/ppocr_keys_v1.txt",
    ],
  },
];

function sha256Hex(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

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
    const existingHash = sha256Hex(fs.readFileSync(dest));
    if (existingHash === item.sha256) {
      console.log(`[download-ocr-models] already exists (sha256 ok), skipping: ${item.name}`);
      continue;
    }
    console.warn(`[download-ocr-models] sha256 mismatch for existing ${item.name} (${existingHash}), re-downloading...`);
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
      const actualHash = sha256Hex(buf);
      if (actualHash !== item.sha256) {
        throw new Error(`SHA256 mismatch: expected ${item.sha256}, got ${actualHash}`);
      }
      fs.writeFileSync(dest, buf);
      console.log(`[download-ocr-models] saved ${item.name} (${(buf.length / 1024 / 1024).toFixed(2)} MB, sha256 ok)`);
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
