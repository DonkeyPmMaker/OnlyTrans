import React, { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { captureFrameUrl, ipc, TranslatedImageState } from "../lib/ipc";
import {
  compositeTranslatedImagePng,
  computeAutoFitFontSize,
} from "../lib/overlayRenderer";

export function TranslatedWindow({ imageId }: { imageId: string }) {
  const [activeImageId, setActiveImageId] = useState(imageId);
  const [data, setData] = useState<TranslatedImageState | null>(null);
  const [showOriginal, setShowOriginal] = useState(false);
  const [viewMode, setViewMode] = useState<"overlay" | "text">("overlay");
  const [opacity, setOpacity] = useState(1);
  const [toast, setToast] = useState<string | null>(null);
  const [imgNatural, setImgNatural] = useState<{ w: number; h: number }>({ w: 1, h: 1 });
  const [stageSize, setStageSize] = useState<{ w: number; h: number }>({ w: 1, h: 1 });

  const stageRef = useRef<HTMLDivElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const activeIdRef = useRef(activeImageId);
  activeIdRef.current = activeImageId;

  const flashToast = (msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 1800);
  };

  useEffect(() => {
    const unlistenInit = listen<string>("translated://init", (ev) => {
      const nextId = ev.payload;
      activeIdRef.current = nextId;
      setActiveImageId(nextId);
      setData(null);
      setShowOriginal(false);
      setViewMode("overlay");
      setOpacity(1);
      setToast(null);
      void ipc.getTranslatedResult(nextId).then((res) => {
        if (res && activeIdRef.current === nextId) setData(res);
      });
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          const win = getCurrentWindow();
          void win.show().then(() => win.setFocus());
        });
      });
    });

    const unlistenReady = listen<TranslatedImageState>("translated://ready", (ev) => {
      if (ev.payload.image_id === activeIdRef.current) {
        setData(ev.payload);
      }
    });

    if (imageId) {
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          const win = getCurrentWindow();
          void win.show().then(() => win.setFocus());
        });
      });
      void ipc.getTranslatedResult(imageId).then((res) => {
        if (res) setData(res);
      });
    }

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void getCurrentWindow().close();
      } else if (e.code === "Space") {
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
      void unlistenInit.then((fn) => fn());
      void unlistenReady.then((fn) => fn());
    };
  }, [imageId]);

  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        setStageSize({ w: r.width, h: r.height });
      }
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const handleWheel = (e: React.WheelEvent) => {
    if (e.shiftKey) {
      setOpacity((prev) => Math.max(0.3, Math.min(1, prev - Math.sign(e.deltaY) * 0.08)));
    }
  };

  const buildPng = (): string | null => {
    const img = imgRef.current;
    if (!img || !data) return null;
    const png = compositeTranslatedImagePng(img, data.translated_blocks);
    return png || null;
  };

  const handleCopyImage = async () => {
    const png = buildPng();
    if (!png) return;
    try {
      await ipc.copyPngBase64(png);
      flashToast("已复制译图");
    } catch {
      flashToast("复制失败");
    }
  };

  const handleCopyText = async () => {
    if (!data) return;
    const text = data.translated_blocks.map((b) => b.dst).join("\n") || data.ocr_text;
    if (!text.trim()) return;
    try {
      await navigator.clipboard.writeText(text);
      flashToast("已复制译文");
    } catch {
      flashToast("复制失败");
    }
  };

  const handleSave = async () => {
    const png = buildPng();
    if (!png) return;
    try {
      await ipc.savePngBase64(png);
      flashToast("已保存到 图片/OnlyTrans");
    } catch {
      flashToast("保存失败");
    }
  };

  if (!activeImageId) {
    return null;
  }

  const isLoading = !data || data.status === "loading";
  const allTranslatedText = data?.translated_blocks.map((b) => b.dst).join("\n") ?? "";

  return (
    <div
      className="trans-widget-root"
      style={{ opacity }}
      onWheel={handleWheel}
      onMouseDown={(e) => {
        if (
          (e.target as HTMLElement).closest("button") ||
          (e.target as HTMLElement).closest(".seamless-text-line") ||
          (e.target as HTMLElement).closest(".trans-text-card")
        ) {
          return;
        }
        void getCurrentWindow().startDragging();
      }}
    >
      {/* Pure transparent content area: only the translated text lines float over your live desktop! */}
      <div className="trans-widget-canvas">
        <div className="trans-frameless-stage" ref={stageRef}>
          <img
            ref={imgRef}
            src={captureFrameUrl(activeImageId)}
            crossOrigin="anonymous"
            alt="Translated capture"
            draggable={false}
            style={{ opacity: showOriginal ? 1 : 0 }}
            onLoad={(e) => {
              const img = e.currentTarget;
              setImgNatural({
                w: img.naturalWidth || 1,
                h: img.naturalHeight || 1,
              });
              const r = img.getBoundingClientRect();
              if (r.width > 0 && r.height > 0) {
                setStageSize({ w: r.width, h: r.height });
              }
            }}
          />

          {!isLoading &&
            viewMode === "overlay" &&
            !showOriginal &&
            data?.translated_blocks.map((blk) => {
              const [br, bg, bb, ba] = blk.bg_rgba;
              const [fr, fg, fb, fa] = blk.fg_rgba;
              const boxW = (blk.bbox.width / imgNatural.w) * stageSize.w;
              const boxH = (blk.bbox.height / imgNatural.h) * stageSize.h;
              const leftPx = (blk.bbox.x / imgNatural.w) * stageSize.w;
              const userFontSize = Math.max(12, Math.min(26, data.font_size || 15));
              const fitted = computeAutoFitFontSize(blk.dst, boxW, boxH, userFontSize, 36);
              const fontSize = Math.max(userFontSize, fitted);
              const maxAvailW = Math.max(boxW + 100, window.innerWidth - leftPx - 12);
              const bgSolid = `rgba(${br},${bg},${bb},${Math.min(1, ba / 255 + 0.08)})`;
              const feather = `0 0 8px 3px rgba(${br},${bg},${bb},0.94)`;

              return (
                <div
                  key={blk.id}
                  className="seamless-text-line"
                  style={{
                    left: `${(blk.bbox.x / imgNatural.w) * 100}%`,
                    top: `${(blk.bbox.y / imgNatural.h) * 100}%`,
                    minWidth: `${(blk.bbox.width / imgNatural.w) * 100}%`,
                    minHeight: `${(blk.bbox.height / imgNatural.h) * 100}%`,
                    maxWidth: `${maxAvailW}px`,
                    backgroundColor: bgSolid,
                    boxShadow: feather,
                    color: `rgba(${fr},${fg},${fb},${fa / 255})`,
                    fontSize: `${fontSize}px`,
                  }}
                  title={`原文: ${blk.src}\n点击复制译文`}
                  onClick={(e) => {
                    e.stopPropagation();
                    void navigator.clipboard?.writeText(blk.dst);
                    flashToast("已复制该句译文");
                  }}
                >
                  {blk.dst}
                </div>
              );
            })}
        </div>

        {/* Loading, toast, note, and text card live in the full canvas so narrow crops never clip them */}
        {isLoading && (
          <div className="trans-loading-pill">
            <span className="mini-spinner" />
            <span>正在翻译...</span>
          </div>
        )}

        {toast && <div className="trans-toast-pill">{toast}</div>}

        {!isLoading && data?.note && (
          <div className="trans-note-pill">{data.note}</div>
        )}

        {!isLoading && viewMode === "text" && (
          <div className="trans-text-card">
            <div className="trans-text-content">
              {allTranslatedText || data?.ocr_text || "未识别到文本"}
            </div>
          </div>
        )}
      </div>

      {/* Tiny floating frosted-glass capsule hovering on transparent space below the text */}
      <div className="trans-pill-row">
        <div
          className="trans-pill-dock"
          data-tauri-drag-region
          onMouseDown={(e) => {
            if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
            void getCurrentWindow().startDragging();
          }}
          title="拖动移动 · Shift+滚轮调透明度 · Esc 关闭"
        >
          <button
            className={viewMode === "text" ? "dock-btn active" : "dock-btn"}
            onClick={() => setViewMode((m) => (m === "overlay" ? "text" : "overlay"))}
            title="切换原位浮字 / 纯文本卡片"
          >
            {viewMode === "overlay" ? "文本" : "浮字"}
          </button>
          <button
            className={showOriginal ? "dock-btn active" : "dock-btn"}
            onMouseDown={() => setShowOriginal(true)}
            onMouseUp={() => setShowOriginal(false)}
            onMouseLeave={() => setShowOriginal(false)}
            title="按住看原图（或按住 Space 键）"
          >
            原图
          </button>
          <span className="dock-sep" />
          <button className="dock-btn" disabled={isLoading} onClick={() => void handleCopyImage()}>
            复制图
          </button>
          <button className="dock-btn" disabled={isLoading} onClick={() => void handleCopyText()}>
            复制字
          </button>
          <button className="dock-btn" disabled={isLoading} onClick={() => void handleSave()}>
            保存
          </button>
          <span className="dock-sep" />
          <button
            className="dock-btn dock-close"
            onClick={() => void getCurrentWindow().close()}
            title="关闭 (Esc)"
          >
            ✕
          </button>
        </div>
      </div>
    </div>
  );
}
