import React, { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { captureFrameUrl } from "../lib/ipc";

export function PinWindow({ imageId }: { imageId: string }) {
  const [opacity, setOpacity] = useState(1);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        void getCurrentWindow().close();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const handleWheel = (e: React.WheelEvent) => {
    if (e.shiftKey) {
      setOpacity((prev) => Math.max(0.25, Math.min(1, prev - Math.sign(e.deltaY) * 0.08)));
    }
  };

  return (
    <div
      className="pin-root"
      style={{ opacity }}
      onWheel={handleWheel}
      onMouseDown={() => void getCurrentWindow().startDragging()}
      title="拖动移动 | Shift+滚轮调透明度 | Esc 关闭"
    >
      <img src={captureFrameUrl(imageId)} alt="Pinned capture" draggable={false} />
    </div>
  );
}
