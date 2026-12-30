import React, { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { captureFrameUrl, CaptureSessionPayload, ipc, WindowInfo } from "../lib/ipc";
import {
  AnnotationShape,
  AnnotationTool,
  compositeAnnotatedPng,
  LogicalRect,
  renderAnnotations,
} from "../canvas/annotations";

const COLORS = ["#ef4444", "#f59e0b", "#22c55e", "#3b82f6", "#ffffff"];

type ResizeHandle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";

type SelectionInteraction =
  | { kind: "create"; startX: number; startY: number; snapCandidate: LogicalRect | null; moved: boolean }
  | { kind: "move"; startX: number; startY: number; orig: LogicalRect }
  | { kind: "resize"; handle: ResizeHandle; startX: number; startY: number; orig: LogicalRect };

const HANDLES: ResizeHandle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

interface TextDraft {
  x: number;
  y: number;
  value: string;
}

interface CaptureWindowsEvent {
  frame_id: string;
  windows: WindowInfo[];
}

export function OverlayWindow() {
  const [session, setSession] = useState<CaptureSessionPayload | null>(null);
  const [imageReady, setImageReady] = useState(false);
  const [windows, setWindows] = useState<WindowInfo[]>([]);
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null);
  const [hexColor, setHexColor] = useState<string>("#000000");

  const [interaction, setInteraction] = useState<SelectionInteraction | null>(null);
  const [rect, setRect] = useState<LogicalRect | null>(null);
  const [busy, setBusy] = useState(false);

  // Annotation state
  const [tool, setTool] = useState<AnnotationTool>("none");
  const [color, setColor] = useState<string>(COLORS[0]);
  const [shapes, setShapes] = useState<AnnotationShape[]>([]);
  const [draftShape, setDraftShape] = useState<AnnotationShape | null>(null);
  const [textDraft, setTextDraft] = useState<TextDraft | null>(null);

  const imgRef = useRef<HTMLImageElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const loupeCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const textInputRef = useRef<HTMLInputElement | null>(null);
  const activeFrameIdRef = useRef<string | null>(null);

  useEffect(() => {
    const applySession = (payload: CaptureSessionPayload) => {
      activeFrameIdRef.current = payload.frame_id;
      setImageReady(false);
      setSession(payload);
      setWindows(payload.windows ?? []);
      setInteraction(null);
      setRect(null);
      setTool("none");
      setShapes([]);
      setDraftShape(null);
      setTextDraft(null);
      setBusy(false);
    };

    // If this is a newly created secondary-monitor overlay, load its initial session immediately
    const initialFrameId = new URLSearchParams(window.location.search).get("frameId");
    if (initialFrameId) {
      void ipc.getCaptureSession(initialFrameId).then((s) => {
        if (s && !activeFrameIdRef.current) {
          applySession(s);
        }
      });
    }

    const currentWin = getCurrentWindow();
    const unlistenReady = currentWin.listen<CaptureSessionPayload>("capture://ready", (ev) => {
      applySession(ev.payload);
    });

    const unlistenClear = listen("capture://clear", () => {
      activeFrameIdRef.current = null;
      setImageReady(false);
      setSession(null);
      setWindows([]);
      setRect(null);
      setCursor(null);
      setInteraction(null);
      setTool("none");
      setShapes([]);
      setDraftShape(null);
      setTextDraft(null);
    });

    const unlistenWindows = listen<CaptureWindowsEvent>("capture://windows", (ev) => {
      if (ev.payload.frame_id === activeFrameIdRef.current) {
        setWindows(ev.payload.windows);
      }
    });

    return () => {
      void unlistenReady.then((fn) => fn());
      void unlistenClear.then((fn) => fn());
      void unlistenWindows.then((fn) => fn());
    };
  }, []);

  const getScale = () => {
    const imgBounds = imgRef.current?.getBoundingClientRect();
    const renderW = imgBounds && imgBounds.width > 0 ? imgBounds.width : window.innerWidth;
    const renderH = imgBounds && imgBounds.height > 0 ? imgBounds.height : window.innerHeight;
    if (!session) return { scaleX: 1, scaleY: 1, renderW, renderH };
    return {
      scaleX: session.image_width / renderW,
      scaleY: session.image_height / renderH,
      renderW,
      renderH,
    };
  };

  // Compute snap-to-window rect under cursor when no selection exists yet
  const hoveredSnapRect: LogicalRect | null = (() => {
    if (!session || !cursor || rect || interaction || windows.length === 0) return null;
    const { scaleX, scaleY, renderW, renderH } = getScale();
    const monX = session.monitor.x;
    const monY = session.monitor.y;
    for (const w of windows) {
      const lx = Math.max(0, (w.x - monX) / scaleX);
      const ly = Math.max(0, (w.y - monY) / scaleY);
      const rx = Math.min(renderW, (w.x + w.width - monX) / scaleX);
      const ry = Math.min(renderH, (w.y + w.height - monY) / scaleY);
      const lw = rx - lx;
      const lh = ry - ly;
      if (lw < 30 || lh < 30) continue;
      if (cursor.x >= lx && cursor.x <= rx && cursor.y >= ly && cursor.y <= ry) {
        return { x: lx, y: ly, w: lw, h: lh };
      }
    }
    return null;
  })();

  const cancelCapture = () => {
    setRect(null);
    setInteraction(null);
    setTool("none");
    setShapes([]);
    setDraftShape(null);
    setTextDraft(null);
    void ipc.captureCancel();
  };

  // Keyboard shortcuts inside overlay (including 1px/10px arrow nudging & Alt guard)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Alt") {
        e.preventDefault();
        return;
      }
      if (textDraft) {
        if (e.key === "Escape") {
          setTextDraft(null);
        }
        return;
      }
      if (e.key === "Escape") {
        cancelCapture();
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        setShapes((prev) => prev.slice(0, -1));
      } else if (e.key === "Enter" && rect && rect.w > 4 && rect.h > 4) {
        e.preventDefault();
        const defaultAction =
          session?.mode === "image_translate"
            ? "image_translate"
            : session?.mode === "ocr"
            ? "ocr"
            : session?.mode === "pin"
            ? "pin"
            : "copy";
        void commit(defaultAction, rect);
      } else if (rect && !interaction) {
        const step = e.shiftKey ? 10 : 1;
        if (e.key === "ArrowLeft") {
          e.preventDefault();
          setRect((r) => (r ? { ...r, x: Math.max(0, r.x - step) } : r));
          return;
        }
        if (e.key === "ArrowRight") {
          e.preventDefault();
          setRect((r) => (r ? { ...r, x: Math.min(window.innerWidth - r.w, r.x + step) } : r));
          return;
        }
        if (e.key === "ArrowUp") {
          e.preventDefault();
          setRect((r) => (r ? { ...r, y: Math.max(0, r.y - step) } : r));
          return;
        }
        if (e.key === "ArrowDown") {
          e.preventDefault();
          setRect((r) => (r ? { ...r, y: Math.min(window.innerHeight - r.h, r.y + step) } : r));
          return;
        }
        const k = e.key.toLowerCase();
        if (k === "r") setTool((t) => (t === "rect" ? "none" : "rect"));
        else if (k === "a") setTool((t) => (t === "arrow" ? "none" : "arrow"));
        else if (k === "t") setTool((t) => (t === "text" ? "none" : "text"));
        else if (k === "m") setTool((t) => (t === "mosaic" ? "none" : "mosaic"));
      } else if (!rect && cursor && e.key.toLowerCase() === "c") {
        void navigator.clipboard?.writeText(hexColor);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  // Draw 4x pixel magnifier loupe around cursor
  const showLoupe =
    imageReady &&
    cursor !== null &&
    (!rect || interaction?.kind === "create" || interaction?.kind === "resize");

  useEffect(() => {
    if (!showLoupe || !cursor || !imgRef.current || !loupeCanvasRef.current || !session) return;
    const canvas = loupeCanvasRef.current;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;

    const { scaleX, scaleY } = getScale();
    const srcCx = Math.round(cursor.x * scaleX);
    const srcCy = Math.round(cursor.y * scaleY);
    const sampleSize = 27;
    const half = Math.floor(sampleSize / 2);

    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(
      imgRef.current,
      srcCx - half,
      srcCy - half,
      sampleSize,
      sampleSize,
      0,
      0,
      canvas.width,
      canvas.height
    );

    // Sample center pixel color for HEX readout
    try {
      const px = ctx.getImageData(Math.floor(canvas.width / 2), Math.floor(canvas.height / 2), 1, 1).data;
      const toHex = (n: number) => n.toString(16).padStart(2, "0").toUpperCase();
      setHexColor(`#${toHex(px[0])}${toHex(px[1])}${toHex(px[2])}`);
    } catch {
      // ignore if canvas not ready
    }

    // Crisp center crosshair
    const mid = Math.floor(canvas.width / 2);
    ctx.strokeStyle = "rgba(129, 156, 255, 0.9)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(mid + 0.5, 0);
    ctx.lineTo(mid + 0.5, canvas.height);
    ctx.moveTo(0, mid + 0.5);
    ctx.lineTo(canvas.width, mid + 0.5);
    ctx.stroke();
  }, [showLoupe, cursor, session]);

  // Redraw annotation canvas whenever shapes, draftShape, or rect changes
  useEffect(() => {
    const canvas = canvasRef.current;
    const img = imgRef.current;
    if (!canvas || !img || !rect || !session || rect.w < 2 || rect.h < 2) return;

    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.round(rect.w * dpr));
    canvas.height = Math.max(1, Math.round(rect.h * dpr));
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const { scaleX, scaleY } = getScale();
    const allShapes = draftShape ? [...shapes, draftShape] : shapes;
    renderAnnotations(ctx, img, rect, scaleX, scaleY, allShapes, dpr);
  }, [shapes, draftShape, rect, session]);

  // Decode image + wait 2 animation frames BEFORE showing window -> ZERO black flash!
  // Only focus the monitor currently holding the cursor -> ZERO dual-monitor focus-fight jolt!
  const handleImageLoaded = async () => {
    const img = imgRef.current;
    if (img && typeof img.decode === "function") {
      try {
        await img.decode();
      } catch {
        // fallback if decode rejects
      }
    }
    const shouldFocus = session?.is_cursor_monitor !== false;
    setImageReady(true);
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        const win = getCurrentWindow();
        if (shouldFocus) {
          void win.show().then(() => win.setFocus());
        } else {
          void win.show();
        }
      });
    });
  };

  const commitTextDraft = () => {
    if (!textDraft) return;
    const trimmed = textDraft.value.trim();
    if (trimmed) {
      setShapes((prev) => [
        ...prev,
        {
          id: `txt-${Date.now()}`,
          kind: "text",
          x: textDraft.x,
          y: textDraft.y,
          text: trimmed,
          color,
          fontSize: 18,
        },
      ]);
    }
    setTextDraft(null);
  };

  const startResize = (handle: ResizeHandle, e: React.MouseEvent) => {
    e.stopPropagation();
    if (busy || !rect) return;
    setInteraction({
      kind: "resize",
      handle,
      startX: e.clientX,
      startY: e.clientY,
      orig: { ...rect },
    });
  };

  const handleRootMouseDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    if (busy || (e.target as HTMLElement).closest(".overlay-toolbar, .overlay-text-input")) return;
    if (textDraft) {
      commitTextDraft();
      return;
    }

    const insideRect =
      rect !== null &&
      rect.w > 4 &&
      rect.h > 4 &&
      e.clientX >= rect.x &&
      e.clientX <= rect.x + rect.w &&
      e.clientY >= rect.y &&
      e.clientY <= rect.y + rect.h;

    // If an annotation tool is active and click is inside the selection rect, start drawing
    if (tool !== "none" && insideRect && rect) {
      const lx = e.clientX - rect.x;
      const ly = e.clientY - rect.y;
      if (tool === "text") {
        // Prevent browser mousedown default from stealing focus away from the newly mounted input
        e.preventDefault();
        setTextDraft({ x: lx, y: ly, value: "" });
        requestAnimationFrame(() => {
          textInputRef.current?.focus();
        });
        return;
      }
      const id = `sh-${Date.now()}`;
      if (tool === "rect") {
        setDraftShape({ id, kind: "rect", x: lx, y: ly, w: 0, h: 0, color, strokeWidth: 3 });
      } else if (tool === "arrow") {
        setDraftShape({ id, kind: "arrow", x1: lx, y1: ly, x2: lx, y2: ly, color, strokeWidth: 3 });
      } else if (tool === "mosaic") {
        setDraftShape({ id, kind: "mosaic", x: lx, y: ly, w: 0, h: 0, blockSize: 12 });
      }
      return;
    }

    // When no annotation tool is active, dragging inside the selection moves it
    if (tool === "none" && insideRect && rect) {
      setInteraction({
        kind: "move",
        startX: e.clientX,
        startY: e.clientY,
        orig: { ...rect },
      });
      return;
    }

    // Otherwise start a fresh capture selection (remember snap candidate for single-click snap!)
    const snap = hoveredSnapRect;
    setTool("none");
    setShapes([]);
    setDraftShape(null);
    setInteraction({
      kind: "create",
      startX: e.clientX,
      startY: e.clientY,
      snapCandidate: snap,
      moved: false,
    });
    setRect({ x: e.clientX, y: e.clientY, w: 0, h: 0 });
  };

  const handleRootMouseMove = (e: React.MouseEvent) => {
    setCursor({ x: e.clientX, y: e.clientY });

    if (draftShape && rect) {
      const lx = Math.max(0, Math.min(rect.w, e.clientX - rect.x));
      const ly = Math.max(0, Math.min(rect.h, e.clientY - rect.y));
      if (draftShape.kind === "rect" || draftShape.kind === "mosaic") {
        setDraftShape({ ...draftShape, w: lx - draftShape.x, h: ly - draftShape.y });
      } else if (draftShape.kind === "arrow") {
        setDraftShape({ ...draftShape, x2: lx, y2: ly });
      }
      return;
    }

    if (!interaction) return;

    if (interaction.kind === "create") {
      const dx = Math.abs(e.clientX - interaction.startX);
      const dy = Math.abs(e.clientY - interaction.startY);
      if (!interaction.moved && (dx > 4 || dy > 4)) {
        setInteraction({ ...interaction, moved: true });
      }
      const x = Math.min(interaction.startX, e.clientX);
      const y = Math.min(interaction.startY, e.clientY);
      setRect({ x, y, w: dx, h: dy });
      return;
    }

    if (interaction.kind === "move") {
      const dx = e.clientX - interaction.startX;
      const dy = e.clientY - interaction.startY;
      const nx = Math.max(0, Math.min(window.innerWidth - interaction.orig.w, interaction.orig.x + dx));
      const ny = Math.max(0, Math.min(window.innerHeight - interaction.orig.h, interaction.orig.y + dy));
      setRect({ x: nx, y: ny, w: interaction.orig.w, h: interaction.orig.h });
      return;
    }

    if (interaction.kind === "resize") {
      const dx = e.clientX - interaction.startX;
      const dy = e.clientY - interaction.startY;
      const { orig, handle } = interaction;
      let left = orig.x;
      let top = orig.y;
      let right = orig.x + orig.w;
      let bottom = orig.y + orig.h;

      if (handle.includes("w")) left = Math.min(right - 12, Math.max(0, orig.x + dx));
      if (handle.includes("e")) right = Math.max(left + 12, Math.min(window.innerWidth, orig.x + orig.w + dx));
      if (handle.includes("n")) top = Math.min(bottom - 12, Math.max(0, orig.y + dy));
      if (handle.includes("s")) bottom = Math.max(top + 12, Math.min(window.innerHeight, orig.y + orig.h + dy));

      setRect({ x: left, y: top, w: right - left, h: bottom - top });
    }
  };

  const handleRootMouseUp = () => {
    if (draftShape) {
      setShapes((prev) => [...prev, draftShape]);
      setDraftShape(null);
      return;
    }

    if (interaction) {
      const prevInteraction = interaction;
      setInteraction(null);

      if (prevInteraction.kind === "create") {
        // Single click without drag -> snap to hovered window!
        let finalRect = rect;
        if (!prevInteraction.moved && prevInteraction.snapCandidate) {
          finalRect = prevInteraction.snapCandidate;
          setRect(finalRect);
        } else if (!finalRect || finalRect.w <= 6 || finalRect.h <= 6) {
          setRect(null);
          return;
        }

        // Direct-mode hotkeys (Alt+I image_translate, Alt+2 pin, Alt+C silent OCR) commit immediately on release
        if (
          session &&
          finalRect &&
          finalRect.w > 12 &&
          finalRect.h > 12 &&
          (session.mode === "image_translate" || session.mode === "ocr" || session.mode === "pin")
        ) {
          void commit(session.mode, finalRect);
        }
      }
    }
  };

  const commit = async (
    action: "copy" | "pin" | "ocr" | "translate" | "image_translate",
    targetRect?: LogicalRect
  ) => {
    const activeRect = targetRect ?? rect;
    if (!session || !activeRect || activeRect.w < 4 || activeRect.h < 4) return;
    setBusy(true);
    const { scaleX, scaleY } = getScale();

    let annotatedPng: string | undefined;
    if (shapes.length > 0 && imgRef.current && (action === "copy" || action === "pin")) {
      annotatedPng = compositeAnnotatedPng(imgRef.current, activeRect, scaleX, scaleY, shapes);
    }

    try {
      await ipc.captureCommit(
        session.frame_id,
        {
          x: Math.round(activeRect.x * scaleX),
          y: Math.round(activeRect.y * scaleY),
          width: Math.round(activeRect.w * scaleX),
          height: Math.round(activeRect.h * scaleY),
        },
        action,
        annotatedPng
      );
      setRect(null);
    } catch (err) {
      console.error("[onlytrans] captureCommit failed:", err);
    } finally {
      setBusy(false);
    }
  };

  if (!session) {
    return null;
  }

  const hasSelection = rect !== null && rect.w > 2 && rect.h > 2;
  const toolbarWidth = 760;
  const toolbarTop = rect
    ? rect.y + rect.h + 56 <= window.innerHeight
      ? rect.y + rect.h + 10
      : Math.max(12, rect.y - 50)
    : 12;

  // Smart loupe position (auto-flip away from screen edges)
  const loupeW = 124;
  const loupeH = 150;
  const loupeLeft = cursor
    ? cursor.x + 22 + loupeW > window.innerWidth
      ? cursor.x - loupeW - 18
      : cursor.x + 22
    : 0;
  const loupeTop = cursor
    ? cursor.y + 22 + loupeH > window.innerHeight
      ? cursor.y - loupeH - 18
      : cursor.y + 22
    : 0;

  return (
    <div
      className="overlay-root"
      onMouseEnter={() => {
        if (imageReady) {
          void getCurrentWindow().setFocus();
        }
      }}
      onMouseDown={handleRootMouseDown}
      onMouseMove={handleRootMouseMove}
      onMouseUp={handleRootMouseUp}
      onContextMenu={(e) => {
        e.preventDefault();
        if (hasSelection) {
          setRect(null);
          setTool("none");
          setShapes([]);
          setDraftShape(null);
          setTextDraft(null);
        } else {
          cancelCapture();
        }
      }}
    >
      <img
        ref={imgRef}
        src={captureFrameUrl(session.frame_id)}
        crossOrigin="anonymous"
        alt="Frozen screen"
        className="overlay-bg"
        draggable={false}
        onLoad={() => void handleImageLoaded()}
      />

      {/* Only render dim layer & hints AFTER image is decoded & ready -> ZERO black flash! */}
      {imageReady && !hasSelection && (
        <>
          <div className="overlay-dim" />
          <div className="overlay-hint-pill">
            {session.mode === "image_translate"
              ? "拖动框选或单击窗口即可翻译 · 右键 / Esc 取消"
              : session.mode === "pin"
              ? "拖动框选或单击窗口即可贴图（松手即贴） · 右键 / Esc 取消"
              : session.mode === "ocr"
              ? "拖动框选或单击窗口提取文字 · 右键 / Esc 取消"
              : "拖动框选或单击窗口吸附 · C 复制色值 · 右键 / Esc 取消"}
          </div>
        </>
      )}

      {/* Snap-to-window highlight frame before dragging */}
      {imageReady && !hasSelection && hoveredSnapRect && (
        <div
          className="overlay-snap-frame"
          style={{
            left: hoveredSnapRect.x,
            top: hoveredSnapRect.y,
            width: hoveredSnapRect.w,
            height: hoveredSnapRect.h,
          }}
        />
      )}

      {/* 4x Pixel Magnifier Loupe + HEX color HUD */}
      {showLoupe && cursor && (
        <div
          className="overlay-loupe"
          style={{ left: loupeLeft, top: loupeTop }}
        >
          <canvas ref={loupeCanvasRef} width={112} height={112} />
          <div className="loupe-meta">
            <span className="loupe-swatch" style={{ backgroundColor: hexColor }} />
            <span className="loupe-hex">{hexColor}</span>
            {rect && rect.w > 2 && (
              <span className="loupe-dim">
                {Math.round(rect.w)}×{Math.round(rect.h)}
              </span>
            )}
          </div>
        </div>
      )}

      {imageReady && hasSelection && rect && (
        <>
          <div
            className={`overlay-selection ${tool === "none" ? "movable" : ""}`}
            style={{
              left: rect.x,
              top: rect.y,
              width: rect.w,
              height: rect.h,
            }}
          >
            <span className="overlay-size-badge">
              {Math.round(rect.w)} × {Math.round(rect.h)}
              {session.mode !== "area" ? ` · ${session.mode}` : ""}
            </span>

            {tool === "none" && !interaction && (
              <>
                {HANDLES.map((h) => (
                  <span
                    key={h}
                    className={`resize-handle handle-${h}`}
                    onMouseDown={(e) => startResize(h, e)}
                  />
                ))}
              </>
            )}
          </div>

          <canvas
            ref={canvasRef}
            className="overlay-annotation-canvas"
            style={{
              left: rect.x,
              top: rect.y,
              width: rect.w,
              height: rect.h,
              pointerEvents: "none",
            }}
          />

          {textDraft && (
            <input
              ref={textInputRef}
              autoFocus
              className="overlay-text-input"
              style={{
                left: rect.x + textDraft.x,
                top: rect.y + textDraft.y,
                color,
              }}
              value={textDraft.value}
              onMouseDown={(e) => e.stopPropagation()}
              onChange={(e) => setTextDraft({ ...textDraft, value: e.target.value })}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === "Enter") {
                  e.preventDefault();
                  commitTextDraft();
                } else if (e.key === "Escape") {
                  e.preventDefault();
                  setTextDraft(null);
                }
              }}
              onBlur={commitTextDraft}
              placeholder="输入文字..."
            />
          )}

          {!interaction && (
            <div
              className="overlay-toolbar"
              style={{
                left: Math.max(12, Math.min(rect.x, window.innerWidth - toolbarWidth)),
                top: toolbarTop,
              }}
            >
              <div className="toolbar-group">
                <button disabled={busy} className="primary" onClick={() => void commit("image_translate")}>
                  {busy ? "处理中..." : "原图翻译"}
                </button>
                <button disabled={busy} onClick={() => void commit("ocr")}>
                  OCR
                </button>
                <button disabled={busy} onClick={() => void commit("pin")}>
                  贴图
                </button>
                <button disabled={busy} onClick={() => void commit("copy")}>
                  复制
                </button>
              </div>

              <span className="toolbar-sep" />

              <div className="toolbar-group">
                <button
                  className={tool === "rect" ? "active" : ""}
                  onClick={() => setTool((t) => (t === "rect" ? "none" : "rect"))}
                  title="矩形标注 (R)"
                >
                  矩形
                </button>
                <button
                  className={tool === "arrow" ? "active" : ""}
                  onClick={() => setTool((t) => (t === "arrow" ? "none" : "arrow"))}
                  title="箭头标注 (A)"
                >
                  箭头
                </button>
                <button
                  className={tool === "text" ? "active" : ""}
                  onClick={() => setTool((t) => (t === "text" ? "none" : "text"))}
                  title="文字标注 (T)"
                >
                  文字
                </button>
                <button
                  className={tool === "mosaic" ? "active" : ""}
                  onClick={() => setTool((t) => (t === "mosaic" ? "none" : "mosaic"))}
                  title="马赛克打码 (M)"
                >
                  马赛克
                </button>
                <div className="color-swatches">
                  {COLORS.map((c) => (
                    <span
                      key={c}
                      className={`swatch ${color === c ? "selected" : ""}`}
                      style={{ backgroundColor: c }}
                      onClick={() => setColor(c)}
                    />
                  ))}
                </div>
                <button
                  disabled={shapes.length === 0}
                  onClick={() => setShapes((prev) => prev.slice(0, -1))}
                  title="撤销 (Cmd/Ctrl+Z)"
                >
                  撤销
                </button>
              </div>

              <span className="toolbar-sep" />

              <button disabled={busy} onClick={cancelCapture}>
                取消
              </button>
            </div>
          )}
        </>
      )}
    </div>
  );
}
