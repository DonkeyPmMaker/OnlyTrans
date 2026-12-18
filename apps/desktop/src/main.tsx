import React from "react";
import ReactDOM from "react-dom/client";
import { MainWindow } from "./windows/MainWindow";
import { OverlayWindow } from "./windows/OverlayWindow";
import { PinWindow } from "./windows/PinWindow";
import "./styles.css";

const params = new URLSearchParams(window.location.search);
const winType = params.get("window") ?? "main";
const imageId = params.get("imageId") ?? "";

function Root() {
  if (winType === "overlay") return <OverlayWindow />;
  if (winType === "pin") return <PinWindow imageId={imageId} />;
  return <MainWindow />;
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>
);
