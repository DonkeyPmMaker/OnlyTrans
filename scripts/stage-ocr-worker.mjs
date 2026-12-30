#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, "..");

const args = process.argv.slice(2);
const isRelease = args.includes("--release");
const isOffline = args.includes("--offline");
const targetIdx = args.indexOf("--target");
let targetTriple = targetIdx >= 0 ? args[targetIdx + 1] : undefined;

if (!targetTriple) {
  const rustcInfo = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const match = rustcInfo.match(/^host:\s*(\S+)/m);
  if (!match) {
    throw new Error("Unable to determine Rust host target triple from `rustc -vV`");
  }
  targetTriple = match[1];
}

const isWin = targetTriple.includes("windows");
const exeSuffix = isWin ? ".exe" : "";

const cargoArgs = ["build", "--bin", "ocr-worker"];
if (isRelease) cargoArgs.push("--release");
if (isOffline) cargoArgs.push("--offline");
if (targetIdx >= 0) cargoArgs.push("--target", targetTriple);

console.log(`[stage-ocr-worker] cargo ${cargoArgs.join(" ")}`);
execFileSync("cargo", cargoArgs, {
  cwd: repoRoot,
  stdio: "inherit",
});

const profileDir = isRelease ? "release" : "debug";
const targetRoot = process.env.CARGO_TARGET_DIR
  ? path.resolve(process.env.CARGO_TARGET_DIR)
  : path.join(repoRoot, "target");
const srcBin =
  targetIdx >= 0
    ? path.join(targetRoot, targetTriple, profileDir, `ocr-worker${exeSuffix}`)
    : path.join(targetRoot, profileDir, `ocr-worker${exeSuffix}`);

if (!fs.existsSync(srcBin)) {
  throw new Error(`Expected ocr-worker binary not found at ${srcBin}`);
}

const destDir = path.join(repoRoot, "apps", "desktop", "src-tauri", "binaries");
fs.mkdirSync(destDir, { recursive: true });
const destBin = path.join(destDir, `ocr-worker-${targetTriple}${exeSuffix}`);
fs.copyFileSync(srcBin, destBin);
if (!isWin) {
  fs.chmodSync(destBin, 0o755);
}

console.log(`[stage-ocr-worker] staged -> ${destBin}`);

const srcDir = path.dirname(srcBin);
for (const entry of fs.readdirSync(srcDir)) {
  if (/^onnxruntime.*\.dll$/i.test(entry)) {
    const srcDll = path.join(srcDir, entry);
    const destDll = path.join(destDir, entry);
    fs.copyFileSync(srcDll, destDll);
    console.log(`[stage-ocr-worker] staged dll -> ${destDll}`);
  }
}
