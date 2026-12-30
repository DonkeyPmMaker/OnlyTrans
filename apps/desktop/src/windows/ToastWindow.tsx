import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ipc } from "../lib/ipc";

interface ToastPayload {
  kind: "info" | "success" | "warn" | "error";
  message: string;
  action_label: string | null;
  action_view: string | null;
}

export function ToastWindow() {
  const [toast, setToast] = useState<ToastPayload | null>(null);
  const timerRef = useRef<number | null>(null);

  const hideNow = () => {
    if (timerRef.current) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setToast(null);
    void getCurrentWindow().hide();
  };

  useEffect(() => {
    const unlisten = listen<ToastPayload>("toast://show", (ev) => {
      setToast(ev.payload);
      if (timerRef.current) {
        window.clearTimeout(timerRef.current);
      }
      const duration = ev.payload.action_label ? 5500 : 3000;
      timerRef.current = window.setTimeout(() => {
        hideNow();
      }, duration);
    });

    return () => {
      if (timerRef.current) window.clearTimeout(timerRef.current);
      void unlisten.then((fn) => fn());
    };
  }, []);

  if (!toast) return null;

  return (
    <div className="top-toast-wrap">
      <div className={`top-toast-pill kind-${toast.kind}`}>
        <i className="toast-dot" />
        <span className="toast-msg">{toast.message}</span>
        {toast.action_label && toast.action_view && (
          <button
            className="toast-action-btn"
            onClick={() => {
              const target = toast.action_view!;
              hideNow();
              void ipc.openMainView(target);
            }}
          >
            {toast.action_label}
          </button>
        )}
        <button className="toast-close-btn" onClick={hideNow} title="关闭">
          ✕
        </button>
      </div>
    </div>
  );
}
