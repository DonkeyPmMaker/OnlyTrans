import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AppSettings, captureFrameUrl, CommitResponse, ipc } from "../lib/ipc";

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

export function MainWindow() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [hasKey, setHasKey] = useState(false);
  const [status, setStatus] = useState("就绪：点击「截屏 / 原图翻译」体验 Spike 1 链路");

  const [lastCapture, setLastCapture] = useState<CommitResponse | null>(null);
  const [showOriginal, setShowOriginal] = useState(false);
  const [imgNatural, setImgNatural] = useState<{ w: number; h: number }>({ w: 1, h: 1 });

  const [inputText, setInputText] = useState("");
  const [translatedText, setTranslatedText] = useState("");
  const [translating, setTranslating] = useState(false);

  useEffect(() => {
    void ipc.getSettings().then(setSettings);
    void ipc.hasApiKey("openai_compat").then(setHasKey);

    const unlistenCapture = listen<CommitResponse>("capture://result", (ev) => {
      setLastCapture(ev.payload);
      if (ev.payload.ocr_text) {
        setInputText(ev.payload.ocr_text);
      }
      if (ev.payload.note) {
        setStatus(ev.payload.note);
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
      if (e.code === "Space" && document.activeElement?.tagName !== "TEXTAREA" && document.activeElement?.tagName !== "INPUT") {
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
      void unlistenCapture.then((f) => f());
      void unlistenChunk.then((f) => f());
      void unlistenSelection.then((f) => f());
    };
  }, []);

  const triggerCapture = async () => {
    try {
      setStatus("正在冻结屏幕...");
      await ipc.captureStart();
    } catch (e) {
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
  };

  return (
    <div className="main-layout">
      <header className="topbar">
        <div className="brand">OnlyTrans</div>
        <div className="actions">
          <button className="primary" onClick={() => void triggerCapture()}>
            截屏 / 原图翻译 / 贴图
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
              <span className="hint">按住 Space 对比原图</span>
            )}
          </div>
          {lastCapture ? (
            <div className="image-overlay-stage">
              <img
                src={captureFrameUrl(lastCapture.image_id)}
                alt="Captured"
                onLoad={(e) =>
                  setImgNatural({
                    w: e.currentTarget.naturalWidth || 1,
                    h: e.currentTarget.naturalHeight || 1,
                  })
                }
              />
              {!showOriginal &&
                lastCapture.translated_blocks.map((blk) => {
                  const [br, bg, bb, ba] = blk.bg_rgba;
                  const [fr, fg, fb, fa] = blk.fg_rgba;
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
                      }}
                      title={`原文: ${blk.src}`}
                    >
                      {blk.dst}
                    </div>
                  );
                })}
            </div>
          ) : (
            <div className="empty-box">
              点击上方「截屏 / 原图翻译 / 贴图」，框选区域后点「原图翻译」即可在此查看覆盖效果。
            </div>
          )}
        </section>

        <section className="card">
          <h3>文本 / OCR 翻译</h3>
          <textarea
            rows={5}
            value={inputText}
            onChange={(e) => setInputText(e.target.value)}
            placeholder="输入文本、划词或截图 OCR 文本将显示在此..."
          />
          <div className="row">
            <button className="primary" disabled={translating} onClick={() => void triggerTranslate()}>
              {translating ? "流式翻译中..." : "翻译"}
            </button>
          </div>
          <pre className="output-box">{translatedText || "译文将流式输出在此..."}</pre>

          {settings && (
            <div className="settings-panel">
              <h4>引擎配置（OpenAI 兼容）</h4>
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
                API Key（{hasKey ? "已存于系统钥匙串" : "未配置"}）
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
              <button onClick={() => void handleSaveSettings()}>保存配置与快捷键</button>
            </div>
          )}
        </section>
      </main>
    </div>
  );
}
