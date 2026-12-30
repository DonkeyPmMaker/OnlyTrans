import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, PhysicalSize } from "@tauri-apps/api/window";
import { captureFrameUrl, ipc } from "../lib/ipc";

export function PinWindow({ imageId }: { imageId: string }) {
  const [activeImageId, setActiveImageId] = useState(imageId);
  const [opacity, setOpacity] = useState(1);

  useEffect(() => {
    const unlisten = listen<string>("pin://load", (ev) => {
      setOpacity(1);
      setActiveImageId(ev.payload);
    });

    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void getCurrentWindow().close();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      void unlisten.then((fn) => fn());
    };
  }, []);

  if (!activeImageId) {
    return null;
  }

  const handleWheel = async (e: React.WheelEvent) => {
    if (e.shiftKey) {
      setOpacity((prev) => Math.max(0.25, Math.min(1, prev - Math.sign(e.deltaY) * 0.08)));
      return;
    }
    const win = getCurrentWindow();
    try {
      const size = await win.innerSize();
      const ratio = size.height > 0 ? size.width / size.height : 1;
      const factor = e.deltaY < 0 ? 1.1 : 0.91;
      let newW = Math.round(Math.max(120, Math.min(1800, size.width * factor)));
      let newH = Math.round(newW / ratio);
      if (newH < 80) {
        newH = 80;
        newW = Math.round(newH * ratio);
      } else if (newH > 1200) {
        newH = 1200;
        newW = Math.round(newH * ratio);
      }
      await win.setSize(new PhysicalSize(newW, newH));
    } catch {
      // ignore resize error
    }
  };

  return (
    <div
      className="pin-root"
      style={{ opacity }}
      onWheel={(e) => void handleWheel(e)}
      onDoubleClick={() => void getCurrentWindow().close()}
      onMouseDown={(e) => {
        if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
        void getCurrentWindow().startDragging();
      }}
      title="拖动移动 · 滚轮缩放 · Shift+滚轮调透明度 · 双击或 Esc 关闭"
    >
      <img
        src={captureFrameUrl(activeImageId)}
        alt="Pinned capture"
        draggable={false}
        onLoad={(e) => {
          const img = e.currentTarget;
          const reveal = () => {
            requestAnimationFrame(() => {
              requestAnimationFrame(() => {
                void getCurrentWindow().show();
              });
            });
          };
          if (typeof img.decode === "function") {
            void img.decode().then(reveal, reveal);
          } else {
            reveal();
          }
        }}
      />

      <div className="pin-hover-dock">
        <button className="dock-btn" onClick={() => void ipc.copyCachedImage(activeImageId)}>
          复制
        </button>
        <button className="dock-btn" onClick={() => void ipc.saveCachedImage(activeImageId)}>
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
  );
}
