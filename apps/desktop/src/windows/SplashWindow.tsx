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
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);

  return (
    <div className="splash-shell">
      <div className={`splash-card ${exiting ? "exiting" : ""}`}>
        <div className="splash-logo-wrap">
          <img src={logoUrl} alt="OnlyTrans" className="splash-logo" draggable={false} />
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
