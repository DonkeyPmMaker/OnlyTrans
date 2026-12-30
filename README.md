# OnlyTrans (Mac + Windows 跨平台截图、贴图、OCR 与翻译工具)

采用 **Tauri v2 + Rust Workspace + React 19** 构建的轻量级 macOS / Windows 跨平台效率工具，集成极速冻结截屏、矢量标注、置顶贴图、离线 OCR、划词翻译与原图覆盖翻译能力。

## 工程结构

- `crates/platform-capture`：跨平台截屏与窗口探测（`xcap`）
- `crates/platform-selection`：划词取词双通道降级与剪贴板无感快照还原
- `crates/image-ops`：纯 Rust 图像处理（裁剪、马赛克、原图翻译背景色采样与对比度计算、纯 Rust 二维码识别）
- `crates/ocr-engine`：OCR 协议、段落语义块合并（`merge_text_blocks`）与 Sidecar 客户端
- `crates/translator-core`：OpenAI 兼容协议流式翻译、原图翻译整图上下文批量翻译、驼峰/下划线拆分
- `crates/storage`：SQLite 历史库（`capture_history` / `translate_history`）与系统钥匙串 API Key 封装
- `sidecars/ocr-worker`：独立 OCR 隔离进程（macOS 原生 `Vision.framework`；Windows 默认内置 PP-OCRv4 ONNX 离线高精度推理，无模型时自动回退至增强版 `Windows.Media.Ocr`）
- `.github/workflows/ci.yml` & `release.yml`：GitHub Actions 双端矩阵（`mac-arm64` + `win-x64`），PR 自动编译测试，tag 自动产出 `.dmg`、`-unsigned` Windows 安装包与 `SHA256SUMS.txt`
- `apps/desktop`：Tauri v2 多窗口前端（主窗 + 原图翻译覆盖视图、`overlay` 预热冻结截屏窗与矢量标注画布、`pin` 置顶贴图窗）
- 系统托盘/菜单栏常驻（关闭主窗自动隐藏到托盘不退出）与自定义全局快捷键（默认 `Alt+1` 截图标注、`Alt+I` 原图覆盖翻译、`Alt+C` 静默 OCR、`Alt+D` 划词翻译）
- 截屏内矢量标注画布：矩形（`R`）、箭头（`A`）、文字（`T`）、马赛克（`M`）、5 色色卡、撤销（`Cmd/Ctrl+Z`），复制/贴图时按物理像素 1:1 合成高清 PNG

## 本地开发

```bash
# 1. 安装前端依赖
pnpm install

# 2. Windows 高精度离线 OCR 模型（仅 Windows 需要，约 15 MB，带 SHA256 校验）
# 模型不入 Git，Release 打包时通过 `tauri.windows.conf.json` 自动打进 Windows 安装包
pnpm download:ocr

# 3. 先构建独立 OCR Sidecar（供 tauri dev 自动发现）
cargo build --bin ocr-worker

# 4. 启动桌面应用开发模式
pnpm dev
```

Windows 发布打包前可执行 `pnpm download:ocr:bundle` 将模型下载至 `apps/desktop/src-tauri/resources/ocr-models/`（Git 已忽略，不影响 macOS `.dmg` 体积）。PP-OCRv4 ONNX 模型来源于 [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) / [RapidOCR](https://github.com/RapidAI/RapidOCR)（Apache-2.0 协议）。

## 测试与检查

```bash
# Rust 单元测试
cargo test --workspace

# 前端类型检查与构建
pnpm typecheck
pnpm --filter @onlytrans/desktop build
```
