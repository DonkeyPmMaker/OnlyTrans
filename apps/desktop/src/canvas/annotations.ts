export type AnnotationTool = "none" | "rect" | "arrow" | "text" | "mosaic";

export interface RectShape {
  id: string;
  kind: "rect";
  x: number;
  y: number;
  w: number;
  h: number;
  color: string;
  strokeWidth: number;
}

export interface ArrowShape {
  id: string;
  kind: "arrow";
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  color: string;
  strokeWidth: number;
}

export interface TextShape {
  id: string;
  kind: "text";
  x: number;
  y: number;
  text: string;
  color: string;
  fontSize: number;
}

export interface MosaicShape {
  id: string;
  kind: "mosaic";
  x: number;
  y: number;
  w: number;
  h: number;
  blockSize: number;
}

export type AnnotationShape = RectShape | ArrowShape | TextShape | MosaicShape;

export interface LogicalRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * Draw pixelation (mosaic) directly from the underlying source image into `ctx`.
 */
function drawMosaicShape(
  ctx: CanvasRenderingContext2D,
  sourceImg: HTMLImageElement,
  crop: LogicalRect,
  shape: MosaicShape,
  scaleX: number,
  scaleY: number,
  renderScale: number
) {
  const rx = Math.min(shape.x, shape.x + shape.w);
  const ry = Math.min(shape.y, shape.y + shape.h);
  const rw = Math.abs(shape.w);
  const rh = Math.abs(shape.h);
  if (rw < 2 || rh < 2) return;

  const block = Math.max(4, shape.blockSize);
  const cols = Math.max(1, Math.ceil(rw / block));
  const rows = Math.max(1, Math.ceil(rh / block));

  // Downsample the source region onto a tiny offscreen canvas, then upscale without smoothing.
  const tiny = document.createElement("canvas");
  tiny.width = cols;
  tiny.height = rows;
  const tctx = tiny.getContext("2d");
  if (!tctx) return;

  const sx = (crop.x + rx) * scaleX;
  const sy = (crop.y + ry) * scaleY;
  const sw = rw * scaleX;
  const sh = rh * scaleY;
  tctx.drawImage(sourceImg, sx, sy, sw, sh, 0, 0, cols, rows);

  ctx.save();
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(
    tiny,
    0,
    0,
    cols,
    rows,
    rx * renderScale,
    ry * renderScale,
    rw * renderScale,
    rh * renderScale
  );
  ctx.restore();
}

function drawArrowShape(
  ctx: CanvasRenderingContext2D,
  shape: ArrowShape,
  renderScale: number
) {
  const x1 = shape.x1 * renderScale;
  const y1 = shape.y1 * renderScale;
  const x2 = shape.x2 * renderScale;
  const y2 = shape.y2 * renderScale;
  const dx = x2 - x1;
  const dy = y2 - y1;
  const len = Math.hypot(dx, dy);
  if (len < 3) return;

  const angle = Math.atan2(dy, dx);
  const lw = shape.strokeWidth * renderScale;
  const headLen = Math.max(12 * renderScale, lw * 4.2);
  const headAngle = Math.PI / 7;

  ctx.save();
  ctx.strokeStyle = shape.color;
  ctx.fillStyle = shape.color;
  ctx.lineWidth = lw;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  const shaftEndX = x2 - Math.cos(angle) * (headLen * 0.72);
  const shaftEndY = y2 - Math.sin(angle) * (headLen * 0.72);

  ctx.beginPath();
  ctx.moveTo(x1, y1);
  ctx.lineTo(shaftEndX, shaftEndY);
  ctx.stroke();

  ctx.beginPath();
  ctx.moveTo(x2, y2);
  ctx.lineTo(
    x2 - headLen * Math.cos(angle - headAngle),
    y2 - headLen * Math.sin(angle - headAngle)
  );
  ctx.lineTo(
    x2 - headLen * Math.cos(angle + headAngle),
    y2 - headLen * Math.sin(angle + headAngle)
  );
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

export function renderAnnotations(
  ctx: CanvasRenderingContext2D,
  sourceImg: HTMLImageElement,
  crop: LogicalRect,
  scaleX: number,
  scaleY: number,
  shapes: AnnotationShape[],
  renderScale = 1
) {
  for (const shape of shapes) {
    if (shape.kind === "mosaic") {
      drawMosaicShape(ctx, sourceImg, crop, shape, scaleX, scaleY, renderScale);
    } else if (shape.kind === "rect") {
      const rx = Math.min(shape.x, shape.x + shape.w) * renderScale;
      const ry = Math.min(shape.y, shape.y + shape.h) * renderScale;
      const rw = Math.abs(shape.w) * renderScale;
      const rh = Math.abs(shape.h) * renderScale;
      ctx.save();
      ctx.strokeStyle = shape.color;
      ctx.lineWidth = shape.strokeWidth * renderScale;
      ctx.lineJoin = "round";
      ctx.strokeRect(rx, ry, rw, rh);
      ctx.restore();
    } else if (shape.kind === "arrow") {
      drawArrowShape(ctx, shape, renderScale);
    } else if (shape.kind === "text") {
      if (!shape.text.trim()) continue;
      ctx.save();
      const fontPx = Math.round(shape.fontSize * renderScale);
      ctx.font = `600 ${fontPx}px -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`;
      ctx.textBaseline = "top";
      ctx.lineWidth = Math.max(2, 3 * renderScale);
      ctx.strokeStyle = "rgba(0, 0, 0, 0.55)";
      ctx.fillStyle = shape.color;
      ctx.strokeText(shape.text, shape.x * renderScale, shape.y * renderScale);
      ctx.fillText(shape.text, shape.x * renderScale, shape.y * renderScale);
      ctx.restore();
    }
  }
}

/**
 * Composite the cropped source image and all vector annotations at 1:1 physical pixel resolution
 * and return a PNG data URL for lossless clipboard copy or pinning.
 */
export function compositeAnnotatedPng(
  sourceImg: HTMLImageElement,
  crop: LogicalRect,
  scaleX: number,
  scaleY: number,
  shapes: AnnotationShape[]
): string {
  const outW = Math.max(1, Math.round(crop.w * scaleX));
  const outH = Math.max(1, Math.round(crop.h * scaleY));
  const canvas = document.createElement("canvas");
  canvas.width = outW;
  canvas.height = outH;
  const ctx = canvas.getContext("2d");
  if (!ctx) return "";

  ctx.drawImage(
    sourceImg,
    Math.round(crop.x * scaleX),
    Math.round(crop.y * scaleY),
    outW,
    outH,
    0,
    0,
    outW,
    outH
  );

  renderAnnotations(ctx, sourceImg, crop, scaleX, scaleY, shapes, scaleX);
  return canvas.toDataURL("image/png");
}
