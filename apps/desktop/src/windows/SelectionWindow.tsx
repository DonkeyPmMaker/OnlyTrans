import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ipc } from "../lib/ipc";

interface SelectionOpenEvent {
  text: string;
  target_lang: string;
}

interface TranslateChunkEvent {
  task_id: string;
  chunk: string;
  done: boolean;
  error: string | null;
}

const TARGET_LANGS = [
  { code: "auto", label: "智能互译（中 ↔ 英）" },
  { code: "zh-CN", label: "简体中文" },
  { code: "en", label: "English" },
  { code: "ja", label: "日本語" },
  { code: "ko", label: "한국어" },
  { code: "zh-TW", label: "繁體中文" },
  { code: "fr", label: "Français" },
  { code: "de", label: "Deutsch" },
];

export function SelectionWindow() {
  const [sourceText, setSourceText] = useState("");
  const [targetLang, setTargetLang] = useState("auto");
  const [translated, setTranslated] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pinned, setPinned] = useState(false);
  const [copied, setCopied] = useState(false);

  const activeTaskIdRef = useRef<string | null>(null);
  const pinnedRef = useRef(false);
  pinnedRef.current = pinned;

  const runTranslate = async (text: string, lang: string) => {
    if (!text.trim()) return;
    setTranslated("");
    setError(null);
    setLoading(true);
    setCopied(false);
    try {
      const taskId = await ipc.translateText(text, "auto", lang);
      activeTaskIdRef.current = taskId;
    } catch (e) {
      setLoading(false);
      setError(String(e));
    }
  };

  useEffect(() => {
    const unlistenOpen = listen<SelectionOpenEvent>("selection://open", (ev) => {
      const lang = ev.payload.target_lang || "auto";
      setSourceText(ev.payload.text);
      setTargetLang(lang);
      void runTranslate(ev.payload.text, lang);
    });

    const unlistenChunk = listen<TranslateChunkEvent>("translate://chunk", (ev) => {
      if (!activeTaskIdRef.current || ev.payload.task_id !== activeTaskIdRef.current) {
        return;
      }
      if (ev.payload.error) {
        setError(ev.payload.error);
        setLoading(false);
        return;
      }
      if (ev.payload.chunk) {
        setTranslated((prev) => prev + ev.payload.chunk);
      }
      if (ev.payload.done) {
        setLoading(false);
      }
    });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void getCurrentWindow().hide();
      }
    };

    const onBlur = () => {
      if (!pinnedRef.current) {
        void getCurrentWindow().hide();
      }
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("blur", onBlur);

    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("blur", onBlur);
      void unlistenOpen.then((fn) => fn());
      void unlistenChunk.then((fn) => fn());
    };
  }, []);

  const handleCopy = async () => {
    if (!translated.trim()) return;
    try {
      await navigator.clipboard.writeText(translated);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  return (
    <div className="selection-card">
      <div
        className="selection-bar"
        onMouseDown={(e) => {
          if ((e.target as HTMLElement).closest("button, select")) return;
          void getCurrentWindow().startDragging();
        }}
      >
        <div className="selection-bar-left">
          <span className="selection-dot" />
          <select
            className="selection-lang-select"
            value={targetLang}
            onChange={(e) => {
              const lang = e.target.value;
              setTargetLang(lang);
              void runTranslate(sourceText, lang);
            }}
          >
            {TARGET_LANGS.map((l) => (
              <option key={l.code} value={l.code}>
                → {l.label}
              </option>
            ))}
          </select>
        </div>

        <div className="selection-bar-right">
          <button
            className={pinned ? "sel-icon-btn active" : "sel-icon-btn"}
            onClick={() => setPinned((p) => !p)}
            title={pinned ? "已固定（点击取消失焦隐藏）" : "固定窗口（不随点击外部隐藏）"}
          >
            {pinned ? "已固定" : "固定"}
          </button>
          <button
            className="sel-icon-btn close"
            onClick={() => void getCurrentWindow().hide()}
            title="关闭 (Esc)"
          >
            ✕
          </button>
        </div>
      </div>

      <div className="selection-source" title={sourceText}>
        {sourceText}
      </div>

      <div className="selection-body">
        {error ? (
          <div className="selection-error">{error}</div>
        ) : translated ? (
          <div className="selection-result">{translated}</div>
        ) : loading ? (
          <div className="selection-loading">
            <span className="mini-spinner" />
            <span>正在翻译...</span>
          </div>
        ) : null}
      </div>

      <div className="selection-footer">
        <span className="selection-hint">
          {pinned ? "已固定 · Esc 隐藏" : "点外部或 Esc 自动隐藏"}
        </span>
        <div className="row">
          <button
            className="dock-btn"
            disabled={loading || !sourceText}
            onClick={() => void runTranslate(sourceText, targetLang)}
          >
            重试
          </button>
          <button
            className="dock-btn active"
            disabled={!translated}
            onClick={() => void handleCopy()}
          >
            {copied ? "已复制" : "复制译文"}
          </button>
        </div>
      </div>
    </div>
  );
}
