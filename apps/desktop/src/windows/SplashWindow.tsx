import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import logoUrl from "../assets/logo.svg";

export function SplashWindow() {
  const [exiting, setExiting] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    const unlisten = win.listen("splash://close", () => {
      setExiting(true);
    });
    const unlistenShow = win.listen("splash://show", () => {
      setExiting(false);
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          void win.center().then(() => win.show());
        });
      });
    });
    return () => {
      void unlisten.then((fn) => fn());
      void unlistenShow.then((fn) => fn());
    };
  }, []);

  const handleLogoReady = () => {
    const win = getCurrentWindow();
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        void win.center().then(() => win.show());
      });
    });
  };

  return (
    <div className="splash-shell">
      <div className={`splash-card ${exiting ? "exiting" : ""}`}>
        <div className="splash-logo-wrap">
          <img
            src={logoUrl}
            alt="OnlyTrans"
            className="splash-logo"
            draggable={false}
            onLoad={handleLogoReady}
            onError={handleLogoReady}
          />
        </div>
        <h3>OnlyTrans</h3>
        <p>框一下，外文原地变中文</p>
        <div className="splash-bar">
          <i />
        </div>
      </div>
    </div>
  );
}
