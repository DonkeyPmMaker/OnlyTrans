import { OverlayTranslatedBlock } from "./ipc";

function charVisualUnits(ch: string): number {
  const code = ch.codePointAt(0) ?? 0;
  // CJK / full-width characters take ~1.0em; ASCII/Latin ~0.56em
  if (
    (code >= 0x4e00 && code <= 0x9fff) ||
    (code >= 0x3400 && code <= 0x4dbf) ||
    (code >= 0x3000 && code <= 0x30ff) ||
    (code >= 0xac00 && code <= 0xd7af) ||
    (code >= 0xff00 && code <= 0xffef)
  ) {
    return 1.02;
  }
  if (ch === " ") return 0.32;
  return 0.56;
}

function estimateLineCount(text: string, maxUnitsPerLine: number): number {
  const safeMax = Math.max(1, maxUnitsPerLine);
  let lines = 1;
  let cur = 0;
  for (const ch of text) {
    if (ch === "\n") {
      lines += 1;
      cur = 0;
      continue;
    }
    const u = charVisualUnits(ch);
    if (cur + u > safeMax && cur > 0) {
      lines += 1;
      cur = u;
    } else {
      cur += u;
    }
  }
  return lines;
}

/**
 * Compute an optimal font size in pixels so `text` fits comfortably inside
 * `(boxWidth, boxHeight)` without overflowing or appearing overly tiny.
 */
export function computeAutoFitFontSize(
  text: string,
  boxWidth: number,
  boxHeight: number,
  minPx = 10,
  maxPx = 44
): number {
  const trimmed = text.trim();
  if (!trimmed || boxWidth <= 4 || boxHeight <= 4) return minPx;

  const padX = Math.min(8, boxWidth * 0.08);
  const padY = Math.min(6, boxHeight * 0.1);
  const availW = Math.max(8, boxWidth - padX * 2);
  const availH = Math.max(8, boxHeight - padY * 2);

  let lo = minPx;
  let hi = Math.min(maxPx, Math.max(minPx, Math.floor(availH * 0.88)));
  let best = minPx;

  while (lo <= hi) {
    const mid = Math.floor((lo + hi) / 2);
    const maxUnits = availW / mid;
    const lines = estimateLineCount(trimmed, maxUnits);
    const neededH = lines * mid * 1.24;
    if (neededH <= availH) {
      best = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }

  return best;
}

function wrapTextForCanvas(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number
): string[] {
  const lines: string[] = [];
  const paragraphs = text.split(/\r?\n/);

  for (const para of paragraphs) {
    if (!para) {
      lines.push("");
      continue;
    }
    let current = "";
    for (const ch of para) {
      const candidate = current + ch;
      if (ctx.measureText(candidate).width > maxWidth && current.length > 0) {
        lines.push(current);
        current = ch === " " ? "" : ch;
      } else {
        current = candidate;
      }
    }
    if (current.length > 0) {
      lines.push(current);
    }
  }

  return lines.length > 0 ? lines : [""];
}

function drawRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
) {
  const radius = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + radius, y);
  ctx.arcTo(x + w, y, x + w, y + h, radius);
  ctx.arcTo(x + w, y + h, x, y + h, radius);
  ctx.arcTo(x, y + h, x, y, radius);
  ctx.arcTo(x, y, x + w, y, radius);
  ctx.closePath();
}

/**
 * Render the original screenshot with all translated text blocks composited at
 * 1:1 natural pixel resolution, returning a PNG data URL.
 */
export function compositeTranslatedImagePng(
  img: HTMLImageElement,
  blocks: OverlayTranslatedBlock[]
): string {
  const w = img.naturalWidth || img.width;
  const h = img.naturalHeight || img.height;
  if (w <= 0 || h <= 0) return "";

  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) return "";

  ctx.drawImage(img, 0, 0, w, h);

  for (const blk of blocks) {
    const { x, y, width, height } = blk.bbox;
    if (width <= 1 || height <= 1) continue;

    const [br, bg, bb, ba] = blk.bg_rgba;
    const [fr, fg, fb, fa] = blk.fg_rgba;

    ctx.save();
    drawRoundedRect(ctx, x - 1, y - 1, width + 2, height + 2, blk.is_complex_bg ? 6 : 3);
    ctx.shadowColor = `rgba(${br}, ${bg}, ${bb}, 0.92)`;
    ctx.shadowBlur = 6;
    ctx.fillStyle = `rgba(${br}, ${bg}, ${bb}, ${ba / 255})`;
    ctx.fill();
    ctx.shadowBlur = 0;
    ctx.clip();

    const padX = Math.min(4, width * 0.04);
    const padY = Math.min(2, height * 0.06);
    const availW = Math.max(8, width - padX * 2);

    const fontPx = computeAutoFitFontSize(blk.dst, width, height, 11, 52);
    ctx.font = `500 ${fontPx}px "Microsoft YaHei UI", "PingFang SC", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`;
    ctx.fillStyle = `rgba(${fr}, ${fg}, ${fb}, ${fa / 255})`;
    const isShortLabel = blk.dst.trim().length <= 6 && width < height * 4.5;
    ctx.textAlign = isShortLabel ? "center" : "left";
    ctx.textBaseline = "middle";

    const lines = wrapTextForCanvas(ctx, blk.dst, availW);
    const lineHeight = fontPx * 1.18;
    const totalTextH = lines.length * lineHeight;
    let curY = y + Math.max(padY + lineHeight / 2, (height - totalTextH) / 2 + lineHeight / 2);
    const drawX = isShortLabel ? x + width / 2 : x + padX;

    for (const line of lines) {
      ctx.fillText(line, drawX, curY, availW);
      curY += lineHeight;
    }

    ctx.restore();
  }

  return canvas.toDataURL("image/png");
}
