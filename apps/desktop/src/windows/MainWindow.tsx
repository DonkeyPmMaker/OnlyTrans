import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AppSettings, captureFrameUrl, CommitResponse, ipc } from "../lib/ipc";
import {
  compositeTranslatedImagePng,
  computeAutoFitFontSize,
} from "../lib/overlayRenderer";

interface TranslateChunkEvent {
  task_id: string;
  chunk: string;
  done: boolean;
  error: string | null;
}

interface SelectionEventPayload {
  text: string;
  auto_translate: boolean;
}

interface CaptureProcessingPayload {
  action: string;
  message: string;
}

const TARGET_LANGS = [
  { code: "zh-CN", label: "简体中文" },
  { code: "en", label: "English" },
  { code: "ja", label: "日本語" },
  { code: "ko", label: "한국어" },
  { code: "zh-TW", label: "繁體中文" },
  { code: "fr", label: "Français" },
  { code: "de", label: "Deutsch" },
];

const PROVIDER_PRESETS = [
  {
    name: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
  },
  {
    name: "硅基流动",
    baseUrl: "https://api.siliconflow.cn/v1",
    model: "Qwen/Qwen2.5-7B-Instruct",
  },
  {
    name: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
  },
  {
    name: "智谱 GLM",
    baseUrl: "https://open.bigmodel.cn/api/paas/v4",
    model: "glm-4-flash",
  },
  {
    name: "本地 Ollama",
    baseUrl: "http://localhost:11434/v1",
    model: "qwen2.5:7b",
  },
];

export function MainWindow() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [hasKey, setHasKey] = useState(false);
  const [testingConn, setTestingConn] = useState(false);
  const [status, setStatus] = useState("就绪：按 Alt+I 直接原图覆盖翻译，或按 Alt+1 截图标注");

  const [lastCapture, setLastCapture] = useState<CommitResponse | null>(null);
  const [processingMsg, setProcessingMsg] = useState<string | null>(null);
  const [showOriginal, setShowOriginal] = useState(false);
  const [imgNatural, setImgNatural] = useState<{ w: number; h: number }>({ w: 1, h: 1 });
  const [stageSize, setStageSize] = useState<{ w: number; h: number }>({ w: 1, h: 1 });

  const [inputText, setInputText] = useState("");
  const [translatedText, setTranslatedText] = useState("");
  const [translating, setTranslating] = useState(false);

  const stageRef = useRef<HTMLDivElement | null>(null);
  const translatedImgRef = useRef<HTMLImageElement | null>(null);

  useEffect(() => {
    void ipc.getSettings().then(setSettings);
    void ipc.hasApiKey("openai_compat").then(setHasKey);

    const unlistenProcessing = listen<CaptureProcessingPayload>("capture://processing", (ev) => {
      setProcessingMsg(ev.payload.message);
      setStatus(ev.payload.message);
    });

    const unlistenError = listen<string>("capture://error", (ev) => {
      setProcessingMsg(null);
      setStatus(`OCR / 翻译处理失败：${ev.payload}`);
    });

    const unlistenCapture = listen<CommitResponse>("capture://result", (ev) => {
      setProcessingMsg(null);
      setLastCapture(ev.payload);
      if (ev.payload.ocr_text) {
        setInputText(ev.payload.ocr_text);
      }
      if (ev.payload.note) {
        setStatus(ev.payload.note);
      } else if (ev.payload.action === "image_translate") {
        setStatus(`原图翻译完成（共 ${ev.payload.translated_blocks.length} 个文本块）· 按住 Space 对比原图`);
      }
    });

    const unlistenChunk = listen<TranslateChunkEvent>("translate://chunk", (ev) => {
      if (ev.payload.error) {
        setStatus(`翻译错误：${ev.payload.error}`);
        setTranslating(false);
        return;
      }
      if (ev.payload.chunk) {
        setTranslatedText((prev) => prev + ev.payload.chunk);
      }
      if (ev.payload.done) {
        setTranslating(false);
      }
    });

    const unlistenSelection = listen<SelectionEventPayload>("selection://captured", (ev) => {
      setInputText(ev.payload.text);
      setStatus("全局热键已获取划词内容");
      if (ev.payload.auto_translate && ev.payload.text.trim()) {
        setTranslatedText("");
        setTranslating(true);
        void ipc
          .getSettings()
          .then((cfg) => ipc.translateText(ev.payload.text, "auto", cfg.target_lang))
          .catch((e) => {
            setTranslating(false);
            setStatus(String(e));
          });
      }
    });

    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.code === "Space" &&
        document.activeElement?.tagName !== "TEXTAREA" &&
        document.activeElement?.tagName !== "INPUT" &&
        document.activeElement?.tagName !== "SELECT"
      ) {
        e.preventDefault();
        setShowOriginal(true);
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Space") {
        setShowOriginal(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      void unlistenProcessing.then((f) => f());
      void unlistenError.then((f) => f());
      void unlistenCapture.then((f) => f());
      void unlistenChunk.then((f) => f());
      void unlistenSelection.then((f) => f());
    };
  }, []);

  // Track rendered stage size so auto-fit font sizes stay accurate when window resizes
  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const update = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        setStageSize({ w: rect.width, h: rect.height });
      }
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [lastCapture]);

  const triggerCapture = async (mode: "area" | "image_translate" | "ocr" = "image_translate") => {
    try {
      setStatus("正在冻结屏幕...");
      await ipc.captureStart(mode);
    } catch (e) {
      setProcessingMsg(null);
      setStatus(`截屏失败：${String(e)}`);
    }
  };

  const triggerTranslate = async () => {
    if (!inputText.trim() || !settings) return;
    setTranslatedText("");
    setTranslating(true);
    try {
      await ipc.translateText(inputText, "auto", settings.target_lang);
    } catch (e) {
      setTranslating(false);
      setStatus(String(e));
    }
  };

  const handleSaveSettings = async () => {
    if (!settings) return;
    try {
      const warnings = await ipc.saveSettings(settings);
      if (apiKeyInput.trim()) {
        await ipc.setApiKey("openai_compat", apiKeyInput.trim());
        setApiKeyInput("");
        setHasKey(true);
      }
      if (warnings.length > 0) {
        setStatus(`配置已保存，但部分快捷键有冲突：${warnings.join("；")}`);
      } else {
        setStatus("配置与全局快捷键已保存生效（API Key 已存入系统钥匙串）");
      }
    } catch (e) {
      setStatus(`保存配置失败：${String(e)}`);
    }
  };

  const handleTestConnection = async () => {
    if (!settings) return;
    setTestingConn(true);
    setStatus("正在测试翻译接口连接...");
    try {
      const msg = await ipc.testTranslationConnection(
        settings.openai_base_url,
        settings.openai_model,
        settings.target_lang,
        apiKeyInput
      );
      setStatus(msg);
    } catch (e) {
      setStatus(`连接测试失败：${String(e)}`);
    } finally {
      setTestingConn(false);
    }
  };

  const buildTranslatedPng = (): string | null => {
    const img = translatedImgRef.current;
    if (!img || !lastCapture) return null;
    const dataUrl = compositeTranslatedImagePng(img, lastCapture.translated_blocks);
    return dataUrl || null;
  };

  const handleCopyTranslatedImage = async () => {
    const png = buildTranslatedPng();
    if (!png) return;
    try {
      await ipc.copyPngBase64(png);
      setStatus("已复制覆盖译文后的高清图片到剪贴板");
    } catch (e) {
      setStatus(`复制译图失败：${String(e)}`);
    }
  };

  const handlePinTranslatedImage = async () => {
    const png = buildTranslatedPng();
    if (!png) return;
    try {
      await ipc.pinPngBase64(png);
      setStatus("已将译图置顶贴到屏幕（Esc 关闭 / Shift+滚轮调透明度）");
    } catch (e) {
      setStatus(`贴图失败：${String(e)}`);
    }
  };

  const handleSaveTranslatedImage = async () => {
    const png = buildTranslatedPng();
    if (!png) return;
    try {
      const savedPath = await ipc.savePngBase64(png);
      setStatus(`译图已保存：${savedPath}`);
    } catch (e) {
      setStatus(`保存译图失败：${String(e)}`);
    }
  };

  return (
    <div className="main-layout">
      <header className="topbar">
        <div className="brand">OnlyTrans</div>
        <div className="actions">
          <button className="primary" onClick={() => void triggerCapture("image_translate")}>
            原图覆盖翻译 ({settings?.hotkey_image_translate ?? "Alt+I"})
          </button>
          <button onClick={() => void triggerCapture("area")}>
            截图标注 ({settings?.hotkey_capture ?? "Alt+1"})
          </button>
          <button
            onClick={async () => {
              try {
                const txt = await ipc.selectionRead();
                setInputText(txt);
                setStatus(txt ? "已获取划词文本" : "未检测到选中文本");
              } catch (e) {
                setStatus(String(e));
              }
            }}
          >
            读取划词
          </button>
        </div>
      </header>

      <div className="status-bar">{status}</div>

      <main className="grid">
        <section className="card">
          <div className="card-header">
            <h3>原图覆盖翻译视图</h3>
            {lastCapture && (
              <div className="stage-actions">
                <button
                  className={showOriginal ? "active-btn" : ""}
                  onMouseDown={() => setShowOriginal(true)}
                  onMouseUp={() => setShowOriginal(false)}
                  onMouseLeave={() => setShowOriginal(false)}
                  title="按住鼠标或按住 Space 键对比原图"
                >
                  按住看原图
                </button>
                <button onClick={() => void handleCopyTranslatedImage()}>复制译图</button>
                <button onClick={() => void handlePinTranslatedImage()}>贴到屏幕</button>
                <button onClick={() => void handleSaveTranslatedImage()}>保存译图</button>
              </div>
            )}
          </div>

          <div className="stage-wrapper">
            {processingMsg && (
              <div className="processing-overlay">
                <div className="spinner" />
                <span>{processingMsg}</span>
              </div>
            )}

            {lastCapture ? (
              <div className="image-overlay-stage" ref={stageRef}>
                <img
                  ref={translatedImgRef}
                  src={captureFrameUrl(lastCapture.image_id)}
                  crossOrigin="anonymous"
                  alt="Captured"
                  onLoad={(e) => {
                    const img = e.currentTarget;
                    setImgNatural({
                      w: img.naturalWidth || 1,
                      h: img.naturalHeight || 1,
                    });
                    const rect = img.getBoundingClientRect();
                    if (rect.width > 0 && rect.height > 0) {
                      setStageSize({ w: rect.width, h: rect.height });
                    }
                  }}
                />
                {!showOriginal &&
                  lastCapture.translated_blocks.map((blk) => {
                    const [br, bg, bb, ba] = blk.bg_rgba;
                    const [fr, fg, fb, fa] = blk.fg_rgba;
                    const boxW = (blk.bbox.width / imgNatural.w) * stageSize.w;
                    const boxH = (blk.bbox.height / imgNatural.h) * stageSize.h;
                    const fontSize = computeAutoFitFontSize(blk.dst, boxW, boxH, 10, 36);
                    return (
                      <div
                        key={blk.id}
                        className="overlay-text-block"
                        style={{
                          left: `${(blk.bbox.x / imgNatural.w) * 100}%`,
                          top: `${(blk.bbox.y / imgNatural.h) * 100}%`,
                          width: `${(blk.bbox.width / imgNatural.w) * 100}%`,
                          height: `${(blk.bbox.height / imgNatural.h) * 100}%`,
                          backgroundColor: `rgba(${br},${bg},${bb},${ba / 255})`,
                          color: `rgba(${fr},${fg},${fb},${fa / 255})`,
                          borderRadius: blk.is_complex_bg ? "4px" : "2px",
                          fontSize: `${fontSize}px`,
                        }}
                        title={`原文: ${blk.src}\n点击复制译文`}
                        onClick={() => {
                          void navigator.clipboard?.writeText(blk.dst);
                          setStatus(`已复制该块译文：${blk.dst.slice(0, 36)}`);
                        }}
                      >
                        {blk.dst}
                      </div>
                    );
                  })}
              </div>
            ) : (
              <div className="empty-box">
                按 <strong>{settings?.hotkey_image_translate ?? "Alt+I"}</strong> 或点击上方「原图覆盖翻译」，框选屏幕上的外文区域即可在原图上直接覆盖中文译文。
              </div>
            )}
          </div>
        </section>

        <section className="card">
          <div className="card-header">
            <h3>文本 / OCR 翻译</h3>
            {settings && (
              <select
                className="lang-select"
                value={settings.target_lang}
                onChange={(e) =>
                  setSettings({ ...settings, target_lang: e.target.value })
                }
                title="目标翻译语言"
              >
                {TARGET_LANGS.map((l) => (
                  <option key={l.code} value={l.code}>
                    目标：{l.label}
                  </option>
                ))}
              </select>
            )}
          </div>

          <textarea
            rows={4}
            value={inputText}
            onChange={(e) => setInputText(e.target.value)}
            placeholder="输入文本、划词或截图 OCR 文本将显示在此..."
          />
          <div className="row">
            <button className="primary" disabled={translating} onClick={() => void triggerTranslate()}>
              {translating ? "流式翻译中..." : "翻译"}
            </button>
            <button
              disabled={!translatedText}
              onClick={() => {
                void navigator.clipboard?.writeText(translatedText);
                setStatus("已复制译文到剪贴板");
              }}
            >
              复制译文
            </button>
          </div>
          <pre className="output-box">{translatedText || "译文将流式输出在此..."}</pre>

          {settings && (
            <div className="settings-panel">
              <h4>翻译引擎（OpenAI 兼容 · 点击一键填充预设）</h4>
              <div className="preset-row">
                {PROVIDER_PRESETS.map((p) => (
                  <button
                    key={p.name}
                    type="button"
                    className={`preset-pill ${settings.openai_base_url === p.baseUrl ? "active-btn" : ""}`}
                    onClick={() =>
                      setSettings({
                        ...settings,
                        openai_base_url: p.baseUrl,
                        openai_model: p.model,
                      })
                    }
                  >
                    {p.name}
                  </button>
                ))}
              </div>

              <label>
                Base URL
                <input
                  value={settings.openai_base_url}
                  onChange={(e) =>
                    setSettings({ ...settings, openai_base_url: e.target.value })
                  }
                />
              </label>
              <label>
                Model
                <input
                  value={settings.openai_model}
                  onChange={(e) =>
                    setSettings({ ...settings, openai_model: e.target.value })
                  }
                />
              </label>
              <label>
                API Key（{hasKey ? "已存于系统钥匙串" : "未配置 · 本地 Ollama 可留空"}）
                <input
                  type="password"
                  value={apiKeyInput}
                  onChange={(e) => setApiKeyInput(e.target.value)}
                  placeholder="sk-..."
                />
              </label>

              <h4>全局快捷键（保存后即时生效）</h4>
              <div className="hotkey-grid">
                <label>
                  区域截图/标注
                  <input
                    value={settings.hotkey_capture}
                    onChange={(e) =>
                      setSettings({ ...settings, hotkey_capture: e.target.value })
                    }
                  />
                </label>
                <label>
                  原图覆盖翻译
                  <input
                    value={settings.hotkey_image_translate}
                    onChange={(e) =>
                      setSettings({ ...settings, hotkey_image_translate: e.target.value })
                    }
                  />
                </label>
                <label>
                  静默截图 OCR
                  <input
                    value={settings.hotkey_silent_ocr}
                    onChange={(e) =>
                      setSettings({ ...settings, hotkey_silent_ocr: e.target.value })
                    }
                  />
                </label>
                <label>
                  划词翻译
                  <input
                    value={settings.hotkey_selection_translate}
                    onChange={(e) =>
                      setSettings({ ...settings, hotkey_selection_translate: e.target.value })
                    }
                  />
                </label>
              </div>
              <div className="row">
                <button className="primary" onClick={() => void handleSaveSettings()}>
                  保存配置与快捷键
                </button>
                <button disabled={testingConn} onClick={() => void handleTestConnection()}>
                  {testingConn ? "测试中..." : "测试连接"}
                </button>
              </div>
            </div>
          )}
        </section>
      </main>
    </div>
  );
}
