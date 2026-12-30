import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AppSettings, ipc } from "../lib/ipc";
import logoUrl from "../assets/logo.svg";

const QUICK_LANGS = [
  { code: "auto", label: "中 ↔ 英" },
  { code: "zh-CN", label: "译为中文" },
  { code: "en", label: "译为英文" },
  { code: "ja", label: "译为日语" },
];

function isLocalEndpointUrl(url?: string): boolean {
  if (!url) return false;
  const lower = url.toLowerCase();
  return lower.includes("localhost") || lower.includes("127.0.0.1") || lower.includes("::1");
}

function modelShortName(settings: AppSettings | null): string {
  if (!settings) return "AI";
  const url = settings.openai_base_url.toLowerCase();
  if (url.includes("deepseek")) return "DeepSeek";
  if (url.includes("siliconflow")) return "硅基流动";
  if (url.includes("openai.com")) return "OpenAI";
  if (url.includes("bigmodel")) return "智谱 GLM";
  if (isLocalEndpointUrl(url)) return "Ollama";
  return settings.openai_model || "AI";
}

export function TrayMenuWindow() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [hasKey, setHasKey] = useState(false);

  const refresh = () => {
    void Promise.all([ipc.getSettings(), ipc.hasApiKey("openai_compat")]).then(([cfg, saved]) => {
      setSettings(cfg);
      setHasKey(saved);
    });
  };

  useEffect(() => {
    refresh();
    const win = getCurrentWindow();
    const unlisten = win.listen("tray://refresh", () => {
      refresh();
    });
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void win.hide();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      void unlisten.then((fn) => fn());
    };
  }, []);

  const hideAndRun = async (fn: () => Promise<unknown> | void) => {
    try {
      await getCurrentWindow().hide();
    } catch {
      // ignore
    }
    await fn();
  };

  const aiReady = hasKey || isLocalEndpointUrl(settings?.openai_base_url);
  const currentLang =
    QUICK_LANGS.find((l) => l.code === settings?.target_lang) ?? QUICK_LANGS[0];

  const cycleLang = async () => {
    if (!settings) return;
    const idx = QUICK_LANGS.findIndex((l) => l.code === settings.target_lang);
    const nextLang = QUICK_LANGS[(idx + 1) % QUICK_LANGS.length];
    const next = { ...settings, target_lang: nextLang.code };
    setSettings(next);
    try {
      await ipc.saveSettings(next);
    } catch {
      // ignore
    }
  };

  return (
    <div className="tray-popover-shell">
      <div className="tray-popover-card">
        <div className="tp-head">
          <div className="tp-brand">
            <img src={logoUrl} alt="OnlyTrans" className="tp-logo" draggable={false} />
            <div className="tp-brand-text">
              <strong>OnlyTrans</strong>
              <span className={aiReady ? "" : "warn"}>
                <i />
                {aiReady ? `${modelShortName(settings)} 已就绪` : "尚未配置 AI 模型"}
              </span>
            </div>
          </div>

          <button
            className="tp-lang"
            onClick={() => void cycleLang()}
            title="点击切换翻译方向"
          >
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
              <path d="M5 8l6 6" />
              <path d="M4 14l6-6 2-3" />
              <path d="M2 5h12" />
              <path d="M7 2h1" />
              <path d="M22 22l-5-10-5 10" />
              <path d="M14 18h6" />
            </svg>
            <span>{currentLang.label}</span>
          </button>
        </div>

        {!aiReady && (
          <button
            className="tp-setup-banner"
            onClick={() => void hideAndRun(() => ipc.openMainView("settings"))}
          >
            <div>
              <strong>先配置 AI 模型即可开始翻译</strong>
              <small>支持 DeepSeek / 硅基流动 / OpenAI / Ollama</small>
            </div>
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
              <path d="M9 18l6-6-6-6" />
            </svg>
          </button>
        )}

        <div className="tp-grid">
          <button
            className="tp-tile featured"
            onClick={() => void hideAndRun(() => ipc.captureStart("image_translate"))}
          >
            <div className="tp-tile-top">
              <span className="tp-tile-icon">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M4 8V6a2 2 0 0 1 2-2h2" />
                  <path d="M16 4h2a2 2 0 0 1 2 2v2" />
                  <path d="M4 16v2a2 2 0 0 0 2 2h2" />
                  <path d="M16 20h2a2 2 0 0 0 2-2v-2" />
                  <path d="M12 8l1.2 2.8L16 12l-2.8 1.2L12 16l-1.2-2.8L8 12l2.8-1.2z" />
                </svg>
              </span>
              <kbd>{settings?.hotkey_image_translate || "Alt+I"}</kbd>
            </div>
            <strong>原图翻译</strong>
          </button>

          <button
            className="tp-tile"
            onClick={() => void hideAndRun(() => ipc.triggerSelectionTranslate())}
          >
            <div className="tp-tile-top">
              <span className="tp-tile-icon">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M17 6H3" />
                  <path d="M21 12H8" />
                  <path d="M15 18H3" />
                  <path d="M19 6l2 2-2 2" />
                </svg>
              </span>
              <kbd>{settings?.hotkey_selection_translate || "Alt+D"}</kbd>
            </div>
            <strong>划词翻译</strong>
          </button>

          <button
            className="tp-tile"
            onClick={() => void hideAndRun(() => ipc.captureStart("area"))}
          >
            <div className="tp-tile-top">
              <span className="tp-tile-icon">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M6 2v14a2 2 0 0 0 2 2h14" />
                  <path d="M18 22V8a2 2 0 0 0-2-2H2" />
                </svg>
              </span>
              <kbd>{settings?.hotkey_capture || "Alt+1"}</kbd>
            </div>
            <strong>截图标注</strong>
          </button>

          <button
            className="tp-tile"
            onClick={() => void hideAndRun(() => ipc.captureStart("pin"))}
          >
            <div className="tp-tile-top">
              <span className="tp-tile-icon">
                <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  <rect x="3" y="5" width="14" height="10" rx="2" />
                  <path d="M9 19h10a2 2 0 0 0 2-2V9" />
                </svg>
              </span>
              <kbd>{settings?.hotkey_pin || "Alt+2"}</kbd>
            </div>
            <strong>屏幕贴图</strong>
          </button>
        </div>

        <div className="tp-list">
          <button
            className="tp-row"
            onClick={() => void hideAndRun(() => ipc.captureStart("ocr"))}
          >
            <span className="tp-row-left">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <path d="M4 7V5a1 1 0 0 1 1-1h2" />
                <path d="M17 4h2a1 1 0 0 1 1 1v2" />
                <path d="M4 17v2a1 1 0 0 0 1 1h2" />
                <path d="M17 20h2a1 1 0 0 0 1-1v-2" />
                <path d="M8 10h8" />
                <path d="M8 14h5" />
              </svg>
              <span>静默提取文字 OCR</span>
            </span>
            <kbd>{settings?.hotkey_silent_ocr || "Alt+C"}</kbd>
          </button>

          <button
            className="tp-row"
            onClick={() => void hideAndRun(() => ipc.openMainView("text"))}
          >
            <span className="tp-row-left">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <rect x="3" y="4" width="18" height="16" rx="2" />
                <path d="M7 9h10" />
                <path d="M7 13h6" />
              </svg>
              <span>打开文字翻译面板</span>
            </span>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" style={{ opacity: 0.5 }}>
              <path d="M9 18l6-6-6-6" />
            </svg>
          </button>

          <button
            className="tp-row"
            onClick={() => void hideAndRun(() => ipc.openMainView("updates"))}
          >
            <span className="tp-row-left">
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                <polyline points="7 10 12 15 17 10" />
                <line x1="12" y1="15" x2="12" y2="3" />
              </svg>
              <span>检查更新</span>
            </span>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" style={{ opacity: 0.5 }}>
              <path d="M9 18l6-6-6-6" />
            </svg>
          </button>
        </div>

        <div className="tp-foot">
          <button
            className="tp-foot-btn"
            onClick={() => void hideAndRun(() => ipc.openMainView("settings"))}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
            </svg>
            <span>设置</span>
          </button>

          <button
            className="tp-foot-btn"
            onClick={() => void hideAndRun(() => ipc.openMainView("onboarding"))}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <path d="M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z" />
              <path d="M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z" />
            </svg>
            <span>教程</span>
          </button>

          <button
            className="tp-foot-btn danger"
            onClick={() => void ipc.quitApp()}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
              <path d="M18.36 6.64a9 9 0 1 1-12.73 0" />
              <line x1="12" y1="2" x2="12" y2="12" />
            </svg>
            <span>退出</span>
          </button>
        </div>
      </div>
    </div>
  );
}
