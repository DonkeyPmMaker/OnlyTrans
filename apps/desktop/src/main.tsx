import React from "react";
import ReactDOM from "react-dom/client";
import { MainWindow } from "./windows/MainWindow";
import { OverlayWindow } from "./windows/OverlayWindow";
import { PinWindow } from "./windows/PinWindow";
import { TranslatedWindow } from "./windows/TranslatedWindow";
import { ToastWindow } from "./windows/ToastWindow";
import { SelectionWindow } from "./windows/SelectionWindow";
import "./styles.css";

const params = new URLSearchParams(window.location.search);
const winType = params.get("window") ?? "main";
const imageId = params.get("imageId") ?? "";

function Root() {
  if (winType === "overlay") return <OverlayWindow />;
  if (winType === "pin") return <PinWindow imageId={imageId} />;
  if (winType === "translated") return <TranslatedWindow imageId={imageId} />;
  if (winType === "toast") return <ToastWindow />;
  if (winType === "selection") return <SelectionWindow />;
  return <MainWindow />;
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>
);
